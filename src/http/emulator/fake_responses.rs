//! Local fake response generator emulating Transbank Webpay Plus v1.3 endpoints.

use std::fmt::Write as _;
use std::sync::Arc;

use laravel::cache::CacheManager;
use laravel::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use laravel::time::Dates;
use serde_json::{Map, Value, json};

use crate::api_request::ApiRequest;
use crate::config::TransbankConfig;
use crate::http::emulator::store::{EmulatedTransaction, EmulatorResult, Store};

/// Raw emulated HTTP response returned to [`Client`](crate::http::Client) before validation.
#[derive(Debug, Clone)]
pub struct EmulatedHttpResponse {
    /// HTTP status code produced by the emulator.
    pub status: StatusCode,
    /// HTTP response headers (`Content-Type: application/json`).
    pub headers: HeaderMap,
    /// Raw JSON body string.
    pub body: String,
    /// Full emulated URL for error diagnostics.
    pub url: String,
}

/// Emulates Webpay Plus `create`, `commit`, and `status` endpoints against [`Store`].
///
/// Mirrors `Laragear\Transbank\Http\Emulator\FakeResponses`: non-emulated endpoints (such as
/// `refund`, `capture`, or Oneclick) return HTTP `501 Not Implemented`.
#[derive(Clone)]
pub struct FakeResponses {
    store: Store,
    cache: Arc<CacheManager>,
    config: TransbankConfig,
}

impl FakeResponses {
    /// Creates a new [`FakeResponses`] handler bound to the application's cache and config.
    ///
    /// Called by [`Client`](crate::http::Client) when `config.emulator.enabled` is `true`.
    pub fn make(store: Store, cache: Arc<CacheManager>, config: TransbankConfig) -> Self {
        Self {
            store,
            cache,
            config,
        }
    }

    /// Handles an intercepted Transbank API call and builds an [`EmulatedHttpResponse`].
    ///
    /// Routes Webpay `POST .../transactions`, `PUT .../transactions/{token}`, and
    /// `GET .../transactions/{token}`; every other route returns HTTP `501`.
    pub async fn handle(
        &self,
        method: &Method,
        endpoint: &str,
        api_request: &ApiRequest,
    ) -> EmulatedHttpResponse {
        let full_url = format!(
            "{}{}",
            self.config.environment.base_url().trim_end_matches('/'),
            if endpoint.starts_with('/') {
                endpoint.to_owned()
            } else {
                format!("/{endpoint}")
            }
        );

        let path = endpoint.split('?').next().unwrap_or(endpoint);
        let path = path.trim_end_matches('/');

        if api_request.service() == "webpay"
            && *method == Method::POST
            && path.ends_with("/transactions")
        {
            return self.create_transaction(api_request, full_url).await;
        }

        if api_request.service() == "webpay"
            && let Some(token) = extract_transaction_token(path)
        {
            if *method == Method::PUT {
                return self.commit_transaction(token, full_url).await;
            }
            if *method == Method::GET {
                return self.transaction_status(token, full_url).await;
            }
        }

        json_response(
            StatusCode::NOT_IMPLEMENTED,
            json!({ "error_message": "This endpoint is not emulated." }),
            full_url,
        )
    }

