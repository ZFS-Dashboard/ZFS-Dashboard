//! Browser helpers: localStorage, dates, element styling, events.
//!
//! Everything here calls into the browser through `web-sys` / `js-sys`.

use wasm_bindgen::{JsCast, JsValue};

pub fn window() -> web_sys::Window {
    web_sys::window().expect("no window")
}

pub fn document() -> web_sys::Document {
    window().document().expect("no document")
}

// ── localStorage ─────────────────────────────────────────────────────────────

fn storage() -> Option<web_sys::Storage> {
    window().local_storage().ok().flatten()
}

pub fn ls_get(key: &str) -> Option<String> {
    storage().and_then(|s| s.get_item(key).ok().flatten())
}

pub fn ls_set(key: &str, value: &str) {
    if let Some(s) = storage() {
        let _ = s.set_item(key, value);
    }
}

pub fn ls_remove(key: &str) {
    if let Some(s) = storage() {
        let _ = s.remove_item(key);
    }
}

// ── Time ─────────────────────────────────────────────────────────────────────

/// `Date.now()`
pub fn now_ms() -> f64 {
    js_sys::Date::now()
}

/// `new Date(x).getTime()` for an ISO / RFC string (NaN when invalid).
pub fn parse_date_ms(s: &str) -> f64 {
    js_sys::Date::new(&JsValue::from_str(s)).get_time()
}

fn options_object(options: &[(&str, &str)]) -> JsValue {
    let obj = js_sys::Object::new();
    for (k, v) in options {
        let _ = js_sys::Reflect::set(&obj, &JsValue::from_str(k), &JsValue::from_str(v));
    }
    obj.into()
}

fn locales(locale: Option<&str>) -> JsValue {
    match locale {
        Some(l) => JsValue::from_str(l),
        None => JsValue::UNDEFINED,
    }
}

/// Call `new Date(ms).<method>(locale, options)` exactly like JavaScript does,
/// passing `undefined` for a missing locale / options object.
fn date_locale_call(
    method: &str,
    ms: f64,
    locale: Option<&str>,
    options: &[(&str, &str)],
) -> String {
    let d = js_sys::Date::new(&JsValue::from_f64(ms));
    let opts = if options.is_empty() {
        JsValue::UNDEFINED
    } else {
        options_object(options)
    };
    js_sys::Reflect::get(&d, &JsValue::from_str(method))
        .ok()
        .and_then(|f| f.dyn_into::<js_sys::Function>().ok())
        .and_then(|f| f.call2(&d, &locales(locale), &opts).ok())
        .and_then(|v| v.as_string())
        .unwrap_or_default()
}

/// `new Date(ms).toLocaleString(locale, options)`
pub fn locale_string(ms: f64, locale: Option<&str>, options: &[(&str, &str)]) -> String {
    date_locale_call("toLocaleString", ms, locale, options)
}

/// `new Date(ms).toLocaleTimeString(locale, options)`
pub fn locale_time_string(ms: f64, locale: Option<&str>, options: &[(&str, &str)]) -> String {
    date_locale_call("toLocaleTimeString", ms, locale, options)
}

/// `new Date(ms).toLocaleDateString(locale, options)`
pub fn locale_date_string(ms: f64, locale: Option<&str>, options: &[(&str, &str)]) -> String {
    date_locale_call("toLocaleDateString", ms, locale, options)
}

/// `new Date(ms).toISOString()` ("Invalid Date" handling: returns empty).
pub fn iso_string(ms: f64) -> String {
    if ms.is_nan() {
        return String::new();
    }
    js_sys::Date::new(&JsValue::from_f64(ms))
        .to_iso_string()
        .as_string()
        .unwrap_or_default()
}

