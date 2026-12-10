//! Tests for `ApiRequest` mutation, serialization, and credential redaction.

use laracrust_transbank::ApiRequest;
use serde_json::{Map, json};

#[laravel::test]
fn empty_api_request_serializes_to_empty_string() {
    let request = ApiRequest::make("webpay", "commit", Map::new());

    assert_eq!(request.service(), "webpay");
    assert_eq!(request.action(), "commit");
    assert!(request.is_empty());
    assert!(!request.is_not_empty());
    assert_eq!(request.to_json().expect("json"), "");
}

#[laravel::test]
fn attributes_support_put_add_remove_and_shared_mutation() {
    let request = ApiRequest::make("webpay", "create", Map::new());
    let cloned = request.clone();

    request.put("buy_order", "order-123");
    request.add("buy_order", "ignored");
    request.add("session_id", "no-session-id");

    // Mutating through a clone (as event listeners do) updates the original request.
    cloned.put("session_id", "custom-session");

    assert!(request.is_not_empty());
    assert!(request.has("buy_order"));
    assert_eq!(request.get_str("buy_order").as_deref(), Some("order-123"));
    assert_eq!(
        request.get_str("session_id").as_deref(),
        Some("custom-session")
    );

    let serialized: serde_json::Value =
        serde_json::from_str(&request.to_json().expect("json")).expect("valid json");
    assert_eq!(
        serialized,
        json!({ "buy_order": "order-123", "session_id": "custom-session" })
    );

    assert_eq!(request.remove("session_id"), Some(json!("custom-session")));
    assert!(!request.has("session_id"));
}

#[laravel::test]
fn redacted_masks_tbk_user_without_mutating_original() {
    let mut attrs = Map::new();
    attrs.insert(
        "tbk_user".to_owned(),
        json!("b6bd6ba3-e718-4107-9386-d2b099a8dd42"),
    );
    attrs.insert("username".to_owned(), json!("juanperez"));

    let request = ApiRequest::make("oneclick", "delete", attrs);
    let redacted = request.redacted();

    assert_eq!(redacted.get_str("tbk_user").as_deref(), Some("b6bd6ba3..."));
    assert_eq!(redacted.get_str("username").as_deref(), Some("juanperez"));
    assert_eq!(
        request.get_str("tbk_user").as_deref(),
        Some("b6bd6ba3-e718-4107-9386-d2b099a8dd42")
    );
}
