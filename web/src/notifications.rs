//! In-app notifications: toasts + notification center dropdown
//! (port of the old `context/NotificationContext.tsx`).

use crate::icons::Icon;
use leptos::prelude::*;
use serde_json::Value;
use std::cell::Cell;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NotifType {
    Success,
    Error,
    Warning,
    Info,
}

impl NotifType {
    pub fn as_str(self) -> &'static str {
        match self {
            NotifType::Success => "success",
            NotifType::Error => "error",
            NotifType::Warning => "warning",
            NotifType::Info => "info",
        }
    }
    pub fn parse(s: &str) -> Self {
        match s {
            "success" => NotifType::Success,
            "error" => NotifType::Error,
            "warning" => NotifType::Warning,
            _ => NotifType::Info,
        }
    }
    /// (icon, color, bg, border)
    pub fn config(self) -> (&'static str, &'static str, &'static str, &'static str) {
        match self {
            NotifType::Success => (
                "CheckCircle",
                "var(--success)",
                "rgba(34,197,94,0.08)",
                "rgba(34,197,94,0.25)",
            ),
            NotifType::Error => (
                "XCircle",
                "var(--danger)",
                "rgba(239,68,68,0.08)",
                "rgba(239,68,68,0.25)",
            ),
            NotifType::Warning => (
                "AlertTriangle",
                "var(--warning)",
                "rgba(245,158,11,0.08)",
                "rgba(245,158,11,0.25)",
            ),
            NotifType::Info => (
                "Info",
                "var(--info)",
                "rgba(56,189,248,0.08)",
                "rgba(56,189,248,0.25)",
            ),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Notification {
    pub id: String,
    pub kind: NotifType,
    pub title: String,
    pub message: String,
    pub timestamp: f64,
    pub is_read: bool,
    pub auto_dismiss: u32,
}

#[derive(Clone, Debug, PartialEq)]
struct Toast {
    n: Notification,
    visible: bool,
}

/// Options for [`Notifications::notify_with`].
#[derive(Clone, Debug, Default)]
pub struct NotifyOpts {
    /// Milliseconds until the toast disappears (0 = sticky). Defaults:
    /// error 8000, warning 6000, otherwise 4000.
    pub auto_dismiss: Option<u32>,
    /// Only show a toast, do not keep it in the notification list.
    pub toast_only: bool,
}

/// Grouped entry for the notification center list.
#[derive(Clone, Debug, PartialEq)]
pub enum GroupedItem {
    Single(Notification),
    Group {
        kind: NotifType,
        count: usize,
        latest: Notification,
    },
}

/// Port of `groupNotifications`: ≥3 of the same type collapse into one row.
pub fn group_notifications(notifs: &[Notification]) -> Vec<GroupedItem> {
    if notifs.len() <= 3 {
        return notifs.iter().cloned().map(GroupedItem::Single).collect();
    }
    // Map preserves first-insertion order of types, like a JS Map.
    let mut order: Vec<NotifType> = Vec::new();
    let mut groups: Vec<Vec<Notification>> = Vec::new();
    for n in notifs {
        match order.iter().position(|t| *t == n.kind) {
            Some(i) => groups[i].push(n.clone()),
            None => {
                order.push(n.kind);
                groups.push(vec![n.clone()]);
            }
        }
    }
    let mut out = Vec::new();
    for (kind, items) in order.into_iter().zip(groups) {
        if items.len() >= 3 {
            out.push(GroupedItem::Group {
                kind,
                count: items.len(),
                latest: items[0].clone(),
            });
        } else {
            out.extend(items.into_iter().map(GroupedItem::Single));
        }
    }
    out
}

thread_local! {
    static ID_COUNTER: Cell<u64> = const { Cell::new(0) };
}

fn gen_id() -> String {
    let n = ID_COUNTER.with(|c| {
        c.set(c.get() + 1);
        c.get()
    });
    format!("notif_{}_{}", crate::dom::now_ms() as u64, n)
}

/// Notification context (`useNotifications()` replacement). Cheap to copy.
#[derive(Clone, Copy)]
pub struct Notifications {
    pub notifications: RwSignal<Vec<Notification>>,
    toasts: RwSignal<Vec<Toast>>,
}

impl Notifications {
    pub fn notify(&self, kind: NotifType, title: impl Into<String>, message: impl Into<String>) {
        self.notify_with(kind, title, message, NotifyOpts::default());
    }

    pub fn notify_with(
        &self,
        kind: NotifType,
        title: impl Into<String>,
        message: impl Into<String>,
        opts: NotifyOpts,
    ) {
        let id = gen_id();
        let dismiss = opts.auto_dismiss.unwrap_or(match kind {
            NotifType::Error => 8000,
            NotifType::Warning => 6000,
            _ => 4000,
        });
        let n = Notification {
            id: id.clone(),
            kind,
            title: title.into(),
            message: message.into(),
            timestamp: crate::dom::now_ms(),
            is_read: false,
            auto_dismiss: dismiss,
        };
        if !opts.toast_only {
            self.notifications.update(|v| {
                v.insert(0, n.clone());
                v.truncate(200);
            });
        }
        self.toasts.update(|t| t.push(Toast { n, visible: false }));
        let toasts = self.toasts;
        let id2 = id.clone();
        request_animation_frame(move || {
            toasts.update(|t| {
                for x in t.iter_mut().filter(|x| x.n.id == id2) {
                    x.visible = true;
                }
            })
        });
        if dismiss > 0 {
            let me = *self;
            set_timeout(
                move || me.remove_toast(&id),
                Duration::from_millis(dismiss as u64),
            );
        }
    }

    pub fn success(&self, title: impl Into<String>, message: impl Into<String>) {
        self.notify(NotifType::Success, title, message);
    }
    pub fn error(&self, title: impl Into<String>, message: impl Into<String>) {
        self.notify(NotifType::Error, title, message);
    }
    pub fn warning(&self, title: impl Into<String>, message: impl Into<String>) {
        self.notify(NotifType::Warning, title, message);
    }
    pub fn info(&self, title: impl Into<String>, message: impl Into<String>) {
        self.notify(NotifType::Info, title, message);
    }

    fn remove_toast(&self, id: &str) {
        let id = id.to_string();
        self.toasts.update(|t| {
            for x in t.iter_mut().filter(|x| x.n.id == id) {
                x.visible = false;
            }
        });
        let toasts = self.toasts;
        set_timeout(
            move || toasts.update(|t| t.retain(|x| x.n.id != id)),
            Duration::from_millis(350),
        );
    }

    pub fn mark_read(&self, id: &str) {
        self.notifications.update(|v| {
            for n in v.iter_mut().filter(|n| n.id == id) {
                n.is_read = true;
            }
        });
    }

    pub fn mark_all_read(&self) {
        self.notifications
            .update(|v| v.iter_mut().for_each(|n| n.is_read = true));
    }

    pub fn remove(&self, id: &str) {
        self.notifications.update(|v| v.retain(|n| n.id != id));
        self.remove_toast(id);
    }

    pub fn clear_all(&self) {
        self.notifications.set(vec![]);
        self.toasts.set(vec![]);
    }

    pub fn unread_count(&self) -> usize {
        self.notifications
            .with(|v| v.iter().filter(|n| !n.is_read).count())
    }
}

/// `useNotifications()`
pub fn use_notifications() -> Notifications {
    expect_context::<Notifications>()
}

/// `<NotificationProvider>`: provides the context and renders the toasts.
#[component]
pub fn NotificationProvider(children: Children) -> impl IntoView {
    let ctx = Notifications {
        notifications: RwSignal::new(vec![]),
        toasts: RwSignal::new(vec![]),
    };
    provide_context(ctx);
    view! {
        {children()}
        <ToastContainer ctx=ctx />
    }
}

#[component]
fn ToastContainer(ctx: Notifications) -> impl IntoView {
    move || {
        let toasts = ctx.toasts.get();
        (!toasts.is_empty()).then(|| {
            view! {
                <div style="position: fixed; bottom: 24px; right: 24px; z-index: 9000; display: flex; flex-direction: column; gap: 10px; max-width: 360px;">
                    {toasts.into_iter().map(|t| view! { <ToastView toast=t ctx=ctx /> }).collect_view()}
                </div>
            }
        })
    }
}

#[component]
fn ToastView(toast: Toast, ctx: Notifications) -> impl IntoView {
    let (icon, color, bg, border) = toast.n.kind.config();
    let critical = matches!(toast.n.kind, NotifType::Error | NotifType::Warning);
    let shadow = if critical {
        format!("0 4px 20px {bg}, 0 2px 8px rgba(0,0,0,0.4)")
    } else {
        "0 2px 8px rgba(0,0,0,0.3)".to_string()
    };
    let (transform, opacity) = if toast.visible {
        ("translateX(0)", 1)
    } else {
        ("translateX(120%)", 0)
    };
    let id = toast.n.id.clone();
    let time = crate::dom::locale_time_string(toast.n.timestamp, None, &[]);
    view! {
        <div style=format!("display: flex; align-items: flex-start; gap: 10px; padding: 12px 14px; background: var(--bg-elevated); border: 1px solid {border}; border-left: 3px solid {color}; border-radius: var(--radius); box-shadow: {shadow}; font-family: var(--font-ui); transform: {transform}; opacity: {opacity}; transition: transform 0.3s ease, opacity 0.3s ease; max-width: 360px; min-width: 280px;")>
            <div style=format!("width: 28px; height: 28px; border-radius: 50%; flex-shrink: 0; background: {bg}; border: 1px solid {border}; display: flex; align-items: center; justify-content: center;")>
                <Icon name=icon size=14.0 style=format!("color: {color}") />
            </div>
            <div style="flex: 1; min-width: 0;">
                <div style="font-size: 12px; font-weight: 700; color: var(--text-primary); margin-bottom: 2px;">
                    {toast.n.title.clone()}
                    {critical.then(|| view! {
                        <span style=format!("margin-left: 6px; font-size: 9px; font-weight: 800; text-transform: uppercase; letter-spacing: 0.05em; color: {color}; background: {bg}; border: 1px solid {border}; border-radius: 3px; padding: 1px 4px;")>
                            {toast.n.kind.as_str()}
                        </span>
                    })}
                </div>
                <div style="font-size: 11px; color: var(--text-muted); line-height: 1.4;">{toast.n.message.clone()}</div>
                <div style="font-size: 9px; color: var(--text-muted); margin-top: 4px; font-family: var(--font-mono);">{time}</div>
            </div>
            <button
                on:click=move |_| ctx.remove_toast(&id)
                style="background: none; border: none; cursor: pointer; color: var(--text-muted); padding: 2px; flex-shrink: 0; display: flex; align-items: center;"
            >
                <Icon name="X" size=12.0 />
            </button>
        </div>
    }
}

fn sys_level_bg(level: &str) -> &'static str {
    match level {
        "success" => "rgba(34,197,94,0.04)",
        "warning" => "rgba(245,158,11,0.04)",
        "info" => "rgba(56,189,248,0.04)",
        _ => "rgba(239,68,68,0.04)",
    }
}

fn sys_level_dot(level: &str) -> &'static str {
    match level {
        "success" => "var(--success)",
        "warning" => "var(--warning)",
        "info" => "var(--info)",
        _ => "var(--danger)",
    }
}

