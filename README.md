# Transbank

Integrate Transbank Webpay Plus and Oneclick Mall payments in Laravel Rust.

```rust
use laracrust_transbank::{Response, WebpayRequest, webpay};

pub async fn pay() -> laravel::Result<Response> {
    Ok(webpay::create("order-123", 1000.0, "https://example.com/payment/confirm").await?)
}

pub async fn confirm(mut request: WebpayRequest) -> laravel::Result<&'static str> {
    if request.is_successful().await? {
        return Ok("Payment approved");
    }

    Ok("Payment failed")
}
```

## Requirements

* Rust 1.99 or later (edition 2024)
* Laravel Rust 0.1 (`laravel-rust`)

## Installation

Add `laracrust-transbank` to your project:

```bash
cargo add laracrust-transbank
```

To enable `Response::to_inertia_location()` for Inertia frontends:

```bash
cargo add laracrust-transbank --features inertia
```

Register `TransbankServiceProvider` in your application builder:

```rust
use laracrust_transbank::TransbankServiceProvider;
use laravel::Application;

Application::configure().with_providers(|providers| {
    providers.add(TransbankServiceProvider);
});
```

Common types are also re-exported from `laracrust_transbank::prelude::*`.

## Configuration

`TransbankServiceProvider` populates `TransbankConfig` from environment variables with integration sandbox defaults, and lets you override any setting in `with_config`:

| Environment Variable | Default | Description |
| --- | --- | --- |
| `TRANSBANK_ENV` | `integration` | Set to `production` to target `https://webpay3g.transbank.cl/` |
| `WEBPAY_KEY` | `597055555532` | Webpay Plus commerce code (`Tbk-Api-Key-Id`) |
| `WEBPAY_SECRET` | Transbank integration secret | Webpay Plus API secret (`Tbk-Api-Key-Secret`) |
| `ONECLICK_KEY` | `597055555541` | Oneclick Mall parent commerce code |
| `ONECLICK_SECRET` | Transbank integration secret | Oneclick Mall API secret |
| `TRANSBANK_EMULATOR` | `false` | Enables the local Webpay emulator (blocked in production) |
| `TRANSBANK_EMULATOR_PATH` | `transbank/emulator` | URI path where local emulator routes are mounted |
| `TRANSBANK_EMULATOR_LOCALE` | `en` | Default emulator UI locale (`en` or `es`) |
| `TRANSBANK_PROTECT` | `false` | Caches issued tokens and verifies single-use return callbacks |
| `TRANSBANK_PROTECT_CACHE` | Default cache store | Optional named cache store for token protection |

```rust
use laracrust_transbank::{TransbankConfig, TransbankServiceProvider};
use laravel::Application;

Application::configure()
    .with_providers(|providers| {
        providers.add(TransbankServiceProvider);
    })
    .with_config(|config, _| {
        let tbk = config.section_mut::<TransbankConfig>();
        tbk.protect.enabled = true;
        tbk.validate_webpay_requests = true;
    });
```

## Webpay Plus

Use `laracrust_transbank::webpay` helpers or inject `Inject<Webpay>` in handlers:

- `webpay::create(buy_order, amount, return_url) -> Result<Response, TransbankError>`
- `webpay::commit(token) -> Result<Transaction, TransbankError>`
- `webpay::status(token) -> Result<Transaction, TransbankError>`
- `webpay::refund(token, amount) -> Result<Transaction, TransbankError>`
- `webpay::capture(token, buy_order, authorization_code, amount) -> Result<Transaction, TransbankError>`

`Response` implements `Display` (`{url}?token_ws={token}`) and `IntoResponse` (returning a `302` redirect). With the `inertia` feature enabled, call `response.to_inertia_location()` for a full-page external redirect.

### Handling Return Callbacks with `WebpayRequest`

Accept `mut request: WebpayRequest` as your handler's final parameter:

```rust
use laracrust_transbank::{ProtectTransaction, RouteRedirect, WebpayRequest};
use laravel::routing::Router;

pub fn routes(route: &mut Router) {
    route
        .get("/payment/confirm", confirm)
        .middleware(ProtectTransaction);

    // Bounce cookie-less Transbank POST failure callbacks to GET via HTTP 303.
    RouteRedirect::register(route, "/payment/confirm");
}

pub async fn confirm(mut request: WebpayRequest) -> laravel::Result<String> {
    if request.is_not_successful().await? {
        let buy_order = request.buy_order().await?;
        return Ok(format!("Failed order: {buy_order}"));
    }

    let buy_order = request.buy_order().await?;
    let tx = request.transaction().await?;

    Ok(format!("Paid {buy_order} with card ending {:?}", tx.credit_card_number()))
}
```

`WebpayRequest` memoizes the commit so it runs at most once, never commits on `is_error()`, and ignores forged `TBK_ORDEN_COMPRA` parameters when returning `buy_order()` for a valid `token_ws` callback. Use `commit_when` or `commit_unless` to inspect `webpay::status` before committing.

## Oneclick Mall

Use `laracrust_transbank::oneclick` helpers or inject `Inject<Oneclick>`:

```rust
use laracrust_transbank::{Detail, Oneclick, oneclick};

let redirect = oneclick::register("juanperez", "juan@example.cl", "https://example.com/oneclick/confirm").await?;
let confirmed = oneclick::confirm(token).await?;
let tbk_user = confirmed.tbk_user().unwrap_or_default();

let charged = oneclick::commit(
    tbk_user,
    "juanperez",
    "mall-order-1",
    [Detail::make(Oneclick::INTEGRATION_CHILD_KEY, "child-order-1", 1000.0).with_installments(3)],
)
.await?;

assert!(charged.is_all_successful());

let status = oneclick::status("mall-order-1").await?;
let refund = oneclick::refund("mall-order-1", Oneclick::INTEGRATION_CHILD_KEY, "child-order-1", 1000.0).await?;
let capture = oneclick::capture("mall-order-1", Oneclick::INTEGRATION_CHILD_KEY, "1213", 1000.0).await?;
oneclick::delete(tbk_user, "juanperez").await?;
```

## Events

All 17 lifecycle events are dispatched through `laravel::event`:

- Webpay: `TransactionCreating`, `TransactionCreated`, `TransactionCompleted`
- Oneclick inscriptions: `RegistrationStarting`, `RegistrationStarted`, `RegistrationFinishing`, `RegistrationFinished`, `RegistrationDeleting`, `RegistrationDeleted`
- Oneclick transactions: `TransactionDetailedCharging`, `TransactionDetailedCharged`, `TransactionDetailedRetrieving`, `TransactionDetailedRetrieved`, `TransactionDetailedRefunding`, `TransactionDetailedRefunded`, `TransactionDetailedCapturing`, `TransactionDetailedCaptured`

Pre-send events execute immediately (`#[event(at_dispatch)]`) and allow mutating `event.api_request` attributes (such as `session_id`) before the HTTP request is sent.

## Local Webpay Emulator

Set `TRANSBANK_EMULATOR=true` in local or test environments to serve a local Webpay form at `/transbank/emulator` with English and Spanish labels (`Accept-Language` or `TRANSBANK_EMULATOR_LOCALE`). Supports `approve`, `reject`, `abort`, and `fail` outcomes plus GET/POST return methods, token parameter overrides, and `TBK_*` toggles. Booting with the emulator enabled in `APP_ENV=production` fails startup with `TransbankError::InvalidConfiguration`.

## License

MIT. See [LICENSE](LICENSE).
