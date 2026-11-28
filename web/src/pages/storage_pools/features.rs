//! Pool Features modal (stage feature toggles, then save).

use super::helpers::*;
use crate::icons::Icon;
use crate::notifications::{use_notifications, NotifType};
use leptos::prelude::*;

fn feature_toggle(
    is_on: bool,
    locked: bool,
    pending: bool,
    on_click: impl Fn() + 'static,
) -> impl IntoView {
    let track = if locked {
        "var(--success)"
    } else if pending {
        "var(--warning)"
    } else if is_on {
        "var(--accent)"
    } else {
        "rgba(255,255,255,0.08)"
    };
    let border = if locked {
        "rgba(34,197,94,0.5)"
    } else if pending {
        "rgba(245,158,11,0.5)"
    } else if is_on {
        "rgba(99,179,237,0.5)"
    } else {
        "var(--border)"
    };
    view! {
        <button disabled=locked on:click=move |_| on_click()
            style=format!("width: 36px; height: 20px; border-radius: 10px; flex-shrink: 0; background: {track}; border: 1px solid {border}; position: relative; cursor: {}; transition: all 0.18s; opacity: {}; padding: 0px;",
                if locked { "default" } else { "pointer" }, if locked { "0.5" } else { "1" })>
            <div style=format!("position: absolute; top: 2px; left: {}px; width: 14px; height: 14px; border-radius: 7px; background: {}; transition: left 0.18s ease; box-shadow: 0 1px 3px rgba(0,0,0,0.3);",
                if is_on { 16 } else { 2 }, if locked || is_on { "#fff" } else { "rgba(255,255,255,0.35)" }) />
        </button>
    }
}

fn status_color(v: &str) -> &'static str {
    match v {
        "active" => "var(--success)",
        "enabled" => "var(--accent)",
        _ => "var(--text-muted)",
    }
}

const SEP: &str = "\u{a0}·\u{a0}";

