//! Middleware converting Transbank cross-site POST callbacks into HTTP 303 GET redirects.

use laravel::http::{
    IntoResponse, Method, Middleware, Next, Redirect, Request, Response, StatusCode,
};

use crate::http::params::{append_query_params, collect_request_params, extract_redirect_pairs};

/// Converts an incoming Transbank `POST` callback into a `303 See Other` `GET` redirect.
///
/// Preserves `token_ws`, `TOKEN_WS`, `token`, `TBK_TOKEN`, `TBK_ID_SESION`, `TBK_ORDEN_COMPRA`,
/// and `url_webpay` as query parameters so the browser returns with its session cookie intact.
/// Non-POST requests continue untouched to the route handler.
#[derive(Debug, Clone)]
pub struct RedirectTransbankFailure {
    destination: Option<String>,
    status: StatusCode,
}

impl RedirectTransbankFailure {
    /// Creates middleware redirecting POST callbacks to the request's own URL with status `303`.
    ///
    /// Chain [`Self::to`] or [`Self::status`] to customize the target path or redirect code.
    pub const fn new() -> Self {
        Self {
            destination: None,
            status: StatusCode::SEE_OTHER,
        }
    }

    /// Sets an explicit destination path or URL for the converted GET redirect.
    ///
    /// When omitted, the middleware redirects back to `request.url()`.
    #[must_use]
    pub fn to(mut self, destination: impl Into<String>) -> Self {
        self.destination = Some(destination.into());
        self
    }

    /// Sets a custom HTTP redirect status code instead of the default `303 See Other`.
    ///
    /// Keep `303` unless a specific reverse proxy requires another redirect status.
    #[must_use]
    pub const fn status(mut self, status: StatusCode) -> Self {
        self.status = status;
        self
    }
}

impl Default for RedirectTransbankFailure {
    fn default() -> Self {
        Self::new()
    }
}

impl Middleware for RedirectTransbankFailure {
    /// Intercepts `POST` requests carrying Transbank parameters and redirects with `GET`.
    ///
    /// Passes all non-POST requests straight through to `next`.
    ///
    /// # Errors
    ///
    /// Returns an error if reading the POST request body fails.
    async fn handle(&self, mut request: Request, next: Next) -> laravel::Result<Response> {
        if *request.method() != Method::POST {
            return Ok(next.run(request).await);
        }

        request.load_input().await?;
        let params = collect_request_params(&request);
        let pairs = extract_redirect_pairs(&params);

        let base_target = match &self.destination {
            Some(dest) => dest.clone(),
            None => request.full_url(),
        };
        let target = append_query_params(&base_target, &pairs);

        Ok(Redirect::to(target).status(self.status).into_response())
    }
}
