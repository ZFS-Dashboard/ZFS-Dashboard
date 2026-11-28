//! File system page (port of `pages/FileSystemPage.tsx`): directory browser
//! for /app with file view/edit/save, download, delete and upload.

use crate::api;
use crate::components::common::ConfirmDialog;
use crate::dom::set_target_style;
use crate::format::format_bytes;
use crate::icons::Icon;
use crate::js::Jv;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::Value;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

// ── Pure helpers ─────────────────────────────────────────────────────────────

/// `currentPath ? `${currentPath}/${name}` : name`
pub fn join_path(current: &str, name: &str) -> String {
    if current.is_empty() {
        name.to_string()
    } else {
        format!("{current}/{name}")
    }
}

/// Parent directory of `current` (`parts.pop(); parts.join('/')`).
pub fn parent_path(current: &str) -> String {
    match current.rfind('/') {
        Some(i) => current[..i].to_string(),
        None => String::new(),
    }
}

/// Breadcrumb parts (`currentPath ? currentPath.split('/') : []`).
pub fn breadcrumbs(current: &str) -> Vec<String> {
    if current.is_empty() {
        vec![]
    } else {
        current.split('/').map(str::to_string).collect()
    }
}

/// Path of the breadcrumb at index `i` (`breadcrumbs.slice(0, i + 1).join('/')`).
pub fn crumb_path(crumbs: &[String], i: usize) -> String {
    crumbs[..(i + 1).min(crumbs.len())].join("/")
}

/// Last path segment (`currentPath.split('/').pop() || ''`).
pub fn last_segment(path: &str) -> String {
    path.rsplit('/').next().unwrap_or("").to_string()
}

/// Base64 payload of a data URL (`result.split(',')[1]`).
pub fn base64_from_data_url(url: &str) -> String {
    url.split(',').nth(1).unwrap_or("").to_string()
}

fn or_msg(e: String, fallback: &str) -> String {
    if e.is_empty() {
        fallback.to_string()
    } else {
        e
    }
}

/// `formatTime(ts)`: `-` for 0, otherwise `new Date(ts*1000).toLocaleString()`.
fn format_time(ts: f64) -> String {
    if ts == 0.0 || ts.is_nan() {
        return "-".into();
    }
    crate::dom::locale_string(ts * 1000.0, None, &[])
}

/// `FileReader.readAsDataURL(file)` as a future.
/// `Err(Some(msg))` = synchronous failure, `Err(None)` = reader `onerror`.
async fn read_as_data_url(file: &web_sys::File) -> Result<String, Option<String>> {
    let reader = web_sys::FileReader::new().map_err(|e| Some(crate::dom::js_error_message(&e)))?;
    let r = reader.clone();
    let promise = js_sys::Promise::new(&mut |resolve, reject| {
        let r2 = r.clone();
        let onload = Closure::once_into_js(move || {
            let _ = resolve.call1(&JsValue::NULL, &r2.result().unwrap_or(JsValue::NULL));
        });
        r.set_onload(Some(onload.unchecked_ref()));
        let onerror = Closure::once_into_js(move || {
            let _ = reject.call0(&JsValue::NULL);
        });
        r.set_onerror(Some(onerror.unchecked_ref()));
    });
    reader
        .read_as_data_url(file)
        .map_err(|e| Some(crate::dom::js_error_message(&e)))?;
    let v = wasm_bindgen_futures::JsFuture::from(promise)
        .await
        .map_err(|_| None)?;
    Ok(v.as_string().unwrap_or_default())
}

// ── Styles ───────────────────────────────────────────────────────────────────

const TOOL_BTN: &str =
    "height: 34px; padding: 0px 12px; font-size: 12px; display: flex; align-items: center; gap: 6px;";
const VIEW_BTN: &str =
    "height: 32px; padding: 0px 14px; font-size: 12px; display: flex; align-items: center; gap: 6px;";
const TH: &str = "padding: 8px 12px; font-size: 11px; font-weight: 600; color: var(--text-muted); text-transform: uppercase; letter-spacing: 0.05em;";
const ROW_BTN: &str =
    "background: none; border: none; color: var(--text-muted); cursor: pointer; padding: 4px;";

// ── State ────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy)]
struct Fs {
    current_path: RwSignal<String>,
    entries: RwSignal<Vec<Value>>,
    loading: RwSignal<bool>,
    error: RwSignal<String>,
    is_file_view: RwSignal<bool>,
    file_size: RwSignal<f64>,
    editing_path: RwSignal<Option<String>>,
    edit_content: RwSignal<String>,
    edit_loading: RwSignal<bool>,
    edit_dirty: RwSignal<bool>,
    upload_path: RwSignal<String>,
    upload_file: RwSignal<Option<web_sys::File>, LocalStorage>,
    uploading: RwSignal<bool>,
    delete_path: RwSignal<Option<String>>,
}

