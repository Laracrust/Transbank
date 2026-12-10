//! Error types and HTTP response snapshots for Transbank API communication.

use std::error::Error as StdError;
use std::sync::Arc;

use laravel::errors::Status;
use laravel::http::{HeaderMap, StatusCode};

use crate::api_request::ApiRequest;

/// Syslog-equivalent severity level matching the PHP `Laragear/Transbank` exception codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    /// Critical failure (`LOG_CRIT = 2`): network, server, or unknown communication error.
    Critical = 2,
    /// Client failure (`LOG_ERR = 3`): HTTP 4xx rejection from Transbank.
    Error = 3,
}

/// Immutable snapshot of an HTTP response attached to a [`TransbankError`].
///
/// Preserves the HTTP status, headers, body text, and target URL so callers can inspect failed
/// Transbank responses without borrowing the HTTP client.
#[derive(Debug, Clone)]
pub struct HttpResponseSnapshot {
    status: StatusCode,
    headers: HeaderMap,
    body: String,
    url: String,
}

impl HttpResponseSnapshot {
    /// Builds a snapshot from raw HTTP response components.
    ///
    /// Stores owned copies so the snapshot can travel across threads inside an error value.
    pub fn make(
        status: StatusCode,
        headers: HeaderMap,
        body: impl Into<String>,
        url: impl Into<String>,
    ) -> Self {
        Self {
            status,
            headers,
            body: body.into(),
            url: url.into(),
        }
    }

    /// Returns the HTTP status code returned by Transbank.
    ///
    /// Compares directly with numeric status codes (for example `snapshot.status() == 400`).
    pub const fn status(&self) -> StatusCode {
        self.status
    }

    /// Returns all response headers returned by Transbank.
    ///
    /// Useful for inspecting `Content-Type` or diagnostic headers on error responses.
    pub const fn headers(&self) -> &HeaderMap {
        &self.headers
    }

    /// Returns the raw response body text.
    ///
    /// Contains the JSON payload or HTML error page returned by the server.
    pub fn body(&self) -> &str {
        &self.body
    }

    /// Returns the requested endpoint URL.
    ///
    /// Reflects the resolved URL with `{api_version}` substituted.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Attempts to deserialize the response body as a JSON value.
    ///
    /// Returns `None` when the body is empty or not valid JSON.
    pub fn json(&self) -> Option<serde_json::Value> {
        serde_json::from_str(&self.body).ok()
    }
}

/// Errors produced when communicating with Transbank or validating package configuration.
#[derive(Debug, thiserror::Error, Status)]
pub enum TransbankError {
    /// Transbank rejected the request with an HTTP 4xx status (other than `422`).
    #[error("{message}")]
    #[status(500)]
    Client {
        /// Error message extracted from Transbank's `error_message` field or raw body.
        message: String,
        /// The outgoing API request that caused the error, when available.
        api_request: Option<Box<ApiRequest>>,
        /// Snapshot of the HTTP response returned by Transbank.
        response: Option<Box<HttpResponseSnapshot>>,
    },

    /// Transbank returned an HTTP 5xx, unexpected 3xx redirect, or non-JSON/empty response.
    #[error("{message}")]
    #[status(500)]
    Server {
        /// Diagnostic error message describing the server failure.
        message: String,
        /// The outgoing API request that caused the error, when available.
        api_request: Option<Box<ApiRequest>>,
        /// Snapshot of the HTTP response returned by Transbank.
        response: Option<Box<HttpResponseSnapshot>>,
    },

    /// A network or connection failure prevented reaching Transbank.
    #[error("{message}")]
    #[status(500)]
    Network {
        /// Human-readable description (`"Could not establish connection with Transbank."`).
        message: String,
        /// The outgoing API request that could not be sent.
        api_request: Option<Box<ApiRequest>>,
        /// Underlying HTTP client connection error, if available.
        #[source]
        source: Option<Box<laravel::http::client::Error>>,
    },

    /// Any unexpected failure during Transbank communication.
    #[error("{message}")]
    #[status(500)]
    Unknown {
        /// Human-readable description (`"An error occurred when communicating with Transbank."`).
        message: String,
        /// The outgoing API request being processed when the error happened.
        api_request: Option<Box<ApiRequest>>,
        /// Underlying error cause, if available.
        #[source]
        source: Option<Arc<dyn StdError + Send + Sync>>,
    },

    /// Invalid package configuration detected at boot or runtime (such as emulator in production).
    #[error("{message}")]
    #[status(500)]
    InvalidConfiguration {
        /// Description of the configuration rule that was violated.
        message: String,
    },
}

impl TransbankError {
    /// Returns the syslog-equivalent severity level for this error.
    ///
    /// Client errors map to [`LogLevel::Error`]; all other errors map to [`LogLevel::Critical`].
    pub const fn log_level(&self) -> LogLevel {
        match self {
            Self::Client { .. } => LogLevel::Error,
            Self::Server { .. }
            | Self::Network { .. }
            | Self::Unknown { .. }
            | Self::InvalidConfiguration { .. } => LogLevel::Critical,
        }
    }

    /// Returns the outgoing [`ApiRequest`] attached to this error, if any.
    ///
    /// Mirrors PHP's `TransbankException::getApiRequest()`.
    pub fn api_request(&self) -> Option<&ApiRequest> {
        match self {
            Self::Client { api_request, .. }
            | Self::Server { api_request, .. }
            | Self::Network { api_request, .. }
            | Self::Unknown { api_request, .. } => api_request.as_deref(),
            Self::InvalidConfiguration { .. } => None,
        }
    }

    /// Returns the HTTP response snapshot attached to this error, if any.
    ///
    /// Present on [`Self::Client`] and [`Self::Server`]; always `None` on network errors.
    pub fn response(&self) -> Option<&HttpResponseSnapshot> {
        match self {
            Self::Client { response, .. } | Self::Server { response, .. } => response.as_deref(),
            Self::Network { .. } | Self::Unknown { .. } | Self::InvalidConfiguration { .. } => None,
        }
    }

    /// Returns whether this error is a [`Self::Client`] error.
    ///
    /// Use this predicate to branch on HTTP 4xx rejections without matching all fields.
    pub const fn is_client(&self) -> bool {
        matches!(self, Self::Client { .. })
    }

    /// Returns whether this error is a [`Self::Server`] error.
    ///
    /// Covers HTTP 5xx, 3xx redirects, empty bodies, and non-JSON responses.
    pub const fn is_server(&self) -> bool {
        matches!(self, Self::Server { .. })
    }

    /// Returns whether this error is a [`Self::Network`] error.
    ///
    /// Indicates timeouts, DNS failures, TLS errors, or unreachable hosts.
    pub const fn is_network(&self) -> bool {
        matches!(self, Self::Network { .. })
    }

    /// Returns whether this error is an [`Self::Unknown`] error.
    ///
    /// Covers malformed requests, decode failures, and unexpected transport errors.
    pub const fn is_unknown(&self) -> bool {
        matches!(self, Self::Unknown { .. })
    }
}
