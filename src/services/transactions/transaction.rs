//! Single Transbank transaction or registration result DTO.

use serde::ser::SerializeMap;
use serde::{Serialize, Serializer};
use serde_json::{Map, Value};

/// Represents a committed, queried, refunded, or captured Transbank transaction.
///
/// Stores the raw JSON attributes returned by Transbank alongside typed accessors and
/// [`Self::is_successful`] verification rules matching `Laragear/Transbank`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transaction {
    service: String,
    action: String,
    attributes: Map<String, Value>,
}

impl Transaction {
    /// Transaction was authorized by the issuer.
    pub const STATUS_AUTHORIZED: &'static str = "AUTHORIZED";

    /// Transaction was completely nullified.
    pub const STATUS_NULLIFIED: &'static str = "NULLIFIED";

    /// Transaction was reversed on the same day.
    pub const STATUS_REVERSED: &'static str = "REVERSED";

    /// Transaction was partially nullified.
    pub const STATUS_PARTIALLY_NULLIFIED: &'static str = "PARTIALLY_NULLIFIED";

    /// Deferred transaction was captured.
    pub const STATUS_CAPTURED: &'static str = "CAPTURED";

    /// Transaction failed authorization or validation.
    pub const STATUS_FAILED: &'static str = "FAILED";

    /// Creates a new [`Transaction`] from a service name, action name, and JSON attributes.
    ///
    /// Keeps all returned attributes intact so arbitrary Transbank fields remain accessible.
    pub fn make(
        service: impl Into<String>,
        action: impl Into<String>,
        attributes: Map<String, Value>,
    ) -> Self {
        Self {
            service: service.into(),
            action: action.into(),
            attributes,
        }
    }

    /// Returns the Transbank service that produced this transaction (`"webpay"` or `"oneclick"`).
    ///
    /// Matches the `service` identifier on the originating [`ApiRequest`](crate::ApiRequest).
    pub fn service(&self) -> &str {
        &self.service
    }

    /// Returns the action that produced this transaction (`"commit"`, `"refund"`, `"capture"`, etc.).
    ///
    /// Used by [`Self::is_successful`] to handle same-day bare refund reversals.
    pub fn action(&self) -> &str {
        &self.action
    }

    /// Returns a reference to all raw JSON attributes returned by Transbank.
    ///
    /// Serializing a [`Transaction`] outputs this map directly.
    pub const fn attributes(&self) -> &Map<String, Value> {
        &self.attributes
    }

