//! Integration tests for `Oneclick` Mall service methods and all 14 lifecycle events.

mod common;

use laracrust_transbank::events::{
    RegistrationDeleted, RegistrationDeleting, RegistrationFinished, RegistrationFinishing,
    RegistrationStarted, RegistrationStarting, TransactionDetailedCaptured,
    TransactionDetailedCapturing, TransactionDetailedCharged, TransactionDetailedCharging,
    TransactionDetailedRefunded, TransactionDetailedRefunding, TransactionDetailedRetrieved,
    TransactionDetailedRetrieving,
};
use laracrust_transbank::{Detail, Oneclick, oneclick};
use laravel::event;
use laravel::http::{Method, client};
use laravel::testing::prelude::*;
use serde_json::json;

#[laravel::test(app = common::create)]
async fn oneclick_inscriptions_register_confirm_and_delete(
    _app: Application,
) -> laravel::Result<()> {
    let http = client::fake()
        .with(
            "webpay3gint.transbank.cl/rswebpaytransaction/api/oneclick/v1.3/inscriptions/tbk-tok",
            client::response()
                .status(200)
                .header("content-type", "application/json")
                .json(json!({
                    "response_code": 0,
                    "tbk_user": "b6bd6ba3-e718-4107-9386-d2b099a8dd42",
                    "authorization_code": "123456",
                    "card_type": "Visa",
                    "card_number": "XXXXXXXXXXXX6623",
                })),
        )
        .with(
            "webpay3gint.transbank.cl/rswebpaytransaction/api/oneclick/v1.3/inscriptions",
            |req: &client::Request| {
                if req.method() == Method::DELETE {
                    client::response().status(204)
                } else {
                    client::response()
                        .status(200)
                        .header("content-type", "application/json")
                        .json(json!({
                            "token": "tbk-tok",
                            "url_webpay": "https://webpay3gint.transbank.cl/webpayserver/bp_multicode_inscription.cgi",
                        }))
                }
            },
        );
    let events = event::fake();

    let reg = oneclick::register("juanperez", "juan@test.cl", "https://shop.test/oneclick").await?;
    assert_eq!(reg.token(), "tbk-tok");
    assert_eq!(reg.token_name(), "TBK_TOKEN");
    assert!(reg.to_string().contains("?TBK_TOKEN=tbk-tok"));
    events.assert_dispatched_times::<RegistrationStarting>(1);
    events.assert_dispatched_times::<RegistrationStarted>(1);

    let confirmed = oneclick::confirm("tbk-tok").await?;
    assert!(confirmed.is_successful());
    assert_eq!(
        confirmed.tbk_user(),
        Some("b6bd6ba3-e718-4107-9386-d2b099a8dd42")
    );
    assert_eq!(confirmed.card_type(), Some("Visa"));
    assert_eq!(confirmed.credit_card_number(), Some(6623));
    events.assert_dispatched_times::<RegistrationFinishing>(1);
    events.assert_dispatched_times::<RegistrationFinished>(1);

    oneclick::delete("b6bd6ba3-e718-4107-9386-d2b099a8dd42", "juanperez").await?;
    events.assert_dispatched_times::<RegistrationDeleting>(1);
    events.assert_dispatched_times::<RegistrationDeleted>(1);

    http.assert_sent(|r| {
        r.method() == Method::DELETE
            && r.data()["tbk_user"] == "b6bd6ba3-e718-4107-9386-d2b099a8dd42"
            && r.data()["username"] == "juanperez"
    });

    Ok(())
}

#[laravel::test(app = common::create)]
async fn oneclick_transactions_commit_status_refund_and_capture(
    _app: Application,
) -> laravel::Result<()> {
    let mall_response = json!({
        "buy_order": "mall-order-1",
        "card_detail": { "card_number": "6623" },
        "accounting_date": "1202",
        "transaction_date": "2026-12-02T10:00:00.000Z",
        "details": [
            {
                "amount": 1000,
                "status": "AUTHORIZED",
                "authorization_code": "1213",
                "payment_type_code": "VN",
                "response_code": 0,
                "installments_number": 3,
                "commerce_code": Oneclick::INTEGRATION_CHILD_KEY,
                "buy_order": "child-order-1",
            }
        ],
    });

    let http = client::fake()
        .with(
            "webpay3gint.transbank.cl/rswebpaytransaction/api/oneclick/v1.3/transactions/mall-order-1/refunds",
            client::response()
                .status(200)
                .header("content-type", "application/json")
                .json(json!({ "type": "REVERSED" })),
        )
        .with(
            "webpay3gint.transbank.cl/rswebpaytransaction/api/oneclick/v1.3/transactions/capture",
            client::response()
                .status(200)
                .header("content-type", "application/json")
                .json(json!({
                    "authorization_code": "1213",
                    "captured_amount": 1000,
                    "response_code": 0,
                })),
        )
        .with(
            "webpay3gint.transbank.cl/rswebpaytransaction/api/oneclick/v1.3/transactions/mall-order-1",
            client::response()
                .status(200)
                .header("content-type", "application/json")
                .json(mall_response.clone()),
        )
        .with(
            "webpay3gint.transbank.cl/rswebpaytransaction/api/oneclick/v1.3/transactions",
            client::response()
                .status(200)
                .header("content-type", "application/json")
                .json(mall_response),
        );

    let events = event::fake();

    let charged = oneclick::commit(
        "b6bd6ba3-e718-4107-9386-d2b099a8dd42",
        "juanperez",
        "mall-order-1",
        [
            Detail::make(Oneclick::INTEGRATION_CHILD_KEY, "child-order-1", 1000.0)
                .with_installments(3),
        ],
    )
    .await?;

    assert!(charged.is_all_successful());
    assert_eq!(charged.details().len(), 1);
    assert_eq!(charged.details()[0].credit_card_number(), Some(6623));
    events.assert_dispatched_times::<TransactionDetailedCharging>(1);
    events.assert_dispatched_times::<TransactionDetailedCharged>(1);

    let status = oneclick::status("mall-order-1").await?;
    assert_eq!(status.buy_order(), Some("mall-order-1"));
    events.assert_dispatched_where::<TransactionDetailedRetrieving>(|e| {
        e.buy_order == "mall-order-1"
    });
    events.assert_dispatched_times::<TransactionDetailedRetrieved>(1);

    let refunded = oneclick::refund(
        "mall-order-1",
        Oneclick::INTEGRATION_CHILD_KEY,
        "child-order-1",
        1000.0,
    )
    .await?;
    assert_eq!(refunded.refund_type(), Some("REVERSED"));
    events.assert_dispatched_times::<TransactionDetailedRefunding>(1);
    events.assert_dispatched_times::<TransactionDetailedRefunded>(1);

    let captured = oneclick::capture(
        "mall-order-1",
        Oneclick::INTEGRATION_CHILD_KEY,
        "1213",
        1000.0,
    )
    .await?;
    assert_eq!(captured.captured_amount(), Some(1000.0));
    events.assert_dispatched_times::<TransactionDetailedCapturing>(1);
    events.assert_dispatched_times::<TransactionDetailedCaptured>(1);

    http.assert_sent(|r| {
        r.method() == Method::POST
            && r.url().ends_with("/oneclick/v1.3/transactions")
            && r.data()["details"][0]["installments_number"] == 3
    });

    Ok(())
}
