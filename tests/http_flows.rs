//! Integration tests for `WebpayRequest`, buy-order-swap protection, `ProtectTransaction`,
//! `RouteRedirect`, and `RedirectTransbankFailure`.

mod common;

use laracrust_transbank::{
    ProtectTransaction, RedirectTransbankFailure, RouteRedirect, TransbankConfig, WebpayRequest,
    webpay,
};
use laravel::http::{Json, client};
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const VALID_TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

async fn confirm_handler(mut request: WebpayRequest) -> laravel::Result<Json<Value>> {
    let is_error = request.is_error();
    let successful = request.is_successful().await?;
    let buy_order = request.buy_order().await?;

    Ok(Json(json!({
        "is_error": is_error,
        "successful": successful,
        "buy_order": buy_order,
    })))
}

async fn conditional_handler(mut request: WebpayRequest) -> laravel::Result<Json<Value>> {
    let committed = request
        .commit_when(|status, _| status.amount() == Some(1000.0))
        .await?
        .is_some();

    Ok(Json(json!({ "committed": committed })))
}

#[laravel::test]
async fn webpay_request_protects_against_buy_order_swap_and_memoizes_commit() -> laravel::Result<()>
{
    let app = common::configure()
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/payment/confirm", confirm_handler);
                route.get("/payment/conditional", conditional_handler);
            });
        })
        .create();

    app.scope(async || {
        let http = client::fake().with(
            "webpay3gint.transbank.cl/rswebpaytransaction/api/webpay/v1.3/transactions/*",
            client::response()
                .status(200)
                .header("content-type", "application/json")
                .json(json!({
                    "buy_order": "REAL-ORDER-1",
                    "amount": 1000,
                    "status": "AUTHORIZED",
                    "response_code": 0,
                })),
        );

        // Forged TBK_ORDEN_COMPRA alongside valid token_ws must be ignored in favor of committed buy_order.
        let response = app
            .get(format!(
                "/payment/confirm?token_ws={VALID_TOKEN}&TBK_ORDEN_COMPRA=FORGED-ORDER"
            ))
            .await;
        response.assert_ok();
        let body: Value = response.json();
        assert_eq!(body["is_error"], false);
        assert_eq!(body["successful"], true);
        assert_eq!(body["buy_order"], "REAL-ORDER-1");
        // Commit was called only once despite calling both is_successful() and buy_order().
        http.assert_sent_count(1);

        // Aborted callback (TBK_TOKEN) never commits and returns TBK_ORDEN_COMPRA.
        let aborted = app
            .get(format!(
                "/payment/confirm?TBK_TOKEN={VALID_TOKEN}&TBK_ORDEN_COMPRA=CANCELLED-1"
            ))
            .await;
        aborted.assert_ok();
        let aborted_body: Value = aborted.json();
        assert_eq!(aborted_body["is_error"], true);
        assert_eq!(aborted_body["successful"], false);
        assert_eq!(aborted_body["buy_order"], "CANCELLED-1");
        http.assert_sent_count(1);

        // commit_when checks status first and commits when predicate matches.
        let cond = app
            .get(format!("/payment/conditional?token_ws={VALID_TOKEN}"))
            .await;
        cond.assert_ok();
        assert_eq!(cond.json()["committed"], true);
        // 1 prior commit + 1 status GET + 1 commit PUT = 3 total.
        http.assert_sent_count(3);

        Ok(())
    })
    .await
}

#[laravel::test]
async fn webpay_request_validation_rejects_short_or_timeout_tokens_when_enabled()
-> laravel::Result<()> {
    let app = common::configure()
        .with_config(|config, _| {
            config
                .section_mut::<TransbankConfig>()
                .validate_webpay_requests = true;
        })
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/payment/confirm", confirm_handler);
            });
        })
        .create();

    app.get("/payment/confirm?token_ws=too-short")
        .await
        .assert_status(422);

    // Tokenless timeout fails validation.
    app.get("/payment/confirm?TBK_ORDEN_COMPRA=order-1&TBK_ID_SESION=no-session-id")
        .await
        .assert_status(422);

    // Valid 64-char TBK_TOKEN + TBK_ORDEN_COMPRA passes validation.
    app.get(format!(
        "/payment/confirm?TBK_TOKEN={VALID_TOKEN}&TBK_ORDEN_COMPRA=order-1"
    ))
    .await
    .assert_ok();

    Ok(())
}

