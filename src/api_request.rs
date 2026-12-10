//! Outgoing Transbank API request payload with shared interior mutability for event listeners.

use std::fmt;
use std::sync::{Arc, PoisonError, RwLock};

use serde::ser::SerializeMap;
use serde::{Serialize, Serializer};
use serde_json::{Map, Value};

/// Represents an outgoing payload bound for a Transbank REST API endpoint.
///
/// Wraps its JSON attribute map in an `Arc<RwLock<_>>` so listeners attached to pre-send events
/// (such as [`TransactionCreating`](crate::events::TransactionCreating)) can inspect or modify
/// attributes before the HTTP request is sent.
#[derive(Clone)]
pub struct ApiRequest {
    service: String,
    action: String,
    attributes: Arc<RwLock<Map<String, Value>>>,
}

impl ApiRequest {
    /// Creates a new [`ApiRequest`] in memory for the given service, action, and attributes.
    ///
    /// Performs no I/O and applies no transformations to the provided attribute map.
    pub fn make(
        service: impl Into<String>,
        action: impl Into<String>,
        attributes: Map<String, Value>,
    ) -> Self {
        Self {
            service: service.into(),
            action: action.into(),
            attributes: Arc::new(RwLock::new(attributes)),
        }
    }

    /// Returns the Transbank service name (for example `"webpay"` or `"oneclick"`).
    ///
    /// Used by the HTTP client to select the matching credential pair.
    pub fn service(&self) -> &str {
        &self.service
    }

    /// Returns the action name (for example `"create"`, `"commit"`, or `"refund"`).
    ///
    /// Matches the endpoint table on the originating service.
    pub fn action(&self) -> &str {
        &self.action
    }

    /// Returns a cloned attribute value for `key`, or `None` when absent.
    ///
    /// Reads the shared attribute map without mutating it.
    pub fn get(&self, key: &str) -> Option<Value> {
        self.attributes
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(key)
            .cloned()
    }

    /// Returns the string value at `key`, or `None` when missing or not a JSON string.
    ///
    /// Convenience accessor for text attributes such as `buy_order` or `tbk_user`.
    pub fn get_str(&self, key: &str) -> Option<String> {
        self.attributes
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(key)
            .and_then(Value::as_str)
            .map(ToOwned::to_owned)
    }

    /// Returns whether `key` exists in this request's attributes.
    ///
    /// Returns `true` even when the stored value is JSON `null`.
    pub fn has(&self, key: &str) -> bool {
        self.attributes
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .contains_key(key)
    }

    /// Stores `value` at `key`, replacing any existing value.
    ///
    /// Visible to the HTTP client when called from a pre-send event listener.
    pub fn put(&self, key: impl Into<String>, value: impl Into<Value>) {
        self.attributes
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key.into(), value.into());
    }

    /// Stores `value` at `key` only when `key` is not already present.
    ///
    /// Keeps any existing value untouched.
    pub fn add(&self, key: impl Into<String>, value: impl Into<Value>) {
        let mut guard = self
            .attributes
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        guard.entry(key.into()).or_insert_with(|| value.into());
    }

    /// Removes and returns the attribute stored at `key`, if present.
    ///
    /// Leaves the map unchanged and returns `None` when `key` does not exist.
    pub fn remove(&self, key: &str) -> Option<Value> {
        self.attributes
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(key)
    }

    /// Returns an owned snapshot copy of the current attributes map.
    ///
    /// Mutations to the returned map do not affect this [`ApiRequest`].
    pub fn attributes(&self) -> Map<String, Value> {
        self.attributes
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Returns whether the attribute map contains no entries.
    ///
    /// Requests with empty attributes serialize to an empty string via [`Self::to_json`].
    pub fn is_empty(&self) -> bool {
        self.attributes
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .is_empty()
    }

    /// Returns whether the attribute map contains at least one entry.
    ///
    /// Negation pair of [`Self::is_empty`].
    pub fn is_not_empty(&self) -> bool {
        !self.is_empty()
    }

    /// Serializes the attributes to a JSON string, returning an empty string when empty.
    ///
    /// Matches the PHP `ApiRequest::toJson()` contract where empty payloads produce `""`.
    ///
    /// # Errors
    ///
    /// Returns a `serde_json::Error` if the attribute map cannot be serialized.
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        let guard = self
            .attributes
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        if guard.is_empty() {
            return Ok(String::new());
        }
        serde_json::to_string(&*guard)
    }

    /// Returns a detached copy with sensitive fields (such as `tbk_user`) masked for logging.
    ///
    /// Leaves the original request intact so the unmasked value is still sent on the wire.
    pub fn redacted(&self) -> Self {
        let mut attrs = self.attributes();
        if let Some(Value::String(tbk_user)) = attrs.get("tbk_user") {
            let masked = mask_tbk_user(tbk_user);
            attrs.insert("tbk_user".to_owned(), Value::String(masked));
        }
        Self::make(self.service.clone(), self.action.clone(), attrs)
    }
}

/// Masks a Oneclick `tbk_user` token by keeping at most its first eight characters.
///
/// Prevents full user tokens from appearing in debug logs.
pub fn mask_tbk_user(tbk_user: &str) -> String {
    let prefix: String = tbk_user.chars().take(8).collect();
    format!("{prefix}...")
}

impl PartialEq for ApiRequest {
    fn eq(&self, other: &Self) -> bool {
        self.service == other.service
            && self.action == other.action
            && self.attributes() == other.attributes()
    }
}

impl Eq for ApiRequest {}

impl fmt::Debug for ApiRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ApiRequest")
            .field("service", &self.service)
            .field("action", &self.action)
            .field("attributes", &self.attributes())
            .finish()
    }
}

impl Serialize for ApiRequest {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let guard = self
            .attributes
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        let mut map = serializer.serialize_map(Some(guard.len()))?;
        for (key, value) in &*guard {
            map.serialize_entry(key, value)?;
        }
        map.end()
    }
}
