---
name: laracrust-transbank-webpay
description: "Use this skill when creating, committing, checking, refunding, or capturing Transbank Webpay Plus payments in Laravel Rust."
---

## Create a Webpay Plus Payment

Keep `buy_order` at or below 26 characters. Return `Response` directly from a standard web handler (`IntoResponse` redirects to Transbank), or call `response.to_inertia_location()` when the `inertia` feature is enabled.

```rust
use laracrust_transbank::{Response, webpay};

pub async fn start_payment() -> laravel::Result<Response> {
    let response = webpay::create("order-123", 1000.0, "https://example.com/payment/confirm").await?;
    Ok(response)
}
```

## Confirm a Payment with `WebpayRequest`

Use `WebpayRequest` as the final handler argument. Call `is_successful().await?` (which skips `commit` on `is_error()`) and `buy_order().await?` (which returns Transbank's authoritative buy order on valid callbacks).

```rust
use laracrust_transbank::WebpayRequest;

pub async fn confirm(mut request: WebpayRequest) -> laravel::Result<&'static str> {
    if request.is_not_successful().await? {
        let failed_order = request.buy_order().await?;
        tracing::warn!(buy_order = %failed_order, "Webpay payment failed");
        return Ok("Payment failed");
    }

    let buy_order = request.buy_order().await?;
    let tx = request.transaction().await?;
    tracing::info!(buy_order = %buy_order, card = ?tx.credit_card_number(), "Paid");
    Ok("Payment approved")
}
```

Use `request.commit_when(|status, _req| ...)` or `request.commit_unless(...)` to inspect `webpay::status` before committing.

## Refund and Capture

Refunds and captures are never retried automatically.

```rust
use laracrust_transbank::webpay;

let refund = webpay::refund(&token, 1000.0).await?;
assert!(refund.is_successful()); // true for both same-day REVERSED and NULLIFIED

let captured = webpay::capture(&token, "order-123", "1213", 1000.0).await?;
```
