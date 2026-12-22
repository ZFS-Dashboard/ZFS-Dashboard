//! Global application state shared by all pages.
//!
//! The old React `App` held this state and passed it down as props; here it is
//! provided once through the Leptos context (`use_app()`), which keeps the page
//! signatures simple while the data flow stays the same.

use crate::types::{CurrentStats, StatPoint, ZfsDataset, ZfsLog, ZfsPool};
use leptos::prelude::*;
use serde_json::Value;

const UNITS_KEY: &str = "zfs_size_units";

#[derive(Clone, Copy)]
pub struct AppState {
    pub pools: RwSignal<Vec<ZfsPool>>,
    pub datasets: RwSignal<Vec<ZfsDataset>>,
    /// Volumes with `used`/`avail`/`volsize`/`refer` already formatted.
    pub volumes: RwSignal<Vec<Value>>,
    pub snapshots: RwSignal<Vec<Value>>,
    pub total_capacity: RwSignal<f64>,
    pub total_used_storage: RwSignal<f64>,
    pub total_raw_capacity: RwSignal<f64>,
    pub total_raw_used: RwSignal<f64>,
    /// Session history from the 1-second live metrics loop (max 300 points).
    pub stats: RwSignal<Vec<StatPoint>>,
    pub live_metrics: RwSignal<Option<Value>>,
    pub server_time_offset_ms: RwSignal<f64>,
    pub system_stats: RwSignal<Option<Value>>,
    pub health_data: RwSignal<Option<Value>>,
    pub logs: RwSignal<Vec<ZfsLog>>,
    pub sys_notifications: RwSignal<Vec<Value>>,
    pub loading: RwSignal<bool>,
    pub selected_pool: RwSignal<String>,
    pub is_default_password: RwSignal<bool>,
    /// Incrementing this triggers `fetchData()` (the old `onRefresh` prop).
    pub refresh_tick: RwSignal<u64>,
    /// Sizes in TB (powers of 1000) instead of TiB (powers of 1024).
    pub decimal_units: RwSignal<bool>,
}

impl AppState {
    pub fn new() -> Self {
        let decimal_units = crate::dom::ls_get(UNITS_KEY).as_deref() == Some("decimal");
        crate::format::set_decimal_units(decimal_units);
        Self {
            pools: RwSignal::new(vec![]),
            datasets: RwSignal::new(vec![]),
            volumes: RwSignal::new(vec![]),
            snapshots: RwSignal::new(vec![]),
            total_capacity: RwSignal::new(0.0),
            total_used_storage: RwSignal::new(0.0),
            total_raw_capacity: RwSignal::new(0.0),
            total_raw_used: RwSignal::new(0.0),
            stats: RwSignal::new(vec![]),
            live_metrics: RwSignal::new(None),
            server_time_offset_ms: RwSignal::new(0.0),
            system_stats: RwSignal::new(None),
            health_data: RwSignal::new(None),
            logs: RwSignal::new(vec![]),
            sys_notifications: RwSignal::new(vec![]),
            loading: RwSignal::new(true),
            selected_pool: RwSignal::new(
                crate::dom::ls_get("zfs_default_pool").unwrap_or_default(),
            ),
            is_default_password: RwSignal::new(false),
            refresh_tick: RwSignal::new(0),
            decimal_units: RwSignal::new(decimal_units),
        }
    }

    /// `onRefresh()` — re-fetch pools, datasets, snapshots, … now.
    pub fn refresh(&self) {
        self.refresh_tick.update(|t| *t += 1);
    }

    /// Selects and remembers the size units. The main view re-mounts on this
    /// signal, and the refresh re-formats the sizes stored in the state.
    pub fn select_units(&self, decimal: bool) {
        if self.decimal_units.get_untracked() == decimal {
            return;
        }
        crate::dom::ls_set(UNITS_KEY, if decimal { "decimal" } else { "binary" });
        crate::format::set_decimal_units(decimal);
        self.refresh();
        self.decimal_units.set(decimal);
    }

    /// `onSelectPool(name)` — select and remember the default pool.
    pub fn select_pool(&self, name: &str) {
        self.selected_pool.set(name.to_string());
        crate::dom::ls_set("zfs_default_pool", name);
    }

    /// `currentStats`: live values, falling back to the last session sample.
    pub fn current_stats(&self) -> CurrentStats {
        use crate::js::Jv;
        let live = self.live_metrics.get();
        let last = self.stats.with(|s| s.last().cloned());
        let lv = |k: &str| live.as_ref().and_then(|m| m.on(k));
        let lf = |f: fn(&StatPoint) -> f64| last.as_ref().map(f);
        let iops_live = lv("read_iops").unwrap_or(0.0) + lv("write_iops").unwrap_or(0.0);
        CurrentStats {
            read: lv("read_bw_mb").or(lf(|p| p.read)).unwrap_or(0.0),
            write: lv("write_bw_mb").or(lf(|p| p.write)).unwrap_or(0.0),
            iops: if iops_live != 0.0 {
                iops_live
            } else {
                lf(|p| p.iops).unwrap_or(0.0)
            },
            read_iops: lv("read_iops").or(lf(|p| p.read_iops)).unwrap_or(0.0),
            write_iops: lv("write_iops").or(lf(|p| p.write_iops)).unwrap_or(0.0),
            cpu: lv("cpu_percent").or(lf(|p| p.cpu)).unwrap_or(0.0),
            arc_hit: lv("arc_hit_ratio").or(lf(|p| p.arc_hit)).unwrap_or(0.0),
        }
    }

    /// `systemStats?.zfs_version`
    pub fn zfs_version(&self) -> Option<String> {
        use crate::js::Jv;
        self.system_stats.get().and_then(|s| s.os("zfs_version"))
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

/// Access the global application state.
pub fn use_app() -> AppState {
    expect_context::<AppState>()
}

/// Breakpoints used throughout the UI (mobile < 768 ≤ tablet < 1200 ≤ desktop).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Breakpoint {
    Mobile,
    Tablet,
    Desktop,
}

pub fn breakpoint_for_width(w: f64) -> Breakpoint {
    if w < 768.0 {
        Breakpoint::Mobile
    } else if w < 1200.0 {
        Breakpoint::Tablet
    } else {
        Breakpoint::Desktop
    }
}

/// Reactive window width (updated on `resize`), provided once by the App.
#[derive(Clone, Copy)]
pub struct WindowSize {
    pub width: RwSignal<f64>,
}

pub fn use_window_width() -> Signal<f64> {
    let ws = expect_context::<WindowSize>();
    ws.width.into()
}

/// `useBreakpoint()`
pub fn use_breakpoint() -> Signal<Breakpoint> {
    let w = use_window_width();
    Signal::derive(move || breakpoint_for_width(w.get()))
}

/// `useIsMobile()`
pub fn use_is_mobile() -> Signal<bool> {
    let bp = use_breakpoint();
    Signal::derive(move || bp.get() == Breakpoint::Mobile)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breakpoints() {
        assert_eq!(breakpoint_for_width(767.0), Breakpoint::Mobile);
        assert_eq!(breakpoint_for_width(768.0), Breakpoint::Tablet);
        assert_eq!(breakpoint_for_width(1199.0), Breakpoint::Tablet);
        assert_eq!(breakpoint_for_width(1200.0), Breakpoint::Desktop);
    }
}
