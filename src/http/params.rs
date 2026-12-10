//! Shared extraction helpers for Transbank callback parameters across query strings and bodies.

use std::collections::BTreeMap;

use laravel::http::Request;
use serde_json::Value;

/// All Transbank callback keys forwarded by failure redirect handlers and middleware.
pub(crate) const FAILURE_REDIRECT_KEYS: &[&str] = &[
    "token_ws",
    "TOKEN_WS",
    "token",
    "TBK_TOKEN",
    "TBK_ID_SESION",
    "TBK_ORDEN_COMPRA",
    "url_webpay",
];

/// Reads all string parameters from both the request query string and its loaded body.
///
/// Body values take precedence over query parameters when the same key appears in both, matching
/// Laravel's `$request->input()` behavior. Empty strings are excluded.
pub(crate) fn collect_request_params(request: &Request) -> BTreeMap<String, String> {
    let mut params = BTreeMap::new();

    if let Some(query) = request.uri().query()
        && let Ok(pairs) = serde_urlencoded::from_str::<Vec<(String, String)>>(query)
    {
        for (key, value) in pairs {
            if !value.is_empty() {
                params.insert(key, value);
            }
        }
    }

    if let Some(bytes) = request.content()
        && !bytes.is_empty()
    {
        if let Ok(Value::Object(map)) = serde_json::from_slice::<Value>(bytes) {
            for (key, value) in map {
                if let Some(text) = json_scalar_to_string(&value)
                    && !text.is_empty()
                {
                    params.insert(key, text);
                }
            }
        } else if let Ok(pairs) = serde_urlencoded::from_bytes::<Vec<(String, String)>>(bytes) {
            for (key, value) in pairs {
                if !value.is_empty() {
                    params.insert(key, value);
                }
            }
        }
    }

    params
}

/// Filters `params` to the non-empty Transbank keys in [`FAILURE_REDIRECT_KEYS`] preserving order.
pub(crate) fn extract_redirect_pairs(params: &BTreeMap<String, String>) -> Vec<(String, String)> {
    FAILURE_REDIRECT_KEYS
        .iter()
        .filter_map(|key| {
            params
                .get(*key)
                .filter(|value| !value.is_empty())
                .map(|value| ((*key).to_owned(), value.clone()))
        })
        .collect()
}

/// Appends URL-encoded query parameters to a target path or URL cleanly.
pub(crate) fn append_query_params(target: &str, pairs: &[(String, String)]) -> String {
    if pairs.is_empty() {
        return target.to_owned();
    }
    let query = serde_urlencoded::to_string(pairs).unwrap_or_default();
    if query.is_empty() {
        return target.to_owned();
    }
    let separator = if target.contains('?') { '&' } else { '?' };
    format!("{target}{separator}{query}")
}

fn json_scalar_to_string(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(num) => Some(num.to_string()),
        Value::Bool(flag) => Some(flag.to_string()),
        _ => None,
    }
}
