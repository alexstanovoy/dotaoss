//! Runtime mechanics for Dota 7.42 Tier 1–4 Neutral Artifacts (Wave F4b).
//!
//! Uses existing generic server primitives (Push, TrackingProjectile, Modifiers, Hits,
//! Illusion spawning) with zero new wire IDs or `ModifierKind` variants.

use bota_core::{
    Control, ItemPotency, ModifierKind, clamp_to_map, effect_def, item_def, kind_def, point_ahead,
    rules, ticks_of_ms,
};
use bota_proto::{
    Angle, DamageKind, EffectId, Fixed, Inflictor, ItemId, SlotId, Target, Team, UnitKind, Vec2,
};

use crate::engine::{Fnv, StateHash};
use crate::game::{
    Bounty, Dispel, DispelPower, Entity, GoldPool, Illusion, Landed, Modifier, PseudoRandom,
    Purpose, Push, PushPhase, UnitOrder, World, wire_id,
};

pub(crate) const DORMANT_CURIO: ItemId = ItemId(167);
pub(crate) const RED_LEDGER: ItemId = ItemId(168);
pub(crate) const SEEDS_OF_SERENITY: ItemId = ItemId(171);
pub(crate) const FORAGERS_KIT: ItemId = ItemId(172);
pub(crate) const STONEFEATHER_SATCHEL: ItemId = ItemId(174);
pub(crate) const POGO_STICK: ItemId = ItemId(175);
pub(crate) const PSYCHIC_HEADBAND: ItemId = ItemId(182);
pub(crate) const SAFETY_BUBBLE: ItemId = ItemId(183);
pub(crate) const JIDI_POLLEN_BAG: ItemId = ItemId(185);
pub(crate) const BRICK: ItemId = ItemId(186);
pub(crate) const GUNPOWDER_GAUNTLETS: ItemId = ItemId(189);
pub(crate) const DEFIANT_SHELL: ItemId = ItemId(190);
pub(crate) const SPELLSLINGER: ItemId = ItemId(192);
pub(crate) const MANA_DRAUGHT: ItemId = ItemId(193);
pub(crate) const PROPHETS_PENDULUM: ItemId = ItemId(198);
pub(crate) const BALMHOOK: ItemId = ItemId(201);
pub(crate) const RATTLECAGE: ItemId = ItemId(202);
pub(crate) const STORMCRAFTER: ItemId = ItemId(203);
pub(crate) const ENCHANTERS_BAUBLE: ItemId = ItemId(204);
pub(crate) const VILE_PHIAL: ItemId = ItemId(207);
pub(crate) const SERRATED_SHIV: ItemId = ItemId(208);
pub(crate) const FALLEN_SKY: ItemId = ItemId(210);
pub(crate) const FLICKER: ItemId = ItemId(211);
pub(crate) const MIND_BREAKER: ItemId = ItemId(213);
pub(crate) const DIVINE_REGALIA: ItemId = ItemId(214);
pub(crate) const HEAVY_BLADE: ItemId = ItemId(215);
pub(crate) const DEZUN_BLOODRITE: ItemId = ItemId(217);
pub(crate) const CONJURERS_CATALYST: ItemId = ItemId(218);
pub(crate) const GIANTS_RING: ItemId = ItemId(219);
pub(crate) const RIFTSHADOW_PRISM: ItemId = ItemId(221);
pub(crate) const ENHANCEMENT_AUDACIOUS: ItemId = ItemId(227);

/// Maximum concurrent Seeds of Serenity zones across a match (bounded DoS cap).
pub const MAX_SEEDS_ZONES: usize = 64;
/// Maximum pending Fallen Sky meteor drops across a match (bounded DoS cap).
pub const MAX_FALLEN_SKIES: usize = 64;
/// Maximum concurrent neutral item periodic DoTs across a match (bounded DoS cap).
pub const MAX_NEUTRAL_DOTS: usize = 128;
/// Maximum concurrent Vile Phial hit counters across a match (bounded DoS cap).
pub const MAX_VILE_COUNTERS: usize = 128;
/// Maximum concurrent Spellslinger restore buffs across a match (bounded DoS cap).
pub const MAX_SPELLSLINGERS: usize = 64;
/// Maximum concurrent Prophet's Pendulum delayed pools across a match (bounded DoS cap).
pub const MAX_PENDULUMS: usize = 64;

/// Ground healing aura zone created by Seeds of Serenity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeedsZone {
    pub owner: Entity,
    pub team: Team,
    pub at: Vec2,
    pub radius: i32,
    pub regen_flat: i32,
    pub regen_pct: i32,
    pub ticks_left: u32,
}

/// Passive recharging barrier for Safety Bubble.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SafetyBubbleState {
    pub entity: Entity,
    pub left: i32,
    pub restore_at: u32,
}

/// Periodic mana restore tick for Spellslinger.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpellslingerBuff {
    pub entity: Entity,
    pub mana_per_pulse: i32,
    pub interval: u32,
    pub next_tick: u32,
    pub pulses_left: u8,
}

/// Delayed damage pool for Prophet's Pendulum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PendulumPool {
    pub entity: Entity,
    pub remaining: i32,
    pub per_pulse: i32,
    pub interval: u32,
    pub next_tick: u32,
    pub pulses_left: u8,
}

/// Attack hit counter for Vile Phial (4 hits within 10s -> 5s poison).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VilePhialCounter {
    pub attacker: Entity,
    pub target: Entity,
    pub hits: u8,
    pub expires_at: u32,
}

/// Active periodic damage debuff for Vile Phial or Jidi Pollen Bag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NeutralDot {
    pub source: Entity,
    pub target: Entity,
    pub item: ItemId,
    pub damage: i32,
    pub interval: u32,
    pub next_tick: u32,
    pub pulses_left: u8,
    pub damage_amp_bp: i32,
}

/// Damage accumulator for Rattlecage or Conjurer's Catalyst.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DamageAccum {
    pub entity: Entity,
    pub accum: i32,
    pub reset_at: u32,
    pub ready_at: u32,
}

/// Delayed meteor landing for Fallen Sky.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FallenSkyDrop {
    pub caster: Entity,
    pub team: Team,
    pub at: Vec2,
    pub land_tick: u32,
    pub amp_bp: i32,
}

/// World-level runtime state for Wave F4b neutral artifacts.
/// Empty by default, contributing zero bytes to `StateHash` when unused.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NeutralItemsState {
    pub seeds_zones: Vec<SeedsZone>,
    pub safety_bubbles: Vec<SafetyBubbleState>,
    pub spellslingers: Vec<SpellslingerBuff>,
    pub pendulums: Vec<PendulumPool>,
    pub vile_counters: Vec<VilePhialCounter>,
    pub dots: Vec<NeutralDot>,
    pub rattlecages: Vec<DamageAccum>,
    pub catalysts: Vec<DamageAccum>,
    pub fallen_skies: Vec<FallenSkyDrop>,
    /// Heroes whose Divine Regalia broke on death (M4).
    pub broken_regalia: Vec<Entity>,
    /// Seats with Dormant Curio next-craft potency boost (`(slot, bonus_pct)`).
    pub curio_boost: Vec<(SlotId, i32)>,
    /// Red Ledger marked target per seat (`(slot, target_hero)`).
    pub red_ledger_marks: Vec<(SlotId, Entity)>,
    /// Next trample tick per Giant's Ring carrier.
    pub trample_next: Vec<(Entity, u32)>,
}

