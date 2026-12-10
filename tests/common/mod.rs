//! Shared test application factories for `laracrust-transbank` integration suites.

#![allow(dead_code)]

use laracrust_transbank::{TransbankConfig, TransbankServiceProvider};
use laravel::Application;
use laravel::foundation::ApplicationBuilder;

/// Returns a test `ApplicationBuilder` with [`TransbankServiceProvider`] registered.
pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(TransbankServiceProvider);
        })
}

/// Builds a default test `Application` with integration credentials and emulator disabled.
pub fn create() -> Application {
    configure().create()
}

/// Builds a test `Application` with the local Webpay emulator enabled.
pub fn create_with_emulator() -> Application {
    configure()
        .with_config(|config, _| {
            config.section_mut::<TransbankConfig>().emulator.enabled = true;
        })
        .create()
}

/// Builds a test `Application` with single-use token cache protection enabled.
pub fn create_with_protect() -> Application {
    configure()
        .with_config(|config, _| {
            config.section_mut::<TransbankConfig>().protect.enabled = true;
        })
        .create()
}
