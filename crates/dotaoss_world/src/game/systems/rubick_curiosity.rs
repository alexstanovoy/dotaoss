//! Rubick's innate Curiosity (`rubick_curiosity`, 6997): a stack per hero level, two for twenty
//! seconds for each enemy hero cast watched within `charge_radius` (Spell Steal counts its donor's
//! spell with `curiosity_steal_factor`), and one for good for each watched enemy hero that dies
//! within `grace_period` of the holder's damage. Each stack gives base damage, area of effect and
//! buff/debuff duration, all scaled by the `curiosity_factor` talent.

use dotaoss_core::heroes::rubick::data::{RUBICK_CURIOSITY_V, RUBICK_SPELL_STEAL_V};
use dotaoss_core::{Dispel, Lv, ModifierKind, StatDelta, rules};
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef};

use crate::engine::Entity;
use crate::game::carriers::Carrier;
use crate::game::{
    AbilityBook, CuriosityCharge, CuriosityKills, MAX_CURIOSITY_CHARGES, MAX_CURIOSITY_HOLDERS,
    RemovalReason, World,
};

/// What `stacks` of Curiosity give a holder with `book`: base damage, area of effect, and the
/// percent added to its buffs' and debuffs' durations.
pub(crate) fn curiosity_bonuses(stacks: u16, book: Option<&AbilityBook>) -> (i32, i32, i32) {
    let data = &RUBICK_CURIOSITY_V;
    let learned = |key: &str| book.is_some_and(|book| book.has_talent_key(key));
    // The talent's factor replaces the plain one-fold bonus (0 without it in 6997).
    let factor = data
        .curiosity_factor
        .value
        .talented_at_rank(0, learned)
        .0
        .max(1000);
    let scaled = |value: &Lv| {
        let per_stack = i64::from(value.at(0).0);
        i64::from(stacks) * per_stack * i64::from(factor) / 1_000_000
    };
    let amp_milli =
        i64::from(stacks) * i64::from(data.curiosity_modifier_amp.at(0).0) * i64::from(factor)
            / 1000;
    let clamp = |value: i64| value.clamp(0, i64::from(i32::MAX)) as i32;
    (
        clamp(scaled(&data.curiosity_attack_damage)),
        clamp(scaled(&data.curiosity_aoe_bonus)),
        clamp(amp_milli),
    )
}

impl World {
    /// Keeps each holder's Curiosity count shown and settles watched enemies' deaths.
    pub(super) fn sync_curiosity(&mut self) {
        self.settle_curiosity_charges();
        let holders = self.rubick_passive_holders(Ab::CURIOSITY, Ef::CURIOSITY);
        for &unit in &holders {
            let stacks = self.curiosity_stacks(unit);
            self.keep_curiosity(unit, stacks);
        }
        self.entity_scratch.recycle(holders);
    }

    /// Notes the holder's latest damage on each watched hero; a watched hero that fell within the
    /// grace period of that damage leaves its stacks for good. Expired charges end.
    fn settle_curiosity_charges(&mut self) {
        let now = self.tick;
        let mut charges = std::mem::take(&mut self.rubick.curiosity);
        let mut credited = [None; MAX_CURIOSITY_HOLDERS];
        let mut count = 0;
        charges.retain_mut(|charge| {
            charge.damaged_at = self.curiosity_damage_at(*charge).or(charge.damaged_at);
            if self.alive(charge.from) {
                return charge.expires_at > now;
            }
            let grace = self.lv_ticks(charge.holder, &RUBICK_CURIOSITY_V.grace_period, 0);
            let pair = Some((charge.holder, charge.from));
            let fresh = !credited[..count].contains(&pair) && count < credited.len();
            if fresh
                && charge
                    .damaged_at
                    .is_some_and(|at| now.saturating_sub(at) <= grace + 1)
            {
                // One death of a watched hero is one kill, however many casts were watched.
                credited[count] = pair;
                count += 1;
                self.add_curiosity_kill(charge.holder);
            }
            false
        });
        charges.append(&mut self.rubick.curiosity);
        self.rubick.curiosity = charges;
    }

    /// Keeps damage from killing blows before the fall spends the seat's damage ledger.
    pub(crate) fn remember_curiosity_damage(&mut self) {
        let mut charges = std::mem::take(&mut self.rubick.curiosity);
        for charge in &mut charges {
            charge.damaged_at = self.curiosity_damage_at(*charge).or(charge.damaged_at);
        }
        self.rubick.curiosity = charges;
    }

    /// The last tick the seat ledger of `charge.from` shows damage by the holder's seat.
    fn curiosity_damage_at(&self, charge: CuriosityCharge) -> Option<u32> {
        let by = self.owner_seat_of(charge.holder)?;
        let seat = self.seat_of(charge.from)?;
        self.seats[seat]
            .hurt_by
            .iter()
            .find(|held| held.by == by)
            .and_then(|held| held.damage_at)
    }

    fn add_curiosity_kill(&mut self, holder: Entity) {
        let gained = self.lv_int(holder, &RUBICK_CURIOSITY_V.curiosity_per_kill, 0);
        let gained = u16::try_from(gained.max(0)).unwrap_or(0);
        let kills = &mut self.rubick.kills;
        if let Some(row) = kills.iter_mut().find(|row| row.holder == holder) {
            row.stacks = row.stacks.saturating_add(gained);
        } else if kills.len() < MAX_CURIOSITY_HOLDERS {
            kills.push(CuriosityKills {
                holder,
                stacks: gained,
            });
        }
    }