impl StateHash for NeutralItemsState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.seeds_zones.is_empty()
            && self.safety_bubbles.is_empty()
            && self.spellslingers.is_empty()
            && self.pendulums.is_empty()
            && self.vile_counters.is_empty()
            && self.dots.is_empty()
            && self.rattlecages.is_empty()
            && self.catalysts.is_empty()
            && self.fallen_skies.is_empty()
            && self.broken_regalia.is_empty()
            && self.curio_boost.is_empty()
            && self.red_ledger_marks.is_empty()
            && self.trample_next.is_empty()
        {
            return;
        }
        fnv.u8(0xEA);
        fnv.u32(self.seeds_zones.len() as u32);
        for z in &self.seeds_zones {
            z.owner.state_hash(fnv);
            fnv.team(z.team);
            z.at.state_hash(fnv);
            fnv.i32(z.radius);
            fnv.i32(z.regen_flat);
            fnv.i32(z.regen_pct);
            fnv.u32(z.ticks_left);
        }
        fnv.u32(self.safety_bubbles.len() as u32);
        for b in &self.safety_bubbles {
            b.entity.state_hash(fnv);
            fnv.i32(b.left);
            fnv.u32(b.restore_at);
        }
        fnv.u32(self.spellslingers.len() as u32);
        for s in &self.spellslingers {
            s.entity.state_hash(fnv);
            fnv.i32(s.mana_per_pulse);
            fnv.u32(s.interval);
            fnv.u32(s.next_tick);
            fnv.u8(s.pulses_left);
        }
        fnv.u32(self.pendulums.len() as u32);
        for p in &self.pendulums {
            p.entity.state_hash(fnv);
            fnv.i32(p.remaining);
            fnv.i32(p.per_pulse);
            fnv.u32(p.interval);
            fnv.u32(p.next_tick);
            fnv.u8(p.pulses_left);
        }
        fnv.u32(self.vile_counters.len() as u32);
        for v in &self.vile_counters {
            v.attacker.state_hash(fnv);
            v.target.state_hash(fnv);
            fnv.u8(v.hits);
            fnv.u32(v.expires_at);
        }
        fnv.u32(self.dots.len() as u32);
        for d in &self.dots {
            d.source.state_hash(fnv);
            d.target.state_hash(fnv);
            d.item.0.state_hash(fnv);
            fnv.i32(d.damage);
            fnv.u32(d.interval);
            fnv.u32(d.next_tick);
            fnv.u8(d.pulses_left);
            fnv.i32(d.damage_amp_bp);
        }
        fnv.u32(self.rattlecages.len() as u32);
        for r in &self.rattlecages {
            r.entity.state_hash(fnv);
            fnv.i32(r.accum);
            fnv.u32(r.reset_at);
            fnv.u32(r.ready_at);
        }
        fnv.u32(self.catalysts.len() as u32);
        for c in &self.catalysts {
            c.entity.state_hash(fnv);
            fnv.i32(c.accum);
            fnv.u32(c.reset_at);
            fnv.u32(c.ready_at);
        }
        fnv.u32(self.fallen_skies.len() as u32);
        for f in &self.fallen_skies {
            f.caster.state_hash(fnv);
            fnv.team(f.team);
            f.at.state_hash(fnv);
            fnv.u32(f.land_tick);
            fnv.i32(f.amp_bp);
        }
        fnv.u32(self.broken_regalia.len() as u32);
        for &e in &self.broken_regalia {
            e.state_hash(fnv);
        }
        fnv.u32(self.curio_boost.len() as u32);
        for &(slot, pct) in &self.curio_boost {
            fnv.u8(slot.0);
            fnv.i32(pct);
        }
        fnv.u32(self.red_ledger_marks.len() as u32);
        for &(slot, target) in &self.red_ledger_marks {
            fnv.u8(slot.0);
            target.state_hash(fnv);
        }
        fnv.u32(self.trample_next.len() as u32);
        for &(e, t) in &self.trample_next {
            e.state_hash(fnv);
            fnv.u32(t);
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for NeutralItemsState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        let e = crate::engine::Specimen::high();
        Self {
            seeds_zones: vec![SeedsZone {
                owner: e,
                team: Team::Radiant,
                at: Vec2::from_ints(10, 20),
                radius: 400,
                regen_flat: 3,
                regen_pct: 25,
                ticks_left: 240,
            }],
            safety_bubbles: vec![SafetyBubbleState {
                entity: e,
                left: 125,
                restore_at: 240,
            }],
            spellslingers: vec![SpellslingerBuff {
                entity: e,
                mana_per_pulse: 10,
                interval: 60,
                next_tick: 60,
                pulses_left: 4,
            }],
            pendulums: vec![PendulumPool {
                entity: e,
                remaining: 80,
                per_pulse: 10,
                interval: 30,
                next_tick: 30,
                pulses_left: 8,
            }],
            vile_counters: vec![VilePhialCounter {
                attacker: e,
                target: e,
                hits: 2,
                expires_at: 300,
            }],
            dots: vec![NeutralDot {
                source: e,
                target: e,
                item: VILE_PHIAL,
                damage: 40,
                interval: 30,
                next_tick: 30,
                pulses_left: 5,
                damage_amp_bp: rules::NOMINAL_BP,
            }],
            rattlecages: vec![DamageAccum {
                entity: e,
                accum: 100,
                reset_at: 210,
                ready_at: 0,
            }],
            catalysts: vec![DamageAccum {
                entity: e,
                accum: 50,
                reset_at: 180,
                ready_at: 3,
            }],
            fallen_skies: vec![FallenSkyDrop {
                caster: e,
                team: Team::Dire,
                at: Vec2::from_ints(100, 200),
                land_tick: 30,
                amp_bp: rules::NOMINAL_BP,
            }],
            broken_regalia: vec![e],
            curio_boost: vec![(SlotId(0), 30)],
            red_ledger_marks: vec![(SlotId(0), e)],
            trample_next: vec![(e, 15)],
        }
    }
}

/// Compute Stonefeather Satchel's active-mode carried stats (Feathers vs Stones).
/// Newly crafted items default to `active = true` (Feathers); toggling switches to Stones.
pub(crate) fn stonefeather_bonus(active: bool) -> bota_core::Carried {
    let Some(def) = item_def(STONEFEATHER_SATCHEL) else {
        return bota_core::Carried::default();
    };
    if !active {
        // Stones mode: +5 armor, +30% knockback resistance.
        bota_core::Carried {
            armor: Fixed::from_int(def.value_int("rocks_armor")),
            knockback_resist_bp: def.value_int("knockback_resistance") * 100,
            ..bota_core::Carried::default()
        }
    } else {
        // Feathers mode: +15 flat movement speed.
        bota_core::Carried {
            flat_move_speed: def.value_int("feather_movespeed"),
            ..bota_core::Carried::default()
        }
    }
}

/// Scale an enchantment's carried stats by Enchanter's Bauble bonus percentage (`100 + pct`).
pub(crate) fn scale_enchantment_carried(
    c: bota_core::Carried,
    artifact_level: u8,
    ench_level: u8,
) -> bota_core::Carried {
    let Some(def) = item_def(ENCHANTERS_BAUBLE) else {
        return c;
    };
    let base = def.value_int("enchantment_bonus_base");
    let growth = def.value_int("enchantment_bonus_growth");
    let steps = i32::from(ench_level.max(1).saturating_sub(1))
        .max(i32::from(artifact_level.saturating_sub(1)));
    let mult = 100 + base + growth * steps.min(1);
    let scale = |v: i32| v * mult / 100;
    let scale_pos = |v: i32| if v > 0 { scale(v) } else { v };
    let scale_fixed = |f: Fixed| {
        if f > Fixed::ZERO {
            Fixed {
                raw: (i64::from(f.raw) * i64::from(mult) / 100) as i32,
            }
        } else {
            f
        }
    };
    bota_core::Carried {
        attributes: bota_proto::Attributes {
            strength: scale_fixed(c.attributes.strength),
            agility: scale_fixed(c.attributes.agility),
            intelligence: scale_fixed(c.attributes.intelligence),
        },
        move_speed: scale_pos(c.move_speed),
        flat_move_speed: scale_pos(c.flat_move_speed),
        move_speed_pct: scale_pos(c.move_speed_pct),
        damage: scale_pos(c.damage),
        base_damage_pct: scale_pos(c.base_damage_pct),
        attack_speed: scale_pos(c.attack_speed),
        armor: scale_fixed(c.armor),
        hp: scale_pos(c.hp),
        hp_pct: scale_pos(c.hp_pct),
        mana: scale_pos(c.mana),
        mana_pct: scale_pos(c.mana_pct),
        hp_regen: scale_fixed(c.hp_regen),
        mana_regen: scale_fixed(c.mana_regen),
        evasion: bota_core::Odds::parts(
            ((u64::from(c.evasion.get()) * mult.max(0) as u64) / 100)
                .min(u64::from(bota_core::Odds::WHOLE)) as u32,
        ),
        magic_resist_bp: scale_pos(c.magic_resist_bp),
        lifesteal_pct: scale_pos(c.lifesteal_pct),
        spell_lifesteal_pct: scale_pos(c.spell_lifesteal_pct),
        restoration_amp_bp: scale_pos(c.restoration_amp_bp),
        spell_amp_pct: scale_pos(c.spell_amp_pct),
        status_resist_bp: scale_pos(c.status_resist_bp),
        mana_cost_cut_bp: scale_pos(c.mana_cost_cut_bp),
        cast_speed_pct: scale_pos(c.cast_speed_pct),
        cast_range_bonus: scale_pos(c.cast_range_bonus),
        cooldown_cut_bp: scale_pos(c.cooldown_cut_bp),
        melee_range: scale_pos(c.melee_range),
        ranged_range: scale_pos(c.ranged_range),
        night_vision: scale_pos(c.night_vision),
        max_hp_regen_bp: scale_pos(c.max_hp_regen_bp),
        bonus_gpm: scale_pos(c.bonus_gpm),
        primary_stat: scale_pos(c.primary_stat),
        primary_stat_universal: scale_pos(c.primary_stat_universal),
        debuff_amp_pct: scale_pos(c.debuff_amp_pct),
        attack_magic_damage: scale_pos(c.attack_magic_damage),
        bat_reduce_pct: scale_pos(c.bat_reduce_pct),
        knockback_resist_bp: scale_pos(c.knockback_resist_bp),
        ..c
    }
}

impl World {
    /// Clears per-entity (and optional per-slot) neutral artifact runtime state.
    /// When `keep_persistent` is true (normal hero death), preserves `broken_regalia`,
    /// `curio_boost`, `red_ledger_marks`, and `seeds_zones` while purging active combat
    /// transients so immediate buyback cannot inherit stale DoTs, pendulums, or drops.
    pub(crate) fn clear_neutral_items_rt_for(
        &mut self,
        entity: Entity,
        slot: Option<SlotId>,
        keep_persistent: bool,
    ) {
        let rt = &mut self.neutral_items_rt;
        rt.safety_bubbles.retain(|b| b.entity != entity);
        rt.spellslingers.retain(|s| s.entity != entity);
        rt.pendulums.retain(|p| p.entity != entity);
        rt.vile_counters
            .retain(|v| v.attacker != entity && v.target != entity);
        rt.dots.retain(|d| d.source != entity && d.target != entity);
        rt.rattlecages.retain(|r| r.entity != entity);
        rt.catalysts.retain(|c| c.entity != entity);
        rt.fallen_skies.retain(|f| f.caster != entity);
        rt.trample_next.retain(|&(e, _)| e != entity);
        if !keep_persistent {
            rt.broken_regalia.retain(|&e| e != entity);
            rt.seeds_zones.retain(|z| z.owner != entity);
            rt.red_ledger_marks.retain(|&(_, target)| target != entity);
            if let Some(s) = slot {
                self.clear_neutral_items_rt_slot(s);
            }
        }
    }

