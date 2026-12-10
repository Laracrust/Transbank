//! Integration tests for `Webpay` service methods, events, and pre-send listener mutation.

mod common;

use laracrust_transbank::events::{TransactionCompleted, TransactionCreated, TransactionCreating};
use laracrust_transbank::{TransbankServiceProvider, webpay};
use laravel::event::{self, Event};
use laravel::http::{Method, client};
use laravel::testing::prelude::*;
use serde_json::json;

#[laravel::test(app = common::create)]
async fn webpay_create_dispatches_events_and_returns_redirect_response(
    _app: Application,
) -> laravel::Result<()> {
    let http = client::fake().with(
        "webpay3gint.transbank.cl/rswebpaytransaction/api/webpay/v1.3/transactions",
        client::response()
            .status(200)
            .header("content-type", "application/json")
            .json(json!({
                "token": "e9d555262db0f989e49d724b4db0b0af367cc415cde41f500a776550fc5fddd3",
                "url": "https://webpay3gint.transbank.cl/webpayserver/initTransaction",
            })),
    );
    let events = event::fake();

    let response = webpay::create("order-1", 1000.0, "https://shop.test/confirm").await?;

    assert_eq!(
        response.token(),
        "e9d555262db0f989e49d724b4db0b0af367cc415cde41f500a776550fc5fddd3"
    );
    assert_eq!(
        response.to_string(),
        "https://webpay3gint.transbank.cl/webpayserver/initTransaction?token_ws=e9d555262db0f989e49d724b4db0b0af367cc415cde41f500a776550fc5fddd3"
    );

    http.assert_sent(|req| {
        req.method() == Method::POST
            && req.data()["buy_order"] == "order-1"
            && req.data()["amount"] == 1000.0
            && req.data()["session_id"] == "no-session-id"
            && req.data()["return_url"] == "https://shop.test/confirm"
    });

    events.assert_dispatched_times::<TransactionCreating>(1);
    events.assert_dispatched_where::<TransactionCreated>(|ev| {
        ev.api_request.service() == "webpay" && ev.response.token() == response.token()
    });

    Ok(())
}

#[laravel::test]
async fn pre_send_listener_can_mutate_session_id_on_api_request() -> laravel::Result<()> {
    let app = Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(TransbankServiceProvider);
        })
        .with_events(|events, _| {
            events.listen_at_dispatch(async |event: Event<TransactionCreating>| {
                event.api_request.put("session_id", "custom-session-42");
            });
        })
        .create();

    app.scope(async || {
        let http = client::fake().with(
            "webpay3gint.transbank.cl/*",
            client::response()
                .status(200)
                .header("content-type", "application/json")
                .json(json!({ "token": "tok", "url": "https://webpay.test" })),
        );

        webpay::create("order-custom", 500.0, "https://shop.test/confirm").await?;

        http.assert_sent(|req| req.data()["session_id"] == "custom-session-42");
        Ok(())
    })
    .await
}

#[laravel::test(app = common::create)]
async fn webpay_commit_status_refund_and_capture_work_end_to_end(
    _app: Application,
) -> laravel::Result<()> {
    let http = client::fake()
        .with(
            "webpay3gint.transbank.cl/rswebpaytransaction/api/webpay/v1.3/transactions/tok/refunds",
            client::response()
                .status(200)
                .header("content-type", "application/json")
                .json(json!({ "type": "REVERSED" })),
        )
        .with(
            "webpay3gint.transbank.cl/rswebpaytransaction/api/webpay/v1.3/transactions/tok/capture",
            client::response()
                .status(200)
                .header("content-type", "application/json")
                .json(json!({
                    "token": "tok",
                    "authorization_code": "1213",
                    "captured_amount": 1000,
                    "response_code": 0,
                })),
        )
        .with(
            "webpay3gint.transbank.cl/rswebpaytransaction/api/webpay/v1.3/transactions/tok",
            client::response()
                .status(200)
                .header("content-type", "application/json")
                .json(json!({
                    "vci": "TSY",
                    "amount": 1000,
                    "status": "AUTHORIZED",
                    "buy_order": "order-1",
                    "session_id": "no-session-id",
                    "card_detail": { "card_number": "6623" },
                    "accounting_date": "1202",
                    "transaction_date": "2026-12-02T10:00:00.000Z",
                    "authorization_code": "1213",
                    "payment_type_code": "VN",
                    "response_code": 0,
                    "installments_number": 0,
                })),
        );

    let events = event::fake();

    let committed = webpay::commit("tok").await?;
    assert!(committed.is_successful());
    assert_eq!(committed.credit_card_number(), Some(6623));
    events.assert_dispatched_times::<TransactionCompleted>(1);

    let status = webpay::status("tok").await?;
    assert_eq!(status.status(), Some("AUTHORIZED"));
    // Webpay::status fires no events.
    events.assert_dispatched_times::<TransactionCompleted>(1);

    let refunded = webpay::refund("tok", 1000.0).await?;
    assert!(refunded.is_successful());
    assert_eq!(refunded.refund_type(), Some("REVERSED"));
    events.assert_dispatched_times::<TransactionCreating>(1);
    events.assert_dispatched_times::<TransactionCompleted>(2);

    let captured = webpay::capture("tok", "order-1", 1213, 1000.0).await?;
    assert!(captured.is_successful());
    assert_eq!(captured.captured_amount(), Some(1000.0));
    events.assert_dispatched_times::<TransactionCompleted>(3);

    http.assert_sent(|r| {
        r.method() == Method::PUT
            && r.url().ends_with("/transactions/tok/capture")
            && r.data()["authorization_code"] == "1213"
            && r.data()["capture_amount"] == 1000.0
    });

    Ok(())
}
