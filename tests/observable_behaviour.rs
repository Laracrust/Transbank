//! Behaviour of the public accessors, errors, callback extractor, and failure redirects.

mod common;

use laracrust_transbank::events::TransactionCreating;
use laracrust_transbank::{
    ApiRequest, Client, LogLevel, RedirectTransbankFailure, Transaction, TransactionDetailed,
    TransbankConfig, TransbankError, WebpayRequest, webpay,
};
use laravel::Application;
use laravel::event::Event;
use laravel::http::{Json, Method, StatusCode, client};
use laravel::testing::prelude::*;
use serde_json::{Map, Value, json};

fn map_from(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

fn json_response(status: u16, body: Value) -> client::FakeResponse {
    client::response()
        .status(status)
        .header("content-type", "application/json")
        .json(body)
}

#[laravel::test]
fn transaction_exposes_every_transbank_field() {
    let tx = Transaction::make(
        "webpay",
        "capture",
        map_from(json!({
            "vci": "TSY",
            "session_id": "sess-1",
            "accounting_date": "0522",
            "transaction_date": "2026-05-22T10:00:00Z",
            "authorization_code": "1213",
            "payment_type_code": "VN",
            "response_code": 0,
            "installments_number": 3,
            "installments_amount": 333.5,
            "balance": 100,
            "nullified_amount": 200,
            "captured_amount": 300,
            "type": "NULLIFIED",
            "tbk_user": "user-token",
            "card_type": "Visa",
            "error_message": "nope",
            "token": "tok",
        })),
    );

    assert_eq!((tx.service(), tx.action()), ("webpay", "capture"));
    assert_eq!(tx.attributes().len(), 17);
    assert_eq!(tx.get("vci"), Some(&json!("TSY")));
    assert_eq!(tx.get("absent"), None);
    assert_eq!(tx.vci(), Some("TSY"));
    assert_eq!(tx.session_id(), Some("sess-1"));
    assert_eq!(tx.accounting_date(), Some("0522"));
    assert_eq!(tx.transaction_date(), Some("2026-05-22T10:00:00Z"));
    assert_eq!(tx.authorization_code(), Some("1213"));
    assert_eq!(tx.payment_type_code(), Some("VN"));
    assert_eq!(tx.response_code(), Some(0));
    assert_eq!(tx.installments_number(), Some(3));
    assert_eq!(tx.installments_amount(), Some(333.5));
    assert_eq!(tx.balance(), Some(100.0));
    assert_eq!(tx.nullified_amount(), Some(200.0));
    assert_eq!(tx.captured_amount(), Some(300.0));
    assert_eq!(tx.refund_type(), Some("NULLIFIED"));
    assert_eq!(tx.tbk_user(), Some("user-token"));
    assert_eq!(tx.card_type(), Some("Visa"));
    assert_eq!(tx.error_message(), Some("nope"));
    assert_eq!(tx.token(), Some("tok"));
    assert_eq!(tx.status(), None);
    assert_eq!(tx.credit_card_number(), None);
}

#[laravel::test]
fn detailed_transaction_exposes_parent_fields_and_child_cards() {
    let attributes = json!({
        "buy_order": "parent",
        "accounting_date": "0522",
        "transaction_date": "2026-05-22T10:00:00Z",
        "type": "REVERSED",
        "authorization_code": "1213",
        "captured_amount": 900,
        "response_code": -2,
        "card_detail": { "card_number": "1111" },
        "details": [{ "card_detail": { "card_number": "2222" } }, "not-an-object"],
    });
    let tx = TransactionDetailed::make("oneclick", "capture", map_from(attributes.clone()));

    assert_eq!((tx.service(), tx.action()), ("oneclick", "capture"));
    assert_eq!(tx.buy_order(), Some("parent"));
    assert_eq!(tx.accounting_date(), Some("0522"));
    assert_eq!(tx.transaction_date(), Some("2026-05-22T10:00:00Z"));
    assert_eq!(tx.refund_type(), Some("REVERSED"));
    assert_eq!(tx.authorization_code(), Some("1213"));
    assert_eq!(tx.captured_amount(), Some(900.0));
    assert_eq!(tx.response_code(), Some(-2));
    assert_eq!(tx.get("buy_order"), Some(&json!("parent")));
    assert_eq!(tx.attributes(), &map_from(attributes.clone()));
    assert_eq!(serde_json::to_value(&tx).expect("serializes"), attributes);

    // A child's own card wins over the parent's; non-object entries are skipped.
    let children = tx.details();
    assert_eq!(children.len(), 1);
    assert_eq!(children[0].credit_card_number(), Some(2222));
    assert_eq!(children[0].action(), "capture");

    let empty = TransactionDetailed::make("oneclick", "status", Map::new());
    assert!(empty.details().is_empty());
}

#[laravel::test]
fn api_request_compares_debugs_and_serializes_its_attributes() {
    let attrs = map_from(json!({ "buy_order": "o-1" }));
    let request = ApiRequest::make("webpay", "create", attrs.clone());

    assert_eq!(request, ApiRequest::make("webpay", "create", attrs.clone()));
    assert_ne!(
        request,
        ApiRequest::make("oneclick", "create", attrs.clone())
    );
    assert_ne!(request, ApiRequest::make("webpay", "refund", attrs));
    assert_eq!(request.get("buy_order"), Some(json!("o-1")));
    assert_eq!(request.get("absent"), None);
    assert_eq!(
        serde_json::to_value(&request).expect("serializes"),
        json!({ "buy_order": "o-1" })
    );

    let debug = format!("{request:?}");
    assert!(debug.contains("webpay") && debug.contains("create") && debug.contains("o-1"));
}

#[laravel::test(app = common::create)]
async fn errors_carry_the_request_and_response_that_caused_them(
    _app: Application,
) -> laravel::Result<()> {
    let transbank = laravel::resolve::<Client>().await?;
    let request = ApiRequest::make("webpay", "status", Map::new());

    let _http = client::fake().with(
        "webpay3gint.transbank.cl/*",
        json_response(403, json!({ "code": "no-message" })),
    );
    let err = transbank
        .send(Method::GET, "tx/{api_version}", &request)
        .await
        .expect_err("403 fails");
    assert!(err.is_client() && !err.is_server() && !err.is_network() && !err.is_unknown());
    // Without `error_message`, the raw body is the message.
    assert_eq!(err.to_string(), r#"{"code":"no-message"}"#);
    assert_eq!(err.api_request(), Some(&request));
    let snapshot = err.response().expect("snapshot");
    assert_eq!(snapshot.status(), 403);
    assert_eq!(snapshot.url(), "https://webpay3gint.transbank.cl/tx/v1.3");
    assert_eq!(snapshot.body(), r#"{"code":"no-message"}"#);
    assert_eq!(snapshot.json(), Some(json!({ "code": "no-message" })));
    assert_eq!(snapshot.headers()["content-type"], "application/json");
    drop(_http);

    let _http = client::fake().with(
        "webpay3gint.transbank.cl/*",
        client::response()
            .status(200)
            .header("content-type", "application/json")
            .body("{broken"),
    );
    let err = transbank
        .send(Method::GET, "tx", &request)
        .await
        .expect_err("broken JSON fails");
    assert!(err.is_server());
    assert_eq!(err.to_string(), "Non-JSON response received.");
    assert_eq!(err.response().expect("snapshot").json(), None);
    drop(_http);

    let unknown_service = ApiRequest::make("patpass", "status", Map::new());
    let err = transbank
        .send(Method::GET, "tx", &unknown_service)
        .await
        .expect_err("no credentials");
    assert!(matches!(err, TransbankError::InvalidConfiguration { .. }));
    assert!(err.to_string().contains("patpass"));
    assert_eq!(err.log_level(), LogLevel::Critical);
    assert!(err.api_request().is_none() && err.response().is_none());

    Ok(())
}

#[laravel::test(app = common::create)]
async fn successful_response_exposes_headers_body_and_url(
    _app: Application,
) -> laravel::Result<()> {
    let _http = client::fake().with(
        "webpay3gint.transbank.cl/*",
        json_response(200, json!({ "a": 1 })),
    );
    let transbank = laravel::resolve::<Client>().await?;
    let response = transbank
        .send(
            Method::GET,
            "tx",
            &ApiRequest::make("webpay", "status", Map::new()),
        )
        .await?;

    assert_eq!(response.url(), "https://webpay3gint.transbank.cl/tx");
    assert_eq!(response.body(), r#"{"a":1}"#);
    assert_eq!(response.headers()["content-type"], "application/json");
    assert_eq!(response.json_object(), map_from(json!({ "a": 1 })));
    assert_eq!(transbank.config().credentials.webpay.key, "597055555532");

    Ok(())
}

#[laravel::test]
async fn one_retry_attempt_sends_a_failing_request_only_once() -> laravel::Result<()> {
    let app = common::configure()
        .with_config(|config, _| {
            config.section_mut::<TransbankConfig>().http.retries = 1;
        })
        .create();

    app.scope(async || {
        let http = client::fake().with("webpay3gint.transbank.cl/*", json_response(503, json!({})));
        let err = webpay::status("tok").await.expect_err("503 fails");

        assert!(err.is_server());
        http.assert_sent_count(1);
        Ok(())
    })
    .await
}

#[laravel::test]
async fn unsendable_credentials_surface_as_an_unknown_error() -> laravel::Result<()> {
    let app = common::configure()
        .with_config(|config, _| {
            config
                .section_mut::<TransbankConfig>()
                .credentials
                .webpay
                .secret = "line\nbreak".to_owned();
        })
        .create();

    app.scope(async || {
        let http = client::fake().with("webpay3gint.transbank.cl/*", json_response(200, json!({})));
        let err = webpay::status("tok").await.expect_err("invalid header");

        assert!(err.is_unknown(), "{err:?}");
        assert_eq!(
            err.to_string(),
            "An error occurred when communicating with Transbank."
        );
        assert_eq!(err.api_request().map(ApiRequest::action), Some("status"));
        assert!(err.response().is_none());
        http.assert_sent_count(0);
        Ok(())
    })
    .await
}

#[laravel::test]
async fn failing_pre_send_listener_stops_the_request() -> laravel::Result<()> {
    let app = common::configure()
        .with_events(|events, _| {
            events.listen_at_dispatch(async |_event: Event<TransactionCreating>| {
                Err::<(), _>(laravel::Error::from(TransbankError::InvalidConfiguration {
                    message: "vetoed".to_owned(),
                }))
            });
        })
        .create();

    app.scope(async || {
        let http = client::fake().with("webpay3gint.transbank.cl/*", json_response(200, json!({})));
        let err = webpay::create("o-1", 100.0, "https://shop.test/confirm")
            .await
            .expect_err("listener vetoes");

        assert!(err.is_unknown());
        assert!(err.to_string().starts_with("Event listener failed:"));
        http.assert_sent_count(0);
        Ok(())
    })
    .await
}

#[laravel::test]
async fn facade_without_the_provider_explains_how_to_register_it() -> laravel::Result<()> {
    let app = Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .create();

    app.scope(async || {
        let err = webpay::status("tok").await.expect_err("not registered");

        assert!(matches!(err, TransbankError::InvalidConfiguration { .. }));
        assert!(err.to_string().contains("add TransbankServiceProvider"));
        Ok(())
    })
    .await
}

async fn inspect(mut request: WebpayRequest) -> laravel::Result<Json<Value>> {
    let skipped = request
        .commit_unless(|status, _| status.amount() == Some(1000.0))
        .await
        .map(|tx| tx.is_some())
        .map_err(|error| error.to_string());

    Ok(Json(json!({
        "path": request.request().path(),
        "token": request.token(),
        "session": request.session_id(),
        "not_error": request.is_not_error(),
        "committed": skipped,
    })))
}

async fn without_token(mut request: WebpayRequest) -> laravel::Result<Json<Value>> {
    let commit = request
        .transaction()
        .await
        .map(|_| ())
        .map_err(|error| error.to_string());
    let status = request
        .status()
        .await
        .map(|_| ())
        .map_err(|error| error.to_string());

    Ok(Json(json!({
        "commit": commit,
        "status": status,
        "buy_order": request.buy_order().await?,
        "failed": request.is_not_successful().await?,
    })))
}

#[laravel::test]
async fn webpay_request_skips_the_commit_and_reports_missing_tokens() -> laravel::Result<()> {
    let app = common::configure()
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/inspect", inspect);
                route.get("/without-token", without_token);
            });
        })
        .create();

    app.scope(async || {
        let http = client::fake().with(
            "webpay3gint.transbank.cl/*",
            json_response(200, json!({ "amount": 1000 })),
        );

        let body: Value = app
            .get("/inspect?TOKEN_WS=abc&TBK_ID_SESION=sess")
            .await
            .json();
        assert_eq!(body["path"], "/inspect");
        assert_eq!(body["token"], "abc");
        assert_eq!(body["session"], "sess");
        assert_eq!(body["not_error"], true);
        // The predicate matched, so only the status query was sent.
        assert_eq!(body["committed"], json!({ "Ok": false }));
        http.assert_sent_count(1);

        let body: Value = app.get("/without-token").await.json();
        let missing = json!({ "Err": "No Webpay token present on the request." });
        assert_eq!(body["commit"], missing);
        assert_eq!(body["status"], missing);
        assert_eq!(body["buy_order"], "");
        assert_eq!(body["failed"], true);
        http.assert_sent_count(1);

        Ok(())
    })
    .await
}