    async fn create_transaction(
        &self,
        api_request: &ApiRequest,
        full_url: String,
    ) -> EmulatedHttpResponse {
        let token = generate_hex_token();
        let attrs = api_request.attributes();

        let emulated = EmulatedTransaction {
            amount: attrs.get("amount").and_then(Value::as_f64).unwrap_or(0.0),
            buy_order: attrs
                .get("buy_order")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            session_id: attrs
                .get("session_id")
                .and_then(Value::as_str)
                .unwrap_or("no-session-id")
                .to_owned(),
            return_url: attrs
                .get("return_url")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            result: None,
            committed: None,
        };

        if let Err(error) = self.store.put(&self.cache, &token, &emulated).await {
            return json_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "error_message": error.to_string() }),
                full_url,
            );
        }

        let show_url = laravel::url::route(crate::http::controllers::emulator::show, ())
            .unwrap_or_else(|_| laravel::url::to(&format!("/{}", self.config.emulator_path())));

        json_response(
            StatusCode::OK,
            json!({
                "token": token,
                "url": show_url,
            }),
            full_url,
        )
    }

    async fn commit_transaction(&self, token: &str, full_url: String) -> EmulatedHttpResponse {
        let Ok(Some(mut transaction)) = self.store.get(&self.cache, token).await else {
            return json_response(
                StatusCode::NOT_FOUND,
                json!({ "error_message": "The transaction does not exist." }),
                full_url,
            );
        };

        let payload = match transaction.result {
            Some(EmulatorResult::Approve) => {
                let code = rand::random_range(1000u16..=9999u16).to_string();
                let mut map = base_payload(&transaction);
                map.insert("vci".to_owned(), json!("TSY"));
                map.insert("status".to_owned(), json!("AUTHORIZED"));
                map.insert("authorization_code".to_owned(), json!(code));
                map.insert("payment_type_code".to_owned(), json!("VD"));
                map.insert("response_code".to_owned(), json!(0));
                map
            }
            Some(EmulatorResult::Reject) => {
                let mut map = base_payload(&transaction);
                map.insert("vci".to_owned(), json!("TSY"));
                map.insert("status".to_owned(), json!("FAILED"));
                map.insert("authorization_code".to_owned(), json!("000000"));
                map.insert("payment_type_code".to_owned(), json!("VD"));
                map.insert("response_code".to_owned(), json!(-1));
                map
            }
            Some(EmulatorResult::Abort | EmulatorResult::Fail) | None => {
                return json_response(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    json!({ "error_message": "Transaction has an invalid finished state: aborted" }),
                    full_url,
                );
            }
        };

        transaction.committed = Some(payload.clone());
        let _ = self.store.put(&self.cache, token, &transaction).await;

        json_response(StatusCode::OK, Value::Object(payload), full_url)
    }

    async fn transaction_status(&self, token: &str, full_url: String) -> EmulatedHttpResponse {
        let Ok(Some(transaction)) = self.store.get(&self.cache, token).await else {
            return json_response(
                StatusCode::NOT_FOUND,
                json!({ "error_message": "The transaction does not exist." }),
                full_url,
            );
        };

        if let Some(committed) = transaction.committed {
            return json_response(StatusCode::OK, Value::Object(committed), full_url);
        }

        let mut map = base_payload(&transaction);
        map.insert("status".to_owned(), json!("INITIALIZED"));
        json_response(StatusCode::OK, Value::Object(map), full_url)
    }
}

/// Extracts the token segment when `path` ends with `/transactions/{token}` (no trailing segments).
fn extract_transaction_token(path: &str) -> Option<&str> {
    let (_, after) = path.rsplit_once("/transactions/")?;
    (!after.is_empty() && !after.contains('/')).then_some(after)
}

/// Generates a 64-character lowercase hexadecimal token matching Transbank's token length.
fn generate_hex_token() -> String {
    let bytes: [u8; 32] = rand::random();
    let mut hex = String::with_capacity(64);
    for byte in bytes {
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

/// Builds the common Webpay transaction response fields using `laravel::now()`.
fn base_payload(transaction: &EmulatedTransaction) -> Map<String, Value> {
    let now = laravel::now();
    let accounting_date = now.format("%m%d");
    let transaction_date = now.timestamp().to_string();

    let mut map = Map::new();
    map.insert("amount".to_owned(), json!(transaction.amount));
    map.insert("buy_order".to_owned(), json!(transaction.buy_order));
    map.insert("session_id".to_owned(), json!(transaction.session_id));
    map.insert("card_detail".to_owned(), json!({ "card_number": "0000" }));
    map.insert("accounting_date".to_owned(), json!(accounting_date));
    map.insert("transaction_date".to_owned(), json!(transaction_date));
    map.insert("installments_number".to_owned(), json!(0));
    map
}

/// Wraps a JSON body with `Content-Type: application/json` into an [`EmulatedHttpResponse`].
fn json_response(status: StatusCode, body: Value, url: String) -> EmulatedHttpResponse {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    EmulatedHttpResponse {
        status,
        headers,
        body: body.to_string(),
        url,
    }
}