impl Fs {
    fn new() -> Self {
        Self {
            current_path: RwSignal::new(String::new()),
            entries: RwSignal::new(vec![]),
            loading: RwSignal::new(true),
            error: RwSignal::new(String::new()),
            is_file_view: RwSignal::new(false),
            file_size: RwSignal::new(0.0),
            editing_path: RwSignal::new(None),
            edit_content: RwSignal::new(String::new()),
            edit_loading: RwSignal::new(false),
            edit_dirty: RwSignal::new(false),
            upload_path: RwSignal::new(String::new()),
            upload_file: RwSignal::new_local(None),
            uploading: RwSignal::new(false),
            delete_path: RwSignal::new(None),
        }
    }

    fn load_dir(self, path: String) {
        self.loading.set(true);
        self.error.set(String::new());
        spawn_local(async move {
            match api::fs_list(&path).await {
                Ok(res) => {
                    if res.t("is_file") {
                        self.is_file_view.set(true);
                        self.entries.set(vec![]);
                        self.file_size.set(res.n("size"));
                    } else {
                        self.is_file_view.set(false);
                        self.entries.set(res.arr("entries"));
                    }
                    self.current_path.set(path);
                    self.editing_path.set(None);
                }
                Err(e) => self.error.set(or_msg(e, "Failed to list directory")),
            }
            self.loading.set(false);
        });
    }

    fn reload(self) {
        self.load_dir(self.current_path.get_untracked());
    }

    fn go_up(self) {
        let cur = self.current_path.get_untracked();
        if cur.is_empty() {
            return;
        }
        self.load_dir(parent_path(&cur));
    }

    fn open_file(self, name: String) {
        let path = join_path(&self.current_path.get_untracked(), &name);
        self.edit_loading.set(true);
        self.editing_path.set(Some(path.clone()));
        self.edit_dirty.set(false);
        spawn_local(async move {
            match api::fs_read(&path).await {
                Ok(content) => self.edit_content.set(content),
                Err(e) => {
                    self.error.set(or_msg(e, "Failed to read file"));
                    self.editing_path.set(None);
                }
            }
            self.edit_loading.set(false);
        });
    }

    fn save_file(self) {
        let Some(path) = self.editing_path.get_untracked() else {
            return;
        };
        self.edit_loading.set(true);
        let content = self.edit_content.get_untracked();
        spawn_local(async move {
            match api::fs_write(&path, &content).await {
                Ok(_) => self.edit_dirty.set(false),
                Err(e) => self.error.set(or_msg(e, "Failed to save file")),
            }
            self.edit_loading.set(false);
        });
    }

    fn close_editor(self) {
        if self.edit_dirty.get_untracked() && !crate::dom::confirm("Discard unsaved changes?") {
            return;
        }
        self.editing_path.set(None);
        self.edit_content.set(String::new());
        self.edit_dirty.set(false);
    }

    fn handle_delete(self) {
        let Some(path) = self.delete_path.get_untracked() else {
            return;
        };
        spawn_local(async move {
            match api::fs_delete(&path).await {
                Ok(_) => {
                    self.delete_path.set(None);
                    self.reload();
                }
                Err(e) => {
                    self.error.set(or_msg(e, "Failed to delete"));
                    self.delete_path.set(None);
                }
            }
        });
    }

    fn handle_upload(self) {
        let Some(file) = self.upload_file.get_untracked() else {
            return;
        };
        let path = self.upload_path.get_untracked();
        if path.is_empty() {
            return;
        }
        self.uploading.set(true);
        spawn_local(async move {
            match read_as_data_url(&file).await {
                Ok(url) => {
                    let b64 = base64_from_data_url(&url);
                    match api::fs_upload(&path, &b64).await {
                        Ok(_) => {
                            self.upload_file.set(None);
                            self.upload_path.set(String::new());
                            self.uploading.set(false);
                            self.reload();
                        }
                        Err(e) => {
                            self.error.set(or_msg(e, "Upload failed"));
                            self.uploading.set(false);
                        }
                    }
                }
                Err(None) => {
                    self.error.set("Failed to read file".into());
                    self.uploading.set(false);
                }
                Err(Some(e)) => {
                    self.error.set(or_msg(e, "Upload failed"));
                    self.uploading.set(false);
                }
            }
        });
    }

