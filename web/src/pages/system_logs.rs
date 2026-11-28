//! System logs page — port of `components/SystemLogs.tsx`.
//!
//! Pool history events with level filter pills (with counts), text search,
//! source select, plain-text export and "Load more" paging.

use crate::dom::{download_text, ls_get};
use crate::icons::Icon;
use crate::state::use_app;
use crate::types::ZfsLog;
use leptos::prelude::*;
use std::collections::BTreeSet;

const MAX_MSG: usize = 120;
const LOAD_INITIAL: usize = 25;
const LOAD_MORE_BY: usize = 25;

/// Per-level badge config: (label, color, bg, border).
pub fn level_cfg(level: &str) -> (&'static str, &'static str, &'static str, &'static str) {
    match level {
        "error" => (
            "ERR",
            "var(--danger)",
            "rgba(239,68,68,0.10)",
            "rgba(239,68,68,0.20)",
        ),
        "warning" => (
            "WRN",
            "var(--warning)",
            "rgba(245,158,11,0.10)",
            "rgba(245,158,11,0.20)",
        ),
        _ => (
            "INF",
            "var(--accent)",
            "var(--accent-dim)",
            "var(--accent-mid)",
        ),
    }
}

/// `log.pool || 'system'`
pub fn source_of(log: &ZfsLog) -> &str {
    match log.pool.as_deref() {
        Some(p) if !p.is_empty() => p,
        _ => "system",
    }
}

/// `sources`: "all" followed by the sorted unique sources.
pub fn log_sources(logs: &[ZfsLog]) -> Vec<String> {
    let set: BTreeSet<&str> = logs.iter().map(source_of).collect();
    std::iter::once("all".to_string())
        .chain(set.into_iter().map(String::from))
        .collect()
}

/// `filtered`: search in message/pool, level filter, source filter.
pub fn filter_logs(logs: &[ZfsLog], search: &str, level: &str, source: &str) -> Vec<ZfsLog> {
    let q = search.to_lowercase();
    logs.iter()
        .filter(|l| {
            let match_search = l.message.to_lowercase().contains(&q)
                || l.pool.as_deref().unwrap_or("").to_lowercase().contains(&q);
            let match_level = level == "all" || l.level == level;
            let match_source = source == "all" || source_of(l) == source;
            match_search && match_level && match_source
        })
        .cloned()
        .collect()
}

