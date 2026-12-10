---
name: laracrust-transbank-oneclick
description: "Use this skill when enrolling cards or charging Oneclick Mall transactions in Laravel Rust."
---

## Enroll and Confirm a Card

```rust
use laracrust_transbank::{Response, oneclick};

pub async fn start_registration() -> laravel::Result<Response> {
    Ok(oneclick::register("juanperez", "juan@example.cl", "https://example.com/oneclick/confirm").await?)
}

pub async fn finish_registration(token: &str) -> laravel::Result<String> {
    let tx = oneclick::confirm(token).await?;
    laravel::abort_unless(tx.is_successful(), 422)?;
    Ok(tx.tbk_user().unwrap_or_default().to_owned())
}
```

## Charge, Inspect, Refund, Capture, and Delete

```rust
use laracrust_transbank::{Detail, Oneclick, oneclick};

let charged = oneclick::commit(
    &tbk_user,
    "juanperez",
    "mall-order-1",
    [Detail::make(Oneclick::INTEGRATION_CHILD_KEY, "child-order-1", 1000.0).with_installments(3)],
)
.await?;

if charged.is_all_successful() {
    for child in charged.details() {
        tracing::info!(buy_order = ?child.buy_order(), card = ?child.credit_card_number());
    }
}

let status = oneclick::status("mall-order-1").await?;
let refund = oneclick::refund("mall-order-1", Oneclick::INTEGRATION_CHILD_KEY, "child-order-1", 1000.0).await?;
let capture = oneclick::capture("mall-order-1", Oneclick::INTEGRATION_CHILD_KEY, "1213", 1000.0).await?;
oneclick::delete(&tbk_user, "juanperez").await?;
```
