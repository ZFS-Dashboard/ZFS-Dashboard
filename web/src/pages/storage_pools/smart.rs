//! SMART data modal.

use super::helpers::*;
use crate::format::{format_bytes, to_fixed};
use crate::icons::Icon;
use crate::js::Jv;
use leptos::prelude::*;
use serde_json::Value;

const TILE_LBL: &str = "font-size: 9px; color: var(--text-muted); text-transform: uppercase; letter-spacing: 0.08em; margin-bottom: 5px;";

fn tile(border: String, label: &'static str, value: String, color: &'static str) -> impl IntoView {
    view! {
        <div style=format!("background: var(--bg-elevated); border: 1px solid {border}; border-radius: var(--radius); padding: 10px 12px; text-align: center;")>
            <div style=TILE_LBL>{label}</div>
            <div style=format!("font-family: var(--font-mono); font-size: 12px; font-weight: 700; color: {color};")>{value}</div>
        </div>
    }
}

fn smart_body(data: Value, enriched: Option<EnrichedDisk>) -> impl IntoView {
    let passed = data.path("smart_status.passed").as_bool();
    let temp = data.path("temperature.current").as_f64();
    let hours = data.path("power_on_time.hours").as_f64();
    let attrs = data
        .path("ata_smart_attributes.table")
        .as_array()
        .cloned()
        .unwrap_or_default();
    let model_name = data
        .os("model_name")
        .or_else(|| data.os("scsi_model_name"))
        .or_else(|| {
            enriched
                .as_ref()
                .and_then(|e| e.model_str().map(String::from))
        });
    let serial = data.os("serial_number").or_else(|| {
        enriched
            .as_ref()
            .and_then(|e| e.serial_str().map(String::from))
    });
    let firmware = data.os("firmware_version");
    let capacity = data.path("user_capacity.bytes").as_f64();
    let size_human = if capacity.is_some_and(|c| c != 0.0) {
        None
    } else {
        enriched
            .as_ref()
            .map(|e| e.size_human.clone())
            .filter(|s| !s.is_empty())
    };
    let is_standby = data.s("power_mode") == "standby";
    let is_online = !data.t("message") || is_standby;

    let zfs_state = data.os("zfs_disk_state");
    let in_pool = zfs_state.as_deref().is_some_and(|s| s != "NOT_IN_POOL");
    let zs = zfs_state.clone().unwrap_or_default();
    let zfs_healthy = zs == "ONLINE" || zs == "AVAIL";
    let zfs_warn = zs == "DEGRADED" || zs == "INUSE";
    let zfs_failed = in_pool && !zfs_healthy && !zfs_warn;
    let health_value = if in_pool {
        zs.clone()
    } else {
        match passed {
            Some(true) => "PASSED".into(),
            Some(false) => "FAILED".into(),
            None => "N/A".into(),
        }
    };
    let (health_color, health_border) = if zfs_healthy {
        ("var(--success)", "rgba(34,197,94,0.3)")
    } else if zfs_warn {
        ("var(--warning)", "rgba(245,158,11,0.3)")
    } else if zfs_failed {
        ("var(--danger)", "rgba(239,68,68,0.3)")
    } else if passed == Some(true) {
        ("var(--success)", "rgba(34,197,94,0.3)")
    } else if passed == Some(false) {
        ("var(--danger)", "rgba(239,68,68,0.3)")
    } else {
        ("var(--text-muted)", "var(--border)")
    };
    let temp_color = match temp {
        Some(t) if t > 0.0 => {
            if t > 55.0 {
                "var(--danger)"
            } else if t > 45.0 {
                "var(--warning)"
            } else {
                "var(--success)"
            }
        }
        _ => "var(--text-muted)",
    };
    let temp_str = match temp {
        Some(t) if t > 0.0 => format!("{}°C", crate::format::fmt_num(t)),
        _ => "N/A".into(),
    };
    let hours_str = match hours {
        Some(h) if h >= 8760.0 => format!("{}y", to_fixed(h / 8760.0, 1)),
        Some(h) => format!("{}d", to_fixed(h / 24.0, 0)),
        None => "N/A".into(),
    };
    let cap_str = match capacity {
        Some(c) => Some(format_bytes(c)),
        None => size_human,
    };
    let rows: Vec<(&'static str, String)> = [
        ("Model", model_name.clone()),
        ("Serial", serial.clone()),
        ("Firmware", firmware.clone()),
        ("Capacity", cap_str.filter(|s| !s.is_empty())),
    ]
    .into_iter()
    .filter_map(|(l, v)| v.map(|v| (l, v)))
    .collect();
    let n_rows = rows.len();
    let no_identity = model_name.is_none()
        && serial.is_none()
        && firmware.is_none()
        && !capacity.is_some_and(|c| c != 0.0);

    view! {
        <div style="display: flex; flex-direction: column; gap: 12px;">
            <div style="display: grid; grid-template-columns: repeat(4, 1fr); gap: 8px;">
                {tile(health_border.to_string(), "Health", health_value, health_color)}
                <div style=format!("background: var(--bg-elevated); border: 1px solid {}; border-radius: var(--radius); padding: 10px 12px; text-align: center;", if is_online { "rgba(34,197,94,0.3)" } else { "var(--border)" })>
                    <div style=TILE_LBL>"Status"</div>
                    <div style=format!("font-family: var(--font-mono); font-size: 12px; font-weight: 700; color: {};", if is_standby { "var(--accent)" } else if is_online { "var(--success)" } else { "var(--danger)" })>
                        {if is_standby { "STANDBY" } else if is_online { "ONLINE" } else { "OFFLINE" }}
                    </div>
                    {is_standby.then(|| view! { <div style="font-size: 9px; color: var(--text-muted); margin-top: 3px;">"Spun down"</div> })}
                </div>
                {tile(if temp.is_some_and(|t| t > 45.0) { "rgba(245,158,11,0.3)" } else { "var(--border)" }.to_string(), "Temp", temp_str, temp_color)}
                {tile("var(--border)".to_string(), "Power-On", hours_str, "var(--text-primary)")}
            </div>
            <div style="background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius); overflow: hidden;">
                {rows.into_iter().enumerate().map(|(i, (label, value))| view! {
                    <div style=format!("display: flex; justify-content: space-between; align-items: center; padding: 8px 14px; border-bottom: {};", if i + 1 < n_rows { "1px solid var(--border)" } else { "none" })>
                        <span style="font-size: 10px; color: var(--text-muted); text-transform: uppercase; letter-spacing: 0.07em; flex-shrink: 0;">{label}</span>
                        <span style="font-family: var(--font-mono); font-size: 12px; color: var(--text-primary); font-weight: 600; text-align: right; word-break: break-all;">{value}</span>
                    </div>
                }).collect_view()}
                {no_identity.then(|| view! {
                    <div style="padding: 12px 14px; font-size: 12px; color: var(--text-muted); text-align: center;">"No device identity data available"</div>
                })}
            </div>
            {(!attrs.is_empty()).then(|| view! {
                <div>
                    <div style="font-size: 10px; color: var(--text-muted); text-transform: uppercase; letter-spacing: 0.08em; margin-bottom: 6px;">"Attributes"</div>
                    <div style="max-height: 200px; overflow-y: auto; display: flex; flex-direction: column; gap: 2px;">
                        {attrs.into_iter().map(|a| {
                            let low = a.n("thresh") > 0.0 && a.n("value") <= a.n("thresh");
                            let raw = a.path("raw.value");
                            let val = if raw.is_nullish() { crate::js::js_string(a.g("value")) } else { crate::js::js_string(raw) };
                            view! {
                                <div style="display: flex; justify-content: space-between; padding: 5px 10px; background: var(--bg-elevated); border-radius: var(--radius-sm);">
                                    <span style="font-size: 11px; color: var(--text-secondary);">{a.s("name")}</span>
                                    <span style=format!("font-family: var(--font-mono); font-size: 11px; color: {}; font-weight: 600;", if low { "var(--danger)" } else { "var(--text-muted)" })>{val}</span>
                                </div>
                            }
                        }).collect_view()}
                    </div>
                </div>
            })}
        </div>
    }
}