    pub(crate) fn curiosity_stacks(&self, unit: Entity) -> u16 {
        if !self.alive(unit)
            || self.is_passive_broken(unit, Ab::CURIOSITY)
            || self.carried_level(unit, Ab::CURIOSITY) == 0
        {
            return 0;
        }
        let data = &RUBICK_CURIOSITY_V;
        let per_level = self.lv_int(unit, &data.curiosity_per_level, 0).max(0);
        // An illusion has what a first level gives and none of what its hero gathered.
        let level = if self.wears_illusion(unit) {
            1
        } else {
            self.level.get(unit).map_or(1, |level| i32::from(level.0))
        };
        let state = &self.rubick;
        let seen: i32 = state
            .curiosity
            .iter()
            .filter(|charge| charge.holder == unit)
            .map(|charge| i32::from(charge.stacks))
            .sum();
        let kept = state
            .kills
            .iter()
            .find(|row| row.holder == unit)
            .map_or(0, |row| i32::from(row.stacks));
        let total = per_level * level + seen + kept;
        u16::try_from(total.clamp(0, i32::from(u16::MAX))).unwrap_or(0)
    }

    /// The percent Curiosity adds to the durations of the buffs `source` gives.
    pub(crate) fn curiosity_buff_amp_pct(&self, source: Entity) -> i32 {
        let stacks = self.modifiers.get(source).and_then(|on_it| {
            on_it.active().find_map(|held| match held.kind {
                ModifierKind::Stacks {
                    effect: Ef::CURIOSITY,
                    stacks,
                    ..
                } => Some(stacks),
                _ => None,
            })
        });
        stacks.map_or(0, |stacks| {
            curiosity_bonuses(stacks, self.abilities.get(source)).2 / 1000
        })
    }

    fn keep_curiosity(&mut self, unit: Entity, stacks: u16) {
        let kind = (stacks > 0).then_some(ModifierKind::stacks_mod(
            Ef::CURIOSITY,
            Dispel::No,
            stacks,
            u16::MAX,
            StatDelta::ZERO,
        ));
        let held = self.modifiers.get(unit).and_then(|on_it| {
            on_it
                .active()
                .find(|held| held.kind.effect_id() == Ef::CURIOSITY)
                .map(|held| dotaoss_core::DeltaModifier {
                    kind: held.kind,
                    delta: self.modifiers.delta(held),
                })
        });
        if held == kind {
            return;
        }
        self.remove_modifiers_where(unit, RemovalReason::Teardown, |held| {
            held.kind.effect_id() == Ef::CURIOSITY
        });
        if let Some(kind) = kind {
            self.apply_ability_mod(unit, kind, Some(unit), Ab::CURIOSITY, None);
        }
        self.ensure_stats(unit);
    }

    /// Curiosity watches enemy heroes cast within `charge_radius` of a holder that sees them.
    pub(super) fn note_curiosity_cast(&mut self, caster: Entity) {
        if !self.is_non_illusion_hero(caster)
            || !self.has_carriers(&[Carrier::Ability(Ab::CURIOSITY)])
        {
            return;
        }
        let Some(from) = self.pos(caster) else {
            return;
        };
        let holders = self.snapshot_carrier(Carrier::Ability(Ab::CURIOSITY), false);
        for &holder in &holders {
            let reach = rules::units(self.lv_aoe(holder, &RUBICK_CURIOSITY_V.charge_radius, 0));
            let watching = self.alive(holder)
                && self.is_foe(holder, caster)
                && self.can_see_of(holder, caster)
                && self.pos(holder).is_some_and(|at| at.within(from, reach));
            if watching {
                self.add_curiosity_charge(holder, caster, 1000);
            }
        }
        self.entity_scratch.recycle(holders);
    }

    /// Spell Steal counts the stolen spell as a cast its thief watched, by `curiosity_steal_factor`.
    pub(super) fn note_curiosity_steal(&mut self, thief: Entity, donor: Entity) {
        if self.carried_level(thief, Ab::CURIOSITY) == 0 || !self.entities.contains(donor) {
            return;
        }
        let rank = usize::from(self.carried_level(thief, Ab::SPELL_STEAL).max(1) - 1);
        let factor = RUBICK_SPELL_STEAL_V.curiosity_steal_factor.at(rank).0;
        self.add_curiosity_charge(thief, donor, factor);
    }

    /// Adds a watched cast worth `factor_milli` thousandths of `curiosity_per_spell_cast`.
    fn add_curiosity_charge(&mut self, holder: Entity, from: Entity, factor_milli: i32) {
        if self.rubick.curiosity.len() >= MAX_CURIOSITY_CHARGES {
            return;
        }
        let data = &RUBICK_CURIOSITY_V;
        let per_cast = self
            .lv_int(holder, &data.curiosity_per_spell_cast, 0)
            .max(0);
        let stacks = u16::try_from(per_cast * factor_milli.max(0) / 1000).unwrap_or(0);
        let ticks = self.lv_ticks(holder, &data.curiosity_duration, 0);
        self.rubick.curiosity.push(CuriosityCharge {
            holder,
            from,
            stacks,
            expires_at: self.tick + ticks,
            damaged_at: None,
        });
    }
}