    /// Looks up a raw JSON attribute by exact key name.
    ///
    /// Returns `None` when the key is not present in the Transbank response.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.attributes.get(key)
    }

    /// Returns the `vci` (Verification Cardholder Indicator) string, if present.
    ///
    /// For example `"TSY"` indicates successful 3DS/cardholder verification.
    pub fn vci(&self) -> Option<&str> {
        self.attributes.get("vci").and_then(Value::as_str)
    }

    /// Returns the transaction `amount` as `f64`, if present and numeric.
    ///
    /// Supports both integer and floating-point JSON amounts.
    pub fn amount(&self) -> Option<f64> {
        self.attributes.get("amount").and_then(Value::as_f64)
    }

    /// Returns the Transbank `status` string (for example `"AUTHORIZED"` or `"FAILED"`).
    ///
    /// Compare against `Transaction::STATUS_*` constants.
    pub fn status(&self) -> Option<&str> {
        self.attributes.get("status").and_then(Value::as_str)
    }

    /// Returns the `buy_order` string assigned to the transaction, if present.
    ///
    /// Authoritative value returned by Transbank after commit or status queries.
    pub fn buy_order(&self) -> Option<&str> {
        self.attributes.get("buy_order").and_then(Value::as_str)
    }

    /// Returns the `session_id` string returned by Transbank, if present.
    ///
    /// Defaults to `"no-session-id"` when created via [`Webpay::create`](crate::Webpay::create).
    pub fn session_id(&self) -> Option<&str> {
        self.attributes.get("session_id").and_then(Value::as_str)
    }

    /// Returns the four-digit `accounting_date` (`"mmdd"`), if present.
    ///
    /// Represents the Transbank settlement date for the transaction.
    pub fn accounting_date(&self) -> Option<&str> {
        self.attributes
            .get("accounting_date")
            .and_then(Value::as_str)
    }

    /// Returns the ISO-8601 `transaction_date` timestamp string, if present.
    ///
    /// Returned in UTC by Transbank v1.3 endpoints.
    pub fn transaction_date(&self) -> Option<&str> {
        self.attributes
            .get("transaction_date")
            .and_then(Value::as_str)
    }

    /// Returns the issuer `authorization_code`, if present.
    ///
    /// Required when capturing a deferred transaction.
    pub fn authorization_code(&self) -> Option<&str> {
        self.attributes
            .get("authorization_code")
            .and_then(Value::as_str)
    }

    /// Returns the `payment_type_code` (for example `"VD"` for debit or `"VN"` for credit).
    ///
    /// Identifies the card and installment mode selected by the buyer.
    pub fn payment_type_code(&self) -> Option<&str> {
        self.attributes
            .get("payment_type_code")
            .and_then(Value::as_str)
    }

    /// Returns the numeric `response_code` (`0` means approved; negative values mean rejected).
    ///
    /// Absent on same-day full refund reversals (`{"type": "REVERSED"}`).
    pub fn response_code(&self) -> Option<i64> {
        self.attributes.get("response_code").and_then(Value::as_i64)
    }

    /// Returns the `installments_number` selected for the transaction, if present.
    ///
    /// Zero indicates a single payment without installments.
    pub fn installments_number(&self) -> Option<u64> {
        self.attributes
            .get("installments_number")
            .and_then(Value::as_u64)
    }

    /// Returns the per-installment amount (`installments_amount`), if present.
    ///
    /// Provided by Transbank when the customer pays in installments.
    pub fn installments_amount(&self) -> Option<f64> {
        self.attributes
            .get("installments_amount")
            .and_then(Value::as_f64)
    }

    /// Returns the remaining `balance` after a partial nullification, if present.
    ///
    /// Only present on `NULLIFIED` refund responses.
    pub fn balance(&self) -> Option<f64> {
        self.attributes.get("balance").and_then(Value::as_f64)
    }

    /// Returns the `nullified_amount` from a refund response, if present.
    ///
    /// Only present on `NULLIFIED` refund responses.
    pub fn nullified_amount(&self) -> Option<f64> {
        self.attributes
            .get("nullified_amount")
            .and_then(Value::as_f64)
    }

    /// Returns the `captured_amount` from a deferred capture response, if present.
    ///
    /// Only present on `capture` responses.
    pub fn captured_amount(&self) -> Option<f64> {
        self.attributes
            .get("captured_amount")
            .and_then(Value::as_f64)
    }

    /// Returns the refund `type` (`"REVERSED"` or `"NULLIFIED"`), if present.
    ///
    /// Maps to the raw JSON `"type"` field.
    pub fn refund_type(&self) -> Option<&str> {
        self.attributes.get("type").and_then(Value::as_str)
    }

    /// Returns the Oneclick `tbk_user` identifier returned by `Oneclick::confirm`, if present.
    ///
    /// Store this identifier securely to charge the enrolled card in future Oneclick commits.
    pub fn tbk_user(&self) -> Option<&str> {
        self.attributes.get("tbk_user").and_then(Value::as_str)
    }

    /// Returns the card network (`card_type`, such as `"Visa"` or `"MasterCard"`), if present.
    ///
    /// Returned on Oneclick inscription confirmation.
    pub fn card_type(&self) -> Option<&str> {
        self.attributes.get("card_type").and_then(Value::as_str)
    }

    /// Returns the `error_message` returned by Transbank on HTTP 422 responses, if present.
    ///
    /// Non-empty when Transbank reports a business state error such as an aborted transaction.
    pub fn error_message(&self) -> Option<&str> {
        self.attributes.get("error_message").and_then(Value::as_str)
    }

    /// Returns the `token` field from capture responses, if present.
    ///
    /// Echoed back by Transbank on Webpay deferred captures.
    pub fn token(&self) -> Option<&str> {
        self.attributes.get("token").and_then(Value::as_str)
    }

    /// Extracts the last four digits of the card number as an integer, if available.
    ///
    /// Checks `card_number` first (Oneclick confirm), then `card_detail.card_number` (Webpay and
    /// Oneclick transactions). A masked value like `"0000"` returns `Some(0)`.
    pub fn credit_card_number(&self) -> Option<u16> {
        extract_credit_card_number(&self.attributes)
    }

    /// Returns whether Transbank considers this transaction or refund successful.
    ///
    /// Rejects aborted payloads carrying `TBK_ID_SESSION`/`TBK_ID_SESION` + `TBK_ORDEN_COMPRA`.
    /// Requires `response_code == 0` (and a valid non-failed status when `status` is present), or
    /// a bare refund response with `type` equal to `"REVERSED"` or `"NULLIFIED"` and no
    /// `error_message`.
    pub fn is_successful(&self) -> bool {
        let has_tbk_session = self.attributes.contains_key("TBK_ID_SESSION")
            || self.attributes.contains_key("TBK_ID_SESION");
        if has_tbk_session && self.attributes.contains_key("TBK_ORDEN_COMPRA") {
            return false;
        }

        if let Some(code) = self.attributes.get("response_code") {
            if code.as_i64() != Some(0) {
                return false;
            }

            if let Some(status_value) = self.attributes.get("status") {
                return status_value.as_str().is_some_and(|status| {
                    matches!(
                        status,
                        Self::STATUS_AUTHORIZED
                            | Self::STATUS_NULLIFIED
                            | Self::STATUS_REVERSED
                            | Self::STATUS_PARTIALLY_NULLIFIED
                            | Self::STATUS_CAPTURED
                    )
                });
            }

            return true;
        }

        if self.action == "refund" && !self.attributes.contains_key("error_message") {
            return matches!(
                self.refund_type(),
                Some(Self::STATUS_REVERSED | Self::STATUS_NULLIFIED)
            );
        }

        false
    }

    /// Returns whether this transaction was not successful.
    ///
    /// Negation pair of [`Self::is_successful`].
    pub fn is_not_successful(&self) -> bool {
        !self.is_successful()
    }

    /// Alias for [`Self::is_not_successful`], matching PHP `Transaction::hasFailed()`.
    ///
    /// Returns `true` whenever the payment, registration, or refund did not succeed.
    pub fn has_failed(&self) -> bool {
        self.is_not_successful()
    }
}

/// Extracts the last four digits of a card number from `card_number` or `card_detail.card_number`.
///
/// Shared between [`Transaction`] and [`TransactionDetailed`](super::TransactionDetailed).
pub(crate) fn extract_credit_card_number(attributes: &Map<String, Value>) -> Option<u16> {
    let raw = attributes
        .get("card_number")
        .and_then(Value::as_str)
        .or_else(|| {
            attributes
                .get("card_detail")
                .and_then(Value::as_object)
                .and_then(|detail| detail.get("card_number"))
                .and_then(Value::as_str)
        })?;

    let last_four: String = raw
        .chars()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();

    last_four.parse::<u16>().ok()
}

impl Serialize for Transaction {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.attributes.len()))?;
        for (key, value) in &self.attributes {
            map.serialize_entry(key, value)?;
        }
        map.end()
    }
}
