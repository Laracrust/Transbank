//! HTTP handlers for the local Webpay emulator UI and form submission.

use laravel::cache::CacheManager;
use laravel::config::Section;
use laravel::container::Inject;
use laravel::http::{IntoResponse, Redirect, Request, Response, StatusCode};
use laravel::view::{View, data, view};
use serde::Serialize;

use crate::config::{EmulatorLocale, TransbankConfig};
use crate::http::emulator::{
    EmulatorResult, ReturnMethod, Store, TbkMode, TokenKey, format_clp_amount, labels_for,
};
use crate::http::params::{append_query_params, collect_request_params};

#[derive(Serialize)]
struct FormParam {
    name: String,
    value: String,
}

/// Renders the local Webpay emulator payment page (`GET /{emulator_path}?token_ws=...`).
///
/// Looks up `token_ws` in [`Store`] and renders the `transbank::emulator.webpay` view localized
/// from `Accept-Language` or `TransbankConfig::emulator.locale`.
///
/// # Errors
///
/// Aborts with HTTP `404` when `token_ws` is missing or not found in [`Store`].
pub async fn show(
    config: Section<TransbankConfig>,
    store: Inject<Store>,
    cache: Inject<CacheManager>,
    request: Request,
) -> laravel::Result<View> {
    let params = collect_request_params(&request);
    let token = params.get("token_ws").cloned().unwrap_or_default();
    let Some(transaction) = store.get(&cache, &token).await? else {
        laravel::abort!(404);
    };

    let locale = resolve_locale(&request, config.emulator.locale);
    let labels = labels_for(locale);
    let submit_url = laravel::url::route(submit, ())
        .unwrap_or_else(|_| laravel::url::to(&format!("/{}", config.emulator_path())));
    let formatted_amount = format_clp_amount(transaction.amount);
    let buy_order = transaction.buy_order;

    Ok(view(
        "transbank::emulator.webpay",
        data! {
            locale => locale.code(),
            labels,
            submit_url,
            token,
            formatted_amount,
            buy_order,
        },
    ))
}

/// Processes the emulator form submission (`POST /{emulator_path}`) and returns to `return_url`.
///
/// Saves the chosen [`EmulatorResult`] into [`Store`], builds the Transbank return parameters, and
/// responds with either an HTTP `303` GET redirect or the `transbank::emulator.post-return` HTML
/// auto-submit view when `method=post`.
///
/// # Errors
///
/// Aborts with HTTP `404` when `token_ws` is missing or expired from [`Store`].
pub async fn submit(
    config: Section<TransbankConfig>,
    store: Inject<Store>,
    cache: Inject<CacheManager>,
    request: Request,
) -> laravel::Result<Response> {
    let form = collect_request_params(&request);
    let token = form.get("token_ws").cloned().unwrap_or_default();
    let Some(mut transaction) = store.get(&cache, &token).await? else {
        laravel::abort!(404);
    };

    let result = EmulatorResult::from_input(form.get("result").map(String::as_str));
    let method = ReturnMethod::from_input(form.get("method").map(String::as_str));
    let token_key = TokenKey::from_input(form.get("token_key").map(String::as_str));
    let tbk_mode = TbkMode::from_input(form.get("tbk").map(String::as_str));

    transaction.result = Some(result);
    store.put(&cache, &token, &transaction).await?;

    let return_params = build_return_params(
        &token,
        &transaction.buy_order,
        &transaction.session_id,
        result,
        token_key,
        tbk_mode,
    );

    if method == ReturnMethod::Post {
        let locale = resolve_locale(&request, config.emulator.locale);
        let labels = labels_for(locale);
        let params: Vec<FormParam> = return_params
            .into_iter()
            .map(|(name, value)| FormParam { name, value })
            .collect();
        let url = transaction.return_url;

        return Ok(view(
            "transbank::emulator.post-return",
            data! {
                redirecting => &labels.redirecting,
                url,
                params,
            },
        )
        .into_response());
    }

    let redirect_url = append_query_params(&transaction.return_url, &return_params);
    Ok(Redirect::to(redirect_url)
        .status(StatusCode::SEE_OTHER)
        .into_response())
}

/// Builds the ordered list of query/form return parameters matching PHP `EmulatorController::returnParams`.
fn build_return_params(
    token: &str,
    buy_order: &str,
    session_id: &str,
    result: EmulatorResult,
    token_key: TokenKey,
    tbk_mode: TbkMode,
) -> Vec<(String, String)> {
    let primary_key = token_key.resolve(result);
    let mut params = vec![(primary_key.to_owned(), token.to_owned())];

    if tbk_mode.should_include(result) {
        if primary_key != "TBK_TOKEN" {
            params.push(("TBK_TOKEN".to_owned(), token.to_owned()));
        }
        params.push(("TBK_ORDEN_COMPRA".to_owned(), buy_order.to_owned()));
        params.push(("TBK_ID_SESION".to_owned(), session_id.to_owned()));
    }

    params
}

/// Resolves the UI locale from the request's `Accept-Language` header, falling back to config.
fn resolve_locale(request: &Request, default_locale: EmulatorLocale) -> EmulatorLocale {
    let Some(header) = request.header("accept-language") else {
        return default_locale;
    };
    let primary = header.split(',').next().unwrap_or_default();
    let tag = primary.split(';').next().unwrap_or_default().trim();
    if tag.is_empty() {
        default_locale
    } else {
        EmulatorLocale::from_code(tag)
    }
}
