//! What a body does: the attack cycle, and the abilities and items it casts.
//!
//! A body does one thing at a time. Who to attack is put in [`Target`] by
//! acquisition, by a creep's own mind or by an order; what to cast is put in
//! `Orders.pending` by an order. Coming round to face either is movement's
//! business. A swing begins only once the target can be seen, is in reach,
//! and the attacker is looking near enough at it; a cast begins once what it
//! is aimed at is in reach.

use bota_core::{
    BEATS_PER_TICK, Behavior, ItemPotency, ModifierKind, Striker, Talent, ability_def,
    attack_duration, attack_gain, beats, carried_pierces, cast_point_ms, cross, facing_gap,
    facing_towards, item_def, kind_def, rules,
};
use bota_proto::UnitKind;
use bota_proto::{
    AbilityId, Aim, DamageKind, Fixed, Inflictor, ItemId, ItemSlot, ProjectileModel, Team, Vec2,
};

use crate::game::{
    Action, ActionPhase, ActionState, Category, Entity, Event, Hit, HitEffect, Laid, PendingCast,
    Projectile, PseudoRandom, Purpose, RefusedOrder, Rider, RiderKind, Riders, Stats,
    VendettaStrike, World, ability_hooks, wire_id,
};

/// What one swing deals, rolled when it lands.
#[derive(Clone)]
pub(super) struct Swing {
    /// Who swings it, for health counted in hits.
    pub(super) striker: Striker,
    /// Its physical damage.
    pub(super) damage: i32,
    /// [`Category::Critical`] where it strikes critically, else [`Category::Plain`].
    pub(super) category: Category,
    /// Whether it goes through evasion for an accuracy aura's sake.
    pub(super) accurate: bool,
    /// The magical damage each pierce that landed adds, and the item that
    /// pierced. Empty for none.
    pub(super) pierced: Vec<(i32, ItemId)>,
    /// Physical amplification, in basis points.
    pub(super) physical_amp_bp: i32,
    /// Magical amplification, in basis points.
    pub(super) magical_amp_bp: i32,
    /// What its blow does besides its damage.
    pub(super) effect: HitEffect,
    pub(super) vendetta: Option<VendettaStrike>,
    /// The items whose passive its blow lays on the struck.
    pub(super) laid: Laid,
    pub(super) proc: Option<crate::game::AttackProc>,
    /// What its item procs let loose once it lands.
    pub(super) riders: Riders,
    /// Suppresses attack lifesteal on this swing (e.g. Flak Cannon secondary projectiles).
    pub(super) no_lifesteal: bool,
    pub(super) chaos_strike: bool,
    pub(super) tidebringer: Option<crate::game::TidebringerStrike>,
}

/// How long an ability or an item holds the body: `point` and `backswing` in
/// milliseconds, `duration` in ticks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Timing {
    point: u32,
    backswing: u32,
    duration: u32,
    attack: bool,
}

impl Timing {
    fn instant(self) -> bool {
        !self.attack && self.point == 0 && self.backswing == 0 && self.duration == 0
    }
}

impl World {
    /// Whether an entity swings at all: it acts, and a swing of its is worth
    /// something.
    pub fn can_attack(&self, entity: Entity) -> bool {
        self.action.contains(entity) && self.stats.get(entity).is_some_and(|stats| stats.damage > 0)
    }

    /// Whether an entity is standing through an ability or an item that
    /// runs on.
    pub fn is_channelling(&self, entity: Entity) -> bool {
        matches!(self.cast_phase(entity), Some(ActionPhase::During { .. }))
            || self.holds_reflected_grip(entity)
    }

    /// Whether an entity stands in the cast point of an ability or an item.
    pub fn is_casting(&self, entity: Entity) -> bool {
        matches!(self.cast_phase(entity), Some(ActionPhase::Before { .. }))
    }

    /// Where the ability or item an entity is casting stands, if any.
    fn cast_phase(&self, entity: Entity) -> Option<ActionPhase> {
        match self.action.get(entity)?.state {
            ActionState::CastAbility { phase, .. } | ActionState::UseItem { phase, .. } => {
                Some(phase)
            }
            ActionState::Ready | ActionState::Attack { .. } => None,
        }
    }

    /// Points an entity at the cast it was ordered to make.
    pub fn order_cast(&mut self, entity: Entity, pending: PendingCast) {
        let pending = match pending {
            PendingCast::Ability { slot, target } => {
                let ability = self.ability_in(entity, slot);
                let target = self.ability_cast_target(entity, ability, target);
                PendingCast::Ability { slot, target }
            }
            item => item,
        };
        if let Some(orders) = self.orders.get_mut(entity) {
            orders.pending = Some(pending);
        }
    }

    /// The cast an entity has been ordered to make and has not begun.
    pub fn pending_cast(&self, entity: Entity) -> Option<PendingCast> {
        self.orders.get(entity).and_then(|orders| orders.pending)
    }

    pub(crate) fn ignores_cast_angle(&self, entity: Entity, pending: PendingCast) -> bool {
        let PendingCast::Ability { slot, .. } = pending else {
            return false;
        };
        ability_def(self.ability_in(entity, slot)).is_some_and(|def| def.ignores_cast_angle)
    }

    /// Where a cast is aimed, if it is aimed anywhere at all.
    ///
    /// A cast at a unit is aimed where the unit stands while it stands;
    /// one at nothing in particular is aimed nowhere.
    pub fn cast_spot(&self, entity: Entity, pending: PendingCast) -> Option<Vec2> {
        if let PendingCast::Ability {
            slot,
            target: bota_proto::Target::Pos(at),
        } = pending
            && self.ability_in(entity, slot) == bota_proto::AbilityId::PETRIFY
        {
            return self.enchant_stone_pos(entity, at);
        }
        match pending.target() {
            bota_proto::Target::Pos(pos) | bota_proto::Target::Vector { start: pos, .. } => {
                Some(pos)
            }
            bota_proto::Target::Unit(target)
            | bota_proto::Target::VectorUnit { unit: target, .. } => {
                let on = self.of_wire(target)?;
                (self.alive(on) || self.rune.contains(on))
                    .then(|| self.pos(on))
                    .flatten()
            }
            bota_proto::Target::None => None,
        }
    }

    fn is_arcane_orb_cast(&self, entity: Entity, pending: PendingCast) -> bool {
        matches!(pending, PendingCast::Ability { slot, .. }
            if self.ability_in(entity, slot) == bota_proto::AbilityId::ARCANE_ORB)
    }

    fn wave_ability_cast_range(
        &self,
        caster: Entity,
        ability: bota_proto::AbilityId,
        level: usize,
    ) -> Option<i32> {
        use bota_core::heroes::{pangolier::data as pangolier, phoenix::data as phoenix};
        use bota_proto::AbilityId as Ab;
        let (data, key) = match ability {
            Ab::ICARUS_DIVE => (&phoenix::PHOENIX_ICARUS_DIVE, "dash_length"),
            Ab::FIRE_REMNANT if self.has_scepter(caster) => (
                &bota_core::heroes::ember_spirit::data::EMBER_SPIRIT_FIRE_REMNANT,
                "scepter_range",
            ),
            Ab::ASTRAL_STEP => (
                &bota_core::heroes::void_spirit::data::VOID_SPIRIT_ASTRAL_STEP,
                "max_travel_distance",
            ),
            Ab::SWASHBUCKLE => (&pangolier::PANGOLIER_SWASHBUCKLE, "dash_range"),
            Ab::PRIMAL_ROAR => (
                &bota_core::heroes::beastmaster::data::BEASTMASTER_PRIMAL_ROAR,
                "AbilityCastRange",
            ),
            Ab::PROXIMITY_MINES => {
                let data = &bota_core::heroes::techies::data::TECHIES_LAND_MINES;
                let base = data.cast_range.first().copied().unwrap_or(450);
                return Some(base + self.ab_int(caster, data, "cast_range_scepter_bonus", level));
            }
            Ab::MUTUALLY_ASSURED_DESTRUCTION => {
                return Some(self.ab_int(
                    caster,
                    &bota_core::heroes::techies::data::TECHIES_MUTUALLY_ASSURED_DESTRUCTION,
                    "AbilityCastRange",
                    0,
                ));
            }
            _ => return None,
        };
        Some(self.ab_int(caster, data, key, level))
    }

    /// A cast range of `range` lengthened by what `entity` carries ([`bota_core::lengthened_reach`]),
    /// then reduced by Bane's Enfeeble or Tinker's Warp Flare percentage cast range reduction.
    pub(crate) fn reach_of(&self, entity: Entity, range: i32) -> i32 {
        let bonus = self
            .stats
            .get(entity)
            .map_or(0, |stats| stats.cast_range_bonus);
        let mut reach = bota_core::lengthened_reach(range, bonus);
        let cut_pct = self.enfeeble_cast_range_reduction_pct(entity);
        if cut_pct > 0 && reach > 0 {
            reach = (i64::from(reach) * i64::from(100 - cut_pct) / 100) as i32;
        }
        let warped = self.modifiers.get(entity).is_some_and(|m| {
            let immune = crate::game::has_debuff_immunity(m);
            m.active().any(|h| {
                !crate::game::modifier_suppressed_by_immunity(h, immune)
                    && h.kind.effect_id() == bota_proto::EffectId::TINKER_WARP_GRENADE
            })
        });
        if warped {
            let red = bota_core::heroes::tinker::data::TINKER_WARP_GRENADE
                .value("range_reduction")
                .first()
                .int()
                .clamp(0, 100);
            reach = (i64::from(reach) * i64::from(100 - red) / 100)
                .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
        }
        reach
    }

