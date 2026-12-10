//! Cache-backed storage and state models for local Webpay emulator transactions.

use laravel::cache::CacheManager;
use laravel::time::ToSpan;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Cache key prefix for emulated Webpay transactions.
const EMULATOR_PREFIX: &str = "transbank|emulator|";

/// Outcome selected on the local Webpay emulator form.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EmulatorResult {
    /// Approve the transaction (`response_code = 0`, `status = "AUTHORIZED"`).
    #[default]
    Approve,
    /// Reject the transaction (`response_code = -1`, `status = "FAILED"`).
    Reject,
    /// Simulate buyer cancellation (`TBK_TOKEN`, commit returns HTTP 422).
    Abort,
    /// Simulate form error (`token_ws` + `TBK_*`, commit returns HTTP 422).
    Fail,
}

impl EmulatorResult {
    /// Parses a form input string into an [`EmulatorResult`], defaulting to [`Self::Approve`].
    ///
    /// Unknown values safely fall back to approval so malformed form input never panics.
    pub fn from_input(value: Option<&str>) -> Self {
        match value.map(str::trim) {
            Some("reject") => Self::Reject,
            Some("abort") => Self::Abort,
            Some("fail") => Self::Fail,
            _ => Self::Approve,
        }
    }
}

/// HTTP return method used by the emulator to send the buyer back to `return_url`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReturnMethod {
    /// Match Transbank's default behavior (HTTP 303 GET redirect).
    #[default]
    Auto,
    /// Force HTTP 303 GET redirect.
    Get,
    /// Render an auto-submitting HTML POST form.
    Post,
}

impl ReturnMethod {
    /// Parses a form input string into a [`ReturnMethod`], defaulting to [`Self::Auto`].
    ///
    /// Accepts `"auto"`, `"get"`, and `"post"`.
    pub fn from_input(value: Option<&str>) -> Self {
        match value.map(str::trim) {
            Some("get") => Self::Get,
            Some("post") => Self::Post,
            _ => Self::Auto,
        }
    }
}

/// Query or form parameter name used to carry the primary token back to the commerce app.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TokenKey {
    /// Use `TBK_TOKEN` for aborted flows and `token_ws` for all other outcomes.
    #[default]
    Auto,
    /// Always send `token_ws`.
    TokenWs,
    /// Always send uppercase `TOKEN_WS`.
    TokenWsUpper,
    /// Always send `token`.
    Token,
}

impl TokenKey {
    /// Parses a form input string into a [`TokenKey`], defaulting to [`Self::Auto`].
    ///
    /// Accepts `"auto"`, `"token_ws"`, `"TOKEN_WS"`, and `"token"`.
    pub fn from_input(value: Option<&str>) -> Self {
        match value.map(str::trim) {
            Some("token_ws") => Self::TokenWs,
            Some("TOKEN_WS") => Self::TokenWsUpper,
            Some("token") => Self::Token,
            _ => Self::Auto,
        }
    }

    /// Resolves the wire parameter name for the chosen [`EmulatorResult`].
    ///
    /// Returns `"TBK_TOKEN"` on `Auto` + `Abort`, otherwise `"token_ws"` or the explicit override.
    pub const fn resolve(self, result: EmulatorResult) -> &'static str {
        match self {
            Self::Auto => match result {
                EmulatorResult::Abort => "TBK_TOKEN",
                _ => "token_ws",
            },
            Self::TokenWs => "token_ws",
            Self::TokenWsUpper => "TOKEN_WS",
            Self::Token => "token",
        }
    }
}

/// Controls whether `TBK_*` failure parameters are appended to the return callback.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TbkMode {
    /// Include `TBK_*` only on `Abort` and `Fail` outcomes.
    #[default]
    Auto,
    /// Always include `TBK_TOKEN`, `TBK_ORDEN_COMPRA`, and `TBK_ID_SESION`.
    All,
    /// Never append extra `TBK_*` parameters.
    None,
}

impl TbkMode {
    /// Parses a form input string into a [`TbkMode`], defaulting to [`Self::Auto`].
    ///
    /// Accepts `"auto"`, `"all"`, and `"none"`.
    pub fn from_input(value: Option<&str>) -> Self {
        match value.map(str::trim) {
            Some("all") => Self::All,
            Some("none") => Self::None,
            _ => Self::Auto,
        }
    }

    /// Returns whether `TBK_*` fields should be included for the given [`EmulatorResult`].
    ///
    /// Mirrors PHP `EmulatorController::returnParams()`.
    pub const fn should_include(self, result: EmulatorResult) -> bool {
        match self {
            Self::All => true,
            Self::None => false,
            Self::Auto => matches!(result, EmulatorResult::Abort | EmulatorResult::Fail),
        }
    }
}

/// Serialized state of an emulated Webpay transaction stored in cache.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EmulatedTransaction {
    /// Transaction amount supplied to `Webpay::create`.
    pub amount: f64,
    /// Buy order supplied to `Webpay::create`.
    pub buy_order: String,
    /// Session ID supplied to `Webpay::create`.
    pub session_id: String,
    /// Commerce return URL supplied to `Webpay::create`.
    pub return_url: String,
    /// Outcome selected by the developer on the emulator form, once submitted.
    pub result: Option<EmulatorResult>,
    /// Snapshot of the committed JSON response, saved after a 200 commit.
    pub committed: Option<Map<String, Value>>,
}

/// Cache repository wrapper holding emulated transactions for 5 minutes (`TTL = 300` seconds).
#[derive(Clone)]
pub struct Store {
    ttl_secs: i64,
}

impl Store {
    /// Default lifetime in seconds for emulated transactions in cache (5 minutes).
    pub const TTL: i64 = 300;

    /// Creates a new emulator [`Store`] with the default 300-second TTL.
    ///
    /// Reads and writes through the application's default cache store so tests stay isolated.
    pub const fn make() -> Self {
        Self {
            ttl_secs: Self::TTL,
        }
    }

    /// Formats the cache key for an emulated transaction token.
    ///
    /// Uses `"transbank|emulator|{token}"` to match `Laragear/Transbank`.
    pub fn cache_key(token: &str) -> String {
        format!("{EMULATOR_PREFIX}{token}")
    }

    /// Stores an [`EmulatedTransaction`] in the default cache store under `token`.
    ///
    /// Replaces any existing state for the same token and refreshes its 5-minute TTL.
    ///
    /// # Errors
    ///
    /// Returns an error if the default cache store fails to write the payload.
    pub async fn put(
        &self,
        cache: &CacheManager,
        token: &str,
        transaction: &EmulatedTransaction,
    ) -> laravel::Result<()> {
        let key = Self::cache_key(token);
        cache
            .default_store()?
            .put(&key, transaction, self.ttl_secs.seconds())
            .await
    }

    /// Retrieves an [`EmulatedTransaction`] from the default cache store by `token`.
    ///
    /// Returns `Ok(None)` when the token is unknown or has expired.
    ///
    /// # Errors
    ///
    /// Returns an error if the default cache store cannot be read or deserialized.
    pub async fn get(
        &self,
        cache: &CacheManager,
        token: &str,
    ) -> laravel::Result<Option<EmulatedTransaction>> {
        let key = Self::cache_key(token);
        cache.default_store()?.get(&key).await
    }
}

impl Default for Store {
    fn default() -> Self {
        Self::make()
    }
}
