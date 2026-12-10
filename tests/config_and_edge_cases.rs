//! Edge-case tests for environment configuration, Oneclick token protection, `WebpayRequest`
//! fail shapes, `commit_unless`, and optional Inertia location redirects.

mod common;

#[cfg(feature = "inertia")]
use laracrust_transbank::Response;
use laracrust_transbank::{
    EmulatorLocale, ProtectTransaction, TransbankConfig, TransbankEnvironment, WebpayRequest,
    oneclick,
};
use laravel::http::{Json, client};
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const VALID_TOKEN: &str = "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789";

#[laravel::test]
async fn config_reads_all_environment_variables() -> laravel::Result<()> {
    let app = common::configure()
        .with_envs([
            ("TRANSBANK_ENV", "production"),
            ("WEBPAY_KEY", "597011111111"),
            ("WEBPAY_SECRET", "wp-secret"),
            ("ONECLICK_KEY", "597022222222"),
            ("ONECLICK_SECRET", "oc-secret"),
            ("TRANSBANK_EMULATOR_PATH", "/custom/emu/"),
            ("TRANSBANK_EMULATOR_LOCALE", "es-CL"),
            ("TRANSBANK_PROTECT", "true"),
            ("TRANSBANK_PROTECT_CACHE", "memory"),
        ])
        .create();

    app.scope(async || {
        let app_config = laravel::config();
        let cfg = app_config.section::<TransbankConfig>();
        assert_eq!(cfg.environment, TransbankEnvironment::Production);
        assert!(cfg.environment.is_production());
        assert!(!cfg.environment.is_not_production());
        assert_eq!(cfg.credentials.webpay.key, "597011111111");
        assert_eq!(cfg.credentials.webpay.secret, "wp-secret");
        assert_eq!(cfg.credentials.oneclick.key, "597022222222");
        assert_eq!(cfg.credentials.oneclick.secret, "oc-secret");
        assert_eq!(cfg.emulator_path(), "custom/emu");
        assert_eq!(cfg.emulator.locale, EmulatorLocale::Es);
        assert!(cfg.protect.enabled);
        assert_eq!(cfg.protect.store.as_deref(), Some("memory"));
        Ok(())
    })
    .await
}

#[laravel::test]
async fn protect_transaction_disabled_still_blocks_tokenless_but_allows_any_token()
-> laravel::Result<()> {
    let app = common::configure()
        .with_routing(|routing, _| {
            routing.web(|route| {
                route
                    .get("/return", async || "allowed")
                    .middleware(ProtectTransaction);
            });
        })
        .create();

    app.get("/return").await.assert_not_found();
    app.get("/return?token_ws=any-token")
        .await
        .assert_ok()
        .assert_see("allowed");

    Ok(())
}

#[laravel::test]
async fn protect_transaction_caches_oneclick_registration_tokens() -> laravel::Result<()> {
    let app = common::configure()
        .with_config(|config, _| {
            config.section_mut::<TransbankConfig>().protect.enabled = true;
        })
        .with_routing(|routing, _| {
            routing.web(|route| {
                route
                    .get("/oneclick/confirm", async || "confirmed")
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
                    "url_webpay": "https://webpay3gint.transbank.cl/inscription",
                })),
        );

        let reg = oneclick::register("alice", "alice@test.cl", "/oneclick/confirm").await?;
        assert_eq!(reg.token(), VALID_TOKEN);

        app.get(format!("/oneclick/confirm?TBK_TOKEN={VALID_TOKEN}"))
            .await
            .assert_ok()
            .assert_see("confirmed");

        app.get(format!("/oneclick/confirm?TBK_TOKEN={VALID_TOKEN}"))
            .await
            .assert_not_found();

        Ok(())
    })
    .await
}

async fn fail_shape_handler(mut request: WebpayRequest) -> laravel::Result<Json<Value>> {
    let is_error = request.is_error();
    let is_successful = request.is_successful().await?;
    Ok(Json(json!({
        "is_error": is_error,
        "is_successful": is_successful,
    })))
}

async fn commit_unless_handler(mut request: WebpayRequest) -> laravel::Result<Json<Value>> {
    let committed = request
        .commit_unless(|status, _| status.amount() == Some(9999.0))
        .await?
        .is_some();
    Ok(Json(json!({ "committed": committed })))
}

#[laravel::test]
async fn webpay_request_treats_both_token_ws_and_tbk_token_as_error_and_supports_commit_unless()
-> laravel::Result<()> {
    let app = common::configure()
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/fail-shape", fail_shape_handler);
                route.get("/commit-unless", commit_unless_handler);
            });
        })
        .create();

    app.scope(async || {
        let http = client::fake().with(
            "webpay3gint.transbank.cl/*",
            client::response()
                .status(200)
                .header("content-type", "application/json")
                .json(json!({
                    "amount": 9999,
                    "status": "INITIALIZED",
                    "response_code": 0,
                })),
        );

        let res = app
            .get(format!(
                "/fail-shape?token_ws={VALID_TOKEN}&TBK_TOKEN={VALID_TOKEN}&TBK_ORDEN_COMPRA=ord-1"
            ))
            .await;
        res.assert_ok();
        let body = res.json();
        assert_eq!(body["is_error"], true);
        assert_eq!(body["is_successful"], false);
        http.assert_nothing_sent();

        // commit_unless skips commit when condition returns true.
        let skipped = app
            .get(format!("/commit-unless?token_ws={VALID_TOKEN}"))
            .await;
        skipped.assert_ok();
        assert_eq!(skipped.json()["committed"], false);
        // Only status GET was sent; no commit PUT.
        http.assert_sent_count(1);

        Ok(())
    })
    .await
}

#[cfg(feature = "inertia")]
#[laravel::test]
async fn response_converts_to_inertia_external_location() {
    struct TestInertia;

    impl laravel::inertia::Middleware for TestInertia {}

    let app = common::configure()
        .with_middleware(|middleware, _| {
            middleware.web(|web| {
                web.append(laravel::inertia::middleware(TestInertia));
            });
        })
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/inertia-pay", async || {
                    Response::webpay("tok123", "https://webpay.test/pay").to_inertia_location()
                });
            });
        })
        .create();

    let res = app.get("/inertia-pay").header("x-inertia", "true").await;
    res.assert_status(409);
    assert_eq!(
        res.header("x-inertia-location"),
        Some("https://webpay.test/pay?token_ws=tok123")
    );
}
