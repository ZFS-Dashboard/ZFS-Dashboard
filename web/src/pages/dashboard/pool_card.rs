//! Pool card of the Dashboard (scrub / resilver / rewrite / expansion
//! progress, quick scrub + snapshot actions).

use super::{compute_rewrite_dash, fmt_days, use_counter, PoolFillInfo};
use crate::format::{fmt_num, format_bytes, to_fixed};
use crate::icons::Icon;
use crate::js::Jv;
use crate::types::ZfsPool;
use leptos::prelude::*;
use serde_json::Value;
use std::time::Duration;
use wasm_bindgen::JsCast;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ScrubState {
    Idle,
    Running,
    Success,
    Error,
}

#[derive(Clone, Debug, PartialEq, Default)]
struct ScrubProg {
    progress: f64,
    time_remaining: String,
    is_resilver: bool,
    scan_speed: String,
}

impl ScrubProg {
    fn from(res: &Value) -> Self {
        Self {
            progress: res.n("progress"),
            time_remaining: res.s("time_remaining"),
            is_resilver: res.t("is_resilver"),
            scan_speed: res.s("scan_speed"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
struct ExpansionProg {
    vdev: String,
    progress: f64,
    eta: String,
    detail: String,
}

impl ExpansionProg {
    fn from(e: &Value) -> Option<Self> {
        e.t("in_progress").then(|| Self {
            vdev: e.s("vdev"),
            progress: e.n("progress"),
            eta: e.s("eta"),
            detail: e.s("detail"),
        })
    }
}

/// `${pool}@YYYY-MM-DD-HHMM` (local time).
pub(crate) fn default_snapshot_name(
    pool: &str,
    y: u32,
    mo: u32,
    d: u32,
    h: u32,
    mi: u32,
) -> String {
    format!("{pool}@{y}-{mo:02}-{d:02}-{h:02}{mi:02}")
}

/// Resilver progress line.
pub(crate) fn resilver_text(progress: f64, time_remaining: &str, scan_speed: &str) -> String {
    let mut s = format!("Resilvering: {}% done", to_fixed(progress, 2));
    if !time_remaining.is_empty() {
        s.push_str(&format!(", {time_remaining} to go"));
    }
    if !scan_speed.is_empty() {
        s.push_str(&format!(" at {scan_speed}"));
    }
    s
}

#[derive(Clone, Copy)]
struct St {
    name: Memo<String>,
    scrub_state: RwSignal<ScrubState>,
    scrub_prog: RwSignal<ScrubProg>,
    expansion: RwSignal<Option<ExpansionProg>>,
    poll: StoredValue<Option<IntervalHandle>>,
}

fn stop_poll(st: St) {
    if let Some(Some(h)) = st.poll.try_get_value() {
        h.clear();
    }
    st.poll.try_set_value(None);
}

fn start_poll(st: St) {
    if st.poll.get_value().is_some() {
        return;
    }
    let name = st.name.get_untracked();
    let h = set_interval_with_handle(
        move || {
            let name = name.clone();
            leptos::task::spawn_local(async move {
                match crate::api::get_scrub_status(&name).await {
                    Ok(res) => {
                        if res.t("in_progress") {
                            st.scrub_prog.try_set(ScrubProg::from(&res));
                        }
                        let e = res.g("expansion");
                        if !e.is_null() {
                            st.expansion.try_set(ExpansionProg::from(e));
                        }
                        if !res.t("in_progress") && !e.t("in_progress") {
                            stop_poll(st);
                            st.scrub_state.try_set(ScrubState::Success);
                            set_timeout(
                                move || {
                                    st.scrub_state.try_set(ScrubState::Idle);
                                },
                                Duration::from_millis(4000),
                            );
                        }
                    }
                    Err(_) => {
                        stop_poll(st);
                        st.scrub_state.try_set(ScrubState::Idle);
                    }
                }
            });
        },
        Duration::from_secs(1),
    );
    if let Ok(h) = h {
        st.poll.set_value(Some(h));
    }
}

const SPIN: &str = "width: 10px; height: 10px; border-radius: 50%; border: 1.5px solid rgba(255,255,255,0.2); animation: spin 0.7s linear infinite;";

fn spinner(color: &str) -> impl IntoView {
    view! { <div style=format!("{SPIN} border-top-color: {color};")></div> }
}

fn progress_bar(color: &'static str, width: String, transition: &'static str) -> impl IntoView {
    view! {
        <div style="height: 4px; background: rgba(255,255,255,0.06); border-radius: 9999px; overflow: hidden;">
            <div style=format!("height: 100%; width: {width}%; background: {color}; border-radius: 9999px; transition: width {transition};")></div>
        </div>
    }
}

#[component]
pub(super) fn PoolCard(
    #[prop(into)] pool: Signal<ZfsPool>,
    #[prop(into)] fill_info: Signal<Option<PoolFillInfo>>,
) -> impl IntoView {
    let name = Memo::new(move |_| pool.with(|p| p.name.clone()));
    let cap = Signal::derive(move || pool.with(|p| p.cap));
    let anim_cap = use_counter(cap);
    let st = St {
        name,
        scrub_state: RwSignal::new(ScrubState::Idle),
        scrub_prog: RwSignal::new(ScrubProg::default()),
        expansion: RwSignal::new(None),
        poll: StoredValue::new(None),
    };
    let rewrite_active = RwSignal::new(Vec::<Value>::new());
    let show_snap = RwSignal::new(false);
    let snap_name = RwSignal::new(String::new());
    let snap_error = RwSignal::new(String::new());
    let snap_working = RwSignal::new(false);
    let card_toast = RwSignal::new(String::new());
    let confirm_open = RwSignal::new(false);
    let pop_ref = NodeRef::<leptos::html::Div>::new();
    let input_ref = NodeRef::<leptos::html::Input>::new();

    // Scrub status once + active rewrites every second (per pool name).
    Effect::new(move |_| {
        let n = name.get();
        let n1 = n.clone();
        leptos::task::spawn_local(async move {
            if let Ok(res) = crate::api::get_scrub_status(&n1).await {
                if res.t("in_progress") {
                    st.scrub_state.try_set(ScrubState::Running);
                    st.scrub_prog.try_set(ScrubProg::from(&res));
                    start_poll(st);
                }
                if let Some(e) = ExpansionProg::from(res.g("expansion")) {
                    st.expansion.try_set(Some(e));
                    start_poll(st);
                }
            }
        });
        let poll_rew = move || {
            let n = n.clone();
            leptos::task::spawn_local(async move {
                if let Ok(r) = crate::api::get_active_rewrites().await {
                    let list: Vec<Value> = r
                        .arr("active")
                        .into_iter()
                        .filter(|e| e.s("pool") == n)
                        .collect();
                    rewrite_active.try_set(list);
                }
            });
        };
        poll_rew();
        let rew = set_interval_with_handle(poll_rew, Duration::from_secs(1)).ok();
        on_cleanup(move || {
            stop_poll(st);
            if let Some(h) = rew {
                h.clear();
            }
        });
    });

    // Close the snapshot popover on outside clicks; focus the input.
    Effect::new(move |_| {
        if !show_snap.get() {
            return;
        }
        if let Some(i) = input_ref.get() {
            let _ = i.focus();
        }
        let h = window_event_listener(leptos::ev::mousedown, move |e| {
            let inside = match (pop_ref.get_untracked(), e.target()) {
                (Some(p), Some(t)) => p.contains(t.dyn_ref::<web_sys::Node>()),
                _ => true,
            };
            if !inside {
                show_snap.set(false);
            }
        });
        on_cleanup(move || h.remove());
    });

    let open_snapshot = move |_| {
        let d = js_sys::Date::new_0();
        snap_name.set(default_snapshot_name(
            &name.get_untracked(),
            d.get_full_year(),
            d.get_month() + 1,
            d.get_date(),
            d.get_hours(),
            d.get_minutes(),
        ));
        snap_error.set(String::new());
        show_snap.set(true);
    };

    let create_snapshot = move || {
        snap_working.set(true);
        snap_error.set(String::new());
        let full = snap_name.get_untracked();
        leptos::task::spawn_local(async move {
            match crate::api::create_snapshot(&full, false).await {
                Ok(_) => {
                    card_toast.try_set("Snapshot created".into());
                    show_snap.try_set(false);
                    set_timeout(
                        move || {
                            card_toast.try_set(String::new());
                        },
                        Duration::from_millis(3000),
                    );
                }
                Err(e) => {
                    snap_error.try_set(if e.is_empty() {
                        "Failed to create snapshot".into()
                    } else {
                        e
                    });
                }
            }
            snap_working.try_set(false);
        });
    };

    let handle_scrub = move |_| {
        if st.scrub_state.get_untracked() == ScrubState::Running {
            return;
        }
        confirm_open.set(true);
    };
    let on_confirm = move || {
        st.scrub_state.set(ScrubState::Running);
        let n = name.get_untracked();
        leptos::task::spawn_local(async move {
            match crate::api::start_scrub(&n).await {
                Ok(_) => start_poll(st),
                Err(_) => {
                    st.scrub_state.try_set(ScrubState::Error);
                    set_timeout(
                        move || {
                            st.scrub_state.try_set(ScrubState::Idle);
                        },
                        Duration::from_millis(3000),
                    );
                }
            }
        });
    };

    let is_online = move || pool.with(|p| p.health == "ONLINE");
    let cap_color = move || {
        let c = cap.get();
        if c > 90.0 {
            "var(--danger)"
        } else if c > 80.0 {
            "var(--warning)"
        } else {
            "var(--success)"
        }
    };
    let running = move || st.scrub_state.get() == ScrubState::Running;

    view! {
        <div style=move || format!(
            "background: var(--bg-surface); border: 1px solid {}; border-radius: var(--radius-lg); padding: 20px 22px; position: relative;",
            if is_online() { "var(--border)" } else { "rgba(239,68,68,0.3)" }
        )>
            {move || {
                let t = card_toast.get();
                (!t.is_empty()).then(|| view! {
                    <div style="position: absolute; top: 12px; left: 50%; transform: translateX(-50%); background: var(--success-dim); border: 1px solid rgba(34,197,94,0.3); border-radius: var(--radius); padding: 5px 12px; font-family: var(--font-ui); font-size: 12px; color: var(--success); white-space: nowrap; z-index: 10;">
                        {t}
                    </div>
                })
            }}

            <div style="display: flex; align-items: flex-start; justify-content: space-between; margin-bottom: 18px;">
                <div>
                    <div style="font-family: var(--font-mono); font-size: 15px; font-weight: 600; color: var(--text-primary); letter-spacing: -0.01em;">
                        {move || name.get()}
                    </div>
                    <div style="font-size: 11px; color: var(--text-muted); font-family: var(--font-ui); margin-top: 2px;">
                        {move || pool.with(|p| format!(
                            "{} dedup · {}% frag",
                            if p.dedup.is_empty() { "1.00x" } else { p.dedup.as_str() },
                            fmt_num(p.frag)
                        ))}
                    </div>
                </div>
                <div style=move || {
                    let on = is_online();
                    format!(
                        "display: inline-flex; align-items: center; gap: 5px; padding: 3px 9px; border-radius: 9999px; border: 1px solid {}; background: {}; font-family: var(--font-mono); font-size: 10px; font-weight: 600; color: {};",
                        if on { "rgba(34,197,94,0.22)" } else { "rgba(239,68,68,0.25)" },
                        if on { "var(--success-dim)" } else { "var(--danger-dim)" },
                        if on { "var(--success)" } else { "var(--danger)" },
                    )
                }>
                    <span style=move || format!("width: 5px; height: 5px; border-radius: 50%; background: {}; display: inline-block;", if is_online() { "var(--success)" } else { "var(--danger)" })></span>
                    {move || pool.with(|p| p.health.clone())}
                </div>
            </div>

            <div style="margin-bottom: 16px;">
                <div style="display: flex; justify-content: space-between; margin-bottom: 6px;">
                    <span style="font-family: var(--font-ui); font-size: 11px; color: var(--text-muted);">"Storage usage"</span>
                    <span style=move || format!("font-family: var(--font-mono); font-size: 11px; color: {}; font-weight: 600;", cap_color())>
                        {move || format!("{}%", to_fixed(anim_cap.get(), 0))}
                    </span>
                </div>
                <div class="progress-track">
                    <div class="progress-fill" style=move || format!("width: {}%; background: {};", fmt_num(cap.get().min(100.0)), cap_color())></div>
                </div>
                <div style="display: flex; justify-content: space-between; margin-top: 5px;">
                    <span style="font-family: var(--font-mono); font-size: 10px; color: var(--text-muted);">{move || pool.with(|p| format!("{} used", p.alloc))}</span>
                    <span style="font-family: var(--font-mono); font-size: 10px; color: var(--text-muted);">{move || pool.with(|p| format!("{} free of {}", p.free, p.size))}</span>
                </div>
            </div>

            {move || fill_info.get().map(|f| {
                let days_until_full = (f.days > 0.0).then_some(f.days);
                let body = if f.fill_date == "Shrinking – not filling" {
                    view! { <span style="font-family: var(--font-mono); font-weight: 600;">"↓ Shrinking – not filling"</span> }.into_any()
                } else if f.fill_date == "Stable" {
                    view! { <span style="font-family: var(--font-mono); font-weight: 600;">"— Stable"</span> }.into_any()
                } else if f.rate_gb_day > 0.0 {
                    view! {
                        <span>
                            <span style="font-family: var(--font-mono); font-weight: 600;">
                                {format!("+{}/day", format_bytes(f.rate_gb_day * pool.with(|p| p.capacity_factor()) * 1_073_741_824.0))}
                            </span>
                        </span>
                        {days_until_full.map(|d| view! {
                            <span>
                                "· Full in "
                                <span style="font-family: var(--font-mono); font-weight: 600;">{fmt_days(d)}</span>
                            </span>
                        })}
                    }.into_any()
                } else {
                    ().into_any()
                };
                view! {
                    <div style=format!("font-size: 11px; font-family: var(--font-ui); margin-bottom: 14px; color: {}; display: flex; gap: 8px; flex-wrap: wrap;", f.color)>
                        {body}
                    </div>
                }
            })}

            {move || running().then(|| {
                let p = st.scrub_prog.get();
                if p.is_resilver {
                    view! {
                        <div style="margin-bottom: 16px; padding: 10px 14px; background: rgba(20,184,166,0.04); border-radius: var(--radius); border: 1px solid rgba(20,184,166,0.2);">
                            <div style="display: flex; justify-content: space-between; margin-bottom: 6px;">
                                <span style="font-size: 11px; color: var(--success); font-family: var(--font-ui); display: flex; align-items: center; gap: 6px;">
                                    {spinner("var(--success)")}" Resilvering"
                                </span>
                                <span style="font-size: 11px; color: var(--success); font-weight: 700; font-family: var(--font-mono);">{format!("{}%", to_fixed(p.progress, 2))}</span>
                            </div>
                            {progress_bar("var(--success)", fmt_num(p.progress), "0.5s")}
                            <div style="font-size: 10px; color: var(--text-muted); font-family: var(--font-mono); margin-top: 4px;">
                                {resilver_text(p.progress, &p.time_remaining, &p.scan_speed)}
                            </div>
                        </div>
                    }.into_any()
                } else {
                    view! {
                        <div style="margin-bottom: 16px; padding: 10px 14px; background: rgba(245,158,11,0.04); border-radius: var(--radius); border: 1px solid rgba(245,158,11,0.2);">
                            <div style="display: flex; justify-content: space-between; margin-bottom: 6px;">
                                <span style="font-size: 11px; color: var(--warning); font-family: var(--font-ui); display: flex; align-items: center; gap: 6px;">
                                    {spinner("var(--warning)")}" Scrubbing"
                                </span>
                                <div style="display: flex; gap: 12px; font-size: 11px; font-family: var(--font-mono);">
                                    {(!p.time_remaining.is_empty()).then(|| view! {
                                        <span style="color: var(--text-muted);">{format!("{} rem", p.time_remaining)}</span>
                                    })}
                                    <span style="color: var(--warning); font-weight: 700;">{format!("{}%", to_fixed(p.progress, 1))}</span>
                                </div>
                            </div>
                            {progress_bar("var(--warning)", fmt_num(p.progress), "0.5s")}
                        </div>
                    }.into_any()
                }
            })}

            {move || rewrite_active.get().into_iter().map(|r| {
                let (pct, label) = compute_rewrite_dash(&r);
                view! {
                    <div style="margin-bottom: 16px; padding: 10px 14px; background: rgba(56,189,248,0.04); border-radius: var(--radius); border: 1px solid rgba(56,189,248,0.2);">
                        <div style="display: flex; justify-content: space-between; margin-bottom: 6px;">
                            <span style="font-size: 11px; color: var(--info); font-family: var(--font-ui); display: flex; align-items: center; gap: 6px;">
                                {spinner("var(--info)")}" Rewriting"
                            </span>
                            <span style="font-size: 11px; color: var(--info); font-weight: 700; font-family: var(--font-mono);">{format!("{}%", to_fixed(pct, 2))}</span>
                        </div>
                        {progress_bar("var(--info)", fmt_num(pct.min(100.0)), "1s")}
                        <div style="font-size: 10px; color: var(--text-muted); font-family: var(--font-mono); margin-top: 4px;">{label}</div>
                    </div>
                }
            }).collect_view()}

            {move || st.expansion.get().map(|e| view! {
                <div style="margin-bottom: 16px; padding: 10px 14px; background: rgba(99,102,241,0.06); border-radius: var(--radius); border: 1px solid rgba(99,102,241,0.2);">
                    <div style="display: flex; justify-content: space-between; margin-bottom: 6px;">
                        <span style="font-size: 11px; color: var(--accent); font-family: var(--font-ui); display: flex; align-items: center; gap: 6px;">
                            {spinner("var(--accent)")}{format!(" Expanding {}", e.vdev)}
                        </span>
                        <div style="display: flex; gap: 12px; font-size: 11px; font-family: var(--font-mono);">
                            {(!e.eta.is_empty()).then(|| view! {
                                <span style="color: var(--text-muted);">{format!("{} rem", e.eta)}</span>
                            })}
                            <span style="color: var(--accent); font-weight: 700;">{format!("{}%", to_fixed(e.progress, 2))}</span>
                        </div>
                    </div>
                    {progress_bar("var(--accent)", fmt_num(e.progress), "1s")}
                    {(!e.detail.is_empty()).then(|| view! {
                        <div style="font-size: 10px; color: var(--text-muted); font-family: var(--font-mono); margin-top: 4px;">
                            {format!("Expanding {}: {}", e.vdev, e.detail.replacen(" copied", "", 1))}
                        </div>
                    })}
                </div>
            })}

            <div style="display: flex; justify-content: flex-end; gap: 8px; padding-top: 14px; border-top: 1px solid var(--border); position: relative;">
                <button
                    class="btn btn-secondary"
                    style=move || format!("height: 26px; padding: 0px 10px; font-size: 11px; display: flex; align-items: center; gap: 4px; opacity: {};", if running() { "0.65" } else { "1" })
                    on:click=handle_scrub
                    disabled=running
                >
                    {move || running().then(|| spinner("currentColor"))}
                    {move || match st.scrub_state.get() {
                        ScrubState::Running => "Scrubbing…",
                        ScrubState::Success => "Done ✓",
                        _ => "Scrub",
                    }}
                </button>

                <div style="position: relative;" node_ref=pop_ref>
                    <button
                        class="btn btn-secondary"
                        style="height: 26px; padding: 0px 10px; font-size: 11px; display: flex; align-items: center; gap: 4px;"
                        on:click=open_snapshot
                    >
                        <Icon name="Camera" size=11.0 />
                        " Snapshot"
                    </button>
                    <Show when=move || show_snap.get()>
                        <div style="position: absolute; bottom: 32px; right: 0px; z-index: 20; width: 260px; background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius-lg); padding: 16px; box-shadow: 0 8px 32px rgba(0,0,0,0.4);">
                            <div style="font-family: var(--font-ui); font-size: 11px; font-weight: 600; color: var(--text-secondary); margin-bottom: 10px;">
                                "New Snapshot"
                            </div>
                            <input
                                node_ref=input_ref
                                prop:value=move || snap_name.get()
                                on:input=move |ev| snap_name.set(event_target_value(&ev))
                                style=move || format!("width: 100%; height: 32px; padding: 0px 10px; background: var(--bg-base); border: 1px solid var(--border); border-radius: var(--radius); color: var(--text-primary); font-family: var(--font-mono); font-size: 11px; outline: none; box-sizing: border-box; margin-bottom: {}px;", if snap_error.with(|e| e.is_empty()) { 12 } else { 6 })
                                on:keydown=move |e: web_sys::KeyboardEvent| {
                                    if e.key() == "Enter" { create_snapshot(); }
                                    if e.key() == "Escape" { show_snap.set(false); }
                                }
                            />
                            {move || {
                                let e = snap_error.get();
                                (!e.is_empty()).then(|| view! {
                                    <div style="font-size: 11px; color: var(--danger); font-family: var(--font-ui); margin-bottom: 8px;">{e}</div>
                                })
                            }}
                            <div style="display: flex; gap: 8px; align-items: center;">
                                <button
                                    class="btn btn-primary"
                                    style="flex: 1 1 0%; height: 28px; font-size: 11px; display: flex; align-items: center; justify-content: center; gap: 6px;"
                                    on:click=move |_| create_snapshot()
                                    disabled=move || snap_working.get() || snap_name.with(|s| s.trim().is_empty())
                                >
                                    {move || snap_working.get().then(|| spinner("#fff"))}
                                    {move || if snap_working.get() { "Creating…" } else { "Create" }}
                                </button>
                                <button
                                    on:click=move |_| show_snap.set(false)
                                    style="background: none; border: none; cursor: pointer; font-size: 12px; color: var(--text-muted); font-family: var(--font-ui); padding: 0px 4px;"
                                >
                                    "Cancel"
                                </button>
                            </div>
                        </div>
                    </Show>
                </div>
            </div>

            <Show when=move || confirm_open.get()>
                <div style="position: fixed; inset: 0px; background: rgba(0,0,0,0.8); display: flex; align-items: center; justify-content: center; z-index: 1100; backdrop-filter: blur(4px); animation: fadeIn 0.2s ease-out;">
                    <div style="background: var(--bg-surface); padding: 24px; border-radius: var(--radius-lg); border: 1px solid var(--border); max-width: 400px; width: 100%; box-shadow: 0 20px 50px rgba(0,0,0,0.6);">
                        <div style="display: flex; align-items: center; gap: 12px; margin-bottom: 16px;">
                            <div style="width: 40px; height: 40px; border-radius: 50%; background: rgba(239, 68, 68, 0.1); border: 1px solid rgba(239, 68, 68, 0.2); display: flex; align-items: center; justify-content: center; color: var(--danger);">
                                <Icon name="AlertTriangle" size=20.0 />
                            </div>
                            <h4 style="margin: 0px; font-size: 16px; font-weight: 700; color: var(--text-primary);">"Start ZFS Scrub"</h4>
                        </div>
                        <p style="color: var(--text-muted); font-size: 13px; line-height: 1.5; margin: 0px 0px 20px;">
                            {move || format!("Are you sure you want to start a ZFS scrub on the pool \"{}\"? Scrubbing validates the integrity of all data blocks on disks. It can temporarily degrade I/O performance.", name.get())}
                        </p>
                        <div style="display: flex; justify-content: flex-end; gap: 12px;">
                            <button class="btn btn-secondary" on:click=move |_| confirm_open.set(false) style="padding: 8px 16px; font-size: 13px;">"Cancel"</button>
                            <button
                                class="btn btn-primary"
                                on:click=move |_| { on_confirm(); confirm_open.set(false); }
                                style="padding: 8px 16px; font-size: 13px; background: var(--danger); border-color: var(--danger);"
                            >"Confirm"</button>
                        </div>
                    </div>
                </div>
            </Show>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_name_is_zero_padded() {
        assert_eq!(
            default_snapshot_name("tank", 2026, 3, 7, 9, 5),
            "tank@2026-03-07-0905"
        );
    }

    #[test]
    fn resilver_line() {
        assert_eq!(resilver_text(12.345, "", ""), "Resilvering: 12.35% done");
        assert_eq!(
            resilver_text(50.0, "1h", "200M/s"),
            "Resilvering: 50.00% done, 1h to go at 200M/s"
        );
    }
}
