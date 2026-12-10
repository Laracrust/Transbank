//! Handler converting cookie-less Transbank POST failure callbacks into HTTP 303 GET redirects.

use laravel::http::{Redirect, Request, StatusCode};

use crate::http::params::{append_query_params, collect_request_params, extract_redirect_pairs};

/// Converts an incoming Transbank POST callback into an HTTP redirect carrying the callback params.
///
/// Extracts non-empty Transbank parameters (`token_ws`, `TOKEN_WS`, `token`, `TBK_TOKEN`,
/// `TBK_ID_SESION`, `TBK_ORDEN_COMPRA`, `url_webpay`) from the request and returns a redirect to
/// `destination` with status `status` (typically `303 See Other`).
///
/// # Errors
///
/// Aborts with HTTP `404` when no recognized Transbank parameters are present in the request.
pub fn redirect_failure(
    request: &Request,
    destination: &str,
    status: StatusCode,
) -> laravel::Result<Redirect> {
    let params = collect_request_params(request);
    let pairs = extract_redirect_pairs(&params);

    if pairs.is_empty() {
        laravel::abort!(404);
    }

    let base = destination.split('?').next().unwrap_or(destination);
    let target = append_query_params(base, &pairs);

    Ok(Redirect::to(target).status(status))
}
