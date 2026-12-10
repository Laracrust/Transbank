//! Child store charge detail item for Oneclick Mall transactions.

use serde::Serialize;

/// Represents a single child-store charge passed to [`Oneclick::commit`](crate::Oneclick::commit).
///
/// Serializes to the JSON object shape expected by Transbank's Oneclick Mall v1.3 API
/// (`commerce_code`, `buy_order`, `amount`, and optional `installments_number`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Detail {
    /// Child store commerce code registered under the Oneclick Mall parent.
    pub commerce_code: String,
    /// Unique buy order identifier for this child store (max 26 characters).
    pub buy_order: String,
    /// Amount to charge for this child store.
    pub amount: f64,
    /// Optional number of installments; omitted from JSON when `None` or `0`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub installments_number: Option<u32>,
}

impl Detail {
    /// Creates a new child-store [`Detail`] without installments.
    ///
    /// Chain [`Self::with_installments`] when the charge should be split into installments.
    pub fn make(
        commerce_code: impl Into<String>,
        buy_order: impl Into<String>,
        amount: f64,
    ) -> Self {
        Self {
            commerce_code: commerce_code.into(),
            buy_order: buy_order.into(),
            amount,
            installments_number: None,
        }
    }

    /// Sets the number of installments for this child-store charge.
    ///
    /// Passing `0` clears installments so the field is omitted from the outgoing JSON payload.
    pub fn with_installments(mut self, installments: u32) -> Self {
        self.installments_number = (installments > 0).then_some(installments);
        self
    }
}
