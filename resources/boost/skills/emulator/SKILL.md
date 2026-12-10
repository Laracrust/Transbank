---
name: laracrust-transbank-emulator
description: "Use this skill when developing or testing Webpay Plus flows locally with the built-in Transbank emulator in Laravel Rust."
---

## Enable the Local Webpay Emulator

Set `TRANSBANK_EMULATOR=true` in `.env` (or `config.section_mut::<TransbankConfig>().emulator.enabled = true` in tests). The emulator mounts `GET` and `POST` at `/transbank/emulator` (configurable via `TRANSBANK_EMULATOR_PATH`) and intercepts Webpay `create`, `commit`, and `status` locally without touching Transbank servers.

- Supported outcomes: `approve`, `reject`, `abort`, `fail`.
- Supported return options: `method` (`auto`/`get`/`post`), `token_key` (`auto`/`token_ws`/`TOKEN_WS`/`token`), `tbk` (`auto`/`all`/`none`).
- Non-emulated endpoints (`refund`, `capture`, Oneclick) return HTTP `501`.
- Booting with `emulator.enabled = true` in `APP_ENV=production` fails startup with `TransbankError::InvalidConfiguration`.
