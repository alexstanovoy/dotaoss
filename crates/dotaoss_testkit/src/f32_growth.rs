//! Live Dota 7.42a float32 attribute-growth deviation helper.
//!
//! `DotaOSS` computes hero attributes with exact decimal arithmetic (`base + gain * (level - 1)`),
//! whereas live Dota 2 accumulates each level-up as a running IEEE-754 `f32` addition. On 502 of
//! the 11,520 `(hero, attribute, level)` points (affecting 170 `(hero, level)` attack-damage
//! values, all `-1` on live), the running `f32` sum lands just under an integer boundary
//! (e.g. `88.9999847` instead of `89.0`).
//!
//! Level-sweep scenarios use this module to derive the exact live deviation mechanically (matching
//! `tools/live_f32_growth.tsv`) instead of maintaining hand-written skip lists.

use dotaoss_core::{Dec, HeroData, hero_data};
use dotaoss_proto::{Attribute, HeroId};

/// Exact vs live `f32` attribute totals for a single `(hero, level)` pair.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LevelGrowthComparison {
    pub hero: HeroId,
    pub level: u8,
    /// Exact decimal values in thousandths (`base + gain * (level - 1)`).
    pub exact_thousandths: [i32; 3],
    /// Live Dota 7.42a running `f32` sums (`str`, `agi`, `int`).
    pub live_f32: [f32; 3],
    /// Exact-rule base minimum attack damage (floor of primary, or `floor(9 * floor(sum) / 20)`).
    pub exact_damage_min: i32,
    /// Live `f32`-rule base minimum attack damage.
    pub live_damage_min: i32,
}

impl LevelGrowthComparison {
    /// Whole-point difference (`exact_floor - live_floor`) for `attr` (`0` or `1`).
    #[must_use]
    pub fn attr_floor_delta(&self, attr: Attribute) -> i32 {
        let idx = attr_index(attr);
        (self.exact_thousandths[idx] / 1000) - (self.live_f32[idx].floor() as i32)
    }

    /// Attack-damage difference (`exact_damage_min - live_damage_min`, always `0` or `1`).
    #[must_use]
    pub const fn attack_damage_delta(&self) -> i32 {
        self.exact_damage_min - self.live_damage_min
    }

    /// True if live `f32` accumulation truncates `attack_damage_min` one point lower than exact.
    #[must_use]
    pub const fn attack_damage_differs(&self) -> bool {
        self.exact_damage_min != self.live_damage_min
    }

    /// Expected live `[lo, hi]` range for base minimum attack damage given `exact_damage_min`.
    #[must_use]
    pub const fn live_damage_min_range(&self) -> (i32, i32) {
        if self.live_damage_min <= self.exact_damage_min {
            (self.live_damage_min, self.exact_damage_min)
        } else {
            (self.exact_damage_min, self.live_damage_min)
        }
    }
}

const fn attr_index(attr: Attribute) -> usize {
    match attr {
        Attribute::Strength => 0,
        Attribute::Agility => 1,
        Attribute::Intelligence => 2,
    }
}

/// Parses a `Dec` (thousandths) via its exact decimal text so the resulting `f32` matches Valve's
/// KV string-to-`float` parse bit-for-bit.
fn dec_to_kv_f32(dec: Dec) -> f32 {
    let neg = if dec.0 < 0 { "-" } else { "" };
    let abs = dec.0.unsigned_abs();
    let whole = abs / 1000;
    let frac = abs % 1000;
    if frac == 0 {
        format!("{neg}{whole}").parse::<f32>().expect("valid f32")
    } else {
        format!("{neg}{whole}.{frac:03}")
            .parse::<f32>()
            .expect("valid f32")
    }
}

/// Computes live Dota 7.42a's running `f32` attribute sum at `level` (`1..=30`).
#[allow(
    clippy::float_arithmetic,
    reason = "intentionally reproduces live Dota's running f32 addition"
)]
#[must_use]
pub fn live_f32_attr(base: Dec, gain: Dec, level: u8) -> f32 {
    let mut sum = dec_to_kv_f32(base);
    let step = dec_to_kv_f32(gain);
    for _ in 1..level.max(1) {
        sum += step;
    }
    sum
}

/// Computes exact vs live `f32` attribute growth and base minimum attack damage for `(hero, level)`.
#[allow(
    clippy::float_arithmetic,
    reason = "intentionally reproduces live Dota's f32 attribute and universal sum"
)]
#[must_use]
pub fn compare_hero_level(hero: HeroId, level: u8) -> Option<LevelGrowthComparison> {
    let data = hero_data(hero)?;
    Some(compare_hero_data(hero, data, level))
}

#[allow(
    clippy::float_arithmetic,
    reason = "intentionally reproduces live Dota's f32 attribute and universal sum"
)]
fn compare_hero_data(hero: HeroId, data: &HeroData, level: u8) -> LevelGrowthComparison {
    let steps = i32::from(level.max(1)) - 1;
    let exact_thousandths = [
        data.strength.0 + data.strength_gain.0 * steps,
        data.agility.0 + data.agility_gain.0 * steps,
        data.intelligence.0 + data.intelligence_gain.0 * steps,
    ];
    let live_f32 = [
        live_f32_attr(data.strength, data.strength_gain, level),
        live_f32_attr(data.agility, data.agility_gain, level),
        live_f32_attr(data.intelligence, data.intelligence_gain, level),
    ];

    let exact_bonus = match data.primary {
        Some(attr) => exact_thousandths[attr_index(attr)] / 1000,
        None => {
            let sum_floor =
                (exact_thousandths[0] + exact_thousandths[1] + exact_thousandths[2]) / 1000;
            (9 * sum_floor) / 20
        }
    };
    let live_bonus = match data.primary {
        Some(attr) => live_f32[attr_index(attr)].floor() as i32,
        None => {
            let sum_floor = (live_f32[0] + live_f32[1] + live_f32[2]).floor() as i32;
            (9 * sum_floor) / 20
        }
    };

    LevelGrowthComparison {
        hero,
        level: level.max(1),
        exact_thousandths,
        live_f32,
        exact_damage_min: data.damage_min + exact_bonus,
        live_damage_min: data.damage_min + live_bonus,
    }
}

