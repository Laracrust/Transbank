//! Webpay Plus REST API v1.3 service and module-level facade helpers.

use std::fmt;
use std::sync::Arc;

use laravel::http::Method;
use serde_json::{Map, Value, json};

use crate::api_request::ApiRequest;
use crate::config::WEBPAY_INTEGRATION_KEY;
use crate::error::TransbankError;
use crate::events::{TransactionCompleted, TransactionCreated, TransactionCreating};
use crate::http::client::Client;
use crate::services::transactions::{Response, Transaction};

const ENDPOINT_BASE: &str = "rswebpaytransaction/api/webpay/{api_version}/";

/// Service for creating, committing, inspecting, refunding, and capturing Webpay Plus payments.
///
/// Inject `Inject<Webpay>` in route handlers or call the top-level helpers in
/// [`crate::webpay`] (`webpay::create`, `webpay::commit`, etc.).
#[derive(Clone)]
pub struct Webpay {
    client: Arc<Client>,
}

impl Webpay {
    /// Default integration commerce code for Webpay Plus.
    pub const INTEGRATION_KEY: &'static str = WEBPAY_INTEGRATION_KEY;

    /// Service identifier used for credential lookup and DTO metadata.
    pub const SERVICE_NAME: &'static str = "webpay";

    /// Action identifier for creating a transaction.
    pub const ACTION_CREATE: &'static str = "create";

    /// Action identifier for committing a transaction.
    pub const ACTION_COMMIT: &'static str = "commit";

    /// Action identifier for querying transaction status.
    pub const ACTION_STATUS: &'static str = "status";

    /// Action identifier for refunding or reversing a transaction.
    pub const ACTION_REFUND: &'static str = "refund";

    /// Action identifier for capturing a deferred transaction.
    pub const ACTION_CAPTURE: &'static str = "capture";

    /// Creates a new [`Webpay`] service backed by the given Transbank HTTP [`Client`].
    ///
    /// Registered as a singleton by [`TransbankServiceProvider`](crate::TransbankServiceProvider).
    pub const fn make(client: Arc<Client>) -> Self {
        Self { client }
    }

    /// Creates a new Webpay Plus transaction and returns a redirect [`Response`].
    ///
    /// Dispatches [`TransactionCreating`] before sending (allowing listeners to customize
    /// `session_id` or other fields) and [`TransactionCreated`] afterward. Keep `buy_order` at or
    /// below 26 characters to avoid Transbank HTTP 422 rejections.
    ///
    /// # Errors
    ///
    /// Returns [`TransbankError`] if Transbank rejects the request or communication fails.
    pub async fn create(
        &self,
        buy_order: impl Into<String>,
        amount: f64,
        return_url: impl Into<String>,
    ) -> Result<Response, TransbankError> {
        let mut attrs = Map::new();
        attrs.insert("buy_order".to_owned(), json!(buy_order.into()));
        attrs.insert("amount".to_owned(), json!(amount));
        attrs.insert("session_id".to_owned(), json!("no-session-id"));
        attrs.insert("return_url".to_owned(), json!(return_url.into()));

        let api_request = ApiRequest::make(Self::SERVICE_NAME, Self::ACTION_CREATE, attrs);

        tracing::debug!(
            service = Self::SERVICE_NAME,
            action = Self::ACTION_CREATE,
            api_request = ?api_request,
            "Creating transaction"
        );

        dispatch_event(TransactionCreating {
            api_request: api_request.clone(),
        })
        .await?;

        let raw = self
            .client
            .send(
                Method::POST,
                &format!("{ENDPOINT_BASE}transactions"),
                &api_request,
            )
            .await?;

        tracing::debug!(
            service = Self::SERVICE_NAME,
            action = Self::ACTION_CREATE,
            api_request = ?api_request,
            raw_response = %raw.json(),
            "Response received"
        );

        let token = raw
            .json()
            .get("token")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let url = raw
            .json()
            .get("url")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();

        let response = Response::webpay(token, url);

        dispatch_event(TransactionCreated {
            api_request,
            response: response.clone(),
        })
        .await?;

        Ok(response)
    }