/// Export text: `[ts] [LEVEL] [pool] message` lines joined by `\n`.
pub fn export_text(logs: &[ZfsLog]) -> String {
    logs.iter()
        .map(|l| {
            let pool = match l.pool.as_deref() {
                Some(p) if !p.is_empty() => format!(" [{p}]"),
                _ => String::new(),
            };
            format!(
                "[{}] [{}]{} {}",
                l.timestamp,
                l.level.to_uppercase(),
                pool,
                l.message
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `message.length > MAX_MSG` (JS length = UTF-16 code units).
pub fn is_long(message: &str) -> bool {
    message.encode_utf16().count() > MAX_MSG
}

#[component]
pub fn SystemLogs() -> impl IntoView {
    let app = use_app();
    let logs = app.logs;

    let search = RwSignal::new(String::new());
    let level_filter = RwSignal::new("all".to_string());
    let source_filter = RwSignal::new("all".to_string());
    let expanded = RwSignal::new(Vec::<String>::new());
    let visible_count = RwSignal::new(LOAD_INITIAL);
    let anim_enabled = ls_get("page_animations").as_deref() != Some("false");

    let sources = Memo::new(move |_| logs.with(|l| log_sources(l)));
    let filtered = Memo::new(move |_| {
        let q = search.get();
        let lv = level_filter.get();
        let src = source_filter.get();
        logs.with(|l| filter_logs(l, &q, &lv, &src))
    });

    // Reset visible count when filters change.
    Effect::new(move |_| {
        search.track();
        level_filter.track();
        source_filter.track();
        visible_count.set(LOAD_INITIAL);
    });

    let visible_logs = Memo::new(move |_| {
        let n = visible_count.get();
        filtered.with(|f| f.iter().take(n).cloned().collect::<Vec<_>>())
    });

    let count_of = move |lv: &str| logs.with(|l| l.iter().filter(|x| x.level == lv).count());
    let is_filtered = move || {
        !search.get().is_empty() || level_filter.get() != "all" || source_filter.get() != "all"
    };

    let handle_export = move |_| {
        let content = filtered.with_untracked(|f| export_text(f));
        download_text("zfs-events.txt", &content, "text/plain");
    };

    let toggle_expand = move |id: String| {
        expanded.update(|e| {
            if let Some(i) = e.iter().position(|x| *x == id) {
                e.remove(i);
            } else {
                e.push(id);
            }
        });
    };

    let filters: [(&'static str, &'static str); 4] = [
        ("all", "All"),
        ("error", "Error"),
        ("warning", "Warning"),
        ("info", "Info"),
    ];

    let row = move |i: usize, log: ZfsLog| {
        let (label, color, bg, border) = level_cfg(&log.level);
        let id = if log.id.is_empty() {
            i.to_string()
        } else {
            log.id.clone()
        };
        let long = is_long(&log.message);
        let id_c = id.clone();
        let is_expanded = Memo::new(move |_| expanded.with(|e| e.contains(&id_c)));
        let delay = i.min(20) * 30;
        let style = format!(
            "cursor: {}; height: auto;{}",
            if long { "pointer" } else { "default" },
            if anim_enabled {
                format!(" animation-duration: 0.18s; animation-delay: {delay}ms;")
            } else {
                String::new()
            }
        );
        view! {
            <tr
                class=if anim_enabled { "fx-slide-down" } else { "" }
                on:click=move |_| {
                    if long {
                        toggle_expand(id.clone());
                    }
                }
                style=style
            >
                <td>
                    <span style="font-size: 11px; font-family: var(--font-mono); color: var(--text-muted);">
                        {log.timestamp.clone()}
                    </span>
                </td>
                <td>
                    <div style=format!(
                        "display: inline-flex; align-items: center; justify-content: center; width: 38px; height: 20px; background: {bg}; border: 1px solid {border}; border-radius: 4px; font-size: 9px; font-family: var(--font-mono); font-weight: 700; color: {color}; letter-spacing: 0.05em;",
                    )>{label}</div>
                </td>
                <td>
                    {match log.pool.clone().filter(|p| !p.is_empty()) {
                        Some(p) => view! {
                            <span style="font-size: 11px; font-family: var(--font-mono); color: var(--accent); background: var(--accent-dim); border: 1px solid var(--accent-mid); padding: 2px 6px; border-radius: 4px;">
                                {p}
                            </span>
                        }
                        .into_any(),
                        None => view! {
                            <span style="font-size: 11px; font-family: var(--font-mono); color: var(--text-muted);">"system"</span>
                        }
                        .into_any(),
                    }}
                </td>
                <td>
                    <div style="display: flex; align-items: flex-start; gap: 6px; padding: 6px 0px;">
                        {long.then(|| view! {
                            <span style="color: var(--text-muted); flex-shrink: 0; margin-top: 1px;">
                                <Icon
                                    name=Signal::derive(move || {
                                        if is_expanded.get() { "ChevronDown" } else { "ChevronRight" }.to_string()
                                    })
                                    size=12.0
                                />
                            </span>
                        })}
                        <p style=move || {
                            let clamp = if long && !is_expanded.get() {
                                " overflow: hidden; display: -webkit-box; -webkit-line-clamp: 1; -webkit-box-orient: vertical;"
                            } else {
                                ""
                            };
                            format!(
                                "font-size: 12px; font-family: var(--font-mono); color: var(--text-secondary); line-height: 1.5; margin: 0px; word-break: break-word;{clamp}"
                            )
                        }>{log.message.clone()}</p>
                    </div>
                </td>
            </tr>
        }
    };

    view! {
        <div style="padding-bottom: 40px;">
            // Page header
            <div style="display: flex; align-items: flex-start; justify-content: space-between; margin-bottom: 28px; flex-wrap: wrap; gap: 16px;">
                <div>
                    <h1 style="font-size: 22px; font-weight: 700; color: var(--text-primary); font-family: var(--font-ui); letter-spacing: -0.01em; margin: 0px;">
                        "System Logs"
                    </h1>
                    <p style="font-size: 11px; color: var(--text-muted); font-family: var(--font-ui); margin-top: 4px; letter-spacing: 0.06em; text-transform: uppercase;">
                        "Pool history & event telemetry"
                    </p>
                </div>

                // Level filter pills
                <div style="display: flex; align-items: center; gap: 8px; flex-wrap: wrap;">
                    {filters
                        .into_iter()
                        .map(|(key, label)| {
                            let count = move || {
                                if key == "all" { logs.with(|l| l.len()) } else { count_of(key) }
                            };
                            view! {
                                <button
                                    on:click=move |_| level_filter.set(key.to_string())
                                    style=move || {
                                        let active = level_filter.get() == key;
                                        let cfg = (key != "all").then(|| level_cfg(key));
                                        let (border, bg, color) = if active {
                                            match cfg {
                                                Some((_, c, b, br)) => (format!("1px solid {br}"), b, c),
                                                None => (
                                                    "1px solid var(--border-mid)".to_string(),
                                                    "rgba(255,255,255,0.06)",
                                                    "var(--text-primary)",
                                                ),
                                            }
                                        } else {
                                            ("1px solid var(--border)".to_string(), "transparent", "var(--text-muted)")
                                        };
                                        format!(
                                            "height: 30px; padding: 0 14px; border-radius: 6px; font-size: 11px; font-family: var(--font-ui); font-weight: 600; letter-spacing: 0.04em; cursor: pointer; transition: all 0.12s; border: {border}; background: {bg}; color: {color};"
                                        )
                                    }
                                >
                                    {format!("{label} ")}
                                    <span style="opacity: 0.7;">{move || format!("({})", count())}</span>
                                </button>
                            }
                        })
                        .collect_view()}
                </div>
            </div>

            // Main card
            <div class="card" style="overflow: hidden; padding: 0px;">
                // Toolbar
                <div style="padding: 14px 20px; display: flex; gap: 10px; align-items: center; border-bottom: 1px solid var(--border); background: rgba(255,255,255,0.01); flex-wrap: wrap;">
                    <div style="position: relative; flex: 1 1 0%; min-width: 180px;">
                        <Icon name="Search" size=13.0 style="position: absolute; left: 11px; top: 50%; transform: translateY(-50%); color: var(--text-muted); pointer-events: none;" />
                        <input
                            type="text"
                            class="input"
                            placeholder="Search events…"
                            prop:value=move || search.get()
                            on:input=move |ev| search.set(event_target_value(&ev))
                            style="width: 100%; padding-left: 34px;"
                        />
                    </div>

                    // Source filter
                    {move || {
                        let src = sources.get();
                        (src.len() > 2).then(|| view! {
                            <select
                                on:change=move |ev| source_filter.set(event_target_value(&ev))
                                class="select"
                                style="width: 140px;"
                            >
                                {src
                                    .into_iter()
                                    .map(|s| {
                                        let s2 = s.clone();
                                        let text = if s == "all" { "All sources".to_string() } else { s.clone() };
                                        view! {
                                            <option value=s prop:selected=move || source_filter.get() == s2>
                                                {text}
                                            </option>
                                        }
                                    })
                                    .collect_view()}
                            </select>
                        })
                    }}

                    <button
                        class="btn btn-secondary"
                        on:click=handle_export
                        style="display: flex; align-items: center; gap: 6px; flex-shrink: 0;"
                    >
                        <Icon name="Download" size=13.0 />
                        "Export"
                    </button>
                </div>

                // Table
                <div style="overflow-x: auto;">
                    <table class="data-table">
                        <thead>
                            <tr>
                                <th style="width: 170px;">"Timestamp"</th>
                                <th style="width: 60px;">"Level"</th>
                                <th style="width: 120px;">"Source"</th>
                                <th>"Message"</th>
                            </tr>
                        </thead>
                        <tbody>
                            <For
                                each=move || visible_logs.get().into_iter().enumerate()
                                key=|(i, l)| if l.id.is_empty() { i.to_string() } else { l.id.clone() }
                                children=move |(i, l)| row(i, l)
                            />
                        </tbody>
                    </table>
                </div>

                // Empty state
                {move || filtered.with(|f| f.is_empty()).then(|| view! {
                    <div style="padding: 80px 40px; display: flex; flex-direction: column; align-items: center; justify-content: center; text-align: center;">
                        <Icon name="FileText" size=40.0 style="color: var(--text-muted); opacity: 0.3; margin-bottom: 16px;" stroke_width=1.0 />
                        <h3 style="font-size: 16px; font-weight: 600; color: var(--text-secondary); font-family: var(--font-ui); margin-bottom: 8px;">
                            {if is_filtered() { "No matching events" } else { "No log events" }}
                        </h3>
                        <p style="font-size: 12px; color: var(--text-muted); font-family: var(--font-ui);">
                            "Pool history events will appear here."
                        </p>
                    </div>
                })}

                // Footer + load-more
                {move || {
                    let n = filtered.with(|f| f.len());
                    (n > 0).then(|| {
                        let v = visible_count.get();
                        let total = logs.with(|l| l.len());
                        let suffix = if is_filtered() {
                            format!(" · filtered from {total}")
                        } else {
                            String::new()
                        };
                        view! {
                            <div style="padding: 10px 20px; border-top: 1px solid var(--border); background: rgba(255,255,255,0.01); display: flex; align-items: center; justify-content: space-between; gap: 12px; flex-wrap: wrap;">
                                <span style="font-size: 11px; font-family: var(--font-mono); color: var(--text-muted);">
                                    {format!(
                                        "Showing {} of {n} event{}{suffix}",
                                        v.min(n),
                                        if n != 1 { "s" } else { "" },
                                    )}
                                </span>
                                {(v < n).then(|| view! {
                                    <button
                                        class="btn btn-secondary"
                                        on:click=move |_| visible_count.update(|c| *c += LOAD_MORE_BY)
                                        style="font-size: 11px; padding: 4px 14px; height: 28px;"
                                    >
                                        "Load more"
                                    </button>
                                })}
                            </div>
                        }
                    })
                }}
            </div>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn log(id: &str, level: &str, msg: &str, pool: Option<&str>) -> ZfsLog {
        ZfsLog {
            id: id.into(),
            timestamp: "2026-11-20.10:00:00".into(),
            level: level.into(),
            message: msg.into(),
            pool: pool.map(String::from),
        }
    }

    fn sample() -> Vec<ZfsLog> {
        vec![
            log("1", "info", "zpool create tank", Some("tank")),
            log("2", "error", "pool is DEGRADED", Some("backup")),
            log("3", "warning", "Kernel thing", None),
            log("4", "info", "empty pool", Some("")),
        ]
    }

    #[test]
    fn sources_sorted_unique() {
        assert_eq!(
            log_sources(&sample()),
            vec!["all", "backup", "system", "tank"]
        );
    }

    #[test]
    fn filtering() {
        let l = sample();
        assert_eq!(filter_logs(&l, "", "all", "all").len(), 4);
        assert_eq!(filter_logs(&l, "degraded", "all", "all")[0].id, "2");
        // search matches pool name too
        assert_eq!(filter_logs(&l, "TANK", "all", "all").len(), 1);
        assert_eq!(filter_logs(&l, "", "info", "all").len(), 2);
        let sys = filter_logs(&l, "", "all", "system");
        assert_eq!(
            sys.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(),
            vec!["3", "4"]
        );
        assert!(filter_logs(&l, "zzz", "all", "all").is_empty());
    }

    #[test]
    fn export_format() {
        let l = sample();
        assert_eq!(
            export_text(&l[..3]),
            "[2026-11-20.10:00:00] [INFO] [tank] zpool create tank\n\
             [2026-11-20.10:00:00] [ERROR] [backup] pool is DEGRADED\n\
             [2026-11-20.10:00:00] [WARNING] Kernel thing"
        );
        assert_eq!(export_text(&[]), "");
    }

    #[test]
    fn long_messages_and_levels() {
        assert!(!is_long(&"a".repeat(120)));
        assert!(is_long(&"a".repeat(121)));
        assert_eq!(level_cfg("error").0, "ERR");
        assert_eq!(level_cfg("bogus").0, "INF");
    }
}