#[component]
pub fn SmartModal(device: String, #[prop(into)] on_close: Callback<()>) -> impl IntoView {
    let data = RwSignal::new(None::<Value>);
    let enriched = RwSignal::new(None::<EnrichedDisk>);
    let loading = RwSignal::new(true);
    let short = strip_dev(&device).to_string();
    {
        let device = device.clone();
        let short = short.clone();
        leptos::task::spawn_local(async move {
            let (smart, disks) = futures::join!(
                crate::api::get_smart_data(&device),
                crate::api::get_enriched_disks()
            );
            data.set(smart.ok().filter(|v| !v.is_null()));
            if let Ok(res) = disks {
                enriched.set(
                    EnrichedDisk::list(&res)
                        .into_iter()
                        .find(|d| d.name == short),
                );
            }
            loading.set(false);
        });
    }
    view! {
        <div class="modal-overlay" style=OVERLAY on:click=move |_| on_close.run(())>
            <div class="modal-box" style=format!("{BOX} max-width: 520px; max-height: 85vh; overflow-y: auto;") on:click=|e| e.stop_propagation()>
                <div style="display: flex; align-items: center; justify-content: space-between; margin-bottom: 16px;">
                    <div>
                        <h4 style=TITLE>"SMART Data"</h4>
                        <p style="font-family: var(--font-mono); font-size: 11px; color: var(--text-muted); margin-top: 3px;">"/dev/"{short}</p>
                    </div>
                    <button on:click=move |_| on_close.run(()) style=CLOSE_BTN><Icon name="X" size=16.0 /></button>
                </div>
                {move || {
                    if loading.get() {
                        view! {
                            <div style="display: flex; align-items: center; gap: 10px; padding: 32px 0; justify-content: center; color: var(--text-muted);">
                                <Icon name="Loader2" size=16.0 style=SPIN />
                                <span style="font-size: 12px;">"Reading SMART data…"</span>
                            </div>
                        }.into_any()
                    } else if let Some(d) = data.get() {
                        smart_body(d, enriched.get()).into_any()
                    } else {
                        view! { <p style="text-align: center; color: var(--text-muted); font-size: 12px; padding: 24px 0;">"No SMART data available"</p> }.into_any()
                    }
                }}
            </div>
        </div>
    }
}