    /// Commits a Webpay Plus transaction using the token returned to your commerce app.
    ///
    /// Dispatches [`TransactionCompleted`] once Transbank replies. Call [`Transaction::is_successful`]
    /// on the returned value to confirm payment authorization.
    ///
    /// # Errors
    ///
    /// Returns [`TransbankError`] if communication fails or Transbank returns a non-422 error.
    pub async fn commit(&self, token: impl AsRef<str>) -> Result<Transaction, TransbankError> {
        let token = token.as_ref();
        let api_request = ApiRequest::make(Self::SERVICE_NAME, Self::ACTION_COMMIT, Map::new());

        tracing::debug!(
            service = Self::SERVICE_NAME,
            action = Self::ACTION_COMMIT,
            token,
            "Committing transaction"
        );

        let endpoint = format!("{ENDPOINT_BASE}transactions/{token}");
        let raw = self
            .client
            .send(Method::PUT, &endpoint, &api_request)
            .await?;

        tracing::debug!(
            service = Self::SERVICE_NAME,
            action = Self::ACTION_COMMIT,
            token,
            raw_response = %raw.json(),
            "Response received"
        );

        let transaction =
            Transaction::make(Self::SERVICE_NAME, Self::ACTION_COMMIT, raw.json_object());

        dispatch_event(TransactionCompleted {
            api_request,
            transaction: transaction.clone(),
        })
        .await?;

        Ok(transaction)
    }

    /// Retrieves the current status of a Webpay Plus transaction without committing it.
    ///
    /// Does not dispatch any events, matching `Laragear/Transbank`.
    ///
    /// # Errors
    ///
    /// Returns [`TransbankError`] if communication fails or Transbank returns a non-422 error.
    pub async fn status(&self, token: impl AsRef<str>) -> Result<Transaction, TransbankError> {
        let token = token.as_ref();
        let api_request = ApiRequest::make(Self::SERVICE_NAME, Self::ACTION_STATUS, Map::new());

        tracing::debug!(
            service = Self::SERVICE_NAME,
            action = Self::ACTION_STATUS,
            token,
            "Retrieving transaction status"
        );

        let endpoint = format!("{ENDPOINT_BASE}transactions/{token}");
        let raw = self
            .client
            .send(Method::GET, &endpoint, &api_request)
            .await?;

        tracing::debug!(
            service = Self::SERVICE_NAME,
            action = Self::ACTION_STATUS,
            token,
            raw_response = %raw.json(),
            "Response received"
        );

        Ok(Transaction::make(
            Self::SERVICE_NAME,
            Self::ACTION_STATUS,
            raw.json_object(),
        ))
    }

    /// Refunds or reverses a committed Webpay Plus transaction for `amount`.
    ///
    /// Never retried automatically because refund calls are non-idempotent. Dispatches
    /// [`TransactionCreating`] before sending and [`TransactionCompleted`] afterward.
    ///
    /// # Errors
    ///
    /// Returns [`TransbankError`] if communication fails or Transbank returns a non-422 error.
    pub async fn refund(
        &self,
        token: impl AsRef<str>,
        amount: f64,
    ) -> Result<Transaction, TransbankError> {
        let token = token.as_ref();
        let mut attrs = Map::new();
        attrs.insert("amount".to_owned(), json!(amount));
        let api_request = ApiRequest::make(Self::SERVICE_NAME, Self::ACTION_REFUND, attrs);

        tracing::debug!(
            service = Self::SERVICE_NAME,
            action = Self::ACTION_REFUND,
            token,
            api_request = ?api_request,
            "Refunding transaction"
        );

        dispatch_event(TransactionCreating {
            api_request: api_request.clone(),
        })
        .await?;

        let endpoint = format!("{ENDPOINT_BASE}transactions/{token}/refunds");
        let raw = self
            .client
            .send(Method::POST, &endpoint, &api_request)
            .await?;

        tracing::debug!(
            service = Self::SERVICE_NAME,
            action = Self::ACTION_REFUND,
            token,
            raw_response = %raw.json(),
            "Response received"
        );

        let transaction =
            Transaction::make(Self::SERVICE_NAME, Self::ACTION_REFUND, raw.json_object());

        dispatch_event(TransactionCompleted {
            api_request,
            transaction: transaction.clone(),
        })
        .await?;

        Ok(transaction)
    }

