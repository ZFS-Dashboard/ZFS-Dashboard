//! "Disk Spindown" section of the pool settings panel (port of
//! `DiskSpindownSettings` from PR #40).

use super::helpers::{LABEL, SELECT};
use crate::icons::Icon;
use crate::js::Jv;
use leptos::prelude::*;
use serde_json::Value;

pub const SPINDOWN_MINUTES: [u32; 11] = [5, 10, 15, 20, 30, 60, 90, 120, 180, 240, 300];
pub const SPINDOWN_DEFAULT_MINUTES: u32 = 20;

/// "20 minutes", "1 hour", "1.5 hours", "3 hours".
pub fn format_spindown_minutes(m: u32) -> String {
    if m < 60 {
        return format!("{m} minutes");
    }
    if m == 60 {
        return "1 hour".into();
    }
    let h = m as f64 / 60.0;
    if h.fract() == 0.0 {
        format!("{} hours", h as u32)
    } else {
        format!("{} hours", crate::format::to_fixed(h, 1))
    }
}

/// (label, color) for a disk's power state.
pub fn power_state_info(state: &str) -> (&'static str, &'static str) {
    match state {
        "sleeping" => ("Sleeping (spun down)", "var(--success)"),
        "standby" => ("Standby (spun down)", "var(--success)"),
        "active/idle" => ("Active / idle", "var(--accent)"),
        _ => ("Unknown (cannot verify)", "var(--text-muted)"),
    }
}

/// Select options: the presets, plus a non-preset current value (sorted).
pub fn spindown_options(minutes: u32) -> Vec<u32> {
    let mut o = SPINDOWN_MINUTES.to_vec();
    if minutes != 0 && !o.contains(&minutes) {
        o.push(minutes);
        o.sort_unstable();
    }
    o
}

