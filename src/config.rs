//! Package configuration and default integration credentials for Transbank services.

use std::collections::BTreeMap;

use laravel::config::Env;

/// Package version sent in the HTTP `User-Agent` header.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Name of the production Transbank environment.
pub const PRODUCTION_ENV: &str = "production";

/// Shared API secret provided by Transbank for the integration environment.
pub const INTEGRATION_SECRET: &str =
    "579B532A7440BB0C9079DED94D31EA1615BACEB56610332264630D42D0A36B1C";

/// Default Webpay Plus integration commerce code.
pub const WEBPAY_INTEGRATION_KEY: &str = "597055555532";

/// Default Oneclick Mall parent integration commerce code.
pub const ONECLICK_INTEGRATION_KEY: &str = "597055555541";

/// Default Oneclick Mall primary child store integration commerce code.
pub const ONECLICK_INTEGRATION_CHILD_KEY: &str = "597055555542";

/// Default Oneclick Mall secondary child store integration commerce code.
pub const ONECLICK_INTEGRATION_CHILD_KEY_ALTERNATIVE: &str = "597055555543";

/// Base URL for live Transbank production API calls.
pub const PRODUCTION_ENDPOINT: &str = "https://webpay3g.transbank.cl/";

/// Base URL for Transbank integration sandbox API calls.
pub const INTEGRATION_ENDPOINT: &str = "https://webpay3gint.transbank.cl/";

/// Target Transbank API environment.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TransbankEnvironment {
    /// Integration sandbox (`https://webpay3gint.transbank.cl/`).
    #[default]
    Integration,
    /// Production gateway (`https://webpay3g.transbank.cl/`).
    Production,
}

impl TransbankEnvironment {
    /// Parses an environment string into a [`TransbankEnvironment`].
    ///
    /// Returns [`Self::Production`] only when the value matches `"production"` case-insensitively;
    /// every other value resolves to [`Self::Integration`].
    pub fn from_str_value(value: &str) -> Self {
        if value.trim().eq_ignore_ascii_case(PRODUCTION_ENV) {
            Self::Production
        } else {
            Self::Integration
        }
    }

    /// Returns whether this environment targets the production Transbank servers.
    ///
    /// Use this check to guard integration-only behavior such as the local emulator.
    pub const fn is_production(self) -> bool {
        matches!(self, Self::Production)
    }

    /// Returns whether this environment targets the integration sandbox rather than production.
    ///
    /// Negation pair of [`Self::is_production`].
    pub const fn is_not_production(self) -> bool {
        !self.is_production()
    }

    /// Returns the base URL for outgoing Transbank REST API calls in this environment.
    ///
    /// Trailing slash is always included so relative endpoint paths join cleanly.
    pub const fn base_url(self) -> &'static str {
        match self {
            Self::Production => PRODUCTION_ENDPOINT,
            Self::Integration => INTEGRATION_ENDPOINT,
        }
    }
}

/// Language used by the local Webpay emulator HTML views.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum EmulatorLocale {
    /// English labels.
    #[default]
    En,
    /// Spanish labels.
    Es,
}

impl EmulatorLocale {
    /// Parses a locale code (such as `"en"`, `"es"`, or `"es-CL"`) into an [`EmulatorLocale`].
    ///
    /// Any string beginning with `"es"` selects Spanish; all other values default to English.
    pub fn from_code(value: &str) -> Self {
        let lower = value.trim().to_ascii_lowercase();
        if lower == "es" || lower.starts_with("es-") || lower.starts_with("es_") {
            Self::Es
        } else {
            Self::En
        }
    }

    /// Returns the two-letter HTML `lang` attribute value for this locale.
    ///
    /// Used in the rendered `<html lang="...">` tag of the emulator page.
    pub const fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Es => "es",
        }
    }
}

/// Commerce key and API secret pair for a single Transbank service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceCredentials {
    /// Commerce code sent in the `Tbk-Api-Key-Id` header.
    pub key: String,
    /// API secret sent in the `Tbk-Api-Key-Secret` header.
    pub secret: String,
}

impl ServiceCredentials {
    /// Builds a credential pair from a commerce key and API secret.
    ///
    /// Neither value is validated until sent to Transbank so custom integration keys work.
    pub fn make(key: impl Into<String>, secret: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            secret: secret.into(),
        }
    }
}

/// Credential sets for Webpay, Oneclick, and any custom named services.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CredentialsConfig {
    /// Credentials for Webpay Plus requests.
    pub webpay: ServiceCredentials,
    /// Credentials for Oneclick Mall requests.
    pub oneclick: ServiceCredentials,
    /// Additional named service credentials for custom or test services.
    pub custom: BTreeMap<String, ServiceCredentials>,
}

impl CredentialsConfig {
    /// Looks up the credentials for the given Transbank service name.
    ///
    /// Resolves `"webpay"` and `"oneclick"` directly, then falls back to [`Self::custom`].
    pub fn for_service(&self, service: &str) -> Option<&ServiceCredentials> {
        match service {
            "webpay" => Some(&self.webpay),
            "oneclick" => Some(&self.oneclick),
            other => self.custom.get(other),
        }
    }
}

impl Default for CredentialsConfig {
    fn default() -> Self {
        Self {
            webpay: ServiceCredentials::make(WEBPAY_INTEGRATION_KEY, INTEGRATION_SECRET),
            oneclick: ServiceCredentials::make(ONECLICK_INTEGRATION_KEY, INTEGRATION_SECRET),
            custom: BTreeMap::new(),
        }
    }
}

