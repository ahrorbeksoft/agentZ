//! What the Memory row shows (`design/december-26`, topic 9 C): the share in use, "72%", and
//! with swap in use its amount, "94% + 3.1 GB", the bar going on into it in a dimmer tone.

use agentz_protocol::machine_load::MachineLoad;

use super::storage::percent_of;
use crate::sizes::format_size;

/// Where a full memory ends on the bar once swap goes on after it, so the rest of the bar has
/// room for swap up to 43% of the memory; more fills it. Both are to one scale.
const MEMORY_SHARE_WITH_SWAP: f32 = 0.7;
const GIB: f64 = (1u64 << 30) as f64;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct MemorySummary {
    pub(super) value: String,
    /// The memory in use, as a share of the bar.
    pub(super) fill: f32,
    /// The swap in use, to the memory's scale; `None` with none.
    pub(super) swap: Option<f32>,
}

/// The swap in use as the row says it, always in GB: "3.1 GB", "12 GB". `None` where that
/// would say 0.0 GB.
fn swap_amount(bytes: u64) -> Option<String> {
    let gigabytes = bytes as f64 / GIB;
    let tenths = (gigabytes * 10.).round();
    if tenths < 1. {
        None
    } else if tenths < 100. {
        Some(format!("{:.1} GB", tenths / 10.))
    } else {
        Some(format!("{gigabytes:.0} GB"))
    }
}

/// `None` when the machine's memory couldn't be read.
pub(super) fn summarize_memory(load: &MachineLoad) -> Option<MemorySummary> {
    if load.total_memory_bytes == 0 {
        return None;
    }
    let total = load.total_memory_bytes as f64;
    let used = used_memory(load) as f64 / total;
    let percent = percent_of(used);
    let Some(swap) = swap_amount(load.used_swap_bytes) else {
        return Some(MemorySummary {
            value: format!("{percent}%"),
            fill: used as f32,
            swap: None,
        });
    };
    Some(MemorySummary {
        value: format!("{percent}% + {swap}"),
        fill: used as f32 * MEMORY_SHARE_WITH_SWAP,
        swap: Some((load.used_swap_bytes as f64 / total) as f32 * MEMORY_SHARE_WITH_SWAP),
    })
}

fn used_memory(load: &MachineLoad) -> u64 {
    load.total_memory_bytes
        .saturating_sub(load.available_memory_bytes)
}

/// The amounts, which only the tooltip has: "24 GB of 62 GB used", "38 GB available" and
/// "3.1 GB of swap used".
pub(super) fn memory_amounts(load: &MachineLoad) -> Vec<String> {
    let mut amounts = vec![
        format!(
            "{} of {} used",
            format_size(used_memory(load)),
            format_size(load.total_memory_bytes)
        ),
        format!("{} available", format_size(load.available_memory_bytes)),
    ];
    if load.used_swap_bytes > 0 {
        amounts.push(format!(
            "{} of swap used",
            format_size(load.used_swap_bytes)
        ));
    }
    amounts
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1 << 30;

    fn summary(used_tenths: u64, swap: u64) -> MemorySummary {
        let total = 8 * GB;
        summarize_memory(&MachineLoad {
            total_memory_bytes: total,
            available_memory_bytes: total - total * used_tenths / 10,
            used_swap_bytes: swap,
            ..MachineLoad::default()
        })
        .expect("the memory")
    }

    #[test]
    fn swap_goes_on_after_the_memory_to_one_scale() {
        // Without swap in use the bar is the memory's alone, as long as its percentage.
        let alone = summary(9, 0);
        assert_eq!(alone.value, "90%");
        assert!((alone.fill - 0.9).abs() < 0.001, "{alone:?}");
        assert_eq!(alone.swap, None);
        // 2 GB of swap is a quarter of 8 GB, at the memory's 70% of the bar.
        let with_swap = summary(9, 2 * GB);
        assert_eq!(with_swap.value, "90% + 2.0 GB");
        assert!((with_swap.fill - 0.63).abs() < 0.001, "{with_swap:?}");
        let swap = with_swap.swap.expect("the swap");
        assert!((swap - 0.175).abs() < 0.001, "{with_swap:?}");
        assert_eq!(summarize_memory(&MachineLoad::default()), None);
    }

    #[test]
    fn swap_reads_in_gigabytes_and_only_once_there_is_some() {
        let megabytes = |count: u64| swap_amount(count << 20);
        assert_eq!(megabytes(0), None);
        assert_eq!(megabytes(50), None, "0.0 GB says nothing");
        assert_eq!(megabytes(410).as_deref(), Some("0.4 GB"));
        assert_eq!(megabytes(3_174).as_deref(), Some("3.1 GB"));
        assert_eq!(megabytes(9 * 1_024 + 1_000).as_deref(), Some("10 GB"));
        assert_eq!(megabytes(12_700).as_deref(), Some("12 GB"));
    }
}
