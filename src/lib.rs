//! Integrate Transbank Webpay Plus and Oneclick Mall payments in Laravel Rust.
//!
//! Register [`TransbankServiceProvider`] in `Application::configure().with_providers(..)` to wire
//! [`Webpay`], [`Oneclick`], [`WebpayRequest`], [`ProtectTransaction`], [`RouteRedirect`], events,
//! and the optional local Webpay emulator.
//!
//! ```no_run
//! use laracrust_transbank::prelude::*;
//! use laravel::Application;
//!
//! Application::configure().with_providers(|providers| {
//!     providers.add(TransbankServiceProvider);
//! });
//! ```

pub mod api_request;
pub mod config;
pub mod error;
pub mod events;
pub mod http;
pub mod listeners;
pub mod provider;
pub mod route_redirect;
pub mod services;

pub use api_request::ApiRequest;
pub use config::{
    CredentialsConfig, EmulatorConfig, EmulatorLocale, HttpConfig, INTEGRATION_ENDPOINT,
    INTEGRATION_SECRET, ONECLICK_INTEGRATION_CHILD_KEY, ONECLICK_INTEGRATION_CHILD_KEY_ALTERNATIVE,
    ONECLICK_INTEGRATION_KEY, PRODUCTION_ENDPOINT, PRODUCTION_ENV, ProtectConfig,
    ServiceCredentials, TransbankConfig, TransbankEnvironment, VERSION, WEBPAY_INTEGRATION_KEY,
};
pub use error::{HttpResponseSnapshot, LogLevel, TransbankError};
pub use http::{ApiResponse, Client, ProtectTransaction, RedirectTransbankFailure, WebpayRequest};
pub use provider::TransbankServiceProvider;
pub use route_redirect::RouteRedirect;
pub use services::oneclick::facade as oneclick;
pub use services::webpay::facade as webpay;
pub use services::{Detail, Oneclick, Response, Transaction, TransactionDetailed, Webpay};

/// Common imports for integrating Webpay Plus and Oneclick Mall in Laravel Rust handlers.
pub mod prelude {
    pub use crate::api_request::ApiRequest;
    pub use crate::config::{TransbankConfig, TransbankEnvironment};
    pub use crate::error::TransbankError;
    pub use crate::http::{Client, ProtectTransaction, RedirectTransbankFailure, WebpayRequest};
    pub use crate::provider::TransbankServiceProvider;
    pub use crate::route_redirect::RouteRedirect;
    pub use crate::services::{
        Detail, Oneclick, Response, Transaction, TransactionDetailed, Webpay,
    };
    pub use crate::{oneclick, webpay};
}