    /// Clears seat-scoped neutral artifact runtime entries (`curio_boost`, `red_ledger_marks`).
    pub(crate) fn clear_neutral_items_rt_slot(&mut self, slot: SlotId) {
        self.neutral_items_rt
            .curio_boost
            .retain(|&(s, _)| s != slot);
        self.neutral_items_rt
            .red_ledger_marks
            .retain(|&(s, _)| s != slot);
    }

    /// Neutral artifact potency multiplier in percent (`100` = nominal, `120` with Evolved,
    /// `130` with Dormant Curio next-craft boost, additive).
    fn neutral_potency_mult(&self, entity: Entity) -> i32 {
        100 + self
            .stats
            .get(entity)
            .map_or(0, |s| s.bonus_potency_pct.max(0))
    }

    /// Completes a channelled neutral artifact active (`Forager's Kit`).
    pub(crate) fn complete_neutral_active(&mut self, user: Entity, item: ItemId) {
        if item == FORAGERS_KIT {
            self.complete_foragers_kit(user);
        }
    }

    /// Returns the carrier's equipped neutral artifact ID, if alive and not an illusion.
    fn equipped_neutral_artifact(&self, entity: Entity) -> Option<ItemId> {
        if self.wears_illusion(entity) {
            return None;
        }
        self.inventory
            .get(entity)
            .and_then(|bag| bag.neutral.as_ref())
            .map(|n| n.artifact.id)
    }

    /// Dispatches `UseSpec::NeutralActive` by `ItemId`.
    pub(crate) fn use_neutral_active(
        &mut self,
        user: Entity,
        item: ItemId,
        target: Target,
        reach: i32,
    ) -> bool {
        match item {
            POGO_STICK => self.use_pogo_stick(user, item),
            RED_LEDGER => self.use_red_ledger(user),
            FORAGERS_KIT => self.use_foragers_kit(user),
            SEEDS_OF_SERENITY => self.use_seeds_of_serenity(user, target, reach),
            MANA_DRAUGHT => self.use_mana_draught(user, item, target, reach),
            PSYCHIC_HEADBAND => self.use_psychic_headband(user, item, target, reach),
            JIDI_POLLEN_BAG => self.use_jidi_pollen_bag(user, item),
            BRICK => self.use_brick(user, item, target, reach),
            FLICKER => self.use_flicker(user),
            FALLEN_SKY => self.use_fallen_sky(user, target, reach),
            HEAVY_BLADE => self.use_heavy_blade(user, item, target, reach),
            RIFTSHADOW_PRISM => self.use_riftshadow_prism(user),
            _ => false,
        }
    }

    // ── Tier 1 Actives ───────────────────────────────────────────────────────

    fn use_pogo_stick(&mut self, user: Entity, item: ItemId) -> bool {
        let (Some(def), Some(from), Some(team)) = (
            item_def(item),
            self.transform.get(user).copied(),
            self.team.get(user).copied(),
        ) else {
            return false;
        };
        if self.push.contains(user) {
            return false;
        }
        let dist = def.value_int("leap_distance").max(1);
        let speed = def.value_int("leap_speed").max(1);
        let aim = clamp_to_map(point_ahead(from.pos, from.facing, rules::units(dist)));
        let dur_ms = (dist * 1000 / speed).max(100);
        let duration = ticks_of_ms(dur_ms).max(1);
        self.push.insert(
            user,
            Push {
                source: user,
                inflictor: Inflictor::Item(item),
                team,
                aim,
                speed: Fixed::ZERO,
                clear: from.pos,
                effect: None,
                phase: PushPhase::Arc {
                    from: from.pos,
                    started: self.tick,
                    duration,
                    height: 0,
                    tree_radius: 0,
                    landing: None,
                },
            },
        );
        self.forget_walk(user);
        true
    }

    fn use_red_ledger(&mut self, user: Entity) -> bool {
        let (Some(slot), Some(side)) =
            (self.owner.get(user).copied(), self.team.get(user).copied())
        else {
            return false;
        };
        // Mark the highest-level enemy hero (cycling if already marked).
        let mut enemies: Vec<(u8, Entity)> = self
            .seats
            .iter()
            .filter(|s| s.team != side)
            .filter_map(|s| {
                let hero = s.unit?;
                let lvl = self.level.get(hero).map_or(1, |l| l.0);
                Some((lvl, hero))
            })
            .collect();
        if enemies.is_empty() {
            return false;
        }
        enemies.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        let prev = self
            .neutral_items_rt
            .red_ledger_marks
            .iter()
            .find(|(s, _)| *s == slot)
            .map(|(_, e)| *e);
        let chosen = if enemies.len() > 1 && prev == Some(enemies[0].1) {
            enemies[1].1
        } else {
            enemies[0].1
        };
        if let Some(entry) = self
            .neutral_items_rt
            .red_ledger_marks
            .iter_mut()
            .find(|(s, _)| *s == slot)
        {
            entry.1 = chosen;
        } else {
            self.neutral_items_rt.red_ledger_marks.push((slot, chosen));
        }
        true
    }

    fn use_foragers_kit(&mut self, user: Entity) -> bool {
        // Channel starts here; gold is awarded on channel completion in `complete_foragers_kit`.
        self.seat_of(user).is_some()
    }

    fn complete_foragers_kit(&mut self, user: Entity) {
        let (Some(def), Some(seat_idx)) = (item_def(FORAGERS_KIT), self.seat_of(user)) else {
            return;
        };
        let mult = self.neutral_potency_mult(user);
        let gold = def.value_int("gold_amount").max(0) * mult / 100;
        if gold > 0 {
            self.seats[seat_idx].earn_gold(gold, GoldPool::Reliable);
        }
    }

    fn use_seeds_of_serenity(&mut self, user: Entity, target: Target, reach: i32) -> bool {
        let (Some(def), Some(from), Some(team), Target::Pos(at)) = (
            item_def(SEEDS_OF_SERENITY),
            self.pos(user),
            self.team.get(user).copied(),
            target,
        ) else {
            return false;
        };
        let at = clamp_to_map(at);
        if !from.within(at, rules::units(reach)) {
            return false;
        }
        let radius = self.widened_of(user, def.value_int("radius")).to_int();
        let duration = def.value_ticks("duration").max(1);
        if self.neutral_items_rt.seeds_zones.len() >= MAX_SEEDS_ZONES {
            self.neutral_items_rt.seeds_zones.remove(0);
        }
        self.neutral_items_rt.seeds_zones.push(SeedsZone {
            owner: user,
            team,
            at,
            radius,
            regen_flat: def.value_int("aura_health_regen"),
            regen_pct: def.value_int("aura_health_regen_pct"),
            ticks_left: duration,
        });
        true
    }

    // ── Tier 2 Actives ───────────────────────────────────────────────────────

    fn use_mana_draught(&mut self, user: Entity, item: ItemId, target: Target, reach: i32) -> bool {
        let Some(def) = item_def(item) else {
            return false;
        };
        let on = match target {
            Target::Unit(wire) => match self.of_wire(wire) {
                Some(u) if self.alive(u) && self.team.get(u) == self.team.get(user) => {
                    if u != user && !self.within_reach(user, u, rules::units(reach)) {
                        return false;
                    }
                    u
                }
                _ => return false,
            },
            Target::None | Target::Pos(_) => user,
        };
        let max_mana = self.stats.get(on).map_or(0, |s| s.max_mana.to_int().max(0));
        let mult = self.neutral_potency_mult(user);
        let flat = def.value_int("mana_restore") * mult / 100;
        let pct = def.value_int("mana_restore_pct") * mult / 100;
        let total = flat + max_mana * pct / 100;
        let ticks = def.value_ticks("heal_duration").max(1);
        let per_tick = bota_core::mend_per_tick(total, ticks);
        self.put_modifier(
            on,
            Modifier::new(
                ModifierKind::Clarity {
                    per_tick,
                    breaks: false,
                },
                Some(user),
                Some(Inflictor::Item(item)),
                Some(ticks),
            ),
        );
        true
    }

    fn use_psychic_headband(
        &mut self,
        user: Entity,
        item: ItemId,
        target: Target,
        reach: i32,
    ) -> bool {
        let (Some(def), Target::Unit(wire)) = (item_def(item), target) else {
            return false;
        };
        let Some(on) = self.of_wire(wire).filter(|&u| self.living_unit(u)) else {
            return false;
        };
        let (Some(u_side), Some(t_side)) =
            (self.team.get(user).copied(), self.team.get(on).copied())
        else {
            return false;
        };
        if u_side == t_side
            || self
                .stats
                .get(on)
                .is_none_or(|s| s.invulnerable || s.spell_immune)
        {
            return false;
        }
        if !self.item_wave_c.reflecting
            && (!self.can_see_of(user, on) || !self.within_reach(user, on, rules::units(reach)))
        {
            return false;
        }
        if self.check_item_spell_shield(user, on, item) {
            return true;
        }
        let (Some(u_pos), Some(t_pos)) = (self.pos(user), self.pos(on)) else {
            return false;
        };
        let dir = super::item_wave_c::direction_or_facing(u_pos, t_pos, self.facing_of(user));
        let push_len = def.value_int("push_length").max(1);
        let push_ticks = def.value_ticks("push_duration").max(1);
        self.start_linear_push(user, item, on, Some(dir), push_len, push_ticks)
    }

