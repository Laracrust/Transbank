//! Event listeners that store issued Transbank tokens for replay protection.

use laravel::cache::CacheManager;
use laravel::config::Section;
use laravel::container::Inject;
use laravel::event::Event;
use laravel::time::ToSpan;

use crate::config::TransbankConfig;
use crate::events::{RegistrationStarted, TransactionCreated};

/// Stores a newly issued Webpay token in the configured protection cache store.
///
/// Registered automatically by [`TransbankServiceProvider`](crate::TransbankServiceProvider) when
/// `config.protect.enabled` is `true`, using `listen_at_dispatch` so the token is cached before
/// redirecting the customer even inside a database transaction.
///
/// # Errors
///
/// Returns an error if the configured cache store is undefined or the write fails.
pub async fn save_transaction_token_for_webpay(
    event: Event<TransactionCreated>,
    config: Section<TransbankConfig>,
    cache: Inject<CacheManager>,
) -> laravel::Result<()> {
    store_token(&config, &cache, event.response.token()).await
}

/// Stores a newly issued Oneclick inscription token in the configured protection cache store.
///
/// Registered automatically by [`TransbankServiceProvider`](crate::TransbankServiceProvider) when
/// `config.protect.enabled` is `true`.
///
/// # Errors
///
/// Returns an error if the configured cache store is undefined or the write fails.
pub async fn save_transaction_token_for_oneclick(
    event: Event<RegistrationStarted>,
    config: Section<TransbankConfig>,
    cache: Inject<CacheManager>,
) -> laravel::Result<()> {
    store_token(&config, &cache, event.response.token()).await
}

/// Formats the cache key used to store and verify a single-use Transbank token.
///
/// Uses `{prefix}|{token}` so protection entries never collide with emulator or app keys.
pub fn protect_cache_key(prefix: &str, token: &str) -> String {
    format!("{prefix}|{token}")
}

/// Resolves the protection cache repository and writes `true` under the token key.
async fn store_token(
    config: &TransbankConfig,
    cache: &CacheManager,
    token: &str,
) -> laravel::Result<()> {
    let repo = match config.protect.store.as_deref() {
        Some(store_name) => cache.store(store_name)?,
        None => cache.default_store()?,
    };
    let key = protect_cache_key(&config.protect.prefix, token);
    repo.put(&key, true, config.protect.ttl_secs.seconds())
        .await
}
