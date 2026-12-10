---
name: laracrust-transbank-protect
description: "Use this skill when enabling single-use token cache protection and production credentials for Transbank in Laravel Rust."
---

## Enable Replay Protection

Set `TRANSBANK_PROTECT=true` (or `config.section_mut::<TransbankConfig>().protect.enabled = true`) and attach `ProtectTransaction` to your return route:

```rust
use laracrust_transbank::ProtectTransaction;
use laravel::routing::Router;

pub fn web(route: &mut Router) {
    route
        .get("/payment/confirm", confirm)
        .middleware(ProtectTransaction);
}
```

When enabled, `TransbankServiceProvider` listens for `TransactionCreated` and `RegistrationStarted` and stores `{prefix}|{token}` for 300 seconds. `ProtectTransaction` pulls the token atomically so unknown, expired, or replayed callbacks abort with HTTP `404`.
