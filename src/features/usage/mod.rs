//! Remembers how often launcher entries are used, to rank them higher.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

const DAY: u64 = 24 * 60 * 60;
const MAX_ENTRIES: usize = 300;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Usage {
    count: u32,
    /// Unix time in seconds.
    last_used: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageStats {
    #[serde(default)]
    entries: BTreeMap<String, Usage>,
}

impl UsageStats {
    pub fn record(&mut self, key: &str, now: u64) {
        let entry = self.entries.entry(key.to_lowercase()).or_insert(Usage {
            count: 0,
            last_used: now,
        });
        entry.count = entry.count.saturating_add(1);
        entry.last_used = now;
        if self.entries.len() > MAX_ENTRIES {
            let oldest = self
                .entries
                .iter()
                .min_by_key(|(_, usage)| usage.last_used)
                .map(|(key, _)| key.clone());
            if let Some(key) = oldest {
                self.entries.remove(&key);
            }
        }
    }

    /// Bonus on the fuzzy score: grows slowly with use and fades when an entry is abandoned.
    pub fn bonus(&self, key: &str, now: u64) -> u32 {
        let Some(usage) = self.entries.get(&key.to_lowercase()) else {
            return 0;
        };
        let weight = match now.saturating_sub(usage.last_used) / DAY {
            0..=2 => 16.0,
            3..=13 => 11.0,
            14..=59 => 6.0,
            _ => 2.0,
        };
        (f64::from(usage.count).ln_1p() * weight).round() as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frequent_and_recent_entries_rank_higher_and_keys_ignore_case() {
        let mut stats = UsageStats::default();
        let now = 1_000 * DAY;
        for _ in 0..10 {
            stats.record("C:\\Apps\\Code.lnk", now);
        }
        stats.record("rare", now);
        stats.record("old", now - 90 * DAY);

        assert!(stats.bonus("c:\\apps\\code.LNK", now) > stats.bonus("rare", now));
        assert!(stats.bonus("rare", now) > stats.bonus("old", now));
        assert_eq!(stats.bonus("never", now), 0);

        let text = toml::to_string(&stats).unwrap();
        assert_eq!(toml::from_str::<UsageStats>(&text).unwrap(), stats);
    }

    #[test]
    fn the_least_recently_used_entry_is_dropped_when_full() {
        let mut stats = UsageStats::default();
        for i in 0..=MAX_ENTRIES as u64 {
            stats.record(&format!("app{i}"), i);
        }
        assert_eq!(stats.entries.len(), MAX_ENTRIES);
        assert_eq!(stats.bonus("app0", 0), 0);
        assert!(stats.bonus("app1", 1) > 0);
    }
}
