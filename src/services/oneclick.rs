//! Oneclick Mall REST API v1.3 service and module-level facade helpers.

use std::fmt;
use std::sync::Arc;

use laravel::http::Method;
use serde_json::{Map, Value, json};

use crate::api_request::{ApiRequest, mask_tbk_user};
use crate::config::{
    ONECLICK_INTEGRATION_CHILD_KEY, ONECLICK_INTEGRATION_CHILD_KEY_ALTERNATIVE,
    ONECLICK_INTEGRATION_KEY,
};
use crate::error::TransbankError;
use crate::events::{
    RegistrationDeleted, RegistrationDeleting, RegistrationFinished, RegistrationFinishing,
    RegistrationStarted, RegistrationStarting, TransactionDetailedCaptured,
    TransactionDetailedCapturing, TransactionDetailedCharged, TransactionDetailedCharging,
    TransactionDetailedRefunded, TransactionDetailedRefunding, TransactionDetailedRetrieved,
    TransactionDetailedRetrieving,
};
use crate::http::client::Client;
use crate::services::transactions::{Detail, Response, Transaction, TransactionDetailed};
use crate::services::webpay::dispatch_event;

const ENDPOINT_BASE: &str = "rswebpaytransaction/api/oneclick/{api_version}/";

/// Service for Oneclick Mall card inscriptions and multi-store charges.
///
/// Inject `Inject<Oneclick>` in handlers or use the top-level helpers in [`crate::oneclick`].
#[derive(Clone)]
pub struct Oneclick {
    client: Arc<Client>,
}

impl Oneclick {
    /// Default integration parent commerce code for Oneclick Mall.
    pub const INTEGRATION_KEY: &'static str = ONECLICK_INTEGRATION_KEY;

    /// Default integration primary child store commerce code.
    pub const INTEGRATION_CHILD_KEY: &'static str = ONECLICK_INTEGRATION_CHILD_KEY;

    /// Default integration secondary child store commerce code.
    pub const INTEGRATION_CHILD_KEY_ALTERNATIVE: &'static str =
        ONECLICK_INTEGRATION_CHILD_KEY_ALTERNATIVE;

    /// Service identifier used for credential lookup and DTO metadata.
    pub const SERVICE_NAME: &'static str = "oneclick";

    /// Action identifier for starting a card inscription.
    pub const ACTION_REGISTER: &'static str = "register";

    /// Action identifier for finishing a card inscription.
    pub const ACTION_CONFIRM: &'static str = "confirm";

    /// Action identifier for deleting a card inscription.
    pub const ACTION_DELETE: &'static str = "delete";

    /// Action identifier for charging an enrolled card.
    pub const ACTION_COMMIT: &'static str = "commit";

    /// Action identifier for retrieving a mall transaction status.
    pub const ACTION_STATUS: &'static str = "status";

    /// Action identifier for refunding a child-store charge.
    pub const ACTION_REFUND: &'static str = "refund";

    /// Action identifier for capturing a deferred child-store charge.
    pub const ACTION_CAPTURE: &'static str = "capture";

    /// Creates a new [`Oneclick`] service backed by the given Transbank HTTP [`Client`].
    ///
    /// Registered as a singleton by [`TransbankServiceProvider`](crate::TransbankServiceProvider).
    pub const fn make(client: Arc<Client>) -> Self {
        Self { client }
    }

