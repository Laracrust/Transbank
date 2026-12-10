//! Embedded English and Spanish labels and CLP formatting helpers for the local emulator.

use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

use crate::config::EmulatorLocale;

const EN_JSON: &str = include_str!("../../../resources/lang/en.json");
const ES_JSON: &str = include_str!("../../../resources/lang/es.json");

static EN_LABELS: LazyLock<EmulatorLabels> = LazyLock::new(|| {
    serde_json::from_str(EN_JSON).expect("embedded resources/lang/en.json is valid JSON")
});

static ES_LABELS: LazyLock<EmulatorLabels> = LazyLock::new(|| {
    serde_json::from_str(ES_JSON).expect("embedded resources/lang/es.json is valid JSON")
});

/// Localized result dropdown labels shown on the Webpay emulator form.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResultLabels {
    /// Approved transaction option label.
    pub approve: String,
    /// Rejected transaction option label.
    pub reject: String,
    /// User-aborted transaction option label.
    pub abort: String,
    /// Form-error transaction option label.
    pub fail: String,
}

/// Complete set of localized labels rendered by the emulator HTML templates.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmulatorLabels {
    /// HTML page `<title>`.
    pub title: String,
    /// Merchant display name (`EMULATOR` / `EMULADOR`).
    pub merchant: String,
    /// Label above the merchant name.
    pub paying_at: String,
    /// Label above the formatted amount.
    pub amount: String,
    /// Label before the buy order identifier.
    pub buy_order: String,
    /// Prompt above the result `<select>`.
    pub select_result: String,
    /// Individual result option labels.
    pub results: ResultLabels,
    /// Summary label for the collapsible return-options block.
    pub return_options: String,
    /// Label for the return HTTP method selector.
    pub method: String,
    /// Default option label for the return HTTP method selector.
    pub method_auto: String,
    /// Label for the token parameter name selector.
    pub token_key: String,
    /// Default option label for the token parameter name selector.
    pub token_key_auto: String,
    /// Label for the `TBK_*` parameter selector.
    pub tbk: String,
    /// Default option label for `TBK_*` parameters.
    pub tbk_auto: String,
    /// Label for including all `TBK_*` parameters.
    pub tbk_all: String,
    /// Label for omitting `TBK_*` parameters.
    pub tbk_none: String,
    /// Submit button text.
    pub pay: String,
    /// Auto-submitting POST return notice text.
    pub redirecting: String,
    /// Footer disclaimer reminding developers this is a local emulator.
    pub notice: String,
}

/// Returns the embedded [`EmulatorLabels`] for the requested [`EmulatorLocale`].
///
/// Parsed once lazily from `resources/lang/{en,es}.json` with zero runtime file I/O.
pub fn labels_for(locale: EmulatorLocale) -> &'static EmulatorLabels {
    match locale {
        EmulatorLocale::En => &EN_LABELS,
        EmulatorLocale::Es => &ES_LABELS,
    }
}

/// Formats an amount using Chilean peso thousands separators (dots, no decimals).
///
/// For example `1000.0` formats as `"1.000"` and `1234567.0` formats as `"1.234.567"`.
pub fn format_clp_amount(amount: f64) -> String {
    let rounded = amount.round() as i64;
    let negative = rounded < 0;
    let digits = rounded.unsigned_abs().to_string();

    // Insert dot thousands separators from right to left so Chilean peso display matches Webpay.
    let mut formatted =
        String::with_capacity(digits.len() + digits.len() / 3 + usize::from(negative));
    if negative {
        formatted.push('-');
    }
    let len = digits.len();
    for (idx, ch) in digits.chars().enumerate() {
        if idx > 0 && (len - idx).is_multiple_of(3) {
            formatted.push('.');
        }
        formatted.push(ch);
    }
    formatted
}
