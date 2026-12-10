//! Middleware verifying that incoming Transbank return callbacks carry a known single-use token.

use laravel::cache::CacheManager;
use laravel::http::{Middleware, Next, Request, Response};

use crate::config::TransbankConfig;
use crate::http::params::collect_request_params;
use crate::listeners::protect_cache_key;

/// Rejects return requests that lack a Transbank token or present an unknown/replayed token.
///
/// Attach this middleware to your Webpay or Oneclick return route:
///
/// ```no_run
/// use laracrust_transbank::ProtectTransaction;
/// use laravel::routing::Router;
///
/// # async fn confirm() -> &'static str { "ok" }
/// fn routes(route: &mut Router) {
///     route.get("/payment/confirm", confirm).middleware(ProtectTransaction);
/// }
/// ```
///
/// When `TransbankConfig::protect.enabled` is `false`, any request carrying `token_ws`,
/// `TBK_TOKEN`, or `token` passes, while tokenless requests abort with HTTP `404`. When enabled,
/// the token is atomically pulled from the configured cache store so replays abort with `404`.
#[derive(Debug, Clone, Copy, Default)]
pub struct ProtectTransaction;

impl Middleware for ProtectTransaction {
    /// Checks the incoming request token before passing control to `next`.
    ///
    /// Loads the request body when present so both GET and POST Transbank callbacks work.
    ///
    /// # Errors
    ///
    /// Aborts with HTTP `404` when no token is present or when cache protection rejects the token.
    async fn handle(&self, mut request: Request, next: Next) -> laravel::Result<Response> {
        request.load_input().await?;

        let allowed = request_comes_from_transbank(&request).await?;
        laravel::abort_unless(allowed, 404)?;

        Ok(next.run(request).await)
    }
}

/// Validates the Transbank token carried by `request` against protection configuration and cache.
async fn request_comes_from_transbank(request: &Request) -> laravel::Result<bool> {
    let params = collect_request_params(request);
    let token = params
        .get("token_ws")
        .or_else(|| params.get("TBK_TOKEN"))
        .or_else(|| params.get("token"));

    let Some(token) = token else {
        return Ok(false);
    };

    let config = laravel::config().section::<TransbankConfig>().clone();
    if !config.protect.enabled {
        return Ok(true);
    }

    let cache = laravel::resolve::<CacheManager>().await?;
    let repo = match config.protect.store.as_deref() {
        Some(store_name) => cache.store(store_name)?,
        None => cache.default_store()?,
    };

    let key = protect_cache_key(&config.protect.prefix, token);
    let found: Option<bool> = repo.pull(&key).await?;
    Ok(found.unwrap_or(false))
}