    /// Captures a previously authorized deferred Webpay Plus transaction.
    ///
    /// Never retried automatically because capture calls are non-idempotent. Dispatches
    /// [`TransactionCompleted`] after Transbank replies.
    ///
    /// # Errors
    ///
    /// Returns [`TransbankError`] if communication fails or Transbank returns a non-422 error.
    pub async fn capture(
        &self,
        token: impl AsRef<str>,
        buy_order: impl Into<String>,
        authorization_code: impl fmt::Display,
        amount: f64,
    ) -> Result<Transaction, TransbankError> {
        let token = token.as_ref();
        let mut attrs = Map::new();
        attrs.insert("buy_order".to_owned(), json!(buy_order.into()));
        attrs.insert(
            "authorization_code".to_owned(),
            json!(authorization_code.to_string()),
        );
        attrs.insert("capture_amount".to_owned(), json!(amount));

        let api_request = ApiRequest::make(Self::SERVICE_NAME, Self::ACTION_CAPTURE, attrs);

        tracing::debug!(
            service = Self::SERVICE_NAME,
            action = Self::ACTION_CAPTURE,
            token,
            api_request = ?api_request,
            "Capturing transaction"
        );

        let endpoint = format!("{ENDPOINT_BASE}transactions/{token}/capture");
        let raw = self
            .client
            .send(Method::PUT, &endpoint, &api_request)
            .await?;

        tracing::debug!(
            service = Self::SERVICE_NAME,
            action = Self::ACTION_CAPTURE,
            token,
            raw_response = %raw.json(),
            "Response received"
        );

        let transaction =
            Transaction::make(Self::SERVICE_NAME, Self::ACTION_CAPTURE, raw.json_object());

        dispatch_event(TransactionCompleted {
            api_request,
            transaction: transaction.clone(),
        })
        .await?;

        Ok(transaction)
    }
}

/// Dispatches an event through Laravel's dispatcher, converting listener failures into [`TransbankError::Unknown`].
pub(crate) async fn dispatch_event<E: Send + Sync + 'static>(
    event: E,
) -> Result<(), TransbankError> {
    laravel::event::dispatch(event)
        .await
        .map_err(|error| TransbankError::Unknown {
            message: format!("Event listener failed: {error}"),
            api_request: None,
            source: None,
        })
}

/// Module-level helpers mirroring Laravel's `Webpay` facade via the active application container.
pub mod facade {
    use std::fmt;

    use crate::error::TransbankError;
    use crate::services::transactions::{Response, Transaction};
    use crate::services::webpay::Webpay;

    /// Resolves the registered [`Webpay`] singleton and creates a new transaction.
    ///
    /// # Errors
    ///
    /// Returns [`TransbankError`] if [`Webpay`] cannot be resolved or the API call fails.
    pub async fn create(
        buy_order: impl Into<String>,
        amount: f64,
        return_url: impl Into<String>,
    ) -> Result<Response, TransbankError> {
        resolve().await?.create(buy_order, amount, return_url).await
    }

    /// Resolves the registered [`Webpay`] singleton and commits `token`.
    ///
    /// # Errors
    ///
    /// Returns [`TransbankError`] if [`Webpay`] cannot be resolved or the API call fails.
    pub async fn commit(token: impl AsRef<str>) -> Result<Transaction, TransbankError> {
        resolve().await?.commit(token).await
    }

    /// Resolves the registered [`Webpay`] singleton and retrieves the status of `token`.
    ///
    /// # Errors
    ///
    /// Returns [`TransbankError`] if [`Webpay`] cannot be resolved or the API call fails.
    pub async fn status(token: impl AsRef<str>) -> Result<Transaction, TransbankError> {
        resolve().await?.status(token).await
    }

    /// Resolves the registered [`Webpay`] singleton and refunds `amount` on `token`.
    ///
    /// # Errors
    ///
    /// Returns [`TransbankError`] if [`Webpay`] cannot be resolved or the API call fails.
    pub async fn refund(
        token: impl AsRef<str>,
        amount: f64,
    ) -> Result<Transaction, TransbankError> {
        resolve().await?.refund(token, amount).await
    }

    /// Resolves the registered [`Webpay`] singleton and captures a deferred transaction.
    ///
    /// # Errors
    ///
    /// Returns [`TransbankError`] if [`Webpay`] cannot be resolved or the API call fails.
    pub async fn capture(
        token: impl AsRef<str>,
        buy_order: impl Into<String>,
        authorization_code: impl fmt::Display,
        amount: f64,
    ) -> Result<Transaction, TransbankError> {
        resolve()
            .await?
            .capture(token, buy_order, authorization_code, amount)
            .await
    }

    async fn resolve() -> Result<laravel::container::Inject<Webpay>, TransbankError> {
        laravel::resolve::<Webpay>()
            .await
            .map_err(|error| TransbankError::InvalidConfiguration {
                message: format!(
                    "Webpay service is not registered; add TransbankServiceProvider: {error}"
                ),
            })
    }
}
