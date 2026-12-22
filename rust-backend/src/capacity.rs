//! Usable capacity of pools whose RAIDZ vdevs were expanded.
//!
//! ZFS converts raw to usable space with one ratio per vdev. It is derived from
//! 128K blocks at the width the vdev was *created* with and never changes, so
//! after `zpool attach` to a RAIDZ vdev `used` and `available` are too small.
//!
//! For those pools this module derives the real values per dataset:
//! * used: the logical size ZFS accounts exactly, divided by the compression ratio
//! * available: ZFS' own value (which already honours quotas, reservations and
//!   slop space), re-converted for the current vdev width and the block size and
//!   compression of the dataset. The pool value uses the mix of its datasets.
//!
//! Every other pool yields no entry, and callers keep showing the ZFS values.

use std::collections::HashMap;

use serde_json::Value;
use tracing::debug;

use crate::executor;

const DEFAULT_ASHIFT: u32 = 12;
const DEFAULT_BLOCK: f64 = 131_072.0;
const DATASET_PROPS: &str = "available,logicalused,logicalreferenced,refcompressratio,usedbyrefreservation,recordsize,volblocksize";

/// Corrected values in bytes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Usable {
    pub used: u64,
    pub available: u64,
    pub refer: u64,
}

/// Corrected values of the datasets and pools that need it, keyed by name.
#[derive(Debug, Default)]
pub struct Capacities {
    pools: HashMap<String, Usable>,
    datasets: HashMap<String, Usable>,
}

impl Capacities {
    /// Adds the corrected values to a `/pools` entry, leaving the ZFS values as they are.
    pub fn annotate_pool(&self, entry: &mut Value) {
        annotate(entry, &self.pools);
    }

    /// Adds the corrected values to a `/datasets` entry, leaving the ZFS values as they are.
    pub fn annotate_dataset(&self, entry: &mut Value) {
        annotate(entry, &self.datasets);
        if let Some(u) = lookup(entry, &self.datasets) {
            entry["usable_refer_bytes"] = u.refer.into();
        }
    }
}

fn lookup(entry: &Value, map: &HashMap<String, Usable>) -> Option<Usable> {
    map.get(entry["name"].as_str()?).copied()
}