    /// Effective base cast range of `id` for `entity` at `level` (1-based),
    /// accounting for per-level ranges, talents, and Aghanim's upgrades.
    pub(crate) fn ability_cast_range(
        &self,
        entity: Entity,
        id: bota_proto::AbilityId,
        level: u8,
        allied: bool,
    ) -> i32 {
        let idx = usize::from(level.max(1) - 1);
        if id == bota_proto::AbilityId::LIFE_BREAK {
            let base = bota_core::ability_def(id).map_or(0, |d| d.range);
            let bonus = self.ab_int(
                entity,
                bota_core::heroes::huskar::LIFE_BREAK_DATA,
                "cast_range_bonus",
                idx,
            );
            return base + bonus;
        }
        if id == bota_proto::AbilityId::EARTH_SPIKE {
            return self
                .talented(entity, rules::EARTH_SPIKE_RANGE_VALUE, idx)
                .trunc();
        }
        if id == bota_proto::AbilityId::HEX {
            return bota_core::ability_rank_value(&rules::HEX_RANGE, idx);
        }
        if id == bota_proto::AbilityId::WHEEL_OF_WONDER {
            return self.ab_int(
                entity,
                &bota_core::heroes::ringmaster::data::RINGMASTER_WHEEL,
                "AbilityCastRange",
                idx,
            );
        }
        if id == bota_proto::AbilityId::CATCHY_LICK {
            return self.ab_int(
                entity,
                &bota_core::heroes::largo::data::LARGO_CATCHY_LICK,
                "AbilityCastRange",
                idx,
            );
        }
        if id == bota_proto::AbilityId::SHADOW_STRIKE {
            return bota_core::ability_rank_value(&rules::SHADOW_STRIKE_RANGE, idx);
        }
        if id == bota_proto::AbilityId::BATTLE_HUNGER {
            return bota_core::ability_rank_value(&rules::BATTLE_HUNGER_RANGE, idx);
        }
        if id == bota_proto::AbilityId::FISSURE {
            return self
                .talented(entity, rules::FISSURE_RANGE_VALUE, idx)
                .trunc();
        }
        if id == bota_proto::AbilityId::ENCHANT_TOTEM {
            return if self.has_scepter(entity) {
                rules::ENCHANT_TOTEM_SCEPTER_DISTANCE
            } else {
                0
            };
        }
        if id == bota_proto::AbilityId::BLINK_STRIKE {
            return self
                .talented(entity, rules::BLINK_STRIKE_RANGE_VALUE, idx)
                .trunc();
        }
        if id == bota_proto::AbilityId::TRICKS_OF_THE_TRADE {
            return self
                .talented(entity, rules::TRICKS_OF_THE_TRADE_RANGE_VALUE, idx)
                .trunc();
        }
        if id == bota_proto::AbilityId::SALTWATER_SHIV {
            let atk = self
                .stats
                .get(entity)
                .map_or(rules::SALTWATER_SHIV_RANGE, |s| s.attack_range.to_int());
            return atk + rules::SALTWATER_SHIV_MELEE_BUFFER;
        }
        if id == bota_proto::AbilityId::FROSTBITE {
            return self
                .talented(entity, rules::FROSTBITE_RANGE_VALUE, idx)
                .trunc();
        }
        if id == bota_proto::AbilityId::MAGIC_MISSILE {
            return self.ab_int(
                entity,
                bota_core::heroes::vengefulspirit::MAGIC_MISSILE_DATA,
                "AbilityCastRange",
                idx,
            );
        }
        if id == bota_proto::AbilityId::NETHER_SWAP {
            let ranges = bota_core::heroes::vengefulspirit::NETHER_SWAP_DATA.cast_range;
            return ranges[idx.min(ranges.len() - 1)];
        }
        if id == bota_proto::AbilityId::FALSE_PROMISE {
            let ranges = bota_core::heroes::oracle::data::ORACLE_FALSE_PROMISE.cast_range;
            return ranges[idx.min(ranges.len() - 1)];
        }
        if id == bota_proto::AbilityId::ARCANE_BOLT {
            return self.ab_int(
                entity,
                &bota_core::heroes::skywrath_mage::data::SKYWRATH_MAGE_ARCANE_BOLT,
                "AbilityCastRange",
                idx,
            );
        }
        if id == bota_proto::AbilityId::SHACKLES {
            return self.ab_int(
                entity,
                bota_core::heroes::shadow_shaman::SHACKLES_DATA,
                "AbilityCastRange",
                idx,
            );
        }
        if id == bota_proto::AbilityId::MIST_COIL {
            return self.ab_int(
                entity,
                bota_core::heroes::abaddon::MIST_COIL_DATA,
                "AbilityCastRange",
                idx,
            );
        }
        if id == bota_proto::AbilityId::FROST_ARROWS {
            return self
                .stats
                .get(entity)
                .map_or(625, |s| s.attack_range.to_int());
        }
        if id == bota_proto::AbilityId::VISCOUS_NASAL_GOO {
            return self.ab_int(
                entity,
                bota_core::heroes::bristleback::VISCOUS_NASAL_GOO_DATA,
                "AbilityCastRange",
                idx,
            );
        }
        if id == bota_proto::AbilityId::ANCIENT_SEAL {
            let ranges =
                bota_core::heroes::skywrath_mage::data::SKYWRATH_MAGE_ANCIENT_SEAL.cast_range;
            return bota_core::ability_rank_value(ranges, idx);
        }
        if id == bota_proto::AbilityId::ECLIPSE {
            return self.ab_int(
                entity,
                &bota_core::heroes::luna::data::LUNA_ECLIPSE,
                "AbilityCastRange",
                idx,
            );
        }
        if id == bota_proto::AbilityId::STIFLING_DAGGER {
            let ranges = bota_core::heroes::phantom_assassin::D_DAGGER.cast_range;
            return bota_core::ability_rank_value(ranges, idx);
        }
        if id == bota_proto::AbilityId::ARCANE_ORB {
            return self
                .stats
                .get(entity)
                .map_or(0, |s| s.attack_range.to_int());
        }
        if id == bota_proto::AbilityId::ASTRAL_IMPRISONMENT {
            return self.ab_int(
                entity,
                &bota_core::heroes::obsidian_destroyer::data::OBSIDIAN_DESTROYER_ASTRAL_IMPRISONMENT,
                "AbilityCastRange",
                idx,
            );
        }
        if id == bota_proto::AbilityId::COLD_EMBRACE {
            let ranges =
                bota_core::heroes::winter_wyvern::data::WINTER_WYVERN_COLD_EMBRACE.cast_range;
            return bota_core::ability_rank_value(ranges, idx);
        }
        if id == bota_proto::AbilityId::BLINDING_LIGHT {
            let r =
                bota_core::heroes::keeper_of_the_light::data::KEEPER_OF_THE_LIGHT_BLINDING_LIGHT
                    .cast_range;
            return r[idx.min(r.len() - 1)];
        }
        if id == bota_proto::AbilityId::OPEN_WOUNDS {
            let ranges = bota_core::heroes::life_stealer::data::LIFE_STEALER_OPEN_WOUNDS.cast_range;
            return ranges[idx.min(ranges.len() - 1)];
        }
        if id == bota_proto::AbilityId::INFEST {
            return self.ab_int(
                entity,
                &bota_core::heroes::life_stealer::data::LIFE_STEALER_INFEST,
                "AbilityCastRange",
                idx,
            );
        }
        if id == bota_proto::AbilityId::PHANTOM_STRIKE {
            return self.ab_int(
                entity,
                bota_core::heroes::phantom_assassin::D_STRIKE,
                "AbilityCastRange",
                idx,
            );
        }
        if id == bota_proto::AbilityId::LIGHTNING_BOLT {
            let r = bota_core::heroes::zeus::ZUUS_LIGHTNING_BOLT.cast_range;
            return bota_core::ability_rank_value(r, idx);
        }
        if id == bota_proto::AbilityId::POISON_TOUCH {
            let ranges = bota_core::heroes::dazzle::data::DAZZLE_POISON_TOUCH.cast_range;
            return bota_core::ability_rank_value(ranges, idx);
        }
        if id == bota_proto::AbilityId::MALEFICE {
            let ranges = bota_core::heroes::enigma::data::ENIGMA_MALEFICE.cast_range;
            return ranges[idx.min(ranges.len() - 1)];
        }
        if id == bota_proto::AbilityId::SHADOW_WAVE {
            return self.ab_int(
                entity,
                &bota_core::heroes::dazzle::data::DAZZLE_SHADOW_WAVE,
                "AbilityCastRange",
                idx,
            );
        }
        if id == bota_proto::AbilityId::DEAD_SHOT {
            return self.ab_int(
                entity,
                &bota_core::heroes::muerta::data::MUERTA_DEAD_SHOT,
                "AbilityCastRange",
                idx,
            );
        }
        if id == bota_proto::AbilityId::NOTHL_PROJECTION {
            return self.ab_int(
                entity,
                &bota_core::heroes::dazzle::data::DAZZLE_NOTHL_PROJECTION,
                "AbilityCastRange",
                idx,
            );
        }
        if id == bota_proto::AbilityId::ENCHANT {
            let ranges = bota_core::heroes::enchantress::data::ENCHANTRESS_ENCHANT.cast_range;
            return ranges[idx.min(ranges.len() - 1)];
        }
        if id == bota_proto::AbilityId::DRAGON_TAIL {
            let base = bota_core::heroes::dragon_knight::data::DRAGON_KNIGHT_DRAGON_TAIL
                .cast_range
                .first()
                .copied()
                .unwrap_or(150);
            return if self.has_elder_dragon_form(entity) {
                let eff_lvl = self.elder_dragon_form_level(entity);
                base + self.ab_int(
                    entity,
                    &bota_core::heroes::dragon_knight::data::DRAGON_KNIGHT_ELDER_DRAGON_FORM,
                    "bonus_ability_cast_range",
                    eff_lvl,
                )
            } else {
                base
            };
        }
        if id == bota_proto::AbilityId::SHADOW_WORD {
            let r = bota_core::heroes::warlock::data::WARLOCK_SHADOW_WORD.cast_range;
            return r[idx.min(r.len() - 1)];
        }
        if id == bota_proto::AbilityId::REALITY_RIFT {
            let r = bota_core::heroes::chaos_knight::D_RIFT.cast_range;
            return r[idx.min(r.len() - 1)];
        }
        if id == bota_proto::AbilityId::IGNITE {
            let r = bota_core::heroes::ogre_magi::D_IGNITE.cast_range;
            return r[idx.min(r.len() - 1)];
        }
        if id == bota_proto::AbilityId::SHURIKEN_TOSS {
            return self.ab_int(
                entity,
                bota_core::heroes::bounty_hunter::SHURIKEN_TOSS_DATA,
                "AbilityCastRange",
                idx,
            );
        }
        if id == bota_proto::AbilityId::VENOMOUS_GALE {
            return self.ab_int(
                entity,
                bota_core::heroes::venomancer::VENOMOUS_GALE_DATA,
                "AbilityCastRange",
                idx,
            );
        }
        if id == bota_proto::AbilityId::SNAKEBITE {
            let r = bota_core::heroes::venomancer::SNAKEBITE_DATA.cast_range;
            return r[idx.min(r.len() - 1)];
        }
        if id == bota_proto::AbilityId::LIGHT_STRIKE_ARRAY {
            return self.ab_int(
                entity,
                bota_core::heroes::lina::LIGHT_STRIKE_ARRAY_DATA,
                "AbilityCastRange",
                idx,
            );
        }
        if id == bota_proto::AbilityId::REPEL {
            return self.ab_int(
                entity,
                bota_core::heroes::omniknight::REPEL_DATA,
                "AbilityCastRange",
                idx,
            );
        }
        if id == bota_proto::AbilityId::HAMMER_OF_PURITY {
            let atk = self
                .stats
                .get(entity)
                .map_or(150, |s| s.attack_range.to_int());
            let bonus = self.ab_int(
                entity,
                bota_core::heroes::omniknight::HAMMER_OF_PURITY_DATA,
                "attack_range_bonus",
                idx,
            );
            return atk + bonus;
        }
        if id == bota_proto::AbilityId::RUPTURE {
            return self.ab_int(
                entity,
                bota_core::heroes::bloodseeker::RUPTURE_DATA,
                "AbilityCastRange",
                idx,
            );
        }
        if matches!(
            id,
            bota_proto::AbilityId::NYX_IMPALE | bota_proto::AbilityId::MIND_FLARE
        ) {
            if id == bota_proto::AbilityId::FIRE_REMNANT {
                let data = &bota_core::heroes::ember_spirit::data::EMBER_SPIRIT_FIRE_REMNANT;
                let scepter = self.ab_int(entity, data, "scepter_range", idx);
                return if scepter > 0 {
                    scepter
                } else {
                    data.cast_range.first().copied().unwrap_or(1400)
                };
            }
            if id == bota_proto::AbilityId::ASTRAL_STEP {
                return self.ab_int(
                    entity,
                    &bota_core::heroes::void_spirit::data::VOID_SPIRIT_ASTRAL_STEP,
                    "max_travel_distance",
                    idx,
                );
            }
            let base = bota_core::ability_range_for(id, self.effective_upgrades_of(entity), allied);
            return base + self.burrow_cast_range_bonus(entity, id);
        }
        if id == bota_proto::AbilityId::COLD_FEET {
            let r = bota_core::heroes::ancient_apparition::data::ANCIENT_APPARITION_COLD_FEET
                .cast_range;
            return r[idx.min(r.len() - 1)];
        }
        if id == bota_proto::AbilityId::CHILLING_TOUCH {
            let atk = self
                .stats
                .get(entity)
                .map_or(0, |s| (s.attack_range - s.chilling_touch_range).to_int());
            return atk
                + super::ancient_apparition::chilling_touch_bonus_range(
                    self.abilities.get(entity),
                    level,
                );
        }
        if id == bota_proto::AbilityId::GLIMPSE {
            let r = bota_core::heroes::disruptor::data::DISRUPTOR_GLIMPSE.cast_range;
            return r[idx.min(r.len() - 1)];
        }
        if id == bota_proto::AbilityId::TINY_AVALANCHE {
            return self.ab_int(
                entity,
                &bota_core::heroes::tiny::data::TINY_AVALANCHE,
                "AbilityCastRange",
                idx,
            );
        }
        if id == bota_proto::AbilityId::TINY_TOSS {
            let ranges = bota_core::heroes::tiny::data::TINY_TOSS.cast_range;
            return ranges[idx.min(ranges.len() - 1)];
        }
        if id == bota_proto::AbilityId::HOODWINK_ACORN_SHOT {
            let ranges = bota_core::heroes::hoodwink::data::HOODWINK_ACORN_SHOT.cast_range;
            return ranges[idx.min(ranges.len() - 1)];
        }
        if id == bota_proto::AbilityId::X_MARKS_THE_SPOT {
            let ranges = bota_core::heroes::kunkka::data::KUNKKA_X_MARKS_THE_SPOT.cast_range;
            return ranges[idx.min(ranges.len() - 1)];
        }
        if id == bota_proto::AbilityId::TIDEBRINGER {
            let atk = self
                .stats
                .get(entity)
                .map_or(150, |s| s.attack_range.to_int());
            return atk + rules::SALTWATER_SHIV_MELEE_BUFFER;
        }
        if id == bota_proto::AbilityId::BURROWSTRIKE {
            return self.ab_int(
                entity,
                &bota_core::heroes::sand_king::data::SANDKING_BURROWSTRIKE,
                "AbilityCastRange",
                idx,
            );
        }
        if id == bota_proto::AbilityId::DECREPIFY {
            let ranges = bota_core::heroes::pugna::data::PUGNA_DECREPIFY.cast_range;
            return ranges[idx.min(ranges.len() - 1)];
        }
        if id == bota_proto::AbilityId::NETHER_WARD {
            return self.ab_int(
                entity,
                &bota_core::heroes::pugna::data::PUGNA_NETHER_WARD,
                "AbilityCastRange",
                idx,
            );
        }
        if id == bota_proto::AbilityId::BRAMBLE_MAZE {
            let ranges = bota_core::heroes::dark_willow::data::DARK_WILLOW_BRAMBLE_MAZE.cast_range;
            return ranges[idx.min(ranges.len() - 1)];
        }
        if id == bota_proto::AbilityId::TIMBER_CHAIN {
            return self.ab_int(
                entity,
                &bota_core::heroes::shredder::data::SHREDDER_TIMBER_CHAIN,
                "AbilityCastRange",
                idx,
            );
        }
        if id == bota_proto::AbilityId::GLAIVES_OF_WISDOM {
            return self
                .stats
                .get(entity)
                .map_or(600, |s| s.attack_range.to_int());
        }
        if id == bota_proto::AbilityId::GEMINATE_ATTACK {
            return self
                .stats
                .get(entity)
                .map_or(0, |stats| stats.attack_range.to_int());
        }
        if id == bota_proto::AbilityId::DISSEMINATE {
            let ranges = bota_core::heroes::shadow_demon::data::SHADOW_DEMON_DISSEMINATE.cast_range;
            return ranges[idx.min(ranges.len() - 1)];
        }
        if id == bota_proto::AbilityId::SPROUT {
            let ranges = bota_core::heroes::furion::data::FURION_SPROUT.cast_range;
            return ranges[idx.min(ranges.len() - 1)];
        }
        if id == bota_proto::AbilityId::HOOKSHOT {
            let ranges = bota_core::heroes::rattletrap::data::RATTLETRAP_HOOKSHOT.cast_range;
            return ranges[idx.min(ranges.len() - 1)];
        }
        if id == bota_proto::AbilityId::ENFEEBLE {
            let ranges = bota_core::heroes::bane::data::BANE_ENFEEBLE.cast_range;
            return ranges[idx.min(ranges.len() - 1)];
        }
        if id == bota_proto::AbilityId::BRAIN_SAP {
            return self.ab_int(
                entity,
                &bota_core::heroes::bane::data::BANE_BRAIN_SAP,
                "AbilityCastRange",
                idx,
            );
        }
        if id == bota_proto::AbilityId::NIGHTMARE {
            let ranges = bota_core::heroes::bane::data::BANE_NIGHTMARE.cast_range;
            return ranges[idx.min(ranges.len() - 1)];
        }
        if id == bota_proto::AbilityId::PSIONIC_TRAP {
            let ranges =
                bota_core::heroes::templar_assassin::data::TEMPLAR_ASSASSIN_PSIONIC_TRAP.cast_range;
            return ranges[idx.min(ranges.len() - 1)];
        }
        if id == AbilityId::MARCI_REBOUND {
            return self.ab_int(
                entity,
                &bota_core::heroes::marci::data::MARCI_COMPANION_RUN,
                "AbilityCastRange",
                idx,
            );
        }
        if id == AbilityId::STROKE_OF_FATE {
            return self.ab_int(
                entity,
                &bota_core::heroes::grimstroke::data::GRIMSTROKE_DARK_ARTISTRY,
                "AbilityCastRange",
                idx,
            );
        }
        if matches!(id, AbilityId::INK_SWELL | AbilityId::SOULBIND) {
            let ranges = if id == AbilityId::INK_SWELL {
                bota_core::heroes::grimstroke::data::GRIMSTROKE_SPIRIT_WALK.cast_range
            } else {
                bota_core::heroes::grimstroke::data::GRIMSTROKE_SOUL_CHAIN.cast_range
            };
            return ranges[idx.min(ranges.len() - 1)];
        }
        if id == AbilityId::TREE_DANCE {
            let key = if self.is_tree_perched(entity) {
                "perched_jump_distance"
            } else {
                "ground_jump_distance"
            };
            return self.ab_int(
                entity,
                &bota_core::heroes::monkey_king::data::MONKEY_KING_TREE_DANCE,
                key,
                idx,
            );
        }
        if id == bota_proto::AbilityId::SPIRIT_LANCE {
            let r = bota_core::heroes::phantom_lancer::data::PHANTOM_LANCER_SPIRIT_LANCE.cast_range;
            return r[idx.min(r.len() - 1)];
        }
        if id == bota_proto::AbilityId::DOPPELGANGER {
            return self.ab_int(
                entity,
                &bota_core::heroes::phantom_lancer::data::PHANTOM_LANCER_DOPPELWALK,
                "AbilityCastRange",
                idx,
            );
        }
        if id == AbilityId::WUKONGS_COMMAND {
            return self.ab_int(
                entity,
                &bota_core::heroes::monkey_king::data::MONKEY_KING_WUKONGS_COMMAND,
                "cast_range",
                idx,
            );
        }
        if id == AbilityId::ENSNARE {
            return self.ab_int(
                entity,
                &bota_core::heroes::naga_siren::data::NAGA_SIREN_ENSNARE,
                "AbilityCastRange",
                idx,
            );
        }
        if let Some(range) = self.wave_ability_cast_range(entity, id, idx) {
            return range;
        }
        let base = bota_core::ability_range_for(id, self.effective_upgrades_of(entity), allied);
        if idx == 4
            && let Some(data) = ability_def(id).and_then(|def| bota_core::ability_data(def.key))
        {
            let ranges = data.cast_range;
            let read_range = |rank: usize| {
                ranges
                    .get(rank)
                    .or_else(|| ranges.last())
                    .copied()
                    .unwrap_or(0)
            };
            return base + bota_core::ability_rank_value(ranges, idx) - read_range(3);
        }
        base
    }

