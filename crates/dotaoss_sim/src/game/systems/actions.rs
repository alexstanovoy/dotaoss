//! What a body does: the attack cycle, and the abilities and items it casts.
//!
//! A body does one thing at a time. Who to attack is put in [`Target`] by
//! acquisition, by a creep's own mind or by an order; what to cast is put in
//! `Orders.pending` by an order. Coming round to face either is movement's
//! business. A swing begins only once the target can be seen, is in reach,
//! and the attacker is looking near enough at it; a cast begins once what it
//! is aimed at is in reach.

use dotaoss_core::cast_plan::HullRule;
use dotaoss_core::{
    BEATS_PER_TICK, Behavior, Damage, ItemPotency, ModifierKind, Striker, Talent, ability_def,
    attack_gain, beats, carried_pierces, cross, facing_gap, facing_towards, item_def, kind_def,
    rules,
};
use dotaoss_proto::UnitKind;
use dotaoss_proto::{
    AbilityId, Aim, DamageKind, Fixed, Inflictor, ItemId, ItemSlot, ProjectileModel, Team, Vec2,
};

use crate::game::match_world::cast_of;
use crate::game::specialist::AttackPrd;
use crate::game::{
    Action, ActionPhase, ActionState, AttackShare, Category, Entity, Event, Hit, HitEffect, Laid,
    PendingCast, Projectile, Purpose, Riders, Stats, VendettaStrike, World, ability_hooks, wire_id,
};
use dotaoss_core::heroes::dragon_knight::data::DRAGON_KNIGHT_ELDER_DRAGON_FORM_V;
use dotaoss_core::heroes::ember_spirit::data::EMBER_SPIRIT_FIRE_REMNANT_V;
use dotaoss_core::heroes::huskar::data::HUSKAR_LIFE_BREAK_V as LIFE_BREAK_V;
use dotaoss_core::heroes::monkey_king::data::MONKEY_KING_TREE_DANCE_V;
use dotaoss_core::heroes::ogre_magi::data::OGRE_MAGI_FIREBLAST_V as FIREBLAST_V;
use dotaoss_core::heroes::omniknight::data::OMNIKNIGHT_HAMMER_OF_PURITY_V as HAMMER_OF_PURITY_V;
use dotaoss_core::heroes::techies::data::TECHIES_MUTUALLY_ASSURED_DESTRUCTION_V;
use dotaoss_core::heroes::tinker::data::TINKER_WARP_GRENADE_V;
use dotaoss_core::heroes::void_spirit::data::VOID_SPIRIT_ASTRAL_STEP_V;

/// How a committed channel ended. The action owns the transition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelEnd {
    Interrupted,
    Completed,
}

#[derive(Clone, Copy)]
struct CastInterrupt {
    before: bool,
    during: bool,
    resume_on_stun: bool,
}

/// What one swing deals, rolled when it lands.
#[derive(Clone)]
pub struct Swing {
    /// Who swings it, for health counted in hits.
    pub striker: Striker,
    /// The item or ability credited on secondary attack damage (e.g. Specialist's Array Splitshot).
    pub inflictor: Option<Inflictor>,
    /// Its physical damage.
    pub damage: Damage,
    /// [`Category::Critical`] where it strikes critically, else [`Category::Plain`].
    pub category: Category,
    /// Item that won a physical critical strike roll on this swing, if any.
    pub crit_item: Option<ItemId>,
    /// Whether it goes through evasion for an accuracy aura's sake.
    pub accurate: bool,
    /// The magical damage each pierce that landed adds, and the item that
    /// pierced. Empty for none.
    pub pierced: Vec<(i32, ItemId)>,
    /// What it is dealt at as physical damage.
    pub physical_share: AttackShare,
    /// What it is dealt at as magical damage (keeps an illusion's attack-damage share).
    pub magical_share: AttackShare,
    /// What flat magical pierce damage (MKB/Javelin) is dealt at (keeps an illusion's explicit
    /// flat pierce damage instead of its attack-damage share).
    pub pierce_share: AttackShare,
    /// What its blow does besides its damage.
    pub effect: HitEffect,
    pub vendetta: Option<VendettaStrike>,
    /// The items whose passive its blow lays on the struck.
    pub laid: Laid,
    pub proc: Option<crate::game::AttackProc>,
    /// What its item procs let loose once it lands.
    pub riders: Riders,
    pub echo_slow_item: Option<ItemId>,
    /// Suppresses attack lifesteal on this swing (e.g. Flak Cannon secondary projectiles).
    pub no_lifesteal: bool,
    pub chaos_strike: bool,
    pub tidebringer: Option<crate::game::TidebringerStrike>,
}

impl Swing {
    /// What its own damage is dealt at, `magical` or physical.
    const fn share(&self, magical: bool) -> AttackShare {
        if magical {
            self.magical_share
        } else {
            self.physical_share
        }
    }
}

struct SwingSetup {
    forced_effect: Option<HitEffect>,
    meld_effect: Option<HitEffect>,
    forced_tidebringer: Option<crate::game::TidebringerStrike>,
    vendetta: Option<VendettaStrike>,
    shadow_realm: Option<i32>,
    windup: Option<super::AttackWindup>,
    potency: ItemPotency,
    backstab_bonus: i32,
    backstab_true_strike: bool,
}

struct MainSwing {
    swing: Swing,
    damage: i32,
    effect: HitEffect,
    shredder_extra: u8,
    split: Option<super::strike::SplitShot>,
    accurate: bool,
}

/// How long an ability or an item holds the body: `point` and `backswing` in
/// milliseconds, `duration` in ticks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Timing {
    point: u32,
    backswing: u32,
    duration: u32,
}

impl Timing {
    fn instant(self) -> bool {
        self.point == 0 && self.backswing == 0 && self.duration == 0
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
            || self.holds_instance_channel(entity)
    }

    pub fn channel_policy(&self, entity: Entity) -> Option<dotaoss_core::ChannelPolicy> {
        match self.action.get(entity)?.state {
            ActionState::CastAbility {
                slot,
                phase: ActionPhase::During { .. },
                ..
            } => ability_def(self.ability_in(entity, slot)).map(|def| def.channel),
            _ => None,
        }
    }