    /// Starts a Oneclick card inscription and returns a redirect [`Response`] (`TBK_TOKEN`).
    ///
    /// Dispatches [`RegistrationStarting`] before sending and [`RegistrationStarted`] afterward.
    ///
    /// # Errors
    ///
    /// Returns [`TransbankError`] if Transbank rejects the request or communication fails.
    pub async fn register(
        &self,
        username: impl Into<String>,
        email: impl Into<String>,
        response_url: impl Into<String>,
    ) -> Result<Response, TransbankError> {
        let mut attrs = Map::new();
        attrs.insert("username".to_owned(), json!(username.into()));
        attrs.insert("email".to_owned(), json!(email.into()));
        attrs.insert("response_url".to_owned(), json!(response_url.into()));

        let api_request = ApiRequest::make(Self::SERVICE_NAME, Self::ACTION_REGISTER, attrs);

        tracing::debug!(
            service = Self::SERVICE_NAME,
            action = Self::ACTION_REGISTER,
            api_request = ?api_request,
            "Creating registration"
        );

        dispatch_event(RegistrationStarting {
            api_request: api_request.clone(),
        })
        .await?;

        let raw = self
            .client
            .send(
                Method::POST,
                &format!("{ENDPOINT_BASE}inscriptions"),
                &api_request,
            )
            .await?;

        tracing::debug!(
            service = Self::SERVICE_NAME,
            action = Self::ACTION_REGISTER,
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
            .get("url_webpay")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();

        let response = Response::oneclick(token, url);

        dispatch_event(RegistrationStarted {
            api_request,
            response: response.clone(),
        })
        .await?;

        Ok(response)
    }

    /// Finishes a Oneclick card inscription using the `TBK_TOKEN` returned by Transbank.
    ///
    /// Masks the token in debug logs and dispatches [`RegistrationFinishing`] and
    /// [`RegistrationFinished`].
    ///
    /// # Errors
    ///
    /// Returns [`TransbankError`] if communication fails or Transbank returns a non-422 error.
    pub async fn confirm(&self, token: impl AsRef<str>) -> Result<Transaction, TransbankError> {
        let token = token.as_ref();
        let masked = mask_tbk_user(token);
        let api_request = ApiRequest::make(Self::SERVICE_NAME, Self::ACTION_CONFIRM, Map::new());

        tracing::debug!(
            service = Self::SERVICE_NAME,
            action = Self::ACTION_CONFIRM,
            token = %masked,
            "Finishing registration"
        );

        dispatch_event(RegistrationFinishing {
            api_request: api_request.clone(),
        })
        .await?;

        let endpoint = format!("{ENDPOINT_BASE}inscriptions/{token}");
        let raw = self
            .client
            .send(Method::PUT, &endpoint, &api_request)
            .await?;

        tracing::debug!(
            service = Self::SERVICE_NAME,
            action = Self::ACTION_CONFIRM,
            token = %masked,
            raw_response = %raw.json(),
            "Response received"
        );

        let transaction =
            Transaction::make(Self::SERVICE_NAME, Self::ACTION_CONFIRM, raw.json_object());

        dispatch_event(RegistrationFinished {
            api_request,
            transaction: transaction.clone(),
        })
        .await?;

        Ok(transaction)
    }

    /// Deletes an enrolled Oneclick card inscription (`204 No Content`).
    ///
    /// Redacts `tbk_user` in both request and response debug logs and dispatches
    /// [`RegistrationDeleting`] and [`RegistrationDeleted`].
    ///
    /// # Errors
    ///
    /// Returns [`TransbankError`] if Transbank rejects the deletion or communication fails.
    pub async fn delete(
        &self,
        tbk_user: impl Into<String>,
        username: impl Into<String>,
    ) -> Result<(), TransbankError> {
        let tbk_user = tbk_user.into();
        let masked = mask_tbk_user(&tbk_user);

        let mut attrs = Map::new();
        attrs.insert("tbk_user".to_owned(), json!(tbk_user));
        attrs.insert("username".to_owned(), json!(username.into()));
        let api_request = ApiRequest::make(Self::SERVICE_NAME, Self::ACTION_DELETE, attrs);

        let redacted = api_request.redacted();
        tracing::debug!(
            service = Self::SERVICE_NAME,
            action = Self::ACTION_DELETE,
            api_request = ?redacted,
            "Deleting registration"
        );

        dispatch_event(RegistrationDeleting {
            api_request: api_request.clone(),
        })
        .await?;

        let raw = self
            .client
            .send(
                Method::DELETE,
                &format!("{ENDPOINT_BASE}inscriptions"),
                &api_request,
            )
            .await?;

        tracing::debug!(
            service = Self::SERVICE_NAME,
            action = Self::ACTION_DELETE,
            token = %masked,
            api_request = ?redacted,
            raw_response = %raw.json(),
            "Response received"
        );

        dispatch_event(RegistrationDeleted { api_request }).await?;

        Ok(())
    }

    /// Charges an enrolled Oneclick card across one or more child-store [`Detail`] items.
    ///
    /// Redacts `tbk_user` in debug logs and dispatches [`TransactionDetailedCharging`] and
    /// [`TransactionDetailedCharged`].
    ///
    /// # Errors
    ///
    /// Returns [`TransbankError`] if serialization, communication, or Transbank validation fails.
    pub async fn commit(
        &self,
        tbk_user: impl Into<String>,
        username: impl Into<String>,
        buy_order: impl Into<String>,
        details: impl IntoIterator<Item = Detail>,
    ) -> Result<TransactionDetailed, TransbankError> {
        let tbk_user = tbk_user.into();
        let masked = mask_tbk_user(&tbk_user);
        let detail_list: Vec<Detail> = details.into_iter().collect();

        let mut attrs = Map::new();
        attrs.insert("tbk_user".to_owned(), json!(tbk_user));
        attrs.insert("username".to_owned(), json!(username.into()));
        attrs.insert("buy_order".to_owned(), json!(buy_order.into()));
        attrs.insert("details".to_owned(), json!(detail_list));

        let api_request = ApiRequest::make(Self::SERVICE_NAME, Self::ACTION_COMMIT, attrs);
        let redacted = api_request.redacted();

        tracing::debug!(
            service = Self::SERVICE_NAME,
            action = Self::ACTION_COMMIT,
            tbk_user = %masked,
            api_request = ?redacted,
            "Committing transaction"
        );

        dispatch_event(TransactionDetailedCharging {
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
            action = Self::ACTION_COMMIT,
            tbk_user = %masked,
            api_request = ?redacted,
            raw_response = %raw.json(),
            "Response received"
        );

        let transaction =
            TransactionDetailed::make(Self::SERVICE_NAME, Self::ACTION_COMMIT, raw.json_object());

        dispatch_event(TransactionDetailedCharged {
            api_request,
            transaction: transaction.clone(),
        })
        .await?;

        Ok(transaction)
    }

    /// Retrieves the current status of a Oneclick Mall transaction by parent `buy_order`.
    ///
    /// Dispatches [`TransactionDetailedRetrieving`] before sending and
    /// [`TransactionDetailedRetrieved`] afterward.
    ///
    /// # Errors
    ///
    /// Returns [`TransbankError`] if communication fails or Transbank returns a non-422 error.
    pub async fn status(
        &self,
        buy_order: impl AsRef<str>,
    ) -> Result<TransactionDetailed, TransbankError> {
        let buy_order = buy_order.as_ref();
        let api_request = ApiRequest::make(Self::SERVICE_NAME, Self::ACTION_STATUS, Map::new());

        tracing::debug!(
            service = Self::SERVICE_NAME,
            action = Self::ACTION_STATUS,
            buy_order,
            "Retrieving transaction status"
        );

        dispatch_event(TransactionDetailedRetrieving {
            api_request: api_request.clone(),
            buy_order: buy_order.to_owned(),
        })
        .await?;

        let endpoint = format!("{ENDPOINT_BASE}transactions/{buy_order}");
        let raw = self
            .client
            .send(Method::GET, &endpoint, &api_request)
            .await?;

        tracing::debug!(
            service = Self::SERVICE_NAME,
            action = Self::ACTION_STATUS,
            buy_order,
            raw_response = %raw.json(),
            "Response received"
        );

        let transaction =
            TransactionDetailed::make(Self::SERVICE_NAME, Self::ACTION_STATUS, raw.json_object());

        dispatch_event(TransactionDetailedRetrieved {
            api_request,
            transaction: transaction.clone(),
        })
        .await?;

        Ok(transaction)
    }

    /// Refunds a child-store charge within a Oneclick Mall transaction.
    ///
    /// Never retried automatically because refund calls are non-idempotent. Dispatches
    /// [`TransactionDetailedRefunding`] and [`TransactionDetailedRefunded`].
    ///
    /// # Errors
    ///
    /// Returns [`TransbankError`] if communication fails or Transbank returns a non-422 error.
    pub async fn refund(
        &self,
        buy_order: impl Into<String>,
        commerce_code: impl Into<String>,
        detail_buy_order: impl Into<String>,
        amount: f64,
    ) -> Result<TransactionDetailed, TransbankError> {
        let buy_order = buy_order.into();
        let mut attrs = Map::new();
        attrs.insert("buy_order".to_owned(), json!(buy_order));
        attrs.insert("commerce_code".to_owned(), json!(commerce_code.into()));
        attrs.insert(
            "detail_buy_order".to_owned(),
            json!(detail_buy_order.into()),
        );
        attrs.insert("amount".to_owned(), json!(amount));

        let api_request = ApiRequest::make(Self::SERVICE_NAME, Self::ACTION_REFUND, attrs);

        tracing::debug!(
            service = Self::SERVICE_NAME,
            action = Self::ACTION_REFUND,
            buy_order = %buy_order,
            api_request = ?api_request,
            "Refunding transaction"
        );

        dispatch_event(TransactionDetailedRefunding {
            api_request: api_request.clone(),
        })
        .await?;

        let endpoint = format!("{ENDPOINT_BASE}transactions/{buy_order}/refunds");
        let raw = self
            .client
            .send(Method::POST, &endpoint, &api_request)
            .await?;

        tracing::debug!(
            service = Self::SERVICE_NAME,
            action = Self::ACTION_REFUND,
            buy_order = %buy_order,
            raw_response = %raw.json(),
            "Response received"
        );

        let transaction =
            TransactionDetailed::make(Self::SERVICE_NAME, Self::ACTION_REFUND, raw.json_object());

        dispatch_event(TransactionDetailedRefunded {
            api_request,
            transaction: transaction.clone(),
        })
        .await?;

        Ok(transaction)
    }

    /// Captures a deferred child-store Oneclick Mall transaction.
    ///
    /// Never retried automatically because capture calls are non-idempotent. Dispatches
    /// [`TransactionDetailedCapturing`] and [`TransactionDetailedCaptured`].
    ///
    /// # Errors
    ///
    /// Returns [`TransbankError`] if communication fails or Transbank returns a non-422 error.
    pub async fn capture(
        &self,
        buy_order: impl Into<String>,
        commerce_code: impl Into<String>,
        authorization_code: impl fmt::Display,
        amount: f64,
    ) -> Result<TransactionDetailed, TransbankError> {
        let buy_order = buy_order.into();
        let mut attrs = Map::new();
        attrs.insert("commerce_code".to_owned(), json!(commerce_code.into()));
        attrs.insert("buy_order".to_owned(), json!(buy_order));
        attrs.insert("capture_amount".to_owned(), json!(amount));
        attrs.insert(
            "authorization_code".to_owned(),
            json!(authorization_code.to_string()),
        );

        let api_request = ApiRequest::make(Self::SERVICE_NAME, Self::ACTION_CAPTURE, attrs);

        tracing::debug!(
            service = Self::SERVICE_NAME,
            action = Self::ACTION_CAPTURE,
            buy_order = %buy_order,
            api_request = ?api_request,
            "Capturing transaction"
        );

        dispatch_event(TransactionDetailedCapturing {
            api_request: api_request.clone(),
        })
        .await?;

        let endpoint = format!("{ENDPOINT_BASE}transactions/capture");
        let raw = self
            .client
            .send(Method::PUT, &endpoint, &api_request)
            .await?;

        tracing::debug!(
            service = Self::SERVICE_NAME,
            action = Self::ACTION_CAPTURE,
            buy_order = %buy_order,
            raw_response = %raw.json(),
            "Response received"
        );

        let transaction =
            TransactionDetailed::make(Self::SERVICE_NAME, Self::ACTION_CAPTURE, raw.json_object());

        dispatch_event(TransactionDetailedCaptured {
            api_request,
            transaction: transaction.clone(),
        })
        .await?;

        Ok(transaction)
    }
}

/// Module-level helpers mirroring Laravel's `Oneclick` facade via the active application container.
pub mod facade {
    use std::fmt;

    use crate::error::TransbankError;
    use crate::services::oneclick::Oneclick;
    use crate::services::transactions::{Detail, Response, Transaction, TransactionDetailed};

    /// Resolves the registered [`Oneclick`] singleton and starts a card inscription.
    ///
    /// # Errors
    ///
    /// Returns [`TransbankError`] if [`Oneclick`] cannot be resolved or the API call fails.
    pub async fn register(
        username: impl Into<String>,
        email: impl Into<String>,
        response_url: impl Into<String>,
    ) -> Result<Response, TransbankError> {
        resolve()
            .await?
            .register(username, email, response_url)
            .await
    }

    /// Resolves the registered [`Oneclick`] singleton and confirms a card inscription.
    ///
    /// # Errors
    ///
    /// Returns [`TransbankError`] if [`Oneclick`] cannot be resolved or the API call fails.
    pub async fn confirm(token: impl AsRef<str>) -> Result<Transaction, TransbankError> {
        resolve().await?.confirm(token).await
    }

    /// Resolves the registered [`Oneclick`] singleton and deletes a card inscription.
    ///
    /// # Errors
    ///
    /// Returns [`TransbankError`] if [`Oneclick`] cannot be resolved or the API call fails.
    pub async fn delete(
        tbk_user: impl Into<String>,
        username: impl Into<String>,
    ) -> Result<(), TransbankError> {
        resolve().await?.delete(tbk_user, username).await
    }

    /// Resolves the registered [`Oneclick`] singleton and charges an enrolled card.
    ///
    /// # Errors
    ///
    /// Returns [`TransbankError`] if [`Oneclick`] cannot be resolved or the API call fails.
    pub async fn commit(
        tbk_user: impl Into<String>,
        username: impl Into<String>,
        buy_order: impl Into<String>,
        details: impl IntoIterator<Item = Detail>,
    ) -> Result<TransactionDetailed, TransbankError> {
        resolve()
            .await?
            .commit(tbk_user, username, buy_order, details)
            .await
    }

    /// Resolves the registered [`Oneclick`] singleton and retrieves a transaction's status.
    ///
    /// # Errors
    ///
    /// Returns [`TransbankError`] if [`Oneclick`] cannot be resolved or the API call fails.
    pub async fn status(buy_order: impl AsRef<str>) -> Result<TransactionDetailed, TransbankError> {
        resolve().await?.status(buy_order).await
    }

    /// Resolves the registered [`Oneclick`] singleton and refunds a child-store charge.
    ///
    /// # Errors
    ///
    /// Returns [`TransbankError`] if [`Oneclick`] cannot be resolved or the API call fails.
    pub async fn refund(
        buy_order: impl Into<String>,
        commerce_code: impl Into<String>,
        detail_buy_order: impl Into<String>,
        amount: f64,
    ) -> Result<TransactionDetailed, TransbankError> {
        resolve()
            .await?
            .refund(buy_order, commerce_code, detail_buy_order, amount)
            .await
    }

    /// Resolves the registered [`Oneclick`] singleton and captures a deferred child-store charge.
    ///
    /// # Errors
    ///
    /// Returns [`TransbankError`] if [`Oneclick`] cannot be resolved or the API call fails.
    pub async fn capture(
        buy_order: impl Into<String>,
        commerce_code: impl Into<String>,
        authorization_code: impl fmt::Display,
        amount: f64,
    ) -> Result<TransactionDetailed, TransbankError> {
        resolve()
            .await?
            .capture(buy_order, commerce_code, authorization_code, amount)
            .await
    }

    async fn resolve() -> Result<laravel::container::Inject<Oneclick>, TransbankError> {
        laravel::resolve::<Oneclick>()
            .await
            .map_err(|error| TransbankError::InvalidConfiguration {
                message: format!(
                    "Oneclick service is not registered; add TransbankServiceProvider: {error}"
                ),
            })
    }
}
