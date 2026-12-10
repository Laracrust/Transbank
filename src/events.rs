//! Lifecycle events dispatched before and after Webpay Plus and Oneclick Mall API calls.

use laravel::event::Event;

use crate::api_request::ApiRequest;
use crate::services::transactions::{Response, Transaction, TransactionDetailed};

/// Dispatched before sending a Webpay `create` or `refund` request to Transbank.
///
/// Runs immediately at dispatch so listeners may modify [`Self::api_request`] attributes (such as
/// `session_id`) before the HTTP request leaves the application.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct TransactionCreating {
    /// Outgoing API request payload; mutable through interior mutability methods.
    pub api_request: ApiRequest,
}

/// Dispatched after Webpay creates a transaction and returns a token and redirect URL.
///
/// Listened to by [`crate::listeners::save_transaction_token_for_webpay`] when token protection is
/// enabled.
#[derive(Debug, Clone, Event)]
pub struct TransactionCreated {
    /// Outgoing API request payload that initiated the transaction.
    pub api_request: ApiRequest,
    /// Redirect response containing the issued token and Webpay form URL.
    pub response: Response,
}

/// Dispatched after Webpay completes a `commit`, `refund`, or `capture` request.
///
/// Carries the parsed [`Transaction`] regardless of whether the issuer approved or rejected it.
#[derive(Debug, Clone, Event)]
pub struct TransactionCompleted {
    /// Outgoing API request payload sent to Transbank.
    pub api_request: ApiRequest,
    /// Resulting transaction payload returned by Transbank.
    pub transaction: Transaction,
}

/// Dispatched before starting a Oneclick card inscription (`register`).
///
/// Runs immediately at dispatch so listeners may inspect or adjust [`Self::api_request`].
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct RegistrationStarting {
    /// Outgoing API request payload for the inscription.
    pub api_request: ApiRequest,
}

/// Dispatched after Oneclick starts a card inscription and returns a token and URL.
///
/// Listened to by [`crate::listeners::save_transaction_token_for_oneclick`] when token protection
/// is enabled.
#[derive(Debug, Clone, Event)]
pub struct RegistrationStarted {
    /// Outgoing API request payload that initiated the inscription.
    pub api_request: ApiRequest,
    /// Redirect response containing the issued `TBK_TOKEN` and form URL.
    pub response: Response,
}

/// Dispatched before confirming a Oneclick card inscription (`confirm`).
///
/// Runs immediately at dispatch before the `PUT /inscriptions/{token}` request is sent.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct RegistrationFinishing {
    /// Outgoing API request payload for the confirmation.
    pub api_request: ApiRequest,
}

/// Dispatched after Oneclick confirms a card inscription and returns the `tbk_user`.
///
/// Inspect [`Self::transaction`] to persist the enrolled card token.
#[derive(Debug, Clone, Event)]
pub struct RegistrationFinished {
    /// Outgoing API request payload for the confirmation.
    pub api_request: ApiRequest,
    /// Confirmation result containing `tbk_user`, `card_type`, and masked `card_number`.
    pub transaction: Transaction,
}

/// Dispatched before deleting a Oneclick card inscription (`delete`).
///
/// Runs immediately at dispatch before the `DELETE /inscriptions` request is sent.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct RegistrationDeleting {
    /// Outgoing API request payload containing `tbk_user` and `username`.
    pub api_request: ApiRequest,
}

/// Dispatched after Oneclick deletes a card inscription (`204 No Content`).
///
/// Confirms that the enrolled card has been removed on Transbank's side.
#[derive(Debug, Clone, Event)]
pub struct RegistrationDeleted {
    /// Outgoing API request payload sent for deletion.
    pub api_request: ApiRequest,
}

/// Dispatched before charging a Oneclick Mall transaction (`commit`).
///
/// Runs immediately at dispatch so listeners may inspect or adjust child details.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct TransactionDetailedCharging {
    /// Outgoing API request payload containing `tbk_user`, `username`, `buy_order`, and `details`.
    pub api_request: ApiRequest,
}

/// Dispatched after Oneclick Mall responds to a charge (`commit`).
///
/// Use [`TransactionDetailed::is_all_successful`] to verify every child store succeeded.
#[derive(Debug, Clone, Event)]
pub struct TransactionDetailedCharged {
    /// Outgoing API request payload sent to Transbank.
    pub api_request: ApiRequest,
    /// Detailed multi-store charge result returned by Transbank.
    pub transaction: TransactionDetailed,
}

/// Dispatched before querying the status of a Oneclick Mall transaction (`status`).
///
/// Runs immediately at dispatch with the target `buy_order`.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct TransactionDetailedRetrieving {
    /// Outgoing API request metadata for the status query.
    pub api_request: ApiRequest,
    /// Parent buy order being queried.
    pub buy_order: String,
}

/// Dispatched after retrieving the status of a Oneclick Mall transaction (`status`).
///
/// Carries the current multi-store status snapshot returned by Transbank.
#[derive(Debug, Clone, Event)]
pub struct TransactionDetailedRetrieved {
    /// Outgoing API request metadata for the status query.
    pub api_request: ApiRequest,
    /// Detailed transaction status returned by Transbank.
    pub transaction: TransactionDetailed,
}

/// Dispatched before refunding a Oneclick Mall child transaction (`refund`).
///
/// Runs immediately at dispatch before the non-retried refund request is sent.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct TransactionDetailedRefunding {
    /// Outgoing API request payload containing `buy_order`, `commerce_code`, `detail_buy_order`,
    /// and `amount`.
    pub api_request: ApiRequest,
}

/// Dispatched after refunding a Oneclick Mall child transaction (`refund`).
///
/// Carries the reversal or nullification response from Transbank.
#[derive(Debug, Clone, Event)]
pub struct TransactionDetailedRefunded {
    /// Outgoing API request payload sent to Transbank.
    pub api_request: ApiRequest,
    /// Refund result returned by Transbank.
    pub transaction: TransactionDetailed,
}

/// Dispatched before capturing a deferred Oneclick Mall child transaction (`capture`).
///
/// Runs immediately at dispatch before the non-retried capture request is sent.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct TransactionDetailedCapturing {
    /// Outgoing API request payload containing `commerce_code`, `buy_order`, `capture_amount`,
    /// and `authorization_code`.
    pub api_request: ApiRequest,
}

/// Dispatched after capturing a deferred Oneclick Mall child transaction (`capture`).
///
/// Carries the capture confirmation returned by Transbank.
#[derive(Debug, Clone, Event)]
pub struct TransactionDetailedCaptured {
    /// Outgoing API request payload sent to Transbank.
    pub api_request: ApiRequest,
    /// Capture result returned by Transbank.
    pub transaction: TransactionDetailed,
}