#[component]
pub fn DiskSpindownSettings(
    #[prop(into)] minutes: Signal<u32>,
    #[prop(into)] on_change: Callback<u32>,
    /// `GET /pools/:name/spindown` response.
    #[prop(into)]
    info: Signal<Option<Value>>,
    #[prop(into)] load_error: Signal<Option<String>>,
    #[prop(into)] refreshing: Signal<bool>,
    #[prop(into)] on_refresh: Callback<()>,
) -> impl IntoView {
    let enabled = move || minutes.get() > 0;

    let toggle_style = move || {
        let on = enabled();
        let err = load_error.with(|e| e.is_some());
        format!(
            "width: 44px; height: 22px; border-radius: 11px; flex-shrink: 0; background: {}; border: 1px solid {}; position: relative; cursor: {}; transition: all 0.2s; opacity: {};",
            if on { "var(--success)" } else { "var(--bg-elevated)" },
            if on { "var(--success)" } else { "var(--border)" },
            if err { "not-allowed" } else { "pointer" },
            if err { "0.5" } else { "1" },
        )
    };

    let disk_list = move || {
        let info = info.get()?;
        let disks = info.arr("disks");
        let rows = if disks.is_empty() {
            view! {
                <div style="font-size: 11px; color: var(--text-muted); font-family: var(--font-ui);">"No disks found for this pool"</div>
            }
            .into_any()
        } else {
            view! {
                <div style="display: flex; flex-direction: column; gap: 4px;">
                    {disks.into_iter().map(|d| {
                        let supported = d.t("supported");
                        let (label, color) = if supported {
                            power_state_info(&d.s("power_state"))
                        } else {
                            ("Not supported", "var(--text-muted)")
                        };
                        let err_color = if supported { "var(--danger)" } else { "var(--text-muted)" };
                        view! {
                            <div style="background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius-sm); padding: 6px 10px;">
                                <div style="display: flex; align-items: center; gap: 8px;">
                                    <span style="font-family: var(--font-mono); font-size: 11px; font-weight: 600; color: var(--text-primary);">{d.s("name")}</span>
                                    <span style="font-size: 9px; font-weight: 700; font-family: var(--font-mono); letter-spacing: 0.06em; color: var(--text-muted); border: 1px solid var(--border); border-radius: 3px; padding: 0 5px;">
                                        {if d.t("rotational") { "HDD" } else { "SSD" }}
                                    </span>
                                    <span style=format!("margin-left: auto; display: flex; align-items: center; gap: 6px; font-size: 11px; color: {color}; font-family: var(--font-ui);")>
                                        <span style=format!("width: 7px; height: 7px; border-radius: 50%; background: {color}; flex-shrink: 0;") />
                                        {label}
                                    </span>
                                </div>
                                {d.t("pending").then(|| view! {
                                    <div style="font-size: 10px; color: var(--text-muted); font-family: var(--font-ui); margin-top: 4px;">
                                        "pending (applies when disk wakes)"
                                    </div>
                                })}
                                {d.os("error").map(|e| view! {
                                    <div style=format!("font-size: 10px; color: {err_color}; font-family: var(--font-mono); margin-top: 4px; word-break: break-word;")>{e}</div>
                                })}
                            </div>
                        }
                    }).collect_view()}
                </div>
            }
            .into_any()
        };
        Some(view! {
            <div style="margin-top: 12px;">
                <div style="display: flex; align-items: center; justify-content: space-between; margin-bottom: 6px;">
                    <span style="font-size: 10px; font-weight: 600; letter-spacing: 0.06em; text-transform: uppercase; color: var(--text-muted); font-family: var(--font-ui);">
                        "Disk power state"
                    </span>
                    <button
                        on:click=move |_| on_refresh.run(())
                        disabled=move || refreshing.get()
                        title="Refresh power states"
                        style=move || format!("background: none; border: none; cursor: {}; color: var(--text-muted); padding: 2px; display: flex; align-items: center;", if refreshing.get() { "default" } else { "pointer" })
                    >
                        <Icon name="RefreshCw" size=12.0 style=Signal::derive(move || if refreshing.get() { "animation: spin 1s linear infinite".to_string() } else { String::new() }) />
                    </button>
                </div>
                {rows}
            </div>
        })
    };

    view! {
        <div style="padding-bottom: 16px;">
            <div style="display: flex; align-items: center; justify-content: space-between; margin-bottom: 12px;">
                <div>
                    <div style=move || format!("font-size: 13px; font-weight: 600; color: {}; font-family: var(--font-ui);", if enabled() { "var(--accent)" } else { "var(--text-primary)" })>
                        "Spin Down Idle Disks"
                    </div>
                    <div style="font-size: 11px; color: var(--text-muted); font-family: var(--font-ui); margin-top: 2px; line-height: 1.5; padding-right: 12px;">
                        "Idle time after which this pool's HDDs spin down (hdparm -S). SSDs are skipped. Frequent pool access will keep the disks awake."
                    </div>
                    <div style="font-size: 11px; color: var(--text-muted); font-family: var(--font-ui); margin-top: 4px; line-height: 1.5; padding-right: 12px;">
                        "Disks only spin down when nothing writes to the pool — snapshots, scrubs, Docker/VMs or atime updates wake them."
                    </div>
                </div>
                <button
                    on:click=move |_| on_change.run(if enabled() { 0 } else { SPINDOWN_DEFAULT_MINUTES })
                    disabled=move || load_error.with(|e| e.is_some())
                    style=toggle_style
                >
                    <div style=move || format!("position: absolute; top: 2px; left: {}px; width: 16px; height: 16px; border-radius: 8px; background: #fff; transition: left 0.2s;", if enabled() { 22 } else { 2 }) />
                </button>
            </div>

            {move || load_error.get().map(|e| view! {
                <div style="font-size: 11px; color: var(--danger); font-family: var(--font-ui); margin-bottom: 8px;">
                    {format!("Spindown status unavailable: {e}")}
                </div>
            })}

            {move || info.get().filter(|i| !i.t("hdparm_available")).map(|_| view! {
                <div style="background: rgba(234,179,8,0.06); border: 1px solid rgba(234,179,8,0.25); border-radius: var(--radius-sm); padding: 10px 12px; margin-bottom: 10px; display: flex; gap: 8px; align-items: flex-start;">
                    <Icon name="AlertTriangle" size=15.0 style="color: var(--warning); flex-shrink: 0; margin-top: 1px;" />
                    <span style="font-size: 11px; color: var(--warning); font-family: var(--font-ui); line-height: 1.4;">
                        <strong>"hdparm not available"</strong>" in the backend environment. Spindown cannot be applied."
                    </span>
                </div>
            })}

            {move || {
                let warnings = info.get().map(|i| i.arr("warnings")).unwrap_or_default();
                (!warnings.is_empty()).then(|| view! {
                    <div style="display: flex; flex-direction: column; gap: 4px; margin-bottom: 8px;">
                        {warnings.into_iter().map(|w| view! {
                            <div style="display: flex; gap: 6px; align-items: flex-start; font-size: 11px; color: var(--warning); font-family: var(--font-ui); line-height: 1.4;">
                                <Icon name="AlertTriangle" size=12.0 style="flex-shrink: 0; margin-top: 2px;" />
                                <span>{crate::js::js_string(&w)}</span>
                            </div>
                        }).collect_view()}
                    </div>
                })
            }}

            {move || enabled().then(|| view! {
                <div class="fx-expand" style="overflow: hidden;">
                    <div style="background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius); padding: 12px 16px; margin-top: 8px;">
                        <label style=LABEL>"Spin down after"</label>
                        <select style=SELECT
                            prop:value=move || minutes.get().to_string()
                            on:change=move |e| on_change.run(event_target_value(&e).parse().unwrap_or(SPINDOWN_DEFAULT_MINUTES))>
                            {move || spindown_options(minutes.get()).into_iter().map(|m| view! {
                                <option value=m.to_string() selected=move || minutes.get() == m>{format_spindown_minutes(m)}</option>
                            }).collect_view()}
                        </select>
                    </div>
                </div>
            })}

            {disk_list}
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minutes_formatting_matches_pr() {
        assert_eq!(format_spindown_minutes(5), "5 minutes");
        assert_eq!(format_spindown_minutes(60), "1 hour");
        assert_eq!(format_spindown_minutes(90), "1.5 hours");
        assert_eq!(format_spindown_minutes(120), "2 hours");
        assert_eq!(format_spindown_minutes(300), "5 hours");
    }

    #[test]
    fn options_include_custom_value_sorted() {
        assert_eq!(spindown_options(0).len(), 11);
        assert_eq!(spindown_options(20).len(), 11);
        let o = spindown_options(45);
        assert_eq!(o.len(), 12);
        assert!(o.windows(2).all(|w| w[0] < w[1]));
        assert!(o.contains(&45));
    }

    #[test]
    fn power_states() {
        assert_eq!(power_state_info("standby").0, "Standby (spun down)");
        assert_eq!(power_state_info("sleeping").0, "Sleeping (spun down)");
        assert_eq!(power_state_info("active/idle").1, "var(--accent)");
        assert_eq!(power_state_info("weird").0, "Unknown (cannot verify)");
    }
}
