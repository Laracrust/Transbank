# Transbank

- Use `laracrust_transbank` (`TransbankServiceProvider`) for Transbank Webpay Plus and Oneclick Mall integrations in Laravel Rust.
- Register `TransbankServiceProvider` via `Application::configure().with_providers(|p| { p.add(TransbankServiceProvider); })`.
- Use `laracrust_transbank::webpay` (or `Inject<Webpay>`) for Webpay Plus payments, and `laracrust_transbank::oneclick` (or `Inject<Oneclick>`) with `Detail::make(...)` for Oneclick Mall inscriptions and charges.
- Always extract Webpay return callbacks with `WebpayRequest` (as the final handler argument) instead of reading `token_ws` or `TBK_ORDEN_COMPRA` manually, so commits are memoized and buy-order-swap spoofing is prevented.
- Always register `RouteRedirect::register(route, "/your/return/path")` alongside your `GET` return route so cross-site Transbank POST failure callbacks bounce via HTTP `303` without CSRF failures.
- Attach `.middleware(ProtectTransaction)` and enable `config.protect.enabled = true` (`TRANSBANK_PROTECT=true`) in production to reject forged or replayed callbacks.
- Enable the local Webpay emulator (`TRANSBANK_EMULATOR=true`) only in local/testing environments; booting with it enabled in production fails by design.
- For Inertia applications, enable the `inertia` Cargo feature and return `response.to_inertia_location()`.
