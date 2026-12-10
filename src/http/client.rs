//! Transbank HTTP client handling authentication headers, retries, errors, and local emulation.

use std::sync::Arc;

use laravel::http::client::{self, reqwest};
use laravel::http::{HeaderMap, Method, StatusCode, header};
use laravel::time::ToSpan;
use serde_json::{Map, Value};

use crate::api_request::ApiRequest;
use crate::config::{TransbankConfig, VERSION};
use crate::error::{HttpResponseSnapshot, TransbankError};
use crate::http::emulator::{EmulatedHttpResponse, FakeResponses};

/// Parsed response returned by [`Client::send`].
#[derive(Debug, Clone)]
pub struct ApiResponse {
    status: StatusCode,
    headers: HeaderMap,
    body: String,
    json: Value,
    url: String,
}

impl ApiResponse {
    /// Returns the HTTP status code of the response (`200`, `204`, `422`, etc.).
    ///
    /// Note that HTTP `422` responses pass through so callers can inspect `error_message`.
    pub const fn status(&self) -> StatusCode {
        self.status
    }

    /// Returns all response headers returned by Transbank.
    ///
    /// Includes `Content-Type` and any gateway metadata headers.
    pub const fn headers(&self) -> &HeaderMap {
        &self.headers
    }

    /// Returns the raw response body text.
    ///
    /// Empty string for HTTP `204 No Content` responses.
    pub fn body(&self) -> &str {
        &self.body
    }

    /// Returns the parsed JSON value (`Value::Null` for HTTP `204 No Content`).
    ///
    /// Use [`Self::json_object`] to extract a JSON object map directly.
    pub const fn json(&self) -> &Value {
        &self.json
    }

    /// Returns the parsed JSON body as an object map, or an empty map if not an object.
    ///
    /// Used by Webpay and Oneclick services when constructing transaction DTOs.
    pub fn json_object(&self) -> Map<String, Value> {
        self.json.as_object().cloned().unwrap_or_default()
    }

    /// Returns the resolved request URL that produced this response.
    ///
    /// Useful for logging and diagnostics.
    pub fn url(&self) -> &str {
        &self.url
    }
}

/// Outgoing HTTP client configured specifically for Transbank REST API v1.3.
///
/// Injects `Tbk-Api-Key-Id` and `Tbk-Api-Key-Secret`, disables HTTP redirects, retries transient
/// network and 5xx errors on safe endpoints (never `/refunds` or `/capture`), validates JSON
/// responses, and routes through [`FakeResponses`] when the local emulator is enabled.
#[derive(Clone)]
pub struct Client {
    config: TransbankConfig,
    http: client::Client,
    emulator: Option<Arc<FakeResponses>>,
}

impl Client {
    /// Transbank REST API version substituted for `{api_version}`.
    pub const API_VERSION: &'static str = "v1.3";

    /// Header name carrying the commerce code.
    pub const HEADER_KEY: &'static str = "Tbk-Api-Key-Id";

    /// Header name carrying the commerce API secret.
    pub const HEADER_SECRET: &'static str = "Tbk-Api-Key-Secret";

    /// Base URL for live Transbank production API calls.
    pub const PRODUCTION_ENDPOINT: &'static str = crate::config::PRODUCTION_ENDPOINT;

    /// Base URL for Transbank integration sandbox API calls.
    pub const INTEGRATION_ENDPOINT: &'static str = crate::config::INTEGRATION_ENDPOINT;

    /// Creates a new Transbank [`Client`] from [`TransbankConfig`] and an optional emulator.
    ///
    /// Disables automatic redirects on the underlying `reqwest` transport so 3xx responses surface
    /// as [`TransbankError::Server`] instead of leaking credentials.
    pub fn make(config: TransbankConfig, emulator: Option<Arc<FakeResponses>>) -> Self {
        let user_agent = format!("rust:laracrust/transbank/{VERSION}");
        let timeout = (config.http.timeout_secs as i64).seconds();
        let http = client::Client::new()
            .timeout(timeout)
            .user_agent(&user_agent)
            .configure_transport(|transport| transport.redirect(reqwest::redirect::Policy::none()));

        Self {
            config,
            http,
            emulator,
        }
    }

    /// Returns a reference to the active [`TransbankConfig`] used by this client.
    ///
    /// Useful for inspecting environment, timeout, or credential settings in tests.
    pub const fn config(&self) -> &TransbankConfig {
        &self.config
    }

