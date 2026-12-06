//! Storage Pools page (port of `components/StoragePools.tsx`).
//!
//! Pool cards with usage, vdev/disk lists, scrub/resilver/rewrite/expansion
//! progress and all pool management modals (create, import, expand, replace,
//! features, auto-mount, settings, SMART).

mod automount;
mod create;
mod disks;
mod expand;
mod features;
mod helpers;
mod import;
mod replace;
mod settings;
mod smart;
mod spindown;

use automount::AutoMountModal;
use create::CreatePoolModal;
use expand::ExpandPoolModal;
use features::FeaturesModal;
use helpers::*;
use import::ImportPoolModal;
use replace::ReplaceDiskModal;
use settings::SettingsPopout;
use smart::SmartModal;

use crate::format::{fmt_num, to_fixed};
use crate::icons::Icon;
use crate::js::Jv;
use crate::notifications::{use_notifications, NotifType, Notifications};
use crate::state::{use_app, use_is_mobile, AppState};
use leptos::prelude::*;
use serde_json::Value;
use std::collections::HashMap;
use std::time::Duration;

#[derive(Clone)]
struct ConfirmState {
    title: String,
    message: String,
    on_confirm: Callback<()>,
}

/// All page-level state (the old component's `useState`/`useRef`s). Copy.
#[derive(Clone, Copy)]
struct Ctx {
    app: AppState,
    notif: Notifications,
    is_mobile: Signal<bool>,
    scrub_state: RwSignal<HashMap<String, ScrubState>>,
    scrub_progress: RwSignal<HashMap<String, ScrubProgress>>,
    expansion: RwSignal<HashMap<String, ExpansionProgress>>,
    active_rewrites: RwSignal<Vec<Value>>,
    expanded_pool: RwSignal<Option<String>>,
    pool_status: RwSignal<HashMap<String, String>>,
    status_loading: RwSignal<Option<String>>,
    pool_vdevs: RwSignal<HashMap<String, Vec<Value>>>,
    show_create: RwSignal<bool>,
    show_import: RwSignal<bool>,
    expand_target: RwSignal<Option<String>>,
    replace_target: RwSignal<Option<(String, Option<String>)>>,
    smart_target: RwSignal<Option<String>>,
    settings_open_for: RwSignal<Option<String>>,
    features_open_for: RwSignal<Option<String>>,
    automount_open_for: RwSignal<Option<String>>,
    confirm: RwSignal<Option<ConfirmState>>,
    poll_timers: StoredValue<HashMap<String, IntervalHandle>>,
    post_op_poll: StoredValue<Option<IntervalHandle>>,
    status_poll: StoredValue<Option<IntervalHandle>>,
    resilver_available: Signal<bool>,
}

impl Ctx {
    fn toast(&self, msg: impl Into<String>, ok: bool) {
        let (kind, title) = if ok {
            (NotifType::Success, "Success")
        } else {
            (NotifType::Error, "Error")
        };
        self.notif.notify(kind, title, msg);
    }

    fn set_scrub_state(&self, pool: &str, s: ScrubState) {
        self.scrub_state.update(|m| {
            m.insert(pool.to_string(), s);
        });
    }

    fn set_scrub_progress(&self, pool: &str, p: ScrubProgress) {
        self.scrub_progress.update(|m| {
            m.insert(pool.to_string(), p);
        });
    }

    /// Poll `onRefresh` every 2 s for 30 s after a pool-modifying operation.
    fn start_post_op_poll(&self) {
        let me = *self;
        if let Some(Some(h)) = me.post_op_poll.try_get_value() {
            h.clear();
        }
        let elapsed = StoredValue::new(0u32);
        if let Ok(h) = set_interval_with_handle(
            move || {
                elapsed.update_value(|e| *e += 2000);
                me.app.refresh();
                if elapsed.get_value() >= 30000 {
                    if let Some(Some(h)) = me.post_op_poll.try_get_value() {
                        h.clear();
                    }
                    me.post_op_poll.set_value(None);
                }
            },
            Duration::from_millis(2000),
        ) {
            me.post_op_poll.set_value(Some(h));
        }
    }

    /// Invalidate and re-fetch the vdevs of one pool.
    fn refresh_pool_vdevs(&self, pool: &str) {
        let me = *self;
        let pool = pool.to_string();
        me.pool_vdevs.update(|m| {
            m.remove(&pool);
        });
        leptos::task::spawn_local(async move {
            if let Ok(res) = crate::api::get_pool_vdevs(&pool).await {
                me.pool_vdevs.update(|m| {
                    m.insert(pool, res.arr("vdevs"));
                });
            }
        });
    }

    fn start_scrub_polling(&self, pool: &str) {
        let me = *self;
        if me.poll_timers.with_value(|t| t.contains_key(pool)) {
            return;
        }
        let name = pool.to_string();
        let stop = move |name: &str| {
            let h = me
                .poll_timers
                .try_update_value(|t| t.remove(name))
                .flatten();
            if let Some(h) = h {
                h.clear();
            }
        };
        let n2 = name.clone();
        let h = set_interval_with_handle(
            move || {
                let name = n2.clone();
                leptos::task::spawn_local(async move {
                    match crate::api::get_scrub_status(&name).await {
                        Ok(res) => {
                            me.set_scrub_progress(&name, ScrubProgress::from_status(&res));
                            let exp = res.g("expansion");
                            if crate::js::js_truthy(exp) {
                                me.expansion.update(|m| {
                                    m.insert(name.clone(), ExpansionProgress::from_value(exp));
                                });
                            }
                            if !res.t("in_progress") && !exp.t("in_progress") {
                                // Only the first tick that sees completion acts.
                                if me.poll_timers.try_with_value(|t| t.contains_key(&name))
                                    != Some(true)
                                {
                                    return;
                                }
                                stop(&name);
                                me.set_scrub_state(&name, ScrubState::Success);
                                set_timeout(
                                    move || me.set_scrub_state(&name, ScrubState::Idle),
                                    Duration::from_millis(4000),
                                );
                            }
                        }
                        Err(_) => stop(&name),
                    }
                });
            },
            Duration::from_millis(1000),
        );
        if let Ok(h) = h {
            me.poll_timers.update_value(|t| {
                t.insert(name, h);
            });
        }
    }

    fn handle_scrub(&self, pool: String) {
        let me = *self;
        let p = pool.clone();
        me.confirm.set(Some(ConfirmState {
            title: "Start ZFS Scrub".into(),
            message: format!("Are you sure you want to start a ZFS scrub on pool \"{pool}\"? A scrub validates the integrity of all data by reading every block and comparing its checksum. This can consume significant disk bandwidth and temporarily impact system performance."),
            on_confirm: Callback::new(move |_| {
                let p = p.clone();
                me.set_scrub_state(&p, ScrubState::Running);
                me.set_scrub_progress(&p, ScrubProgress::starting(false));
                leptos::task::spawn_local(async move {
                    match crate::api::start_scrub(&p).await {
                        Ok(_) => {
                            me.toast(format!("Scrub started on {p}"), true);
                            me.start_scrub_polling(&p);
                        }
                        Err(e) => {
                            me.set_scrub_state(&p, ScrubState::Error);
                            me.toast(if e.is_empty() { "Scrub failed".into() } else { e }, false);
                            set_timeout(move || me.set_scrub_state(&p, ScrubState::Idle), Duration::from_millis(3000));
                        }
                    }
                });
            }),
        }));
    }