#[laravel::test]
async fn failure_redirect_reads_json_bodies_and_honors_status_and_default_target()
-> laravel::Result<()> {
    let app = common::configure()
        .with_routing(|routing, _| {
            routing.web(|route| {
                route
                    .post("/same", async || "unreachable")
                    .middleware(RedirectTransbankFailure::default());
                route.post("/temporary", async || "unreachable").middleware(
                    RedirectTransbankFailure::new()
                        .to("/done?from=tbk")
                        .status(StatusCode::TEMPORARY_REDIRECT),
                );
            });
        })
        .create();

    // Without Transbank parameters the target is the request's own URL, untouched.
    let bare = app.post("/same?other=1").await;
    bare.assert_status(303);
    let location = bare.header("location").expect("location");
    assert!(location.ends_with("/same?other=1"), "{location}");

    // JSON scalars are forwarded; nested values and empty strings are dropped.
    let response = app
        .post("/temporary")
        .json(json!({
            "token_ws": 42,
            "token": true,
            "TBK_TOKEN": "",
            "TBK_ORDEN_COMPRA": ["nested"],
        }))
        .await;
    response.assert_status(307);
    assert_eq!(
        response.header("location"),
        Some("/done?from=tbk&token_ws=42&token=true")
    );

    Ok(())
}