    /// Sends an authenticated request to a Transbank endpoint and validates the response.
    ///
    /// Replaces `{api_version}` with [`Self::API_VERSION`], applies retry rules (skipping retries
    /// on `/refunds` and `/capture`), and allows HTTP `204` and JSON `422` responses through.
    ///
    /// # Errors
    ///
    /// - Returns [`TransbankError::Client`] on HTTP 4xx responses other than `422`.
    /// - Returns [`TransbankError::Server`] on HTTP 5xx, 3xx redirects, empty bodies, or non-JSON
    ///   `Content-Type` headers.
    /// - Returns [`TransbankError::Network`] on timeouts or connection failures.
    /// - Returns [`TransbankError::Unknown`] on invalid requests or unexpected client errors.
    pub async fn send(
        &self,
        method: Method,
        endpoint: &str,
        api_request: &ApiRequest,
    ) -> Result<ApiResponse, TransbankError> {
        let resolved_endpoint = endpoint.replace("{api_version}", Self::API_VERSION);

        if let Some(emulator) = &self.emulator {
            let emulated = emulator
                .handle(&method, &resolved_endpoint, api_request)
                .await;
            return validate_raw_response(RawParts::from_emulated(emulated), api_request);
        }

        let Some(credentials) = self.config.credentials.for_service(api_request.service()) else {
            return Err(TransbankError::InvalidConfiguration {
                message: format!(
                    "No Transbank credentials configured for service `{}`.",
                    api_request.service()
                ),
            });
        };

        let mut pending = self
            .http
            .base_url(self.config.environment.base_url())
            .request(method.clone(), &resolved_endpoint)
            .timeout((self.config.http.timeout_secs as i64).seconds())
            .header(Self::HEADER_KEY, &credentials.key)
            .header(Self::HEADER_SECRET, &credentials.secret)
            .accept_json();

        if method != Method::GET {
            let attributes = api_request.attributes();
            pending = pending.json(Value::Object(attributes));
        }

        let is_non_idempotent =
            resolved_endpoint.contains("/refunds") || resolved_endpoint.contains("/capture");

        if !is_non_idempotent && self.config.http.retries > 1 {
            pending = pending
                .retry(self.config.http.retries, 0.milliseconds())
                .retry_when(|error, _attempt| match error {
                    client::Error::Connection(_) => true,
                    client::Error::Status(response) => response.server_error(),
                    _ => false,
                });
        }

        match pending.await {
            Ok(response) => validate_raw_response(RawParts::from_client(response), api_request),
            Err(client::Error::Status(response)) => {
                validate_raw_response(RawParts::from_client(*response), api_request)
            }
            Err(error @ client::Error::Connection(_)) => Err(TransbankError::Network {
                message: "Could not establish connection with Transbank.".to_owned(),
                api_request: Some(Box::new(api_request.clone())),
                source: Some(Box::new(error)),
            }),
            Err(error) => Err(TransbankError::Unknown {
                message: "An error occurred when communicating with Transbank.".to_owned(),
                api_request: Some(Box::new(api_request.clone())),
                source: Some(Arc::new(error)),
            }),
        }
    }
}

struct RawParts {
    status: StatusCode,
    headers: HeaderMap,
    body: String,
    url: String,
}

impl RawParts {
    fn from_client(response: client::Response) -> Self {
        Self {
            status: response.status(),
            headers: response.headers().clone(),
            body: response.text().into_owned(),
            url: response.url().to_owned(),
        }
    }

    fn from_emulated(response: EmulatedHttpResponse) -> Self {
        Self {
            status: response.status,
            headers: response.headers,
            body: response.body,
            url: response.url,
        }
    }

    fn snapshot(&self) -> HttpResponseSnapshot {
        HttpResponseSnapshot::make(
            self.status,
            self.headers.clone(),
            self.body.clone(),
            self.url.clone(),
        )
    }
}

/// Validates HTTP status, `Content-Type`, and JSON body, translating failures into [`TransbankError`].
fn validate_raw_response(
    raw: RawParts,
    api_request: &ApiRequest,
) -> Result<ApiResponse, TransbankError> {
    if raw.status == StatusCode::NO_CONTENT {
        return Ok(ApiResponse {
            status: raw.status,
            headers: raw.headers,
            body: raw.body,
            json: Value::Null,
            url: raw.url,
        });
    }

    if raw.status.is_redirection() {
        return Err(TransbankError::Server {
            message: "A redirection was returned.".to_owned(),
            api_request: Some(Box::new(api_request.clone())),
            response: Some(Box::new(raw.snapshot())),
        });
    }

    let is_json_header = raw
        .headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|ct| {
            let media_type = ct.split(';').next().unwrap_or_default().trim();
            media_type.eq_ignore_ascii_case("application/json")
        });

    if !is_json_header || raw.body.is_empty() {
        return Err(TransbankError::Server {
            message: "Non-JSON response received.".to_owned(),
            api_request: Some(Box::new(api_request.clone())),
            response: Some(Box::new(raw.snapshot())),
        });
    }

    let parsed: Value = serde_json::from_str(&raw.body).map_err(|_| TransbankError::Server {
        message: "Non-JSON response received.".to_owned(),
        api_request: Some(Box::new(api_request.clone())),
        response: Some(Box::new(raw.snapshot())),
    })?;

    if raw.status.is_client_error() && raw.status != StatusCode::UNPROCESSABLE_ENTITY {
        let message = extract_error_message(&parsed, &raw.body);
        return Err(TransbankError::Client {
            message,
            api_request: Some(Box::new(api_request.clone())),
            response: Some(Box::new(raw.snapshot())),
        });
    }

    if raw.status.is_server_error() {
        let message = extract_error_message(&parsed, &raw.body);
        return Err(TransbankError::Server {
            message,
            api_request: Some(Box::new(api_request.clone())),
            response: Some(Box::new(raw.snapshot())),
        });
    }

    Ok(ApiResponse {
        status: raw.status,
        headers: raw.headers,
        body: raw.body,
        json: parsed,
        url: raw.url,
    })
}

/// Extracts Transbank's `error_message` JSON field or falls back to the raw response body.
fn extract_error_message(parsed: &Value, raw_body: &str) -> String {
    parsed
        .get("error_message")
        .and_then(Value::as_str)
        .map_or_else(|| raw_body.to_owned(), ToOwned::to_owned)
}
