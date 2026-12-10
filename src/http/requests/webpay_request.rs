//! Handler extractor for Webpay Plus return callbacks with buy-order-swap protection.

use std::collections::BTreeMap;
use std::sync::Arc;

use laravel::axum::body::Body;
use laravel::axum::extract::FromRequest;
use laravel::http::Request;

use crate::config::TransbankConfig;
use crate::error::TransbankError;
use crate::http::params::collect_request_params;
use crate::services::transactions::Transaction;
use crate::services::webpay::Webpay;

/// Extracts a Transbank Webpay return callback into a handler with safe commit and buy-order helpers.
///
/// Takes `mut request: WebpayRequest` as the final handler argument (just like [`Request`]).
/// Memoizes the committed [`Transaction`] so [`Self::transaction`], [`Self::is_successful`], and
/// [`Self::buy_order`] commit with Transbank at most once per request.
///
/// Protects against buy-order swapping: when [`Self::is_not_error`] is `true`, [`Self::buy_order`]
/// always reads the authoritative `buy_order` from the committed [`Transaction`] rather than any
/// forged `TBK_ORDEN_COMPRA` query parameter.
pub struct WebpayRequest {
    request: Request,
    params: BTreeMap<String, String>,
    webpay: Arc<Webpay>,
    transaction: Option<Transaction>,
}

impl WebpayRequest {
    /// Validates that the incoming callback carries a well-formed 64-character Webpay token shape.
    ///
    /// Accepts either a 64-char `token_ws` / `TOKEN_WS` / `token`, OR a 64-char `TBK_TOKEN` paired
    /// with a non-empty `TBK_ORDEN_COMPRA`. Tokenless timeouts fail validation, matching PHP's
    /// `WebpayRequest::rules()`.
    ///
    /// # Errors
    ///
    /// Aborts with HTTP `422 Unprocessable Entity` when the token shape is invalid.
    pub fn validate(&self) -> laravel::Result<()> {
        let tbk_token = self.params.get("TBK_TOKEN");
        let tbk_order = self.params.get("TBK_ORDEN_COMPRA");

        if tbk_token.is_some() || tbk_order.is_some() {
            let valid_tbk = tbk_token.is_some_and(|token| token.len() == 64)
                && tbk_order.is_some_and(|order| !order.is_empty());
            if !valid_tbk {
                laravel::abort!(
                    422,
                    "Invalid Transbank cancellation parameters: TBK_TOKEN (64 chars) and TBK_ORDEN_COMPRA are required together."
                );
            }
            return Ok(());
        }

        let primary_token = self
            .params
            .get("token_ws")
            .or_else(|| self.params.get("TOKEN_WS"))
            .or_else(|| self.params.get("token"));

        if primary_token.is_some_and(|token| token.len() == 64) {
            return Ok(());
        }

        laravel::abort!(
            422,
            "Invalid Transbank return token: expected a 64-character token_ws, TOKEN_WS, or token."
        );
    }

    /// Returns a reference to the underlying [`Request`].
    ///
    /// Useful when the handler also needs headers, cookies, session, or custom input fields.
    pub const fn request(&self) -> &Request {
        &self.request
    }

    /// Returns the primary token carried by the request, if any.
    ///
    /// Checks `token_ws`, `TOKEN_WS`, `token`, and `TBK_TOKEN` in that exact priority order.
    pub fn token(&self) -> Option<&str> {
        self.params
            .get("token_ws")
            .or_else(|| self.params.get("TOKEN_WS"))
            .or_else(|| self.params.get("token"))
            .or_else(|| self.params.get("TBK_TOKEN"))
            .map(String::as_str)
    }

    /// Returns the `TBK_ID_SESION` parameter sent on aborted or timed-out returns, if present.
    ///
    /// Always `None` on normal successful GET callbacks carrying only `token_ws`.
    pub fn session_id(&self) -> Option<&str> {
        self.params.get("TBK_ID_SESION").map(String::as_str)
    }

    /// Returns whether the request carries a non-error Webpay token (`token_ws`, `TOKEN_WS`, or `token`).
    ///
    /// Does not inspect `TBK_TOKEN`; use [`Self::is_error`] to detect aborted or failed flows.
    pub fn has_any_token(&self) -> bool {
        self.params.contains_key("token_ws")
            || self.params.contains_key("TOKEN_WS")
            || self.params.contains_key("token")
    }

    /// Returns whether Transbank signaled a user cancellation, timeout, or form error.
    ///
    /// True whenever `TBK_TOKEN` is present (even if `token_ws` is also present) OR when none of
    /// `token_ws`, `TOKEN_WS`, or `token` exist.
    pub fn is_error(&self) -> bool {
        self.params.contains_key("TBK_TOKEN") || !self.has_any_token()
    }

    /// Returns whether the callback looks like a normal payment completion rather than an error.
    ///
    /// Negation pair of [`Self::is_error`].
    pub fn is_not_error(&self) -> bool {
        !self.is_error()
    }

