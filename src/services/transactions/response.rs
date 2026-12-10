//! Redirect response returned after starting a Webpay transaction or Oneclick registration.

use std::fmt;

use laravel::http::{IntoResponse, Redirect, Response as HttpResponse};

/// Holds the token and gateway URL returned by Transbank when creating a flow.
///
/// Implements [`fmt::Display`] (formatting `{url}?{token_name}={token}`) and
/// [`IntoResponse`] (producing an external HTTP redirect directly from a route handler).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    token: String,
    url: String,
    token_name: String,
}

impl Response {
    /// Query parameter name expected by Webpay Plus when redirecting the user.
    pub const WEBPAY_TOKEN: &'static str = "token_ws";

    /// Query parameter name expected by Oneclick Mall when redirecting the user.
    pub const ONECLICK_TOKEN: &'static str = "TBK_TOKEN";

    /// Creates a redirect response with an explicit token query parameter name.
    ///
    /// Prefer [`Self::webpay`] or [`Self::oneclick`] unless overriding the token key.
    pub fn make(
        token: impl Into<String>,
        url: impl Into<String>,
        token_name: impl Into<String>,
    ) -> Self {
        Self {
            token: token.into(),
            url: url.into(),
            token_name: token_name.into(),
        }
    }

    /// Creates a Webpay Plus redirect response using [`Self::WEBPAY_TOKEN`].
    ///
    /// Redirects the customer to `url?token_ws=token`.
    pub fn webpay(token: impl Into<String>, url: impl Into<String>) -> Self {
        Self::make(token, url, Self::WEBPAY_TOKEN)
    }

    /// Creates a Oneclick Mall registration redirect response using [`Self::ONECLICK_TOKEN`].
    ///
    /// Redirects the customer to `url?TBK_TOKEN=token`.
    pub fn oneclick(token: impl Into<String>, url: impl Into<String>) -> Self {
        Self::make(token, url, Self::ONECLICK_TOKEN)
    }

    /// Returns the transaction or registration token issued by Transbank.
    ///
    /// Store or inspect this token before redirecting the customer.
    pub fn token(&self) -> &str {
        &self.token
    }

    /// Returns the base Transbank form URL without query parameters.
    ///
    /// Combine with [`Self::redirect_url`] (or `to_string()`) to include the token query string.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Returns the query parameter name used for the token (`"token_ws"` or `"TBK_TOKEN"`).
    ///
    /// Determines how [`Self::redirect_url`] formats the query string.
    pub fn token_name(&self) -> &str {
        &self.token_name
    }

    /// Formats the full gateway URL including the URL-encoded token query parameter.
    ///
    /// Appends `&` when the base URL already contains `?`, or `?` otherwise.
    pub fn redirect_url(&self) -> String {
        let query = serde_urlencoded::to_string([(&self.token_name, &self.token)])
            .unwrap_or_else(|_| format!("{}={}", self.token_name, self.token));
        let separator = if self.url.contains('?') { '&' } else { '?' };
        format!("{}{separator}{query}", self.url)
    }

    /// Builds a [`Redirect`] targeting the Transbank payment or registration page.
    ///
    /// Returns a `302 Found` redirect ready to return from any Laravel Rust handler.
    pub fn to_redirect(&self) -> Redirect {
        Redirect::to(self.redirect_url())
    }

    /// Builds an Inertia external location response (`409` with `X-Inertia-Location`).
    ///
    /// Use this inside Inertia handlers so the browser performs a full-page visit to Transbank.
    #[cfg(feature = "inertia")]
    pub fn to_inertia_location(&self) -> HttpResponse {
        laravel::inertia::location(self.redirect_url()).into_response()
    }
}

impl fmt::Display for Response {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.redirect_url())
    }
}

impl IntoResponse for Response {
    fn into_response(self) -> HttpResponse {
        self.to_redirect().into_response()
    }
}
