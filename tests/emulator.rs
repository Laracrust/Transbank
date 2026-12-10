//! Integration tests for the local Webpay emulator, views, locales, and production boot guard.

mod common;

use laracrust_transbank::{TransbankConfig, TransbankError, oneclick, webpay};
use laravel::testing::prelude::*;

#[laravel::test]
async fn emulator_refuses_to_boot_in_production() {
    let error = common::configure()
        .with_envs([("APP_ENV", "production"), ("TRANSBANK_EMULATOR", "true")])
        .create()
        .boot()
        .await
        .expect_err("emulator must not boot in production")
        .to_string();

    assert!(error.contains("Transbank Emulator should be disabled on production."));
}

#[laravel::test(app = common::create_with_emulator)]
async fn emulator_full_approve_reject_abort_and_post_flows(
    app: Application,
) -> laravel::Result<()> {
    // Missing token returns 404 on show and submit.
    app.get("/transbank/emulator").await.assert_not_found();
    app.post("/transbank/emulator").await.assert_not_found();

    // 1. Create a transaction; emulator returns 64-char hex token pointing at local show route.
    let created = webpay::create("order-emu-1", 12500.0, "/shop/return").await?;
    assert_eq!(created.token().len(), 64);
    assert!(created.url().ends_with("/transbank/emulator"));

    // Status before commit is INITIALIZED.
    let initial = webpay::status(created.token()).await?;
    assert_eq!(initial.status(), Some("INITIALIZED"));
    assert_eq!(initial.buy_order(), Some("order-emu-1"));

    // Show page renders English by default and Spanish when Accept-Language requests es.
    app.get(format!("/transbank/emulator?token_ws={}", created.token()))
        .await
        .assert_ok()
        .assert_see("$12.500")
        .assert_see("order-emu-1")
        .assert_see("Approved");

    app.get(format!("/transbank/emulator?token_ws={}", created.token()))
        .header("accept-language", "es-CL,es;q=0.9")
        .await
        .assert_ok()
        .assert_see("Aprobada")
        .assert_see("Orden de compra");

    // Submit approval -> 303 redirect to return_url?token_ws=...
    let approved_redirect = app
        .post("/transbank/emulator")
        .form([("token_ws", created.token()), ("result", "approve")])
        .await;
    approved_redirect.assert_status(303);
    assert_eq!(
        approved_redirect.header("location"),
        Some(format!("/shop/return?token_ws={}", created.token()).as_str())
    );

    // Commit returns AUTHORIZED with card_number 0000 -> credit_card_number() == Some(0).
    let committed = webpay::commit(created.token()).await?;
    assert!(committed.is_successful());
    assert_eq!(committed.status(), Some("AUTHORIZED"));
    assert_eq!(committed.response_code(), Some(0));
    assert_eq!(committed.payment_type_code(), Some("VD"));
    assert_eq!(committed.credit_card_number(), Some(0));

    // Subsequent status returns the committed snapshot.
    let after_status = webpay::status(created.token()).await?;
    assert_eq!(after_status.status(), Some("AUTHORIZED"));

    // 2. Rejected flow.
    let rejected_res = webpay::create("order-emu-2", 5000.0, "/shop/return").await?;
    app.post("/transbank/emulator")
        .form([("token_ws", rejected_res.token()), ("result", "reject")])
        .await
        .assert_status(303);
    let rejected = webpay::commit(rejected_res.token()).await?;
    assert!(rejected.is_not_successful());
    assert_eq!(rejected.status(), Some("FAILED"));
    assert_eq!(rejected.response_code(), Some(-1));
    assert_eq!(rejected.authorization_code(), Some("000000"));

    // 3. Aborted flow sends TBK_TOKEN + TBK_* and commit returns 422 JSON payload.
    let aborted_res = webpay::create("order-emu-3", 2000.0, "/shop/return").await?;
    let abort_redirect = app
        .post("/transbank/emulator")
        .form([("token_ws", aborted_res.token()), ("result", "abort")])
        .await;
    abort_redirect.assert_status(303);
    let abort_loc = abort_redirect.header("location").expect("location");
    assert!(abort_loc.contains(&format!("TBK_TOKEN={}", aborted_res.token())));
    assert!(abort_loc.contains("TBK_ORDEN_COMPRA=order-emu-3"));
    assert!(abort_loc.contains("TBK_ID_SESION=no-session-id"));

    let aborted_commit = webpay::commit(aborted_res.token()).await?;
    assert!(aborted_commit.is_not_successful());
    assert_eq!(
        aborted_commit.error_message(),
        Some("Transaction has an invalid finished state: aborted")
    );

    // 4. POST return method renders auto-submitting form with custom token_key and tbk=all.
    let post_res = webpay::create("order-emu-4", 1000.0, "/shop/return").await?;
    app.post("/transbank/emulator")
        .form([
            ("token_ws", post_res.token()),
            ("result", "approve"),
            ("method", "post"),
            ("token_key", "TOKEN_WS"),
            ("tbk", "all"),
        ])
        .await
        .assert_ok()
        .assert_see("id=\"transbank-emulator-return\"")
        .assert_see("name=\"TOKEN_WS\"")
        .assert_see("name=\"TBK_ORDEN_COMPRA\"");

    // 5. Unknown token returns 404 Client error; non-emulated endpoints return 501 Server error.
    let missing = webpay::commit("nonexistent").await.expect_err("404 fails");
    assert!(matches!(missing, TransbankError::Client { .. }));
    assert_eq!(missing.response().map(|r| r.status().as_u16()), Some(404));

    let refund_err = webpay::refund(created.token(), 1000.0)
        .await
        .expect_err("501 fails");
    assert!(refund_err.is_server());
    assert_eq!(
        refund_err.response().map(|r| r.status().as_u16()),
        Some(501)
    );

    let oneclick_err = oneclick::register("u", "u@test.cl", "/return")
        .await
        .expect_err("501 fails");
    assert!(oneclick_err.is_server());
    assert_eq!(
        oneclick_err.response().map(|r| r.status().as_u16()),
        Some(501)
    );

    Ok(())
}

#[laravel::test]
async fn emulator_respects_custom_path() -> laravel::Result<()> {
    let app = common::configure()
        .with_config(|config, _| {
            let tbk = config.section_mut::<TransbankConfig>();
            tbk.emulator.enabled = true;
            tbk.emulator.path = "/dev/fake-webpay/".to_owned();
        })
        .create();

    app.scope(async || {
        let created = webpay::create("custom-path-1", 3000.0, "/done").await?;
        assert!(created.url().ends_with("/dev/fake-webpay"));

        app.get(format!("/dev/fake-webpay?token_ws={}", created.token()))
            .await
            .assert_ok()
            .assert_see("$3.000");

        Ok(())
    })
    .await
}
