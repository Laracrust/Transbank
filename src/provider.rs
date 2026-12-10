//! Laravel Rust service provider wiring Transbank config, services, listeners, views, and emulator.

use std::sync::Arc;

use laravel::cache::CacheManager;
use laravel::config::{Config, Env};
use laravel::container::{Container, Registrar};
use laravel::foundation::ServiceProvider;

use crate::config::TransbankConfig;
use crate::error::TransbankError;
use crate::http::client::Client;
use crate::http::controllers::emulator as emulator_controller;
use crate::http::emulator::{FakeResponses, Store};
use crate::listeners::{save_transaction_token_for_oneclick, save_transaction_token_for_webpay};
use crate::services::{Oneclick, Webpay};

/// Registers [`TransbankConfig`], [`Client`], [`Webpay`], [`Oneclick`], views, protection
/// listeners, and local emulator routes with a Laravel Rust application.
///
/// Add this provider through `Application::configure().with_providers(..)`:
///
/// ```no_run
/// use laracrust_transbank::TransbankServiceProvider;
/// use laravel::Application;
///
/// Application::configure().with_providers(|providers| {
///     providers.add(TransbankServiceProvider);
/// });
/// ```
pub struct TransbankServiceProvider;

impl ServiceProvider for TransbankServiceProvider {
    /// Populates [`TransbankConfig`] from environment variables before `with_config` runs.
    ///
    /// Applications can override individual fields afterward using
    /// `config.section_mut::<TransbankConfig>()`.
    fn config(&self, config: &mut Config, env: &Env) {
        config.set(TransbankConfig::from_env(env));
    }

    /// Binds Transbank services, embedded emulator views, token protection listeners, and emulator routes.
    ///
    /// Reads the finalized [`TransbankConfig`] so overrides made in `with_config` control whether
    /// token protection listeners and local emulator routes are mounted.
    fn register(&self, app: &mut Registrar) {
        app.views()
            .namespace("transbank", laravel::embed!("resources/views"));

        let transbank_config = app.config().section::<TransbankConfig>().clone();
        let is_production = app.config().app.env.is_production();
        let emulator_active = transbank_config.emulator.enabled && !is_production;

        if emulator_active {
            app.singleton(async |_app| Ok(Store::make()));

            let emulator_uri = format!("/{}", transbank_config.emulator_path());
            app.routing().routes(move |route| {
                route.get(&emulator_uri, emulator_controller::show);
                route.post(&emulator_uri, emulator_controller::submit);
            });
        }

        app.singleton(async move |app| {
            let config = app.config().section::<TransbankConfig>().clone();
            let emulator = if config.emulator.enabled && !app.config().app.env.is_production() {
                let store = app.resolve::<Store>().await?;
                let cache = app.resolve::<CacheManager>().await?;
                Some(Arc::new(FakeResponses::make(
                    (*store).clone(),
                    cache,
                    config.clone(),
                )))
            } else {
                None
            };

            Ok(Client::make(config, emulator))
        });

        app.singleton(async |app| {
            let client = app.resolve::<Client>().await?;
            Ok(Webpay::make(client))
        });

        app.singleton(async |app| {
            let client = app.resolve::<Client>().await?;
            Ok(Oneclick::make(client))
        });

        if transbank_config.protect.enabled {
            app.events()
                .listen_at_dispatch(save_transaction_token_for_webpay)
                .listen_at_dispatch(save_transaction_token_for_oneclick);
        }
    }

    /// Rejects booting when the local Webpay emulator is enabled in production.
    ///
    /// Prevents accidentally serving fake payment confirmations in live environments.
    ///
    /// # Errors
    ///
    /// Returns [`TransbankError::InvalidConfiguration`] when `emulator.enabled` is `true` and
    /// `APP_ENV` is `production`.
    async fn boot(&self, app: &Container) -> laravel::Result<()> {
        let config = app.config().section::<TransbankConfig>();
        if config.emulator.enabled && app.config().app.env.is_production() {
            return Err(TransbankError::InvalidConfiguration {
                message: "Transbank Emulator should be disabled on production.".to_owned(),
            }
            .into());
        }

        Ok(())
    }
}