    fn handle_resilver(&self, pool: String) {
        let me = *self;
        let p = pool.clone();
        me.confirm.set(Some(ConfirmState {
            title: "Start ZFS Resilver".into(),
            message: format!("Force an immediate resilver on pool \"{pool}\"? This runs zpool resilver and re-synchronizes all mirrored or parity data. It may impact I/O performance while running."),
            on_confirm: Callback::new(move |_| {
                let p = p.clone();
                leptos::task::spawn_local(async move {
                    match crate::api::resilver_pool(&p).await {
                        Ok(_) => {
                            me.toast(format!("Resilver started on {p}"), true);
                            me.set_scrub_state(&p, ScrubState::Running);
                            me.start_scrub_polling(&p);
                        }
                        Err(e) => me.toast(if e.is_empty() { "Rewrite failed".into() } else { e }, false),
                    }
                });
            }),
        }));
    }

    fn handle_activate_spare(&self, pool: String, failed: String, spare: String) {
        let me = *self;
        leptos::task::spawn_local(async move {
            let new_disk = if spare.starts_with("/dev/") {
                spare.clone()
            } else {
                format!("/dev/{spare}")
            };
            match crate::api::replace_disk(&pool, &failed, &new_disk, false).await {
                Ok(_) => {
                    me.toast(
                        format!("Spare {spare} activated — replacing {failed}"),
                        true,
                    );
                    me.app.refresh();
                }
                Err(e) => me.toast(
                    if e.is_empty() {
                        "Failed to activate spare".into()
                    } else {
                        e
                    },
                    false,
                ),
            }
        });
    }

    fn handle_remove_device(&self, pool: String, device: String, label: &str) {
        let me = *self;
        let (p, d) = (pool.clone(), device.clone());
        me.confirm.set(Some(ConfirmState {
            title: format!("Remove {label}"),
            message: format!(
                "Remove \"{device}\" from pool \"{pool}\"? The pool will continue without it."
            ),
            on_confirm: Callback::new(move |_| {
                let (p, d) = (p.clone(), d.clone());
                leptos::task::spawn_local(async move {
                    match crate::api::remove_device(&p, &d).await {
                        Ok(_) => {
                            me.toast(format!("{d} removed from {p}"), true);
                            me.refresh_pool_vdevs(&p);
                            me.app.refresh();
                        }
                        Err(e) => me.toast(
                            if e.is_empty() {
                                "Remove failed".into()
                            } else {
                                e
                            },
                            false,
                        ),
                    }
                });
            }),
        }));
    }

    fn clear_status_poll(&self) {
        if let Some(Some(h)) = self.status_poll.try_get_value() {
            h.clear();
        }
        self.status_poll.try_set_value(None);
    }

    fn handle_toggle_status(&self, pool: String) {
        let me = *self;
        if me.expanded_pool.get_untracked().as_deref() == Some(pool.as_str()) {
            me.expanded_pool.set(None);
            me.clear_status_poll();
            return;
        }
        me.expanded_pool.set(Some(pool.clone()));
        me.status_loading.set(Some(pool.clone()));
        let fetch = move |pool: String| async move {
            let text = match crate::api::get_pool_status(&pool).await {
                Ok(res) => crate::js::js_string(res.g("status")),
                Err(e) => format!("Error: {e}"),
            };
            me.pool_status.update(|m| {
                m.insert(pool, text);
            });
            me.status_loading.set(None);
        };
        leptos::task::spawn_local(async move {
            fetch(pool.clone()).await;
            me.clear_status_poll();
            if let Ok(h) = set_interval_with_handle(
                move || leptos::task::spawn_local(fetch(pool.clone())),
                Duration::from_millis(1000),
            ) {
                me.status_poll.try_set_value(Some(h));
            }
        });
    }

    fn vdevs_of(&self, pool: &str) -> Vec<Value> {
        self.pool_vdevs
            .with(|m| m.get(pool).cloned())
            .unwrap_or_default()
    }
}

