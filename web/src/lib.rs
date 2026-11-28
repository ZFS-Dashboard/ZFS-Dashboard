//! ZFS Dashboard browser frontend, written in Rust with Leptos and compiled to
//! WebAssembly. It talks to the backend REST API under `/api/v1` and replaces
//! the former React/TypeScript frontend 1:1.

pub mod api;
pub mod app;
pub mod charts;
pub mod components;
pub mod dom;
pub mod format;
pub mod icons;
mod icons_data;
pub mod js;
pub mod layout;
pub mod module_cache;
pub mod nav_storage;
pub mod notifications;
pub mod pages;
pub mod state;
pub mod theme;
pub mod types;

/// Browser entry point: apply the accent color and mount the app into `#root`.
pub fn start() {
    use wasm_bindgen::JsCast;
    console_error_panic_hook::set_once();
    theme::init_accent_color();
    let root = dom::document()
        .get_element_by_id("root")
        .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok());
    match root {
        Some(root) => leptos::mount::mount_to(root, app::App).forget(),
        None => leptos::mount::mount_to_body(app::App),
    }
}