    fn use_jidi_pollen_bag(&mut self, user: Entity, item: ItemId) -> bool {
        let (Some(def), Some(at), Some(side)) =
            (item_def(item), self.pos(user), self.team.get(user).copied())
        else {
            return false;
        };
        let radius = self.widened_of(user, def.value_int("debuff_radius"));
        let duration = def.value_ticks("debuff_duration").max(1);
        let interval = def.value_ticks("damage_interval").max(1);
        let pulses = (duration / interval).clamp(1, u32::from(u8::MAX)) as u8;
        let hp_pct = def.value_int("hp_damage");
        let amp_bp = self.outgoing_spell_amp_bp(Some(user), DamageKind::Magical);
        let enemies = self.area_enemies(at, side, radius, false);
        for enemy in enemies {
            self.grant_modifier(user, enemy, (item, def), 0);
            let max_hp = self
                .stats
                .get(enemy)
                .map_or(0, |s| s.max_hp.to_int().max(0));
            let per_pulse = (max_hp * hp_pct / 100 / i32::from(pulses)).max(1);
            self.neutral_items_rt
                .dots
                .retain(|d| !(d.target == enemy && d.item == item));
            if self.neutral_items_rt.dots.len() >= MAX_NEUTRAL_DOTS {
                self.neutral_items_rt.dots.remove(0);
            }
            self.neutral_items_rt.dots.push(NeutralDot {
                source: user,
                target: enemy,
                item,
                damage: per_pulse,
                interval,
                next_tick: self.tick + interval,
                pulses_left: pulses,
                damage_amp_bp: amp_bp,
            });
            self.refresh_stats_of(enemy);
        }
        true
    }

    fn use_brick(&mut self, user: Entity, item: ItemId, target: Target, reach: i32) -> bool {
        let (Some(def), Target::Unit(wire)) = (item_def(item), target) else {
            return false;
        };
        let Some(on) = self.of_wire(wire).filter(|&u| self.living_unit(u)) else {
            return false;
        };
        let (Some(u_side), Some(t_side)) =
            (self.team.get(user).copied(), self.team.get(on).copied())
        else {
            return false;
        };
        if u_side == t_side
            || self
                .stats
                .get(on)
                .is_none_or(|s| s.invulnerable || s.spell_immune)
        {
            return false;
        }
        if !self.item_wave_c.reflecting
            && (!self.can_see_of(user, on) || !self.within_reach(user, on, rules::units(reach)))
        {
            return false;
        }
        if self.check_item_spell_shield(user, on, item) {
            return true;
        }
        // Drain up to `barrier_damage` from active barriers first, then deal `damage` Magical.
        let mult = self.neutral_potency_mult(user);
        let barrier_dmg = def.value_int("barrier_damage").max(0) * mult / 100;
        if barrier_dmg > 0 {
            let mut rem = barrier_dmg;
            if let Some(mods) = self.modifiers.get_mut(on) {
                for held in mods.0.iter_mut() {
                    if rem <= 0 {
                        break;
                    }
                    if held.ticks_left == Some(0) {
                        continue;
                    }
                    match &mut held.kind {
                        ModifierKind::RuneShield { left }
                        | ModifierKind::ConsecratedBarrier { left, .. }
                        | ModifierKind::Barrier { left, .. } => {
                            let take = rem.min((*left).max(0));
                            *left -= take;
                            rem -= take;
                        }
                        ModifierKind::ItemBuff {
                            item: b_item,
                            index,
                            amount,
                            ..
                        } if bota_core::ITEMS[b_item.0 as usize].modifiers[usize::from(*index)]
                            .barrier
                            .is_some() =>
                        {
                            let take = rem.min((*amount).max(0));
                            *amount -= take;
                            rem -= take;
                        }
                        _ => {}
                    }
                }
            }
            if rem > 0
                && let Some(b) = self
                    .neutral_items_rt
                    .safety_bubbles
                    .iter_mut()
                    .find(|b| b.entity == on)
            {
                let take = rem.min(b.left.max(0));
                b.left -= take;
            }
        }
        let dmg = def.value_int("damage").max(0) * mult / 100;
        let amp_bp = self.outgoing_spell_amp_bp(Some(user), DamageKind::Magical);
        self.push_item_spell_hit(user, item, on, dmg, DamageKind::Magical, amp_bp);
        true
    }

    // ── Tier 4 Actives ───────────────────────────────────────────────────────

    fn use_flicker(&mut self, user: Entity) -> bool {
        let (Some(def), Some(from)) = (item_def(FLICKER), self.pos(user)) else {
            return false;
        };
        // Basic dispel first.
        self.dispel(user, Dispel::Debuffs, DispelPower::Basic);
        let min_r = def.value_int("min_range").max(1);
        let max_r = def.value_int("max_range").max(min_r);
        let span = (max_r - min_r + 1) as u32;
        let mut roll = self.rng.for_unit(Purpose::ItemProc, wire_id(user), 201);
        let dist = min_r + (roll.below(span) as i32);
        let angle = Angle {
            brads: roll.below(65_536) as u16,
        };
        let aim = clamp_to_map(point_ahead(from, angle, rules::units(dist)));
        if let Some(landing) = self.open_ground_back(user, from, aim)
            && let Some(t) = self.transform.get_mut(user)
        {
            t.pos = landing;
        }
        self.disjoint_tracking_projectiles(user);
        self.refresh_stats_of(user);
        true
    }

    fn use_fallen_sky(&mut self, user: Entity, target: Target, reach: i32) -> bool {
        let (Some(def), Some(from), Some(team), Target::Pos(at)) = (
            item_def(FALLEN_SKY),
            self.pos(user),
            self.team.get(user).copied(),
            target,
        ) else {
            return false;
        };
        let aim = clamp_to_map(if from.within(at, rules::units(reach)) {
            at
        } else {
            bota_core::move_towards(from, at, rules::units(reach))
        });
        let land_ticks = def.value_ticks("land_time").max(1);
        let amp_bp = self.outgoing_spell_amp_bp(Some(user), DamageKind::Magical);
        // Hide/invulnerable briefly while falling as a meteor (reuses MantaPhase 1.0s invuln).
        self.disjoint_tracking_projectiles(user);
        self.put_modifier(
            user,
            Modifier::new(
                ModifierKind::MantaPhase,
                Some(user),
                Some(Inflictor::Item(FALLEN_SKY)),
                Some(land_ticks),
            ),
        );
        if self.neutral_items_rt.fallen_skies.len() >= MAX_FALLEN_SKIES {
            self.neutral_items_rt.fallen_skies.remove(0);
        }
        self.neutral_items_rt.fallen_skies.push(FallenSkyDrop {
            caster: user,
            team,
            at: aim,
            land_tick: self.tick + land_ticks,
            amp_bp,
        });
        self.refresh_stats_of(user);
        true
    }

    fn use_heavy_blade(&mut self, user: Entity, item: ItemId, target: Target, reach: i32) -> bool {
        let (Some(def), Some(from), Some(side), Target::Pos(at)) = (
            item_def(item),
            self.pos(user),
            self.team.get(user).copied(),
            target,
        ) else {
            return false;
        };
        let at = clamp_to_map(at);
        if !from.within(at, rules::units(reach)) {
            return false;
        }
        let radius = self.widened_of(user, def.value_int("radius"));
        let mult = def.value_int("damage").max(1);
        let base_atk = self.stats.get(user).map_or(0, |s| s.damage.max(0));
        let dmg = base_atk.saturating_mul(mult).max(mult);
        let amp_bp = self.outgoing_spell_amp_bp(Some(user), DamageKind::Magical);
        let enemies = self.area_enemies(at, side, radius, false);
        for enemy in enemies {
            self.push_item_spell_hit(user, item, enemy, dmg, DamageKind::Magical, amp_bp);
        }
        true
    }

    fn use_riftshadow_prism(&mut self, user: Entity) -> bool {
        let (Some(def), Some(team), Some(slot), Some(kind), Some(from)) = (
            item_def(RIFTSHADOW_PRISM),
            self.team.get(user).copied(),
            self.owner.get(user).copied(),
            self.hero.get(user).copied(),
            self.transform.get(user).copied(),
        ) else {
            return false;
        };
        // Pay 4% current HP cost (non-lethal).
        let hp_cost_pct = def.value_int("health_cost").clamp(0, 99);
        if hp_cost_pct > 0
            && let Some(pool) = self.health.get_mut(user)
        {
            let cut = pool.hp * Fixed::from_ratio(hp_cost_pct, 100);
            pool.hp = (pool.hp - cut).max(Fixed::ONE);
        }
        let duration_ticks = def.value_ticks("duration").max(1);
        let dealt_bp = def.value_int("outgoing_damage").max(0) * rules::NOMINAL_BP / 100;
        let taken_bp = def.value_int("incoming_damage").max(100) * rules::NOMINAL_BP / 100;
        let potency_pct = def.value_int("illusion_effectiveness").clamp(0, 100) as u8;
        let reach = self.hull.get(user).map_or(Fixed::ZERO, |h| h.collision) * Fixed::from_int(3);
        let mut at = point_ahead(from.pos, from.facing, reach);
        if !self.clearance.stands_clear(at) {
            at = from.pos;
        }
        let level = self
            .level
            .get(user)
            .copied()
            .unwrap_or(crate::game::Level(1));
        let illusion = self.spawn_hero(team, at, slot, kind);
        let book = self.abilities.get(user).cloned();
        let mut bag = self.inventory.get(user).cloned();
        for stack in bag.iter_mut().flat_map(|b| b.every_stack_mut()) {
            stack.rune = None;
        }
        self.level.insert(illusion, level);
        if let Some(book) = book {
            self.abilities.insert(illusion, book);
        }
        if let Some(bag) = bag {
            self.inventory.insert(illusion, bag);
        }
        let kept: Vec<Modifier> = self
            .modifiers
            .get(user)
            .into_iter()
            .flat_map(|on_it| on_it.active().copied())
            .filter(|held| effect_def(held.kind.effect_id()).is_some_and(|d| d.kept_through_death))
            .collect();
        for held in kept {
            self.put_modifier(illusion, held);
        }
        if let Some(t) = self.transform.get_mut(illusion) {
            t.facing = from.facing;
        }
        self.set_order(illusion, UnitOrder::Stand);
        self.illusion.insert(
            illusion,
            Illusion {
                of: user,
                made: self.tick,
                dealt_bp,
                taken_bp,
                item_potency: ItemPotency::from_percent(potency_pct),
            },
        );
        let price = 2 * i32::from(level.0);
        self.bounty.insert(
            illusion,
            Bounty {
                gold: bota_core::GoldRange::exactly(price),
                bonus: 0,
                xp: price,
                team: 0,
            },
        );
        self.put_modifier(
            illusion,
            Modifier::new(
                ModifierKind::Illusion,
                Some(user),
                Some(Inflictor::Item(RIFTSHADOW_PRISM)),
                None,
            ),
        );
        self.put_modifier(
            illusion,
            Modifier::new(
                ModifierKind::TimedLife,
                Some(user),
                Some(Inflictor::Item(RIFTSHADOW_PRISM)),
                Some(duration_ticks),
            ),
        );
        self.refresh_stats_of(illusion);
        let ill_stats = self.stats.get(illusion).copied();
        if let (Some(src_hp), Some(dst_hp)) = (
            self.health.get(user).copied(),
            self.health.get_mut(illusion),
        ) {
            dst_hp.hp = ill_stats.map_or(src_hp.hp, |s| src_hp.hp.min(s.max_hp));
        }
        if let (Some(src_mp), Some(dst_mp)) =
            (self.mana.get(user).copied(), self.mana.get_mut(illusion))
        {
            dst_mp.mana = ill_stats.map_or(src_mp.mana, |s| src_mp.mana.min(s.max_mana));
        }
        true
    }