    /// How far a pending cast reaches, including range bonuses. Zero for casts that never walk.
    pub fn cast_reach(&self, entity: Entity, pending: PendingCast) -> i32 {
        if let PendingCast::Ability { slot, target } = pending
            && let Some(on) = self.unit_aimed_at(target)
        {
            match self.ability_in(entity, slot) {
                AbilityId::IMPETUS => return self.attack_range_against(entity, on).to_int(),
                AbilityId::TWIN_GATE_WARP if self.fiends_gate_at(on).is_some() => {
                    return super::abyssal_underlord::PORTAL_USE_RADIUS;
                }
                _ => {}
            }
        }
        match pending {
            PendingCast::Ability { slot, target } => {
                let id = self.ability_in(entity, slot);
                if id == bota_proto::AbilityId::SPIN_WEB
                    && let bota_proto::Target::Pos(at) = target
                    && self.touches_spin_web(entity, at)
                {
                    return 0;
                }
                let level = self.carried_level(entity, id);
                let allied = self
                    .unit_aimed_at(target)
                    .is_some_and(|mark| self.can_swallow_ally(entity, id, mark));
                let range = self
                    .earth_spirit_cast_range(
                        entity,
                        id,
                        usize::from(level.saturating_sub(1)),
                        target,
                    )
                    .unwrap_or_else(|| self.ability_cast_range(entity, id, level, allied));
                if matches!(
                    id,
                    bota_proto::AbilityId::LIQUID_FIRE | bota_proto::AbilityId::LIQUID_ICE
                ) {
                    self.jakiro_orb_reach(entity, range)
                } else if matches!(
                    id,
                    AbilityId::CHILLING_TOUCH | AbilityId::ARCANE_ORB | AbilityId::SEARING_ARROWS
                ) {
                    range
                } else {
                    self.reach_of(entity, range)
                }
            }
            PendingCast::Item { slot, target } => {
                if self
                    .held_in_bag(entity, usize::from(slot.0))
                    .is_some_and(|s| s.id == bota_core::SCEPTER_ITEM)
                    && self.carried_level(entity, bota_proto::AbilityId::GOBLINS_GREED) > 0
                {
                    return 600;
                }
                let Some(def) = self.item_def_in(entity, usize::from(slot.0)) else {
                    return 0;
                };
                // Aimed at another unit, a use that has something to do for an ally goes as far
                // as the item reaches.
                let at_an_ally = def.ally.is_some()
                    && matches!(target, bota_proto::Target::Unit(id) if id != crate::game::wire_id(entity));
                if at_an_ally
                    || (matches!(def.aim, Some(Aim::Unit | Aim::Tree | Aim::Point))
                        && !def.behavior.has(Behavior::OVERSHOOT))
                {
                    self.reach_of(entity, def.cast_range)
                } else {
                    0
                }
            }
        }
    }

    /// Whether an entity has a cast to make that it still has to walk in
    /// for: one aimed somewhere further off than the cast reaches.
    /// Unit-targeted casts include caster + target hull radii (`within_reach`).
    pub fn cast_out_of_reach(&self, entity: Entity) -> bool {
        let Some(pending) = self.pending_cast(entity) else {
            return false;
        };
        let reach = self.cast_reach(entity, pending);
        if reach <= 0 {
            return false;
        }
        if let Some(on) = self.unit_aimed_at(pending.target()) {
            return !self.within_reach(entity, on, rules::units(reach));
        }
        let (Some(spot), Some(at)) = (self.cast_spot(entity, pending), self.pos(entity)) else {
            return false;
        };
        !at.within(spot, rules::units(reach))
    }

    /// Breaks off what the body is doing, the way an order does.
    ///
    /// A swing under way is left to the attack cycle, which gives it up on
    /// its own once the target is gone; the recovery after one ends here.
    /// An ability or item that runs on is broken off and told so.
    /// Dodges every attack aimed at a unit, as Dota disjoints them: each
    /// attack's missile in the air at it is given up, and each swing at it
    /// still in its windup is broken off before it lands. A spell's missile
    /// flies on.
    pub(crate) fn disjoint(&mut self, unit: Entity) {
        self.disjoint_tracking_projectiles(unit);
        self.death_prophet
            .spirits
            .retain(|sp| sp.exorcism || sp.returning || sp.target != Some(unit));
        let my_team = self.team.get(unit).copied();
        let mut dodged_attacks = 0u32;
        let entities = self.take_entity_snapshot();
        for entity in entities.iter().copied() {
            let aimed = self
                .projectile
                .get(entity)
                .filter(|shot| shot.target == unit && shot.striker.is_some())
                .and_then(|shot| shot.striker);
            if let Some(striker) = aimed {
                if self.team.get(entity).copied() != my_team && striker != Striker::Structure {
                    dodged_attacks = dodged_attacks.saturating_add(1);
                }
                self.projectile.remove(entity);
                self.discard(entity);
                continue;
            }
            if self.push.get(entity).is_some_and(|push| {
                matches!(push.phase, crate::game::PushPhase::ReboundDash { anchor, .. } if anchor == unit)
            }) {
                self.interrupt_marci_motion(entity);
            }
            if let Some(action) = self.action.get_mut(entity)
                && matches!(
                    action.state,
                    ActionState::Attack {
                        target,
                        phase: ActionPhase::Before { .. },
                    } if target == unit
                )
            {
                action.state = ActionState::Ready;
                if action.orb.take().is_some() {
                    action.attack_cooldown = 0;
                }
            }
        }
        self.recycle_entity_snapshot(entities);
        if dodged_attacks > 0 {
            self.on_disjoint_puckish(unit, dodged_attacks, 0);
        }
    }

    pub fn cancel_action(&mut self, entity: Entity) {
        if self.holds_reflected_grip(entity) {
            self.cancel_reflected_grip(entity);
        }
        let Some(action) = self.action.get(entity).copied() else {
            return;
        };
        match action.state {
            ActionState::Ready => return,
            ActionState::Attack {
                phase: ActionPhase::Before { .. } | ActionPhase::During { .. },
                ..
            } if action.orb.is_none() => return,
            ActionState::Attack { .. } => {}
            ActionState::CastAbility { phase, .. } | ActionState::UseItem { phase, .. } => {
                if let ActionPhase::During { .. } = phase
                    && let Some(what) = what_of(action.state)
                {
                    self.call_cancel(entity, what);
                } else if let ActionState::CastAbility {
                    slot,
                    target,
                    phase: ActionPhase::Before { .. },
                } = action.state
                    && self.ability_in(entity, slot) == bota_proto::AbilityId::ASSASSINATE
                    && let Some(on) = self.unit_aimed_at(target)
                {
                    self.clear_assassinate_mark(entity, on);
                }
            }
        }
        if let Some(action) = self.action.get_mut(entity) {
            action.state = ActionState::Ready;
            if action.orb.take().is_some() {
                action.attack_cooldown = 0;
            }
        }
    }

    /// Gives the body over to an ability or item: a swing under way is given
    /// up at no cost, a recovery is cut short.
    fn occupy(&mut self, entity: Entity, state: ActionState) {
        let Some(action) = self.action.get_mut(entity) else {
            return;
        };
        if let ActionState::Attack {
            phase: ActionPhase::Before { .. },
            ..
        } = action.state
        {
            action.attack_cooldown = 0;
        }
        action.state = state;
        action.orb = None;
    }

    /// Runs every action one tick on.
    ///
    /// A pending cast goes off the moment its target is in reach and its
    /// caster faces it; one that holds the body takes it over first. A swing that comes due leaves
    /// something behind: a blow where the target stands, or a missile on its
    /// way to it.
    pub fn run_actions(&mut self) {
        let entities = self.take_entity_snapshot();
        for entity in entities.iter().copied() {
            self.run_action(entity);
        }
        self.recycle_entity_snapshot(entities);
    }

    pub(crate) fn reset_attack_cooldown(&mut self, entity: Entity) {
        if let Some(stats) = self.stats.get(entity).copied()
            && let Some(action) = self.action.get_mut(entity)
        {
            action.attack_cooldown = beats(stats.attack_time);
        }
    }

    /// Runs one entity's action one tick on: the phase the tick began in is
    /// broken off or carried on, and what comes due after it is done.
    fn run_action(&mut self, entity: Entity) {
        if self.has_effect(entity, bota_proto::EffectId::TUSK_SNOWBALL_MOVEMENT) {
            let is_owner = self.tusk.snowballs.iter().any(|s| s.owner == entity);
            let wants_launch = is_owner
                && self
                    .orders
                    .get(entity)
                    .and_then(|o| o.immediate)
                    .is_some_and(|p| match p {
                        PendingCast::Ability { slot, .. } => {
                            self.ability_in(entity, slot) == bota_proto::AbilityId::LAUNCH_SNOWBALL
                        }
                        PendingCast::Item { .. } => false,
                    });
            if wants_launch {
                self.try_immediate(entity);
            }
            return;
        }
        if self.is_infesting(entity) {
            if matches!(
                self.orders.get(entity).and_then(|orders| orders.immediate),
                Some(PendingCast::Ability { slot, .. })
                    if self.ability_in(entity, slot) == bota_proto::AbilityId::CONSUME
            ) {
                self.try_immediate(entity);
            }
            return;
        }
        if self.has_effect(entity, bota_proto::EffectId::SOLAR_GUARDIAN_AIR) {
            if matches!(
                self.orders.get(entity).and_then(|orders| orders.immediate),
                Some(PendingCast::Ability { slot, .. })
                    if self.ability_in(entity, slot) == bota_proto::AbilityId::DAWNBREAKER_LAND
            ) {
                self.try_immediate(entity);
            }
            return;
        }
        if self.holds_reflected_grip(entity) {
            return;
        }
        if self.is_supernova_passenger(entity) && !self.is_cycloned(entity) {
            self.run_supernova_action(entity);
            return;
        }
        if (self.is_out_of_world(entity)
            && !self.wears(entity, ModifierKind::TricksOfTheTradePhase)
            && !self.modifiers.get(entity).is_some_and(|m| {
                m.active()
                    .any(|h| h.kind.effect_id() == bota_proto::EffectId::PHASE_SHIFT)
            }))
            || self.is_cycloned(entity)
            || self.is_skewering(entity)
        {
            if self
                .warp
                .get(entity)
                .is_some_and(|warp| self.fiends_gate_at(warp.gate).is_some())
            {
                self.cancel_action(entity);
            }
            return;
        }
        self.run_ordinary_action(entity);
    }

