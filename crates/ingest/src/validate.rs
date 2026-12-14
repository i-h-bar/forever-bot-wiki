//! Validating an assembled catalog before it is written (spec section 9).

use std::collections::HashSet;

use wowbot_domain::{CatalogData, RowCounts, SourceRef, StatsSource};

/// Switches for validation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ValidationOptions {
    /// Skip the ±10% row count comparison with the previous run.
    pub skip_count_check: bool,
}

/// One broken rule.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ValidationError {
    /// A table's row count moved more than 10% since the last run.
    #[error("{table} rows changed from {previous} to {current} (more than 10%)")]
    CountChanged {
        /// Table.
        table: String,
        /// Previous count.
        previous: u64,
        /// Current count.
        current: u64,
    },
    /// A first run has fewer rows than expected.
    #[error("{table} has {current} rows, fewer than the {floor} expected")]
    BelowFloor {
        /// Table.
        table: &'static str,
        /// Minimum.
        floor: u64,
        /// Current count.
        current: u64,
    },
    /// Too many NPC item sources name unknown NPCs.
    #[error("only {:.1}% of NPC item sources name a known NPC (need 95%)", fraction_ok * 100.0)]
    DanglingNpcSources {
        /// Fraction that name a known NPC.
        fraction_ok: f64,
    },
    /// Too few equippable items have stats.
    #[error("only {:.1}% of equippable items have stats (need 85%)", fraction * 100.0)]
    LowStatsCoverage {
        /// Fraction with stats.
        fraction: f64,
    },
}

const FLOORS: [(&str, u64); 4] = [
    ("item", 10_000),
    ("npc", 10_000),
    ("quest", 4_000),
    ("spawn", 50_000),
];

#[expect(clippy::cast_precision_loss, reason = "row counts are far below 2^52")]
fn fraction(part: usize, whole: usize) -> f64 {
    part as f64 / whole as f64
}

