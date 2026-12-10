//! Multi-store Oneclick Mall transaction result DTO.

use serde::ser::SerializeMap;
use serde::{Serialize, Serializer};
use serde_json::{Map, Value};

use super::transaction::{Transaction, extract_credit_card_number};

/// Represents a Oneclick Mall transaction containing per-child-store `details`.
///
/// Exposes parent attributes, [`Self::is_all_successful`] verification, and [`Self::details`]
/// conversion into individual [`Transaction`] instances with inherited card details.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransactionDetailed {
    service: String,
    action: String,
    attributes: Map<String, Value>,
}

impl TransactionDetailed {
    /// Creates a new [`TransactionDetailed`] from a service name, action name, and attributes.
    ///
    /// Preserves all returned parent and detail attributes verbatim.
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

    /// Returns the Transbank service name (typically `"oneclick"`).
    ///
    /// Propagated to each child [`Transaction`] produced by [`Self::details`].
    pub fn service(&self) -> &str {
        &self.service
    }

    /// Returns the action name (for example `"commit"`, `"status"`, `"refund"`, or `"capture"`).
    ///
    /// Propagated to each child [`Transaction`] produced by [`Self::details`].
    pub fn action(&self) -> &str {
        &self.action
    }

    /// Returns a reference to all raw JSON attributes returned by Transbank.
    ///
    /// Serializing a [`TransactionDetailed`] outputs this map directly.
    pub const fn attributes(&self) -> &Map<String, Value> {
        &self.attributes
    }

    /// Looks up a raw JSON attribute by exact key name.
    ///
    /// Returns `None` when the key is absent from the response.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.attributes.get(key)
    }

    /// Returns the parent `buy_order` string, if present.
    ///
    /// Identifies the parent mall order grouping all child details.
    pub fn buy_order(&self) -> Option<&str> {
        self.attributes.get("buy_order").and_then(Value::as_str)
    }

    /// Returns the four-digit `accounting_date` (`"mmdd"`), if present.
    ///
    /// Represents the Transbank settlement date for the mall transaction.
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

    /// Returns the refund `type` (`"REVERSED"` or `"NULLIFIED"`), if present.
    ///
    /// Present on Oneclick refund responses.
    pub fn refund_type(&self) -> Option<&str> {
        self.attributes.get("type").and_then(Value::as_str)
    }

    /// Returns the `authorization_code` on capture or refund responses, if present.
    ///
    /// Present when Transbank returns top-level capture/refund fields.
    pub fn authorization_code(&self) -> Option<&str> {
        self.attributes
            .get("authorization_code")
            .and_then(Value::as_str)
    }

    /// Returns the `captured_amount` on Oneclick capture responses, if present.
    ///
    /// Numeric value captured for the child store.
    pub fn captured_amount(&self) -> Option<f64> {
        self.attributes
            .get("captured_amount")
            .and_then(Value::as_f64)
    }

    /// Returns the top-level `response_code`, if present.
    ///
    /// Present on Oneclick capture and nullification responses.
    pub fn response_code(&self) -> Option<i64> {
        self.attributes.get("response_code").and_then(Value::as_i64)
    }

    /// Extracts the last four digits of the parent card number as an integer, if available.
    ///
    /// Reads `card_number` or `card_detail.card_number`.
    pub fn credit_card_number(&self) -> Option<u16> {
        extract_credit_card_number(&self.attributes)
    }

    /// Returns whether every child detail entry has `response_code == 0`.
    ///
    /// Returns `true` when `details` is empty or absent, matching `Laragear/Transbank`.
    pub fn is_all_successful(&self) -> bool {
        let Some(details) = self.attributes.get("details").and_then(Value::as_array) else {
            return true;
        };

        for detail in details {
            let code = detail.get("response_code").and_then(Value::as_i64);
            if code != Some(0) {
                return false;
            }
        }

        true
    }

    /// Returns whether at least one child detail entry failed (`response_code != 0`).
    ///
    /// Negation pair of [`Self::is_all_successful`].
    pub fn is_not_all_successful(&self) -> bool {
        !self.is_all_successful()
    }

    /// Converts each entry in `details` into a [`Transaction`] inheriting the parent card number.
    ///
    /// Returns an empty vector when `details` is absent or not a JSON array.
    pub fn details(&self) -> Vec<Transaction> {
        let Some(items) = self.attributes.get("details").and_then(Value::as_array) else {
            return Vec::new();
        };

        let parent_card = self
            .attributes
            .get("card_detail")
            .and_then(Value::as_object)
            .and_then(|card| card.get("card_number"))
            .cloned()
            .unwrap_or(Value::Null);

        items
            .iter()
            .filter_map(Value::as_object)
            .map(|detail| {
                // Seed parent card_detail first so any child-level card_detail overrides it.
                let mut merged = Map::new();
                let mut card_detail = Map::new();
                card_detail.insert("card_number".to_owned(), parent_card.clone());
                merged.insert("card_detail".to_owned(), Value::Object(card_detail));
                for (key, value) in detail {
                    merged.insert(key.clone(), value.clone());
                }
                Transaction::make(self.service.clone(), self.action.clone(), merged)
            })
            .collect()
    }
}

impl Serialize for TransactionDetailed {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.attributes.len()))?;
        for (key, value) in &self.attributes {
            map.serialize_entry(key, value)?;
        }
        map.end()
    }
}