    pub(crate) fn supernova_pending_cast(&self, entity: Entity) -> Option<PendingCast> {
        let pending = self.pending_cast(entity)?;
        matches!(pending, PendingCast::Ability { slot, .. }
            if self.supernova_allows_cast(entity, self.ability_in(entity, slot)))
        .then_some(pending)
    }

    fn run_supernova_action(&mut self, entity: Entity) {
        if let Some(action) = self.action.get(entity)
            && !matches!(action.state, ActionState::Ready)
            && !matches!(action.state, ActionState::CastAbility { slot, .. }
                if self.supernova_allows_cast(entity, self.ability_in(entity, slot)))
        {
            self.cancel_action(entity);
        }
        if self.pending_cast(entity).is_some() && self.supernova_pending_cast(entity).is_none() {
            self.order_cast_off(entity);
        }
        self.try_immediate(entity);
        let took = self.try_pending(entity);
        let Some(mut action) = self.action.get(entity).copied() else {
            return;
        };
        if let ActionState::CastAbility { slot, phase, .. } = action.state
            && self.supernova_allows_cast(entity, self.ability_in(entity, slot))
        {
            let gain = if took { 0 } else { BEATS_PER_TICK };
            let interrupted = self.held(entity) || self.feared(entity) || self.hexed(entity);
            let broken = self.carry_cast_on(
                entity,
                &mut action,
                phase,
                gain,
                interrupted || self.silenced(entity),
                interrupted,
            );
            if !broken {
                self.advance_cast_phases(entity, &mut action);
            }
            self.action.insert(entity, action);
        }
    }

    fn run_ordinary_action(&mut self, entity: Entity) {
        self.try_immediate(entity);
        let took = self.try_pending(entity);
        let Some(mut action) = self.action.get(entity).copied() else {
            return;
        };
        let Some(stats) = self.stats.get(entity).copied() else {
            return;
        };
        let gain = self.attack_gain_against(entity, &stats);
        let carry = if 0 < action.attack_cooldown && action.attack_cooldown <= gain {
            gain - action.attack_cooldown
        } else {
            0
        };
        action.attack_cooldown = action.attack_cooldown.saturating_sub(gain);
        let held = self.held(entity) || self.feared(entity);
        // A cast that took the body this tick has run for none of it.
        let cast_gain = if took { 0 } else { BEATS_PER_TICK };
        let broken = match action.state {
            ActionState::Ready => false,
            ActionState::Attack { target, phase } => {
                self.carry_swing_on(entity, &mut action, target, phase, &stats, held)
            }
            ActionState::CastAbility { phase, slot, .. } => {
                let ab_id = self.ability_in(entity, slot);
                let cast_gain = if !took && ab_id == AbilityId::TIDEBRINGER {
                    gain
                } else {
                    cast_gain
                };
                let oo_in_duel = self.can_cast_overwhelming_odds_in_duel(entity, ab_id);
                let silenced = self.silenced(entity)
                    && ability_def(ab_id).is_none_or(|d| !d.cast_while_silenced)
                    && !oo_in_duel;
                let interrupt_channel =
                    held || (self.taunted(entity) && !oo_in_duel) || self.hexed(entity);
                let attack_cast = matches!(
                    ab_id,
                    AbilityId::GLAIVES_OF_WISDOM
                        | AbilityId::ARCANE_ORB
                        | AbilityId::SEARING_ARROWS
                );
                self.carry_cast_on(
                    entity,
                    &mut action,
                    phase,
                    if attack_cast {
                        if took { 0 } else { gain }
                    } else {
                        cast_gain
                    },
                    interrupt_channel || silenced || (attack_cast && self.disarmed(entity)),
                    interrupt_channel,
                )
            }
            ActionState::UseItem { phase, .. } => {
                let interrupt = held || self.taunted(entity) || self.hexed(entity);
                self.carry_cast_on(entity, &mut action, phase, cast_gain, interrupt, interrupt)
            }
        };
        if !broken {
            self.come_due(entity, &mut action, &stats, carry, held);
        }
        self.action.insert(entity, action);
        self.release_waiting(entity);
    }

    fn attack_gain_against(&self, entity: Entity, stats: &Stats) -> u32 {
        let target = self.target.get(entity).map(|target| target.0);
        let bonus_as = self.shadow_strike_attack_speed_bonus(entity, target)
            + target.map_or(0, |target| {
                self.open_wounds_attack_speed_bonus(entity, target)
            });
        self.unit_attack_gain(
            entity,
            stats.attack_speed + bota_proto::Fixed::from_int(bonus_as),
        )
    }

    /// Carries out the next order a cast point made an entity wait for, once
    /// the cast has gone off and nothing holds the body: not another cast in
    /// its point or running on, none walking into range, not held or
    /// feared. A stun that broke the cast off lets the orders run when it
    /// ends. The orders behind it keep waiting.
    fn release_waiting(&mut self, entity: Entity) {
        if self
            .waiting
            .get(entity)
            .is_none_or(|waiting| waiting.is_empty())
        {
            return;
        }
        if matches!(
            self.cast_phase(entity),
            Some(ActionPhase::Before { .. } | ActionPhase::During { .. })
        ) || self.pending_cast(entity).is_some()
            || self.held(entity)
            || self.feared(entity)
            || self.taunted(entity)
        {
            return;
        }
        let Some(mut rest) = self.waiting.remove(entity) else {
            return;
        };
        let (Some(next), Some(&slot)) = (rest.pop(), self.owner.get(entity)) else {
            return;
        };
        let giver = next.giver.unwrap_or(slot);
        match self.validate_resolved_order(giver, Some(wire_id(entity)), &next.order) {
            Ok(()) => self.carry_out(slot, giver, entity, next.order, next.seq, &mut Vec::new()),
            Err(reason) => self.refused.push(RefusedOrder {
                slot: giver,
                seq: next.seq,
                reason,
            }),
        }
        if !rest.is_empty() {
            self.waiting.insert(entity, rest);
        }
    }

    fn unit_attack_gain(&self, unit: Entity, speed: bota_proto::Fixed) -> u32 {
        if self.has_effect(unit, bota_proto::EffectId::MARCI_UNLEASH_FLURRY) {
            bota_core::attack_gain_uncapped(speed)
        } else {
            attack_gain(speed)
        }
    }

    /// Carries a swing one tick on, or breaks it off before it lands when
    /// the swinger is held, set on nobody, or no longer worth swinging at
    /// what it began on. A swing given up costs nothing. Answers whether it
    /// was broken off.
    fn carry_swing_on(
        &mut self,
        entity: Entity,
        action: &mut Action,
        target: Entity,
        phase: ActionPhase,
        stats: &Stats,
        held: bool,
    ) -> bool {
        let bonus_as = self.shadow_strike_attack_speed_bonus(entity, Some(target))
            + self.open_wounds_attack_speed_bonus(entity, target);
        let gain = self.unit_attack_gain(
            entity,
            stats.attack_speed + bota_proto::Fixed::from_int(bonus_as),
        );
        let phase = match phase {
            ActionPhase::Before { progress } => {
                if held
                    || (action.orb.is_none()
                        && self.target.get(entity).is_none()
                        && self.static_link_target(entity) != Some(target))
                    || ((action.orb.is_some() || self.jetpack_flying(entity))
                        && self.disarmed(entity))
                    || !self.still_worth_swinging_at(
                        entity,
                        target,
                        self.swing_range(entity, target, stats),
                    )
                {
                    action.state = ActionState::Ready;
                    action.attack_cooldown = 0;
                    action.orb = None;
                    return true;
                }
                ActionPhase::Before {
                    progress: progress + gain,
                }
            }
            ActionPhase::During { progress } => ActionPhase::During {
                progress: progress + gain,
            },
            ActionPhase::After { progress } => ActionPhase::After {
                progress: progress + gain,
            },
        };
        action.state = ActionState::Attack { target, phase };
        false
    }

    /// Carries a cast one tick on, or breaks it off: before it goes off when
    /// the caster is held, while it runs on when the caster is held or the
    /// ability says so, which the ability is told. Answers whether it was
    /// broken off.
    fn carry_cast_on(
        &mut self,
        entity: Entity,
        action: &mut Action,
        phase: ActionPhase,
        cast_gain: u32,
        before_interrupt: bool,
        during_interrupt: bool,
    ) -> bool {
        let what = what_of(action.state).expect("a cast names what it casts");
        let phase = match phase {
            ActionPhase::Before { progress } => {
                if before_interrupt {
                    if let PendingCast::Ability { slot, target } = what
                        && self.ability_in(entity, slot) == bota_proto::AbilityId::ASSASSINATE
                        && let Some(on) = self.unit_aimed_at(target)
                    {
                        self.clear_assassinate_mark(entity, on);
                    }
                    action.state = ActionState::Ready;
                    return true;
                }
                ActionPhase::Before {
                    progress: progress + cast_gain,
                }
            }
            ActionPhase::During { progress } => {
                if during_interrupt || !self.call_during(entity, what) {
                    self.call_cancel(entity, what);
                    // Some channels lose their target modifier in upkeep on the final tick.
                    if !during_interrupt && let PendingCast::Ability { slot, .. } = what {
                        self.trigger_last_word_after_channel(entity, self.ability_in(entity, slot));
                    }
                    action.state = ActionState::Ready;
                    return true;
                }
                ActionPhase::During {
                    progress: progress + cast_gain,
                }
            }
            ActionPhase::After { progress } => ActionPhase::After {
                progress: progress + cast_gain,
            },
        };
        action.state = cast_state(what, phase);
        false
    }

    fn advance_cast_phases(&mut self, entity: Entity, action: &mut Action) {
        // At most cast point, completion and backswing can come due in one tick.
        for _ in 0..3 {
            let ActionState::CastAbility { phase, .. } = action.state else {
                break;
            };
            if !self.cast_due(entity, action, phase) {
                break;
            }
        }
    }

    /// Does whatever of an action has come due this tick: a swing begun
    /// when ready and set on something to swing at, a blow struck at the
    /// attack point, a cast gone off at its cast point and completed after
    /// its duration, and a recovery run out.
    fn come_due(
        &mut self,
        entity: Entity,
        action: &mut Action,
        stats: &Stats,
        mut carry: u32,
        held: bool,
    ) {
        let len = beats(stats.attack_time);
        loop {
            match action.state {
                ActionState::Ready => {
                    let attack_target = self
                        .target
                        .get(entity)
                        .copied()
                        .map(|t| t.0)
                        .or_else(|| self.static_link_target(entity));
                    if action.attack_cooldown == 0
                        && !self
                            .pending_cast(entity)
                            .is_some_and(|pending| self.is_tidebringer_cast(entity, pending))
                        && !self.infernal_blade_pending(entity)
                        && !self.unleash_recovering(entity)
                        && !self
                            .pending_cast(entity)
                            .is_some_and(|pending| self.is_arcane_orb_cast(entity, pending))
                        && !held
                        && !self.disarmed(entity)
                        && stats.damage > 0
                        && (!self
                            .pending_cast(entity)
                            .is_some_and(|cast| self.is_chilling_touch_cast(entity, cast))
                            || self.taunted(entity))
                        && let Some(on) = attack_target
                        && self.may_swing(entity, on, stats)
                    {
                        action.state = ActionState::Attack {
                            target: on,
                            phase: ActionPhase::Before { progress: carry },
                        };
                        action.orb = None;
                        self.end_mischief(entity);
                        self.begin_attack_hooks(entity, on);
                        action.attack_cooldown = len.saturating_sub(carry);
                        carry = carry.saturating_sub(len);
                        continue;
                    }
                    return;
                }
                ActionState::Attack { target, phase } => {
                    if !self.swing_due(entity, action, target, phase, stats) {
                        return;
                    }
                }
                ActionState::CastAbility { phase, .. } | ActionState::UseItem { phase, .. } => {
                    if !self.cast_due(entity, action, phase) {
                        return;
                    }
                }
            }
        }
    }

    /// Moves a swing on to its next phase if it has come due, striking at
    /// the attack point. Answers whether it moved on.
    fn swing_due(
        &mut self,
        entity: Entity,
        action: &mut Action,
        target: Entity,
        phase: ActionPhase,
        stats: &Stats,
    ) -> bool {
        match phase {
            ActionPhase::Before { progress } => {
                let point = self.vendetta_attack_point(entity, stats.attack_point);
                let Some(over) = cross(progress, beats(point)) else {
                    return false;
                };
                let effect = action
                    .orb
                    .take()
                    .and_then(|slot| self.release_impetus_attack(entity, slot, target));
                if let Some(effect) = effect {
                    self.strike_with_effect(entity, target, stats, Some(effect), None);
                } else {
                    self.strike(entity, target, stats);
                }
                action.state = ActionState::Attack {
                    target,
                    phase: ActionPhase::During { progress: over },
                };
            }
            ActionPhase::During { progress } => {
                action.state = ActionState::Attack {
                    target,
                    phase: ActionPhase::After { progress },
                };
            }
            ActionPhase::After { progress } => {
                if cross(progress, beats(stats.attack_backswing)).is_none() {
                    return false;
                }
                action.state = ActionState::Ready;
            }
        }
        true
    }