#[component]
pub fn StoragePools() -> impl IntoView {
    let app = use_app();
    let notif = use_notifications();
    let is_mobile = use_is_mobile();
    let ctx = Ctx {
        app,
        notif,
        is_mobile,
        scrub_state: RwSignal::new(HashMap::new()),
        scrub_progress: RwSignal::new(HashMap::new()),
        expansion: RwSignal::new(HashMap::new()),
        active_rewrites: RwSignal::new(vec![]),
        expanded_pool: RwSignal::new(None),
        pool_status: RwSignal::new(HashMap::new()),
        status_loading: RwSignal::new(None),
        pool_vdevs: RwSignal::new(HashMap::new()),
        show_create: RwSignal::new(false),
        show_import: RwSignal::new(false),
        expand_target: RwSignal::new(None),
        replace_target: RwSignal::new(None),
        smart_target: RwSignal::new(None),
        settings_open_for: RwSignal::new(None),
        features_open_for: RwSignal::new(None),
        automount_open_for: RwSignal::new(None),
        confirm: RwSignal::new(None),
        poll_timers: StoredValue::new(HashMap::new()),
        post_op_poll: StoredValue::new(None),
        status_poll: StoredValue::new(None),
        resilver_available: Signal::derive(move || zfs_at_least_2_1(app.zfs_version().as_deref())),
    };

    // Auto-refresh vdevs every 2 s; restart only when the pool list changes.
    let pool_names = Memo::new(move |_| {
        app.pools
            .with(|ps| ps.iter().map(|p| p.name.clone()).collect::<Vec<_>>())
    });
    let vdev_poll = StoredValue::new(None::<IntervalHandle>);
    Effect::new(move |_| {
        let names = pool_names.get();
        if let Some(h) = vdev_poll.get_value() {
            h.clear();
            vdev_poll.set_value(None);
        }
        if names.is_empty() {
            return;
        }
        let fetch = move |names: Vec<String>| {
            for n in names {
                leptos::task::spawn_local(async move {
                    if let Ok(res) = crate::api::get_pool_vdevs(&n).await {
                        ctx.pool_vdevs.update(|m| {
                            m.insert(n, res.arr("vdevs"));
                        });
                    }
                });
            }
        };
        fetch(names.clone());
        if let Ok(h) =
            set_interval_with_handle(move || fetch(names.clone()), Duration::from_millis(2000))
        {
            vdev_poll.set_value(Some(h));
        }
    });

    // Initial scrub / expansion status for every pool (re-run when pools change).
    Effect::new(move |_| {
        for pool in app.pools.get() {
            let name = pool.name.clone();
            leptos::task::spawn_local(async move {
                let Ok(res) = crate::api::get_scrub_status(&name).await else {
                    return;
                };
                if res.t("in_progress") {
                    ctx.set_scrub_state(&name, ScrubState::Running);
                    ctx.set_scrub_progress(&name, ScrubProgress::from_status(&res));
                    ctx.start_scrub_polling(&name);
                }
                let exp = res.g("expansion");
                if exp.t("in_progress") {
                    ctx.expansion.update(|m| {
                        m.insert(name.clone(), ExpansionProgress::from_value(exp));
                    });
                    ctx.start_scrub_polling(&name);
                }
            });
        }
    });

    // Poll active rewrites every second.
    let poll_rewrites = move || {
        leptos::task::spawn_local(async move {
            if let Ok(res) = crate::api::get_active_rewrites().await {
                ctx.active_rewrites.set(res.arr("active"));
            }
        })
    };
    poll_rewrites();
    let rewrite_poll = set_interval_with_handle(poll_rewrites, Duration::from_millis(1000)).ok();

    on_cleanup(move || {
        if let Some(h) = rewrite_poll {
            h.clear();
        }
        if let Some(Some(h)) = vdev_poll.try_get_value() {
            h.clear();
        }
        if let Some(Some(h)) = ctx.post_op_poll.try_get_value() {
            h.clear();
        }
        if let Some(Some(h)) = ctx.status_poll.try_get_value() {
            h.clear();
        }
        if let Some(t) = ctx.poll_timers.try_get_value() {
            for h in t.values() {
                h.clear();
            }
        }
    });

    let anim_enabled = crate::dom::ls_get("page_animations").as_deref() != Some("false");

    view! {
        <div style="padding-bottom: 48px;">
            <Modals ctx=ctx />

            <div style="display: flex; align-items: center; justify-content: space-between; margin-bottom: 24px; flex-wrap: wrap; gap: 10px;">
                <div style="display: flex; align-items: center; gap: 12px; min-width: 0px;">
                    <span style="font-size: 11px; color: var(--text-muted); font-family: var(--font-ui); text-transform: uppercase; letter-spacing: 0.06em; white-space: nowrap;">
                        {move || { let n = app.pools.with(|p| p.len()); format!("{n} pool{}", plural_s(n)) }}
                    </span>
                    {move || app.zfs_version().map(|v| view! {
                        <span class="badge" style="overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 160px;">
                            {v.replacen("zfs-", "", 1)}
                        </span>
                    })}
                </div>
                <div style="display: flex; gap: 8px; flex-shrink: 0; flex-wrap: wrap;">
                    <button class="btn btn-secondary" on:click=move |_| app.refresh() style="display: flex; align-items: center; gap: 6px;">
                        <Icon name="RefreshCw" size=13.0 />" Refresh"
                    </button>
                    <button class="btn btn-secondary" on:click=move |_| ctx.show_import.set(true) style="display: flex; align-items: center; gap: 6px;">
                        <Icon name="Download" size=13.0 />" Import"
                    </button>
                    <button class="btn btn-primary" on:click=move |_| ctx.show_create.set(true) style="display: flex; align-items: center; gap: 6px; white-space: nowrap;">
                        <Icon name="Plus" size=13.0 />" Create Pool"
                    </button>
                </div>
            </div>

            <div style="display: flex; flex-direction: column; gap: 16px;">
                <For
                    each=move || pool_names.get().into_iter().enumerate()
                    key=|(_, n)| n.clone()
                    children=move |(i, name)| view! { <PoolCard ctx=ctx name=name index=i anim=anim_enabled /> }
                />
                {move || app.pools.with(|p| p.is_empty()).then(|| view! {
                    <div style="background: var(--bg-surface); border: 1px solid var(--border); border-radius: var(--radius-lg); padding: 80px 40px; text-align: center;">
                        <Icon name="Database" size=48.0 stroke_width=1.0 style="color: var(--text-muted); opacity: 0.3; margin: 0 auto 16px; display: block;" />
                        <h3 style="font-family: var(--font-ui); font-size: 18px; font-weight: 700; color: var(--text-primary); margin-bottom: 6px;">"No Pools Detected"</h3>
                        <p style="font-size: 13px; color: var(--text-muted); font-family: var(--font-ui);">"Create or import a ZFS pool to get started."</p>
                    </div>
                })}
            </div>

            {move || ctx.confirm.get().map(|c| view! {
                <div style="position: fixed; inset: 0px; background: rgba(0,0,0,0.8); display: flex; align-items: center; justify-content: center; z-index: 1100; backdrop-filter: blur(4px); animation: fadeIn 0.2s ease-out;">
                    <div style="background: var(--bg-surface); padding: 24px; border-radius: var(--radius-lg); border: 1px solid var(--border); max-width: 400px; width: 100%; box-shadow: 0 20px 50px rgba(0,0,0,0.6);">
                        <div style="display: flex; align-items: center; gap: 12px; margin-bottom: 16px;">
                            <div style="width: 40px; height: 40px; border-radius: 50%; background: rgba(239, 68, 68, 0.1); border: 1px solid rgba(239, 68, 68, 0.2); display: flex; align-items: center; justify-content: center; color: var(--danger);">
                                <Icon name="AlertTriangle" size=20.0 />
                            </div>
                            <h4 style="margin: 0px; font-size: 16px; font-weight: 700; color: var(--text-primary);">{c.title.clone()}</h4>
                        </div>
                        <p style="color: var(--text-muted); font-size: 13px; line-height: 1.5; margin: 0 0 20px 0;">{c.message.clone()}</p>
                        <div style="display: flex; justify-content: flex-end; gap: 12px;">
                            <button class="btn btn-secondary" on:click=move |_| ctx.confirm.set(None) style="padding: 8px 16px; font-size: 13px;">"Cancel"</button>
                            <button class="btn btn-primary" on:click=move |_| { c.on_confirm.run(()); ctx.confirm.set(None); }
                                style="padding: 8px 16px; font-size: 13px; background: var(--danger); border-color: var(--danger);">"Confirm"</button>
                        </div>
                    </div>
                </div>
            })}
        </div>
    }
}