/// Returns `exact_damage_min - live_damage_min` (`0` or `1`) for `(hero, level)`.
#[must_use]
pub fn live_attack_damage_delta(hero: HeroId, level: u8) -> i32 {
    compare_hero_level(hero, level).map_or(0, |c| c.attack_damage_delta())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::Path;

    use dotaoss_core::{HEROES, base_damage_least, hero_by_key};
    use dotaoss_proto::Attribute;

    use super::compare_hero_level;

    /// Dota is wrong on 170 of these: its running `f32` sum ends just under a whole point and loses
    /// it. The core keeps the exact decimal of the scripts on all of them.
    #[test]
    fn the_core_keeps_the_point_live_loses_on_170_hero_levels() {
        let mut short_on_live = 0;
        for hero in HEROES {
            for level in 1..=30u8 {
                let growth = compare_hero_level(hero.id, level).expect("hero data");
                assert_eq!(
                    base_damage_least(hero.unit, level),
                    growth.exact_damage_min,
                    "{} at level {level}",
                    hero.key
                );
                let lost = growth.attack_damage_delta();
                assert!((0..=1).contains(&lost), "{} at level {level}", hero.key);
                short_on_live += lost;
            }
        }
        assert_eq!(short_on_live, 170);
    }

    #[test]
    fn computed_f32_deviations_match_committed_tsv_table_exactly() {
        let tsv_path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/live_f32_growth.tsv");
        let text = std::fs::read_to_string(&tsv_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", tsv_path.display()));

        let mut expected: BTreeMap<(String, String, u8), (f32, i32, bool)> = BTreeMap::new();
        for (lineno, line) in text.lines().enumerate().skip(1) {
            if line.trim().is_empty() {
                continue;
            }
            let cols: Vec<&str> = line.split('\t').collect();
            assert_eq!(cols.len(), 9, "line {}: expected 9 TSV columns", lineno + 1);
            let hero_key = cols[0].to_string();
            let attr = cols[1].to_string();
            let level: u8 = cols[2].parse().expect("valid level");
            let live_f32: f32 = cols[4].parse().expect("valid live_float32");
            let live_dmg: i32 = cols[6].parse().expect("valid live_damage_min");
            let exact_dmg: i32 = cols[7].parse().expect("valid exact_rule_damage_min");
            let differs = match cols[8] {
                "yes" => true,
                "no" => false,
                other => panic!("unexpected attack_damage_differs value: {other}"),
            };
            expected.insert(
                (hero_key, attr, level),
                (live_f32, exact_dmg - live_dmg, differs),
            );
        }

        assert_eq!(expected.len(), 502, "expected 502 float32 deviation points");

        let mut computed: BTreeMap<(String, String, u8), (f32, i32, bool)> = BTreeMap::new();
        for hero in HEROES {
            for level in 1..=30u8 {
                let cmp = compare_hero_level(hero.id, level).expect("hero data");
                for (idx, (attr, attr_name)) in [
                    (Attribute::Strength, "str"),
                    (Attribute::Agility, "agi"),
                    (Attribute::Intelligence, "int"),
                ]
                .into_iter()
                .enumerate()
                {
                    if cmp.attr_floor_delta(attr) != 0 {
                        let attr_causes_dmg_diff = match hero.unit.primary {
                            Some(p) => p == attr && cmp.attack_damage_differs(),
                            None => cmp.attack_damage_differs(),
                        };
                        computed.insert(
                            (hero.key.to_string(), attr_name.to_string(), level),
                            (
                                cmp.live_f32[idx],
                                cmp.attack_damage_delta(),
                                attr_causes_dmg_diff,
                            ),
                        );
                    }
                }
            }
        }

        // Every point in tools/live_f32_growth.tsv must match our computed f32 value and damage delta.
        let mut checked = 0usize;
        for ((hkey, attr, level), (exp_f32, exp_delta, exp_diff)) in &expected {
            if hero_by_key(hkey).is_none() {
                continue;
            }
            let (got_f32, got_delta, got_diff) = computed
                .get(&(hkey.clone(), attr.clone(), *level))
                .copied()
                .unwrap_or_else(|| panic!("missing computed entry for ({hkey}, {attr}, L{level})"));
            assert_eq!(
                got_f32.to_bits(),
                exp_f32.to_bits(),
                "exact f32 bits mismatch for ({hkey}, {attr}, L{level}): got {got_f32} ({:#010x}), expected {exp_f32} ({:#010x})",
                got_f32.to_bits(),
                exp_f32.to_bits(),
            );
            assert_eq!(
                (got_delta, got_diff),
                (*exp_delta, *exp_diff),
                "damage delta mismatch for ({hkey}, {attr}, L{level})"
            );
            checked += 1;
        }
        assert!(
            checked >= 490,
            "expected >=490 matched heroes, got {checked}"
        );
        // Every computed deviation for a registered hero must appear in the committed TSV.
        for key in computed.keys() {
            assert!(
                expected.contains_key(key),
                "computed deviation {key:?} missing from tools/live_f32_growth.tsv"
            );
        }
    }
}