    fn download_file(self, name: String) {
        let path = join_path(&self.current_path.get_untracked(), &name);
        spawn_local(async move {
            match api::fs_read(&path).await {
                Ok(content) => crate::dom::download_text(&name, &content, "text/plain"),
                Err(e) => self.error.set(or_msg(e, "Download failed")),
            }
        });
    }
}

// ── Component ────────────────────────────────────────────────────────────────

#[component]
pub fn FileSystemPage() -> impl IntoView {
    let fs = Fs::new();
    fs.load_dir(String::new());

    let upload_disabled = move || {
        fs.upload_file.with(|f| f.is_none())
            || fs.upload_path.with(|p| p.is_empty())
            || fs.uploading.get()
    };

    let crumbs_view = move || {
        let crumbs = breadcrumbs(&fs.current_path.get());
        let all = StoredValue::new(crumbs.clone());
        crumbs
            .into_iter()
            .enumerate()
            .map(|(i, part)| {
                view! {
                    <span style="display: flex; align-items: center; gap: 4px;">
                        <Icon name="ChevronRight" size=12.0 />
                        <button
                            on:click=move |_| fs.load_dir(all.with_value(|c| crumb_path(c, i)))
                            style="background: none; border: none; color: var(--text-muted); cursor: pointer; font-family: var(--font-mono); font-size: 12px; padding: 0px;"
                        >
                            {part}
                        </button>
                    </span>
                }
            })
            .collect_view()
    };

    let editor = move || {
        fs.editing_path.get().map(|path| {
            let save_disabled = move || fs.edit_loading.get() || !fs.edit_dirty.get();
            view! {
                <div style="margin-bottom: 16px; border: 1px solid var(--accent); border-radius: var(--radius); overflow: hidden;">
                    <div style="display: flex; align-items: center; justify-content: space-between; padding: 8px 12px; background: var(--accent-dim); border-bottom: 1px solid var(--border);">
                        <span style="font-size: 12px; font-family: var(--font-mono); color: var(--text-primary);">{format!("/{path}")}</span>
                        <div style="display: flex; gap: 6px;">
                            <button
                                on:click=move |_| fs.save_file()
                                disabled=save_disabled
                                class="btn btn-primary"
                                style=move || format!(
                                    "height: 28px; padding: 0px 10px; font-size: 11px; display: flex; align-items: center; gap: 4px; opacity: {};",
                                    if save_disabled() { "0.5" } else { "1" }
                                )
                            >
                                <Icon name="Save" size=12.0 />
                                " Save"
                            </button>
                            <button on:click=move |_| fs.close_editor() class="btn btn-secondary" style="height: 28px; padding: 0px 10px; font-size: 11px; display: flex; align-items: center; gap: 4px;">
                                <Icon name="X" size=12.0 />
                                " Close"
                            </button>
                        </div>
                    </div>
                    <textarea
                        prop:value=move || fs.edit_content.get()
                        on:input=move |ev| {
                            fs.edit_content.set(event_target_value(&ev));
                            fs.edit_dirty.set(true);
                        }
                        style="width: 100%; min-height: 400px; padding: 12px; background: var(--bg-base); border: none; color: var(--text-primary); font-family: var(--font-mono); font-size: 12px; resize: vertical; outline: none;"
                        spellcheck="false"
                    ></textarea>
                </div>
            }
        })
    };

    let entry_row = move |entry: Value| {
        let name = StoredValue::new(entry.s("name"));
        let is_dir = entry.t("is_dir");
        view! {
            <tr
                style="border-bottom: 1px solid var(--border-subtle); transition: background 0.1s;"
                on:mouseenter=move |ev| set_target_style(&ev, "background", "var(--bg-hover)")
                on:mouseleave=move |ev| set_target_style(&ev, "background", "transparent")
            >
                <td style="padding: 8px 12px;">
                    <div
                        style="display: flex; align-items: center; gap: 8px; cursor: pointer;"
                        on:click=move |_| if is_dir { fs.load_dir(join_path(&fs.current_path.get_untracked(), &name.get_value())) } else { fs.open_file(name.get_value()) }
                    >
                        {if is_dir {
                            view! { <Icon name="Folder" size=16.0 style="color: var(--accent); flex-shrink: 0;" /> }.into_any()
                        } else {
                            view! { <Icon name="FileText" size=16.0 style="color: var(--text-muted); flex-shrink: 0;" /> }.into_any()
                        }}
                        <span style="color: var(--text-primary); font-family: var(--font-mono); font-size: 12px;">
                            {name.get_value()}
                        </span>
                    </div>
                </td>
                <td style="padding: 8px 12px; text-align: right; color: var(--text-muted); font-size: 11px; font-family: var(--font-mono);">
                    {if is_dir { "-".to_string() } else { format_bytes(entry.n("size")) }}
                </td>
                <td style="padding: 8px 12px; color: var(--text-muted); font-size: 11px;">
                    {format_time(entry.n("modified"))}
                </td>
                <td style="padding: 8px 12px;">
                    <div style="display: flex; gap: 4px; justify-content: flex-end;">
                        {(!is_dir).then(|| view! {
                            <button on:click=move |_| fs.download_file(name.get_value()) title="Download" style=ROW_BTN>
                                <Icon name="Download" size=14.0 />
                            </button>
                        })}
                        <button
                            on:click=move |_| fs.delete_path.set(Some(join_path(&fs.current_path.get_untracked(), &name.get_value())))
                            title="Delete"
                            style=ROW_BTN
                        >
                            <Icon name="Trash2" size=14.0 />
                        </button>
                    </div>
                </td>
            </tr>
        }
    };

    let listing = move || {
        if fs.loading.get() {
            return view! {
                <div style="text-align: center; padding: 40px; color: var(--text-muted); font-size: 13px;">"Loading..."</div>
            }
            .into_any();
        }
        if fs.is_file_view.get() {
            let cur = fs.current_path.get();
            return view! {
                <div style="padding: 20px; text-align: center; background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius);">
                    <Icon name="FileText" size=32.0 style="color: var(--text-muted); margin-bottom: 8px;" />
                    <p style="font-size: 13px; color: var(--text-secondary); margin: 0px 0px 12px;">
                        {format!("{cur} — {}", format_bytes(fs.file_size.get()))}
                    </p>
                    <div style="display: flex; gap: 8px; justify-content: center;">
                        <button on:click=move |_| fs.open_file(last_segment(&fs.current_path.get_untracked())) class="btn btn-primary" style=VIEW_BTN>
                            <Icon name="Edit3" size=14.0 />
                            " Edit"
                        </button>
                        <button on:click=move |_| fs.download_file(last_segment(&fs.current_path.get_untracked())) class="btn btn-secondary" style=VIEW_BTN>
                            <Icon name="Download" size=14.0 />
                            " Download"
                        </button>
                        <button on:click=move |_| fs.go_up() class="btn btn-secondary" style=VIEW_BTN>
                            <Icon name="ArrowLeft" size=14.0 />
                            " Back"
                        </button>
                    </div>
                </div>
            }
            .into_any();
        }
        let entries = fs.entries.get();
        if entries.is_empty() {
            return view! {
                <div style="padding: 40px; text-align: center; color: var(--text-muted); font-size: 13px; background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius);">
                    "Empty directory"
                </div>
            }
            .into_any();
        }
        view! {
            <div style="border: 1px solid var(--border); border-radius: var(--radius); overflow: hidden;">
                <table style="width: 100%; border-collapse: collapse; font-size: 13px;">
                    <thead>
                        <tr style="background: var(--bg-elevated); border-bottom: 1px solid var(--border);">
                            <th style=format!("text-align: left; {TH}")>"Name"</th>
                            <th style=format!("text-align: right; {TH} width: 100px;")>"Size"</th>
                            <th style=format!("text-align: left; {TH} width: 180px;")>"Modified"</th>
                            <th style="padding: 8px 12px; width: 120px;"></th>
                        </tr>
                    </thead>
                    <tbody>
                        {entries.into_iter().map(entry_row).collect_view()}
                    </tbody>
                </table>
            </div>
        }
        .into_any()
    };

    view! {
        <div style="padding: 24px 32px; max-width: 1200px; margin: 0px auto;">
            <div style="display: flex; align-items: center; gap: 12px; margin-bottom: 20px;">
                <Icon name="Folder" size=24.0 color="var(--accent)" />
                <div>
                    <h1 style="font-size: 22px; font-weight: 700; margin: 0px; color: var(--text-primary);">"File System"</h1>
                    <p style="font-size: 12px; color: var(--text-muted); margin: 4px 0px 0px;">
                        "Browse, edit, upload, and delete files in /app"
                    </p>
                </div>
            </div>

            {move || {
                let e = fs.error.get();
                (!e.is_empty()).then(|| view! {
                    <div style="padding: 10px 14px; background: rgba(239,68,68,0.1); border: 1px solid rgba(239,68,68,0.3); border-radius: var(--radius); margin-bottom: 16px; font-size: 13px; color: #ef4444;">
                        {e}
                        <button on:click=move |_| fs.error.set(String::new()) style="float: right; background: none; border: none; color: #ef4444; cursor: pointer;">
                            <Icon name="X" size=14.0 />
                        </button>
                    </div>
                })
            }}

            // Toolbar
            <div style="display: flex; align-items: center; gap: 8px; margin-bottom: 16px; flex-wrap: wrap;">
                <button on:click=move |_| fs.load_dir(String::new()) class="btn btn-secondary" style=TOOL_BTN>
                    <Icon name="Home" size=14.0 />
                    " Root"
                </button>
                <button
                    on:click=move |_| fs.go_up()
                    disabled=move || fs.current_path.with(|p| p.is_empty())
                    class="btn btn-secondary"
                    style=move || format!("{TOOL_BTN} opacity: {};", if fs.current_path.with(|p| p.is_empty()) { "0.4" } else { "1" })
                >
                    <Icon name="ArrowLeft" size=14.0 />
                    " Up"
                </button>
                <button on:click=move |_| fs.reload() class="btn btn-secondary" style=TOOL_BTN>
                    <Icon name="RefreshCw" size=14.0 />
                    " Refresh"
                </button>

                // Upload
                <div style="display: flex; gap: 6px; margin-left: auto;">
                    <input
                        type="text"
                        placeholder="upload path (e.g. config.json)"
                        prop:value=move || fs.upload_path.get()
                        on:input=move |ev| fs.upload_path.set(event_target_value(&ev))
                        style="height: 34px; padding: 0px 10px; font-size: 12px; background: var(--bg-base); border: 1px solid var(--border); border-radius: var(--radius); color: var(--text-primary); width: 200px;"
                    />
                    <input
                        type="file"
                        on:change=move |ev| {
                            let file = ev
                                .target()
                                .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok())
                                .and_then(|i| i.files())
                                .and_then(|f| f.get(0));
                            fs.upload_file.set(file);
                        }
                        style="display: none;"
                        id="fs-upload-input"
                    />
                    <label for="fs-upload-input" class="btn btn-secondary" style=format!("{TOOL_BTN} cursor: pointer;")>
                        <Icon name="Upload" size=14.0 />
                        " Choose"
                    </label>
                    <button
                        on:click=move |_| fs.handle_upload()
                        disabled=upload_disabled
                        class="btn btn-primary"
                        style=move || format!("{TOOL_BTN} opacity: {};", if upload_disabled() { "0.4" } else { "1" })
                    >
                        {move || if fs.uploading.get() { "Uploading..." } else { "Upload" }}
                    </button>
                </div>
            </div>

            // Breadcrumbs
            <div style="display: flex; align-items: center; gap: 4px; margin-bottom: 12px; font-size: 12px; color: var(--text-muted); font-family: var(--font-mono);">
                <span style="color: var(--accent);">"/app"</span>
                {crumbs_view}
            </div>

            {editor}
            {listing}
        </div>

        {move || fs.delete_path.get().map(|path| view! {
            <ConfirmDialog
                title="Delete file"
                message=format!("Delete \"{path}\"? This cannot be undone.")
                confirm_label="Delete"
                variant="danger"
                on_confirm=Callback::new(move |_| fs.handle_delete())
                on_cancel=Callback::new(move |_| fs.delete_path.set(None))
            />
        })}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths() {
        assert_eq!(join_path("", "a"), "a");
        assert_eq!(join_path("a/b", "c"), "a/b/c");
        assert_eq!(parent_path("a/b/c"), "a/b");
        assert_eq!(parent_path("a"), "");
        assert_eq!(last_segment("a/b/c.txt"), "c.txt");
        assert_eq!(last_segment("c.txt"), "c.txt");
        assert_eq!(last_segment(""), "");
    }

    #[test]
    fn crumbs() {
        assert!(breadcrumbs("").is_empty());
        let c = breadcrumbs("data/logs/x");
        assert_eq!(c, vec!["data", "logs", "x"]);
        assert_eq!(crumb_path(&c, 0), "data");
        assert_eq!(crumb_path(&c, 1), "data/logs");
    }

    #[test]
    fn data_url() {
        assert_eq!(base64_from_data_url("data:text/plain;base64,aGk="), "aGk=");
        assert_eq!(base64_from_data_url("data:,"), "");
        assert_eq!(base64_from_data_url("nocomma"), "");
    }
}