    // ── Per-Tick Runtime Pass ────────────────────────────────────────────────

    pub(crate) fn tick_neutral_items_rt(&mut self) {
        self.tick_seeds_zones();
        self.tick_safety_bubbles();
        self.tick_spellslingers();
        self.tick_pendulums();
        self.tick_neutral_dots();
        self.tick_stormcrafter();
        self.tick_giants_ring();
        self.tick_fallen_skies();
        let now = self.tick;
        self.neutral_items_rt
            .vile_counters
            .retain(|v| v.expires_at > now);
        self.neutral_items_rt
            .rattlecages
            .retain(|r| r.reset_at > now);
        self.neutral_items_rt.catalysts.retain(|c| c.reset_at > now);
    }

    fn tick_seeds_zones(&mut self) {
        if self.neutral_items_rt.seeds_zones.is_empty() {
            return;
        }
        let zones = std::mem::take(&mut self.neutral_items_rt.seeds_zones);
        let mut kept = Vec::with_capacity(zones.len());
        let entities: Vec<Entity> = self.entities.iter().collect();
        for mut z in zones {
            let reach = rules::units(z.radius);
            for &unit in &entities {
                if !self.alive(unit) || self.team.get(unit) != Some(&z.team) {
                    continue;
                }
                let Some(kind) = self.kind.get(unit).copied() else {
                    continue;
                };
                if kind_def(kind).structure || matches!(kind, UnitKind::Ward | UnitKind::Courier) {
                    continue;
                }
                if !self.pos(unit).is_some_and(|p| p.within(z.at, reach)) {
                    continue;
                }
                let flat_per_tick = Fixed::from_ratio(z.regen_flat, rules::TICKS_PER_SECOND as i32);
                let pct_per_tick = self.stats.get(unit).map_or(Fixed::ZERO, |s| {
                    s.hp_regen * Fixed::from_ratio(z.regen_pct, 100)
                });
                let heal = flat_per_tick + pct_per_tick;
                if heal > Fixed::ZERO {
                    super::restoration::heal(
                        unit,
                        heal,
                        None,
                        &self.stats,
                        &mut self.health,
                        &mut self.modifiers,
                    );
                }
            }
            z.ticks_left = z.ticks_left.saturating_sub(1);
            if z.ticks_left > 0 {
                kept.push(z);
            }
        }
        self.neutral_items_rt.seeds_zones = kept;
    }

