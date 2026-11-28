//! Database page (port of `pages/DatabasePage.tsx`): table list, paginated
//! rows with inline edit / insert / delete, and an SQL query console.

use crate::api;
use crate::components::common::ConfirmDialog;
use crate::dom::set_target_style;
use crate::icons::Icon;
use crate::js::{js_string, Jv};
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::{Map, Value};

// ── Pure helpers (ported 1:1 from the React component) ──────────────────────

/// `formatValue(val)`; `None` stands for `undefined`.
pub fn format_value(v: Option<&Value>) -> String {
    match v {
        None => String::new(),
        Some(Value::Null) => "NULL".into(),
        Some(v @ (Value::Object(_) | Value::Array(_))) => v.to_string(),
        Some(Value::Bool(b)) => (if *b { "true" } else { "false" }).into(),
        Some(v) => js_string(v),
    }
}

/// Build the `rowId` object from the PK columns (or all columns if no PK).
pub fn build_row_id(row: &Value, pk_columns: &[String]) -> Value {
    let id_cols: Vec<String> = if pk_columns.is_empty() {
        row.as_object()
            .map(|o| o.keys().cloned().collect())
            .unwrap_or_default()
    } else {
        pk_columns.to_vec()
    };
    let mut out = Map::new();
    for col in id_cols {
        // `rowId[col] = row[col]` – undefined values are dropped by JSON.stringify.
        if let Some(v) = row.get(&col) {
            out.insert(col, v.clone());
        }
    }
    Value::Object(out)
}

