//! Tests for the Transbank HTTP client headers, retries, and error classification.

mod common;

use laracrust_transbank::{
    ApiRequest, Client, INTEGRATION_SECRET, LogLevel, ONECLICK_INTEGRATION_KEY, TransbankConfig,
    TransbankEnvironment, TransbankError, VERSION, WEBPAY_INTEGRATION_KEY,
};
use laravel::http::{Method, client};
use laravel::testing::prelude::*;
use serde_json::{Map, json};

#[laravel::test(app = common::create)]
async fn client_sends_integration_headers_version_and_user_agent(
    _app: Application,
) -> laravel::Result<()> {
    let http = client::fake().with(
        "webpay3gint.transbank.cl/*",
        client::response()
            .status(200)
            .header("content-type", "application/json")
            .json(json!({ "ok": true })),
    );

    let transbank = laravel::resolve::<Client>().await?;
    let mut attrs = Map::new();
    attrs.insert("foo".to_owned(), json!("bar"));
    let request = ApiRequest::make("webpay", "create", attrs);

    let response = transbank
        .send(
            Method::POST,
            "rswebpaytransaction/api/webpay/{api_version}/transactions",
            &request,
        )
        .await?;

    assert_eq!(response.json()["ok"], true);
    http.assert_sent(|req| {
        req.method() == Method::POST
            && req.url()
                == "https://webpay3gint.transbank.cl/rswebpaytransaction/api/webpay/v1.3/transactions"
            && req.has_header(Client::HEADER_KEY, WEBPAY_INTEGRATION_KEY)
            && req.has_header(Client::HEADER_SECRET, INTEGRATION_SECRET)
            && req.has_header("user-agent", &format!("rust:laracrust/transbank/{VERSION}"))
            && req.data()["foo"] == "bar"
    });

    Ok(())
}

#[laravel::test]
async fn client_uses_production_endpoint_and_oneclick_credentials() -> laravel::Result<()> {
    let app = common::configure()
        .with_config(|config, _| {
            let tbk = config.section_mut::<TransbankConfig>();
            tbk.environment = TransbankEnvironment::Production;
            tbk.credentials.oneclick.key = "prod-key".to_owned();
            tbk.credentials.oneclick.secret = "prod-secret".to_owned();
        })
        .create();

    app.scope(async || {
        let http = client::fake().with(
            "webpay3g.transbank.cl/*",
            client::response()
                .status(200)
                .header("content-type", "application/json")
                .json(json!({ "status": "ok" })),
        );

        let transbank = laravel::resolve::<Client>().await?;
        let request = ApiRequest::make("oneclick", "status", Map::new());
        transbank
            .send(Method::GET, "rswebpaytransaction/api/oneclick/{api_version}/transactions/ord", &request)
            .await?;

        http.assert_sent(|req| {
            req.url()
                == "https://webpay3g.transbank.cl/rswebpaytransaction/api/oneclick/v1.3/transactions/ord"
                && req.has_header(Client::HEADER_KEY, "prod-key")
                && req.has_header(Client::HEADER_SECRET, "prod-secret")
        });

        Ok(())
    })
    .await
}