/// HTTP transport settings for outgoing Transbank API requests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpConfig {
    /// Per-attempt request timeout in seconds.
    pub timeout_secs: u64,
    /// Maximum attempts for retryable endpoints (never applied to `/refunds` or `/capture`).
    pub retries: u32,
}

impl Default for HttpConfig {
    fn default() -> Self {
        Self {
            timeout_secs: 10,
            retries: 3,
        }
    }
}

/// Configuration for the local Webpay emulator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmulatorConfig {
    /// Enables local Webpay emulation. Must remain `false` in production.
    pub enabled: bool,
    /// URI path where emulator GET/POST routes are mounted (default `"transbank/emulator"`).
    pub path: String,
    /// Default UI language for the emulator form (`En` or `Es`).
    pub locale: EmulatorLocale,
}

impl Default for EmulatorConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            path: "transbank/emulator".to_owned(),
            locale: EmulatorLocale::En,
        }
    }
}

/// Configuration for single-use token cache protection (`ProtectTransaction` middleware).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtectConfig {
    /// Enables caching issued tokens and verifying them on return callbacks.
    pub enabled: bool,
    /// Optional cache store name; `None` uses the application's default cache store.
    pub store: Option<String>,
    /// Cache key prefix placed before `|{token}` (default `"transbank|token"`).
    pub prefix: String,
    /// Cache lifetime in seconds for stored transaction tokens (default `300`).
    pub ttl_secs: i64,
}

impl Default for ProtectConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            store: None,
            prefix: "transbank|token".to_owned(),
            ttl_secs: 300,
        }
    }
}

/// Top-level configuration section for `laracrust-transbank`.
///
/// Register [`TransbankServiceProvider`](crate::TransbankServiceProvider) to populate this section
/// from environment variables and override individual fields inside `Application::configure().with_config(...)`:
///
/// ```no_run
/// use laracrust_transbank::{TransbankConfig, TransbankServiceProvider};
/// use laravel::Application;
///
/// Application::configure()
///     .with_providers(|providers| {
///         providers.add(TransbankServiceProvider);
///     })
///     .with_config(|config, _| {
///         config.section_mut::<TransbankConfig>().protect.enabled = true;
///     });
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TransbankConfig {
    /// Target Transbank environment (`Integration` or `Production`).
    pub environment: TransbankEnvironment,
    /// Outgoing HTTP timeout and retry settings.
    pub http: HttpConfig,
    /// Per-service API keys and secrets.
    pub credentials: CredentialsConfig,
    /// Local Webpay emulator settings.
    pub emulator: EmulatorConfig,
    /// Single-use return token cache protection settings.
    pub protect: ProtectConfig,
    /// When `true`, [`WebpayRequest`](crate::WebpayRequest) validates token shapes on extraction.
    pub validate_webpay_requests: bool,
}

impl TransbankConfig {
    /// Builds a [`TransbankConfig`] by reading standard Transbank environment variables.
    ///
    /// Reads `TRANSBANK_ENV`, `WEBPAY_KEY`, `WEBPAY_SECRET`, `ONECLICK_KEY`, `ONECLICK_SECRET`,
    /// `TRANSBANK_EMULATOR`, `TRANSBANK_EMULATOR_PATH`, `TRANSBANK_EMULATOR_LOCALE`,
    /// `TRANSBANK_PROTECT`, and `TRANSBANK_PROTECT_CACHE`, falling back to integration defaults.
    pub fn from_env(env: &Env) -> Self {
        let mut config = Self::default();

        if let Some(environment) = env.get::<String>("TRANSBANK_ENV") {
            config.environment = TransbankEnvironment::from_str_value(&environment);
        }

        if let Some(key) = env.get::<String>("WEBPAY_KEY")
            && !key.is_empty()
        {
            config.credentials.webpay.key = key;
        }
        if let Some(secret) = env.get::<String>("WEBPAY_SECRET")
            && !secret.is_empty()
        {
            config.credentials.webpay.secret = secret;
        }
        if let Some(key) = env.get::<String>("ONECLICK_KEY")
            && !key.is_empty()
        {
            config.credentials.oneclick.key = key;
        }
        if let Some(secret) = env.get::<String>("ONECLICK_SECRET")
            && !secret.is_empty()
        {
            config.credentials.oneclick.secret = secret;
        }

        if let Some(enabled) = env.get::<bool>("TRANSBANK_EMULATOR") {
            config.emulator.enabled = enabled;
        }
        if let Some(path) = env.get::<String>("TRANSBANK_EMULATOR_PATH")
            && !path.trim().is_empty()
        {
            config.emulator.path = path;
        }
        if let Some(locale) = env.get::<String>("TRANSBANK_EMULATOR_LOCALE")
            && !locale.trim().is_empty()
        {
            config.emulator.locale = EmulatorLocale::from_code(&locale);
        }

        if let Some(enabled) = env.get::<bool>("TRANSBANK_PROTECT") {
            config.protect.enabled = enabled;
        }
        if let Some(store) = env.get::<String>("TRANSBANK_PROTECT_CACHE")
            && !store.trim().is_empty()
        {
            config.protect.store = Some(store);
        }

        config
    }

    /// Returns the normalized emulator path without leading or trailing slashes.
    ///
    /// Falls back to `"transbank/emulator"` if the configured path is blank.
    pub fn emulator_path(&self) -> &str {
        let trimmed = self.emulator.path.trim_matches('/');
        if trimmed.is_empty() {
            "transbank/emulator"
        } else {
            trimmed
        }
    }
}
