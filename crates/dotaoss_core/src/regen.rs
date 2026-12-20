//! Health and mana regeneration, one rule for the server that applies it and
//! for a client that shows it.

use dotaoss_proto::{Attributes, Fixed, Team, TickRate, UnitKind};

use crate::{ModifierKind, Stat, kind_def, rules};

/// What a unit regenerates each tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Regen {
    /// Health per tick.
    pub hp: Fixed,
    /// Mana per tick.
    pub mana: Fixed,
}

impl Regen {
    /// Nothing regenerates.
    pub const NONE: Regen = Regen {
        hp: Fixed::ZERO,
        mana: Fixed::ZERO,
    };
}

/// What a drink of `total` points over `ticks` ticks mends a tick, rounded up to the raw
/// unit so that the whole drink gives at least the points the item names.
#[inline]
pub fn mend_per_tick(total: i32, ticks: u32) -> Fixed {
    let wide = i64::from(total.max(0)) << Fixed::FRAC_BITS;
    let ticks = i64::from(ticks.max(1));
    Fixed {
        raw: i32::try_from((wide + ticks - 1) / ticks).unwrap_or(i32::MAX),
    }
}

/// What mending `pct` percent of `max` a second comes to a tick, rounded
/// down to the raw unit.
#[inline]
fn share_a_tick(max: Fixed, pct: i32, rate: TickRate) -> Fixed {
    let per_tick = i64::from(max.raw) * i64::from(pct) / (100 * i64::from(rate.per_second()));
    Fixed {
        raw: i32::try_from(per_tick).expect("a share of a maximum fits"),
    }
}

fn hundredths_per_tick(rate: TickRate, amount: i32) -> Fixed {
    Fixed::from_ratio(amount, 100 * i32::from(rate.per_second()))
}

/// What one active modifier adds to regeneration, on pools of `max`.
#[inline]
fn from_modifier(
    kind: ModifierKind,
    buff: Option<(crate::Buff, u8)>,
    delta: crate::StatDelta,
    max: Regen,
    rate: TickRate,
) -> Regen {
    let (hp, mana) = match kind {
        ModifierKind::Recovery {
            health_pct,
            mana_pct,
        } => (
            share_a_tick(max.hp, health_pct, rate),
            share_a_tick(max.mana, mana_pct, rate),
        ),
        ModifierKind::Mending { per_tick, .. } => (per_tick, Fixed::ZERO),
        ModifierKind::Clarity { per_tick, .. } => (Fixed::ZERO, per_tick),
        ModifierKind::BottleRegeneration {
            hp_per_tick,
            mana_per_tick,
        } => (Fixed { raw: hp_per_tick }, Fixed { raw: mana_per_tick }),
        ModifierKind::RuneRegeneration { damped } => {
            let pct = if damped > 0 {
                crate::REGENERATION_DAMPED_PCT
            } else {
                crate::REGENERATION_PCT
            };
            (
                share_a_tick(max.hp, pct, rate),
                share_a_tick(max.mana, pct, rate),
            )
        }
        ModifierKind::Fountain { hp_pct, mana_pct } => (
            share_a_tick(max.hp, hp_pct, rate),
            share_a_tick(max.mana, mana_pct, rate),
        ),
        ModifierKind::Guarded { hp_per_second, .. }
        | ModifierKind::Inspired { hp_per_second, .. } => {
            (hundredths_per_tick(rate, hp_per_second), Fixed::ZERO)
        }
        ModifierKind::SoulHeal {
            heal_per_second, ..
        } => (
            Fixed::from_ratio(heal_per_second, i32::from(rate.per_second())),
            Fixed::ZERO,
        ),
        ModifierKind::Spell { .. }
        | ModifierKind::ItemBuff { .. }
        | ModifierKind::StatBuff { .. } => match buff {
            Some((buff, level)) => (
                hundredths_per_tick(rate, 10 * buff.get(Stat::HpRegen, level)),
                hundredths_per_tick(rate, buff.get(Stat::ManaRegen, level)),
            ),
            None => (Fixed::ZERO, Fixed::ZERO),
        },
        ModifierKind::SadistStack {
            regen_milli,
            stacks,
        } => {
            let per_tick = Fixed::from_ratio(
                i32::from(regen_milli) * i32::from(stacks),
                1000 * i32::from(rate.per_second()),
            );
            (per_tick, per_tick)
        }
        ModifierKind::Counter {
            effect: dotaoss_proto::EffectId::NECROPHOS_REAPERS_SCYTHE_KILL_COUNTER,
            count,
        } => {
            let per_tick =
                hundredths_per_tick(rate, i32::try_from(count).unwrap_or(i32::MAX) * 100);
            (per_tick, per_tick)
        }
        ModifierKind::StatMod { .. } | ModifierKind::Periodic { .. } => {
            stat_regen(delta, max.hp, rate)
        }
        ModifierKind::Stacks { stacks, .. } => stat_regen(delta.scaled(stacks), max.hp, rate),
        _ => (Fixed::ZERO, Fixed::ZERO),
    };
    Regen { hp, mana }
}

