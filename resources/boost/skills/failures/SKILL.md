---
name: laracrust-transbank-failures
description: "Use this skill when handling Transbank POST failure callbacks, aborted payments, timeouts, or token validation in Laravel Rust."
---

## Handle Cross-Site POST Failure Callbacks

Register `RouteRedirect::register` (or `RouteRedirect::to` for a dedicated failure URL) on the same path as your `GET` confirmation route. It excludes `StartSession` and `PreventRequestForgery` and bounces Transbank's POST callback via HTTP `303` with all `TBK_*` parameters intact.

```rust
use laracrust_transbank::RouteRedirect;
use laravel::routing::Router;

pub fn web(route: &mut Router) {
    route.get("/payment/confirm", confirm);
    RouteRedirect::register(route, "/payment/confirm");
}
```

## Strict Token Shape Validation

Enable `config.section_mut::<TransbankConfig>().validate_webpay_requests = true` to reject malformed or short tokens with HTTP `422` during `WebpayRequest` extraction, or call `request.validate()?` selectively inside a handler.