    pub fn channel_move_speed(&self, entity: Entity, speed: Fixed) -> Fixed {
        self.channel_policy(entity)
            .filter(|policy| policy.move_speed_pct > 0)
            .map_or(speed, |policy| {
                speed * Fixed::from_ratio(policy.move_speed_pct, 100)
            })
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
        self.mark_changed();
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
            orders.pending_tolerance = None;
            orders.pending_gap = None;
        }
        self.clear_cast_last_seen(entity);
        if let Some(on) = self.unit_aimed_at(pending.target())
            && let Some(at) = self.visible_cast_target_pos(entity, pending, on)
        {
            self.record_cast_last_seen(entity, at);
        }
    }

    fn record_cast_last_seen(&mut self, caster: Entity, at: Vec2) {
        if let Some(entry) = self
            .cast_tracking
            .cast_last_seen
            .iter_mut()
            .find(|(unit, _)| *unit == caster)
        {
            entry.1 = at;
        } else {
            self.cast_tracking.cast_last_seen.push((caster, at));
        }
    }

    fn clear_cast_last_seen(&mut self, caster: Entity) {
        self.cast_tracking
            .cast_last_seen
            .retain(|(unit, _)| *unit != caster);
    }

    fn cast_last_seen(&self, caster: Entity) -> Option<Vec2> {
        self.cast_tracking
            .cast_last_seen
            .iter()
            .find_map(|&(unit, at)| (unit == caster).then_some(at))
    }

    /// The cast an entity has been ordered to make and has not begun.
    pub fn pending_cast(&self, entity: Entity) -> Option<PendingCast> {
        self.orders.get(entity).and_then(|orders| orders.pending)
    }

    pub fn ignores_cast_angle(&self, entity: Entity, pending: PendingCast) -> bool {
        let PendingCast::Ability { slot, .. } = pending else {
            return false;
        };
        let id = self.ability_in(entity, slot);
        self.phoenix_ignores_cast_angle(entity, id)
            || ability_def(id).is_some_and(|def| def.ignores_cast_angle())
    }

    /// Where a cast is aimed, if it is aimed anywhere at all.
    ///
    /// A cast at a unit is aimed where the unit stands while it stands;
    /// one at nothing in particular is aimed nowhere.
    pub fn cast_spot(&self, entity: Entity, pending: PendingCast) -> Option<Vec2> {
        if let PendingCast::Ability {
            slot,
            target: dotaoss_proto::Target::Pos(at),
        } = pending
            && self.ability_in(entity, slot) == dotaoss_proto::AbilityId::PETRIFY
        {
            return self.enchant_stone_pos(entity, at);
        }
        // A scroll read at no point carries to the fountain, and its reader faces that way as he
        // does for a point he names.
        if let PendingCast::Item {
            slot,
            target: dotaoss_proto::Target::None,
        } = pending
            && self
                .item_def_in(entity, usize::from(slot.index()))
                .is_some_and(|def| def.scroll().is_some())
        {
            return Some(dotaoss_core::fountain_pos(
                self.map,
                *self.team.get(entity)?,
            ));
        }
        match pending.target() {
            dotaoss_proto::Target::Pos(pos) | dotaoss_proto::Target::Vector { start: pos, .. } => {
                Some(pos)
            }
            dotaoss_proto::Target::Unit(target)
            | dotaoss_proto::Target::VectorUnit { unit: target, .. } => {
                let on = self.of_wire(target)?;
                self.visible_cast_target_pos(entity, pending, on)
            }
            dotaoss_proto::Target::None => None,
        }
    }

    fn visible_cast_target_pos(
        &self,
        caster: Entity,
        pending: PendingCast,
        on: Entity,
    ) -> Option<Vec2> {
        if !(self.alive(on) || self.rune.contains(on)) {
            return None;
        }
        if let PendingCast::Ability { slot, .. } = pending
            && self.knows_disrupted_target(caster, self.ability_in(caster, slot), on)
        {
            return self.pos(on);
        }
        if self.cast_target_visible(caster, pending, on) {
            return self.pos(on);
        }
        self.cast_last_seen(caster).or_else(|| {
            let side = self.team.get(caster).copied()?;
            self.seen_at_last_pass(side, on)
        })
    }

    fn cast_target_visible(&self, caster: Entity, pending: PendingCast, on: Entity) -> bool {
        if let PendingCast::Ability { slot, .. } = pending
            && self.knows_disrupted_target(caster, self.ability_in(caster, slot), on)
        {
            return true;
        }
        self.can_see_of(caster, on)
            && self
                .team
                .get(caster)
                .copied()
                .is_none_or(|side| self.target_visible_to_side(on, side))
    }

    fn wave_ability_cast_range(
        &self,
        caster: Entity,
        ability: dotaoss_proto::AbilityId,
        level: usize,
    ) -> Option<i32> {
        use dotaoss_core::heroes::{
            beastmaster::data::BEASTMASTER_PRIMAL_ROAR_V, pangolier::data::PANGOLIER_SWASHBUCKLE_V,
        };
        use dotaoss_proto::AbilityId as Ab;
        let value = match ability {
            Ab::FIRE_REMNANT if self.has_scepter(caster) => {
                &EMBER_SPIRIT_FIRE_REMNANT_V.scepter_range
            }
            Ab::ASTRAL_STEP => &VOID_SPIRIT_ASTRAL_STEP_V.max_travel_distance,
            Ab::SWASHBUCKLE => &PANGOLIER_SWASHBUCKLE_V.dash_range,
            Ab::PRIMAL_ROAR => &BEASTMASTER_PRIMAL_ROAR_V.ability_cast_range,
            Ab::MUTUALLY_ASSURED_DESTRUCTION => {
                return Some(self.lv_int(
                    caster,
                    &TECHIES_MUTUALLY_ASSURED_DESTRUCTION_V.ability_cast_range,
                    0,
                ));
            }
            _ => return None,
        };
        Some(self.lv_int(caster, value, level))
    }

    /// A cast range of `range` lengthened by what `entity` carries ([`dotaoss_core::lengthened_reach`]),
    /// then reduced by Bane's Enfeeble or Tinker's Warp Flare percentage cast range reduction.
    pub fn reach_of(&self, entity: Entity, range: i32) -> i32 {
        let bonus = self
            .stats
            .get(entity)
            .map_or(0, |stats| stats.cast_range_bonus);
        let mut reach = dotaoss_core::lengthened_reach(range, bonus);
        let cut_pct = self.enfeeble_cast_range_reduction_pct(entity);
        if cut_pct > 0 && reach > 0 {
            reach = (i64::from(reach) * i64::from(100 - cut_pct) / 100) as i32;
        }
        let warped = self
            .working_modifiers(entity)
            .any(|h| h.kind.effect_id() == dotaoss_proto::EffectId::TINKER_WARP_GRENADE);
        if warped {
            let red = TINKER_WARP_GRENADE_V
                .range_reduction
                .first()
                .int()
                .clamp(0, 100);
            reach = (i64::from(reach) * i64::from(100 - red) / 100)
                .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
        }
        reach
    }

    /// Effective base cast range of `id` for `entity` at `level` (1-based),
    /// accounting for per-level ranges, talents, Aghanim's upgrades, and Elder Dragon Form.
    pub fn ability_cast_range(
        &self,
        entity: Entity,
        id: dotaoss_proto::AbilityId,
        level: u8,
        allied: bool,
    ) -> i32 {
        let base = self.base_ability_cast_range(entity, id, level, allied);
        if base > 0
            && self.has_elder_dragon_form(entity)
            && !ability_def(id)
                .and_then(|def| dotaoss_core::ability_data(def.key))
                .is_some_and(|data| data.behavior.has(Behavior::ATTACK))
        {
            let form_level = self.elder_dragon_form_level(entity);
            let bonus = &DRAGON_KNIGHT_ELDER_DRAGON_FORM_V.bonus_ability_cast_range;
            base + self.lv_int(entity, bonus, form_level)
        } else {
            base
        }
    }

    fn base_ability_cast_range(
        &self,
        entity: Entity,
        id: dotaoss_proto::AbilityId,
        level: u8,
        allied: bool,
    ) -> i32 {
        let idx = dotaoss_core::Rank::learned(level).map_or(0, dotaoss_core::Rank::index);
        if let Some(range) = self.dynamic_cast_range(entity, id, level, allied) {
            return range;
        }
        let def = ability_def(id);
        match def.map_or(dotaoss_core::CastRange::Base, |def| def.cast_range) {
            dotaoss_core::CastRange::Value(value) => return self.lv_int(entity, value, idx),
            dotaoss_core::CastRange::Levels(ranges) => return ranges[idx.min(ranges.len() - 1)],
            dotaoss_core::CastRange::EddaLevels(ranges) => {
                return dotaoss_core::ability_rank_value(ranges, idx);
            }
            dotaoss_core::CastRange::Base => {}
        }
        if let Some(range) = self.wave_ability_cast_range(entity, id, idx) {
            return range;
        }
        let base = dotaoss_core::ability_range_for(id, self.effective_upgrades_of(entity), allied);
        if idx == 4
            && let Some(data) = def.and_then(|def| dotaoss_core::ability_data(def.key))
        {
            let ranges = data.cast_range;
            let read_range = |rank: usize| {
                ranges
                    .get(rank)
                    .or_else(|| ranges.last())
                    .copied()
                    .unwrap_or(0)
            };
            return base + dotaoss_core::ability_rank_value(ranges, idx) - read_range(3);
        }
        base
    }

    /// The cast range of an ability whose reach follows the caster's attack range, stance or
    /// upgrades rather than one script value. `None` for every other ability.
    fn dynamic_cast_range(
        &self,
        entity: Entity,
        id: dotaoss_proto::AbilityId,
        level: u8,
        _allied: bool,
    ) -> Option<i32> {
        use dotaoss_proto::AbilityId as Ab;
        let idx = dotaoss_core::Rank::learned(level).map_or(0, dotaoss_core::Rank::index);
        let attack_range = |unarmed: i32| {
            self.stats
                .get(entity)
                .map_or(unarmed, |stats| stats.attack_range.to_int())
        };
        let range = match id {
            Ab::LIFE_BREAK => {
                ability_def(id).map_or(0, |def| def.range)
                    + self.lv_int(entity, &LIFE_BREAK_V.cast_range_bonus, idx)
            }
            Ab::ENCHANT_TOTEM => {
                if self.has_scepter(entity) {
                    rules::ENCHANT_TOTEM_SCEPTER_DISTANCE
                } else {
                    0
                }
            }
            Ab::SALTWATER_SHIV => {
                attack_range(rules::SALTWATER_SHIV_RANGE) + rules::SALTWATER_SHIV_MELEE_BUFFER
            }
            Ab::TIDEBRINGER => attack_range(150) + rules::SALTWATER_SHIV_MELEE_BUFFER,
            Ab::FROST_ARROWS => attack_range(625),
            Ab::GLAIVES_OF_WISDOM => attack_range(600),
            Ab::ARCANE_ORB | Ab::GEMINATE_ATTACK => attack_range(0),
            Ab::HAMMER_OF_PURITY => {
                attack_range(150) + self.lv_int(entity, &HAMMER_OF_PURITY_V.attack_range_bonus, idx)
            }
            Ab::CHILLING_TOUCH => {
                let base = self
                    .stats
                    .get(entity)
                    .map_or(0, |s| (s.attack_range - s.chilling_touch_range).to_int());
                let bonus = super::ancient_apparition::chilling_touch_bonus_range(
                    self.abilities.get(entity),
                    level,
                );
                base + bonus
            }
            Ab::TREE_DANCE => {
                let jump = &MONKEY_KING_TREE_DANCE_V;
                let distance = if self.is_tree_perched(entity) {
                    &jump.perched_jump_distance
                } else {
                    &jump.ground_jump_distance
                };
                self.lv_int(entity, distance, idx)
            }
            _ => return None,
        };
        Some(range)
    }

    /// Zero-based learned rank of `id` on `entity`, or `None` when unlearned (level 0).
    pub fn learned_index(&self, entity: Entity, id: dotaoss_proto::AbilityId) -> Option<usize> {
        let level = self.carried_level(entity, id);
        (level > 0).then(|| usize::from(level - 1))
    }

    /// Computes [`dotaoss_core::CastReach`] for `caster` through the shared
    /// [`dotaoss_core::cast_reach`] function while preserving cast-range reductions.
    pub fn spell_cast_reach(
        &self,
        caster: Entity,
        row: dotaoss_core::cast_plan::Reach,
        target_hull: Fixed,
    ) -> Option<dotaoss_core::CastReach> {
        let bonus = self
            .stats
            .get(caster)
            .map_or(0, |stats| stats.cast_range_bonus);
        match row {
            dotaoss_core::cast_plan::Reach::Global => {
                dotaoss_core::cast_reach(row, bonus, target_hull)
            }
            dotaoss_core::cast_plan::Reach::Units {
                base,
                takes_bonus,
                buffer,
            } => {
                if !takes_bonus {
                    return dotaoss_core::cast_reach(row, 0, target_hull);
                }
                let effective = self.reach_of(caster, base);
                if base > 0 && effective == base.saturating_add(bonus) {
                    dotaoss_core::cast_reach(row, bonus, target_hull)
                } else {
                    dotaoss_core::cast_reach(
                        dotaoss_core::cast_plan::Reach::Units {
                            base: effective,
                            takes_bonus: false,
                            buffer,
                        },
                        0,
                        target_hull,
                    )
                }
            }
        }
    }

    /// How far a pending cast reaches: its range and, at a unit, the hulls it is measured past
    /// ([`World::cast_hulls`]), plus the runner-lead bonus against a fleeing target, so that what
    /// is in reach is cast at from where the caster stands. Zero for casts that never walk.
    pub fn cast_reach(&self, entity: Entity, pending: PendingCast) -> i32 {
        let range = self.pending_cast_range(entity, pending);
        match self.unit_aimed_at(pending.target()) {
            Some(on) if range > 0 => {
                let row = dotaoss_core::cast_plan::Reach::Units {
                    base: range,
                    takes_bonus: false,
                    buffer: rules::CAST_RANGE_MOTION_BUFFER,
                };
                let fleeing_speed = self.fleeing_target_speed(entity, on);
                dotaoss_core::cast_reach_with_lead(
                    row,
                    0,
                    self.cast_hulls(entity, pending, on),
                    fleeing_speed,
                )
                .map_or(range, |reach| reach.begins.to_int())
            }
            _ => range,
        }
    }

    fn fleeing_target_speed(&self, caster: Entity, on: Entity) -> i32 {
        let (Some(from), Some(at), Some(motion)) =
            (self.pos(caster), self.pos(on), self.motion.get(on))
        else {
            return 0;
        };
        if !dotaoss_core::away(motion.delta, at - from) {
            return 0;
        }
        let step_raw = dotaoss_core::isqrt64(motion.delta.length_squared());
        ((step_raw * i64::from(rules::TICKS_PER_SECOND)) >> Fixed::FRAC_BITS) as i32
    }

    /// How far a cast of `id` goes whose own range is `range`. Attack modifiers and attack-range
    /// spells reach wherever the swing does without taking cast-range bonuses; every other cast
    /// takes what its caster adds or loses.
    fn ability_reach_from(&self, entity: Entity, id: dotaoss_proto::AbilityId, range: i32) -> i32 {
        let range = if range > 0 {
            range.max(rules::MIN_AIMED_CAST_RANGE)
        } else {
            range
        };
        if Self::windrunner_ignores_cast_range_bonus(id) {
            return range;
        }
        let swings = ability_def(id)
            .and_then(|def| dotaoss_core::ability_data(def.key))
            .is_some_and(|data| data.behavior.has(Behavior::ATTACK));
        if !swings {
            return self.reach_of(entity, range);
        }
        let attack = self
            .stats
            .get(entity)
            .map_or(0, |stats| stats.attack_range.to_int());
        range.max(attack)
    }

    /// The reach a unit's own side is told of `id`, with no target named yet.
    pub fn told_ability_reach(
        &self,
        entity: Entity,
        id: dotaoss_proto::AbilityId,
        level: u8,
    ) -> i32 {
        if let Some(range) = self.ad_cast_range_override(id) {
            return range;
        }
        let range = self.ability_cast_range(entity, id, level, false);
        self.jakiro_orb_told_reach(entity, id, range)
            .unwrap_or_else(|| self.ability_reach_from(entity, id, range))
    }

    /// The reach a unit's own side is told of item `id`, with no target named yet.
    pub fn told_item_reach(&self, entity: Entity, id: dotaoss_proto::ItemId) -> i32 {
        let Some(def) = dotaoss_core::item_def(id) else {
            return 0;
        };
        if def.cast_range <= 0 || def.effect.ignores_cast_range_bonus() {
            return def.cast_range;
        }
        self.reach_of(entity, def.cast_range)
    }

    /// The range of a pending cast, bonuses included. Zero for casts that never walk.
    fn pending_cast_range(&self, entity: Entity, pending: PendingCast) -> i32 {
        if let PendingCast::Ability { slot, target } = pending
            && let Some(on) = self.unit_aimed_at(target)
        {
            match self.ability_in(entity, slot) {
                AbilityId::IMPETUS => return self.attack_range_against(entity, on).to_int(),
                AbilityId::TWIN_GATE_WARP if self.fiends_gate_at(on).is_some() => {
                    return super::abyssal_underlord::portal_use_radius();
                }
                _ => {}
            }
        }
        match pending {
            PendingCast::Ability { slot, target } => {
                let id = self.ability_in(entity, slot);
                if self
                    .persuasion_dismissal_target(entity, id, target)
                    .is_some()
                {
                    return 0;
                }
                if id == dotaoss_proto::AbilityId::SPIN_WEB
                    && let dotaoss_proto::Target::Pos(at) = target
                    && self.touches_spin_web(entity, at)
                {
                    return 0;
                }
                if id == dotaoss_proto::AbilityId::STICKY_SNARE
                    && let dotaoss_proto::Target::Vector { start, end } = target
                    && self.snare_touches_spin_web(
                        entity,
                        dotaoss_core::clamp_to_map(start),
                        dotaoss_core::clamp_to_map(end),
                    )
                {
                    return 0;
                }
                if ability_def(id).is_some_and(|def| def.behavior.has(Behavior::OVERSHOOT)) {
                    return 0;
                }
                if id == dotaoss_proto::AbilityId::BURROWSTRIKE
                    && self
                        .ability_state(entity, slot)
                        .is_some_and(|a| a.auto_cast)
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
                    dotaoss_proto::AbilityId::LIQUID_FIRE | dotaoss_proto::AbilityId::LIQUID_ICE
                ) {
                    self.jakiro_orb_reach(entity, range)
                } else {
                    self.ability_reach_from(entity, id, range)
                }
            }
            PendingCast::Item { slot, target } => {
                if self
                    .held_in_bag(entity, usize::from(slot.index()))
                    .is_some_and(|s| s.id == dotaoss_core::SCEPTER_ITEM)
                    && self
                        .unit_aimed_at(target)
                        .is_some_and(|on| self.can_gift_scepter(entity, on))
                {
                    return 0;
                }
                let Some(def) = self.item_def_in(entity, usize::from(slot.index())) else {
                    return 0;
                };
                if matches!(def.effect, dotaoss_core::UseSpec::ForcePush(_))
                    && let Some(on) = self.unit_aimed_at(target)
                    && on != entity
                {
                    return self.reach_of(entity, self.item_range_at(entity, def, on));
                }
                // Aimed at another unit, a use that has something to do for an ally goes as far
                // as the item reaches.
                let at_an_ally = (def.ally.is_some() || def.ally_target)
                    && matches!(target, dotaoss_proto::Target::Unit(id) if id != crate::game::wire_id(entity));
                if at_an_ally
                    || (matches!(def.aim, Some(Aim::Unit | Aim::Tree | Aim::Point))
                        && !def.behavior.has(Behavior::OVERSHOOT))
                {
                    if def.effect.ignores_cast_range_bonus() && !at_an_ally {
                        def.cast_range
                    } else if !at_an_ally
                        && matches!(def.effect, dotaoss_core::UseSpec::Mend(m) if m.eats_a_tree)
                    {
                        self.tango_tree_reach(entity, target, self.reach_of(entity, def.cast_range))
                    } else {
                        self.reach_of(entity, def.cast_range)
                    }
                } else {
                    0
                }
            }
        }
    }

    /// Whether an entity has a cast to make that it still has to walk in
    /// for: one aimed somewhere further off than the cast reaches, a unit
    /// measured to by its plan's [`HullRule`](dotaoss_core::cast_plan::HullRule).
    pub fn cast_out_of_reach(&self, entity: Entity) -> bool {
        self.pending_cast(entity)
            .is_some_and(|pending| self.out_of_reach_for(entity, pending))
    }

    /// Whether `pending`, cast by `entity`, is aimed further off than it reaches.
    fn out_of_reach_for(&self, entity: Entity, pending: PendingCast) -> bool {
        let reach = self.cast_reach(entity, pending);
        if reach <= 0 {
            return false;
        }
        if let Some(on) = self.unit_aimed_at(pending.target()) {
            let spot = if self.cast_target_visible(entity, pending, on) {
                self.pos(on)
            } else {
                self.cast_spot(entity, pending)
            };
            let (Some(spot), Some(at)) = (spot, self.pos(entity)) else {
                return true;
            };
            return !at.within(spot, rules::units(reach));
        }
        let (Some(spot), Some(at)) = (self.cast_spot(entity, pending), self.pos(entity)) else {
            return false;
        };
        !at.within(spot, rules::units(reach))
    }

    /// What a cast's reach adds to its range to reach `on`: the target's hull, or both hulls for
    /// an attack modifier, which reaches as an attack does.
    fn cast_hulls(&self, entity: Entity, pending: PendingCast, on: Entity) -> Fixed {
        let rule = match pending {
            PendingCast::Ability { slot, .. } => ability_def(self.ability_in(entity, slot))
                .map_or(HullRule::BothHulls, |def| {
                    dotaoss_core::cast_plan::cast_plan(def).reach
                }),
            // Dota 7.42a: Dagon 5 (820) goes off in place at 844 from a hero of hull 24.
            PendingCast::Item { .. } => HullRule::TargetHull,
        };
        match rule {
            HullRule::TargetHull => self.hull.get(on).map_or(Fixed::ZERO, |hull| hull.bound),
            HullRule::BothHulls => self.hulls(entity, on),
        }
    }

    /// Breaks off what the body is doing, the way an order does.
    ///
    /// A swing under way is left to the attack cycle, which gives it up on
    /// its own once the target is gone; the recovery after one ends here.
    /// An ability or item that runs on is broken off and told so.
    /// Dodges every attack aimed at a unit, as Dota disjoints them: each
    /// attack's missile in the air at it is given up, and each swing at it
    /// still in its windup is broken off before it lands. Disjointable
    /// tracking spell missiles are dropped as well.
    pub fn disjoint(&mut self, unit: Entity) {
        self.disjoint_inner(unit, false);
    }

    /// Side-aware disjoint hook for invisibility transitions where only undetected sides drop
    /// incoming projectiles.
    pub fn disjoint_undetected(&mut self, unit: Entity) {
        self.disjoint_inner(unit, true);
    }

    fn disjoint_inner(&mut self, unit: Entity, undetected_only: bool) {
        let dodged_spells = self.disjoint_tracking_projectiles_for(unit, undetected_only);
        let seen_by = [
            undetected_only && self.target_visible_to_side(unit, Team::Radiant),
            undetected_only && self.target_visible_to_side(unit, Team::Dire),
            undetected_only && self.target_visible_to_side(unit, Team::Neutral),
        ];
        let team_table = &self.team;
        self.death_prophet.spirits.retain(|sp| {
            sp.exorcism
                || sp.returning
                || sp.target != Some(unit)
                || team_table
                    .get(sp.owner)
                    .is_some_and(|&side| seen_by[side as usize])
        });
        let dodged_attacks = self.disjoint_attack_projectiles_for(unit, undetected_only);
        if dodged_attacks > 0 || dodged_spells > 0 {
            self.on_disjoint_puckish(unit, dodged_attacks, dodged_spells);
        }
    }

    fn disjoint_attack_projectiles_for(&mut self, unit: Entity, undetected_only: bool) -> u32 {
        let my_team = self.team.get(unit).copied();
        let mut dodged_attacks = 0u32;
        let entities = self.take_entity_snapshot();
        for entity in entities.iter().copied() {
            let aimed = self
                .projectile
                .get(entity)
                .filter(|shot| shot.target == unit && shot.striker.is_some())
                .map(|shot| (shot.striker, shot.source));
            if let Some((Some(striker), source)) = aimed {
                let source_side = self
                    .team
                    .get(entity)
                    .copied()
                    .or_else(|| source.and_then(|s| self.team.get(s).copied()));
                if undetected_only
                    && source_side.is_some_and(|side| self.target_visible_to_side(unit, side))
                {
                    continue;
                }
                if self.team.get(entity).copied() != my_team && striker != Striker::Structure {
                    dodged_attacks = dodged_attacks.saturating_add(1);
                }
                if let Some(at) = self.pos(entity) {
                    self.tell_flight_end(
                        entity,
                        at,
                        Some(unit),
                        dotaoss_proto::FlightEnd::Disjointed,
                    );
                }
                self.projectile.remove(entity);
                self.discard(entity);
                continue;
            }
            if !undetected_only
                && self.push.get(entity).is_some_and(|push| {
                    matches!(push.phase, crate::game::PushPhase::ReboundDash { anchor, .. } if anchor == unit)
                })
            {
                self.interrupt_marci_motion(entity);
            }
            let break_windup = !undetected_only
                || self
                    .team
                    .get(entity)
                    .copied()
                    .is_none_or(|side| !self.target_visible_to_side(unit, side));
            if break_windup
                && let Some(action) = self.action.get_mut(entity)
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
        dodged_attacks
    }

    /// Triggers side-aware disjoint for any living entity that just entered invisibility or
    /// True Sight immunity since the previous check.
    pub fn disjoint_newly_hidden(&mut self) {
        let prev = std::mem::take(&mut self.item_detection.hidden_entities);
        let mut now = Vec::with_capacity(prev.len());
        let mut entered = Vec::new();
        for entity in self.entities.iter() {
            if self.alive(entity)
                && self
                    .stats
                    .get(entity)
                    .is_some_and(|s| s.hides || s.true_sight_immune)
            {
                now.push(entity);
                if prev.binary_search(&entity).is_err() {
                    entered.push(entity);
                }
            }
        }
        self.item_detection.hidden_entities = now;
        for entity in entered {
            self.disjoint_undetected(entity);
        }
    }

    /// Records that `entity` broke invisibility so a same-tick re-entry triggers disjoint.
    pub fn note_invis_broken(&mut self, entity: Entity) {
        if self
            .stats
            .get(entity)
            .is_none_or(|s| !s.hides && !s.true_sight_immune)
        {
            self.item_detection.hidden_entities.retain(|&e| e != entity);
        }
    }

    pub fn cancel_action(&mut self, entity: Entity) {
        self.cancel_action_except(entity, 0);
    }

    pub fn cancel_action_except(&mut self, entity: Entity, keep_instance: u32) {
        self.mark_changed();
        self.attack_windup.remove(entity);
        self.cancel_instance_channels_except(entity, keep_instance);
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
                    self.finish_channel(entity, what, ChannelEnd::Interrupted);
                } else if let ActionState::CastAbility {
                    slot,
                    target,
                    phase: ActionPhase::Before { .. },
                } = action.state
                {
                    let ability = self.ability_in(entity, slot);
                    if ability == dotaoss_proto::AbilityId::ASSASSINATE
                        && let Some(on) = self.unit_aimed_at(target)
                    {
                        self.clear_assassinate_mark(entity, on);
                    }
                    if let Some(hooks) = crate::game::ability_hooks(ability) {
                        (hooks.on_windup_cancel)(self, entity, target);
                    }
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
        self.disjoint_newly_hidden();
        let entities = self.take_entity_snapshot();
        // An isolated action step did not run the full tick's regeneration pass.
        if self.building_tick_view {
            self.tick_regeneration_clocks(&entities);
        }
        for entity in entities.iter().copied() {
            self.sync_item_prd(entity);
            self.run_action(entity);
        }
        self.recycle_entity_snapshot(entities);
        self.disjoint_newly_hidden();
    }

    /// Runs one entity's action one tick on: the phase the tick began in is
    /// broken off or carried on, and what comes due after it is done.
    fn run_action(&mut self, entity: Entity) {
        if self.has_effect(entity, dotaoss_proto::EffectId::TUSK_SNOWBALL_MOVEMENT) {
            // Tusk goes on casting from inside the Snowball, whose states keep him from walking,
            // swinging and using items; those he carries do nothing.
            if self.tusk.snowballs.iter().any(|s| s.owner == entity) {
                self.run_ordinary_action(entity);
            } else {
                self.hold_immediate_casts(entity);
            }
            return;
        }
        if self.only_cast_left(entity).is_some() {
            self.set_off_immediate_casts(entity);
            return;
        }
        if self.holds_reflected_channel(entity) {
            self.hold_immediate_casts(entity);
            return;
        }
        if self.is_supernova_passenger(entity) && !self.is_cycloned(entity) {
            self.run_supernova_action(entity);
            return;
        }
        if self.is_searing_swooping(entity) {
            self.hold_immediate_casts(entity);
            self.cancel_action(entity);
            return;
        }
        if (self.is_out_of_world(entity)
            && !self.wears(entity, ModifierKind::TricksOfTheTradePhase)
            && !self.modifiers.get(entity).is_some_and(|m| {
                m.active()
                    .any(|h| h.kind.effect_id() == dotaoss_proto::EffectId::PHASE_SHIFT)
            }))
            || self.is_cycloned(entity)
            || self.is_skewering(entity)
        {
            self.hold_immediate_casts(entity);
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

    pub fn supernova_pending_cast(&self, entity: Entity) -> Option<PendingCast> {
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
        self.set_off_immediate_casts(entity);
        let took = self.try_pending(entity);
        let Some(mut action) = self.action.get(entity).copied() else {
            return;
        };
        if let ActionState::CastAbility {
            slot,
            target,
            phase,
        } = action.state
            && self.supernova_allows_cast(entity, self.ability_in(entity, slot))
        {
            let gain = if took { 0 } else { BEATS_PER_TICK };
            let control = self.action_control(entity);
            let interrupted = control.feared || control.hexed;
            let broken = self.carry_cast_on(
                entity,
                &mut action,
                (PendingCast::Ability { slot, target }, phase),
                gain,
                CastInterrupt {
                    before: interrupted || control.held || control.silenced,
                    during: interrupted,
                    resume_on_stun: false,
                },
            );
            if !broken {
                self.advance_cast_phases(entity, &mut action);
            }
            self.action.insert(entity, action);
        }
    }

    fn run_ordinary_action(&mut self, entity: Entity) {
        self.set_off_immediate_casts(entity);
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
        let control = self.action_control(entity);
        let held = control.held || control.feared;
        // A cast that took the body this tick has run for none of it.
        let cast_gain = if took { 0 } else { BEATS_PER_TICK };
        let broken = match action.state {
            ActionState::Ready => false,
            ActionState::Attack { target, phase } => {
                self.carry_swing_on(entity, &mut action, target, phase, &stats, held)
            }
            ActionState::CastAbility {
                phase,
                slot,
                target,
            } => self.carry_ability_action(
                entity,
                &mut action,
                (PendingCast::Ability { slot, target }, phase),
                (took, gain, cast_gain),
                (control, held),
            ),
            ActionState::UseItem {
                phase,
                slot,
                target,
            } => self.carry_item_action(
                entity,
                &mut action,
                (PendingCast::Item { slot, target }, phase),
                cast_gain,
                (control, held),
            ),
        };
        if !broken {
            self.come_due(entity, &mut action, &stats, carry, held);
        }
        if !matches!(
            action.state,
            ActionState::Attack {
                phase: ActionPhase::Before { .. },
                ..
            }
        ) {
            self.attack_windup.remove(entity);
        }
        self.action.insert(entity, action);
        self.release_waiting(entity);
    }

    fn carry_ability_action(
        &mut self,
        entity: Entity,
        action: &mut Action,
        (what, phase): (PendingCast, ActionPhase),
        (took, attack_gain, base_cast_gain): (bool, u32, u32),
        (control, held): (dotaoss_core::control::ActionControl, bool),
    ) -> bool {
        let PendingCast::Ability { slot, .. } = what else {
            return false;
        };
        let ab_id = self.ability_in(entity, slot);
        let cast_gain = if !took
            && (ab_id == AbilityId::TIDEBRINGER || Self::undying_uses_attack_point_cast(ab_id))
        {
            attack_gain
        } else {
            base_cast_gain
        };
        let oo_in_duel = self.can_cast_overwhelming_odds_in_duel(entity, ab_id);
        let silenced = !oo_in_duel && self.cast_silence_blocks(entity, ab_id);
        let mut channel_ctrl = control;
        channel_ctrl.held = self.channel_held(entity);
        channel_ctrl.silenced = !oo_in_duel && self.channel_silence_blocks(entity, ab_id);
        if oo_in_duel {
            channel_ctrl.taunted = false;
        }
        let root_disables = ability_def(ab_id).is_some_and(|def| def.root_disables());
        let interrupt_channel = if root_disables {
            channel_ctrl.interrupts_movement_ability_channel()
        } else {
            channel_ctrl.interrupts_ability_channel()
        };
        let root_blocked = root_disables && (control.rooted || control.leashed);
        let resume_on_stun = control.held
            && !control.dead
            && !control.feared
            && !control.taunted
            && !control.hexed
            && !silenced
            && !root_blocked;
        self.carry_cast_on(
            entity,
            action,
            (what, phase),
            cast_gain,
            CastInterrupt {
                before: held || interrupt_channel || silenced,
                during: interrupt_channel,
                resume_on_stun,
            },
        )
    }

    fn carry_item_action(
        &mut self,
        entity: Entity,
        action: &mut Action,
        (what, phase): (PendingCast, ActionPhase),
        cast_gain: u32,
        (control, held): (dotaoss_core::control::ActionControl, bool),
    ) -> bool {
        let PendingCast::Item { slot, .. } = what else {
            return false;
        };
        let interrupt = self.channel_interrupted(entity);
        let item_def = self.active_item_def(entity, usize::from(slot.index()));
        let mute_breaks_tp = control.muted
            && item_def.is_some_and(|def| matches!(def.effect, dotaoss_core::UseSpec::Teleport(_)));
        let root_blocked = item_def.is_some_and(|def| def.behavior.has(Behavior::ROOT_DISABLES))
            && (control.rooted || control.leashed);
        let resume_on_stun = control.held
            && !control.dead
            && !control.feared
            && !control.taunted
            && !control.hexed
            && !control.muted
            && !root_blocked;
        self.carry_cast_on(
            entity,
            action,
            (what, phase),
            cast_gain,
            CastInterrupt {
                before: held || interrupt,
                during: interrupt || mute_breaks_tp,
                resume_on_stun,
            },
        )
    }

    fn attack_gain_against(&self, entity: Entity, stats: &Stats) -> u32 {
        let target = self
            .action
            .get(entity)
            .filter(|action| action.orb.is_some())
            .and_then(|action| match action.state {
                ActionState::Attack { target, .. } => Some(target),
                _ => None,
            })
            .or_else(|| self.target.get(entity).map(|target| target.0));
        let bonus_as = self.shadow_strike_attack_speed_bonus(entity, target)
            + target.map_or(0, |target| {
                self.open_wounds_attack_speed_bonus(entity, target)
                    + self.pike_attack_speed_bonus(entity, target)
            });
        self.unit_attack_gain(
            entity,
            stats.attack_speed + dotaoss_proto::Fixed::from_int(bonus_as),
        )
    }

    pub fn current_attack_gain(&self, unit: Entity) -> u32 {
        self.stats
            .get(unit)
            .map_or(0, |stats| self.attack_gain_against(unit, stats))
    }

    pub fn rescale_attack_cooldown(&mut self, unit: Entity, gain_before: u32) {
        if gain_before == 0 {
            return;
        }
        let gain_after = self.current_attack_gain(unit);
        if let Some(action) = self.action.get_mut(unit) {
            action.attack_cooldown = (u64::from(action.attack_cooldown) * u64::from(gain_after)
                / u64::from(gain_before)) as u32;
        }
    }

    fn pike_attack_speed_bonus(&self, attacker: Entity, target: Entity) -> i32 {
        if self.team.get(attacker) == self.team.get(target) {
            return 0;
        }
        let target_id = wire_id(target);
        self.modifiers.get(attacker).map_or(0, |mods| {
            mods.active()
                .filter_map(|m| match m.kind {
                    ModifierKind::HurricanePikeRange {
                        target: id,
                        attacks_left,
                        bonus_as,
                    } if id == target_id && attacks_left > 0 => Some(bonus_as),
                    _ => None,
                })
                .sum()
        })
    }

    /// Carries out the next order a cast point or a stun made an entity wait for, once
    /// the cast has gone off and nothing holds the body: not another cast in
    /// its point or running on, none walking into range, not stunned, feared
    /// or taunted. A stun that broke the cast off lets the orders run when it
    /// ends. The orders behind it keep waiting; one that needs no body has its turn in
    /// [`World::set_off_immediate_casts`].
    fn release_waiting(&mut self, entity: Entity) {
        let Some(next) = self
            .waiting
            .get(entity)
            .and_then(|waiting| waiting.iter().next())
        else {
            return;
        };
        if self.immediate_cast(entity, &next.order).is_some() {
            return;
        }
        if matches!(
            self.cast_phase(entity),
            Some(ActionPhase::Before { .. } | ActionPhase::During { .. })
        ) || self.pending_cast(entity).is_some()
            || self.action_control(entity).suspends_orders()
        {
            return;
        }
        let Some(mut rest) = self.waiting.remove(entity) else {
            return;
        };
        let (Some(next), Some(&slot)) = (rest.pop(), self.owner.get(entity)) else {
            return;
        };
        self.take_up(entity, slot, next, &mut Vec::new());
        if !rest.is_empty() {
            self.waiting.insert(entity, rest);
        }
    }

    fn unit_attack_gain(&self, unit: Entity, speed: dotaoss_proto::Fixed) -> u32 {
        self.marci_attack_gain(unit, speed)
            .unwrap_or_else(|| attack_gain(speed))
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
            + self.open_wounds_attack_speed_bonus(entity, target)
            + self.pike_attack_speed_bonus(entity, target);
        let gain = self.unit_attack_gain(
            entity,
            stats.attack_speed + dotaoss_proto::Fixed::from_int(bonus_as),
        );
        let phase = match phase {
            ActionPhase::Before { progress } => {
                if held
                    || (action.orb.is_none()
                        && self.target.get(entity).is_none()
                        && self.static_link_target(entity) != Some(target))
                    || self.disarmed(entity)
                    || action
                        .orb
                        .is_some_and(|slot| self.manual_orb_silenced(entity, slot))
                    || !self.still_worth_swinging_at(
                        entity,
                        target,
                        self.orb_swing_range(entity, target, stats, action.orb),
                    )
                {
                    action.state = ActionState::Ready;
                    action.attack_cooldown = 0;
                    action.orb = None;
                    return true;
                }
                let slow = self.winds_up_slowly_off_target(entity)
                    && !self.faces(entity, self.pos(target));
                ActionPhase::Before {
                    progress: progress + if slow { gain / 2 } else { gain },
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
        (what, phase): (PendingCast, ActionPhase),
        cast_gain: u32,
        interrupt: CastInterrupt,
    ) -> bool {
        let phase = match phase {
            ActionPhase::Before { progress } => {
                if interrupt.before {
                    if let PendingCast::Ability { slot, target } = what {
                        let ability = self.ability_in(entity, slot);
                        if ability == dotaoss_proto::AbilityId::ASSASSINATE
                            && let Some(on) = self.unit_aimed_at(target)
                        {
                            self.clear_assassinate_mark(entity, on);
                        }
                        if let Some(hooks) = crate::game::ability_hooks(ability) {
                            (hooks.on_windup_cancel)(self, entity, target);
                        }
                    }
                    action.state = ActionState::Ready;
                    if interrupt.resume_on_stun && self.pending_cast(entity).is_none() {
                        self.resume_cast_after_stun(entity, what);
                    }
                    return true;
                }
                ActionPhase::Before {
                    progress: progress + cast_gain,
                }
            }
            ActionPhase::During { progress } => {
                let during_interrupt = interrupt.during || self.channel_held(entity);
                if during_interrupt || !self.call_during(entity, what) {
                    self.finish_channel(entity, what, ChannelEnd::Interrupted);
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

    fn resume_cast_after_stun(&mut self, entity: Entity, what: PendingCast) {
        if self.waiting.get(entity).is_some_and(|w| !w.is_empty()) {
            return;
        }
        let order = match what {
            PendingCast::Ability { slot, target } => {
                crate::game::ResolvedOrder::Cast { slot, target }
            }
            PendingCast::Item { slot, target } => crate::game::ResolvedOrder::Use { slot, target },
        };
        let queued = crate::game::Queued {
            order,
            seq: 0,
            giver: None,
            layout_epoch: self.ability_order_epoch(entity, &order),
            resumed: true,
        };
        let mut waiting = self.waiting.remove(entity).unwrap_or_default();
        waiting.push(queued);
        self.waiting.insert(entity, waiting);
    }

    fn advance_cast_phases(&mut self, entity: Entity, action: &mut Action) {
        // At most cast point, completion and backswing can come due in one tick.
        for _ in 0..3 {
            let ActionState::CastAbility {
                slot,
                target,
                phase,
            } = action.state
            else {
                break;
            };
            let what = PendingCast::Ability { slot, target };
            if !self.cast_due(entity, action, what, phase) {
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
                    if let Some((slot, pending)) = self.pending_manual_orb(entity) {
                        if !held
                            && self.start_manual_orb(entity, action, stats, slot, pending, carry)
                        {
                            carry = carry.saturating_sub(len);
                            continue;
                        }
                        return;
                    }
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
                        && !held
                        && !self.disarmed(entity)
                        && !self.dash_bars_swings(entity)
                        && stats.damage > 0
                        && let Some(on) = attack_target
                        && self.may_swing(entity, on, stats)
                    {
                        self.start_swing(entity, action, on, None, len, carry);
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
                ActionState::CastAbility {
                    slot,
                    target,
                    phase,
                } => {
                    let what = PendingCast::Ability { slot, target };
                    if !self.cast_due(entity, action, what, phase) {
                        return;
                    }
                }
                ActionState::UseItem {
                    slot,
                    target,
                    phase,
                } => {
                    let what = PendingCast::Item { slot, target };
                    if !self.cast_due(entity, action, what, phase) {
                        return;
                    }
                }
            }
        }
    }

    fn start_swing(
        &mut self,
        entity: Entity,
        action: &mut Action,
        target: Entity,
        orb: Option<crate::game::BookSlot>,
        cycle: u32,
        carry: u32,
    ) {
        let head_start = self.slow_windup_head_start(entity, target);
        action.state = ActionState::Attack {
            target,
            phase: ActionPhase::Before {
                progress: carry + head_start,
            },
        };
        action.orb = orb;
        let orb_ability = orb.map(|slot| self.ability_in(entity, slot));
        self.capture_attack_windup(entity, target, orb_ability);
        action.attack_cooldown = cycle.saturating_sub(carry);
        self.end_mischief(entity);
        self.on_attack_start_neutral(entity, target);
        if orb.is_none() {
            self.begin_attack_hooks(entity, target);
        } else {
            self.on_attack_start_enchantress(entity, target);
            self.on_attack_start_legion_commander(entity, target);
        }
    }

    fn pending_manual_orb(&self, entity: Entity) -> Option<(crate::game::BookSlot, PendingCast)> {
        let pending @ PendingCast::Ability { slot, .. } = self.pending_cast(entity)? else {
            return None;
        };
        self.has_attack_windup(entity, slot)
            .then_some((slot, pending))
    }

    pub fn is_repeating_manual_orb(
        &self,
        entity: Entity,
        slot: crate::game::BookSlot,
        target: dotaoss_proto::Target,
    ) -> bool {
        self.action.get(entity).is_some_and(|action| {
            action.orb == Some(slot)
                && matches!(action.state, ActionState::Attack {
                    target: on,
                    phase: ActionPhase::Before { .. },
                } if target == dotaoss_proto::Target::Unit(wire_id(on)))
        })
    }

    fn has_attack_windup(&self, entity: Entity, slot: crate::game::BookSlot) -> bool {
        ability_def(self.ability_in(entity, slot)).is_some_and(|def| {
            dotaoss_core::cast_plan::cast_plan(def).class
                == dotaoss_core::cast_plan::CastClass::AttackModifier
        })
    }

    fn manual_orb_silenced(&self, entity: Entity, slot: crate::game::BookSlot) -> bool {
        self.silenced(entity)
            && ability_def(self.ability_in(entity, slot))
                .is_none_or(|def| !def.cast_while_silenced())
    }

    fn start_manual_orb(
        &mut self,
        entity: Entity,
        action: &mut Action,
        stats: &Stats,
        slot: crate::game::BookSlot,
        pending: PendingCast,
        carry: u32,
    ) -> bool {
        if action.attack_cooldown > 0
            || self.disarmed(entity)
            || self.command_locked(entity)
            || self.dash_bars_swings(entity)
            || self.cast_out_of_reach(entity)
            || !self.faces(entity, self.cast_spot(entity, pending))
        {
            return false;
        }
        self.order_cast_off(entity);
        let Some(on) = self.unit_aimed_at(pending.target()) else {
            return false;
        };
        let Some(ability) = self.ability_state(entity, slot) else {
            return false;
        };
        let Some(def) = ability_def(ability.id) else {
            return false;
        };
        if self.cast_blocked(entity, ability, def).is_some()
            || self.manual_orb_silenced(entity, slot)
            || self.short_of_mana_for_cast(entity, ability)
            || !self.worth_swinging_at(
                entity,
                on,
                self.orb_swing_range(entity, on, stats, Some(slot)),
            )
        {
            return false;
        }
        self.start_swing(
            entity,
            action,
            on,
            Some(slot),
            beats(stats.attack_time),
            carry,
        );
        true
    }

    fn release_swing(
        &mut self,
        entity: Entity,
        action: &mut Action,
        target: Entity,
        stats: &Stats,
    ) -> bool {
        let windup = |world: &mut Self| {
            let begun = world.take_attack_windup(entity, target);
            Some(begun.unwrap_or(super::AttackWindup::plain(target)))
        };
        let Some(slot) = action.orb.take() else {
            let stats = self.attack_launch_stats(entity, target, stats);
            let windup = windup(self);
            self.strike_from_windup(entity, target, &stats, None, None, windup);
            return true;
        };
        if self.ability_in(entity, slot) == AbilityId::IMPETUS {
            let effect = self.release_impetus_attack(entity, slot, target);
            let windup = windup(self);
            self.strike_from_windup(entity, target, stats, effect, None, windup);
            return true;
        }
        // The orb's own handler lets the attack go, and is to find that it had a windup.
        if let Some(begun) = windup(self) {
            self.attack_windup.insert(entity, begun);
        }
        // The windup already started the attack clock. Let the cast's release
        // handler see a ready attack and keep the clock advanced by this swing.
        self.action.insert(
            entity,
            Action {
                attack_cooldown: 0,
                ..*action
            },
        );
        self.begin(
            entity,
            PendingCast::Ability {
                slot,
                target: dotaoss_proto::Target::Unit(wire_id(target)),
            },
        )
        .went()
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
                let head_start_made_up = if self.winds_up_slowly_off_target(entity) {
                    self.attack_gain_against(entity, stats)
                } else {
                    0
                };
                let Some(over) = cross(progress, beats(point) + head_start_made_up) else {
                    return false;
                };
                if !self.release_swing(entity, action, target, stats) {
                    action.state = ActionState::Ready;
                    action.attack_cooldown = 0;
                    return false;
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
                // A long backswing cannot postpone the next attack beyond its period.
                if action.attack_cooldown > 0
                    && cross(progress, beats(stats.attack_backswing)).is_none()
                {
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
    fn cast_due(
        &mut self,
        entity: Entity,
        action: &mut Action,
        what: PendingCast,
        phase: ActionPhase,
    ) -> bool {
        let Some(timing) = self.timing_of(entity, what) else {
            action.state = ActionState::Ready;
            return true;
        };
        match phase {
            ActionPhase::Before { progress } => {
                let Some(over) = cross(progress, beats(timing.point)) else {
                    return false;
                };
                action.state = match self.begin(entity, what) {
                    super::cast::CastOutcome::Applied if self.is_infesting(entity) => {
                        action.state = ActionState::Ready;
                        return false;
                    }
                    super::cast::CastOutcome::Applied => {
                        if timing.duration > 0
                            && let PendingCast::Ability { slot, .. } = what
                            && let Some(ability) =
                                dotaoss_core::NeutralAbility::of(self.ability_in(entity, slot))
                        {
                            self.start_native_channel(entity, ability, timing.duration);
                        }
                        if self.is_tidebringer_cast(entity, what)
                            && let Some(launched) = self.action.get(entity)
                        {
                            action.attack_cooldown = launched.attack_cooldown;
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
                self.finish_channel(entity, what, ChannelEnd::Completed);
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

    pub fn attack_ready(&self, entity: Entity) -> bool {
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
    fn pending_unit_target_ready(&mut self, entity: Entity, pending: PendingCast) -> bool {
        let Some(on) = self.unit_aimed_at(pending.target()) else {
            return true;
        };
        if !(self.alive(on) || self.rune.contains(on)) {
            self.order_cast_off(entity);
            return false;
        }
        if !self.cast_target_visible(entity, pending, on) {
            let vanished_in_sight = self
                .team
                .get(entity)
                .copied()
                .zip(self.cast_last_seen(entity))
                .is_some_and(|(side, at)| self.can_see_point(side, at));
            if vanished_in_sight || !self.cast_out_of_reach(entity) {
                self.order_cast_off(entity);
            }
            return false;
        }
        if let Some(at) = self.pos(on) {
            self.record_cast_last_seen(entity, at);
        }
        true
    }

    fn pending_cast_blocked(&self, entity: Entity, pending: PendingCast) -> bool {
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
        self.cast_out_of_reach(entity)
            || (self.is_tidebringer_cast(entity, pending) && !self.attack_ready(entity))
            || (self.held(entity) && !self_smash)
            || self.feared(entity)
            || (self.command_locked(entity) && !oo_in_duel)
    }

    fn try_pending(&mut self, entity: Entity) -> bool {
        let Some(pending) = self.pending_cast(entity) else {
            self.clear_cast_last_seen(entity);
            return false;
        };
        if self.little_friend(entity).is_some() {
            return false;
        }
        if !self.alive(entity) || self.pending_refuses_immune_target(entity, pending) {
            self.order_cast_off(entity);
            return false;
        }
        if !self.pending_unit_target_ready(entity, pending) {
            return false;
        }
        let spot = self.cast_spot(entity, pending);
        if pending.target() != dotaoss_proto::Target::None
            && self.unit_aimed_at(pending.target()).is_none()
            && spot.is_none()
        {
            self.order_cast_off(entity);
            return false;
        }
        if self.pending_manual_orb(entity).is_some() || self.pending_cast_blocked(entity, pending) {
            return false;
        }
        let Some(timing) = self.timing_of(entity, pending) else {
            self.order_cast_off(entity);
            return false;
        };
        let self_smash = matches!(
            pending,
            PendingCast::Ability { slot, .. }
                if self.can_smash_while_petrified(entity, self.ability_in(entity, slot))
        );
        let ignore_cast_angle = matches!(
            pending,
            PendingCast::Ability { slot, .. }
                if self.ability_in(entity, slot) == dotaoss_proto::AbilityId::BRISTLEBACK
        );
        if !self_smash
            && !ignore_cast_angle
            && !self.ignores_cast_angle(entity, pending)
            && !self.faces_cast_aim(entity, spot)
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
        if let PendingCast::Ability { slot, target } = pending {
            let ability = self.ability_in(entity, slot);
            if ability == dotaoss_proto::AbilityId::ASSASSINATE {
                self.begin_assassinate_windup(entity, target);
            }
            if let Some(hooks) = crate::game::ability_hooks(ability) {
                (hooks.on_windup_start)(self, entity, target);
            }
        }
        self.occupy(
            entity,
            cast_state(pending, ActionPhase::Before { progress: 0 }),
        );
    }

    /// Whether a caster is facing its aim well enough to begin the cast it was ordered. How far
    /// off its aim it may still be is settled once, by how far off it stood the first tick it was
    /// in reach to begin ([`dotaoss_core::cast_tolerance`]), and it begins on the first tick it
    /// starts within that: still turning, the further it had to come round the more so. What
    /// cannot turn faces every way, and a spot underfoot is faced from any side.
    fn faces_cast_aim(&mut self, entity: Entity, spot: Option<Vec2>) -> bool {
        if self.acts_without_turning(entity) || self.is_kez_parrying(entity) {
            return true;
        }
        let (Some(spot), Some(at), Some(stats)) =
            (spot, self.transform.get(entity), self.stats.get(entity))
        else {
            return true;
        };
        if stats.turn_rate == 0 || at.pos == spot {
            return true;
        }
        let rate = stats.turn_rate;
        let current = facing_gap(at.facing, facing_towards(at.pos, spot));
        let Some(orders) = self.orders.get_mut(entity) else {
            return current <= rules::ATTACK_ANGLE_BRADS;
        };
        let gap = orders.pending_gap.take().unwrap_or(current);
        let tolerance = *orders
            .pending_tolerance
            .get_or_insert_with(|| dotaoss_core::cast_tolerance(gap, rate));
        gap <= tolerance
    }

    /// Whether an entity looks at a spot within the angle a swing allows: 11.5 degrees
    /// (Liquipedia, *Turn Rate*). What cannot turn faces every way, and a spot underfoot is
    /// faced from any side.
    fn faces(&self, entity: Entity, spot: Option<Vec2>) -> bool {
        if self.acts_without_turning(entity) || self.is_kez_parrying(entity) {
            return true;
        }
        let (Some(spot), Some(at), Some(stats)) =
            (spot, self.transform.get(entity), self.stats.get(entity))
        else {
            return true;
        };
        stats.turn_rate == 0
            || at.pos == spot
            || facing_gap(at.facing, facing_towards(at.pos, spot)) <= rules::ATTACK_ANGLE_BRADS
    }

    /// Sets off the immediate casts an entity was ordered to make this tick, in the order given
    /// and beside whatever it is doing, and then the first of those a stun held: they go off one
    /// a tick, from the tick it ends on (Dota 7.42a). What the entity cannot cast now waits for
    /// when it can.
    fn set_off_immediate_casts(&mut self, entity: Entity) {
        self.set_off_casts_given_now(entity);
        if self.take_up_held_cast(entity) {
            self.set_off_casts_given_now(entity);
        }
    }

    /// Leaves the immediate casts an entity was ordered to make this tick to wait, as those given
    /// to a stunned one do.
    fn hold_immediate_casts(&mut self, entity: Entity) {
        if let Some(orders) = self.orders.get_mut(entity) {
            orders.immediate = None;
        }
    }

    fn set_off_casts_given_now(&mut self, entity: Entity) {
        let Some(last) = self.orders.get(entity).and_then(|orders| orders.immediate) else {
            return;
        };
        let going_off = self.going_off(entity);
        self.hold_immediate_casts(entity);
        if going_off == 0 {
            // A neutral's own cast, which it chooses again when it could not make it.
            if self.casts_now(entity, last) {
                self.set_off(entity, last);
            }
            return;
        }
        let mut held = 0;
        for _ in 0..going_off {
            let Some(next) = self
                .waiting
                .get(entity)
                .and_then(|waiting| waiting.iter().nth(held))
            else {
                return;
            };
            let Some(cast) = cast_of(&next.order) else {
                return;
            };
            if !self.casts_now(entity, cast) {
                held += 1;
                continue;
            }
            let Some(next) = self.take_waiting(entity, held) else {
                return;
            };
            // The mark on a cast given alone is taken off by itself once its slot holds another
            // ability. Of several, one that goes off before another may have moved the abilities.
            let known = going_off == 1
                || self
                    .check_ability_epoch(entity, &next.order, next.layout_epoch)
                    .is_ok();
            if known {
                self.set_off(entity, cast);
            } else if let Some(slot) = next.giver.or_else(|| self.owner.get(entity).copied()) {
                self.refused.push(crate::game::RefusedOrder {
                    slot,
                    seq: next.seq,
                    reason: dotaoss_proto::RejectReason::EmptySlot,
                });
            }
        }
    }

    /// Takes up the first order that waits when it is an immediate cast nothing holds any
    /// longer: no stun, fear or taunt, and no channel it would end.
    fn take_up_held_cast(&mut self, entity: Entity) -> bool {
        let Some(next) = self
            .waiting
            .get(entity)
            .and_then(|waiting| waiting.iter().next())
        else {
            return false;
        };
        let order = next.order;
        let ready = self
            .immediate_cast(entity, &order)
            .is_some_and(|cast| self.casts_now(entity, cast))
            && (!self.is_channelling(entity) || self.order_class(entity, &order).keeps_channel());
        if !ready {
            return false;
        }
        let Some(&slot) = self.owner.get(entity) else {
            self.waiting.remove(entity);
            return false;
        };
        let Some(next) = self.take_waiting(entity, 0) else {
            return false;
        };
        self.take_up(entity, slot, next, &mut Vec::new());
        true
    }

    /// Whether an entity can make an immediate cast now: no stun, fear or taunt that the cast
    /// heeds holds it, and no state that leaves it another cast alone.
    fn casts_now(&self, entity: Entity, cast: PendingCast) -> bool {
        let ability = match cast {
            PendingCast::Ability { slot, .. } => Some(self.ability_in(entity, slot)),
            PendingCast::Item { .. } => None,
        };
        if self
            .only_cast_left(entity)
            .is_some_and(|only| ability != Some(only))
        {
            return false;
        }
        if self.is_supernova_passenger(entity)
            && !ability.is_some_and(|ability| self.supernova_allows_cast(entity, ability))
        {
            return false;
        }
        if ability.is_some_and(|ability| self.cast_ignores_disable(entity, ability)) {
            return true;
        }
        let in_duel =
            ability.is_some_and(|ability| self.can_cast_overwhelming_odds_in_duel(entity, ability));
        !self.held(entity) && !self.feared(entity) && (in_duel || !self.command_locked(entity))
    }

    /// The one ability an entity away from the field can cast there: Consume inside a host, the
    /// landing in the air.
    fn only_cast_left(&self, entity: Entity) -> Option<AbilityId> {
        if self.is_infesting(entity) {
            Some(AbilityId::CONSUME)
        } else if self.has_effect(entity, dotaoss_proto::EffectId::SOLAR_GUARDIAN_AIR) {
            Some(AbilityId::DAWNBREAKER_LAND)
        } else {
            None
        }
    }

    fn set_off(&mut self, entity: Entity, cast: PendingCast) {
        // An immediate item aimed at another unit out of its reach (a Bottle at a distant ally)
        // walks in like any other use, and goes off once it reaches.
        if let PendingCast::Item { target, .. } = cast
            && self.unit_aimed_at(target).is_some_and(|on| on != entity)
            && self.out_of_reach_for(entity, cast)
        {
            self.cancel_action(entity);
            self.order_cast(entity, cast);
        } else {
            self.begin(entity, cast);
        }
    }

    pub fn order_cast_off(&mut self, entity: Entity) {
        if let Some(orders) = self.orders.get_mut(entity) {
            orders.pending = None;
        }
        self.clear_cast_last_seen(entity);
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
                .and_then(|bag| bag.usable_stack(usize::from(slot.index())))
                .is_some_and(|stack| {
                    stack.rune.is_some()
                        || item_def(stack.id).is_some_and(|def| {
                            def.behavior.has(Behavior::IGNORE_INVISIBLE)
                                || matches!(def.effect, dotaoss_core::UseSpec::Invisibility(_))
                        })
                }),
            PendingCast::Ability { slot, .. } => {
                let id = self.ability_in(entity, slot);
                ability_def(id)
                    .and_then(|def| dotaoss_core::ability_data(def.key))
                    .is_some_and(|d| d.behavior.has(Behavior::IGNORE_INVISIBLE))
                    || Self::preserves_invisibility_brewling(id)
                    || matches!(
                        id,
                        AbilityId::JUXTAPOSE
                            | AbilityId::TRACK
                            | AbilityId::FRIENDLY_SHADOW
                            | AbilityId::SHADOW_WALK
                            | AbilityId::SKELETON_WALK
                            | AbilityId::GHOST_WALK
                            | AbilityId::RAVENS_VEIL
                    )
            }
        };
        let went = match what {
            PendingCast::Ability { slot, target } => {
                self.begin_ability_outcome(entity, slot, target)
            }
            PendingCast::Item { slot, target } => {
                if self.begin_item_and_follow_up(entity, usize::from(slot.index()), target) {
                    super::cast::CastOutcome::Applied
                } else {
                    super::cast::CastOutcome::Refused
                }
            }
        };
        let manual_orb = matches!(what, PendingCast::Ability { slot, .. }
            if self.has_attack_windup(entity, slot));
        if went.went() && !lets_out && !manual_orb {
            match what {
                PendingCast::Ability { slot, .. } => match self.ability_in(entity, slot) {
                    AbilityId::MELD => {}
                    AbilityId::PSIONIC_PROJECTION => self.reveal_cast_invisibility(entity, false),
                    AbilityId::STRAFE | AbilityId::DEATH_PACT => self.reveal(entity, true),
                    _ => self.reveal(entity, false),
                },
                PendingCast::Item { .. } => {
                    self.break_silent_as_the_grave(entity);
                    self.on_item_used_weaver(entity);
                    self.reveal(entity, false);
                }
            }
            self.note_invis_broken(entity);
        }
        went
    }

    /// Uses an item now, outside the order flow: it goes off at once, and one
    /// that runs on takes the body over.
    pub fn use_item(
        &mut self,
        entity: Entity,
        slot: usize,
        target: dotaoss_proto::Target,
        events: &mut Vec<Event>,
    ) -> bool {
        self.mark_changed();
        let duration = self.item_def_in(entity, slot).map_or(0, |def| {
            if let dotaoss_core::UseSpec::Teleport(scroll) = def.effect {
                self.teleport_channel_ticks(entity, target, scroll, def.duration)
            } else {
                def.duration
            }
        });
        let prev_channel = match self.action.get(entity).map(|action| action.state) {
            Some(ActionState::CastAbility {
                slot,
                target,
                phase: ActionPhase::During { .. },
            }) => Some(PendingCast::Ability { slot, target }),
            Some(ActionState::UseItem {
                slot: prev_slot,
                target,
                phase: ActionPhase::During { .. },
            }) if usize::from(prev_slot.index()) != slot => Some(PendingCast::Item {
                slot: prev_slot,
                target,
            }),
            _ => None,
        };
        let went = self.begin_item_and_follow_up(entity, slot, target);
        if went
            && duration > 0
            && let Some(slot) = u8::try_from(slot).ok().and_then(ItemSlot::new)
        {
            if let Some(prev) = prev_channel {
                self.finish_channel(entity, prev, ChannelEnd::Interrupted);
            }
            let what = PendingCast::Item { slot, target };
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

    /// Resolves the item definition of an active/pending item cast, preserving Town Portal Scroll
    /// identity while its channel lives although its slot was emptied (`C34`/`PATH-22`).
    fn active_item_def(
        &self,
        entity: Entity,
        slot: usize,
    ) -> Option<&'static dotaoss_core::ItemDef> {
        self.item_def_in(entity, slot).or_else(|| {
            self.teleport_of(entity)
                .filter(|tp| tp.live)
                .and_then(|_| dotaoss_core::item_def(dotaoss_proto::ItemId::TOWN_PORTAL_SCROLL))
        })
    }

    /// The item an entity is using, in its cast point, its channel or its backswing, and the slot
    /// it uses it from.
    pub fn item_in_use(&self, entity: Entity) -> Option<(usize, &'static dotaoss_core::ItemDef)> {
        let ActionState::UseItem { slot, .. } = self.action.get(entity)?.state else {
            return None;
        };
        let at = usize::from(slot.index());
        Some((at, self.active_item_def(entity, at)?))
    }

    /// Keeps the use of `used` from slot `at` on that item after what `from` and `to` hold changed
    /// places, or `from` alone changed when they are the same: a use is of the item, not of the
    /// slot it was begun from, and a Meteor Hammer put in the backpack still brings its meteor
    /// down. A use whose item has left the bag breaks off.
    pub fn follow_used_item(
        &mut self,
        entity: Entity,
        (at, used): (usize, &'static dotaoss_core::ItemDef),
        from: usize,
        to: usize,
    ) {
        let moved_to = match at {
            _ if at == from => to,
            _ if at == to => from,
            _ => return,
        };
        let holds = |slot| {
            self.active_item_def(entity, slot)
                .is_some_and(|def| def.id == used.id)
        };
        // Of two stacks of one item the use stays with the one in its slot: they may have merged.
        if used.stack_limit > 0 && holds(at) {
            return;
        }
        let now_in = holds(moved_to)
            .then(|| ItemSlot::new(u8::try_from(moved_to).ok()?))
            .flatten();
        let Some(action) = self.action.get_mut(entity) else {
            return;
        };
        let ActionState::UseItem { slot, phase, .. } = &mut action.state else {
            return;
        };
        if let Some(now_in) = now_in {
            *slot = now_in;
            return;
        }
        let channelled = matches!(phase, ActionPhase::During { .. });
        action.state = ActionState::Ready;
        if channelled {
            self.use_breaks_off(entity, at, used);
        }
    }

    fn ability_nominal_backswing(id: AbilityId, def: &dotaoss_core::AbilityDef) -> u32 {
        if id == AbilityId::ASTRAL_STEP && def.backswing == 0 {
            400
        } else {
            def.backswing
        }
    }

    /// True effective playback rate (`rate_bp`) for an active cast point or cast backswing,
    /// incorporating talent, Scepter, stolen-spell, controlled-neutral, and carried-item cast
    /// point overrides relative to the ability/item's nominal definition duration.
    pub(crate) fn cast_activity_rate_bp(&self, entity: Entity) -> Option<u32> {
        let state = self.action.get(entity)?.state;
        let (what, phase) = match state {
            ActionState::CastAbility {
                slot,
                target,
                phase,
            } => (PendingCast::Ability { slot, target }, phase),
            ActionState::UseItem {
                slot,
                target,
                phase,
            } => (PendingCast::Item { slot, target }, phase),
            ActionState::Ready | ActionState::Attack { .. } => return None,
        };
        let timing = self.timing_of(entity, what)?;
        match phase {
            ActionPhase::Before { .. } => {
                let nominal = match what {
                    PendingCast::Ability { slot, .. } => {
                        let def = ability_def(self.ability_in(entity, slot))?;
                        if def.behavior.has(dotaoss_core::Behavior::ATTACK) {
                            return None;
                        }
                        def.point
                    }
                    PendingCast::Item { slot, .. } => {
                        self.active_item_def(entity, usize::from(slot.index()))?
                            .point
                    }
                };
                (nominal > 0 && timing.point > 0)
                    .then(|| dotaoss_core::cast_rate_bp(nominal, timing.point))
            }
            ActionPhase::After { .. } => {
                let nominal = match what {
                    PendingCast::Ability { slot, .. } => {
                        let id = self.ability_in(entity, slot);
                        Self::ability_nominal_backswing(id, ability_def(id)?)
                    }
                    PendingCast::Item { slot, .. } => {
                        self.active_item_def(entity, usize::from(slot.index()))?
                            .backswing
                    }
                };
                (nominal > 0 && timing.backswing > 0)
                    .then(|| dotaoss_core::cast_rate_bp(nominal, timing.backswing))
            }
            ActionPhase::During { .. } => None,
        }
    }

    /// Total duration in ticks of the active channel held by `entity`, together with the target
    /// entity when that duration depends on the target's status resistance.
    pub fn channel_total_info(&self, entity: Entity) -> Option<(u32, Option<Entity>)> {
        let what = match self.action.get(entity)?.state {
            ActionState::CastAbility {
                target,
                slot,
                phase: ActionPhase::During { .. },
            } => PendingCast::Ability { slot, target },
            ActionState::UseItem {
                target,
                slot,
                phase: ActionPhase::During { .. },
            } => PendingCast::Item { slot, target },
            _ => return None,
        };
        // How long a teleport takes tells where it goes and who went there before: only those who
        // are told of its destination learn it, from `TeleportView::ticks_total`.
        if self
            .teleport_of(entity)
            .is_some_and(|teleport| teleport.live)
        {
            return None;
        }
        let duration = self.timing_of(entity, what)?.duration;
        if duration == 0 {
            return None;
        }
        let resisted_by = match what {
            PendingCast::Ability { slot, target } => {
                let id = self.ability_in(entity, slot);
                ability_def(id)
                    .is_some_and(|def| def.resisted_channel)
                    .then(|| self.unit_aimed_at(target))
                    .flatten()
            }
            PendingCast::Item { .. } => None,
        };
        Some((duration, resisted_by))
    }

    /// How long a cast holds the body. Absent when the slot holds nothing.
    fn timing_of(&self, entity: Entity, what: PendingCast) -> Option<Timing> {
        if self.is_tidebringer_cast(entity, what)
            || matches!(
                what,
                PendingCast::Ability { slot, .. }
                    if Self::undying_uses_attack_point_cast(self.ability_in(entity, slot))
            )
        {
            return Some(Timing {
                point: self.stats.get(entity)?.attack_point,
                backswing: 0,
                duration: 0,
            });
        }
        let (point, backswing, duration) = match what {
            PendingCast::Ability { slot, target } => {
                let id = self.ability_in(entity, slot);
                let def = ability_def(id)?;
                let level = self
                    .abilities
                    .get(entity)
                    .and_then(|book| book.slot(usize::from(slot.0)))
                    .map_or(0, |held| held.level);
                let base = self
                    .fiends_gate_channel_ticks(entity, id, target)
                    .or_else(|| self.tricks_channel_ticks(entity, id, target))
                    .unwrap_or_else(|| self.ability_duration(entity, id, level));
                let duration = if id == dotaoss_proto::AbilityId::KEEN_TELEPORT {
                    self.keen_channel_ticks(entity, base)
                } else if def.resisted_channel {
                    self.channel_duration(entity, target, def, base)
                } else {
                    base
                };
                let backswing = Self::ability_nominal_backswing(id, def);
                let point = if self.is_enchant_totem_scepter_leap(entity, id, target) {
                    0
                } else {
                    self.base_ability_cast_point(entity, id, def.point)
                };
                (point, backswing, duration)
            }
            PendingCast::Item { slot, target } => {
                let def = self.active_item_def(entity, usize::from(slot.index()))?;
                let duration = if let dotaoss_core::UseSpec::Teleport(scroll) = def.effect {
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
        })
    }

    pub fn ability_channel_duration(
        &self,
        entity: Entity,
        ability: crate::game::AbilityState,
        target: dotaoss_proto::Target,
    ) -> u32 {
        let base = self
            .tricks_channel_ticks(entity, ability.id, target)
            .unwrap_or_else(|| self.ability_duration(entity, ability.id, ability.level));
        if let Some(def) = ability_def(ability.id)
            && def.resisted_channel
        {
            self.channel_duration(entity, target, def, base)
        } else {
            base
        }
    }

    fn channel_duration(
        &self,
        caster: Entity,
        target: dotaoss_proto::Target,
        def: &dotaoss_core::AbilityDef,
        base: u32,
    ) -> u32 {
        let Some(on) = self.unit_aimed_at(target) else {
            return 0;
        };
        // Swallowing an allied hero with Aghanim's Shard does not channel Pudge.
        if def.id == dotaoss_proto::AbilityId::DISMEMBER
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
                .filter_map(|m| m.ticks_total.get())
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
    pub fn base_ability_cast_point(
        &self,
        entity: Entity,
        ability: dotaoss_proto::AbilityId,
        ordinary: u32,
    ) -> u32 {
        if let Some(book) = self.abilities.get(entity)
            && book.explicit_hud().is_some()
            && let Some(index) = book.slots.iter().position(|held| held.id == ability)
            && let crate::game::SlotProvenance::Stolen { cast_point_ms, .. } =
                book.provenance(index)
        {
            return u32::from(cast_point_ms);
        }
        if ability == dotaoss_proto::AbilityId::ARCANE_ORB {
            return self.stats.get(entity).map_or(ordinary, |s| s.attack_point);
        }
        if ability == dotaoss_proto::AbilityId::ASSASSINATE && self.has_scepter(entity) {
            return rules::ASSASSINATE_SCEPTER_CAST_POINT_MS;
        }
        if ability == dotaoss_proto::AbilityId::POOF {
            return self.poof_cast_point(entity);
        }
        if ability == dotaoss_proto::AbilityId::FIREBLAST {
            let bonus_cs = self.lv_int(entity, &FIREBLAST_V.bonus_cast_speed, 0);
            if bonus_cs > 0 {
                return ordinary * 100 / (100 + bonus_cs as u32);
            }
        }
        if self.owner.contains(entity) {
            dotaoss_core::controlled_neutral_cast_point(ability)
                .map_or(ordinary, |ticks| ticks * 1000 / rules::TICKS_PER_SECOND)
        } else {
            ordinary
        }
    }

    /// Milliseconds a cast point lasts for an entity: its own length, or
    /// [`rules::TALENT_FEAST_CAST_POINT_PCT`] of it while a feast runs on one
    /// that has learned the level-25 talent, taken at its cast speed. Read
    /// every tick of the point, so a feast ending inside it lengthens what is
    /// left.
    pub fn cast_point_of(&self, entity: Entity, point: u32) -> u32 {
        let feasting = self.modifiers.get(entity).is_some_and(|on_it| {
            on_it
                .active()
                .any(|held| matches!(held.kind, ModifierKind::Feasting { .. }))
        });
        let feast_red = if feasting && self.has_talent(entity, Talent::FeastCastSpeed) {
            (100 - rules::TALENT_FEAST_CAST_POINT_PCT) as i32
        } else {
            0
        };
        self.cast_sped_with(entity, point, feast_red)
    }

    /// Milliseconds of a cast's point or backswing after cast-time reduction: linear sources
    /// (`cast_time_reduction_pct`, e.g. Manic `20%` and SF L25 Feast `30%`) compose additively
    /// with rate-based `cast_speed_pct` (Yasha and Kaya `+25%` → `20%` reduction = `0.80x`).
    fn cast_sped(&self, entity: Entity, ms: u32) -> u32 {
        self.cast_sped_with(entity, ms, 0)
    }

    fn cast_sped_with(&self, entity: Entity, ms: u32, extra_linear_red_pct: i32) -> u32 {
        let (speed_pct, linear_pct) = self.stats.get(entity).map_or((0, 0), |stats| {
            (stats.cast_speed_pct, stats.cast_time_reduction_pct)
        });
        dotaoss_core::cast_point_ms_with_reduction(ms, speed_pct, linear_pct + extra_linear_red_pct)
    }

    /// Whether what runs on still has something to do.
    fn call_during(&mut self, entity: Entity, what: PendingCast) -> bool {
        match what {
            PendingCast::Ability { slot, target } => {
                let id = self.ability_in(entity, slot);
                if let Some(ability) = dotaoss_core::NeutralAbility::of(id) {
                    return self.native_channel_holds(entity, ability, target);
                }
                let Some(hooks) = ability_hooks(id) else {
                    return false;
                };
                (hooks.on_during)(self, entity, target)
            }
            PendingCast::Item { slot, .. } => {
                let at = usize::from(slot.index());
                let Some(def) = self.active_item_def(entity, at) else {
                    return false;
                };
                self.use_goes_on(entity, def)
            }
        }
    }

    /// Settles an active channel once, from the tick when its ending is published.
    fn finish_channel(&mut self, entity: Entity, what: PendingCast, end: ChannelEnd) {
        match what {
            PendingCast::Ability { slot, target } => {
                let id = self.ability_in(entity, slot);
                if let Some(ability) = dotaoss_core::NeutralAbility::of(id) {
                    let ended_at = self.tick + u32::from(!self.building_tick_view);
                    self.finish_native_channel(entity, ability, target, end, ended_at);
                } else if let Some(hooks) = ability_hooks(id) {
                    match end {
                        ChannelEnd::Interrupted => (hooks.on_cancel)(self, entity, target),
                        ChannelEnd::Completed => (hooks.on_complete)(self, entity, target),
                    }
                }
            }
            PendingCast::Item { slot, .. } => {
                let at = usize::from(slot.index());
                match (self.active_item_def(entity, at), end) {
                    (Some(def), ChannelEnd::Interrupted) => self.use_breaks_off(entity, at, def),
                    (Some(def), ChannelEnd::Completed) => self.use_completes(entity, at, def),
                    // The item is gone from the bag, and its meteor with it.
                    (None, _) => self.break_meteor(entity),
                }
            }
        }
    }

    /// Checks that `attacker` is off attack cooldown and starts a full attack cycle cooldown.
    pub fn consume_orb_attack_cooldown(&mut self, attacker: Entity, stats: &Stats) -> bool {
        if let Some(action) = self.action.get_mut(attacker) {
            if action.attack_cooldown > 0 {
                return false;
            }
            action.attack_cooldown = beats(stats.attack_time);
        }
        true
    }

    /// Full attack cycle length in beats for `unit` (used by manual orb attack modifiers).
    pub fn attack_cycle_beats(&self, unit: Entity) -> u32 {
        self.stats.get(unit).map_or(0, |s| beats(s.attack_time))
    }

    /// Releases an orb attack after its windup, or as part of a forced attack.
    pub fn launch_orb_attack(&mut self, attacker: Entity, on: Entity, effect: HitEffect) {
        let Some(stats) = self.stats.get(attacker).copied() else {
            return;
        };
        if !self.acts_without_turning(attacker)
            && let Some(at) = self.pos(on)
            && let Some(t) = self.transform.get_mut(attacker)
        {
            t.facing = facing_towards(t.pos, at);
        }
        let stats = self.attack_launch_stats(attacker, on, &stats);
        let windup = self.take_attack_windup(attacker, on);
        self.strike_from_windup(attacker, on, &stats, Some(effect), None, windup);
    }

    /// Sets `action.attack_cooldown` to the unit's full attack period after a manual orb cast.
    pub fn set_orb_attack_cooldown(&mut self, attacker: Entity) {
        if let Some(stats) = self.stats.get(attacker).copied()
            && let Some(action) = self.action.get_mut(attacker)
        {
            action.attack_cooldown = beats(stats.attack_time);
        }
    }

    /// Leaves what a swing that came due turns into.
    pub fn strike(&mut self, attacker: Entity, on: Entity, stats: &Stats) {
        let stats = self.attack_launch_stats(attacker, on, stats);
        self.strike_with_effect(attacker, on, &stats, None, None);
    }

    fn attack_launch_stats(&mut self, attacker: Entity, target: Entity, stats: &Stats) -> Stats {
        if self.has_effect(attacker, dotaoss_proto::EffectId::SILENT_AS_THE_GRAVE)
            && self.open_to_attack_from(attacker, target)
            && self.break_silent_as_the_grave(attacker)
        {
            self.stats.get(attacker).copied().unwrap_or(*stats)
        } else {
            *stats
        }
    }

    pub fn strike_with_effect(
        &mut self,
        attacker: Entity,
        on: Entity,
        stats: &Stats,
        forced_effect: Option<HitEffect>,
        forced_tidebringer: Option<crate::game::TidebringerStrike>,
    ) {
        self.strike_from_windup(attacker, on, stats, forced_effect, forced_tidebringer, None);
    }

    /// Lets an attack go with what it took from the start of its windup, if it had one.
    fn strike_from_windup(
        &mut self,
        attacker: Entity,
        on: Entity,
        stats: &Stats,
        forced_effect: Option<HitEffect>,
        forced_tidebringer: Option<crate::game::TidebringerStrike>,
        windup: Option<super::AttackWindup>,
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
        if self.rune.contains(on) {
            let _ = self.consume_invis_on_attack(attacker);
            self.break_guise_on_attack(attacker);
            self.reveal_from_attack(attacker, on);
            self.note_invis_broken(attacker);
            self.events.push(Event::AttackLaunched {
                attacker: wire_id(attacker),
                target: wire_id(on),
                visible_to: self.who_may_name(Some(attacker)),
                target_told_to: self.who_may_name(Some(on)),
            });
            if let Some(speed) = stats.projectile_speed {
                let striker = self.striker_of(attacker, on, true);
                let swing = Swing {
                    striker,
                    inflictor: None,
                    damage: Damage::whole(1),
                    category: Category::Plain,
                    crit_item: None,
                    accurate: true,
                    pierced: Vec::new(),
                    physical_share: AttackShare::NOMINAL,
                    magical_share: AttackShare::NOMINAL,
                    pierce_share: AttackShare::NOMINAL,
                    effect: HitEffect::None,
                    vendetta: None,
                    laid: Laid::NONE,
                    proc: None,
                    riders: Riders::NONE,
                    echo_slow_item: None,
                    no_lifesteal: true,
                    chaos_strike: false,
                    tidebringer: None,
                };
                self.throw_raw_projectile(attacker, on, swing, speed);
            } else {
                self.destroy_rune_by_attack(attacker, on);
            }
            return;
        }

        self.expose(attacker, on);
        let meld_effect = self.consume_meld_on_attack(attacker);
        let invis_strike = self.consume_invis_on_attack(attacker);
        let vendetta_strike = self.consume_vendetta_on_attack(attacker);
        let shadow_realm = self.take_shadow_realm_damage(attacker);
        self.break_guise_on_attack(attacker);
        self.reveal_from_attack(attacker, on);
        self.note_invis_broken(attacker);
        self.on_attack_launched_weaver(attacker, on);
        self.consume_pike_attack(attacker, on);
        self.events.push(Event::AttackLaunched {
            attacker: wire_id(attacker),
            target: wire_id(on),
            visible_to: self.who_may_name(Some(attacker)),
            target_told_to: self.who_may_name(Some(on)),
        });
        let potency = self.backstab_potency(attacker, on, self.item_potency(attacker));
        let backstab_true_strike = invis_strike.is_some_and(|(_, break_ticks, _)| break_ticks > 0);
        let (backstab_bonus, backstab_break) = self.item_backstab(on, invis_strike, potency);
        let setup = SwingSetup {
            forced_effect,
            meld_effect,
            forced_tidebringer,
            vendetta: vendetta_strike,
            shadow_realm,
            windup,
            potency,
            backstab_bonus,
            backstab_true_strike,
        };
        let damage = self.roll_swing_damage(attacker, on, stats);
        let mut main = self.prepare_main_swing(attacker, on, stats, damage, &setup);
        main.swing.riders.petrify_at_windup = windup.and_then(|windup| windup.petrify);
        main.swing.riders.backstab_break = backstab_break;
        self.release_main_swing(attacker, on, stats, main);
    }

    fn roll_swing_damage(&mut self, attacker: Entity, on: Entity, stats: &Stats) -> i32 {
        // What is carried against creeps is worth nothing against anything else (or allied denies).
        let forest_pct = self.spirit_of_the_forest_pct(attacker, on);
        let damage = stats.damage
            + stats.base_attack_damage * forest_pct / 100
            + self.roll_damage(
                stats.damage_spread + stats.base_attack_spread * forest_pct / 100,
                stats.roll_count,
            )
            + self.creep_bonus_damage(attacker, on, stats)
            + self.bonus_attack_damage_against(attacker, on)
            + self.keen_scope_bonus(attacker, on)
            + self.feast_bonus_damage(attacker, on);
        if stats.projectile_speed.is_some() {
            self.trigger_double_trouble(attacker, on);
        }
        damage + self.boomstick_bonus_damage(attacker, on, damage)
    }

    fn prepare_main_swing(
        &mut self,
        attacker: Entity,
        on: Entity,
        stats: &Stats,
        mut damage: i32,
        setup: &SwingSetup,
    ) -> MainSwing {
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
        let mut walrus_effect: Option<HitEffect> = None;
        let mut walrus_crit = 0;
        if setup.forced_effect.is_none()
            && shredder_effect.is_none()
            && let Some((wp_bonus, wp_crit, wp_air)) = self.maybe_trigger_walrus_punch(attacker, on)
        {
            damage += wp_bonus;
            walrus_crit = wp_crit;
            walrus_effect = Some(HitEffect::WalrusPunch { air_ticks: wp_air });
        }
        let mut boost = self.boost_of_forced(attacker, on, stats, walrus_crit, setup.windup);
        if walrus_effect.is_some() {
            boost.accurate = true;
        }
        let riders = self.attack_riders(
            attacker,
            on,
            (damage, class_pct),
            &boost,
            setup.shadow_realm,
        );
        let (swing, damage, effect) = self.make_main_swing(
            attacker,
            on,
            stats,
            damage,
            (class_pct, boost, riders),
            (setup, shredder_effect, walrus_effect),
        );
        if let HitEffect::SearingArrows {
            bonus_damage,
            multishot: true,
        } = effect
        {
            self.searing_multishot(attacker, on, bonus_damage);
        }
        MainSwing {
            swing,
            damage,
            effect,
            shredder_extra,
            split: boost.split,
            accurate: boost.accurate,
        }
    }

    fn make_main_swing(
        &mut self,
        attacker: Entity,
        on: Entity,
        stats: &Stats,
        mut damage: i32,
        (class_pct, boost, mut riders): (i32, super::strike::Boost, Riders),
        (setup, shredder_effect, walrus_effect): (
            &SwingSetup,
            Option<HitEffect>,
            Option<HitEffect>,
        ),
    ) -> (Swing, i32, HitEffect) {
        let split_base = boost.split.map_or(0, |shot| shot.base_damage);
        let striker = self.striker_of(attacker, on, stats.projectile_speed.is_some());
        let effect = self.select_attack_effect(
            attacker,
            on,
            &mut damage,
            (setup, shredder_effect, walrus_effect),
            boost.ignore_base_armor,
        );
        let potency = self.quiver_potency(attacker, effect, setup.potency);
        riders.serrated_shiv = self.roll_serrated_shiv(attacker, on, potency);
        let mut laid = self.laid_by(attacker, on, potency);
        let laid_true_strike = super::item_runtime::laid_has_true_strike(&laid);
        let tidebringer = setup
            .forced_tidebringer
            .or_else(|| self.prepare_tidebringer(attacker, on, false))
            .map(|tide| tide.scaled(damage + split_base, boost.crit_pct, class_pct));
        // Fury Swipes rides post-crit (does not crit, still cleaves & lifesteals);
        // Shadow Blade / Silver Edge backstab also does not multiply with crit.
        let post_crit_cleavable = self.fury_swipes_bonus_damage(attacker, on);
        let raw_damage = (damage + split_base) * boost.crit_pct / 100
            + boost.marksmanship_bonus
            + post_crit_cleavable
            + setup.backstab_bonus;
        let (classed_damage, damage_effect) =
            self.class_attack_damage(on, raw_damage, class_pct, effect, &mut laid);
        let proc_pct = if self.structure(on) { 100 } else { class_pct };
        let totem_inflictor = self.modifiers.get(attacker).and_then(|mods| {
            mods.active().find_map(|held| {
                matches!(held.kind, ModifierKind::EnchantTotem { .. })
                    .then_some(held.inflictor)
                    .flatten()
            })
        });
        let swing = Swing {
            proc: boost.proc.map(|proc| crate::game::AttackProc {
                bonus_damage: proc.bonus_damage * proc_pct / 100,
                ..proc
            }),
            striker,
            inflictor: totem_inflictor,
            damage: classed_damage.into(),
            category: if boost.critical {
                Category::Critical
            } else {
                Category::Plain
            },
            crit_item: boost.crit_item,
            // A swing that lets loose chain lightning goes through evasion ("Lightning proc
            // pierces evasion").
            accurate: boost.accurate
                || boost.chain.is_some()
                || laid_true_strike
                || riders.serrated_shiv
                || setup.backstab_true_strike
                || self.normal_punch_ready(attacker, on)
                || setup.vendetta.is_some(),
            pierced: self.roll_pierces(attacker, on, stats, potency),
            physical_share: AttackShare(stats.damage_amp_bp(DamageKind::Physical)),
            magical_share: AttackShare(stats.damage_amp_bp(DamageKind::Magical)),
            pierce_share: AttackShare(stats.unamplified_spell_damage_amp_bp(DamageKind::Magical)),
            effect: damage_effect,
            laid,
            riders,
            echo_slow_item: None,
            no_lifesteal: false,
            chaos_strike: boost.chaos_strike,
            vendetta: setup.vendetta,
            tidebringer,
        };
        (swing, damage, effect)
    }

    fn select_attack_effect(
        &mut self,
        attacker: Entity,
        on: Entity,
        damage: &mut i32,
        (setup, shredder, walrus): (&SwingSetup, Option<HitEffect>, Option<HitEffect>),
        ignore_base_armor: bool,
    ) -> HitEffect {
        let mut effect = setup
            .forced_effect
            .or(setup.meld_effect)
            .or(shredder)
            .or(walrus)
            .unwrap_or_else(|| self.attack_effect(attacker, on));
        if ignore_base_armor {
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
            *damage += bonus_damage;
            self.coordinate_skeleton_archers(attacker, on);
        }
        effect
    }

    fn release_main_swing(
        &mut self,
        attacker: Entity,
        on: Entity,
        stats: &Stats,
        mut main: MainSwing,
    ) {
        let MainSwing {
            swing,
            damage,
            shredder_extra,
            ..
        } = &main;
        let damage = *damage;
        let shredder_extra = *shredder_extra;
        // The Break of a backstab is for whom it was aimed at.
        let mut extra_swing = swing.clone();
        extra_swing.riders.backstab_break = None;
        main.swing.echo_slow_item = self.trigger_echo_strike(attacker, on);
        match stats.projectile_speed {
            None => {
                self.strike_home(attacker, on, main.swing);
                self.fire_lil_shredder_extra_targets(
                    attacker,
                    on,
                    shredder_extra,
                    extra_swing,
                    None,
                );
                self.maybe_trigger_gunslinger(attacker, on);
                self.trigger_flak_cannon(attacker, on, damage, stats);
                self.trigger_medusa_split_shot(attacker, on, *stats, None);
            }
            Some(speed) => {
                self.throw_at(attacker, on, main.swing.clone(), speed);
                main.swing.echo_slow_item = None;
                self.fire_lil_shredder_extra_targets(
                    attacker,
                    on,
                    shredder_extra,
                    extra_swing,
                    Some(speed),
                );
                self.maybe_trigger_gunslinger(attacker, on);
                self.trigger_flak_cannon(attacker, on, damage, stats);
                self.trigger_medusa_split_shot(attacker, on, *stats, Some(speed));
                self.fire_extra_swings(attacker, on, stats, main, speed);
            }
        }
    }

    fn fire_extra_swings(
        &mut self,
        attacker: Entity,
        on: Entity,
        stats: &Stats,
        main: MainSwing,
        speed: Fixed,
    ) {
        let MainSwing {
            swing,
            damage,
            effect,
            ..
        } = &main;
        let damage = *damage;
        let effect = *effect;
        for extra in self.multishot_targets(attacker, on, stats) {
            let share = self.class_pct_on(attacker, extra);
            let mut laid = swing.laid;
            laid.structure_class_pct = self.structure(extra).then_some(share);
            let shot = Swing {
                laid,
                proc: None,
                damage: Damage::whole(if laid.structure_class_pct.is_some() {
                    damage
                } else {
                    damage * share / 100
                }),
                category: Category::Plain,
                crit_item: None,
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
        self.fire_split_swings(attacker, on, stats, &main, speed);
    }

    fn fire_split_swings(
        &mut self,
        attacker: Entity,
        on: Entity,
        stats: &Stats,
        main: &MainSwing,
        speed: Fixed,
    ) {
        let MainSwing {
            swing,
            damage,
            split,
            accurate,
            ..
        } = main;
        // An item split shot carries its own on-hit debuff if it has one.
        if let Some(split) = split {
            for extra in self.split_targets(attacker, on, stats, *split) {
                let share = self.class_pct_of(attacker, extra);
                let mut laid = Laid::new(swing.laid.potency);
                if let Inflictor::Item(item) = split.inflictor
                    && item_def(item).is_some_and(|def| def.on_attack.is_some())
                {
                    laid.add(item);
                }
                laid.structure_class_pct = self.structure(extra).then_some(share);
                let raw = split.base_damage + *damage * split.pct / 100;
                let shot = Swing {
                    striker: swing.striker,
                    inflictor: Some(split.inflictor),
                    damage: Damage::whole(if laid.structure_class_pct.is_some() {
                        raw
                    } else {
                        raw * share / 100
                    }),
                    category: Category::Plain,
                    crit_item: None,
                    accurate: *accurate,
                    pierced: Vec::new(),
                    physical_share: swing.physical_share,
                    magical_share: swing.magical_share,
                    pierce_share: swing.pierce_share,
                    effect: HitEffect::None,
                    laid,
                    proc: None,
                    riders: Riders::NONE,
                    echo_slow_item: None,
                    no_lifesteal: false,
                    chaos_strike: false,
                    vendetta: None,
                    tidebringer: None,
                };
                self.throw_at(attacker, extra, shot, speed);
            }
        }
    }

    pub fn class_attack_damage(
        &self,
        target: Entity,
        damage: i32,
        class_pct: i32,
        effect: HitEffect,
        laid: &mut Laid,
    ) -> (i32, HitEffect) {
        if !self.structure(target) {
            return (damage * class_pct / 100, effect);
        }
        if effect == HitEffect::None {
            (damage, HitEffect::CreepBuildingAttack { class_pct })
        } else {
            laid.structure_class_pct = Some(class_pct);
            (damage, effect)
        }
    }

    /// The items whose passive an attacker's swing lays on what it strikes:
    /// every item of the inventory proper, none muted, that lays something,
    /// each once however many are carried. An illusion applies effects that allow it.
    ///
    /// An item with a cooldown lays its passive only while no stack of it
    /// waits, and the swing that does starts the wait of the stack it came
    /// from (Dota 7.38: "Poison Attack now has a 9s cooldown"; decided "upon
    /// reaching the attack point, not upon landing"), but for one that waits
    /// from the impact ([`dotaoss_core::laid_wait_from`]).
    pub fn striker_of(&self, attacker: Entity, on: Entity, ranged: bool) -> Striker {
        match self.kind.get(attacker) {
            // An illusion's attack counts as a creep's.
            Some(kind) if !self.wears_illusion(attacker) => {
                let kind = if self.is_real_hero(attacker)
                    || (self.kind.get(on) == Some(&UnitKind::Courier)
                        && matches!(
                            kind_def(*kind).attack_class,
                            dotaoss_core::AttackClass::Hero
                        )) {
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

    pub fn laid_by(&mut self, attacker: Entity, target: Entity, potency: ItemPotency) -> Laid {
        let holder = self.owner.get(attacker).copied();
        let Some(bag) = self.inventory.get(attacker) else {
            return Laid::NONE;
        };
        let illusion = self.wears_illusion(attacker);
        let mut laid = Laid::new(potency);
        let mut carried_buf = [(0usize, ItemId(0), 0u32); rules::INVENTORY_SLOTS];
        let mut carried_len = 0usize;
        for (at, held) in bag.slots.iter().take(rules::INVENTORY_SLOTS).enumerate() {
            if let Some(stack) = held
                && stack.mute == 0
                && !super::gear::item_muted_for_foreign_owner(holder, stack)
            {
                carried_buf[carried_len] = (at, stack.id, stack.cooldown);
                carried_len += 1;
            }
        }
        let carried = &carried_buf[..carried_len];
        let mut waits_buf = [(0usize, 0u32); rules::INVENTORY_SLOTS];
        let mut waits_len = 0usize;
        let foe = self.team.get(attacker) != self.team.get(target);
        let target_kind = self
            .kind
            .get(target)
            .copied()
            .map(|kind| self.project_unit_kind(target, kind));
        for &(at, id, _) in carried {
            let Some(def) = item_def(id) else {
                continue;
            };
            let Some(attack) = def.on_attack else {
                continue;
            };
            if attack.magic_resist_cut_pct > 0
                && attack.magic_resist_cut_effect.is_some()
                && (!illusion || attack.by_illusions || attack.magic_resist_cut_by_illusions)
                && attack.takes(foe, target_kind)
            {
                laid.mr_item = Some(id);
            }
            let has_cd = super::item_runtime::passive_attack_cooldown(def);
            if (illusion && !attack.by_illusions) || (has_cd && !attack.takes(foe, target_kind)) {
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
            if has_cd && dotaoss_core::laid_wait_from(id) == dotaoss_core::AttackMoment::Launch {
                waits_buf[waits_len] = (at, self.item_cooldown(attacker, id));
                waits_len += 1;
            }
        }
        for &(at, wait) in &waits_buf[..waits_len] {
            self.hold_back_stack(attacker, at, wait);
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

    /// Pays an autocast attack modifier's cost on the swing it rides: in health under Blood
    /// Magic, otherwise in mana, temporary mana first. Pays nothing and answers `false` when
    /// the unit cannot afford it.
    pub fn pay_attack_modifier_cost(&mut self, by: Entity, ability: AbilityId, level: u8) -> bool {
        let cost = self.ability_mana_cost(by, ability, level);
        if self.pay_blood_magic_cost(by, cost) {
            return true;
        }
        if self
            .mana
            .get(by)
            .is_none_or(|pool| pool.mana < Fixed::from_int(cost))
        {
            return false;
        }
        self.spend_mana(by, Fixed::from_int(cost));
        true
    }

    /// Whether an entity wears the fountain's Fountain Damage.
    pub fn wears_fountain_passive(&self, entity: Entity) -> bool {
        self.modifiers.get(entity).is_some_and(|on_it| {
            on_it
                .active()
                .any(|held| held.kind == ModifierKind::FountainPassive)
        })
    }

    /// A melee swing's blows, laid where the target stands: the swing
    /// itself, and the magical damage of each pierce riding with it.
    pub fn strike_home(&mut self, attacker: Entity, on: Entity, swing: Swing) {
        let mut riders = swing.riders;
        riders.echo_slow_item = swing.echo_slow_item;
        riders.retaliation = self.retaliation(attacker, on);
        let magical = self.attack_deals_magical(attacker, on);
        let share = swing.share(magical);
        self.hits.push_back(Hit {
            proc: swing.proc,
            attack: true,
            striker: Some(swing.striker),
            pierces: !swing.pierced.is_empty() || swing.accurate,
            effect: swing.effect,
            laid: swing.laid,
            riders,
            category: swing.category,
            no_lifesteal: swing.no_lifesteal,
            chaos_strike: swing.chaos_strike,
            vendetta: swing.vendetta,
            tidebringer: swing.tidebringer,
            proc_item: swing.crit_item,
            ..Hit::attack_bonus(
                Some(attacker),
                dotaoss_core::Credit::from_option(swing.inflictor, dotaoss_core::Credit::Attack),
                on,
                swing.damage,
                if magical {
                    DamageKind::Magical
                } else {
                    DamageKind::Physical
                },
                share.0,
            )
            .swung_at(share)
        });
        self.strike_home_pierces(attacker, on, swing.pierced, swing.pierce_share);
    }

    fn strike_home_pierces(
        &mut self,
        attacker: Entity,
        on: Entity,
        pierced: Vec<(i32, ItemId)>,
        share: AttackShare,
    ) {
        self.hits.extend(
            pierced
                .into_iter()
                .map(|(damage, item)| Hit::pierce(Some(attacker), on, damage, item, share.0)),
        );
    }

    /// A ranged swing's missile, thrown from where the attacker stands and
    /// seen by its side from the throw.
    pub fn throw_at(&mut self, attacker: Entity, on: Entity, swing: Swing, speed: Fixed) {
        let target = self.try_bulwark_redirect(attacker, on);
        let mut main = swing.clone();
        main.riders.echo_slow_item = swing.echo_slow_item;
        main.riders.retaliation = self.retaliation(attacker, target);
        self.throw_raw_projectile(attacker, target, main, speed);
        self.fire_serpent_ward_split_shots(attacker, target, swing, speed);
    }

    pub fn throw_raw_projectile(
        &mut self,
        attacker: Entity,
        on: Entity,
        swing: Swing,
        speed: Fixed,
    ) {
        self.throw_raw_projectile_from(attacker, on, swing, speed, None);
    }

    pub fn throw_raw_projectile_from(
        &mut self,
        attacker: Entity,
        on: Entity,
        swing: Swing,
        speed: Fixed,
        origin: Option<Vec2>,
    ) {
        // From an origin of its own it leaves even for an attacker that has fallen.
        let stand_in = origin.and_then(|_| self.transform.get(on));
        let Some(mut at) = self.transform.get(attacker).or(stand_in).copied() else {
            return;
        };
        if let Some(origin) = origin {
            at.step_to(origin);
        }
        let launch_tier = self.ground.tier(at.pos).saturating_add(u8::from(
            self.stats
                .get(attacker)
                .is_some_and(|stats| stats.glacier_high_ground),
        ));
        if origin.is_none()
            && let Some(target_pos) = self.pos(on)
            && at.pos != target_pos
        {
            let hand = self.hull.get(attacker).map_or(Fixed::ZERO, |h| h.bound);
            if hand > Fixed::ZERO {
                let from = at.pos;
                at.step_to(dotaoss_core::move_towards(from, target_pos, hand));
                at.facing = dotaoss_core::facing_towards(from, target_pos);
            }
        }
        let side = self.team.get(attacker).copied().unwrap_or(Team::Neutral);
        let model = self.missile_model(attacker);
        let missile = self.spawn();
        self.transform.insert(missile, at);
        self.set_team(missile, side);
        let attacker_is_lane_creep = self
            .kind
            .get(attacker)
            .is_some_and(|&kind| dotaoss_core::kind_def(kind).lane_creep);
        let can_miss_uphill = !self.rune.contains(on)
            && !self.kind.get(on).is_some_and(|&kind| {
                let defense = dotaoss_core::kind_def(kind);
                defense.surely_struck || (defense.structure && attacker_is_lane_creep)
            });
        let magical = self.attack_deals_magical(attacker, on);
        let orb_inflictor = swing.effect.orb_ability().map(Inflictor::Ability);
        self.projectile.insert(
            missile,
            Projectile {
                proc: swing.proc,
                speed,
                source: Some(attacker),
                inflictor: swing.inflictor,
                model,
                target: on,
                damage: swing.damage,
                kind: if magical {
                    DamageKind::Magical
                } else {
                    DamageKind::Physical
                },
                share: swing.share(magical),
                launch_tier,
                can_miss_uphill,
                pierces: !swing.pierced.is_empty() || swing.accurate,
                pierced: swing.pierced,
                pierce_share: swing.pierce_share,
                effect: swing.effect,
                striker: Some(swing.striker),
                laid: swing.laid,
                riders: swing.riders,
                category: swing.category,
                no_lifesteal: swing.no_lifesteal,
                chaos_strike: swing.chaos_strike,
                vendetta: swing.vendetta,
                tidebringer: swing.tidebringer,
                launch_wait: origin.is_none(),
                crit_item: swing.crit_item,
            },
        );
        self.tell_flight_launch(missile, attacker, Some(on), orb_inflictor, speed);
    }

    /// How a ranged swing's missile looks: Dota's `ProjectileModel` of the
    /// thrower's kind of unit, an illusion's its hero's. None for a unit that
    /// throws none.
    fn missile_model(&self, attacker: Entity) -> Option<ProjectileModel> {
        if self.is_thunderhide(attacker) {
            return Some(ProjectileModel::Neutral(
                dotaoss_core::NeutralKind::BigThunderLizard.id(),
            ));
        }
        let shows_as = self.shows_as(attacker);
        dotaoss_core::projectile_model(
            *self.kind.get(attacker)?,
            self.hero.get(shows_as).copied(),
            self.neutral.get(attacker).map(|neutral| neutral.id()),
        )
    }

    /// What a swing adds to its least damage: a whole number drawn evenly
    /// from `0..=spread` on the match's damage stream, drawn `rolls` times with the highest
    /// kept. A spread of zero draws nothing.
    pub fn roll_damage(&mut self, spread: i32, rolls: i32) -> i32 {
        if spread <= 0 {
            return 0;
        }
        let span = u32::try_from(spread + 1).expect("a damage spread fits a u32");
        (0..rolls.max(1))
            .map(|_| self.rng.global(Purpose::DamageRoll).below(span) as i32)
            .max()
            .unwrap_or(0)
    }

    /// The pierces that land on a swing at `on`, each with the magical damage it adds and the
    /// item that pierced: every pierce the attacker carries ([`carried_pierces`]) rolls on a
    /// pseudo-random sequence of its own. A structure is never pierced, and magical pierce damage
    /// is never scaled by the physical attack/armor class matrix (e.g. vs Siege creeps), while
    /// still proccing on allied creep denies per Dota 7.42a.
    pub fn roll_pierces(
        &mut self,
        attacker: Entity,
        on: Entity,
        stats: &Stats,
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
            let chance = self
                .apportion_item_proc_potency(attacker, potency)
                .for_value(pierce.chance_uses_potency)
                .odds(pierce.chance);
            self.bind_item_prd_slot(attacker, at);
            if self.roll_attack_prd(attacker, on, AttackPrd::Pierce(at), chance) {
                landed.push((damage, pierce.item));
            }
        }
        landed
    }

    /// The items an entity's passives work from, by inventory slot: the inventory proper, none
    /// muted.
    pub fn carried_slots(&self, entity: Entity) -> Vec<(usize, ItemId)> {
        let holder = self.owner.get(entity).copied();
        self.inventory.get(entity).map_or_else(Vec::new, |bag| {
            bag.slots
                .iter()
                .take(rules::INVENTORY_SLOTS)
                .enumerate()
                .filter_map(|(at, held)| {
                    held.filter(|stack| {
                        stack.mute == 0 && !super::gear::item_muted_for_foreign_owner(holder, stack)
                    })
                    .map(|stack| (at, stack.id))
                })
                .chain(
                    bag.neutral
                        .iter()
                        .map(|slot| (dotaoss_proto::NEUTRAL_SLOT, slot.artifact.id)),
                )
                .collect()
        })
    }

    /// The dashes that carry a hero along their own path without swings (Storm's Ball
    /// Lightning still allows mid-zip right-clicks in Dota 7.42a).
    fn dash_bars_swings(&self, entity: Entity) -> bool {
        self.is_sleight_of_fisting(entity)
            || self.is_life_breaking(entity)
            || self.is_fire_remnant_dashing(entity)
    }

    /// Whether a swing may begin: the target is standing, seen, in reach, and
    /// looked at by an attacker that turns and has done walking in on it.
    pub fn may_swing(&self, attacker: Entity, on: Entity, stats: &Stats) -> bool {
        if !self.worth_swinging_at(attacker, on, self.swing_range(attacker, on, stats))
            || self.still_closing_in(attacker, on)
        {
            return false;
        }
        // Fixed-facing classes have an effective turn rate of zero, even when their KV
        // carries a nonzero value (towers). They attack without changing their map angle.
        // Static Link also lets Razor attack his linked target while moving in any direction.
        if self.acts_without_turning(attacker)
            || stats.turn_rate == 0
            || self.static_link_target(attacker) == Some(on)
            || self.swings_while_turning(attacker)
        {
            return true;
        }
        self.faces(attacker, self.pos(on))
    }

    /// Whether an attacker winds its swing up while it is still coming round to its target.
    fn swings_while_turning(&self, attacker: Entity) -> bool {
        self.def.get(attacker).is_some_and(|def| {
            def.0
                .facing_class
                .is_some_and(dotaoss_core::swings_while_turning)
        })
    }

    /// Whether an attacker's swing runs at half pace until it faces its target.
    fn winds_up_slowly_off_target(&self, attacker: Entity) -> bool {
        self.def.get(attacker).is_some_and(|def| {
            def.0
                .facing_class
                .is_some_and(dotaoss_core::winds_up_slowly_off_target)
        })
    }

    /// What a swing that winds up at half pace while its swinger is off its target counts for the
    /// tick it begins in: Dota's counts that tick too, at the pace its facing then allows, and a
    /// tick's more of attack point makes up for the beat every other swing does not count
    /// (`swing_due`). Nothing for a swinger that does not wind up so.
    fn slow_windup_head_start(&self, attacker: Entity, target: Entity) -> u32 {
        if !self.winds_up_slowly_off_target(attacker) {
            return 0;
        }
        let Some(stats) = self.stats.get(attacker) else {
            return 0;
        };
        let gain = self.attack_gain_against(attacker, stats);
        if self.faces(attacker, self.pos(target)) {
            gain
        } else {
            gain / 2
        }
    }

    fn swing_range(&self, attacker: Entity, target: Entity, stats: &Stats) -> Fixed {
        let surely_struck = self
            .kind
            .get(target)
            .is_some_and(|kind| dotaoss_core::kind_def(*kind).surely_struck);
        let ward_bonus = if surely_struck && stats.projectile_speed.is_none() {
            rules::units(rules::WARD_MELEE_RANGE_BONUS)
        } else {
            Fixed::ZERO
        };
        stats.attack_range + self.enchant_bonus_attack_range(attacker, target) + ward_bonus
    }

    fn orb_swing_range(
        &self,
        attacker: Entity,
        target: Entity,
        stats: &Stats,
        orb: Option<crate::game::BookSlot>,
    ) -> Fixed {
        let reach = self.swing_range(attacker, target, stats);
        orb.map_or(reach, |slot| {
            reach.max(rules::units(self.pending_cast_range(
                attacker,
                PendingCast::Ability {
                    slot,
                    target: dotaoss_proto::Target::Unit(wire_id(target)),
                },
            )))
        })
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

    pub fn begin_attack_hooks(&mut self, attacker: Entity, target: Entity) {
        self.rouse_by_swing(attacker, target);
        self.on_attack_start_enchantress(attacker, target);
        self.on_attack_start_legion_commander(attacker, target);
    }

    /// Whether the target is standing, seen by the attacker's side, open to
    /// attacks and within `reach` edge to edge. A swing at one that turns
    /// ethereal is given up.
    fn worth_swinging_at(&self, attacker: Entity, on: Entity, reach: Fixed) -> bool {
        (self
            .health
            .get(on)
            .is_some_and(|health| health.hp > Fixed::ZERO)
            || self.rune.contains(on))
            && self.can_see_of(attacker, on)
            && self.attack_form_allows_target(attacker, on)
            && !self.is_untargetable(on)
            && self.open_to_attack_from(attacker, on)
            && !self.focus_fire_replaces_swing(attacker, on)
            && (self.within_reach(attacker, on, reach)
                || self.has_pike_unlimited_range(attacker, on))
    }

    /// Whether the attacker stands where the target may be attacked from
    /// ([`dotaoss_core::attackable_from`]): no swing begins, no cooldown is spent and nothing is
    /// rolled for an attacker who does not, so a click on Roshan from outside his pit walks the
    /// attacker to him and attacks nothing.
    pub fn open_to_attack_from(&self, attacker: Entity, on: Entity) -> bool {
        self.pos(attacker)
            .is_some_and(|at| self.attack_open_from_position(on, at))
    }

    pub fn attack_open_from_position(&self, on: Entity, at: Vec2) -> bool {
        self.kind
            .get(on)
            .is_none_or(|&kind| dotaoss_core::attackable_from(self.map, kind, at))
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

#[cfg(test)]
mod view_seam_tests {
    use dotaoss_core::cast_plan::Reach;
    use dotaoss_proto::{Fixed, HeroId, SlotId, Team, Vec2};

    use crate::game::{Stats, World};

    #[test]
    fn spell_cast_reach_uses_shared_core_formula_and_bonus_range() {
        let mut world = World::new(&crate::game::systems::kit_calls::STUB_KITS);
        let caster = world.spawn_hero(
            Team::Radiant,
            Vec2::from_ints(1000, 1000),
            SlotId::of::<0>(),
            HeroId::SVEN,
        );
        world.stats.insert(
            caster,
            Stats {
                cast_range_bonus: 225,
                ..crate::game::systems::stats::empty_for_test()
            },
        );
        let hull = Fixed::from_int(24);
        assert!(
            world
                .spell_cast_reach(caster, Reach::Global, hull)
                .is_none()
        );

        let bolt = world
            .spell_cast_reach(
                caster,
                Reach::Units {
                    base: 600,
                    takes_bonus: true,
                    buffer: 250,
                },
                hull,
            )
            .expect("finite cast reach");
        assert_eq!(bolt.begins, Fixed::from_int(849));
        assert_eq!(bolt.finishes, Fixed::from_int(1099));

        let unbonused = world
            .spell_cast_reach(
                caster,
                Reach::Units {
                    base: 600,
                    takes_bonus: false,
                    buffer: 250,
                },
                hull,
            )
            .expect("unbonused cast reach");
        assert_eq!(unbonused.begins, Fixed::from_int(624));
        assert_eq!(unbonused.finishes, Fixed::from_int(874));
    }
}