fn stat_regen(delta: crate::StatDelta, max_hp: Fixed, rate: TickRate) -> (Fixed, Fixed) {
    let share = i64::from(max_hp.raw) * i64::from(delta.hp_regen_pct)
        / (10_000 * i64::from(rate.per_second()));
    (
        hundredths_per_tick(
            rate,
            i32::from(delta.hp_regen_tenths) * 10 + i32::from(delta.hp_regen_hundredths),
        ) + Fixed { raw: share as i32 },
        hundredths_per_tick(rate, i32::from(delta.mana_regen_hundredths)),
    )
}

/// What strength and intelligence mend each tick: every fraction of them pays (the game's
/// server code multiplies the unfloored attributes).
pub fn attribute_regen(attributes: Attributes) -> Regen {
    attribute_regen_at(attributes, TickRate::DOTA)
}

pub fn attribute_regen_at(attributes: Attributes, rate: TickRate) -> Regen {
    Regen {
        hp: rules::hp_regen_per_strength(rate) * attributes.strength,
        mana: rules::mana_regen_per_intelligence(rate) * attributes.intelligence,
    }
}

/// Everything a unit regenerates: its kind's own base, what its items carry
/// (`carried`), its strength and intelligence at their final worth, and the
/// active modifiers on it (consumables, the fountain, auras). `max` holds
/// its maximum health and mana, which the fountain mends a share of.
pub fn regen(
    base: Regen,
    carried: Regen,
    attributes: Attributes,
    max: Regen,
    modifiers: impl Iterator<Item = ModifierKind>,
) -> Regen {
    regen_with_buffs(
        base,
        carried,
        attributes,
        max,
        modifiers.map(|kind| (kind, kind.stat_buff(), crate::StatDelta::ZERO)),
    )
}

/// Regeneration from modifier kinds and their resolved buff and stat-delta payloads.
pub fn regen_with_buffs(
    base: Regen,
    carried: Regen,
    attributes: Attributes,
    max: Regen,
    modifiers: impl Iterator<Item = (ModifierKind, Option<(crate::Buff, u8)>, crate::StatDelta)>,
) -> Regen {
    regen_with_buffs_at(base, carried, attributes, max, modifiers, TickRate::DOTA)
}

/// Base and carried values are already per tick on this grid.
pub fn regen_with_buffs_at(
    base: Regen,
    carried: Regen,
    attributes: Attributes,
    max: Regen,
    modifiers: impl Iterator<Item = (ModifierKind, Option<(crate::Buff, u8)>, crate::StatDelta)>,
    rate: TickRate,
) -> Regen {
    let paid = attribute_regen_at(attributes, rate);
    let mut total = Regen {
        hp: base.hp + carried.hp + paid.hp,
        mana: base.mana + carried.mana + paid.mana,
    };
    let mut cut_pct = 0;
    for (kind, buff, delta) in modifiers {
        let added = from_modifier(kind, buff, delta, max, rate);
        total.hp += added.hp;
        total.mana += added.mana;
        if let Some((buff, level)) = buff {
            cut_pct = cut_pct.max(buff.get(Stat::RegenCutPct, level));
        }
    }
    if cut_pct > 0 && total.hp > Fixed::ZERO {
        total.hp = total.hp * Fixed::from_ratio(100 - cut_pct, 100);
    }
    total
}

/// Whether damage a unit of kind `source` on side `source_side` deals to a
/// unit on side `target_side` breaks what breaks on damage: a running mend
/// whose [`Mend::breaks`](crate::Mend::breaks) is set, and the wait of an item
/// with a [`breaks_on_damage`](crate::ItemDef::breaks_on_damage).
///
/// Dota 7.41f words it the same for each of them: Healing Salve and Clarity,
/// "If the unit is attacked by an enemy hero or Roshan, the effect is lost."
/// (the salve's `break_on_hero_damage`: any damage, attack or spell); Blink
/// Dagger, "cannot be used ... after taking damage from an enemy hero or
/// Roshan." A tower, a creep, a ward and one's own side break nothing.
#[inline]
pub fn breaks_regen(source: UnitKind, source_side: Team, target_side: Team) -> bool {
    source_side != target_side && kind_def(source).breaks_regen
}