/// All modal / popout instances of the page.
#[component]
fn Modals(ctx: Ctx) -> impl IntoView {
    let app = ctx.app;
    view! {
        {move || ctx.show_create.get().then(|| view! {
            <CreatePoolModal
                on_close=move |_| ctx.show_create.set(false)
                on_success=move |name: String| { ctx.show_create.set(false); ctx.toast(format!("Pool \"{name}\" created"), true); app.refresh(); }
            />
        })}
        {move || ctx.show_import.get().then(|| view! {
            <ImportPoolModal
                on_close=move |_| ctx.show_import.set(false)
                on_success=move |_| { ctx.toast("Pool imported", true); ctx.show_import.set(false); app.refresh(); }
            />
        })}
        {move || ctx.expand_target.get().map(|t| {
            let t2 = t.clone();
            view! {
                <ExpandPoolModal
                    pool_name=t.clone()
                    pool_vdevs=ctx.pool_vdevs.with_untracked(|m| m.get(&t).cloned()).unwrap_or_default()
                    zfs_version=app.system_stats.with_untracked(|s| s.as_ref().and_then(|s| s.os("zfs_version")))
                    on_close=move |_| ctx.expand_target.set(None)
                    on_success=move |_| {
                        ctx.toast(format!("Disk added to pool \"{t2}\""), true);
                        ctx.refresh_pool_vdevs(&t2);
                        ctx.expand_target.set(None);
                        app.refresh();
                        ctx.start_post_op_poll();
                    }
                />
            }
        })}
        {move || ctx.features_open_for.get().map(|p| view! {
            <FeaturesModal pool_name=p on_close=move |_| ctx.features_open_for.set(None) />
        })}
        {move || ctx.replace_target.get().map(|(pool, pre)| {
            let p1 = pool.clone();
            let p2 = pool.clone();
            view! {
                <ReplaceDiskModal
                    pool_name=pool
                    pool_disks=Signal::derive(move || data_disks(&ctx.vdevs_of(&p1)))
                    preselected_disk=pre
                    on_close=move |_| ctx.replace_target.set(None)
                    on_success=move |_| {
                        let p = p2.clone();
                        ctx.toast("Disk replacement started", true);
                        ctx.refresh_pool_vdevs(&p);
                        ctx.set_scrub_state(&p, ScrubState::Running);
                        ctx.set_scrub_progress(&p, ScrubProgress::starting(true));
                        ctx.replace_target.set(None);
                        app.refresh();
                        ctx.start_post_op_poll();
                        ctx.start_scrub_polling(&p);
                    }
                />
            }
        })}
        {move || ctx.smart_target.get().map(|d| view! {
            <SmartModal device=d on_close=move |_| ctx.smart_target.set(None) />
        })}
        {move || ctx.automount_open_for.get().map(|p| view! {
            <AutoMountModal pool_name=p on_close=move |_| ctx.automount_open_for.set(None) on_success=move |_| ctx.automount_open_for.set(None) />
        })}
        {move || ctx.settings_open_for.get().map(|p| {
            let p2 = p.clone();
            view! {
                <SettingsPopout pool_name=p on_close=move |_| ctx.settings_open_for.set(None)
                    on_saved=move |_| { ctx.toast(format!("Settings saved for {p2}"), true); app.refresh(); } />
            }
        })}
    }
}

const SECTION: &str = "padding: 16px 24px; border-bottom: 1px solid var(--border);";
const SECTION_LBL: &str = "font-size: 10px; color: var(--text-muted); text-transform: uppercase; letter-spacing: 0.07em; margin-bottom: 10px;";
const DISK_GRID: &str =
    "display: grid; grid-template-columns: repeat(auto-fill, minmax(200px, 1fr)); gap: 6px;";
const ROW_NAME: &str = "font-family: var(--font-mono); font-size: 12px; color: var(--text-primary); font-weight: 700; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;";
const BAR_TRACK: &str =
    "height: 4px; background: rgba(255,255,255,0.06); border-radius: 9999px; overflow: hidden;";
const SPIN_LBL: &str = "font-family: var(--font-ui); display: flex; align-items: center; gap: 6px;";

fn state_label_style(color: &str) -> String {
    format!("font-size: 9px; color: {color}; font-weight: 700; text-transform: uppercase; letter-spacing: 0.06em; margin-top: 1px;")
}

/// Data-disk row with hover actions (SMART / replace).
#[component]
fn DiskRow(
    disk: Value,
    #[prop(into)] on_replace: Callback<String>,
    #[prop(into)] on_smart: Callback<String>,
) -> impl IntoView {
    let hov = RwSignal::new(false);
    let (color, label) = disk_row_state(&disk);
    let path = disk.s("path");
    let (p1, p2) = (path.clone(), path.clone());
    let has_path = !path.is_empty();
    view! {
        <div on:mouseenter=move |_| hov.set(true) on:mouseleave=move |_| hov.set(false)
            style=move || format!("display: flex; align-items: center; gap: 10px; padding: 8px 12px; background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius); transition: border-color 0.12s; border-color: {};",
                if hov.get() { "rgba(255,255,255,0.12)" } else { "var(--border)" })>
            <Icon name="HardDrive" size=13.0 style=format!("color: {color}; flex-shrink: 0;") />
            <div style="flex: 1; min-width: 0px;">
                <div title=if has_path { path.clone() } else { "missing".into() }
                    style=format!("font-family: var(--font-mono); font-size: 12px; color: {}; font-weight: 700; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-style: {};",
                        if has_path { "var(--text-primary)" } else { "var(--text-muted)" }, if has_path { "normal" } else { "italic" })>
                    {if has_path { strip_dev(&path).to_string() } else { "(missing)".into() }}
                </div>
                <div style=state_label_style(color)>{label}</div>
            </div>
            <div style=move || format!("display: flex; gap: 4px; opacity: {}; transition: opacity 0.12s;", if hov.get() { 1 } else { 0 })>
                <button title="SMART Data" on:click=move |_| on_smart.run(p1.clone()) style=MINI_BTN><Icon name="Cpu" size=10.0 /></button>
                <button title="Replace Disk" on:click=move |_| on_replace.run(p2.clone()) style=MINI_BTN><Icon name="ArrowLeftRight" size=10.0 /></button>
            </div>
        </div>
    }
}

/// Spare / cache / log row: SMART, replace and remove buttons shown on hover.
#[component]
fn AuxRow(
    disk: Value,
    label: String,
    color: &'static str,
    border: &'static str,
    replace_title: &'static str,
    remove_title: String,
    remove_label: &'static str,
    pool: String,
    ctx: Ctx,
) -> impl IntoView {
    let hov = RwSignal::new(false);
    let path = disk.s("path");
    let has_path = !path.is_empty();
    let short = strip_dev(&path).to_string();
    let (p1, p2, p3) = (path.clone(), path.clone(), path.clone());
    let pool2 = pool.clone();
    let is_spare = remove_label == "Hot Spare";
    view! {
        <div on:mouseenter=move |_| hov.set(true) on:mouseleave=move |_| hov.set(false)
            style=format!("display: flex; align-items: center; gap: 10px; padding: 8px 12px; background: var(--bg-elevated); border: 1px solid {border}; border-radius: var(--radius);")>
            <Icon name="HardDrive" size=13.0 style=format!("color: {color}; flex-shrink: 0;") />
            <div style="flex: 1; min-width: 0px;">
                <div style=ROW_NAME>{if is_spare && short.is_empty() { "(missing)".to_string() } else { short }}</div>
                <div style=state_label_style(color)>{label}</div>
            </div>
            <div style=move || format!("display: flex; gap: 4px; opacity: {}; transition: opacity 0.12s;", if hov.get() { 1 } else { 0 })>
                <button title="SMART Data" on:click=move |_| ctx.smart_target.set(Some(p1.clone())) style=MINI_BTN><Icon name="Cpu" size=10.0 /></button>
                <button title=replace_title on:click=move |_| ctx.replace_target.set(Some((pool.clone(), Some(p2.clone())))) style=MINI_BTN>
                    <Icon name="ArrowLeftRight" size=10.0 />
                </button>
                <button title=remove_title on:click=move |_| ctx.handle_remove_device(pool2.clone(), p3.clone(), remove_label)
                    disabled=is_spare && !has_path
                    style=if is_spare && !has_path { format!("{MINI_BTN} cursor: not-allowed; opacity: 0.4;") } else { MINI_BTN.to_string() }>
                    <Icon name="Trash2" size=10.0 />
                </button>
            </div>
        </div>
    }
}