/// Notification center panel shown in the top bar dropdown.
#[component]
pub fn NotificationCenter(
    #[prop(into)] on_close: Callback<()>,
    #[prop(into)] system_notifications: Signal<Vec<Value>>,
    #[prop(into)] on_mark_system_read: Callback<i64>,
    #[prop(into)] on_mark_all_system_read: Callback<()>,
    #[prop(into)] on_clear_all_system: Callback<()>,
) -> impl IntoView {
    use crate::js::Jv;
    let ctx = use_notifications();
    let tab = RwSignal::new("app");
    let is_mobile = crate::dom::inner_width() < 768.0;
    let panel_style = if is_mobile {
        "position: fixed; top: 52px; right: 0px; left: 0px; width: 100vw; background: var(--bg-elevated); border: 1px solid var(--border); border-radius: 0px; z-index: 500; box-shadow: 0 12px 40px rgba(0,0,0,0.5); display: flex; flex-direction: column; max-height: calc(100vh - 52px);"
    } else {
        "position: absolute; top: 44px; right: 0px; left: auto; width: 340px; background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius-lg); z-index: 500; box-shadow: 0 12px 40px rgba(0,0,0,0.5); display: flex; flex-direction: column; max-height: 480px;"
    };

    let app_list = move || {
        let grouped = group_notifications(&ctx.notifications.get());
        if grouped.is_empty() {
            return view! {
                <div style="padding: 24px 0; text-align: center; font-size: 12px; color: var(--text-muted); font-family: var(--font-ui);">"No app notifications"</div>
            }
            .into_any();
        }
        grouped
            .into_iter()
            .map(|item| match item {
                GroupedItem::Group { kind, count, latest } => {
                    let (icon, color, bg, _) = kind.config();
                    view! {
                        <div style=format!("display: flex; align-items: center; gap: 10px; padding: 10px 14px; border-bottom: 1px solid var(--border-subtle); background: {bg};")>
                            <Icon name=icon size=14.0 style=format!("color: {color}; flex-shrink: 0;") />
                            <div style="flex: 1;">
                                <div style=format!("font-size: 11px; font-weight: 700; color: {color}; font-family: var(--font-ui);")>
                                    {format!("{count} {} notifications", kind.as_str())}
                                </div>
                                <div style="font-size: 10px; color: var(--text-muted);">{latest.message}</div>
                            </div>
                        </div>
                    }
                    .into_any()
                }
                GroupedItem::Single(n) => {
                    let (icon, color, bg, border) = n.kind.config();
                    let id = n.id.clone();
                    let id2 = n.id.clone();
                    let read = n.is_read;
                    view! {
                        <div
                            style=format!("display: flex; align-items: flex-start; gap: 10px; padding: 10px 14px; border-bottom: 1px solid var(--border-subtle); background: {}; cursor: pointer;", if read { "transparent" } else { bg })
                            on:click=move |_| ctx.mark_read(&id)
                        >
                            <div style=format!("width: 24px; height: 24px; border-radius: 50%; flex-shrink: 0; background: {}; border: 1px solid {}; display: flex; align-items: center; justify-content: center;", if read { "transparent" } else { bg }, if read { "var(--border)" } else { border })>
                                <Icon name=icon size=12.0 style=format!("color: {}", if read { "var(--text-muted)" } else { color }) />
                            </div>
                            <div style="flex: 1; min-width: 0;">
                                <div style=format!("font-size: 11px; font-weight: {}; color: {}; font-family: var(--font-ui); white-space: nowrap; overflow: hidden; text-overflow: ellipsis;", if read { 400 } else { 700 }, if read { "var(--text-muted)" } else { "var(--text-primary)" })>
                                    {n.title.clone()}
                                </div>
                                <div style="font-size: 10px; color: var(--text-muted); line-height: 1.4;">{n.message.clone()}</div>
                            </div>
                            <button
                                on:click=move |ev| { ev.stop_propagation(); ctx.remove(&id2); }
                                style="background: none; border: none; cursor: pointer; color: var(--text-muted); flex-shrink: 0; padding: 0px;"
                            >
                                <Icon name="X" size=10.0 />
                            </button>
                        </div>
                    }
                    .into_any()
                }
            })
            .collect_view()
            .into_any()
    };

    let system_list = move || {
        let list = system_notifications.get();
        if list.is_empty() {
            return view! {
                <div style="padding: 24px 0; text-align: center; font-size: 12px; color: var(--text-muted); font-family: var(--font-ui);">"No system notifications"</div>
            }
            .into_any();
        }
        list.into_iter()
            .take(20)
            .map(|n| {
                let read = n.t("is_read");
                let level = n.s("level");
                let id = n.n("id") as i64;
                let created = crate::dom::locale_string(
                    crate::dom::parse_date_ms(&n.s("created_at")),
                    None,
                    &[],
                );
                view! {
                    <div
                        style=format!("display: flex; align-items: flex-start; gap: 10px; padding: 10px 14px; border-bottom: 1px solid var(--border-subtle); background: {}; cursor: pointer; opacity: {};", if read { "transparent" } else { sys_level_bg(&level) }, if read { "0.7" } else { "1" })
                        on:click=move |_| on_mark_system_read.run(id)
                    >
                        <div style=format!("width: 6px; height: 6px; border-radius: 50%; background: {}; flex-shrink: 0; margin-top: 5px;", if read { "transparent" } else { sys_level_dot(&level) }) />
                        <div style="flex: 1;">
                            <div style=format!("font-size: 11px; font-weight: {}; color: var(--text-primary); font-family: var(--font-ui);", if read { 400 } else { 600 })>{n.s("message")}</div>
                            <div style="font-size: 9px; color: var(--text-muted); margin-top: 2px; font-family: var(--font-mono);">{created}</div>
                        </div>
                    </div>
                }
            })
            .collect_view()
            .into_any()
    };

    view! {
        <div style=panel_style>
            <div style="display: flex; align-items: center; justify-content: space-between; padding: 12px 14px; border-bottom: 1px solid var(--border); flex-shrink: 0;">
                <div style="display: flex; align-items: center; gap: 8px;">
                    <Icon name="Bell" size=14.0 style="color: var(--accent)" />
                    <span style="font-family: var(--font-ui); font-size: 13px; font-weight: 700; color: var(--text-primary);">"Notifications"</span>
                    {move || {
                        let c = ctx.unread_count();
                        (c > 0).then(|| view! {
                            <span style="font-size: 10px; font-weight: 800; color: #fff; background: var(--danger); border-radius: 10px; padding: 1px 6px; font-family: var(--font-mono);">{c}</span>
                        })
                    }}
                </div>
                <div style="display: flex; gap: 6px;">
                    <button
                        on:click=move |_| { ctx.mark_all_read(); on_mark_all_system_read.run(()); }
                        style="background: none; border: none; cursor: pointer; font-size: 10px; color: var(--accent); font-family: var(--font-ui); padding: 2px 6px;"
                    >"Mark all read"</button>
                    <button
                        on:click=move |_| { ctx.clear_all(); on_clear_all_system.run(()); }
                        style="background: none; border: none; cursor: pointer; font-size: 10px; color: var(--text-muted); font-family: var(--font-ui); padding: 2px 6px;"
                    >"Clear"</button>
                </div>
            </div>

            <div style="display: flex; border-bottom: 1px solid var(--border); flex-shrink: 0;">
                {["app", "system"].into_iter().map(|t| view! {
                    <button
                        on:click=move |_| tab.set(t)
                        style=move || {
                            let active = tab.get() == t;
                            format!("flex: 1; height: 34px; background: none; border: none; border-bottom: 2px solid {}; cursor: pointer; font-family: var(--font-ui); font-size: 11px; font-weight: 600; text-transform: uppercase; letter-spacing: 0.06em; color: {}; transition: all 0.12s;",
                                if active { "var(--accent)" } else { "transparent" },
                                if active { "var(--accent)" } else { "var(--text-muted)" })
                        }
                    >{if t == "app" { "App" } else { "System" }}</button>
                }).collect_view()}
            </div>

            <div style="flex: 1; overflow-y: auto;" class="no-scrollbar">
                {move || if tab.get() == "app" { app_list() } else { system_list() }}
            </div>

            <div style="padding: 8px 14px; border-top: 1px solid var(--border); flex-shrink: 0; text-align: center;">
                <a href="/notifications" on:click=move |_| on_close.run(()) style="font-size: 11px; color: var(--accent); font-family: var(--font-ui); text-decoration: underline;">
                    "Manage notifications & integrations →"
                </a>
            </div>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(id: &str, kind: NotifType) -> Notification {
        Notification {
            id: id.into(),
            kind,
            title: id.into(),
            message: format!("msg {id}"),
            timestamp: 0.0,
            is_read: false,
            auto_dismiss: 4000,
        }
    }

    #[test]
    fn three_or_fewer_are_not_grouped() {
        let v = vec![
            n("a", NotifType::Error),
            n("b", NotifType::Error),
            n("c", NotifType::Error),
        ];
        assert_eq!(group_notifications(&v).len(), 3);
    }

    #[test]
    fn same_type_groups_collapse_preserving_order() {
        let v = vec![
            n("1", NotifType::Info),
            n("2", NotifType::Error),
            n("3", NotifType::Error),
            n("4", NotifType::Error),
            n("5", NotifType::Info),
        ];
        let g = group_notifications(&v);
        assert_eq!(g.len(), 3);
        assert!(matches!(&g[0], GroupedItem::Single(x) if x.id == "1"));
        assert!(matches!(&g[1], GroupedItem::Single(x) if x.id == "5"));
        assert!(matches!(&g[2], GroupedItem::Group { count: 3, latest, .. } if latest.id == "2"));
    }
}