    /// Moves a cast on to its next phase if it has come due: going off at
    /// its cast point, completing after its duration, readying after its
    /// recovery. One that has no timing, or fails to go off, is given up.
    /// Answers whether it moved on.
    fn cast_due(&mut self, entity: Entity, action: &mut Action, phase: ActionPhase) -> bool {
        let what = what_of(action.state).expect("a cast names what it casts");
        let Some(timing) = self.timing_of(entity, what) else {
            action.state = ActionState::Ready;
            return true;
        };
        match phase {
            ActionPhase::Before { progress } => {
                let Some(over) = cross(progress, beats(timing.point)) else {
                    return false;
                };
                let orb = self.is_arcane_orb_cast(entity, what);
                if orb {
                    // The cast reads and updates the attack clock at release.
                    self.action.insert(entity, *action);
                }
                let outcome = self.begin(entity, what);
                if orb
                    && outcome == super::cast::CastOutcome::Applied
                    && let Some(cast_action) = self.action.get(entity)
                {
                    action.attack_cooldown = cast_action.attack_cooldown;
                }
                action.state = match outcome {
                    super::cast::CastOutcome::Applied if self.is_infesting(entity) => {
                        action.state = ActionState::Ready;
                        return false;
                    }
                    super::cast::CastOutcome::Applied if self.is_searing_order(entity, what) => {
                        let stats = self.stats.get(entity).expect("swinging unit has stats");
                        action.attack_cooldown = beats(stats.attack_time)
                            .saturating_sub(beats(stats.attack_point).saturating_add(over));
                        let target = self
                            .unit_aimed_at(what.target())
                            .expect("orb launched at a unit");
                        ActionState::Attack {
                            target,
                            phase: ActionPhase::After { progress: over },
                        }
                    }
                    super::cast::CastOutcome::Applied => {
                        if (self.is_chilling_touch_cast(entity, what)
                            || self.is_tidebringer_cast(entity, what)
                            || matches!(what, PendingCast::Ability { slot, .. }
                                if self.ability_in(entity, slot) == AbilityId::INFERNAL_BLADE))
                            && let Some(launched) = self.action.get(entity)
                        {
                            action.attack_cooldown = launched.attack_cooldown;
                        }
                        if timing.attack
                            && let Some(stats) = self.stats.get(entity)
                        {
                            action.attack_cooldown =
                                beats(stats.attack_time).saturating_sub(progress);
                        }
                        cast_state(what, ActionPhase::During { progress: over })
                    }
                    super::cast::CastOutcome::Blocked => {
                        cast_state(what, ActionPhase::After { progress: over })
                    }
                    super::cast::CastOutcome::Refused => ActionState::Ready,
                };
            }
            ActionPhase::During { progress } => {
                let Some(over) = cross(progress, timing.duration * BEATS_PER_TICK) else {
                    return false;
                };
                self.call_complete(entity, what);
                if timing.duration > 0
                    && let PendingCast::Ability { slot, .. } = what
                {
                    self.trigger_last_word_after_channel(entity, self.ability_in(entity, slot));
                }
                action.state = cast_state(what, ActionPhase::After { progress: over });
            }
            ActionPhase::After { progress } => {
                if cross(progress, beats(timing.backswing)).is_none() {
                    return false;
                }
                action.state = ActionState::Ready;
            }
        }
        true
    }

    fn is_chilling_touch_cast(&self, entity: Entity, what: PendingCast) -> bool {
        matches!(
            what,
            PendingCast::Ability { slot, .. }
                if self.ability_in(entity, slot) == bota_proto::AbilityId::CHILLING_TOUCH
        )
    }

    pub(super) fn attack_ready(&self, entity: Entity) -> bool {
        self.action
            .get(entity)
            .is_some_and(|action| action.attack_cooldown == 0)
    }

    /// Starts the cast an entity was ordered to make, once it is in reach
    /// and the caster faces its aim; one whose caster has died is called off.
    ///
    /// One that holds the body for no time at all goes off from any state
    /// and leaves the body to what it was doing; one that does takes the
    /// body over, giving up a swing under way, and waits while an earlier
    /// cast still holds it. A cast that cannot be made is dropped; one whose
    /// caster is held waits.
    ///
    /// True when the body was taken over this tick.
    fn try_pending(&mut self, entity: Entity) -> bool {
        let Some(pending) = self.pending_cast(entity) else {
            return false;
        };
        if self.little_friend(entity).is_some() {
            return false;
        }
        // A caster with no health left casts nothing. The live tick never
        // gets here with one: the damage step buries the dead and their
        // orders go with them. This keeps any other path that leaves a dead
        // caster with a cast pending from casting it.
        if !self.alive(entity) {
            self.order_cast_off(entity);
            return false;
        }
        let spot = self.cast_spot(entity, pending);
        if pending.target() != bota_proto::Target::None && spot.is_none() {
            self.order_cast_off(entity);
            return false;
        }
        let oo_in_duel = matches!(
            pending,
            PendingCast::Ability { slot, .. }
                if self.can_cast_overwhelming_odds_in_duel(entity, self.ability_in(entity, slot))
        );
        let self_smash = matches!(
            pending,
            PendingCast::Ability { slot, .. }
                if self.can_smash_while_petrified(entity, self.ability_in(entity, slot))
        );
        let burning_spear_wait = matches!(
            pending,
            PendingCast::Ability { slot, .. }
                if self.ability_in(entity, slot) == bota_proto::AbilityId::BURNING_SPEAR
        ) && self
            .action
            .get(entity)
            .is_some_and(|a| a.attack_cooldown > 0);
        if self.cast_out_of_reach(entity)
            || burning_spear_wait
            || (self.is_tidebringer_cast(entity, pending) && !self.attack_ready(entity))
            || (self.is_chilling_touch_cast(entity, pending) && !self.attack_ready(entity))
            || (self.infernal_blade_pending(entity)
                && self
                    .action
                    .get(entity)
                    .is_some_and(|a| a.attack_cooldown != 0))
            || (self.held(entity) && !self_smash)
            || self.feared(entity)
            || (self.taunted(entity) && !oo_in_duel)
        {
            return false;
        }
        if matches!(pending, PendingCast::Ability { slot, .. }
            if self.ability_in(entity, slot) == AbilityId::IMPETUS)
        {
            if self.faces(entity, spot) && self.impetus_attack_ready(entity) {
                self.order_cast_off(entity);
                return self.begin(entity, pending).went();
            }
            return false;
        }
        let Some(timing) = self.timing_of(entity, pending) else {
            self.order_cast_off(entity);
            return false;
        };
        // A cast at a spot or a unit goes off, or starts its cast point,
        // only once the caster looks at its aim (Liquipedia, *Turn Rate*);
        // the walk comes round to it meanwhile. That holds for one with no
        // cast point too: a Blink Dagger turns its hero first. Only an
        // immediate cast, which never waits here, goes off unturned.
        let ignore_cast_angle = matches!(
            pending,
            PendingCast::Ability { slot, .. }
                if self.ability_in(entity, slot) == bota_proto::AbilityId::BRISTLEBACK
        );
        if !self_smash
            && !ignore_cast_angle
            && !self.ignores_cast_angle(entity, pending)
            && !self.faces(entity, spot)
        {
            return false;
        }
        if timing.attack
            && (self.disarmed(entity)
                || self.action.get(entity).is_some_and(|action| {
                    action.attack_cooldown > 0
                        && !matches!(
                            action.state,
                            ActionState::Attack {
                                phase: ActionPhase::Before { .. },
                                ..
                            }
                        )
                }))
        {
            return false;
        }
        if self.is_arcane_orb_cast(entity, pending)
            && self
                .action
                .get(entity)
                .is_some_and(|action| action.attack_cooldown > 0)
        {
            return false;
        }
        if self.is_searing_order(entity, pending)
            && self
                .action
                .get(entity)
                .is_some_and(|action| action.attack_cooldown > 0)
        {
            return false;
        }
        if timing.instant() {
            self.order_cast_off(entity);
            self.begin(entity, pending);
            return false;
        }
        if matches!(
            self.action.get(entity).map(|action| action.state),
            Some(ActionState::CastAbility { .. } | ActionState::UseItem { .. })
        ) {
            return false;
        }
        self.start_pending_windup(entity, pending);
        true
    }

    fn start_pending_windup(&mut self, entity: Entity, pending: PendingCast) {
        self.order_cast_off(entity);
        if let PendingCast::Ability { slot, target } = pending
            && self.ability_in(entity, slot) == bota_proto::AbilityId::ASSASSINATE
        {
            self.begin_assassinate_windup(entity, target);
        }
        self.occupy(
            entity,
            cast_state(pending, ActionPhase::Before { progress: 0 }),
        );
    }

    fn infernal_blade_pending(&self, entity: Entity) -> bool {
        matches!(self.pending_cast(entity), Some(PendingCast::Ability { slot, .. })
            if self.ability_in(entity, slot) == AbilityId::INFERNAL_BLADE)
    }

    /// Whether an entity looks at a spot within the angle a swing or a cast
    /// allows: one angle for both, as Dota has it (Liquipedia, *Turn Rate*:
    /// 11.5 degrees before an attack or a cast). What cannot turn faces
    /// every way, and a spot underfoot is faced from any side.
    fn faces(&self, entity: Entity, spot: Option<Vec2>) -> bool {
        let (Some(spot), Some(at), Some(stats)) =
            (spot, self.transform.get(entity), self.stats.get(entity))
        else {
            return true;
        };
        stats.turn_rate == 0
            || at.pos == spot
            || facing_gap(at.facing, facing_towards(at.pos, spot)) <= rules::ATTACK_ANGLE_BRADS
    }

    /// Sets off the immediate cast an entity was ordered to make this tick,
    /// beside whatever it is doing. One whose caster is held or feared is
    /// dropped.
    fn try_immediate(&mut self, entity: Entity) {
        let Some(immediate) = self
            .orders
            .get_mut(entity)
            .and_then(|orders| orders.immediate.take())
        else {
            return;
        };
        let ignores_stun = match immediate {
            PendingCast::Ability { slot, .. } => self
                .abilities
                .get(entity)
                .and_then(|b| b.slots.get(usize::from(slot.0)))
                .is_some_and(|s| {
                    bota_core::ability_def(s.id).is_some_and(|d| d.cast_while_stunned)
                        || (s.id == bota_proto::AbilityId::URSA_ENRAGE && self.has_scepter(entity))
                        || self.can_cast_refraction_while_disabled(entity, s.id)
                        || (s.id == AbilityId::BATTLE_TRANCE
                            && self.can_cast_battle_trance_while_stunned(entity))
                }),
            PendingCast::Item { .. } => false,
        };
        if self.is_supernova_passenger(entity)
            && !matches!(immediate, PendingCast::Ability { slot, .. }
                if self.supernova_allows_cast(entity, self.ability_in(entity, slot)))
        {
            return;
        }
        if !self.taunted(entity) && (ignores_stun || (!self.held(entity) && !self.feared(entity))) {
            self.begin(entity, immediate);
        }
    }

    pub(crate) fn order_cast_off(&mut self, entity: Entity) {
        if let Some(orders) = self.orders.get_mut(entity) {
            orders.pending = None;
        }
    }

    /// The moment a cast goes off: the ability's or item's own work, and its
    /// cost. False when it did not go off, and then nothing was spent.
    fn begin(&mut self, entity: Entity, what: PendingCast) -> super::cast::CastOutcome {
        // A rune let out of a Bottle breaks nothing, an Invisibility Rune's
        // own least of all; any other cast or use of an item does.
        let lets_out = match what {
            PendingCast::Item { slot, .. } => self
                .inventory
                .get(entity)
                .and_then(|bag| bag.usable_stack(usize::from(slot.0)))
                .is_some_and(|stack| {
                    stack.rune.is_some()
                        || item_def(stack.id)
                            .is_some_and(|def| def.behavior.has(Behavior::IGNORE_INVISIBLE))
                }),
            PendingCast::Ability { slot, .. } => {
                let id = self.ability_in(entity, slot);
                matches!(
                    id,
                    AbilityId::JUXTAPOSE
                        | AbilityId::TRACK
                        | AbilityId::FRIENDLY_SHADOW
                        | AbilityId::SHADOW_WALK
                        | AbilityId::SKELETON_WALK
                        | AbilityId::SWITCH_STANCE
                )
            }
        };
        let went = match what {
            PendingCast::Ability { slot, target } => {
                self.begin_ability_outcome(entity, slot, target)
            }
            PendingCast::Item { slot, target } => {
                if self.begin_item(entity, usize::from(slot.0), target) {
                    super::cast::CastOutcome::Applied
                } else {
                    super::cast::CastOutcome::Refused
                }
            }
        };
        let manual_orb = matches!(what, PendingCast::Ability { slot, .. }
            if self.ability_in(entity, slot) == AbilityId::IMPETUS);
        if went.went() && !lets_out && !manual_orb && !self.is_searing_order(entity, what) {
            match what {
                PendingCast::Ability { slot, .. } => match self.ability_in(entity, slot) {
                    AbilityId::MELD => {}
                    AbilityId::PSIONIC_PROJECTION => self.reveal_cast_invisibility(entity, false),
                    AbilityId::STRAFE | AbilityId::DEATH_PACT => self.reveal(entity, true),
                    _ => self.reveal(entity, false),
                },
                PendingCast::Item { .. } => {
                    self.break_silent_as_the_grave(entity);
                    self.reveal(entity, false);
                }
            }
        }
        went
    }

    /// Uses an item now, outside the order flow: it goes off at once, and one
    /// that runs on takes the body over.
    pub fn use_item(
        &mut self,
        entity: Entity,
        slot: usize,
        target: bota_proto::Target,
        events: &mut Vec<Event>,
    ) -> bool {
        let duration = self.item_def_in(entity, slot).map_or(0, |def| {
            if let bota_core::UseSpec::Teleport(scroll) = def.effect {
                self.teleport_channel_ticks(entity, target, scroll, def.duration)
            } else {
                def.duration
            }
        });
        let went = self.begin_item(entity, slot, target);
        if went && duration > 0 {
            if self.pugna.drains.iter().any(|link| link.caster == entity) {
                self.life_drain_ends(entity, bota_proto::Target::None);
            }
            let what = PendingCast::Item {
                slot: ItemSlot(slot as u8),
                target,
            };
            self.occupy(
                entity,
                cast_state(what, ActionPhase::During { progress: 0 }),
            );
        }
        events.append(&mut self.events);
        went
    }

