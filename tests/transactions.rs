//! Tests for `Response`, `Transaction`, `TransactionDetailed`, and `Detail` DTOs.

use laracrust_transbank::{Detail, Response, Transaction, TransactionDetailed};
use laravel::http::{IntoResponse, StatusCode};
use serde_json::{Map, json};

fn map_from(value: serde_json::Value) -> Map<String, serde_json::Value> {
    value.as_object().cloned().unwrap_or_default()
}

#[laravel::test]
fn response_formats_redirect_urls_and_converts_to_http_redirect() {
    let webpay = Response::webpay("abc123", "https://webpay.example/form");
    assert_eq!(webpay.token(), "abc123");
    assert_eq!(webpay.url(), "https://webpay.example/form");
    assert_eq!(webpay.token_name(), Response::WEBPAY_TOKEN);
    assert_eq!(
        webpay.to_string(),
        "https://webpay.example/form?token_ws=abc123"
    );

    let http_response = webpay.into_response();
    assert_eq!(http_response.status(), StatusCode::FOUND);
    assert_eq!(
        http_response
            .headers()
            .get("location")
            .and_then(|v| v.to_str().ok()),
        Some("https://webpay.example/form?token_ws=abc123")
    );

    let oneclick = Response::oneclick("tok999", "https://oneclick.example/form?lang=es");
    assert_eq!(
        oneclick.to_string(),
        "https://oneclick.example/form?lang=es&TBK_TOKEN=tok999"
    );
}

#[laravel::test]
fn transaction_success_rules_match_all_transbank_states() {
    for status in [
        Transaction::STATUS_AUTHORIZED,
        Transaction::STATUS_NULLIFIED,
        Transaction::STATUS_REVERSED,
        Transaction::STATUS_PARTIALLY_NULLIFIED,
        Transaction::STATUS_CAPTURED,
    ] {
        let tx = Transaction::make(
            "webpay",
            "commit",
            map_from(json!({ "response_code": 0, "status": status })),
        );
        assert!(tx.is_successful(), "status {status} should succeed");
        assert!(!tx.is_not_successful());
        assert!(!tx.has_failed());
    }

    let failed_status = Transaction::make(
        "webpay",
        "commit",
        map_from(json!({ "response_code": 0, "status": "FAILED" })),
    );
    assert!(failed_status.is_not_successful());
    assert!(failed_status.has_failed());

    let declined = Transaction::make(
        "webpay",
        "commit",
        map_from(json!({ "response_code": -1, "status": "AUTHORIZED" })),
    );
    assert!(declined.is_not_successful());

    // Confirm/capture without a status key succeeds when response_code == 0.
    let confirmed = Transaction::make(
        "oneclick",
        "confirm",
        map_from(json!({ "response_code": 0 })),
    );
    assert!(confirmed.is_successful());

    // Aborted TBK payload always fails even if response_code == 0.
    let aborted = Transaction::make(
        "webpay",
        "commit",
        map_from(json!({
            "response_code": 0,
            "status": "AUTHORIZED",
            "TBK_ID_SESION": "sess",
            "TBK_ORDEN_COMPRA": "order-1",
        })),
    );
    assert!(aborted.is_not_successful());

    // Same-day bare refund reversal has no response_code.
    let reversed = Transaction::make("webpay", "refund", map_from(json!({ "type": "REVERSED" })));
    assert!(reversed.is_successful());

    let refund_err = Transaction::make(
        "webpay",
        "refund",
        map_from(json!({ "type": "REVERSED", "error_message": "Already refunded" })),
    );
    assert!(refund_err.is_not_successful());
}

#[laravel::test]
fn transaction_extracts_credit_card_last_four_and_serializes_attributes() {
    let webpay_tx = Transaction::make(
        "webpay",
        "commit",
        map_from(json!({
            "buy_order": "order-7",
            "amount": 1500,
            "card_detail": { "card_number": "6623" },
        })),
    );
    assert_eq!(webpay_tx.buy_order(), Some("order-7"));
    assert_eq!(webpay_tx.amount(), Some(1500.0));
    assert_eq!(webpay_tx.credit_card_number(), Some(6623));

    let oneclick_tx = Transaction::make(
        "oneclick",
        "confirm",
        map_from(json!({ "card_number": "XXXXXXXXXXXX6623" })),
    );
    assert_eq!(oneclick_tx.credit_card_number(), Some(6623));

    let zero_card = Transaction::make(
        "webpay",
        "commit",
        map_from(json!({ "card_detail": { "card_number": "0000" } })),
    );
    assert_eq!(zero_card.credit_card_number(), Some(0));

    let json_val = serde_json::to_value(&webpay_tx).expect("serializes");
    assert_eq!(json_val["buy_order"], "order-7");
}

#[laravel::test]
fn transaction_detailed_checks_all_details_and_propagates_card_number() {
    let detailed = TransactionDetailed::make(
        "oneclick",
        "commit",
        map_from(json!({
            "buy_order": "parent-1",
            "card_detail": { "card_number": "6623" },
            "details": [
                { "buy_order": "child-1", "amount": 500, "status": "AUTHORIZED", "response_code": 0 },
                { "buy_order": "child-2", "amount": 700, "status": "AUTHORIZED", "response_code": 0 },
            ],
        })),
    );

    assert!(detailed.is_all_successful());
    assert!(!detailed.is_not_all_successful());
    assert_eq!(detailed.credit_card_number(), Some(6623));

    let children = detailed.details();
    assert_eq!(children.len(), 2);
    assert_eq!(children[0].buy_order(), Some("child-1"));
    assert_eq!(children[0].credit_card_number(), Some(6623));
    assert!(children[1].is_successful());

    let partial_fail = TransactionDetailed::make(
        "oneclick",
        "commit",
        map_from(json!({
            "details": [
                { "response_code": 0 },
                { "response_code": -1 },
            ],
        })),
    );
    assert!(partial_fail.is_not_all_successful());

    let empty = TransactionDetailed::make("oneclick", "commit", Map::new());
    assert!(empty.is_all_successful());
}

#[laravel::test]
fn detail_serializes_with_and_without_installments() {
    let plain = Detail::make("597055555542", "child-1", 1000.0);
    let plain_json = serde_json::to_value(&plain).expect("serializes");
    assert_eq!(
        plain_json,
        json!({
            "commerce_code": "597055555542",
            "buy_order": "child-1",
            "amount": 1000.0,
        })
    );

    let installments = Detail::make("597055555542", "child-2", 2500.0).with_installments(3);
    let inst_json = serde_json::to_value(&installments).expect("serializes");
    assert_eq!(inst_json["installments_number"], 3);

    let zero_inst = Detail::make("597055555542", "child-3", 500.0).with_installments(0);
    assert!(
        serde_json::to_value(&zero_inst)
            .expect("serializes")
            .get("installments_number")
            .is_none()
    );
}
