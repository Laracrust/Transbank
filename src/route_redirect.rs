//! Route builder for cookie-less Transbank POST failure callbacks.

use std::sync::Arc;

use laravel::http::middleware::PreventRequestForgery;
use laravel::http::{Redirect, Request, StatusCode};
use laravel::routing::{Route, Router};
use laravel::session::StartSession;

use crate::http::controllers::failure_redirect::redirect_failure;

/// Registers a cookie-less `POST` route that redirects Transbank failure callbacks to a `GET` route.
///
/// Transbank sometimes posts back to your `return_url` on user cancellation or form errors. Cross-site
/// `POST` requests arrive without `SameSite=Lax` session cookies and fail CSRF checks. Registering
/// a [`RouteRedirect`] route excludes [`StartSession`] and [`PreventRequestForgery`] and bounces
/// the browser via HTTP `303 See Other` with the Transbank query parameters intact:
///
/// ```no_run
/// use laracrust_transbank::RouteRedirect;
/// use laravel::routing::Router;
///
/// # async fn confirm() -> &'static str { "ok" }
/// fn web(route: &mut Router) {
///     route.get("/payment/confirm", confirm);
///     RouteRedirect::register(route, "/payment/confirm");
/// }
/// ```
pub struct RouteRedirect;

impl RouteRedirect {
    /// Registers a `POST` failure redirect on `path` bouncing back to `path` with HTTP `303`.
    ///
    /// Excludes [`StartSession`] and [`PreventRequestForgery`] so cross-site Transbank POSTs never
    /// fail CSRF validation.
    pub fn register<'a>(route: &'a mut Router, path: &str) -> &'a mut Route {
        Self::with_status(route, path, path, StatusCode::SEE_OTHER)
    }

    /// Registers a `POST` failure redirect on `path` bouncing to a custom `destination` with HTTP `303`.
    ///
    /// Use this when failure returns should land on a dedicated page (for example `"/payment/failed"`).
    pub fn to<'a>(route: &'a mut Router, path: &str, destination: &str) -> &'a mut Route {
        Self::with_status(route, path, destination, StatusCode::SEE_OTHER)
    }

    /// Registers a `POST` failure redirect on `path` targeting `destination` with a custom `status`.
    ///
    /// Excludes [`StartSession`] and [`PreventRequestForgery`] on the registered `POST` route.
    pub fn with_status<'a>(
        route: &'a mut Router,
        path: &str,
        destination: &str,
        status: StatusCode,
    ) -> &'a mut Route {
        let target = Arc::<str>::from(destination);
        route
            .post(path, move |request: Request| {
                let target = Arc::clone(&target);
                async move { handle_failure_redirect(request, &target, status) }
            })
            .without_middleware::<PreventRequestForgery>()
            .without_middleware::<StartSession>()
    }
}

fn handle_failure_redirect(
    request: Request,
    destination: &str,
    status: StatusCode,
) -> laravel::Result<Redirect> {
    redirect_failure(&request, destination, status)
}