/// Port of `formatUnixTimestamp` from the old `api.ts`.
pub fn format_unix_timestamp(ts: f64) -> String {
    if ts == 0.0 || ts.is_nan() {
        return "—".into();
    }
    locale_string(
        ts * 1000.0,
        Some("de-DE"),
        &[
            ("day", "2-digit"),
            ("month", "2-digit"),
            ("year", "numeric"),
            ("hour", "2-digit"),
            ("minute", "2-digit"),
        ],
    )
}

// ── Layout ───────────────────────────────────────────────────────────────────

pub fn inner_width() -> f64 {
    window()
        .inner_width()
        .ok()
        .and_then(|v| v.as_f64())
        .unwrap_or(1280.0)
}

pub fn inner_height() -> f64 {
    window()
        .inner_height()
        .ok()
        .and_then(|v| v.as_f64())
        .unwrap_or(800.0)
}

// ── Element styling (replaces React `onMouseEnter={e => e.currentTarget.style.x = ..}`) ──

/// Set an inline style property on the event's `currentTarget`.
pub fn set_target_style(ev: &web_sys::Event, prop: &str, value: &str) {
    if let Some(el) = ev
        .current_target()
        .and_then(|t| t.dyn_into::<web_sys::HtmlElement>().ok())
    {
        let _ = el.style().set_property(prop, value);
    }
}

/// Set several inline style properties on the event's `currentTarget`.
pub fn set_target_styles(ev: &web_sys::Event, props: &[(&str, &str)]) {
    if let Some(el) = ev
        .current_target()
        .and_then(|t| t.dyn_into::<web_sys::HtmlElement>().ok())
    {
        let style = el.style();
        for (p, v) in props {
            let _ = style.set_property(p, v);
        }
    }
}

// ── Events ───────────────────────────────────────────────────────────────────

/// `window.dispatchEvent(new CustomEvent(name))`
pub fn dispatch_window_event(name: &str) {
    if let Ok(ev) = web_sys::CustomEvent::new(name) {
        let _ = window().dispatch_event(&ev);
    }
}

/// `navigator.clipboard.writeText(text)` (fire and forget).
pub fn copy_to_clipboard(text: &str) {
    let _ = window().navigator().clipboard().write_text(text);
}

/// Trigger a browser download of `content` as a file.
pub fn download_text(filename: &str, content: &str, mime: &str) {
    let parts = js_sys::Array::new();
    parts.push(&JsValue::from_str(content));
    let opts = web_sys::BlobPropertyBag::new();
    opts.set_type(mime);
    if let Ok(blob) = web_sys::Blob::new_with_str_sequence_and_options(&parts, &opts) {
        if let Ok(url) = web_sys::Url::create_object_url_with_blob(&blob) {
            if let Ok(a) = document().create_element("a") {
                if let Ok(a) = a.dyn_into::<web_sys::HtmlAnchorElement>() {
                    a.set_href(&url);
                    a.set_download(filename);
                    a.click();
                }
            }
            let _ = web_sys::Url::revoke_object_url(&url);
        }
    }
}

/// Full page navigation (`window.location.href = path`).
pub fn hard_navigate(path: &str) {
    let _ = window().location().set_href(path);
}

/// `window.confirm(msg)`
pub fn confirm(msg: &str) -> bool {
    window().confirm_with_message(msg).unwrap_or(false)
}

/// `window.alert(msg)`
pub fn alert(msg: &str) {
    let _ = window().alert_with_message(msg);
}

/// Log to the browser console (`console.error`).
pub fn console_error(msg: &str) {
    web_sys::console::error_1(&JsValue::from_str(msg));
}

/// Log to the browser console (`console.warn`).
pub fn console_warn(msg: &str) {
    web_sys::console::warn_1(&JsValue::from_str(msg));
}

/// Extract a JavaScript error's `message` (or its string form).
pub fn js_error_message(e: &JsValue) -> String {
    if let Some(err) = e.dyn_ref::<js_sys::Error>() {
        return err.message().into();
    }
    e.as_string().unwrap_or_else(|| format!("{e:?}"))
}