/// Keyed list items: index + serialized value, so unchanged rows keep their DOM.
fn keyed(list: Vec<Value>) -> Vec<(String, Value)> {
    list.into_iter()
        .enumerate()
        .map(|(i, v)| (format!("{i}:{v}"), v))
        .collect()
}

#[component]
fn PoolCard(ctx: Ctx, name: String, index: usize, anim: bool) -> impl IntoView {
    let app = ctx.app;
    let is_mobile = ctx.is_mobile;
    let nm = StoredValue::new(name.clone());
    let pool = Memo::new(move |_| {
        nm.with_value(|n| {
            app.pools
                .with(|ps| ps.iter().find(|p| p.name == *n).cloned())
        })
        .unwrap_or_default()
    });
    let vdevs = Memo::new(move |_| nm.with_value(|n| ctx.vdevs_of(n)));
    let state = Memo::new(move |_| {
        nm.with_value(|n| ctx.scrub_state.with(|m| m.get(n).copied()))
            .unwrap_or_default()
    });
    let progress =
        Memo::new(move |_| nm.with_value(|n| ctx.scrub_progress.with(|m| m.get(n).cloned())));
    let expansion =
        Memo::new(move |_| nm.with_value(|n| ctx.expansion.with(|m| m.get(n).cloned())));
    let rewrites = Memo::new(move |_| {
        nm.with_value(|n| {
            ctx.active_rewrites.with(|r| {
                r.iter()
                    .filter(|x| x.s("pool") == *n)
                    .cloned()
                    .collect::<Vec<_>>()
            })
        })
    });
    let raid_type = Memo::new(move |_| vdevs.with(|v| pool_raid_type(v)));
    let disks = Memo::new(move |_| vdevs.with(|v| data_disks(v)));
    let spare_disks = Memo::new(move |_| vdevs.with(|v| disks_of_type(v, "spare")));
    let cache_disks = Memo::new(move |_| vdevs.with(|v| disks_of_type(v, "cache")));
    let log_disks = Memo::new(move |_| vdevs.with(|v| disks_of_type(v, "log")));
    let is_expanded = Memo::new(move |_| {
        nm.with_value(|n| ctx.expanded_pool.with(|e| e.as_deref() == Some(n.as_str())))
    });
    let settings_open = Memo::new(move |_| {
        nm.with_value(|n| {
            ctx.settings_open_for
                .with(|e| e.as_deref() == Some(n.as_str()))
        })
    });
    let is_online = move || pool.with(|p| p.health == "ONLINE");

    // Hot-spare activation banner data: (failed disk, available spare).
    let spare_banner = Memo::new(move |_| {
        let avail: Vec<Value> = spare_disks.with(|s| {
            s.iter()
                .filter(|d| d.s("state") == "AVAIL")
                .cloned()
                .collect()
        });
        let failed: Vec<Value> = disks.with(|d| {
            d.iter()
                .filter(|x| is_failed_state(&x.s("state")))
                .cloned()
                .collect()
        });
        (!avail.is_empty() && !failed.is_empty()).then(|| (failed[0].s("path"), avail[0].s("path")))
    });

    let card_class = if anim { "fx-slide-down" } else { "" };
    let delay = (index.min(20) * 30) as f64;
    let name_for = move || nm.get_value();

    let action_btn_style = |color: Option<&str>, border: Option<&str>| {
        let mut s = "display: flex; align-items: center; gap: 6px;".to_string();
        if let Some(c) = color {
            s.push_str(&format!(" color: {c};"));
        }
        if let Some(b) = border {
            s.push_str(&format!(" border-color: {b};"));
        }
        s
    };

    let on_replace_click = move || {
        let p = pool.get_untracked();
        if p.health == "DEGRADED" || p.health == "FAULTED" {
            let degraded: Vec<Value> = disks.with_untracked(|d| {
                d.iter()
                    .filter(|x| {
                        matches!(
                            x.s("state").as_str(),
                            "DEGRADED" | "FAULTED" | "UNAVAIL" | "REMOVED"
                        ) && x.t("path")
                    })
                    .cloned()
                    .collect()
            });
            if degraded.len() == 1 {
                ctx.replace_target
                    .set(Some((p.name.clone(), Some(degraded[0].s("path")))));
                return;
            }
        }
        ctx.replace_target.set(Some((p.name, None)));
    };

    let header = move || {
        view! {
            <div style=move || format!("padding: {}; border-bottom: 1px solid var(--border);", if is_mobile.get() { "14px 16px" } else { "20px 24px" })>
                <div style=move || {
                    let m = is_mobile.get();
                    format!("display: flex; align-items: {}; flex-direction: {}; justify-content: space-between; gap: {}px; margin-bottom: 16px;",
                        if m { "flex-start" } else { "center" }, if m { "column" } else { "row" }, if m { 12 } else { 0 })
                }>
                    <div style="display: flex; align-items: center; gap: 10px; min-width: 0px;">
                        <div style="width: 36px; height: 36px; background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius); display: flex; align-items: center; justify-content: center; flex-shrink: 0;">
                            <Icon name="Database" size=16.0 style="color: var(--accent);" />
                        </div>
                        <div>
                            <div style="font-family: var(--font-mono); font-size: 16px; font-weight: 700; color: var(--text-primary); letter-spacing: -0.01em;">{name_for()}</div>
                            <div style="display: flex; align-items: center; gap: 6px; margin-top: 4px;">
                                {move || {
                                    let p = pool.get();
                                    let cls = if p.health == "ONLINE" { "badge badge-success" } else if p.health == "DEGRADED" { "badge badge-warning" } else { "badge badge-danger" };
                                    let rt = raid_type.get();
                                    let rc = raid_color(&rt);
                                    view! {
                                        <span class=cls>{p.health.clone()}</span>
                                        {(rt != "—").then(|| view! {
                                            <span class="badge" style=format!("color: {rc}; border-color: {rc}44; background: {rc}18;")>{rt.clone()}</span>
                                        })}
                                        {(!p.dedup.is_empty() && p.dedup != "1.00x").then(|| view! { <span class="badge">"DEDUP "{p.dedup.clone()}</span> })}
                                    }
                                }}
                            </div>
                        </div>
                    </div>

                    <div class="pool-actions" style=move || format!("display: flex; gap: 6px; flex-shrink: 0; flex-wrap: {};", if is_mobile.get() { "wrap" } else { "nowrap" })>
                        <button class="btn btn-secondary pool-action-btn" on:click=move |_| ctx.handle_scrub(name_for())
                            disabled=move || state.get() == ScrubState::Running title="Scrub pool"
                            style=move || {
                                let (c, b) = match state.get() {
                                    ScrubState::Running => ("var(--warning)", Some("rgba(245,158,11,0.3)")),
                                    ScrubState::Success => ("var(--success)", Some("rgba(34,197,94,0.3)")),
                                    ScrubState::Error => ("var(--danger)", None),
                                    ScrubState::Idle => ("var(--text-secondary)", None),
                                };
                                action_btn_style(Some(c), b)
                            }>
                            {move || {
                                let (icon, spin) = match state.get() {
                                    ScrubState::Running => ("Loader2", true),
                                    ScrubState::Success => ("CheckCircle", false),
                                    ScrubState::Error => ("XCircle", false),
                                    ScrubState::Idle => ("Activity", false),
                                };
                                view! { <Icon name=icon size=13.0 style=if spin { SPIN } else { "" } /> }
                            }}
                            {move || {
                                let m = is_mobile.get();
                                match state.get() {
                                    ScrubState::Running => if m { "Scrub…" } else { "Scrubbing…" },
                                    ScrubState::Success => "Done",
                                    ScrubState::Error => if m { "Err" } else { "Failed" },
                                    ScrubState::Idle => "Scrub",
                                }
                            }}
                        </button>
                        <button class="btn btn-secondary pool-action-btn" on:click=move |_| on_replace_click() title="Replace disk" style="display: flex; align-items: center; gap: 6px;">
                            <Icon name="ArrowLeftRight" size=13.0 />" "{move || (!is_mobile.get()).then_some("Replace")}
                        </button>
                        <button class="btn btn-secondary pool-action-btn" on:click=move |_| ctx.automount_open_for.set(Some(name_for())) title="Auto-mount / import config" style="display: flex; align-items: center; gap: 6px;">
                            <Icon name="Download" size=13.0 />" "{move || (!is_mobile.get()).then_some("Mount")}
                        </button>
                        <button class="btn btn-secondary pool-action-btn" on:click=move |_| ctx.features_open_for.set(Some(name_for())) title="Pool Features" style="display: flex; align-items: center; gap: 6px;">
                            <Icon name="Layers" size=13.0 />" "{move || (!is_mobile.get()).then_some("Features")}
                        </button>
                        <button class="btn btn-secondary pool-action-btn" on:click=move |_| ctx.handle_toggle_status(name_for())
                            title=move || if is_expanded.get() { "Hide status" } else { "Show pool status" }
                            style=move || if is_expanded.get() { action_btn_style(Some("var(--accent)"), Some("var(--accent-mid)")) } else { action_btn_style(None, None) }>
                            <Icon name="Info" size=13.0 />
                            {move || (!is_mobile.get()).then(|| if is_expanded.get() { "Hide" } else { "Status" })}
                        </button>
                        <button class="btn btn-secondary pool-action-btn"
                            on:click=move |_| ctx.settings_open_for.set(if settings_open.get_untracked() { None } else { Some(name_for()) })
                            title="Pool Settings"
                            style=move || if settings_open.get() { action_btn_style(Some("var(--accent)"), Some("var(--accent-mid)")) } else { action_btn_style(None, None) }>
                            <Icon name="Settings" size=13.0 />
                        </button>
                    </div>
                </div>

                {move || {
                    let p = pool.get();
                    let cap_color = if p.cap > 90.0 { "var(--danger)" } else if p.cap > 80.0 { "var(--warning)" } else { "var(--accent)" };
                    view! {
                        <div>
                            <div style="display: flex; justify-content: space-between; margin-bottom: 6px;">
                                <span style="font-family: var(--font-ui); font-size: 11px; color: var(--text-muted);">"Usage"</span>
                                <span style=format!("font-family: var(--font-mono); font-size: 11px; color: {cap_color}; font-weight: 700;")>{fmt_num(p.cap)}"%"</span>
                            </div>
                            <div class="progress-track" style="height: 6px;">
                                <div class="progress-fill" style=format!("width: {}%; background: {cap_color};", fmt_num(p.cap.min(100.0))) />
                            </div>
                            <div style="display: flex; justify-content: space-between; margin-top: 5px;">
                                <span style="font-family: var(--font-mono); font-size: 11px; color: var(--text-muted);">{p.alloc.clone()}" used"</span>
                                <span style="font-family: var(--font-mono); font-size: 11px; color: var(--text-muted);">{p.free.clone()}" / "{p.size.clone()}</span>
                            </div>
                        </div>
                    }
                }}
            </div>
        }
    };

    let stats_row = move || {
        view! {
            <div style="display: flex; flex-wrap: wrap; gap: 0px; padding: 0px; border-bottom: 1px solid var(--border);">
                {move || {
                    let p = pool.get();
                    let rt = raid_type.get();
                    let rc = raid_color(&rt);
                    let n = disks.with(|d| d.len());
                    let m = is_mobile.get();
                    let items = [
                        ("Fragmentation", format!("{}%", fmt_num(p.frag)), if p.frag > 20.0 { "var(--warning)" } else { "var(--text-primary)" }),
                        ("Dedup Ratio", if p.dedup.is_empty() { "1.00x".into() } else { p.dedup.clone() }, "var(--text-primary)"),
                        ("Disks", if n > 0 { n.to_string() } else { "—".into() }, "var(--text-primary)"),
                        ("RAID Type", rt.clone(), rc),
                    ];
                    items.into_iter().map(|(label, value, color)| view! {
                        <div style=format!("padding: {}; border-right: 1px solid var(--border); flex: 1 1 auto; min-width: {}; box-sizing: border-box;",
                            if m { "10px 14px" } else { "14px 20px" }, if m { "50%" } else { "120px" })>
                            <div style="font-size: 10px; color: var(--text-muted); text-transform: uppercase; letter-spacing: 0.07em; font-family: var(--font-ui); margin-bottom: 4px; display: flex; align-items: center; gap: 4px;">
                                {label}
                                {(label == "Fragmentation").then(|| view! {
                                    <span style="position: relative; display: inline-flex; align-items: center;" class="frag-info-wrap">
                                        <Icon name="Info" size=10.0 style="color: var(--text-muted); cursor: help; flex-shrink: 0;" />
                                        <span class="frag-tooltip">
                                            "Fragmentation measures how scattered free space is within the pool's metadata. High fragmentation (>20%) can reduce write performance and increase memory usage. It does not affect data integrity. Running a scrub or having contiguous free space reduces it over time."
                                        </span>
                                    </span>
                                })}
                            </div>
                            <div style=format!("font-family: var(--font-mono); font-size: 13px; font-weight: 600; color: {color};")>{value}</div>
                        </div>
                    }).collect_view()
                }}

                {move || {
                    let pr = progress.get()?;
                    if state.get() != ScrubState::Running {
                        return None;
                    }
                    Some(if pr.is_resilver {
                        let tail = format!("{}{}",
                            if pr.time_remaining.is_empty() { String::new() } else { format!(", {} to go", pr.time_remaining) },
                            if pr.scan_speed.is_empty() { String::new() } else { format!(" at {}", pr.scan_speed) });
                        view! {
                            <div style="flex: 1; min-width: 200px; padding: 10px 20px; background: rgba(20,184,166,0.04); display: flex; flex-direction: column; justify-content: center;">
                                <div style="display: flex; justify-content: space-between; margin-bottom: 6px;">
                                    <span style=format!("font-size: 11px; color: var(--success); {SPIN_LBL}")>
                                        <Icon name="Loader2" size=11.0 style=SPIN />" Resilvering"
                                    </span>
                                    <span style="font-size: 11px; color: var(--success); font-weight: 700; font-family: var(--font-mono);">{to_fixed(pr.progress, 2)}"%"</span>
                                </div>
                                <div style=BAR_TRACK>
                                    <div style=format!("height: 100%; width: {}%; background: var(--success); border-radius: 9999px; transition: width 0.5s;", fmt_num(pr.progress)) />
                                </div>
                                <div style="font-size: 10px; color: var(--text-muted); font-family: var(--font-mono); margin-top: 4px;">
                                    {format!("Resilvering: {}% done{tail}", to_fixed(pr.progress, 2))}
                                </div>
                            </div>
                        }.into_any()
                    } else {
                        view! {
                            <div style="flex: 1; min-width: 200px; padding: 10px 20px; background: rgba(245,158,11,0.04); display: flex; flex-direction: column; justify-content: center;">
                                <div style="display: flex; justify-content: space-between; margin-bottom: 6px;">
                                    <span style=format!("font-size: 11px; color: var(--warning); {SPIN_LBL}")>
                                        <Icon name="Loader2" size=11.0 style=SPIN />" Scrubbing"
                                    </span>
                                    <div style="display: flex; gap: 12px; font-size: 11px; font-family: var(--font-mono);">
                                        {(!pr.time_remaining.is_empty()).then(|| view! { <span style="color: var(--text-muted);">{pr.time_remaining.clone()}" rem"</span> })}
                                        <span style="color: var(--warning); font-weight: 700;">{to_fixed(pr.progress, 1)}"%"</span>
                                    </div>
                                </div>
                                <div style=BAR_TRACK>
                                    <div style=format!("height: 100%; width: {}%; background: var(--warning); border-radius: 9999px; transition: width 0.5s;", fmt_num(pr.progress)) />
                                </div>
                            </div>
                        }.into_any()
                    })
                }}

                {move || rewrites.get().into_iter().map(|r| {
                    let (pct, label) = compute_rewrite(&r);
                    view! {
                        <div style="flex: 1; min-width: 200px; padding: 10px 20px; background: rgba(56,189,248,0.04); border-left: 1px solid var(--border); display: flex; flex-direction: column; justify-content: center;">
                            <div style="display: flex; justify-content: space-between; margin-bottom: 6px;">
                                <span style=format!("font-size: 11px; color: var(--info); {SPIN_LBL}")>
                                    <Icon name="Loader2" size=11.0 style=SPIN />" Rewriting"
                                </span>
                                <span style="font-size: 11px; color: var(--info); font-weight: 700; font-family: var(--font-mono);">{to_fixed(pct, 2)}"%"</span>
                            </div>
                            <div style=BAR_TRACK>
                                <div style=format!("height: 100%; width: {}%; background: var(--info); border-radius: 9999px; transition: width 1s;", fmt_num(pct.min(100.0))) />
                            </div>
                            <div style="font-size: 10px; color: var(--text-muted); font-family: var(--font-mono); margin-top: 4px;">{label}</div>
                        </div>
                    }
                }).collect_view()}

                {move || expansion.get().filter(|e| e.in_progress).map(|e| view! {
                    <div style="flex: 1; min-width: 220px; padding: 10px 20px; background: rgba(99,102,241,0.06); border-left: 1px solid var(--border); display: flex; flex-direction: column; justify-content: center;">
                        <div style="display: flex; justify-content: space-between; margin-bottom: 6px;">
                            <span style=format!("font-size: 11px; color: var(--accent); {SPIN_LBL}")>
                                <Icon name="Loader2" size=11.0 style=SPIN />
                                "Expanding "{e.vdev.clone()}
                            </span>
                            <div style="display: flex; gap: 12px; font-size: 11px; font-family: var(--font-mono);">
                                {(!e.eta.is_empty()).then(|| view! { <span style="color: var(--text-muted);">{e.eta.clone()}" rem"</span> })}
                                <span style="color: var(--accent); font-weight: 700;">{to_fixed(e.progress, 2)}"%"</span>
                            </div>
                        </div>
                        <div style=BAR_TRACK>
                            <div style=format!("height: 100%; width: {}%; background: var(--accent); border-radius: 9999px; transition: width 1s;", fmt_num(e.progress)) />
                        </div>
                        {(!e.detail.is_empty()).then(|| view! {
                            <div style="font-size: 10px; color: var(--text-muted); font-family: var(--font-mono); margin-top: 4px;">
                                {format!("Expanding {}: {}", e.vdev, e.detail.replacen(" copied", "", 1))}
                            </div>
                        })}
                    </div>
                })}
            </div>
        }
    };

    let pool_name_s = name.clone();
    let disk_section = move || {
        let pn = pool_name_s.clone();
        view! {
            {move || (!disks.with(|d| d.is_empty())).then(|| {
                let pn = pn.clone();
                view! {
                    <div style=SECTION>
                        <div style=SECTION_LBL>"Disks"</div>
                        <div style=DISK_GRID>
                            <For each=move || keyed(disks.get()) key=|(k, _)| k.clone() children=move |(_, d)| {
                                let pn = pn.clone();
                                view! {
                                    <DiskRow disk=d
                                        on_replace=move |p: String| ctx.replace_target.set(Some((pn.clone(), Some(p))))
                                        on_smart=move |p: String| ctx.smart_target.set(Some(p)) />
                                }
                            } />
                        </div>
                    </div>
                }
            })}
        }
    };

    let aux_section = move |title: &'static str, list: Memo<Vec<Value>>, kind: &'static str| {
        let pn = nm.get_value();
        move || {
            (!list.with(|l| l.is_empty())).then(|| {
            let pn = pn.clone();
            view! {
                <div style=SECTION>
                    <div style=SECTION_LBL>{title}</div>
                    <div style=DISK_GRID>
                        <For
                            each=move || {
                                let vs = vdevs.get();
                                keyed(list.get()).into_iter().map(|(k, d)| {
                                    let (label, color) = match kind {
                                        "spare" => spare_state(&d, &vs),
                                        "cache" => aux_state(&d, "l2arc", "var(--info)"),
                                        _ => aux_state(&d, "slog", "var(--accent)"),
                                    };
                                    (format!("{k}|{label}"), d, label, color)
                                }).collect::<Vec<_>>()
                            }
                            key=|(k, _, _, _)| k.clone()
                            children=move |(_, d, label, color)| {
                                let pn = pn.clone();
                                let inuse = d.s("state") == "INUSE";
                                let (border, replace_title, remove_title, remove_label) = match kind {
                                    "spare" => (
                                        if inuse { "rgba(245,158,11,0.3)" } else { "var(--border)" },
                                        "Replace Spare",
                                        if inuse { "Remove Spare (currently resilvering)" } else { "Remove Spare" },
                                        "Hot Spare",
                                    ),
                                    "cache" => ("var(--border)", "Replace Cache Disk", "Remove Cache Disk", "L2ARC Cache"),
                                    _ => ("var(--border)", "Replace Log Disk", "Remove Log Disk", "ZIL/SLOG"),
                                };
                                view! { <AuxRow disk=d label=label color=color border=border replace_title=replace_title remove_title=remove_title.to_string() remove_label=remove_label pool=pn ctx=ctx /> }
                            }
                        />
                    </div>
                </div>
            }
        })
        }
    };

    let status_view = move || {
        is_expanded.get().then(|| {
            let n = nm.get_value();
            view! {
                <div style="padding: 20px 24px; border-top: 1px solid var(--border); background: rgba(0,0,0,0.2);">
                    <div style="display: flex; align-items: center; justify-content: space-between; margin-bottom: 14px;">
                        <span style="font-size: 10px; color: var(--text-muted); text-transform: uppercase; letter-spacing: 0.07em; font-family: var(--font-mono);">
                            "zpool status "{n.clone()}
                        </span>
                        <span style="display: inline-flex; align-items: center; gap: 4px; padding: 1px 7px; border-radius: 999px; background: rgba(34,197,94,0.1); border: 1px solid rgba(34,197,94,0.25);">
                            <span class="live-dot" style="width: 5px; height: 5px; border-radius: 50%; background: var(--success); display: inline-block;" />
                            <span style="font-size: 9px; color: var(--success); font-weight: 700; letter-spacing: 0.08em; font-family: var(--font-ui);">"LIVE · 1s"</span>
                        </span>
                    </div>
                    {move || {
                        if ctx.status_loading.with(|s| s.as_deref() == Some(n.as_str())) {
                            return view! {
                                <div style="display: flex; align-items: center; gap: 8px; color: var(--text-muted);">
                                    <Icon name="Loader2" size=14.0 style=SPIN />
                                    <span style="font-size: 12px;">"Fetching status…"</span>
                                </div>
                            }.into_any();
                        }
                        let text = ctx.pool_status.with(|m| m.get(&n).cloned()).filter(|s| !s.is_empty()).unwrap_or_else(|| "No data available".into());
                        view! {
                            <pre style="font-family: var(--font-mono); font-size: 11px; line-height: 1.8; background: rgba(0,0,0,0.25); border: 1px solid var(--border); border-radius: var(--radius); padding: 12px 14px; overflow-x: auto; margin: 0px; white-space: pre; color: var(--text-secondary);">
                                {text.split('\n').map(|line| {
                                    let c = status_line_color(line).map(|c| format!("color: {c}; ")).unwrap_or_default();
                                    let l = if line.is_empty() { " ".to_string() } else { line.to_string() };
                                    view! { <span style=format!("{c}display: block;")>{l}</span> }
                                }).collect_view()}
                            </pre>
                        }.into_any()
                    }}
                </div>
            }
        })
    };

    view! {
        <div class=card_class
            style=move || format!("{}background: var(--bg-surface); border: 1px solid {}; border-radius: var(--radius-lg); overflow: hidden;",
                if anim { format!("animation-duration: 0.18s; animation-delay: {}ms; ", fmt_num(delay)) } else { String::new() },
                if is_online() { "var(--border)" } else { "rgba(239,68,68,0.3)" })>
            {header()}

            {move || spare_banner.get().map(|(failed, spare)| {
                let (f2, s2) = (failed.clone(), spare.clone());
                view! {
                    <div style="padding: 10px 24px; background: rgba(245,158,11,0.06); border-bottom: 1px solid rgba(245,158,11,0.22); display: flex; align-items: center; justify-content: space-between; gap: 12px;">
                        <div style="display: flex; align-items: center; gap: 8px; min-width: 0px;">
                            <Icon name="AlertTriangle" size=13.0 style="color: var(--warning); flex-shrink: 0;" />
                            <div>
                                <span style="font-size: 12px; color: var(--warning); font-weight: 600;">"Hot spare available"</span>
                                <span style="font-size: 11px; color: var(--text-muted); margin-left: 8px;">
                                    {format!("{failed} failed — spare {spare} not auto-activated (zed not running?)")}
                                </span>
                            </div>
                        </div>
                        <button class="btn btn-secondary" style="font-size: 11px; flex-shrink: 0; border-color: rgba(245,158,11,0.5); color: var(--warning);"
                            on:click=move |_| ctx.handle_activate_spare(nm.get_value(), f2.clone(), s2.clone())>
                            "Activate Spare"
                        </button>
                    </div>
                }
            })}

            {stats_row()}
            {disk_section()}
            {aux_section("Hot Spares", spare_disks, "spare")}
            {aux_section("L2ARC Cache", cache_disks, "cache")}
            {aux_section("ZIL / SLOG", log_disks, "log")}

            <div style="padding: 12px 24px; display: flex; gap: 8px; flex-wrap: wrap;">
                <button class="btn btn-ghost" on:click=move |_| ctx.expand_target.set(Some(name_for())) style="display: flex; align-items: center; gap: 5px; font-size: 11px;">
                    <Icon name="Expand" size=12.0 />" Expand Pool"
                </button>
                {move || ctx.resilver_available.get().then(|| view! {
                    <button class="btn btn-ghost" on:click=move |_| ctx.handle_resilver(name_for()) disabled=move || state.get() == ScrubState::Running
                        style="display: flex; align-items: center; gap: 5px; font-size: 11px;">
                        <Icon name="RotateCcw" size=12.0 />" Resilver"
                    </button>
                })}
            </div>

            {status_view}
        </div>
    }
}