fn annotate(entry: &mut Value, map: &HashMap<String, Usable>) {
    if let Some(u) = lookup(entry, map) {
        entry["usable_used_bytes"] = u.used.into();
        entry["usable_available_bytes"] = u.available.into();
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Vdev {
    name: String,
    /// `(width, parity)` of a RAIDZ vdev.
    raidz: Option<(u64, u64)>,
    ashift: u32,
    /// Raw free bytes.
    free: f64,
    /// Ratio ZFS uses to convert raw to usable bytes.
    zfs_ratio: f64,
}

#[derive(Debug, Default)]
struct Dataset {
    available: f64,
    logical_used: f64,
    logical_refer: f64,
    compress_ratio: f64,
    refreservation: f64,
    block: f64,
}

/// Reads the corrected capacities. Empty when no pool needs a correction or when
/// the installed ZFS does not report what is needed (JSON output needs 2.3).
pub async fn load() -> Capacities {
    let status = match executor::zpool_host(&["status", "-j", "--json-int"]).await {
        Ok(out) => out,
        Err(e) => {
            debug!("No JSON pool status, keeping ZFS capacity values: {e:?}");
            return Capacities::default();
        }
    };
    let mut pools = expanded_pools(&status);
    if pools.is_empty() {
        return Capacities::default();
    }
    for (pool, vdevs) in &mut pools {
        for vdev in vdevs.iter_mut().filter(|v| v.raidz.is_some()) {
            let args = ["get", "-H", "-p", "-o", "value", "ashift", pool, &vdev.name];
            if let Ok(out) = executor::zpool_host(&args).await {
                vdev.ashift = parse_ashift(&out);
            }
        }
    }
    let args = [
        "get",
        "-H",
        "-p",
        "-t",
        "filesystem,volume",
        "-o",
        "name,property,value",
        DATASET_PROPS,
    ];
    match executor::zfs(&args).await {
        Ok(out) => compute(&pools, &parse_datasets(&out)),
        Err(e) => {
            debug!("No dataset properties, keeping ZFS capacity values: {e:?}");
            Capacities::default()
        }
    }
}

fn parse_ashift(out: &str) -> u32 {
    out.trim()
        .parse()
        .ok()
        .filter(|a| (9..=16).contains(a))
        .unwrap_or(DEFAULT_ASHIFT)
}

/// The data vdevs of every pool with a completed RAIDZ expansion. A pool with a
/// vdev that cannot be interpreted is left out.
fn expanded_pools(status: &str) -> HashMap<String, Vec<Vdev>> {
    let Ok(root) = serde_json::from_str::<Value>(status) else {
        return HashMap::new();
    };
    let Some(pools) = root["pools"].as_object() else {
        return HashMap::new();
    };
    pools
        .iter()
        .filter(|(_, p)| p["raidz_expand_stats"]["state"] == "FINISHED")
        .filter_map(|(name, p)| {
            let vdevs = p["vdevs"][name]["vdevs"]
                .as_object()?
                .values()
                .filter(|v| v["class"].as_str().unwrap_or("normal") == "normal")
                .map(parse_vdev)
                .collect::<Option<Vec<_>>>()?;
            (!vdevs.is_empty()).then(|| (name.clone(), vdevs))
        })
        .collect()
}

fn parse_vdev(v: &Value) -> Option<Vdev> {
    let name = v["name"].as_str()?.to_string();
    let total = v["total_space"].as_f64()?;
    let usable = v["def_space"].as_f64()?;
    if total <= 0.0 || usable <= 0.0 {
        return None;
    }
    let raidz = if v["vdev_type"] == "raidz" {
        // "raidz2-0"
        let parity = name
            .strip_prefix("raidz")?
            .split('-')
            .next()?
            .parse()
            .ok()?;
        let width = v["vdevs"].as_object()?.len() as u64;
        if width <= parity {
            return None;
        }
        Some((width, parity))
    } else {
        None
    };
    Some(Vdev {
        name,
        raidz,
        ashift: DEFAULT_ASHIFT,
        free: (total - v["alloc_space"].as_f64()?).max(0.0),
        zfs_ratio: usable / total,
    })
}

fn parse_datasets(raw: &str) -> HashMap<String, Dataset> {
    let mut datasets: HashMap<String, Dataset> = HashMap::new();
    for line in raw.lines() {
        let mut cols = line.split('\t');
        let (Some(name), Some(prop), Some(value)) = (cols.next(), cols.next(), cols.next()) else {
            continue;
        };
        let d = datasets.entry(name.to_string()).or_default();
        // Properties that do not apply to the dataset type are "-".
        let Ok(n) = value.trim_end_matches('x').parse::<f64>() else {
            continue;
        };
        match prop {
            "available" => d.available = n,
            "logicalused" => d.logical_used = n,
            "logicalreferenced" => d.logical_refer = n,
            "refcompressratio" => d.compress_ratio = n,
            "usedbyrefreservation" => d.refreservation = n,
            "recordsize" | "volblocksize" => d.block = n,
            _ => {}
        }
    }
    for d in datasets.values_mut() {
        d.compress_ratio = d.compress_ratio.max(1.0);
        if d.block <= 0.0 {
            d.block = DEFAULT_BLOCK;
        }
    }
    datasets
}

/// Share of the raw space that holds data when a block of `size` bytes is
/// written to a RAIDZ vdev (same arithmetic as `vdev_raidz_psize_to_asize`).
fn raidz_efficiency(size: f64, width: u64, parity: u64, ashift: u32) -> f64 {
    let data = (size / f64::from(1u32 << ashift)).ceil().max(1.0) as u64;
    let with_parity = data + parity * data.div_ceil(width - parity);
    data as f64 / with_parity.next_multiple_of(parity + 1) as f64
}

/// Factor from ZFS-usable to really usable free bytes for blocks of `size` bytes.
fn correction(vdevs: &[Vdev], size: f64) -> f64 {
    let (mut real, mut zfs) = (0.0, 0.0);
    for v in vdevs {
        let ratio = match v.raidz {
            Some((width, parity)) => raidz_efficiency(size, width, parity, v.ashift),
            None => v.zfs_ratio,
        };
        real += v.free * ratio;
        zfs += v.free * v.zfs_ratio;
    }
    if zfs > 0.0 {
        real / zfs
    } else {
        1.0
    }
}

fn compute(pools: &HashMap<String, Vec<Vdev>>, datasets: &HashMap<String, Dataset>) -> Capacities {
    // `logicalused` includes the children: subtract them, so that each dataset is
    // converted with its own compression ratio.
    let mut children: HashMap<&str, f64> = HashMap::new();
    for (name, d) in datasets {
        if let Some((parent, _)) = name.rsplit_once('/') {
            *children.entry(parent).or_default() += d.logical_used;
        }
    }

    let mut used: HashMap<&str, f64> = HashMap::new();
    // Per pool: data bytes, and the same bytes in ZFS' free space terms.
    let mut mix: HashMap<&str, (f64, f64)> = HashMap::new();
    let mut result = Capacities::default();
    for (name, d) in datasets {
        let pool = name.split('/').next().unwrap_or(name);
        let Some(vdevs) = pools.get(pool) else {
            continue;
        };
        let factor = correction(vdevs, d.block / d.compress_ratio);
        let own_logical = d.logical_used - children.get(name.as_str()).copied().unwrap_or(0.0);
        let data = own_logical.max(0.0) / d.compress_ratio;
        let m = mix.entry(pool).or_default();
        m.0 += data;
        m.1 += data / factor;

        let own_used = data + d.refreservation * factor;
        let mut ancestor = Some(name.as_str());
        while let Some(a) = ancestor {
            *used.entry(a).or_default() += own_used;
            ancestor = a.rsplit_once('/').map(|(parent, _)| parent);
        }
        result.datasets.insert(
            name.clone(),
            Usable {
                used: 0,
                available: (d.available * factor) as u64,
                refer: (d.logical_refer / d.compress_ratio) as u64,
            },
        );
    }
    for (name, u) in &mut result.datasets {
        u.used = used.get(name.as_str()).copied().unwrap_or(0.0) as u64;
    }

    for (pool, vdevs) in pools {
        let (Some(root), Some(usable)) = (datasets.get(pool), result.datasets.get(pool)) else {
            continue;
        };
        let factor = match mix.get(pool.as_str()) {
            Some(&(data, zfs)) if zfs > 0.0 => data / zfs,
            _ => correction(vdevs, DEFAULT_BLOCK),
        };
        result.pools.insert(
            pool.clone(),
            Usable {
                available: (root.available * factor) as u64,
                ..*usable
            },
        );
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const TB: f64 = 1e12;

    /// Values of a real pool: RAIDZ2 created with 4 disks, expanded to 7.
    fn status(state: &str) -> String {
        let disks: serde_json::Map<String, Value> = (0..7)
            .map(|i| (format!("sd{i}"), json!({"vdev_type": "disk"})))
            .collect();
        json!({"pools": {"tank": {
            "raidz_expand_stats": {"state": state},
            "vdevs": {"tank": {"vdevs": {"raidz2-0": {
                "name": "raidz2-0", "vdev_type": "raidz", "class": "normal",
                "alloc_space": 89112798756864u64,
                "total_space": 195987947651072u64,
                "def_space": 94931662143488u64,
                "vdevs": disks
            }}}}
        }}})
        .to_string()
    }

    fn dataset(name: &str, avail: f64, logical: f64, ratio: &str, block: u64) -> String {
        format!(
            "{name}\tavailable\t{avail}\n{name}\tlogicalused\t{logical}\n\
             {name}\tlogicalreferenced\t{logical}\n{name}\trefcompressratio\t{ratio}\n\
             {name}\tusedbyrefreservation\t0\n{name}\trecordsize\t{block}\n\
             {name}\tvolblocksize\t-\n"
        )
    }

    fn close(actual: u64, expected: f64) {
        let diff = (actual as f64 - expected).abs() / expected;
        assert!(diff < 0.002, "{actual} is not close to {expected}");
    }

    #[test]
    fn efficiency_matches_zfs() {
        // 32 data + 32 parity + 2 padding; ZFS floors this to 248/512.
        assert_eq!(raidz_efficiency(131_072.0, 4, 2, 12), 32.0 / 66.0);
        assert_eq!(raidz_efficiency(131_072.0, 7, 2, 12), 32.0 / 48.0);
        assert_eq!(raidz_efficiency(1_048_576.0, 7, 2, 12), 256.0 / 360.0);
        assert_eq!(raidz_efficiency(4096.0, 7, 2, 12), 1.0 / 3.0);
        assert_eq!(raidz_efficiency(1.0, 3, 1, 12), 0.5);
    }

    #[test]
    fn real_pool_is_corrected() {
        let avail = 51.63 * TB;
        let raw = dataset("tank", avail, 63.45 * TB, "1.00", 131_072)
            + &dataset("tank/media", avail, 63.45 * TB, "1.00", 1_048_576);
        let c = compute(&expanded_pools(&status("FINISHED")), &parse_datasets(&raw));
        let pool = c.pools["tank"];
        close(pool.used, 63.45 * TB);
        close(pool.available, 75.8 * TB);
    }

    #[test]
    fn each_dataset_uses_its_own_block_size_and_compression() {
        let avail = 10.0 * TB;
        let raw = dataset("tank", avail, 7.0 * TB, "1.00", 131_072)
            + &dataset("tank/big", avail, 4.0 * TB, "1.00", 1_048_576)
            + &dataset("tank/small", avail, 3.0 * TB, "2.00", 131_072);
        let c = compute(&expanded_pools(&status("FINISHED")), &parse_datasets(&raw));
        let zfs_ratio = 94931662143488.0 / 195987947651072.0;
        close(c.datasets["tank/big"].used, 4.0 * TB);
        close(c.datasets["tank/small"].used, 1.5 * TB);
        close(
            c.datasets["tank/big"].available,
            avail / zfs_ratio * 256.0 / 360.0,
        );
        // 128K compressed 2:1 are 64K blocks: 16 data + 8 parity sectors.
        close(
            c.datasets["tank/small"].available,
            avail / zfs_ratio * 16.0 / 24.0,
        );
        // The pool sums its datasets and lies between the two for free space.
        close(c.datasets["tank"].used, 5.5 * TB);
        let pool = c.pools["tank"];
        close(pool.used, 5.5 * TB);
        assert!(pool.available < c.datasets["tank/big"].available);
        assert!(pool.available > c.datasets["tank/small"].available);
    }

    #[test]
    fn unwritten_refreservation_counts_as_used() {
        let raw = dataset("tank", TB, 0.0, "1.00", 131_072)
            + "tank/vol\tusedbyrefreservation\t1000000000000\ntank/vol\tvolblocksize\t16384\n";
        let c = compute(&expanded_pools(&status("FINISHED")), &parse_datasets(&raw));
        let zfs_ratio = 94931662143488.0 / 195987947651072.0;
        // 4 data + 2 parity sectors.
        close(c.pools["tank"].used, TB / zfs_ratio * 4.0 / 6.0);
    }

    #[test]
    fn other_pools_are_untouched() {
        assert!(expanded_pools(&status("SCANNING")).is_empty());
        assert!(expanded_pools("").is_empty());
        assert!(expanded_pools(r#"{"pools": {"tank": {"vdevs": {}}}}"#).is_empty());

        let raw = dataset("other", TB, TB, "1.00", 131_072);
        let c = compute(&expanded_pools(&status("FINISHED")), &parse_datasets(&raw));
        let mut entry = json!({"name": "other", "used_bytes": 1});
        c.annotate_pool(&mut entry);
        c.annotate_dataset(&mut entry);
        assert_eq!(entry, json!({"name": "other", "used_bytes": 1}));
    }

    #[test]
    fn mirrors_next_to_raidz_keep_their_ratio() {
        let mirror = Vdev {
            name: "mirror-1".into(),
            raidz: None,
            ashift: 12,
            free: 1.0,
            zfs_ratio: 1.0,
        };
        assert_eq!(correction(&[mirror], 1_048_576.0), 1.0);
    }

    #[test]
    fn ashift_falls_back_when_unknown() {
        assert_eq!(parse_ashift("13\n"), 13);
        assert_eq!(parse_ashift("0\n"), DEFAULT_ASHIFT);
        assert_eq!(parse_ashift("-\n"), DEFAULT_ASHIFT);
    }
}