/// Only the values that differ from the original row (JSON comparison).
pub fn changed_values(edit: &Map<String, Value>, row: &Value) -> Map<String, Value> {
    edit.iter()
        .filter(|(k, v)| row.get(k.as_str()) != Some(*v))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

/// Displayed value of an edit input: `v === null ? 'NULL' : String(v ?? '')`.
pub fn edit_input_value(v: Option<&Value>) -> String {
    match v {
        None => String::new(),
        Some(Value::Null) => "NULL".into(),
        Some(v) => js_string(v),
    }
}

/// Typing `NULL` into an edit input stores a real `null`.
pub fn parse_edit_input(s: &str) -> Value {
    if s == "NULL" {
        Value::Null
    } else {
        Value::String(s.to_string())
    }
}

/// Header line of a query result.
pub fn query_summary(res: &Value) -> String {
    // `${x}` of undefined is "undefined", of null is "null".
    let tmpl = |v: Option<&Value>| v.map(js_string).unwrap_or_else(|| "undefined".into());
    match res.get("rows_affected") {
        Some(v) => format!("{} row(s) affected", tmpl(Some(v))),
        None => format!("{} row(s) returned", tmpl(res.get("row_count"))),
    }
}

/// `(currentPage, totalPages)` = `(floor(offset/limit)+1, ceil(total/limit))`.
pub fn page_info(total: f64, limit: f64, offset: f64) -> (f64, f64) {
    ((offset / limit).floor() + 1.0, (total / limit).ceil())
}

/// Initial values of the insert row (all non-PK columns empty).
pub fn insert_init(columns: &[Value]) -> Map<String, Value> {
    columns
        .iter()
        .filter(|c| !c.t("is_pk"))
        .map(|c| (c.s("name"), Value::String(String::new())))
        .collect()
}

fn or_msg(e: String, fallback: &str) -> String {
    if e.is_empty() {
        fallback.to_string()
    } else {
        e
    }
}

// ── Styles ───────────────────────────────────────────────────────────────────

const PANEL: &str = "background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius); overflow: hidden;";
const SECTION_LABEL: &str = "font-size: 11px; font-weight: 600; color: var(--text-muted); text-transform: uppercase; letter-spacing: 0.05em;";
const ICON_BTN: &str =
    "background: none; border: none; color: var(--text-muted); cursor: pointer; padding: 2px;";
const CELL_INPUT: &str = "width: 100%; min-width: 60px; padding: 3px 6px; background: var(--bg-base); border: 1px solid var(--border); border-radius: 3px; color: var(--text-primary); font-family: var(--font-mono); font-size: 11px; outline: none; box-sizing: border-box;";
const EMPTY_MSG: &str =
    "padding: 40px; text-align: center; font-size: 12px; color: var(--text-muted);";

// ── State ────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy)]
struct Db {
    tables: RwSignal<Vec<String>>,
    selected: RwSignal<Option<String>>,
    columns: RwSignal<Vec<Value>>,
    pk_columns: RwSignal<Vec<String>>,
    rows: RwSignal<Vec<Value>>,
    total: RwSignal<f64>,
    limit: RwSignal<f64>,
    offset: RwSignal<f64>,
    loading: RwSignal<bool>,
    error: RwSignal<String>,
    editing_row: RwSignal<Option<usize>>,
    edit_values: RwSignal<Map<String, Value>>,
    edit_saving: RwSignal<bool>,
    show_insert: RwSignal<bool>,
    insert_values: RwSignal<Map<String, Value>>,
    insert_saving: RwSignal<bool>,
    delete_row_id: RwSignal<Option<Value>>,
    delete_loading: RwSignal<bool>,
}

impl Db {
    fn new() -> Self {
        Self {
            tables: RwSignal::new(vec![]),
            selected: RwSignal::new(None),
            columns: RwSignal::new(vec![]),
            pk_columns: RwSignal::new(vec![]),
            rows: RwSignal::new(vec![]),
            total: RwSignal::new(0.0),
            limit: RwSignal::new(100.0),
            offset: RwSignal::new(0.0),
            loading: RwSignal::new(true),
            error: RwSignal::new(String::new()),
            editing_row: RwSignal::new(None),
            edit_values: RwSignal::new(Map::new()),
            edit_saving: RwSignal::new(false),
            show_insert: RwSignal::new(false),
            insert_values: RwSignal::new(Map::new()),
            insert_saving: RwSignal::new(false),
            delete_row_id: RwSignal::new(None),
            delete_loading: RwSignal::new(false),
        }
    }

    async fn load_tables(self) {
        self.loading.set(true);
        match api::db_tables().await {
            Ok(res) => self
                .tables
                .set(res.arr("tables").iter().map(js_string).collect::<Vec<_>>()),
            Err(e) => self.error.set(or_msg(e, "Failed to load tables")),
        }
        self.loading.set(false);
    }

    async fn load_table(self, name: String, lim: f64, off: f64) {
        self.loading.set(true);
        self.error.set(String::new());
        self.editing_row.set(None);
        self.show_insert.set(false);
        match api::db_table_rows(&name, lim as u32, off as u32).await {
            Ok(res) => {
                self.columns.set(res.arr("columns"));
                self.pk_columns
                    .set(res.arr("pk_columns").iter().map(js_string).collect());
                self.rows.set(res.arr("rows"));
                self.total.set(res.n("total"));
                self.limit.set(res.on("limit").unwrap_or(lim));
                self.offset.set(res.on("offset").unwrap_or(off));
                self.selected.set(Some(name));
            }
            Err(e) => self.error.set(or_msg(e, "Failed to load table")),
        }
        self.loading.set(false);
    }

    /// Reload the current table at the current page.
    async fn reload(self, name: String) {
        let (l, o) = (self.limit.get_untracked(), self.offset.get_untracked());
        self.load_table(name, l, o).await;
    }

    fn spawn_load(self, name: String, lim: f64, off: f64) {
        spawn_local(self.load_table(name, lim, off));
    }

    fn start_edit(self, i: usize) {
        let row = self.rows.with_untracked(|r| r.get(i).cloned());
        self.editing_row.set(Some(i));
        self.edit_values
            .set(row.and_then(|r| r.as_object().cloned()).unwrap_or_default());
    }

    fn cancel_edit(self) {
        self.editing_row.set(None);
        self.edit_values.set(Map::new());
    }

    fn save_edit(self) {
        let (Some(i), Some(table)) = (
            self.editing_row.get_untracked(),
            self.selected.get_untracked(),
        ) else {
            return;
        };
        let Some(row) = self.rows.with_untracked(|r| r.get(i).cloned()) else {
            return;
        };
        let row_id = build_row_id(&row, &self.pk_columns.get_untracked());
        let changed = self
            .edit_values
            .with_untracked(|ev| changed_values(ev, &row));
        if changed.is_empty() {
            self.cancel_edit();
            return;
        }
        self.edit_saving.set(true);
        spawn_local(async move {
            match api::db_update_row(&table, Value::Object(changed), row_id).await {
                Ok(_) => {
                    self.editing_row.set(None);
                    self.edit_values.set(Map::new());
                    self.reload(table).await;
                }
                Err(e) => self.error.set(or_msg(e, "Failed to update row")),
            }
            self.edit_saving.set(false);
        });
    }

    fn start_insert(self) {
        self.insert_values
            .set(self.columns.with_untracked(|c| insert_init(c)));
        self.show_insert.set(true);
    }

    fn do_insert(self) {
        let Some(table) = self.selected.get_untracked() else {
            return;
        };
        self.insert_saving.set(true);
        let values = Value::Object(self.insert_values.get_untracked());
        spawn_local(async move {
            match api::db_insert_row(&table, values).await {
                Ok(_) => {
                    self.show_insert.set(false);
                    self.insert_values.set(Map::new());
                    self.reload(table).await;
                }
                Err(e) => self.error.set(or_msg(e, "Failed to insert row")),
            }
            self.insert_saving.set(false);
        });
    }

    fn confirm_delete(self) {
        let (Some(row_id), Some(table)) = (
            self.delete_row_id.get_untracked(),
            self.selected.get_untracked(),
        ) else {
            return;
        };
        self.delete_loading.set(true);
        spawn_local(async move {
            match api::db_delete_row(&table, row_id).await {
                Ok(_) => {
                    self.delete_row_id.set(None);
                    self.reload(table).await;
                }
                Err(e) => {
                    self.error.set(or_msg(e, "Failed to delete row"));
                    self.delete_row_id.set(None);
                }
            }
            self.delete_loading.set(false);
        });
    }
}

// ── Component ────────────────────────────────────────────────────────────────

#[component]
pub fn DatabasePage() -> impl IntoView {
    let db = Db::new();

    // SQL query state
    let sql = RwSignal::new("SELECT * FROM modules LIMIT 10;".to_string());
    let read_only = RwSignal::new(true);
    let query_result = RwSignal::new(None::<Value>);
    let query_loading = RwSignal::new(false);
    let query_error = RwSignal::new(String::new());

    spawn_local(db.load_tables());

    let run_query = move |_| {
        query_loading.set(true);
        query_error.set(String::new());
        query_result.set(None);
        let (q, ro) = (sql.get_untracked(), read_only.get_untracked());
        spawn_local(async move {
            match api::db_query(&q, ro).await {
                Ok(res) => query_result.set(Some(res)),
                Err(e) => query_error.set(or_msg(e, "Query failed")),
            }
            query_loading.set(false);
        });
    };

    let can_edit = Memo::new(move |_| db.pk_columns.with(|p| !p.is_empty()));
    let selected = Memo::new(move |_| db.selected.get());

    // ── Sidebar: table list ──
    let table_list = move || {
        let ts = db.tables.get();
        if db.loading.get() && ts.is_empty() {
            return view! {
                <div style="padding: 20px; text-align: center; font-size: 12px; color: var(--text-muted);">"Loading..."</div>
            }
            .into_any();
        }
        ts.into_iter()
            .map(|t| {
                let t = StoredValue::new(t);
                let is_sel = move || db.selected.with(|s| t.with_value(|t| s.as_deref() == Some(t.as_str())));
                view! {
                    <button
                        on:click=move |_| db.spawn_load(t.get_value(), 100.0, 0.0)
                        style=move || format!(
                            "width: 100%; display: flex; align-items: center; gap: 8px; padding: 8px 12px; background: {}; border: none; border-bottom: 1px solid var(--border-subtle); cursor: pointer; text-align: left; transition: background 0.1s;",
                            if is_sel() { "var(--accent-dim)" } else { "transparent" }
                        )
                        on:mouseenter=move |ev| if !is_sel() { set_target_style(&ev, "background", "var(--bg-hover)") }
                        on:mouseleave=move |ev| if !is_sel() { set_target_style(&ev, "background", "transparent") }
                    >
                        <Icon name="Table2" size=14.0 style=Signal::derive(move || format!(
                            "color: {}; flex-shrink: 0;",
                            if is_sel() { "var(--accent)" } else { "var(--text-muted)" }
                        )) />
                        <span style=move || format!(
                            "font-size: 12px; font-family: var(--font-mono); color: {};",
                            if is_sel() { "var(--text-primary)" } else { "var(--text-secondary)" }
                        )>{t.get_value()}</span>
                    </button>
                }
            })
            .collect_view()
            .into_any()
    };

    // ── Query result ──
    let query_result_view = move || {
        query_result.get().map(|res| {
            let cols: Vec<String> = res.arr("columns").iter().map(js_string).collect();
            let table = crate::js::js_truthy(res.g("columns")).then(|| {
                let head = cols
                    .iter()
                    .map(|c| view! {
                        <th style="text-align: left; padding: 6px 10px; font-size: 10px; font-weight: 600; color: var(--text-muted); text-transform: uppercase; border-bottom: 1px solid var(--border);">{c.clone()}</th>
                    })
                    .collect_view();
                let body = res
                    .arr("rows")
                    .into_iter()
                    .map(|row| {
                        let cells = cols
                            .iter()
                            .map(|c| view! {
                                <td style="padding: 4px 10px; font-family: var(--font-mono); font-size: 11px; color: var(--text-secondary); max-width: 300px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;">
                                    {format_value(row.get(c))}
                                </td>
                            })
                            .collect_view();
                        view! { <tr style="border-bottom: 1px solid var(--border-subtle);">{cells}</tr> }
                    })
                    .collect_view();
                view! {
                    <table style="width: 100%; border-collapse: collapse; font-size: 11px;">
                        <thead style="position: sticky; top: 0px; background: var(--bg-elevated);">
                            <tr>{head}</tr>
                        </thead>
                        <tbody>{body}</tbody>
                    </table>
                }
            });
            view! {
                <div style="border-top: 1px solid var(--border); max-height: 300px; overflow: auto;" class="no-scrollbar">
                    <div style="padding: 8px 12px; font-size: 11px; color: var(--text-muted); border-bottom: 1px solid var(--border-subtle);">
                        {query_summary(&res)}
                    </div>
                    {table}
                </div>
            }
        })
    };

    // ── Insert row ──
    let insert_row = move || {
        let cells = db
            .columns
            .get()
            .into_iter()
            .map(|col| {
                let name = StoredValue::new(col.s("name"));
                if col.t("is_pk") {
                    view! {
                        <td style="padding: 2px 4px;">
                            <span style="color: var(--text-muted); font-size: 10px; font-style: italic;">"auto"</span>
                        </td>
                    }
                    .into_any()
                } else {
                    view! {
                        <td style="padding: 2px 4px;">
                            <input
                                type="text"
                                prop:value=move || db.insert_values.with(|m| name.with_value(|n| m.get(n).map(js_string).unwrap_or_default()))
                                on:input=move |ev| {
                                    let v = event_target_value(&ev);
                                    db.insert_values.update(|m| { m.insert(name.get_value(), Value::String(v)); });
                                }
                                placeholder="NULL"
                                style=CELL_INPUT
                            />
                        </td>
                    }
                    .into_any()
                }
            })
            .collect_view();
        view! {
            <tr style="border-bottom: 2px solid var(--accent); background: var(--accent-dim);">
                {move || can_edit.get().then(|| view! {
                    <td style="padding: 4px 8px;">
                        <div style="display: flex; gap: 2px;">
                            <button on:click=move |_| db.do_insert() disabled=move || db.insert_saving.get() title="Save"
                                style=move || format!("background: none; border: none; color: var(--success); cursor: pointer; padding: 2px; opacity: {};", if db.insert_saving.get() { "0.5" } else { "1" })>
                                <Icon name="Save" size=13.0 />
                            </button>
                            <button on:click=move |_| db.show_insert.set(false) title="Cancel" style=ICON_BTN>
                                <Icon name="X" size=13.0 />
                            </button>
                        </div>
                    </td>
                })}
                {cells}
            </tr>
        }
    };

    // ── Data rows ──
    let data_rows = move || {
        let editing = db.editing_row.get();
        let cols = db.columns.get();
        let edit_ok = can_edit.get();
        db.rows
            .get()
            .into_iter()
            .enumerate()
            .map(|(i, row)| {
                let is_editing = editing == Some(i);
                let row = StoredValue::new(row);
                let actions = edit_ok.then(|| {
                    let inner = if is_editing {
                        view! {
                            <div style="display: flex; gap: 2px;">
                                <button on:click=move |_| db.save_edit() disabled=move || db.edit_saving.get() title="Save"
                                    style=move || format!("background: none; border: none; color: var(--success); cursor: pointer; padding: 2px; opacity: {};", if db.edit_saving.get() { "0.5" } else { "1" })>
                                    <Icon name="Save" size=13.0 />
                                </button>
                                <button on:click=move |_| db.cancel_edit() title="Cancel" style=ICON_BTN>
                                    <Icon name="X" size=13.0 />
                                </button>
                            </div>
                        }
                        .into_any()
                    } else {
                        view! {
                            <div style="display: flex; gap: 2px;">
                                <button on:click=move |_| db.start_edit(i) title="Edit" style=ICON_BTN>
                                    <Icon name="Edit3" size=13.0 />
                                </button>
                                <button
                                    on:click=move |_| {
                                        let id = row.with_value(|r| build_row_id(r, &db.pk_columns.get_untracked()));
                                        db.delete_row_id.set(Some(id));
                                    }
                                    title="Delete"
                                    style=ICON_BTN
                                >
                                    <Icon name="Trash2" size=13.0 />
                                </button>
                            </div>
                        }
                        .into_any()
                    };
                    view! { <td style="padding: 4px 8px;">{inner}</td> }
                });
                let cells = cols
                    .iter()
                    .map(|col| {
                        let name = StoredValue::new(col.s("name"));
                        let display = row.with_value(|r| format_value(name.with_value(|n| r.get(n))));
                        let style = format!(
                            "padding: {}; font-family: var(--font-mono); font-size: 11px; color: var(--text-secondary); max-width: 300px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;",
                            if is_editing { "2px 4px" } else { "4px 10px" }
                        );
                        if is_editing {
                            view! {
                                <td style=style>
                                    <input
                                        type="text"
                                        prop:value=move || db.edit_values.with(|m| name.with_value(|n| edit_input_value(m.get(n))))
                                        on:input=move |ev| {
                                            let v = parse_edit_input(&event_target_value(&ev));
                                            db.edit_values.update(|m| { m.insert(name.get_value(), v); });
                                        }
                                        placeholder="NULL"
                                        style=CELL_INPUT
                                    />
                                </td>
                            }
                            .into_any()
                        } else {
                            let title = display.clone();
                            view! { <td style=style title=title>{display}</td> }.into_any()
                        }
                    })
                    .collect_view();
                view! {
                    <tr
                        style=format!(
                            "border-bottom: 1px solid var(--border-subtle); background: {};",
                            if is_editing { "var(--accent-dim)" } else { "transparent" }
                        )
                        on:mouseenter=move |ev| if !is_editing { set_target_style(&ev, "background", "var(--bg-hover)") }
                        on:mouseleave=move |ev| if !is_editing { set_target_style(&ev, "background", "transparent") }
                    >
                        {actions}
                        {cells}
                    </tr>
                }
            })
            .collect_view()
    };

    // ── Table data body (loading / empty / table) ──
    let table_body = move || {
        if db.loading.get() {
            return view! { <div style=EMPTY_MSG>"Loading..."</div> }.into_any();
        }
        if db.rows.with(|r| r.is_empty()) && !db.show_insert.get() {
            return view! { <div style=EMPTY_MSG>"No rows"</div> }.into_any();
        }
        let head = move || {
            db.columns
                .get()
                .into_iter()
                .map(|col| {
                    let pk = col.t("is_pk").then(|| {
                        view! { <span style="color: var(--accent); margin-left: 4px;">"PK"</span> }
                    });
                    view! {
                        <th style="text-align: left; padding: 6px 10px; font-size: 10px; font-weight: 600; color: var(--text-muted); text-transform: uppercase; letter-spacing: 0.03em; border-bottom: 1px solid var(--border); white-space: nowrap;">
                            {col.s("name")}
                            {pk}
                            <span style="display: block; font-size: 9px; font-weight: 400; text-transform: none; color: var(--text-muted); opacity: 0.6; margin-top: 2px;">
                                {col.s("type")}
                            </span>
                        </th>
                    }
                })
                .collect_view()
        };
        view! {
            <div style="max-height: 500px; overflow: auto;" class="no-scrollbar">
                <table style="width: 100%; border-collapse: collapse; font-size: 11px;">
                    <thead style="position: sticky; top: 0px; background: var(--bg-elevated); z-index: 1;">
                        <tr>
                            {move || can_edit.get().then(|| view! {
                                <th style="width: 70px; padding: 6px 8px; border-bottom: 1px solid var(--border);"></th>
                            })}
                            {head}
                        </tr>
                    </thead>
                    <tbody>
                        {move || db.show_insert.get().then(insert_row)}
                        {data_rows}
                    </tbody>
                </table>
            </div>
        }
        .into_any()
    };

    // ── Pagination footer ──
    let pagination = move || {
        let (total, limit, offset) = (db.total.get(), db.limit.get(), db.offset.get());
        (total > limit).then(|| {
            let (current, pages) = page_info(total, limit, offset);
            let prev_disabled = offset == 0.0;
            let next_disabled = offset + limit >= total;
            let btn = |disabled: bool| {
                format!(
                    "height: 28px; padding: 0px 10px; font-size: 11px; display: flex; align-items: center; gap: 4px; opacity: {};",
                    if disabled { "0.4" } else { "1" }
                )
            };
            view! {
                <div style="padding: 8px 12px; border-top: 1px solid var(--border); display: flex; align-items: center; justify-content: space-between;">
                    <span style="font-size: 11px; color: var(--text-muted);">
                        {format!("Page {} of {}", crate::format::fmt_num(current), crate::format::fmt_num(pages))}
                    </span>
                    <div style="display: flex; gap: 6px;">
                        <button
                            on:click=move |_| if let Some(t) = db.selected.get_untracked() { db.spawn_load(t, limit, (offset - limit).max(0.0)) }
                            disabled=prev_disabled
                            class="btn btn-secondary"
                            style=btn(prev_disabled)
                        >
                            <Icon name="ChevronLeft" size=12.0 />
                            " Prev"
                        </button>
                        <button
                            on:click=move |_| if let Some(t) = db.selected.get_untracked() { db.spawn_load(t, limit, offset + limit) }
                            disabled=next_disabled
                            class="btn btn-secondary"
                            style=btn(next_disabled)
                        >
                            "Next "
                            <Icon name="ChevronRight" size=12.0 />
                        </button>
                    </div>
                </div>
            }
        })
    };

    // ── Table data panel ──
    let table_panel = move || {
        selected.get().map(|name| {
            let name = StoredValue::new(name);
            view! {
                <div style=PANEL>
                    <div style="padding: 10px 12px; border-bottom: 1px solid var(--border); display: flex; align-items: center; justify-content: space-between;">
                        <div style="display: flex; align-items: center; gap: 8px;">
                            <Icon name="Table2" size=14.0 style="color: var(--accent);" />
                            <span style="font-size: 13px; font-weight: 600; color: var(--text-primary); font-family: var(--font-mono);">{name.get_value()}</span>
                            <span style="font-size: 11px; color: var(--text-muted);">{move || format!("{} rows", crate::format::fmt_num(db.total.get()))}</span>
                            {move || (!can_edit.get()).then(|| view! {
                                <span style="font-size: 10px; color: var(--text-muted); font-style: italic;">"(no PK — edit via SQL)"</span>
                            })}
                        </div>
                        <div style="display: flex; gap: 6px;">
                            {move || can_edit.get().then(|| view! {
                                <button on:click=move |_| db.start_insert() class="btn btn-primary" style="height: 28px; padding: 0px 10px; font-size: 11px; display: flex; align-items: center; gap: 4px;">
                                    <Icon name="Plus" size=12.0 />
                                    " Insert"
                                </button>
                            })}
                            <button
                                on:click=move |_| db.spawn_load(name.get_value(), db.limit.get_untracked(), db.offset.get_untracked())
                                style=ICON_BTN
                            >
                                <Icon name="RefreshCw" size=12.0 />
                            </button>
                        </div>
                    </div>
                    {table_body}
                    {pagination}
                </div>
            }
        })
    };

    view! {
        <div style="padding: 24px 32px; max-width: 1400px; margin: 0px auto;">
            <div style="display: flex; align-items: center; gap: 12px; margin-bottom: 20px;">
                <Icon name="Database" size=24.0 color="var(--accent)" />
                <div>
                    <h1 style="font-size: 22px; font-weight: 700; margin: 0px; color: var(--text-primary);">"Database"</h1>
                    <p style="font-size: 12px; color: var(--text-muted); margin: 4px 0px 0px;">
                        "Inspect, edit, and query database tables for debugging"
                    </p>
                </div>
            </div>

            {move || {
                let e = db.error.get();
                (!e.is_empty()).then(|| view! {
                    <div style="padding: 10px 14px; background: rgba(239,68,68,0.1); border: 1px solid rgba(239,68,68,0.3); border-radius: var(--radius); margin-bottom: 16px; font-size: 13px; color: #ef4444; display: flex; justify-content: space-between; align-items: center;">
                        <span>{e}</span>
                        <button on:click=move |_| db.error.set(String::new()) style="background: none; border: none; color: #ef4444; cursor: pointer;">
                            <Icon name="X" size=14.0 />
                        </button>
                    </div>
                })
            }}

            <div style="display: grid; grid-template-columns: 260px 1fr; gap: 16px;">
                // Sidebar: table list
                <div style=PANEL>
                    <div style="display: flex; align-items: center; justify-content: space-between; padding: 10px 12px; border-bottom: 1px solid var(--border);">
                        <span style=SECTION_LABEL>{move || format!("Tables ({})", db.tables.with(|t| t.len()))}</span>
                        <button on:click=move |_| spawn_local(db.load_tables()) style=ICON_BTN>
                            <Icon name="RefreshCw" size=12.0 />
                        </button>
                    </div>
                    <div style="max-height: 600px; overflow-y: auto;" class="no-scrollbar">
                        {table_list}
                    </div>
                </div>

                // Main: query + table data
                <div style="display: flex; flex-direction: column; gap: 16px;">
                    <div style=PANEL>
                        <div style="padding: 10px 12px; border-bottom: 1px solid var(--border); display: flex; align-items: center; justify-content: space-between;">
                            <span style=SECTION_LABEL>"SQL Query"</span>
                            <label style="display: flex; align-items: center; gap: 6px; font-size: 11px; color: var(--text-secondary); cursor: pointer;">
                                <input type="checkbox" prop:checked=move || read_only.get() on:change=move |ev| read_only.set(event_target_checked(&ev)) />
                                "Read-only"
                            </label>
                        </div>
                        <textarea
                            prop:value=move || sql.get()
                            on:input=move |ev| sql.set(event_target_value(&ev))
                            style="width: 100%; min-height: 80px; padding: 12px; background: var(--bg-base); border: none; color: var(--text-primary); font-family: var(--font-mono); font-size: 12px; resize: vertical; outline: none;"
                            spellcheck="false"
                        ></textarea>
                        <div style="padding: 8px 12px; border-top: 1px solid var(--border); display: flex; align-items: center; gap: 8px;">
                            <button
                                on:click=run_query
                                disabled=move || query_loading.get()
                                class="btn btn-primary"
                                style=move || format!(
                                    "height: 30px; padding: 0px 14px; font-size: 12px; display: flex; align-items: center; gap: 6px; opacity: {};",
                                    if query_loading.get() { "0.5" } else { "1" }
                                )
                            >
                                <Icon name="Play" size=12.0 />
                                " "
                                {move || if query_loading.get() { "Running..." } else { "Run" }}
                            </button>
                            {move || (!read_only.get()).then(|| view! {
                                <span style="display: flex; align-items: center; gap: 4px; font-size: 11px; color: #f59e0b;">
                                    <Icon name="AlertTriangle" size=12.0 />
                                    " Write mode — changes are permanent"
                                </span>
                            })}
                        </div>

                        {move || {
                            let e = query_error.get();
                            (!e.is_empty()).then(|| view! {
                                <div style="padding: 10px 14px; background: rgba(239,68,68,0.08); border-top: 1px solid var(--border); font-size: 12px; color: #ef4444; font-family: var(--font-mono);">
                                    {e}
                                </div>
                            })
                        }}

                        {query_result_view}
                    </div>

                    {table_panel}
                </div>
            </div>
        </div>

        {move || db.delete_row_id.with(|d| d.is_some()).then(|| {
            let table = db.selected.get_untracked().unwrap_or_else(|| "null".into());
            view! {
                <ConfirmDialog
                    title="Delete row"
                    message=format!("Delete this row from \"{table}\"? This cannot be undone.")
                    confirm_label="Delete"
                    variant="danger"
                    on_confirm=Callback::new(move |_| db.confirm_delete())
                    on_cancel=Callback::new(move |_| db.delete_row_id.set(None))
                />
            }
        })}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn format_value_matches_js() {
        assert_eq!(format_value(None), "");
        assert_eq!(format_value(Some(&Value::Null)), "NULL");
        assert_eq!(format_value(Some(&json!(true))), "true");
        assert_eq!(format_value(Some(&json!(false))), "false");
        assert_eq!(format_value(Some(&json!(42))), "42");
        assert_eq!(format_value(Some(&json!(1.5))), "1.5");
        assert_eq!(format_value(Some(&json!("x"))), "x");
        assert_eq!(format_value(Some(&json!({"a": 1}))), r#"{"a":1}"#);
        assert_eq!(format_value(Some(&json!([1, "b"]))), r#"[1,"b"]"#);
    }

    #[test]
    fn row_id_uses_pk_or_all_columns() {
        let row = json!({"id": 3, "name": "a", "v": null});
        assert_eq!(build_row_id(&row, &["id".into()]), json!({"id": 3}));
        assert_eq!(build_row_id(&row, &[]), row);
    }

    #[test]
    fn changed_values_only_diffs() {
        let row = json!({"id": 3, "name": "a", "v": null});
        let mut edit = row.as_object().unwrap().clone();
        assert!(changed_values(&edit, &row).is_empty());
        edit.insert("name".into(), json!("b"));
        edit.insert("id".into(), json!("3")); // string vs number differs in JSON
        let c = changed_values(&edit, &row);
        assert_eq!(c.len(), 2);
        assert_eq!(c["name"], json!("b"));
    }

    #[test]
    fn edit_input_roundtrip() {
        assert_eq!(edit_input_value(Some(&Value::Null)), "NULL");
        assert_eq!(edit_input_value(None), "");
        assert_eq!(edit_input_value(Some(&json!(7))), "7");
        assert_eq!(parse_edit_input("NULL"), Value::Null);
        assert_eq!(parse_edit_input("null"), json!("null"));
    }

    #[test]
    fn query_summary_texts() {
        assert_eq!(
            query_summary(&json!({"rows_affected": 2})),
            "2 row(s) affected"
        );
        assert_eq!(
            query_summary(&json!({"row_count": 5, "columns": []})),
            "5 row(s) returned"
        );
        assert_eq!(query_summary(&json!({})), "undefined row(s) returned");
    }

    #[test]
    fn pages() {
        assert_eq!(page_info(250.0, 100.0, 0.0), (1.0, 3.0));
        assert_eq!(page_info(250.0, 100.0, 200.0), (3.0, 3.0));
        assert_eq!(page_info(100.0, 100.0, 0.0), (1.0, 1.0));
    }

    #[test]
    fn insert_init_skips_pk() {
        let cols = vec![
            json!({"name": "id", "is_pk": true}),
            json!({"name": "n", "is_pk": false}),
        ];
        let m = insert_init(&cols);
        assert_eq!(m.len(), 1);
        assert_eq!(m["n"], json!(""));
    }
}