    fn is_tidebringer_cast(&self, entity: Entity, pending: PendingCast) -> bool {
        matches!(pending, PendingCast::Ability { slot, .. }
            if self.ability_in(entity, slot) == AbilityId::TIDEBRINGER)
    }

    /// How long a cast holds the body. Absent when the slot holds nothing.
    fn timing_of(&self, entity: Entity, what: PendingCast) -> Option<Timing> {
        if self.is_chilling_touch_cast(entity, what) {
            let stats = self.stats.get(entity)?;
            let bonus =
                self.shadow_strike_attack_speed_bonus(entity, self.unit_aimed_at(what.target()));
            return Some(Timing {
                point: attack_duration(
                    stats.attack_point,
                    stats.attack_speed + Fixed::from_int(bonus),
                ),
                backswing: 0,
                duration: 0,
                attack: false,
            });
        }
        if self.is_tidebringer_cast(entity, what) {
            return Some(Timing {
                point: self.stats.get(entity)?.attack_point,
                backswing: 0,
                duration: 0,
                attack: false,
            });
        }
        if self.is_searing_order(entity, what) {
            let stats = self.stats.get(entity)?;
            return Some(Timing {
                point: stats.attack_point,
                backswing: stats.attack_backswing,
                duration: 0,
                attack: true,
            });
        }
        let (point, backswing, duration) = match what {
            PendingCast::Ability { slot, target } => {
                let id = self.ability_in(entity, slot);
                let def = ability_def(id)?;
                if id == bota_proto::AbilityId::GLAIVES_OF_WISDOM {
                    let stats = self.stats.get(entity)?;
                    return Some(Timing {
                        point: stats.attack_point,
                        backswing: stats.attack_backswing,
                        duration: 0,
                        attack: true,
                    });
                }
                if id == AbilityId::INFERNAL_BLADE {
                    let stats = self.stats.get(entity)?;
                    return Some(Timing {
                        point: bota_core::attack_duration(stats.attack_point, stats.attack_speed),
                        backswing: 0,
                        duration: 0,
                        attack: false,
                    });
                }
                let level = self
                    .abilities
                    .get(entity)
                    .and_then(|book| book.slot(usize::from(slot.0)))
                    .map_or(0, |held| held.level);
                let base = self
                    .fiends_gate_channel_ticks(entity, id, target)
                    .unwrap_or_else(|| self.ability_duration(entity, id, level));
                let duration = if id == bota_proto::AbilityId::KEEN_TELEPORT {
                    self.keen_channel_ticks(entity, base)
                } else if def.resisted_channel {
                    self.channel_duration(entity, target, def, base)
                } else {
                    base
                };
                let point = if id == bota_proto::AbilityId::BURNING_SPEAR {
                    self.stats.get(entity).map_or(def.point, |s| {
                        let as_int = s.attack_speed.to_int().max(20);
                        (i64::from(s.attack_point) * 100 / i64::from(as_int)) as u32
                    })
                } else {
                    self.base_ability_cast_point(entity, id, def.point)
                };
                if id == bota_proto::AbilityId::ARCANE_ORB {
                    return Some(Timing {
                        point,
                        backswing: 0,
                        duration: 0,
                        attack: false,
                    });
                }
                (point, def.backswing, duration)
            }
            PendingCast::Item { slot, target } => {
                let def = self.item_def_in(entity, usize::from(slot.0))?;
                let duration = if let bota_core::UseSpec::Teleport(scroll) = def.effect {
                    self.teleport_channel_ticks(entity, target, scroll, def.duration)
                } else {
                    def.duration
                };
                (def.point, def.backswing, duration)
            }
        };
        Some(Timing {
            point: self.cast_point_of(entity, point),
            backswing: self.cast_sped(entity, backswing),
            duration,
            attack: false,
        })
    }

    pub(super) fn ability_channel_duration(
        &self,
        entity: Entity,
        ability: crate::game::AbilityState,
        target: bota_proto::Target,
    ) -> u32 {
        let base = self.ability_duration(entity, ability.id, ability.level);
        if let Some(def) = ability_def(ability.id)
            && def.resisted_channel
        {
            self.channel_duration(entity, target, def, base)
        } else {
            base
        }
    }

    fn is_searing_order(&self, entity: Entity, what: PendingCast) -> bool {
        matches!(what, PendingCast::Ability { slot, .. }
            if self.ability_in(entity, slot) == bota_proto::AbilityId::SEARING_ARROWS)
    }

    fn channel_duration(
        &self,
        caster: Entity,
        target: bota_proto::Target,
        def: &bota_core::AbilityDef,
        base: u32,
    ) -> u32 {
        let Some(on) = self.unit_aimed_at(target) else {
            return 0;
        };
        // Swallowing an allied hero with Aghanim's Shard does not channel Pudge.
        if def.id == bota_proto::AbilityId::DISMEMBER
            && self.team.get(caster).is_some()
            && self.team.get(caster) == self.team.get(on)
        {
            return 0;
        }
        if let Some(total) = self.modifiers.get(on).and_then(|mods| {
            mods.active()
                .filter(|m| {
                    m.source == Some(caster) && m.inflictor == Some(Inflictor::Ability(def.id))
                })
                .filter_map(|m| m.ticks_total)
                .max()
        }) {
            return total;
        }
        if self.is_channelling(caster) {
            return 0;
        }
        super::modifiers::resisted_ticks(&self.stats, on, ModifierKind::Stunned, base)
    }

    /// The ordinary windup may change when a player has taken control of the caster.
    pub(crate) fn base_ability_cast_point(
        &self,
        entity: Entity,
        ability: bota_proto::AbilityId,
        ordinary: u32,
    ) -> u32 {
        if ability == bota_proto::AbilityId::ARCANE_ORB {
            return self.stats.get(entity).map_or(ordinary, |s| s.attack_point);
        }
        if ability == bota_proto::AbilityId::ASSASSINATE && self.has_scepter(entity) {
            return rules::ASSASSINATE_SCEPTER_CAST_POINT_MS;
        }
        if ability == bota_proto::AbilityId::FIREBLAST {
            let bonus_cs = self.ab_int(
                entity,
                bota_core::heroes::ogre_magi::D_FIREBLAST,
                "bonus_cast_speed",
                0,
            );
            if bonus_cs > 0 {
                return ordinary * 100 / (100 + bonus_cs as u32);
            }
        }
        if self.owner.contains(entity) {
            bota_core::controlled_neutral_cast_point(ability).unwrap_or(ordinary)
        } else {
            ordinary
        }
    }

    /// Milliseconds a cast point lasts for an entity: its own length, or
    /// [`rules::TALENT_FEAST_CAST_POINT_PCT`] of it while a feast runs on one
    /// that has learned the level-25 talent, taken at its cast speed. Read
    /// every tick of the point, so a feast ending inside it lengthens what is
    /// left.
    pub(crate) fn cast_point_of(&self, entity: Entity, point: u32) -> u32 {
        let feasting = self.modifiers.get(entity).is_some_and(|on_it| {
            on_it
                .active()
                .any(|held| matches!(held.kind, ModifierKind::Feasting { .. }))
        });
        self.cast_sped(
            entity,
            cast_point_ms(
                point,
                feasting && self.has_talent(entity, Talent::FeastCastSpeed),
            ),
        )
    }

    /// Milliseconds of a cast's point or backswing at an entity's cast speed, under bota's rate
    /// model: `100 / (100 + cast speed)` of them. The model reads Dota's cast speed as a rate
    /// (`cast_speed_pct` 100 at the base; Shadow Fiend's Feast talent writes "+30" onto it); no
    /// Dota source states the formula, so it is a model, open to a measurement. Rounded up so that
    /// no length but none becomes instant.
    fn cast_sped(&self, entity: Entity, ms: u32) -> u32 {
        let speed = self
            .stats
            .get(entity)
            .map_or(0, |stats| stats.cast_speed_pct);
        if speed <= 0 || ms == 0 {
            return ms;
        }
        let rate = 100 + speed.unsigned_abs();
        (ms * 100).div_ceil(rate)
    }

    /// Whether what runs on still has something to do.
    fn call_during(&mut self, entity: Entity, what: PendingCast) -> bool {
        match what {
            PendingCast::Ability { slot, target } => {
                let id = self.ability_in(entity, slot);
                if let Some(ability) = bota_core::NeutralAbility::of(id) {
                    return self.spell_channel_holds(entity, ability, target);
                }
                let Some(hooks) = ability_hooks(id) else {
                    return false;
                };
                (hooks.on_during)(self, entity, target)
            }
            PendingCast::Item { slot, .. } => {
                let at = usize::from(slot.0);
                let Some(def) = self.item_def_in(entity, at) else {
                    return false;
                };
                self.use_goes_on(entity, def)
            }
        }
    }

    /// Tells what runs on that it was broken off.
    fn call_cancel(&mut self, entity: Entity, what: PendingCast) {
        match what {
            PendingCast::Ability { slot, target } => {
                let id = self.ability_in(entity, slot);
                if let Some(ability) = bota_core::NeutralAbility::of(id) {
                    self.cancel_spell_channel(entity, ability, target);
                } else if let Some(hooks) = ability_hooks(id) {
                    (hooks.on_cancel)(self, entity, target);
                }
            }
            PendingCast::Item { slot, .. } => {
                let at = usize::from(slot.0);
                if let Some(def) = self.item_def_in(entity, at) {
                    self.use_breaks_off(entity, def);
                }
            }
        }
    }

    /// Tells what ran on that it ran to the end.
    fn call_complete(&mut self, entity: Entity, what: PendingCast) {
        match what {
            PendingCast::Ability { slot, target } => {
                let id = self.ability_in(entity, slot);
                if let Some(ability) = bota_core::NeutralAbility::of(id) {
                    self.cancel_spell_channel(entity, ability, target);
                } else if let Some(hooks) = ability_hooks(id) {
                    (hooks.on_complete)(self, entity, target);
                }
            }
            PendingCast::Item { slot, .. } => {
                let at = usize::from(slot.0);
                if let Some(def) = self.item_def_in(entity, at) {
                    self.use_completes(entity, at, def);
                }
            }
        }
    }

    /// Checks that `attacker` is off attack cooldown and starts a full attack cycle cooldown.
    pub(crate) fn consume_orb_attack_cooldown(&mut self, attacker: Entity, stats: &Stats) -> bool {
        if let Some(action) = self.action.get_mut(attacker) {
            if action.attack_cooldown > 0 {
                return false;
            }
            action.attack_cooldown = beats(stats.attack_time);
        }
        true
    }

    /// Launches a manual-cast orb attack carrying `effect` (e.g. Viper's Poison Attack).
    /// Full attack cycle length in beats for `unit` (used by manual orb attack modifiers).
    pub(crate) fn attack_cycle_beats(&self, unit: Entity) -> u32 {
        self.stats.get(unit).map_or(0, |s| beats(s.attack_time))
    }

    pub(crate) fn launch_orb_attack(&mut self, attacker: Entity, on: Entity, effect: HitEffect) {
        let Some(stats) = self.stats.get(attacker).copied() else {
            return;
        };
        if let Some(at) = self.pos(on)
            && let Some(t) = self.transform.get_mut(attacker)
        {
            t.facing = facing_towards(t.pos, at);
        }
        let stats = self.attack_launch_stats(attacker, on, &stats);
        self.strike_with_effect(attacker, on, &stats, Some(effect), None);
    }

    /// Sets `action.attack_cooldown` to the unit's full attack period after a manual orb cast.
    pub(crate) fn set_orb_attack_cooldown(&mut self, attacker: Entity) {
        if let Some(stats) = self.stats.get(attacker).copied()
            && let Some(action) = self.action.get_mut(attacker)
        {
            action.attack_cooldown = beats(stats.attack_time);
        }
    }

    /// Leaves what a swing that came due turns into.
    pub(super) fn strike(&mut self, attacker: Entity, on: Entity, stats: &Stats) {
        let stats = self.attack_launch_stats(attacker, on, stats);
        self.strike_with_effect(attacker, on, &stats, None, None);
    }

    fn attack_launch_stats(&mut self, attacker: Entity, target: Entity, stats: &Stats) -> Stats {
        if self.has_effect(attacker, bota_proto::EffectId::SILENT_AS_THE_GRAVE)
            && self.open_to_attack_from(attacker, target)
            && self.break_silent_as_the_grave(attacker)
        {
            self.stats.get(attacker).copied().unwrap_or(*stats)
        } else {
            *stats
        }
    }