    /// Commits the transaction with Transbank once and returns the memoized [`Transaction`].
    ///
    /// Subsequent calls on the same [`WebpayRequest`] reuse the cached result without issuing
    /// another network call.
    ///
    /// # Errors
    ///
    /// Returns [`TransbankError::Client`] if no token is present, or any [`TransbankError`] from
    /// [`Webpay::commit`].
    pub async fn transaction(&mut self) -> Result<&Transaction, TransbankError> {
        if self.transaction.is_none() {
            let token = self.token().ok_or_else(|| TransbankError::Client {
                message: "No Webpay token present on the request.".to_owned(),
                api_request: None,
                response: None,
            })?;
            let committed = self.webpay.commit(token).await?;
            self.transaction = Some(committed);
        }

        Ok(self
            .transaction
            .as_ref()
            .expect("transaction was just populated"))
    }

    /// Queries the current status of the transaction from Transbank without committing it.
    ///
    /// Useful for inspecting amount or state before deciding whether to commit.
    ///
    /// # Errors
    ///
    /// Returns [`TransbankError::Client`] if no token is present, or any [`TransbankError`] from
    /// [`Webpay::status`].
    pub async fn status(&self) -> Result<Transaction, TransbankError> {
        let token = self.token().ok_or_else(|| TransbankError::Client {
            message: "No Webpay token present on the request.".to_owned(),
            api_request: None,
            response: None,
        })?;
        self.webpay.status(token).await
    }

    /// Commits the transaction only when `condition` returns `true` for the current status.
    ///
    /// Calls [`Webpay::status`] first and passes `(&status, &self)` to `condition`. Returns
    /// `Ok(None)` without committing if `condition` evaluates to `false` (unless already committed).
    ///
    /// # Errors
    ///
    /// Returns [`TransbankError`] if retrieving status or committing fails.
    pub async fn commit_when<F>(
        &mut self,
        condition: F,
    ) -> Result<Option<&Transaction>, TransbankError>
    where
        F: FnOnce(&Transaction, &Self) -> bool,
    {
        let status = self.status().await?;
        if condition(&status, self) {
            return Ok(Some(self.transaction().await?));
        }

        Ok(self.transaction.as_ref())
    }

    /// Commits the transaction only when `condition` returns `false` for the current status.
    ///
    /// Negated counterpart of [`Self::commit_when`].
    ///
    /// # Errors
    ///
    /// Returns [`TransbankError`] if retrieving status or committing fails.
    pub async fn commit_unless<F>(
        &mut self,
        condition: F,
    ) -> Result<Option<&Transaction>, TransbankError>
    where
        F: FnOnce(&Transaction, &Self) -> bool,
    {
        self.commit_when(|status, req| !condition(status, req))
            .await
    }

    /// Returns whether the payment succeeded, committing the transaction only when [`Self::is_not_error`].
    ///
    /// Never invokes `Webpay::commit` when [`Self::is_error`] is `true`.
    ///
    /// # Errors
    ///
    /// Returns [`TransbankError`] if committing the transaction fails.
    pub async fn is_successful(&mut self) -> Result<bool, TransbankError> {
        if self.is_error() {
            return Ok(false);
        }
        Ok(self.transaction().await?.is_successful())
    }

    /// Returns whether the payment did not succeed.
    ///
    /// Negation pair of [`Self::is_successful`].
    ///
    /// # Errors
    ///
    /// Returns [`TransbankError`] if committing the transaction fails.
    pub async fn is_not_successful(&mut self) -> Result<bool, TransbankError> {
        Ok(!self.is_successful().await?)
    }

    /// Returns the buy order safely, preventing buy-order-swap spoofing attacks.
    ///
    /// When [`Self::is_error`] is `true`, returns the client-supplied `TBK_ORDEN_COMPRA` (or `""`)
    /// without committing. When [`Self::is_not_error`] is `true`, commits and returns Transbank's
    /// authoritative `buy_order`, ignoring any forged `TBK_ORDEN_COMPRA` parameter.
    ///
    /// # Errors
    ///
    /// Returns [`TransbankError`] if committing the transaction fails on a non-error return.
    pub async fn buy_order(&mut self) -> Result<String, TransbankError> {
        if self.is_error() {
            return Ok(self
                .params
                .get("TBK_ORDEN_COMPRA")
                .cloned()
                .unwrap_or_default());
        }

        Ok(self
            .transaction()
            .await?
            .buy_order()
            .unwrap_or_default()
            .to_owned())
    }
}

impl<S: Send + Sync> FromRequest<S> for WebpayRequest {
    type Rejection = laravel::Error;

    async fn from_request(
        request: laravel::axum::http::Request<Body>,
        state: &S,
    ) -> laravel::Result<Self> {
        let request = Request::from_request(request, state).await?;
        let params = collect_request_params(&request);
        let webpay = laravel::resolve::<Webpay>().await?;

        let webpay_request = Self {
            request,
            params,
            webpay: webpay.into(),
            transaction: None,
        };

        if laravel::config()
            .section::<TransbankConfig>()
            .validate_webpay_requests
        {
            webpay_request.validate()?;
        }

        Ok(webpay_request)
    }
}