#[component]
pub fn FeaturesModal(pool_name: String, #[prop(into)] on_close: Callback<()>) -> impl IntoView {
    let notif = use_notifications();
    let features = RwSignal::new(Vec::<FeatureEntry>::new());
    let loading = RwSignal::new(true);
    // (name, desired_enabled), insertion ordered like a JS Map.
    let staged = RwSignal::new(Vec::<(String, bool)>::new());
    let confirm_save = RwSignal::new(false);
    let saving = RwSignal::new(false);
    let hovered = RwSignal::new(None::<FeatureEntry>);
    let search = RwSignal::new(String::new());
    let pool = StoredValue::new(pool_name.clone());

    leptos::task::spawn_local(async move {
        let name = pool.get_value();
        features.set(
            crate::api::get_pool_features(&name)
                .await
                .map(|r| FeatureEntry::list(&r))
                .unwrap_or_default(),
        );
        loading.set(false);
    });

    let staged_get =
        move |name: &str| staged.with(|s| s.iter().find(|(n, _)| n == name).map(|(_, v)| *v));
    let handle_toggle = move |f: FeatureEntry| {
        let cur = staged.with_untracked(|s| s.iter().find(|(n, _)| *n == f.name).map(|(_, v)| *v));
        if let Ok(res) = toggle_staged(&f, cur) {
            staged.update(|s| match res {
                None => s.retain(|(n, _)| *n != f.name),
                Some(v) => {
                    if let Some(e) = s.iter_mut().find(|(n, _)| *n == f.name) {
                        e.1 = v;
                    } else {
                        s.push((f.name.clone(), v));
                    }
                }
            });
        }
    };

    let handle_save_all = move || {
        confirm_save.set(false);
        saving.set(true);
        let entries = staged.get_untracked();
        leptos::task::spawn_local(async move {
            let name = pool.get_value();
            let mut errors = Vec::new();
            for (fname, enable) in &entries {
                match crate::api::toggle_pool_feature(&name, fname, *enable).await {
                    Ok(_) => {
                        let nv = if *enable { "enabled" } else { "disabled" };
                        features.update(|fs| {
                            for f in fs.iter_mut().filter(|f| f.name == *fname) {
                                f.value = nv.into();
                                f.enabled = *enable;
                            }
                        });
                    }
                    Err(e) => errors.push(format!(
                        "{fname}: {}",
                        if e.is_empty() {
                            "failed".to_string()
                        } else {
                            e
                        }
                    )),
                }
            }
            staged.set(vec![]);
            saving.set(false);
            if errors.is_empty() {
                let n = entries.len();
                notif.notify(
                    NotifType::Success,
                    "Features Saved",
                    format!(
                        "{n} change{} applied to \"{name}\"",
                        if n > 1 { "s" } else { "" }
                    ),
                );
            } else {
                notif.notify(
                    NotifType::Error,
                    format!("{} change(s) failed", errors.len()),
                    errors.join(" · "),
                );
            }
        });
    };

    let groups = Memo::new(move |_| features.with(|f| group_features(f, &search.get())));

    let render_section = move |label: &'static str, items: Vec<FeatureEntry>, dot: &'static str| {
        if items.is_empty() {
            return None;
        }
        let n = items.len();
        Some(view! {
            <div style="margin-bottom: 4px;">
                <div style="padding: 8px 14px 4px; display: flex; align-items: center; gap: 6px;">
                    <span style=format!("width: 5px; height: 5px; border-radius: 50%; background: {dot}; display: inline-block; flex-shrink: 0;") />
                    <span style=format!("font-size: 9px; font-weight: 700; color: {dot}; font-family: var(--font-ui); text-transform: uppercase; letter-spacing: 0.1em;")>{label}</span>
                    <span style="font-size: 9px; color: var(--text-muted); font-family: var(--font-ui); margin-left: 2px;">{n}</span>
                </div>
                {items.into_iter().map(|f| {
                    let name = f.name.clone();
                    let is_active = f.value == "active";
                    let current_on = f.current_on();
                    let (n1, n2, n3) = (name.clone(), name.clone(), name.clone());
                    let fe = f.clone();
                    let ft = f.clone();
                    view! {
                        <div
                            on:mouseenter=move |_| hovered.set(Some(fe.clone()))
                            on:mouseleave=move |_| hovered.update(|h| if h.as_ref().is_some_and(|x| x.name == n1) { *h = None })
                            style=move || {
                                let pending = staged_get(&n2).is_some();
                                let is_hov = hovered.with(|h| h.as_ref().is_some_and(|x| x.name == n2));
                                format!("display: flex; align-items: center; gap: 8px; padding: 7px 14px; background: {}; border-left: 2px solid {}; cursor: default; transition: background 0.12s, border-color 0.12s; opacity: {};",
                                    if is_hov { "rgba(255,255,255,0.04)" } else if pending { "rgba(245,158,11,0.04)" } else { "transparent" },
                                    if pending { "rgba(245,158,11,0.5)" } else if is_hov { dot } else { "transparent" },
                                    if saving.get() { "0.5" } else { "1" })
                            }
                        >
                            {move || {
                                let st = staged_get(&n3);
                                let pending = st.is_some();
                                let eff = st.unwrap_or(current_on);
                                let is_hov = hovered.with(|h| h.as_ref().is_some_and(|x| x.name == n3));
                                let ft = ft.clone();
                                view! {
                                    <span style=format!("width: 5px; height: 5px; border-radius: 50%; display: inline-block; flex-shrink: 0; background: {}; opacity: {};",
                                        if pending { "var(--warning)" } else { dot }, if is_active || pending { "1" } else { "0.45" }) />
                                    <span style=format!("font-family: var(--font-mono); font-size: 11px; color: {}; flex: 1; min-width: 0px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; transition: color 0.12s;",
                                        if is_hov { "var(--text-primary)" } else { "var(--text-secondary)" })>
                                        {ft.name.clone()}
                                    </span>
                                    {pending.then(|| view! {
                                        <span style="font-size: 9px; color: var(--warning); font-family: var(--font-ui); flex-shrink: 0;">{if eff { "→ on" } else { "→ off" }}</span>
                                    })}
                                    {feature_toggle(eff, is_active, pending, move || handle_toggle(ft.clone()))}
                                }
                            }}
                        </div>
                    }
                }).collect_view()}
            </div>
        })
    };

    let staged_list = move || {
        staged
            .get()
            .into_iter()
            .map(|(name, enable)| {
                let from = features
                    .with(|fs| fs.iter().find(|f| f.name == name).map(|f| f.value.clone()))
                    .unwrap_or_else(|| "?".into());
                let to = if enable { "enabled" } else { "disabled" };
                let perm = enable && from == "disabled";
                (name, enable, from, to, perm)
            })
            .collect::<Vec<_>>()
    };
    let staged_count = move || staged.with(|s| s.len());

    let legend = |color: &'static str, label: &'static str| {
        view! {
            <span style="display: flex; align-items: center; gap: 4px;">
                <span style=format!("width: 6px; height: 6px; border-radius: 50%; background: {color}; display: inline-block;") />" "{label}
            </span>
        }
    };

    view! {
        <div class="modal-overlay" style=OVERLAY on:click=move |_| if !confirm_save.get_untracked() { on_close.run(()) }>
            <div class="modal-box" style=format!("{BOX} max-width: 720px; padding: 0px; overflow: hidden;") on:click=|e| e.stop_propagation()>
                <div style="padding: 20px 24px 14px;">
                    <div style="display: flex; align-items: flex-start; justify-content: space-between; margin-bottom: 14px;">
                        <div style="display: flex; align-items: center; gap: 10px;">
                            <div style="width: 32px; height: 32px; border-radius: var(--radius); background: rgba(99,179,237,0.12); border: 1px solid rgba(99,179,237,0.2); display: flex; align-items: center; justify-content: center; flex-shrink: 0;">
                                <Icon name="Layers" size=15.0 style="color: var(--accent);" />
                            </div>
                            <div>
                                <h3 style=format!("{TITLE} margin: 0px;")>"Pool Features"</h3>
                                <p style="font-size: 10px; color: var(--text-muted); font-family: var(--font-mono); margin-top: 2px;">
                                    {pool_name.clone()}" "{SEP}
                                    {move || {
                                        let (a, e, d) = groups.get();
                                        let sc = staged_count();
                                        view! {
                                            <span style="color: var(--success);">{a.len()}" active"</span>
                                            {(!e.is_empty()).then(|| view! { {SEP}<span style="color: var(--accent);">{e.len()}" enabled"</span> })}
                                            {(!d.is_empty()).then(|| view! { {SEP}{d.len()}" disabled" })}
                                            {(sc > 0).then(|| view! { {SEP}<span style="color: var(--warning);">{sc}" pending"</span> })}
                                        }
                                    }}
                                </p>
                            </div>
                        </div>
                        <button on:click=move |_| on_close.run(()) style=format!("{CLOSE_BTN} padding: 4px; flex-shrink: 0;")><Icon name="X" size=16.0 /></button>
                    </div>

                    <div style="padding: 10px 14px; background: rgba(99,179,237,0.06); border: 1px solid rgba(99,179,237,0.18); border-radius: var(--radius); display: flex; gap: 10px; margin-bottom: 12px;">
                        <Icon name="Info" size=13.0 style="color: var(--accent); flex-shrink: 0; margin-top: 1px;" />
                        <p style="font-size: 11px; color: var(--text-secondary); line-height: 1.6; margin: 0px;">
                            "ZFS features are "<strong style="color: var(--text-primary);">"permanent on-disk format extensions"</strong>". Once a feature becomes "<span style="color: var(--success);">"active"</span>" (data uses it), it cannot be removed. Toggle as many features as you want, then click "<strong>"Save Changes"</strong>"."
                        </p>
                    </div>

                    <div style="position: relative;">
                        <Icon name="Search" size=12.0 style="position: absolute; left: 9px; top: 50%; transform: translateY(-50%); color: var(--text-muted); pointer-events: none;" />
                        <input type="text" placeholder="Search features…" prop:value=move || search.get() on:input=move |e| search.set(event_target_value(&e))
                            style="width: 100%; box-sizing: border-box; padding-left: 28px; padding-right: 10px; padding-top: 6px; padding-bottom: 6px; background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius); color: var(--text-primary); font-size: 12px; font-family: var(--font-mono); outline: none;" />
                    </div>
                </div>

                {move || confirm_save.get().then(|| {
                    let list = staged_list();
                    let perm = list.iter().any(|s| s.4);
                    let sc = list.len();
                    view! {
                        <div style=format!("margin: 0 24px 14px; padding: 14px; background: {}; border: 1px solid {}; border-radius: var(--radius);",
                            if perm { "rgba(239,68,68,0.07)" } else { "rgba(245,158,11,0.07)" }, if perm { "rgba(239,68,68,0.25)" } else { "rgba(245,158,11,0.25)" })>
                            <div style="display: flex; align-items: center; gap: 8px; margin-bottom: 10px;">
                                <Icon name="AlertTriangle" size=13.0 style=format!("color: {}; flex-shrink: 0;", if perm { "var(--danger)" } else { "var(--warning)" }) />
                                <span style=format!("font-size: 12px; font-weight: 600; color: {};", if perm { "var(--danger)" } else { "var(--warning)" })>
                                    {if perm { "Permanent changes included" } else { "Confirm changes" }}
                                </span>
                            </div>
                            <div style="display: flex; flex-direction: column; gap: 4px; margin-bottom: 12px;">
                                {list.into_iter().map(|(name, enable, from, to, p)| view! {
                                    <div style="display: flex; align-items: center; gap: 8px; font-size: 11px; font-family: var(--font-mono); color: var(--text-secondary);">
                                        <span style=format!("width: 4px; height: 4px; border-radius: 50%; background: {}; display: inline-block; flex-shrink: 0;", if enable { "var(--accent)" } else { "var(--text-muted)" }) />
                                        <span style="color: var(--text-primary); min-width: 180px;">{name}</span>
                                        <span style="color: var(--text-muted); font-size: 10px;">{format!("{from} → {to}")}</span>
                                        {p.then(|| view! { <span style="font-size: 9px; color: var(--danger); font-family: var(--font-ui); letter-spacing: 0.05em; text-transform: uppercase;">"permanent"</span> })}
                                    </div>
                                }).collect_view()}
                            </div>
                            <div style="display: flex; gap: 8px;">
                                <button class="btn btn-secondary" style="flex: 1; font-size: 11px;" on:click=move |_| confirm_save.set(false)>"Cancel"</button>
                                <button class="btn btn-primary" style="flex: 1; font-size: 11px;" on:click=move |_| handle_save_all()>
                                    {format!("Apply {sc} Change{}", if sc > 1 { "s" } else { "" })}
                                </button>
                            </div>
                        </div>
                    }
                })}

                <div style="display: flex; border-top: 1px solid var(--border); height: 380px;">
                    <div style="flex: 1; min-width: 0px; overflow-y: auto; height: 100%; border-right: 1px solid var(--border); padding-top: 6px; padding-bottom: 10px;" class="no-scrollbar">
                        {move || {
                            if loading.get() {
                                return view! {
                                    <div style="display: flex; align-items: center; gap: 10px; padding: 48px 0; justify-content: center;">
                                        <Icon name="Loader2" size=14.0 style=format!("{SPIN} color: var(--text-muted);") />
                                        <span style="font-size: 12px; color: var(--text-muted);">"Loading…"</span>
                                    </div>
                                }.into_any();
                            }
                            if features.with(|f| f.is_empty()) {
                                return view! { <div style="padding: 24px; text-align: center; font-size: 12px; color: var(--text-muted);">"No features returned."</div> }.into_any();
                            }
                            let (a, e, d) = groups.get();
                            view! {
                                {render_section("Active", a, "var(--success)")}
                                {render_section("Enabled", e, "var(--accent)")}
                                {render_section("Disabled", d, "var(--text-muted)")}
                            }.into_any()
                        }}
                    </div>

                    <div style="width: 260px; flex-shrink: 0; padding: 20px; display: flex; flex-direction: column; background: var(--bg-elevated); height: 100%; overflow-y: auto;">
                        {move || match hovered.get() {
                            Some(h) => {
                                let st = staged_get(&h.name);
                                let eff = st.unwrap_or(h.current_on());
                                let sc = status_color(&h.value);
                                let (bg, bd) = match h.value.as_str() {
                                    "active" => ("rgba(34,197,94,0.12)", "rgba(34,197,94,0.3)"),
                                    "enabled" => ("rgba(99,179,237,0.12)", "rgba(99,179,237,0.3)"),
                                    _ => ("rgba(255,255,255,0.06)", "var(--border)"),
                                };
                                let desc = feature_description(&h.name);
                                view! {
                                    <div style="margin-bottom: 12px;">
                                        <div style="font-family: var(--font-mono); font-size: 12px; font-weight: 700; color: var(--text-primary); word-break: break-all; line-height: 1.4; margin-bottom: 8px;">{h.name.clone()}</div>
                                        <div style="display: flex; align-items: center; gap: 6px; flex-wrap: wrap;">
                                            <span style=format!("display: inline-flex; align-items: center; gap: 5px; font-size: 10px; font-weight: 700; padding: 3px 8px; border-radius: 999px; color: {sc}; background: {bg}; border: 1px solid {bd}; font-family: var(--font-ui); text-transform: uppercase; letter-spacing: 0.07em;")>
                                                <span style=format!("width: 5px; height: 5px; border-radius: 50%; background: {sc}; display: inline-block;") />
                                                {h.value.clone()}
                                            </span>
                                            {st.map(|_| view! {
                                                <span style="font-size: 10px; color: var(--warning); font-family: var(--font-ui);">"→ "{if eff { "enabled" } else { "disabled" }}</span>
                                            })}
                                        </div>
                                    </div>
                                    <div style="flex: 1;">
                                        {match desc {
                                            Some(d) => view! { <p style="font-size: 12px; color: var(--text-secondary); line-height: 1.65; margin: 0px;">{d}</p> }.into_any(),
                                            None => view! { <p style="font-size: 12px; color: var(--text-muted); line-height: 1.65; margin: 0px; font-style: italic;">"No description available."</p> }.into_any(),
                                        }}
                                    </div>
                                    <div style="margin-top: 16px; padding-top: 12px; border-top: 1px solid var(--border); font-size: 10px; font-family: var(--font-ui); line-height: 1.5;">
                                        {match h.value.as_str() {
                                            "active" => Some(view! { <span style="color: var(--success);">"In use — toggle is locked."</span> }.into_any()),
                                            "enabled" => Some(view! { <span style="color: var(--accent);">"Not yet active — can still be disabled."</span> }.into_any()),
                                            "disabled" => Some(view! { <span style="color: var(--text-muted);">"Enabling is permanent once data uses it."</span> }.into_any()),
                                            _ => None,
                                        }}
                                    </div>
                                }.into_any()
                            }
                            None => view! {
                                <div style="flex: 1; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 10px; opacity: 0.4;">
                                    <Icon name="Layers" size=28.0 style="color: var(--text-muted);" />
                                    <p style="font-size: 11px; color: var(--text-muted); text-align: center; line-height: 1.5; margin: 0px; font-family: var(--font-ui);">
                                        "Hover a feature"<br />"to see its description"
                                    </p>
                                </div>
                            }.into_any(),
                        }}
                    </div>
                </div>

                <div style="padding: 12px 24px; border-top: 1px solid var(--border); display: flex; align-items: center; justify-content: space-between; gap: 12px;">
                    <div style="display: flex; gap: 14px; font-size: 10px; color: var(--text-muted); font-family: var(--font-ui);">
                        {legend("var(--success)", "active")}
                        {legend("var(--accent)", "enabled")}
                        {legend("var(--border)", "disabled")}
                        {move || (staged_count() > 0).then(|| legend("var(--warning)", "pending"))}
                    </div>
                    <div style="display: flex; gap: 8px; flex-shrink: 0;">
                        {move || (staged_count() > 0).then(|| view! {
                            <button class="btn btn-secondary" style="font-size: 11px;" on:click=move |_| staged.set(vec![])>"Reset"</button>
                        })}
                        <button class="btn btn-secondary" style="font-size: 12px;" on:click=move |_| on_close.run(())>"Close"</button>
                        <button class="btn btn-primary" style=move || format!("font-size: 12px; opacity: {};", if staged_count() == 0 { "0.4" } else { "1" })
                            disabled=move || staged_count() == 0 || saving.get() on:click=move |_| confirm_save.set(true)>
                            {move || {
                                let sc = staged_count();
                                if saving.get() {
                                    view! { <Icon name="Loader2" size=12.0 style=format!("{SPIN} display: inline; margin-right: 6px;") />"Saving…" }.into_any()
                                } else if sc > 0 {
                                    format!("Save {sc} Change{}", if sc > 1 { "s" } else { "" }).into_any()
                                } else {
                                    "Save Changes".into_any()
                                }
                            }}
                        </button>
                    </div>
                </div>
            </div>
        </div>
    }
}