    pub(super) fn strike_with_effect(
        &mut self,
        attacker: Entity,
        on: Entity,
        stats: &Stats,
        forced_effect: Option<HitEffect>,
        forced_tidebringer: Option<crate::game::TidebringerStrike>,
    ) {
        self.break_lycan_wolf_invisibility(attacker);
        // A swing that began is never struck from where it may not be: [`World::worth_swinging_at`]
        // breaks it off first, so this is a guard and not the rule.
        debug_assert!(
            self.open_to_attack_from(attacker, on),
            "a swing began where the target may not be attacked from"
        );
        if !self.open_to_attack_from(attacker, on) {
            return;
        }

        self.expose(attacker, on);
        let meld_effect = self.consume_meld_on_attack(attacker);
        let invis_strike = self.consume_invis_on_attack(attacker);
        let wind_walk_stun_ticks = self.consume_wind_walk_on_attack(attacker);
        let vendetta_strike = self.consume_vendetta_on_attack(attacker);
        let shadow_realm = self.take_shadow_realm_damage(attacker);
        self.break_guise_on_attack(attacker);
        self.reveal_from_attack(attacker);
        self.on_attack_launched_weaver(attacker, on);
        self.consume_pike_attack(attacker, on);
        self.events.push(Event::AttackLaunched {
            attacker: wire_id(attacker),
            target: wire_id(on),
            visible_to: self.who_may_name(Some(attacker)),
            target_told_to: self.who_may_name(Some(on)),
        });
        let potency = self.backstab_potency(attacker, on, self.item_potency(attacker));
        let backstab_bonus = self.apply_item_backstab(attacker, on, invis_strike, potency);
        // What is carried against creeps is worth nothing against anything else.
        let forest_pct = self.spirit_of_the_forest_pct(attacker, on);
        let mut damage = stats.damage
            + stats.base_attack_damage * forest_pct / 100
            + backstab_bonus
            + self.roll_damage(
                stats.damage_spread + stats.base_attack_spread * forest_pct / 100,
                stats.roll_count,
            )
            + if self
                .kind
                .get(on)
                .copied()
                .is_some_and(|kind| kind_def(kind).creep)
            {
                stats.damage_to_creeps
            } else {
                0
            }
            + self.keen_scope_bonus(attacker, on)
            + self.fury_swipes_bonus_damage(attacker, on)
            + self.incapacitating_bite_damage(attacker, on);
        damage = if stats.projectile_speed.is_some()
            && let Some(dt_pct) = self.trigger_double_trouble(attacker, on)
        {
            (i64::from(damage) * i64::from(dt_pct) / 100) as i32
        } else {
            damage
        };
        damage += self.boomstick_bonus_damage(attacker, on, damage);
        let mut shredder_extra: u8 = 0;
        let mut shredder_effect: Option<HitEffect> = None;
        if let Some((shred_dmg, armor_tenths, armor_ticks, extra)) =
            self.consume_lil_shredder_shot(attacker, damage)
        {
            damage = shred_dmg;
            shredder_extra = extra;
            shredder_effect = Some(HitEffect::LilShredder {
                armor_tenths,
                armor_ticks,
            });
        }
        let mut damage = self.skeleton_attack_damage(attacker, on, damage);
        let class_pct = self.class_pct_of(attacker, on);
        let mut boost = self.boost_of(attacker, on, stats);
        let mut walrus_effect: Option<HitEffect> = None;
        if forced_effect.is_none()
            && shredder_effect.is_none()
            && let Some((wp_bonus, wp_crit, wp_air)) = self.maybe_trigger_walrus_punch(attacker, on)
        {
            damage += wp_bonus;
            if wp_crit > boost.crit_pct {
                boost.crit_pct = wp_crit;
            }
            boost.critical = true;
            boost.accurate = true;
            walrus_effect = Some(HitEffect::WalrusPunch { air_ticks: wp_air });
        }
        let mut riders = Riders::NONE;
        riders.shadow_realm = shadow_realm;
        // A critical strike landed as magic deals its share of the swing on top, amplified as
        // the magic riding with a swing is.
        if let Some((pct, item)) = boost.phantom {
            riders.add(Rider {
                inflictor: Inflictor::Item(item),
                kind: RiderKind::Magic {
                    damage: damage * pct / 100 * class_pct / 100,
                    amp_bp: stats.attack_rider_amp_bp(DamageKind::Magical),
                },
            });
        }
        if let Some(item) = boost.chain {
            riders.add(Rider {
                inflictor: Inflictor::Item(item),
                kind: RiderKind::Chain,
            });
        }
        self.phase_shift_attack_rider(attacker, on, stats, &mut riders);
        // A split shot's swing deals its base damage on top of a plain swing's.
        let split_base = boost.split.map_or(0, |shot| shot.base_damage);
        let striker = self.striker_of(attacker, on, stats.projectile_speed.is_some());
        let mut effect = forced_effect
            .or(meld_effect)
            .or(shredder_effect)
            .or(walrus_effect)
            .unwrap_or_else(|| self.attack_effect(attacker, on));
        if boost.ignore_base_armor {
            effect = match effect {
                HitEffect::FrostArrows { level, scepter, .. } => HitEffect::FrostArrows {
                    level,
                    scepter,
                    ignore_base_armor: true,
                },
                HitEffect::None => HitEffect::Marksmanship,
                other => other,
            };
        }
        if let HitEffect::SearingArrows { bonus_damage, .. } = effect {
            damage += bonus_damage;
            self.coordinate_skeleton_archers(attacker, on);
        }
        let potency = self.quiver_potency(attacker, effect, potency);
        let laid = self.laid_by(attacker, on, potency);
        let laid_true_strike = super::item_wave_b::laid_has_true_strike(&laid);
        let tidebringer = forced_tidebringer
            .or_else(|| self.prepare_tidebringer(attacker, on, false))
            .map(|tide| tide.scaled(damage + split_base, boost.crit_pct, class_pct));
        let raw_damage = (damage + split_base) * boost.crit_pct / 100 + boost.marksmanship_bonus;
        let (classed_damage, damage_effect) =
            self.class_attack_damage(attacker, on, raw_damage, class_pct, effect);
        let swing = Swing {
            proc: boost.proc.map(|proc| crate::game::AttackProc {
                bonus_damage: proc.bonus_damage * class_pct / 100,
                ..proc
            }),
            striker,
            damage: classed_damage,
            category: if boost.critical {
                Category::Critical
            } else {
                Category::Plain
            },
            // A swing that lets loose chain lightning goes through evasion ("Lightning proc
            // pierces evasion").
            accurate: boost.accurate
                || boost.chain.is_some()
                || laid_true_strike
                || self.normal_punch_ready(attacker, on)
                || vendetta_strike.is_some()
                || meld_effect.is_some(),
            pierced: self.roll_pierces(attacker, on, stats, class_pct, potency),
            physical_amp_bp: stats.damage_amp_bp(DamageKind::Physical),
            // The magic riding with a swing (a pierce's) takes spell amplification as a spell's.
            // Pierce stocks a separate base value for illusions.
            magical_amp_bp: stats.spell_damage_amp_bp(DamageKind::Magical),
            effect: if wind_walk_stun_ticks > 0 {
                match effect {
                    HitEffect::BountyHunterStrike { jinada_level, .. } => {
                        HitEffect::BountyHunterStrike {
                            jinada_level,
                            wind_walk_stun_ticks,
                        }
                    }
                    HitEffect::None => HitEffect::BountyHunterStrike {
                        jinada_level: None,
                        wind_walk_stun_ticks,
                    },
                    other => other,
                }
            } else {
                damage_effect
            },
            laid,
            riders,
            no_lifesteal: false,
            chaos_strike: boost.chaos_strike,
            vendetta: vendetta_strike,
            tidebringer,
        };
        if let HitEffect::SearingArrows {
            bonus_damage,
            multishot: true,
        } = effect
        {
            self.searing_multishot(attacker, on, bonus_damage);
        }
        match stats.projectile_speed {
            None => {
                let echo_second = self.trigger_echo_strike(attacker, on);
                self.strike_home(attacker, on, swing);
                if echo_second {
                    self.perform_instant_attack(super::strike::InstantAttackSpec {
                        roll_damage: true,
                        ..super::strike::InstantAttackSpec::with_procs(attacker, on)
                    });
                }
                self.maybe_trigger_gunslinger(attacker, on);
            }
            Some(speed) => {
                self.throw_at(attacker, on, swing.clone(), speed);
                if shredder_extra > 0 {
                    self.fire_lil_shredder_extra_targets(
                        attacker,
                        on,
                        shredder_extra,
                        swing.clone(),
                        speed,
                    );
                }
                self.maybe_trigger_gunslinger(attacker, on);
                self.trigger_flak_cannon(attacker, on, damage, stats);
                self.trigger_medusa_split_shot(attacker, on, *stats, speed);
                for extra in self.multishot_targets(attacker, on, stats) {
                    let share = self.class_pct_on(attacker, extra);
                    let shot = Swing {
                        proc: None,
                        damage: damage * share / 100,
                        category: Category::Plain,
                        riders: Riders::NONE,
                        vendetta: None,
                        tidebringer: None,
                        effect: if matches!(effect, HitEffect::SearingArrows { .. }) {
                            HitEffect::None
                        } else {
                            effect
                        },
                        ..swing.clone()
                    };
                    self.throw_at(attacker, extra, shot, speed);
                }
                // A split shot's extra missiles deal their share of a plain swing and carry
                // nothing else of it ("do not trigger on hit effects").
                if let Some(split) = boost.split {
                    for extra in self.split_targets(attacker, on, stats, split) {
                        let share = self.class_pct_of(attacker, extra);
                        let shot = Swing {
                            striker: swing.striker,
                            damage: (split.base_damage + damage * split.pct / 100) * share / 100,
                            category: Category::Plain,
                            accurate: boost.accurate,
                            pierced: Vec::new(),
                            physical_amp_bp: swing.physical_amp_bp,
                            magical_amp_bp: swing.magical_amp_bp,
                            effect: HitEffect::None,
                            laid: Laid::NONE,
                            proc: None,
                            riders: Riders::NONE,
                            no_lifesteal: false,
                            chaos_strike: false,
                            vendetta: None,
                            tidebringer: None,
                        };
                        self.throw_at(attacker, extra, shot, speed);
                    }
                }
            }
        }
    }

    fn class_attack_damage(
        &self,
        attacker: Entity,
        target: Entity,
        damage: i32,
        class_pct: i32,
        effect: HitEffect,
    ) -> (i32, HitEffect) {
        if effect == HitEffect::None
            && self
                .kind
                .get(attacker)
                .is_some_and(|&kind| bota_core::kind_def(kind).lane_creep)
            && self
                .kind
                .get(target)
                .is_some_and(|&kind| bota_core::kind_def(kind).structure)
        {
            (damage, HitEffect::CreepBuildingAttack { class_pct })
        } else {
            (damage * class_pct / 100, effect)
        }
    }

    /// The items whose passive an attacker's swing lays on what it strikes:
    /// every item of the inventory proper, none muted, that lays something,
    /// each once however many are carried. An illusion applies effects that allow it.
    ///
    /// An item with a cooldown lays its passive only while no stack of it
    /// waits, and the swing that does starts the wait of the stack it came
    /// from (Dota 7.38: "Poison Attack now has a 9s cooldown"; decided "upon
    /// reaching the attack point, not upon landing").
    pub(super) fn striker_of(&self, attacker: Entity, on: Entity, ranged: bool) -> Striker {
        match self.kind.get(attacker) {
            // An illusion's attack counts as a creep's.
            Some(kind) if !self.wears_illusion(attacker) => {
                let kind = if self.kind.get(on) == Some(&UnitKind::Courier)
                    && matches!(kind_def(*kind).attack_class, bota_core::AttackClass::Hero)
                {
                    UnitKind::Hero
                } else {
                    *kind
                };
                Striker::of(kind, ranged)
            }
            Some(_) => Striker::Illusion,
            None => Striker::Other,
        }
    }

    pub(super) fn laid_by(
        &mut self,
        attacker: Entity,
        target: Entity,
        potency: ItemPotency,
    ) -> Laid {
        let Some(bag) = self.inventory.get(attacker) else {
            return Laid::NONE;
        };
        let illusion = self.wears_illusion(attacker);
        let mut laid = Laid::new(potency);
        let carried: Vec<(usize, ItemId, u32)> = bag
            .slots
            .iter()
            .take(rules::INVENTORY_SLOTS)
            .enumerate()
            .filter_map(|(at, held)| held.map(|stack| (at, stack)))
            .filter(|(_, stack)| stack.mute == 0)
            .map(|(at, stack)| (at, stack.id, stack.cooldown))
            .collect();
        let mut waits = Vec::new();
        let foe = self.team.get(attacker) != self.team.get(target);
        let target_kind = self.kind.get(target).copied();
        for &(at, id, _) in &carried {
            let Some(def) = item_def(id) else {
                continue;
            };
            let Some(attack) = def.on_attack else {
                continue;
            };
            if attack.magic_resist_cut_pct > 0
                && attack.magic_resist_cut_effect.is_some()
                && (!illusion || attack.by_illusions)
                && attack.affects.takes(foe, target_kind)
            {
                laid.mr_item = Some(id);
            }
            let has_cd = super::item_wave_b::passive_attack_cooldown(def);
            if (illusion && !attack.by_illusions)
                || (has_cd && !attack.affects.takes(foe, target_kind))
            {
                continue;
            }
            let waiting = has_cd
                && carried
                    .iter()
                    .any(|&(_, other, cooldown)| other == id && cooldown > 0);
            if waiting || laid.items().any(|had| had == id) {
                continue;
            }
            laid.add(id);
            if has_cd {
                waits.push((at, self.item_cooldown(attacker, id)));
            }
        }
        if let Some(bag) = self.inventory.get_mut(attacker) {
            for (at, wait) in waits {
                if let Some(Some(stack)) = bag.slots.get_mut(at) {
                    stack.cooldown = wait;
                }
            }
        }
        laid
    }

    /// What an attacker's swing does besides its damage: a shot of the
    /// fountain's Fountain Damage stacks, or an autocast attack modifier orb.
    fn attack_effect(&mut self, attacker: Entity, on: Entity) -> HitEffect {
        if self.wears_fountain_passive(attacker) {
            HitEffect::FountainDamage {
                stack_damage: rules::FOUNTAIN_STACK_DAMAGE,
            }
        } else {
            for consume in [
                Self::maybe_consume_leech_seed,
                Self::maybe_consume_poison_attack,
                Self::maybe_consume_impetus,
                Self::maybe_consume_jinada,
                Self::maybe_consume_frost_arrows,
                Self::maybe_consume_hammer_of_purity,
                Self::maybe_consume_jakiro_orb,
                Self::maybe_consume_burning_spear,
                Self::maybe_consume_chilling_touch,
                Self::maybe_consume_infernal_blade,
                Self::autocast_quiver,
                Self::maybe_consume_glaives_of_wisdom,
                Self::maybe_consume_arcane_orb,
                Self::maybe_consume_searing_arrows,
            ] {
                let effect = consume(self, attacker, on);
                if effect != HitEffect::None {
                    return effect;
                }
            }
            HitEffect::None
        }
    }