    fn tick_safety_bubbles(&mut self) {
        let Some(def) = item_def(SAFETY_BUBBLE) else {
            return;
        };
        let shield_max = def.value_int("shield").max(0);
        if shield_max == 0 {
            return;
        }
        let now = self.tick;
        // Ensure every living Safety Bubble carrier has an initialized barrier entry.
        let carriers: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&e| self.alive(e) && self.equipped_neutral_artifact(e) == Some(SAFETY_BUBBLE))
            .collect();
        for e in &carriers {
            if let Some(entry) = self
                .neutral_items_rt
                .safety_bubbles
                .iter_mut()
                .find(|b| b.entity == *e)
            {
                if entry.left < shield_max && now >= entry.restore_at {
                    entry.left = shield_max;
                }
            } else {
                self.neutral_items_rt
                    .safety_bubbles
                    .push(SafetyBubbleState {
                        entity: *e,
                        left: shield_max,
                        restore_at: now,
                    });
            }
        }
        self.neutral_items_rt
            .safety_bubbles
            .retain(|b| carriers.contains(&b.entity));
    }

    fn tick_spellslingers(&mut self) {
        if self.neutral_items_rt.spellslingers.is_empty() {
            return;
        }
        let now = self.tick;
        let list = std::mem::take(&mut self.neutral_items_rt.spellslingers);
        let mut kept = Vec::with_capacity(list.len());
        for mut s in list {
            if !self.alive(s.entity) {
                continue;
            }
            if now >= s.next_tick {
                if let (Some(pool), Some(st)) =
                    (self.mana.get_mut(s.entity), self.stats.get(s.entity))
                {
                    pool.mana = (pool.mana + Fixed::from_int(s.mana_per_pulse)).min(st.max_mana);
                }
                s.pulses_left = s.pulses_left.saturating_sub(1);
                s.next_tick = now + s.interval;
            }
            if s.pulses_left > 0 {
                kept.push(s);
            }
        }
        self.neutral_items_rt.spellslingers = kept;
    }

    fn tick_pendulums(&mut self) {
        if self.neutral_items_rt.pendulums.is_empty() {
            return;
        }
        let now = self.tick;
        let list = std::mem::take(&mut self.neutral_items_rt.pendulums);
        let mut kept = Vec::with_capacity(list.len());
        for mut p in list {
            if !self.alive(p.entity) {
                continue;
            }
            if now >= p.next_tick && p.remaining > 0 {
                let dmg = if p.pulses_left <= 1 {
                    p.remaining
                } else {
                    p.per_pulse.min(p.remaining)
                };
                p.remaining -= dmg;
                p.pulses_left = p.pulses_left.saturating_sub(1);
                p.next_tick = now + p.interval;
                if dmg > 0 {
                    self.push_sparing(
                        Some(p.entity),
                        p.entity,
                        dmg,
                        DamageKind::Pure,
                        Some(Inflictor::Item(PROPHETS_PENDULUM)),
                        true,
                    );
                }
            }
            if p.pulses_left > 0 && p.remaining > 0 {
                kept.push(p);
            }
        }
        self.neutral_items_rt.pendulums = kept;
    }

    fn tick_neutral_dots(&mut self) {
        if self.neutral_items_rt.dots.is_empty() {
            return;
        }
        let now = self.tick;
        let list = std::mem::take(&mut self.neutral_items_rt.dots);
        let mut kept = Vec::with_capacity(list.len());
        for mut d in list {
            if !self.alive(d.target) {
                continue;
            }
            // Drop immediately if the associated basic-dispellable debuff was dispelled.
            let still_debuffed = self.modifiers.get(d.target).is_some_and(|m| {
                m.active().any(|held| {
                    matches!(held.kind, ModifierKind::ItemBuff { item, .. } if item == d.item)
                })
            });
            if !still_debuffed {
                continue;
            }
            if now >= d.next_tick {
                self.push_item_spell_hit(
                    d.source,
                    d.item,
                    d.target,
                    d.damage,
                    DamageKind::Magical,
                    d.damage_amp_bp,
                );
                d.pulses_left = d.pulses_left.saturating_sub(1);
                d.next_tick = now + d.interval;
            }
            if d.pulses_left > 0 {
                kept.push(d);
            }
        }
        self.neutral_items_rt.dots = kept;
    }

    fn tick_stormcrafter(&mut self) {
        let Some(def) = item_def(STORMCRAFTER) else {
            return;
        };
        let range = def.value_int("range");
        let dmg = def.value_int("damage");
        let slow = def.value_int("slow");
        let slow_ticks = def.value_ticks("slow_duration").max(1);
        let max_targets = def.value_int("max_targets").max(1) as usize;
        let carriers: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&e| {
                self.alive(e)
                    && self.equipped_neutral_artifact(e) == Some(STORMCRAFTER)
                    && self
                        .inventory
                        .get(e)
                        .and_then(|b| b.neutral.as_ref())
                        .is_some_and(|n| n.artifact.cooldown == 0)
            })
            .collect();
        for carrier in carriers {
            let (Some(at), Some(side)) = (self.pos(carrier), self.team.get(carrier).copied())
            else {
                continue;
            };
            let reach = self.widened_of(carrier, range);
            let mut foes = self.area_enemies(at, side, reach, false);
            if foes.is_empty() {
                continue;
            }
            foes.truncate(max_targets);
            let amp_bp = self.outgoing_spell_amp_bp(Some(carrier), DamageKind::Magical);
            for foe in foes {
                self.push_item_spell_hit(
                    carrier,
                    STORMCRAFTER,
                    foe,
                    dmg,
                    DamageKind::Magical,
                    amp_bp,
                );
                self.put_modifier(
                    foe,
                    Modifier::new(
                        ModifierKind::Slowed { pct: slow },
                        Some(carrier),
                        Some(Inflictor::Item(STORMCRAFTER)),
                        Some(slow_ticks),
                    ),
                );
            }
            let cd = self.item_cooldown(carrier, STORMCRAFTER);
            if let Some(n) = self
                .inventory
                .get_mut(carrier)
                .and_then(|b| b.neutral.as_mut())
            {
                n.artifact.cooldown = cd;
            }
        }
    }

    fn tick_giants_ring(&mut self) {
        let Some(def) = item_def(GIANTS_RING) else {
            return;
        };
        let radius = def.value_int("damage_radius").max(1);
        let pct_str = def.value_int("pct_str_damage_per_second").max(0);
        let now = self.tick;
        let interval = rules::TICKS_PER_SECOND / 2; // 0.5s ticks
        let carriers: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&e| self.alive(e) && self.equipped_neutral_artifact(e) == Some(GIANTS_RING))
            .collect();
        for &carrier in &carriers {
            let due = self
                .neutral_items_rt
                .trample_next
                .iter()
                .find(|(e, _)| *e == carrier)
                .is_none_or(|(_, t)| now >= *t);
            if !due {
                continue;
            }
            if let Some(entry) = self
                .neutral_items_rt
                .trample_next
                .iter_mut()
                .find(|(e, _)| *e == carrier)
            {
                entry.1 = now + interval;
            } else {
                self.neutral_items_rt
                    .trample_next
                    .push((carrier, now + interval));
            }
            let (Some(at), Some(side), Some(st)) = (
                self.pos(carrier),
                self.team.get(carrier).copied(),
                self.stats.get(carrier).copied(),
            ) else {
                continue;
            };
            let str_val = st.attributes.strength.to_int().max(0);
            let dmg = str_val * pct_str / 100 / 2; // half-second tick
            if dmg <= 0 {
                continue;
            }
            let reach = self.widened_of(carrier, radius);
            let amp_bp = self.outgoing_spell_amp_bp(Some(carrier), DamageKind::Magical);
            let foes = self.area_enemies(at, side, reach, false);
            for foe in foes {
                self.push_item_spell_hit(
                    carrier,
                    GIANTS_RING,
                    foe,
                    dmg,
                    DamageKind::Magical,
                    amp_bp,
                );
            }
        }
        self.neutral_items_rt
            .trample_next
            .retain(|(e, _)| carriers.contains(e));
    }

    fn tick_fallen_skies(&mut self) {
        if self.neutral_items_rt.fallen_skies.is_empty() {
            return;
        }
        let Some(def) = item_def(FALLEN_SKY) else {
            return;
        };
        let now = self.tick;
        let drops = std::mem::take(&mut self.neutral_items_rt.fallen_skies);
        let mut kept = Vec::with_capacity(drops.len());
        let radius = def.value_int("impact_radius");
        let stun_ticks = def.value_ticks("stun_duration").max(1);
        let dmg_units = def.value_int("impact_damage_units");
        let dmg_buildings = def.value_int("impact_damage_buildings");
        let burn_dps_units = def.value_int("burn_dps_units");
        let burn_dps_buildings = def.value_int("burn_dps_buildings");
        let burn_ticks = def.value_ticks("burn_duration").max(1);
        for d in drops {
            if now < d.land_tick {
                kept.push(d);
                continue;
            }
            if !self.alive(d.caster) {
                continue;
            }
            // Teleport caster to landing spot.
            if let Some(from) = self.pos(d.caster)
                && let Some(landing) = self.open_ground_back(d.caster, from, d.at)
                && let Some(t) = self.transform.get_mut(d.caster)
            {
                t.pos = landing;
            }
            let reach = self.widened_of(d.caster, radius);
            let entities: Vec<Entity> = self.entities.iter().collect();
            for unit in entities {
                if !self.alive(unit) || self.team.get(unit) == Some(&d.team) {
                    continue;
                }
                if !self.pos(unit).is_some_and(|p| p.within(d.at, reach)) {
                    continue;
                }
                let Some(unit_kind) = self.kind.get(unit).copied() else {
                    continue;
                };
                if matches!(unit_kind, UnitKind::Ward | UnitKind::Courier) {
                    continue;
                }
                let is_struct = kind_def(unit_kind).structure;
                if self
                    .stats
                    .get(unit)
                    .is_none_or(|s| s.invulnerable || (!is_struct && s.spell_immune))
                {
                    continue;
                }
                let mult = self.neutral_potency_mult(d.caster);
                let impact = (if is_struct { dmg_buildings } else { dmg_units }) * mult / 100;
                let dps = (if is_struct {
                    burn_dps_buildings
                } else {
                    burn_dps_units
                }) * mult
                    / 100;
                self.push_item_spell_hit(
                    d.caster,
                    FALLEN_SKY,
                    unit,
                    impact,
                    DamageKind::Magical,
                    d.amp_bp,
                );
                if !is_struct {
                    self.put_modifier(
                        unit,
                        Modifier::new(
                            ModifierKind::Stunned,
                            Some(d.caster),
                            Some(Inflictor::Item(FALLEN_SKY)),
                            Some(stun_ticks),
                        ),
                    );
                }
                self.put_modifier(
                    unit,
                    Modifier::new(
                        ModifierKind::MeteorBurn {
                            dps,
                            slow_pct: 0,
                            building_pct: 100,
                            since: self.tick,
                            damage_amp_bp: d.amp_bp,
                        },
                        Some(d.caster),
                        Some(Inflictor::Item(FALLEN_SKY)),
                        Some(burn_ticks + 1),
                    ),
                );
            }
            self.refresh_stats_of(d.caster);
        }
        self.neutral_items_rt.fallen_skies = kept;
    }

    // ── Combat & Cast Hooks ──────────────────────────────────────────────────

    /// Called when an attack blow lands (`strike.rs`). Handles Gunpowder Gauntlets,
    /// Defiant Shell, Vile Phial, Serrated Shiv, and Mind Breaker.
    pub(crate) fn on_attack_landed_neutral(
        &mut self,
        attacker: Entity,
        victim: Entity,
        dealt: i32,
    ) {
        if !self.foes(attacker, victim) {
            return;
        }
        // Attacker-side procs (skip structures/wards/couriers).
        let valid_target = self.kind.get(victim).is_some_and(|k| {
            !kind_def(*k).structure && !matches!(k, UnitKind::Ward | UnitKind::Courier)
        });
        if valid_target && let Some(art) = self.equipped_neutral_artifact(attacker) {
            match art {
                GUNPOWDER_GAUNTLETS => self.proc_gunpowder_gauntlets(attacker, victim),
                VILE_PHIAL => self.proc_vile_phial(attacker, victim),
                SERRATED_SHIV => self.proc_serrated_shiv(attacker, victim),
                MIND_BREAKER => self.proc_mind_breaker(attacker, victim),
                _ => {}
            }
        }
        // Defender-side Defiant Shell counter-attack.
        if dealt > 0 && self.equipped_neutral_artifact(victim) == Some(DEFIANT_SHELL) {
            self.proc_defiant_shell(victim, attacker);
        }
    }

    fn proc_gunpowder_gauntlets(&mut self, attacker: Entity, victim: Entity) {
        let ready = self
            .inventory
            .get(attacker)
            .and_then(|b| b.neutral.as_ref())
            .is_some_and(|n| n.artifact.cooldown == 0);
        if !ready {
            return;
        }
        let Some(def) = item_def(GUNPOWDER_GAUNTLETS) else {
            return;
        };
        let mult = self.neutral_potency_mult(attacker);
        let bonus = def.value_int("bonus_damage") * mult / 100;
        let splash_radius = def.value_int("splash_radius");
        let splash_pct = def.value_int("splash_pct");
        let cd = self.item_cooldown(attacker, GUNPOWDER_GAUNTLETS);
        if let Some(n) = self
            .inventory
            .get_mut(attacker)
            .and_then(|b| b.neutral.as_mut())
        {
            n.artifact.cooldown = cd;
        }
        let amp_bp = self.outgoing_damage_amp_bp(Some(attacker), DamageKind::Magical);
        self.push_item_spell_hit(
            attacker,
            GUNPOWDER_GAUNTLETS,
            victim,
            bonus,
            DamageKind::Magical,
            amp_bp,
        );
        let splash_dmg = bonus * splash_pct / 100;
        if splash_dmg > 0
            && let (Some(at), Some(side)) = (self.pos(victim), self.team.get(attacker).copied())
        {
            let reach = self.widened_of(attacker, splash_radius);
            let foes = self.area_enemies(at, side, reach, false);
            for foe in foes {
                if foe != victim {
                    self.push_item_spell_hit(
                        attacker,
                        GUNPOWDER_GAUNTLETS,
                        foe,
                        splash_dmg,
                        DamageKind::Magical,
                        amp_bp,
                    );
                }
            }
        }
    }

    fn proc_defiant_shell(&mut self, defender: Entity, attacker: Entity) {
        if !self.alive(defender)
            || !self.alive(attacker)
            || self.held(defender)
            || self.disarmed(defender)
            || self.structure(attacker)
        {
            return;
        }
        let ready = self
            .inventory
            .get(defender)
            .and_then(|b| b.neutral.as_ref())
            .is_some_and(|n| n.artifact.cooldown == 0);
        if !ready || !self.in_reach(defender, attacker) {
            return;
        }
        let Some(def) = item_def(DEFIANT_SHELL) else {
            return;
        };
        let pct = def.value_int("counter_damage").max(0);
        let atk = self.stats.get(defender).map_or(0, |s| s.damage.max(0));
        let dmg = atk * pct / 100;
        if dmg <= 0 {
            return;
        }
        let cd = self.item_cooldown(defender, DEFIANT_SHELL);
        if let Some(n) = self
            .inventory
            .get_mut(defender)
            .and_then(|b| b.neutral.as_mut())
        {
            n.artifact.cooldown = cd;
        }
        self.push_reflected_hit(
            Some(defender),
            attacker,
            dmg,
            DamageKind::Physical,
            Some(Inflictor::Item(DEFIANT_SHELL)),
        );
    }

    fn proc_vile_phial(&mut self, attacker: Entity, victim: Entity) {
        if self.stats.get(victim).is_some_and(|s| s.spell_immune) {
            return;
        }
        let Some(def) = item_def(VILE_PHIAL) else {
            return;
        };
        let req = def.value_int("required_hits").max(1) as u8;
        let counter_ticks = def.value_ticks("counter_duration").max(1);
        let expires_at = self.tick + counter_ticks;
        let count = if let Some(entry) = self
            .neutral_items_rt
            .vile_counters
            .iter_mut()
            .find(|v| v.attacker == attacker && v.target == victim)
        {
            entry.hits = entry.hits.saturating_add(1);
            entry.expires_at = expires_at;
            entry.hits
        } else {
            if self.neutral_items_rt.vile_counters.len() >= MAX_VILE_COUNTERS {
                self.neutral_items_rt.vile_counters.remove(0);
            }
            self.neutral_items_rt.vile_counters.push(VilePhialCounter {
                attacker,
                target: victim,
                hits: 1,
                expires_at,
            });
            1
        };
        if count >= req {
            self.neutral_items_rt
                .vile_counters
                .retain(|v| !(v.attacker == attacker && v.target == victim));
            self.grant_modifier(attacker, victim, (VILE_PHIAL, def), 0);
            let dur = def.value_ticks("poison_duration").max(1);
            let dps = def.value_int("damage_per_second").max(1);
            let interval = rules::TICKS_PER_SECOND;
            let pulses = (dur / interval).clamp(1, u32::from(u8::MAX)) as u8;
            let amp_bp = self.outgoing_spell_amp_bp(Some(attacker), DamageKind::Magical);
            self.neutral_items_rt
                .dots
                .retain(|d| !(d.target == victim && d.item == VILE_PHIAL));
            if self.neutral_items_rt.dots.len() >= MAX_NEUTRAL_DOTS {
                self.neutral_items_rt.dots.remove(0);
            }
            self.neutral_items_rt.dots.push(NeutralDot {
                source: attacker,
                target: victim,
                item: VILE_PHIAL,
                damage: dps,
                interval,
                next_tick: self.tick + interval,
                pulses_left: pulses,
                damage_amp_bp: amp_bp,
            });
            self.refresh_stats_of(victim);
        }
    }

    fn proc_serrated_shiv(&mut self, attacker: Entity, victim: Entity) {
        let ready = self
            .inventory
            .get(attacker)
            .and_then(|b| b.neutral.as_ref())
            .is_some_and(|n| n.artifact.cooldown == 0);
        if !ready {
            return;
        }
        let Some(def) = item_def(SERRATED_SHIV) else {
            return;
        };
        let chance_pct = def.value_int("proc_chance").clamp(0, 100) as u8;
        let odds = bota_core::Odds::percent(chance_pct);
        let rng = &self.rng;
        let bank = self.prd.get_or_insert_with(attacker, Default::default);
        let source = bank.crit.at(200, || {
            PseudoRandom::new(rng.for_unit(Purpose::ItemProc, wire_id(attacker), 200))
        });
        if !source.roll(odds) {
            return;
        }
        let cd = self.item_cooldown(attacker, SERRATED_SHIV);
        if let Some(n) = self
            .inventory
            .get_mut(attacker)
            .and_then(|b| b.neutral.as_mut())
        {
            n.artifact.cooldown = cd;
        }
        let cur_hp = self.health.get(victim).map_or(0, |h| h.hp.to_int().max(0));
        let mut dmg = cur_hp * def.value_int("hp_dmg") / 100;
        if self.kind.get(victim) == Some(&UnitKind::Roshan) {
            dmg = dmg.min(def.value_int("hp_dmg_rosh"));
        }
        if dmg > 0 {
            self.push_splash_hit(
                Some(attacker),
                victim,
                dmg,
                Some(Inflictor::Item(SERRATED_SHIV)),
                crate::game::Category::Plain,
            );
        }
    }

    fn proc_mind_breaker(&mut self, attacker: Entity, victim: Entity) {
        if self.stats.get(victim).is_some_and(|s| s.spell_immune) {
            return;
        }
        let ready = self
            .inventory
            .get(attacker)
            .and_then(|b| b.neutral.as_ref())
            .is_some_and(|n| n.artifact.cooldown == 0);
        if !ready {
            return;
        }
        let Some(def) = item_def(MIND_BREAKER) else {
            return;
        };
        let dur = def.value_ticks("duration").max(1);
        let cd = self.item_cooldown(attacker, MIND_BREAKER);
        if let Some(n) = self
            .inventory
            .get_mut(attacker)
            .and_then(|b| b.neutral.as_mut())
        {
            n.artifact.cooldown = cd;
        }
        let kind = ModifierKind::Control {
            control: Control::Silence,
            effect: EffectId::SILENCED,
        };
        self.put_modifier(
            victim,
            Modifier::new(
                kind,
                Some(attacker),
                Some(Inflictor::Item(MIND_BREAKER)),
                Some(dur),
            ),
        );
    }

    /// Post-hit reactions for Rattlecage and Conjurer's Catalyst (called on `felt: &[Landed]`).
    pub(crate) fn on_damage_landed_neutral(&mut self, felt: &[Landed]) {
        for blow in felt {
            if blow.removal || blow.amount <= 0 {
                continue;
            }
            // Safety Bubble: reset restore timer on any non-removal damage.
            if let Some(b) = self
                .neutral_items_rt
                .safety_bubbles
                .iter_mut()
                .find(|b| b.entity == blow.target)
                && let Some(def) = item_def(SAFETY_BUBBLE)
            {
                b.restore_at = self.tick + def.value_ticks("restore_time").max(1);
            }
            // Rattlecage: accumulate incoming damage on victim; fire projectiles every 220 dmg.
            if self.equipped_neutral_artifact(blow.target) == Some(RATTLECAGE)
                && blow.source != Some(blow.target)
            {
                self.accum_rattlecage(blow.target, blow.amount);
            }
            // Conjurer's Catalyst: accumulate spell damage dealt by caster; blast every 150 dmg.
            if blow.spell
                && let Some(src) = blow.source
                && src != blow.target
                && self.equipped_neutral_artifact(src) == Some(CONJURERS_CATALYST)
            {
                self.accum_catalyst(src, blow.target, blow.amount);
            }
        }
    }

    fn accum_rattlecage(&mut self, victim: Entity, amount: i32) {
        let Some(def) = item_def(RATTLECAGE) else {
            return;
        };
        let threshold = def.value_int("damage_threshold").max(1);
        let reset_ticks = def.value_ticks("damage_reset_interval").max(1);
        let now = self.tick;
        let triggered = if let Some(entry) = self
            .neutral_items_rt
            .rattlecages
            .iter_mut()
            .find(|r| r.entity == victim)
        {
            entry.accum = entry.accum.saturating_add(amount);
            entry.reset_at = now + reset_ticks;
            if entry.accum >= threshold {
                entry.accum -= threshold;
                true
            } else {
                false
            }
        } else if amount >= threshold {
            self.neutral_items_rt.rattlecages.push(DamageAccum {
                entity: victim,
                accum: amount - threshold,
                reset_at: now + reset_ticks,
                ready_at: 0,
            });
            true
        } else {
            self.neutral_items_rt.rattlecages.push(DamageAccum {
                entity: victim,
                accum: amount,
                reset_at: now + reset_ticks,
                ready_at: 0,
            });
            false
        };
        if !triggered {
            return;
        }
        let (Some(at), Some(side)) = (self.pos(victim), self.team.get(victim).copied()) else {
            return;
        };
        let reach = self.widened_of(victim, def.value_int("radius"));
        let count = def.value_int("target_count").max(1) as usize;
        let dmg = def.value_int("projectile_damage").max(0);
        let slow = def.value_int("slow");
        let slow_ticks = def.value_ticks("slow_duration").max(1);
        let mut foes = self.area_enemies(at, side, reach, false);
        foes.truncate(count);
        let amp_bp = self.outgoing_spell_amp_bp(Some(victim), DamageKind::Magical);
        for foe in foes {
            self.push_item_spell_hit(victim, RATTLECAGE, foe, dmg, DamageKind::Magical, amp_bp);
            self.put_modifier(
                foe,
                Modifier::new(
                    ModifierKind::Slowed { pct: slow },
                    Some(victim),
                    Some(Inflictor::Item(RATTLECAGE)),
                    Some(slow_ticks),
                ),
            );
        }
    }

    fn accum_catalyst(&mut self, caster: Entity, target: Entity, amount: i32) {
        let Some(def) = item_def(CONJURERS_CATALYST) else {
            return;
        };
        let threshold = def.value_int("damage_threshold").max(1);
        let dur_ticks = def.value_ticks("duration").max(1);
        let icd = def.value_ticks("cooldown").max(1);
        let now = self.tick;
        let triggered = if let Some(entry) = self
            .neutral_items_rt
            .catalysts
            .iter_mut()
            .find(|c| c.entity == caster)
        {
            entry.accum = entry.accum.saturating_add(amount);
            entry.reset_at = now + dur_ticks;
            if entry.accum >= threshold && now >= entry.ready_at {
                entry.accum -= threshold;
                entry.ready_at = now + icd;
                true
            } else {
                false
            }
        } else if amount >= threshold {
            self.neutral_items_rt.catalysts.push(DamageAccum {
                entity: caster,
                accum: amount - threshold,
                reset_at: now + dur_ticks,
                ready_at: now + icd,
            });
            true
        } else {
            self.neutral_items_rt.catalysts.push(DamageAccum {
                entity: caster,
                accum: amount,
                reset_at: now + dur_ticks,
                ready_at: 0,
            });
            false
        };
        if !triggered {
            return;
        }
        let (Some(at), Some(side)) = (self.pos(target), self.team.get(caster).copied()) else {
            return;
        };
        let reach = self.widened_of(caster, def.value_int("damage_aoe"));
        let hero_dmg = def.value_int("damage");
        let creep_dmg = def.value_int("damage_creep");
        let amp_bp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        let foes = self.area_enemies(at, side, reach, false);
        for foe in foes {
            let dmg = if self.kind.get(foe) == Some(&UnitKind::Hero) {
                hero_dmg
            } else {
                creep_dmg
            };
            self.push_item_spell_hit(
                caster,
                CONJURERS_CATALYST,
                foe,
                dmg,
                DamageKind::Magical,
                amp_bp,
            );
        }
    }

    /// Hook called when an entity casts an ability that spends `mana_spent`.
    /// Handles Spellslinger, Dezun Bloodrite, and Balmhook.
    pub(crate) fn on_spell_cast_neutral(&mut self, caster: Entity, mana_spent: i32) {
        let Some(art) = self.equipped_neutral_artifact(caster) else {
            return;
        };
        match art {
            SPELLSLINGER if mana_spent > 0 => {
                if let Some(def) = item_def(SPELLSLINGER) {
                    let total = mana_spent * def.value_int("mana_pct") / 100;
                    let dur = def.value_ticks("duration").max(1);
                    let interval = def.value_ticks("restore_tickrate").max(1);
                    let pulses = (dur / interval).clamp(1, u32::from(u8::MAX)) as u8;
                    let per_pulse = (total / i32::from(pulses)).max(1);
                    if total > 0 {
                        if self.neutral_items_rt.spellslingers.len() >= MAX_SPELLSLINGERS {
                            self.neutral_items_rt.spellslingers.remove(0);
                        }
                        self.neutral_items_rt.spellslingers.push(SpellslingerBuff {
                            entity: caster,
                            mana_per_pulse: per_pulse,
                            interval,
                            next_tick: self.tick + interval,
                            pulses_left: pulses,
                        });
                    }
                }
            }
            DEZUN_BLOODRITE if mana_spent > 0 => {
                if let Some(def) = item_def(DEZUN_BLOODRITE) {
                    let hp_cost = mana_spent * def.value_int("health_pct") / 100;
                    if hp_cost > 0
                        && let Some(pool) = self.health.get_mut(caster)
                    {
                        pool.hp = (pool.hp - Fixed::from_int(hp_cost)).max(Fixed::ONE);
                    }
                }
            }
            BALMHOOK => {
                self.grant_balmhook_buff(caster);
            }
            _ => {}
        }
    }

    fn grant_balmhook_buff(&mut self, carrier: Entity) {
        let Some(def) = item_def(BALMHOOK) else {
            return;
        };
        let mult = self.neutral_potency_mult(carrier);
        let regen = def.value_int("bonus_health_regen").max(0) * mult / 100;
        let dur = def.value_ticks("buff_duration").max(1);
        if regen > 0 {
            let per_tick = Fixed::from_ratio(regen, rules::TICKS_PER_SECOND as i32);
            self.put_modifier(
                carrier,
                Modifier::new(
                    ModifierKind::Mending {
                        per_tick,
                        breaks: false,
                    },
                    Some(carrier),
                    Some(Inflictor::Item(BALMHOOK)),
                    Some(dur),
                ),
            );
        }
    }

    /// Called on hero death (`fight.rs::bury_entity`). Handles:
    /// - Purging active combat transient state on `fallen` so buyback never inherits stale state
    /// - M4: `Divine Regalia` broken-on-death transformation
    /// - `Red Ledger`: bonus reliable gold on kill or assist of a marked enemy hero
    /// - `Balmhook`: regen buff on kill
    pub(crate) fn on_hero_death_neutral(
        &mut self,
        fallen: Entity,
        credited_hero: Option<Entity>,
        assists: u16,
    ) {
        // Purge active combat transients while preserving persistent state (broken_regalia, curio_boost, marks).
        self.clear_neutral_items_rt_for(fallen, None, true);
        // M4: Break Divine Regalia on death.
        if self.equipped_neutral_artifact(fallen) == Some(DIVINE_REGALIA)
            && !self.neutral_items_rt.broken_regalia.contains(&fallen)
        {
            self.neutral_items_rt.broken_regalia.push(fallen);
            self.refresh_stats_of(fallen);
        }
        // Only enemy hero deaths trigger Red Ledger / Balmhook kill rewards.
        if self.kind.get(fallen) != Some(&UnitKind::Hero) || self.wears_illusion(fallen) {
            return;
        }
        let fallen_lvl = i32::from(self.level.get(fallen).map_or(1, |l| l.0));
        let Some(ledger_def) = item_def(RED_LEDGER) else {
            return;
        };
        let base_gold = ledger_def.value_int("base_gold");
        let per_lvl = ledger_def.value_int("gold_per_level_difference");
        let assist_pct = ledger_def.value_int("assist_gold_pct");

        if let Some(killer) = credited_hero {
            if self.equipped_neutral_artifact(killer) == Some(BALMHOOK) {
                self.grant_balmhook_buff(killer);
            }
            if self.equipped_neutral_artifact(killer) == Some(RED_LEDGER)
                && let Some(seat_idx) = self.seat_of(killer)
            {
                let killer_slot = self.seats[seat_idx].slot;
                let marked = self
                    .neutral_items_rt
                    .red_ledger_marks
                    .iter()
                    .any(|&(s, target)| s == killer_slot && target == fallen);
                if marked {
                    let killer_lvl = i32::from(self.level.get(killer).map_or(1, |l| l.0));
                    let bonus = base_gold + (fallen_lvl - killer_lvl).max(0) * per_lvl;
                    if bonus > 0 {
                        self.seats[seat_idx].earn_gold(bonus, GoldPool::Reliable);
                    }
                    self.neutral_items_rt
                        .red_ledger_marks
                        .retain(|&(s, target)| !(s == killer_slot && target == fallen));
                }
            }
        }
        // Assist gold for Red Ledger carriers who marked `fallen`.
        for seat_idx in 0..self.seats.len() {
            let slot = self.seats[seat_idx].slot;
            if (assists & (1u16 << slot.0)) == 0 {
                continue;
            }
            let Some(hero) = self.seats[seat_idx].unit else {
                continue;
            };
            if Some(hero) == credited_hero {
                continue;
            }
            if self.equipped_neutral_artifact(hero) == Some(RED_LEDGER) {
                let marked = self
                    .neutral_items_rt
                    .red_ledger_marks
                    .iter()
                    .any(|&(s, target)| s == slot && target == fallen);
                if marked {
                    let hero_lvl = i32::from(self.level.get(hero).map_or(1, |l| l.0));
                    let full = base_gold + (fallen_lvl - hero_lvl).max(0) * per_lvl;
                    let share = full * assist_pct / 100;
                    if share > 0 {
                        self.seats[seat_idx].earn_gold(share, GoldPool::Reliable);
                    }
                    self.neutral_items_rt
                        .red_ledger_marks
                        .retain(|&(s, target)| !(s == slot && target == fallen));
                }
            }
        }
    }

    /// Soak damage through Safety Bubble and delay 30% via Prophet's Pendulum.
    /// Called inline from `hitting.rs` via `HitCx`.
    pub(crate) fn soak_neutral_defenses(
        rt: &mut NeutralItemsState,
        inventory: &crate::game::Table<crate::game::Inventory>,
        illusion: &crate::game::Table<Illusion>,
        target: Entity,
        mut taken: i32,
        removal: bool,
        tick: u32,
    ) -> i32 {
        if taken <= 0 || removal || illusion.get(target).is_some() {
            return taken;
        }
        let art = inventory
            .get(target)
            .and_then(|b| b.neutral.as_ref())
            .map(|n| n.artifact.id);
        if art == Some(SAFETY_BUBBLE)
            && let Some(def) = item_def(SAFETY_BUBBLE)
        {
            let shield_max = def.value_int("shield").max(0);
            let restore_ticks = def.value_ticks("restore_time").max(1);
            let entry = if let Some(b) = rt.safety_bubbles.iter_mut().find(|b| b.entity == target) {
                b
            } else {
                rt.safety_bubbles.push(SafetyBubbleState {
                    entity: target,
                    left: shield_max,
                    restore_at: tick,
                });
                rt.safety_bubbles.last_mut().expect("just pushed")
            };
            let soak = taken.min(entry.left.max(0));
            entry.left -= soak;
            entry.restore_at = tick + restore_ticks;
            taken -= soak;
        }
        if taken > 0
            && art == Some(PROPHETS_PENDULUM)
            && let Some(def) = item_def(PROPHETS_PENDULUM)
        {
            let delay_pct = def.value_int("delay_pct").clamp(0, 99);
            let delayed = taken * delay_pct / 100;
            if delayed > 0 {
                taken -= delayed;
                let delay_ticks = def.value_ticks("delay_time").max(1);
                let interval = def.value_ticks("damage_interval").max(1);
                let pulses = (delay_ticks / interval).clamp(1, u32::from(u8::MAX)) as u8;
                let per_pulse = (delayed / i32::from(pulses)).max(1);
                if rt.pendulums.len() >= MAX_PENDULUMS {
                    rt.pendulums.remove(0);
                }
                rt.pendulums.push(PendulumPool {
                    entity: target,
                    remaining: delayed,
                    per_pulse,
                    interval,
                    next_tick: tick + interval,
                    pulses_left: pulses,
                });
            }
        }
        taken
    }
}
