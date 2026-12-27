//! Pure catalogue timing queries, preserving imported milliseconds where available.
use crate::{AbilityValue, Bonus, Dec, Ms, heroes, rules};
use dotaoss_proto::{AbilityId, ItemId, TickRate, Ticks};

/// Multiplier ceiling for [`AbilityDef::resisted_channel`](crate::AbilityDef::resisted_channel)
/// channels: negative status resistance clamps at -100% (2x) and caster debuff amplification can
/// extend up to 2x on top.
const MAX_RESISTED_CHANNEL_MULTIPLIER: u32 = 4;

fn max_dec(slice: &[Dec]) -> Dec {
    slice
        .iter()
        .copied()
        .max_by_key(|d| d.raw())
        .unwrap_or(Dec::ZERO)
}

fn level_dec(levels: &[Dec], rank: usize) -> Dec {
    levels
        .get(rank)
        .or_else(|| levels.last())
        .copied()
        .unwrap_or(Dec::ZERO)
}

fn value_at_rank_with_mask(value: &AbilityValue, rank: usize, mask: u32) -> Dec {
    let mut v = level_dec(value.levels, rank);
    for (i, &(_, bonus)) in value.bonuses.iter().enumerate() {
        if (mask & (1u32 << i)) != 0 {
            v = bonus.applied(v, rank);
        }
    }
    v
}

fn max_positive_at_rank(value: &AbilityValue, rank: usize) -> i32 {
    let mut best = level_dec(value.levels, rank).raw();
    for &(_, bonus) in value.bonuses {
        match bonus {
            Bonus::Set(levels) => best = best.max(max_dec(levels).raw()),
            Bonus::Add(levels) => {
                let add = max_dec(levels).raw();
                if add > 0 {
                    best = best.saturating_add(add);
                }
            }
            Bonus::Times(factor) if factor.raw() > 1000 => {
                best = ((i64::from(best) * i64::from(factor.raw())) / 1000).min(i64::from(i32::MAX))
                    as i32;
            }
            Bonus::Percent(pct) if pct.raw() > 0 => {
                best =
                    best.saturating_add((i64::from(best) * i64::from(pct.raw()) / 100_000) as i32);
            }
            Bonus::PercentLevels(levels) => {
                let pct = max_dec(levels).raw();
                if pct > 0 {
                    best = best.saturating_add((i64::from(best) * i64::from(pct) / 100_000) as i32);
                }
            }
            _ => {}
        }
    }
    best
}

fn max_value_ticks(value: &AbilityValue) -> u32 {
    let ranks = value.levels.len();
    let max_rank = ranks.saturating_sub(1).max(crate::EDDA_RANKS);
    let mut best: i64 = 0;
    if value.bonuses.len() <= 8 {
        for mask in 0u32..(1u32 << value.bonuses.len()) {
            for rank in 0..=max_rank {
                let v = crate::edda_value(ranks, rank, |r| {
                    i64::from(value_at_rank_with_mask(value, r, mask).raw())
                });
                best = best.max(v);
            }
        }
    } else {
        for rank in 0..=max_rank {
            let v = crate::edda_value(ranks, rank, |r| i64::from(max_positive_at_rank(value, r)));
            best = best.max(v);
        }
    }
    Ms(best.clamp(0, i64::from(i32::MAX)) as u32).ticks()
}

fn max_channel_slice_ticks(channel: &[Ms]) -> u32 {
    if channel.is_empty() {
        return 0;
    }
    let ranks = channel.len();
    let max_rank = ranks.saturating_sub(1).max(crate::EDDA_RANKS);
    let mut best_ms: i64 = 0;
    for rank in 0..=max_rank {
        let ms = crate::edda_value(ranks, rank, |r| {
            i64::from(
                channel
                    .get(r)
                    .or_else(|| channel.last())
                    .copied()
                    .unwrap_or(Ms(0))
                    .0,
            )
        });
        best_ms = best_ms.max(ms);
    }
    Ms(best_ms.clamp(0, i64::from(u32::MAX)) as u32).ticks()
}

fn special_channel_ceiling(id: AbilityId) -> u32 {
    match id {
        AbilityId::TRICKS_OF_THE_TRADE => {
            rules::TRICKS_OF_THE_TRADE_CHANNEL_TICKS
                + rules::TRICKS_OF_THE_TRADE_SCEPTER_DURATION_TICKS
        }
        AbilityId::PHASE_SHIFT => {
            max_value_ticks(heroes::puck::data::PUCK_PHASE_SHIFT.value("duration"))
        }
        AbilityId::SHACKLES => max_value_ticks(
            heroes::shadow_shaman::data::SHADOW_SHAMAN_SHACKLES.value("channel_time"),
        ),
        AbilityId::PULVERIZE => max_value_ticks(
            heroes::primal_beast::data::PRIMAL_BEAST_PULVERIZE.value("channel_time"),
        ),
        AbilityId::REEL_IN | AbilityId::REEL_IN_AD => {
            max_channel_slice_ticks(heroes::naga_siren::data::NAGA_SIREN_REEL_IN.channel)
        }
        AbilityId::KEEN_TELEPORT => {
            let kt = &heroes::tinker::data::TINKER_KEEN_TELEPORT;
            max_value_ticks(kt.value("AbilityChannelTime"))
                .max(max_value_ticks(kt.value("outpost_channel_time")))
                .max(max_value_ticks(kt.value("jungle_outpost_channel_time")))
        }
        AbilityId::TWIN_GATE_WARP => max_value_ticks(
            heroes::abyssal_underlord::data::ABYSSAL_UNDERLORD_DARK_PORTAL
                .value("warp_channel_duration"),
        ),
        AbilityId::SINISTER_GAZE => {
            max_value_ticks(heroes::lich::data::LICH_SINISTER_GAZE.value("channel_duration"))
        }
        AbilityId::SOLAR_GUARDIAN => max_value_ticks(
            heroes::dawnbreaker::data::DAWNBREAKER_SOLAR_GUARDIAN.value("scepter_channel_time"),
        ),
        _ => 0,
    }
}