#[laravel::test]
async fn protect_transaction_caches_issued_tokens_and_blocks_replays() -> laravel::Result<()> {
    let app = common::configure()
        .with_config(|config, _| {
            config.section_mut::<TransbankConfig>().protect.enabled = true;
        })
        .with_routing(|routing, _| {
            routing.web(|route| {
                route
                    .get("/payment/confirm", async || "ok")
                    .middleware(ProtectTransaction);
            });
        })
        .create();

    app.scope(async || {
        let _http = client::fake().with(
            "webpay3gint.transbank.cl/*",
            client::response()
                .status(200)
                .header("content-type", "application/json")
                .json(json!({
                    "token": VALID_TOKEN,
                    "url": "https://webpay3gint.transbank.cl/init",
                })),
        );

        // Unknown token is rejected with 404.
        app.get("/payment/confirm?token_ws=unknown")
            .await
            .assert_not_found();

        // Missing token is rejected with 404.
        app.get("/payment/confirm").await.assert_not_found();

        // Creating a transaction caches the token via SaveTransactionToken listener.
        let response =
            webpay::create("order-protect", 1000.0, "https://shop.test/payment/confirm").await?;
        assert_eq!(response.token(), VALID_TOKEN);

        // First callback succeeds and consumes the token.
        app.get(format!("/payment/confirm?token_ws={VALID_TOKEN}"))
            .await
            .assert_ok()
            .assert_see("ok");

        // Second (replayed) callback fails with 404.
        app.get(format!("/payment/confirm?token_ws={VALID_TOKEN}"))
            .await
            .assert_not_found();

        Ok(())
    })
    .await
}

#[laravel::test]
async fn route_redirect_and_failure_middleware_bounce_post_to_303_get() -> laravel::Result<()> {
    let app = common::configure()
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/payment/confirm", async || "confirm-get");
                RouteRedirect::register(route, "/payment/confirm");
                RouteRedirect::to(route, "/payment/alt", "/payment/failed");

                route
                    .post("/payment/mw", async || "post-unreachable")
                    .middleware(RedirectTransbankFailure::new().to("/payment/mw-done"));
                route
                    .get("/payment/mw", async || "get-allowed")
                    .middleware(RedirectTransbankFailure::new());
            });
        })
        .create();

    // Empty POST aborts with 404.
    app.post("/payment/confirm").await.assert_not_found();

    // Cross-site POST with TBK params redirects 303 with query params preserved.
    let res = app
        .post("/payment/confirm")
        .form([
            ("TBK_TOKEN", VALID_TOKEN),
            ("TBK_ORDEN_COMPRA", "order-99"),
            ("TBK_ID_SESION", "no-session-id"),
        ])
        .await;
    res.assert_status(303);
    let location = res.header("location").expect("location header");
    assert!(location.starts_with("/payment/confirm?"));
    assert!(location.contains(&format!("TBK_TOKEN={VALID_TOKEN}")));
    assert!(location.contains("TBK_ORDEN_COMPRA=order-99"));

    // Custom destination route redirect.
    let alt = app
        .post("/payment/alt")
        .form([("token_ws", VALID_TOKEN)])
        .await;
    alt.assert_status(303);
    assert_eq!(
        alt.header("location"),
        Some(format!("/payment/failed?token_ws={VALID_TOKEN}").as_str())
    );

    // Middleware bounces POST and allows GET through.
    let mw_post = app
        .post("/payment/mw")
        .form([("token_ws", VALID_TOKEN)])
        .await;
    mw_post.assert_status(303);
    assert_eq!(
        mw_post.header("location"),
        Some(format!("/payment/mw-done?token_ws={VALID_TOKEN}").as_str())
    );
    app.get("/payment/mw")
        .await
        .assert_ok()
        .assert_see("get-allowed");

    Ok(())
}