    /// Whether an entity wears the fountain's Fountain Damage.
    pub(super) fn wears_fountain_passive(&self, entity: Entity) -> bool {
        self.modifiers.get(entity).is_some_and(|on_it| {
            on_it
                .active()
                .any(|held| held.kind == ModifierKind::FountainPassive)
        })
    }

    /// A melee swing's blows, laid where the target stands: the swing
    /// itself, and the magical damage of each pierce riding with it.
    pub(super) fn strike_home(&mut self, attacker: Entity, on: Entity, swing: Swing) {
        self.strike_home_attributed(attacker, on, swing, None);
    }

    pub(super) fn strike_home_attributed(
        &mut self,
        attacker: Entity,
        on: Entity,
        swing: Swing,
        ability: Option<AbilityId>,
    ) {
        self.trigger_retaliate(attacker, on);
        let magical = self.attack_deals_magical(attacker, on);
        self.hits.push_back(Hit {
            proc: swing.proc,
            blockable_source_team: None,
            source: Some(attacker),
            inflictor: ability.map(Inflictor::Ability),
            target: on,
            amount: swing.damage,
            kind: if magical {
                DamageKind::Magical
            } else {
                DamageKind::Physical
            },
            damage_amp_bp: if magical {
                swing.magical_amp_bp
            } else {
                swing.physical_amp_bp
            },
            attack: true,
            spell: false,
            striker: Some(swing.striker),
            pierces: !swing.pierced.is_empty() || swing.accurate,
            uphill: false,
            effect: swing.effect,
            laid: swing.laid,
            removal: false,
            spares: false,
            reflected: false,
            pierces_immunity: false,
            riders: swing.riders,
            category: swing.category,
            no_lifesteal: swing.no_lifesteal,
            chaos_strike: swing.chaos_strike,
            vendetta: swing.vendetta,
            tidebringer: swing.tidebringer,
        });
        self.strike_home_pierces(attacker, on, swing.pierced, swing.magical_amp_bp);
    }

    fn strike_home_pierces(
        &mut self,
        attacker: Entity,
        on: Entity,
        pierced: Vec<(i32, ItemId)>,
        amp_bp: i32,
    ) {
        for (bonus, item) in pierced {
            self.hits.push_back(Hit {
                proc: None,
                blockable_source_team: None,
                source: Some(attacker),
                inflictor: Some(Inflictor::Item(item)),
                target: on,
                amount: bonus,
                kind: DamageKind::Magical,
                damage_amp_bp: amp_bp,
                attack: false,
                spell: false,
                striker: None,
                pierces: false,
                uphill: false,
                effect: HitEffect::None,
                laid: crate::game::Laid::NONE,
                removal: false,
                spares: false,
                reflected: false,
                pierces_immunity: false,
                riders: crate::game::Riders::NONE,
                category: Category::Plain,
                no_lifesteal: false,
                chaos_strike: false,
                vendetta: None,
                tidebringer: None,
            });
        }
    }

    /// A ranged swing's missile, thrown from where the attacker stands and
    /// seen by its side from the throw.
    pub(super) fn throw_at(&mut self, attacker: Entity, on: Entity, swing: Swing, speed: Fixed) {
        let target = self.try_bulwark_redirect(attacker, on);
        self.trigger_retaliate(attacker, target);
        self.throw_raw_projectile(attacker, target, swing.clone(), speed);
        self.fire_serpent_ward_split_shots(attacker, target, swing, speed);
    }

    pub(super) fn throw_raw_projectile(
        &mut self,
        attacker: Entity,
        on: Entity,
        swing: Swing,
        speed: Fixed,
    ) {
        self.throw_raw_projectile_from(attacker, on, swing, speed, None);
    }

    pub(super) fn throw_raw_projectile_from(
        &mut self,
        attacker: Entity,
        on: Entity,
        swing: Swing,
        speed: Fixed,
        origin: Option<Vec2>,
    ) {
        let Some(mut at) = self.transform.get(attacker).copied() else {
            return;
        };
        if let Some(origin) = origin {
            at.pos = origin;
        }
        let side = self.team.get(attacker).copied().unwrap_or(Team::Neutral);
        let model = self.missile_model(attacker);
        let missile = self.spawn();
        self.transform.insert(missile, at);
        self.set_team(missile, side);
        let magical = self.attack_deals_magical(attacker, on);
        self.projectile.insert(
            missile,
            Projectile {
                proc: swing.proc,
                speed,
                source: Some(attacker),
                inflictor: None,
                model,
                target: on,
                damage: swing.damage,
                kind: if magical {
                    DamageKind::Magical
                } else {
                    DamageKind::Physical
                },
                damage_amp_bp: if magical {
                    swing.magical_amp_bp
                } else {
                    swing.physical_amp_bp
                },
                uphill_at_launch: self.projectile_aims_uphill(attacker, at.pos, on),
                pierces: !swing.pierced.is_empty() || swing.accurate,
                pierced: swing.pierced,
                pierce_amp_bp: swing.magical_amp_bp,
                effect: swing.effect,
                striker: Some(swing.striker),
                laid: swing.laid,
                riders: swing.riders,
                category: swing.category,
                no_lifesteal: swing.no_lifesteal,
                chaos_strike: swing.chaos_strike,
                vendetta: swing.vendetta,
                tidebringer: swing.tidebringer,
            },
        );
    }

    fn projectile_aims_uphill(
        &self,
        attacker: Entity,
        from: bota_proto::Vec2,
        target: Entity,
    ) -> bool {
        let Some(to) = self.pos(target) else {
            return false;
        };
        if self.kind.get(target).is_some_and(|&kind| {
            let defense = bota_core::kind_def(kind);
            defense.surely_struck
                || (defense.structure
                    && self
                        .kind
                        .get(attacker)
                        .is_some_and(|&kind| bota_core::kind_def(kind).lane_creep))
        }) {
            return false;
        }
        let tier = |entity, pos| {
            self.ground.tier(pos).saturating_add(u8::from(
                self.stats
                    .get(entity)
                    .is_some_and(|stats| stats.glacier_high_ground),
            ))
        };
        tier(attacker, from) < tier(target, to)
    }

    /// How a ranged swing's missile looks: Dota's `ProjectileModel` of the
    /// thrower's kind of unit, an illusion's its hero's. None for a unit that
    /// throws none.
    fn missile_model(&self, attacker: Entity) -> Option<ProjectileModel> {
        if self.is_thunderhide(attacker) {
            return Some(ProjectileModel::Neutral(
                bota_core::NeutralKind::BigThunderLizard.id(),
            ));
        }
        let shows_as = self.shows_as(attacker);
        bota_core::projectile_model(
            *self.kind.get(attacker)?,
            self.hero.get(shows_as).copied(),
            self.neutral.get(attacker).map(|neutral| neutral.id()),
        )
    }

    /// What a swing adds to its least damage: a whole number drawn evenly
    /// from `0..=spread` on the match's damage stream, drawn `rolls` times with the highest
    /// kept. A spread of zero draws nothing.
    pub(crate) fn roll_damage(&mut self, spread: i32, rolls: i32) -> i32 {
        if spread <= 0 {
            return 0;
        }
        let span = u32::try_from(spread + 1).expect("a damage spread fits a u32");
        (0..rolls.max(1))
            .map(|_| self.rng.global(Purpose::DamageRoll).below(span) as i32)
            .max()
            .unwrap_or(0)
    }

    /// The pierces that land on a swing at `on`, each with the magical
    /// damage it adds by the swing's damage class and the item that pierced:
    /// every pierce the attacker carries ([`carried_pierces`]) rolls on a
    /// pseudo-random sequence of its own, its item's slot's, and a
    /// structure is never pierced.
    pub(super) fn roll_pierces(
        &mut self,
        attacker: Entity,
        on: Entity,
        stats: &Stats,
        class_pct: i32,
        potency: ItemPotency,
    ) -> Vec<(i32, ItemId)> {
        let structure = self
            .kind
            .get(on)
            .copied()
            .is_some_and(|kind| kind_def(kind).structure);
        if structure {
            return Vec::new();
        }
        let carried = self.carried_slots(attacker);
        let ranged = stats.projectile_speed.is_some();
        let illusion = self.wears_illusion(attacker);
        let mut landed = Vec::new();
        for (at, pierce) in carried_pierces(carried, ranged) {
            let damage = if illusion {
                let Some(damage) = pierce.illusion_damage else {
                    continue;
                };
                damage
            } else {
                pierce.damage
            };
            let chance = potency
                .for_value(pierce.chance_uses_potency)
                .odds(pierce.chance);
            let chance = self.fortune_proc_odds(attacker, on, chance);
            let rng = &self.rng;
            let bank = self.prd.get_or_insert_with(attacker, Default::default);
            let source = bank.pierce.at(at, || {
                PseudoRandom::new(rng.for_unit(Purpose::Pierce, wire_id(attacker), at as u8))
            });
            if source.roll(chance) {
                landed.push((damage * class_pct / 100, pierce.item));
            }
        }
        landed
    }

    /// The items an entity's passives work from, by inventory slot: the inventory proper, none
    /// muted.
    pub(super) fn carried_slots(&self, entity: Entity) -> Vec<(usize, ItemId)> {
        self.inventory.get(entity).map_or_else(Vec::new, |bag| {
            bag.slots
                .iter()
                .take(rules::INVENTORY_SLOTS)
                .enumerate()
                .filter_map(|(at, held)| {
                    held.filter(|stack| stack.mute == 0)
                        .map(|stack| (at, stack.id))
                })
                .chain(
                    bag.neutral
                        .iter()
                        .map(|slot| (bota_proto::NEUTRAL_SLOT, slot.artifact.id)),
                )
                .collect()
        })
    }

    /// Whether a swing may begin: the target is standing, seen, in reach, and
    /// looked at by an attacker that turns.
    pub(super) fn may_swing(&self, attacker: Entity, on: Entity, stats: &Stats) -> bool {
        if !self.worth_swinging_at(attacker, on, self.swing_range(attacker, on, stats)) {
            return false;
        }
        // What cannot turn has no front to face with: Dota's fountain
        // (`MovementTurnRate` 0) shoots whatever is in reach on every side.
        // Static Link also lets Razor attack his linked target while moving in any direction.
        if stats.turn_rate == 0 || self.static_link_target(attacker) == Some(on) {
            return true;
        }
        self.faces(attacker, self.pos(on))
    }

    fn swing_range(&self, attacker: Entity, target: Entity, stats: &Stats) -> Fixed {
        if self.owns_power_cog(attacker, target) {
            self.attack_range_against(attacker, target)
        } else {
            stats.attack_range + self.enchant_bonus_attack_range(attacker, target)
        }
    }

    /// Whether a swing already under way is still worth finishing.
    ///
    /// The same three things a swing begins on, less the angle, and with the
    /// leeway a started swing carries: the target has to leave by more than
    /// that to shake it off.
    fn still_worth_swinging_at(&self, attacker: Entity, on: Entity, reach: Fixed) -> bool {
        self.worth_swinging_at(
            attacker,
            on,
            reach + rules::units(rules::ATTACK_RANGE_LEEWAY),
        )
    }

    pub(super) fn begin_attack_hooks(&mut self, attacker: Entity, target: Entity) {
        self.rouse_by_swing(attacker, target);
        self.on_attack_start_enchantress(attacker, target);
    }

    fn impetus_attack_ready(&self, entity: Entity) -> bool {
        self.action.get(entity).is_some_and(|a| {
            a.attack_cooldown == 0
                && !matches!(
                    a.state,
                    ActionState::CastAbility { .. } | ActionState::UseItem { .. }
                )
        }) && !self.disarmed(entity)
    }

    /// Whether the target is standing, seen by the attacker's side, open to
    /// attacks and within `reach` edge to edge. A swing at one that turns
    /// ethereal is given up.
    fn worth_swinging_at(&self, attacker: Entity, on: Entity, reach: Fixed) -> bool {
        self.health
            .get(on)
            .is_some_and(|health| health.hp > Fixed::ZERO)
            && self.can_see_of(attacker, on)
            && (!self.attack_immune(on) || self.can_attack_ethereal(attacker))
            && !self.is_untargetable(on)
            && self.open_to_attack_from(attacker, on)
            && !self.focus_fire_replaces_swing(attacker, on)
            && (self.within_reach(attacker, on, reach)
                || self.has_pike_unlimited_range(attacker, on))
    }

    /// Whether the attacker stands where the target may be attacked from
    /// ([`bota_core::attackable_from`]): no swing begins, no cooldown is spent and nothing is
    /// rolled for an attacker who does not, so a click on Roshan from outside his pit walks the
    /// attacker to him and attacks nothing.
    pub(crate) fn open_to_attack_from(&self, attacker: Entity, on: Entity) -> bool {
        self.pos(attacker)
            .is_some_and(|at| self.attack_open_from_position(on, at))
    }

    pub(super) fn attack_open_from_position(&self, on: Entity, at: Vec2) -> bool {
        self.kind
            .get(on)
            .is_none_or(|&kind| bota_core::attackable_from(self.map, kind, at))
    }
}

/// What a cast in progress is casting.
fn what_of(state: ActionState) -> Option<PendingCast> {
    match state {
        ActionState::CastAbility { target, slot, .. } => {
            Some(PendingCast::Ability { slot, target })
        }
        ActionState::UseItem { target, slot, .. } => Some(PendingCast::Item { slot, target }),
        ActionState::Ready | ActionState::Attack { .. } => None,
    }
}

/// The state a cast holds the body in, at a phase.
fn cast_state(what: PendingCast, phase: ActionPhase) -> ActionState {
    match what {
        PendingCast::Ability { slot, target } => ActionState::CastAbility {
            target,
            slot,
            phase,
        },
        PendingCast::Item { slot, target } => ActionState::UseItem {
            target,
            slot,
            phase,
        },
    }
}