/// Authoritative upper bound on legal channel ticks for `id`, covering all learned ranks
/// (including Eldwurm's Edda rank 5 extrapolation), positive talent/Scepter/Shard bonuses,
/// per-target variants, and negative status resistance on resisted channels. Returns `0` for
/// abilities that can never channel.
pub fn max_channel_ticks(id: AbilityId) -> u32 {
    let Some(def) = crate::ability_def(id) else {
        return 0;
    };
    let mut ceiling = def.duration.max(special_channel_ceiling(id));
    if let Some(data) = crate::ability_data(def.key) {
        ceiling = ceiling.max(max_channel_slice_ticks(data.channel));
        if let Some(val) = data.values.iter().find(|v| v.name == "AbilityChannelTime") {
            ceiling = ceiling.max(max_value_ticks(val));
        }
    }
    if def.resisted_channel {
        ceiling = ceiling.saturating_mul(MAX_RESISTED_CHANNEL_MULTIPLIER);
    }
    ceiling
}

/// O(imported ability rows), a fixed table. Imported channels retain sub-tick precision;
/// built-in utility abilities use their tick-defined rules. `level` is one-based, zero uses rank one.
pub fn ability_channel_time(id: AbilityId, level: u8) -> Option<Ms> {
    let definition = crate::ability_def(id)?;
    if let Some(data) = crate::ability_data(definition.key) {
        let rank = usize::from(level.saturating_sub(1));
        return data
            .channel
            .get(rank)
            .or_else(|| data.channel.last())
            .copied();
    }
    channel_span(definition.duration)
}

/// O(1). Returns imported millisecond channel time when present, otherwise tick duration.
pub fn item_channel_time(id: ItemId) -> Option<Ms> {
    let definition = crate::item_def(id)?;
    if definition.channel_ms != 0 {
        Some(Ms(definition.channel_ms))
    } else {
        channel_span(definition.duration)
    }
}

fn channel_span(duration: u32) -> Option<Ms> {
    TickRate::DOTA
        .span(Ticks::new(duration))
        .ok()
        .map(|span| Ms(span.millis()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn imported_channel_milliseconds_are_not_rounded_through_simulation_ticks() {
        assert_eq!(
            ability_channel_time(AbilityId::DISMEMBER, 1),
            Some(Ms(2750))
        );
        assert_eq!(ability_channel_time(AbilityId::RAZE_NEAR, 1), Some(Ms(0)));
        let foragers = crate::item_by_key("item_foragers_kit").expect("foragers kit");
        assert_eq!(item_channel_time(foragers), Some(Ms(750)));
    }
    #[test]
    fn every_current_item_channel_retains_exact_whole_second_precision() {
        for item in &crate::ITEMS {
            assert!(
                item.duration
                    .is_multiple_of(u32::from(TickRate::DOTA.per_second()))
                    || item.channel_ms != 0,
                "{} needs imported millisecond channel metadata",
                item.key
            );
        }
    }

    #[test]
    fn max_channel_ticks_covers_all_catalogue_channels_and_scaled_bonuses() {
        for def in &crate::ABILITIES {
            let bound = max_channel_ticks(def.id);
            assert!(
                bound >= def.duration,
                "{} max_channel_ticks ({bound}) < duration ({})",
                def.key,
                def.duration
            );
            let Some(data) = crate::ability_data(def.key) else {
                continue;
            };
            let ch_bound = max_channel_slice_ticks(data.channel);
            assert!(
                bound >= ch_bound,
                "{} max_channel_ticks ({bound}) < Edda-extrapolated data.channel ({ch_bound})",
                def.key
            );
            if let Some(val) = data.values.iter().find(|v| v.name == "AbilityChannelTime") {
                let ranks = val.levels.len();
                for mask in 0u32..(1u32 << val.bonuses.len().min(8)) {
                    for rank in 0..=crate::EDDA_RANKS {
                        let d = crate::edda_value(ranks, rank, |r| {
                            i64::from(value_at_rank_with_mask(val, r, mask).0)
                        });
                        let ticks = Ms(d.max(0) as u32).ticks();
                        assert!(
                            bound >= ticks,
                            "{} rank {rank} mask {mask:#x}: {ticks} > bound {bound}",
                            def.key
                        );
                    }
                }
            }
        }
        assert!(max_channel_ticks(AbilityId::SHACKLES) >= 171);
        assert!(max_channel_ticks(AbilityId::TRICKS_OF_THE_TRADE) >= 90);
        assert!(max_channel_ticks(AbilityId::KEEN_TELEPORT) >= 120);
        assert!(max_channel_ticks(AbilityId::UPHEAVAL) >= 510);
        assert!(max_channel_ticks(AbilityId::PHASE_SHIFT) >= 109);
        assert!(max_channel_ticks(AbilityId::SINISTER_GAZE) >= 74);
        assert!(max_channel_ticks(AbilityId::PULVERIZE) > 0);
        assert!(max_channel_ticks(AbilityId::HAND_OF_GOD) >= 180);
    }
}