#[laravel::test(app = common::create)]
async fn client_retries_connection_and_5xx_but_never_retries_4xx_refunds_or_capture(
    _app: Application,
) -> laravel::Result<()> {
    // Retries connection error and 500 on safe endpoint.
    let http = client::fake().with(
        "webpay3gint.transbank.cl/safe/*",
        client::sequence()
            .push(client::failed_connection())
            .push(
                client::response()
                    .status(503)
                    .header("content-type", "application/json")
                    .json(json!({ "error_message": "temporary" })),
            )
            .push(
                client::response()
                    .status(200)
                    .header("content-type", "application/json")
                    .json(json!({ "recovered": true })),
            ),
    );

    let transbank = laravel::resolve::<Client>().await?;
    let req = ApiRequest::make("webpay", "status", Map::new());
    let resp = transbank
        .send(Method::GET, "safe/transactions/tok", &req)
        .await?;
    assert_eq!(resp.json()["recovered"], true);
    http.assert_sent_count(3);
    drop(http);

    // Never retries /refunds even on 500.
    let http_refund = client::fake().with(
        "webpay3gint.transbank.cl/*",
        client::response()
            .status(500)
            .header("content-type", "application/json")
            .json(json!({ "error_message": "boom" })),
    );
    let err = transbank
        .send(
            Method::POST,
            "rswebpaytransaction/api/webpay/{api_version}/transactions/t/refunds",
            &req,
        )
        .await
        .expect_err("500 fails");
    assert!(err.is_server());
    assert_eq!(err.log_level(), LogLevel::Critical);
    assert_eq!(err.to_string(), "boom");
    http_refund.assert_sent_count(1);
    drop(http_refund);

    // Never retries /capture even on connection failure.
    let http_capture =
        client::fake().with("webpay3gint.transbank.cl/*", client::failed_connection());
    let err = transbank
        .send(
            Method::PUT,
            "rswebpaytransaction/api/webpay/{api_version}/transactions/t/capture",
            &req,
        )
        .await
        .expect_err("network fails");
    assert!(err.is_network());
    assert_eq!(
        err.to_string(),
        "Could not establish connection with Transbank."
    );
    http_capture.assert_sent_count(1);
    drop(http_capture);

    // Never retries 4xx client errors.
    let http_400 = client::fake().with(
        "webpay3gint.transbank.cl/*",
        client::response()
            .status(400)
            .header("content-type", "application/json")
            .json(json!({ "error_message": "Invalid buy_order" })),
    );
    let err = transbank
        .send(
            Method::POST,
            "rswebpaytransaction/api/webpay/{api_version}/transactions",
            &req,
        )
        .await
        .expect_err("400 fails");
    assert!(matches!(err, TransbankError::Client { .. }));
    assert_eq!(err.log_level(), LogLevel::Error);
    assert_eq!(err.to_string(), "Invalid buy_order");
    assert_eq!(err.response().map(|r| r.status().as_u16()), Some(400));
    http_400.assert_sent_count(1);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn client_allows_422_and_204_and_rejects_redirect_or_non_json(
    _app: Application,
) -> laravel::Result<()> {
    let transbank = laravel::resolve::<Client>().await?;
    let req = ApiRequest::make("oneclick", "delete", Map::new());

    // 422 JSON passes through intact.
    let http_422 = client::fake().with(
        "webpay3gint.transbank.cl/*",
        client::response()
            .status(422)
            .header("content-type", "application/json")
            .json(json!({ "error_message": "Transaction aborted" })),
    );
    let resp = transbank.send(Method::PUT, "tx/tok", &req).await?;
    assert_eq!(resp.status(), 422);
    assert_eq!(resp.json()["error_message"], "Transaction aborted");
    http_422.assert_sent(|r| r.has_header(Client::HEADER_KEY, ONECLICK_INTEGRATION_KEY));
    drop(http_422);

    // 204 No Content passes through cleanly.
    let _http_204 = client::fake().with("webpay3gint.transbank.cl/*", 204);
    let resp = transbank.send(Method::DELETE, "inscriptions", &req).await?;
    assert_eq!(resp.status(), 204);
    drop(_http_204);

    // 3xx redirect becomes Server error.
    let _http_302 = client::fake().with(
        "webpay3gint.transbank.cl/*",
        client::response()
            .status(302)
            .header("location", "https://evil.example"),
    );
    let err = transbank
        .send(Method::GET, "tx/tok", &req)
        .await
        .expect_err("3xx fails");
    assert!(err.is_server());
    assert_eq!(err.to_string(), "A redirection was returned.");
    drop(_http_302);

    // Non-JSON body becomes Server error.
    let _http_html = client::fake().with(
        "webpay3gint.transbank.cl/*",
        client::response()
            .status(200)
            .header("content-type", "text/html")
            .body("<html>error</html>"),
    );
    let err = transbank
        .send(Method::GET, "tx/tok", &req)
        .await
        .expect_err("html fails");
    assert!(err.is_server());
    assert_eq!(err.to_string(), "Non-JSON response received.");

    Ok(())
}