/// Checks the catalog, returning every broken rule.
///
/// # Errors
/// Every [`ValidationError`] found, in rule order.
pub fn validate(
    data: &CatalogData,
    previous: Option<&RowCounts>,
    opts: ValidationOptions,
) -> Result<(), Vec<ValidationError>> {
    let mut errors = Vec::new();
    let current = data.counts();
    match previous {
        Some(prev) if !opts.skip_count_check => {
            for (table, &before) in prev.0.iter().filter(|(_, n)| **n > 0) {
                let now = current.get(table);
                if before.abs_diff(now).saturating_mul(10) > before {
                    errors.push(ValidationError::CountChanged {
                        table: table.clone(),
                        previous: before,
                        current: now,
                    });
                }
            }
        }
        Some(_) => {}
        None => {
            for (table, floor) in FLOORS {
                let now = current.get(table);
                if now < floor {
                    errors.push(ValidationError::BelowFloor {
                        table,
                        floor,
                        current: now,
                    });
                }
            }
        }
    }

    let npcs: HashSet<_> = data.npcs.iter().map(|n| n.id).collect();
    let (total, known) = data
        .item_sources
        .iter()
        .filter_map(|s| match s.from {
            SourceRef::Npc(id) => Some(npcs.contains(&id)),
            _ => None,
        })
        .fold((0_usize, 0_usize), |(t, k), ok| {
            (t + 1, k + usize::from(ok))
        });
    if total > 0 && known * 100 < total * 95 {
        errors.push(ValidationError::DanglingNpcSources {
            fraction_ok: fraction(known, total),
        });
    }

    let (equippable, with_stats) = data
        .items
        .iter()
        .filter(|i| i.inventory_type != 0)
        .fold((0_usize, 0_usize), |(e, w), i| {
            (e + 1, w + usize::from(i.stats_source != StatsSource::None))
        });
    if equippable > 0 && with_stats * 100 < equippable * 85 {
        errors.push(ValidationError::LowStatsCoverage {
            fraction: fraction(with_stats, equippable),
        });
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wowbot_domain::{
        Item, ItemId, ItemSource, ItemStats, MapId, Npc, NpcId, Quest, QuestId, Side, SourceRef,
        Spawn, SpawnKind, StatsSource,
    };

    fn npc(id: u32) -> Npc {
        Npc {
            id: NpcId::new(id),
            name: None,
            subname: None,
            level_min: None,
            level_max: None,
            rank: None,
            faction_template: None,
        }
    }

    fn quest(id: u32) -> Quest {
        Quest {
            id: QuestId::new(id),
            title: None,
            level: None,
            min_level: None,
            races: 0,
            classes: 0,
            side: Side::Both,
            xp: None,
            money: None,
            quest_type: None,
            zone_area: None,
            repeatable: false,
        }
    }

    fn spawn(n: u32) -> Spawn {
        Spawn {
            kind: SpawnKind::Npc,
            entity_id: 1,
            n,
            map: MapId::new(0),
            x: 0.0,
            y: 0.0,
            z: None,
            location: None,
        }
    }

    /// A catalog that passes every rule on a first run: exactly at the floors.
    fn healthy() -> CatalogData {
        CatalogData {
            items: (1..=10_000).map(|i| Item::bare(ItemId::new(i))).collect(),
            npcs: (1..=10_000).map(npc).collect(),
            quests: (1..=4_000).map(quest).collect(),
            spawns: (1..=50_000).map(spawn).collect(),
            ..CatalogData::default()
        }
    }

    fn counts(pairs: &[(&str, u64)]) -> RowCounts {
        RowCounts(pairs.iter().map(|(k, v)| ((*k).to_owned(), *v)).collect())
    }

    fn small(items: u32) -> CatalogData {
        CatalogData {
            items: (1..=items).map(|i| Item::bare(ItemId::new(i))).collect(),
            ..CatalogData::default()
        }
    }

    fn npc_sources(total: u32, known: u32) -> (Vec<ItemSource>, Vec<Npc>) {
        let sources = (1..=total)
            .map(|i| ItemSource {
                item: ItemId::new(1),
                from: SourceRef::Npc(NpcId::new(i)),
                chance: None,
            })
            .collect();
        (sources, (1..=known).map(npc).collect())
    }

    const CHECK: ValidationOptions = ValidationOptions {
        skip_count_check: false,
    };

    #[test]
    fn healthy_first_run_passes() {
        assert_eq!(validate(&healthy(), None, CHECK), Ok(()));
    }

    #[test]
    fn passes_within_ten_percent() {
        assert_eq!(
            validate(&small(110), Some(&counts(&[("item", 100)])), CHECK),
            Ok(())
        );
        assert_eq!(
            validate(&small(90), Some(&counts(&[("item", 100)])), CHECK),
            Ok(())
        );
    }

    #[test]
    fn fails_beyond_ten_percent_and_names_the_table() {
        let errs = validate(&small(111), Some(&counts(&[("item", 100)])), CHECK).unwrap_err();
        assert_eq!(
            errs,
            vec![ValidationError::CountChanged {
                table: "item".into(),
                previous: 100,
                current: 111
            }]
        );
        let errs = validate(&small(89), Some(&counts(&[("item", 100)])), CHECK).unwrap_err();
        assert_eq!(errs.len(), 1);
    }

    #[test]
    fn tables_empty_before_are_not_compared() {
        assert_eq!(
            validate(&small(5), Some(&counts(&[("item", 0)])), CHECK),
            Ok(())
        );
    }

    #[test]
    fn skip_flag_skips_only_the_count_rule() {
        let (sources, npcs) = npc_sources(100, 10);
        let data = CatalogData {
            item_sources: sources,
            npcs,
            ..small(50)
        };
        let errs = validate(
            &data,
            Some(&counts(&[("item", 100)])),
            ValidationOptions {
                skip_count_check: true,
            },
        )
        .unwrap_err();
        assert_eq!(errs.len(), 1);
        assert!(matches!(
            errs[0],
            ValidationError::DanglingNpcSources { .. }
        ));
    }

    #[test]
    fn first_run_uses_floors() {
        let mut data = healthy();
        data.items.pop();
        let errs = validate(
            &data,
            None,
            ValidationOptions {
                skip_count_check: true,
            },
        )
        .unwrap_err();
        assert_eq!(
            errs,
            vec![ValidationError::BelowFloor {
                table: "item",
                floor: 10_000,
                current: 9_999
            }]
        );
    }

    #[test]
    fn dangling_npc_sources_fail_below_95_percent() {
        let (sources, npcs) = npc_sources(100, 94);
        let data = CatalogData {
            item_sources: sources,
            npcs,
            ..small(1)
        };
        let errs = validate(&data, Some(&counts(&[])), CHECK).unwrap_err();
        assert_eq!(
            errs,
            vec![ValidationError::DanglingNpcSources { fraction_ok: 0.94 }]
        );
        let (sources, npcs) = npc_sources(100, 95);
        let data = CatalogData {
            item_sources: sources,
            npcs,
            ..small(1)
        };
        assert_eq!(validate(&data, Some(&counts(&[])), CHECK), Ok(()));
    }

    #[test]
    fn stats_coverage_counts_equippable_items_only() {
        let mut data = small(110);
        for (i, item) in data.items.iter_mut().take(10).enumerate() {
            item.inventory_type = 5;
            if i < 8 {
                item.stats = Some(ItemStats::default());
                item.stats_source = StatsSource::Era;
            }
        }
        let errs = validate(&data, Some(&counts(&[])), CHECK).unwrap_err();
        assert_eq!(
            errs,
            vec![ValidationError::LowStatsCoverage { fraction: 0.8 }]
        );
        data.items[8].stats_source = StatsSource::Forever;
        assert_eq!(validate(&data, Some(&counts(&[])), CHECK), Ok(()));
    }

    #[test]
    fn stats_coverage_floor_is_85_percent() {
        let mut data = small(100);
        for (i, item) in data.items.iter_mut().enumerate() {
            item.inventory_type = 5;
            if i < 85 {
                item.stats_source = StatsSource::Era;
            }
        }
        assert_eq!(validate(&data, Some(&counts(&[])), CHECK), Ok(()));
        data.items[84].stats_source = StatsSource::None;
        assert_eq!(
            validate(&data, Some(&counts(&[])), CHECK).unwrap_err(),
            vec![ValidationError::LowStatsCoverage { fraction: 0.84 }]
        );
    }

    #[test]
    fn reports_all_failures_together() {
        let (sources, npcs) = npc_sources(10, 0);
        let data = CatalogData {
            item_sources: sources,
            npcs,
            ..small(50)
        };
        let errs = validate(&data, Some(&counts(&[("item", 100)])), CHECK).unwrap_err();
        assert_eq!(errs.len(), 2);
    }
}
