//! Invoker (`npc_dota_hero_invoker`): Quas, Wex and Exort orbs, Invoke, and the ten invoked
//! spells. Every spell reads its numbers at the levels of the orbs its carrier holds, so a
//! drafted Invoke works on any body.

use core::num::NonZeroU8;

use dotaoss_core::heroes::invoker::{INVOKED_SPELLS, ORBS, data as d, invoked_spell, orb_of};
use dotaoss_core::{Dec, EffectStat, Laying, Lv, ModFlags, ModifierKind, StatDelta, rules};
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, RejectReason, UpgradeKind, Vec2};

use super::cast_helpers::{step_in_direction, unit_direction};
use crate::engine::Entity;
use crate::game::carriers::Carrier;
use crate::game::{
    AbilityBook, AbilityState, CastCx, CastResult, CooldownAdjust, Drift, HudSlots, InvokerState,
    MAX_ORB_RINGS, MAX_UPGRADE_CHOICES, OrbRing, SlotProvenance, UpgradeChoice, World, plain,
};

/// The HUD positions of the two invoked spells and of Invoke (Oracle B17: indices 3, 4 and 5).
const INVOKED_HUD: [usize; 2] = [3, 4];
const INVOKE_HUD: usize = 5;
/// HUD positions the carrier's other visible abilities fill, in book order.
const NATIVE_HUD: [usize; 5] = [0, 1, 2, 6, 7];

/// The levels Aghanim's Scepter adds to each orb, in [`ORBS`] order.
const ORB_SCEPTER_LEVELS: [&Lv; 3] = [
    &d::INVOKER_QUAS_V.scepter_bonus_levels,
    &d::INVOKER_WEX_V.scepter_bonus_levels,
    &d::INVOKER_EXORT_V.scepter_bonus_levels,
];
/// The orb modifiers, in [`ORBS`] order.
const ORB_EFFECTS: [Ef; 3] = [
    Ef::INVOKER_QUAS_INSTANCE,
    Ef::INVOKER_WEX_INSTANCE,
    Ef::INVOKER_EXORT_INSTANCE,
];

/// Gives a book holding Invoke its ten spells as invoked entries and the Invoker HUD: the
/// other visible abilities, two empty invoked slots, and Invoke at index 5.
pub(crate) fn lay_out_invoked_spells(book: &mut AbilityBook) {
    let Some(invoke) = book.slots.iter().position(|held| held.id == Ab::INVOKE) else {
        return;
    };
    book.remove_grants(|source| matches!(source, SlotProvenance::DynamicInvoked { .. }));
    book.slots.retain(|held| !INVOKED_SPELLS.contains(&held.id));
    let invoke = book
        .slots
        .iter()
        .position(|held| held.id == Ab::INVOKE)
        .unwrap_or(invoke);
    for (order, &id) in INVOKED_SPELLS.iter().enumerate() {
        let spell = AbilityState {
            id,
            level: 1,
            cooldown: 0,
            auto_cast: false,
        };
        let Ok(order) = u8::try_from(order) else {
            return;
        };
        book.push_entry(spell, SlotProvenance::DynamicInvoked { order });
    }
    let mut hud: HudSlots = [None; dotaoss_proto::game_limits::MAX_ABILITY_SLOTS];
    let natives = (0..book.slots.len()).filter(|&at| {
        at != invoke
            && book.provenance(at) == SlotProvenance::NativeFixed
            && shown_natively(book.slots[at].id)
    });
    for (position, at) in NATIVE_HUD.into_iter().zip(natives) {
        hud[position] = u8::try_from(at).ok();
    }
    hud[INVOKE_HUD] = u8::try_from(invoke).ok();
    let laid = book.set_hud_slots(hud);
    debug_assert!(laid, "the Invoker HUD names held entries once each");
}

fn shown_natively(id: Ab) -> bool {
    !dotaoss_core::ABILITIES[usize::from(id.0)].every_unit
        && dotaoss_core::ability_def(id).is_some_and(|def| !def.hidden)
}

impl World {
    /// An orb's level for its spells: what was learned, and Aghanim's Scepter's level on top (see
    /// [`Self::carried_level`]); for a body that learned none, the level its stolen invoked spells
    /// keep from their donor.
    pub(crate) fn orb_level(&self, unit: Entity, orb: Ab) -> u8 {
        let level = self.carried_level(unit, orb);
        let Some(at) = ORBS.iter().position(|&o| o == orb) else {
            return level;
        };
        if level == 0 {
            return self.stolen_orb_level(unit, at);
        }
        level
    }

    /// The levels the Scepter option `unit` chose adds to `orb` once it is learned: one on the orb
    /// of the option, none on the others and before a choice. They raise the level the orb shows
    /// and its maximum alike.
    pub(crate) fn orb_scepter_levels(&self, unit: Entity, orb: Ab) -> u8 {
        let Some(at) = ORBS.iter().position(|&o| o == orb) else {
            return 0;
        };
        let learned = self.abilities.get(unit).map_or(0, |book| {
            book.slots
                .iter()
                .find(|held| held.id == orb)
                .map_or(0, |held| held.level)
        });
        if learned == 0 {
            return 0;
        }
        let bonus = self.lv_talented(unit, ORB_SCEPTER_LEVELS[at], 0);
        u8::try_from(bonus.trunc().max(0)).unwrap_or(0)
    }

    /// The level of orb `at` the stolen invoked spells `unit` holds keep from their donors (the
    /// higher, for two stolen from two Invokers), or 0.
    fn stolen_orb_level(&self, unit: Entity, at: usize) -> u8 {
        let Some(book) = self.abilities.get(unit) else {
            return 0;
        };
        (0..book.slots.len())
            .filter_map(|entry| match book.provenance(entry) {
                SlotProvenance::Stolen {
                    companion_of: None,
                    donor_orbs,
                    ..
                } => Some(donor_orbs[at]),
                _ => None,
            })
            .max()
            .unwrap_or(0)
    }

    /// An invoked spell's value at the level of the orb its `levelkey` names.
    pub(crate) fn invoked_value(&self, unit: Entity, value: &Lv) -> Dec {
        let at = match orb_of(value.value.level_key) {
            Some(orb) => usize::from(self.orb_level(unit, orb).max(1) - 1),
            None => 0,
        };
        self.lv_talented(unit, value, at)
    }

    pub(super) fn invoked_int(&self, unit: Entity, value: &Lv) -> i32 {
        self.invoked_value(unit, value).trunc()
    }

    pub(super) fn invoked_ticks(&self, unit: Entity, value: &Lv) -> u32 {
        self.invoked_value(unit, value).secs().ticks()
    }

    pub(super) fn invoked_aoe(&self, unit: Entity, value: &Lv) -> i32 {
        let base = self.invoked_int(unit, value);
        if value.aoe() {
            self.resolve_radius(unit, crate::game::Radius::aoe(base))
                .to_int()
        } else {
            base
        }
    }

    /// [`World::invoked_aoe`] for an area query: a radius widened once already, or never.
    pub(super) fn invoked_radius(&self, unit: Entity, value: &Lv) -> crate::game::Radius {
        crate::game::Radius::Widened(self.invoked_aoe(unit, value))
    }

    /// Quas, Wex or Exort: conjures one orb, replacing the oldest of three.
    pub(crate) fn cast_orb(&mut self, caster: Entity, orb: u8) -> bool {
        if usize::from(orb) >= ORBS.len() || !self.alive(caster) {
            return false;
        }
        match self
            .invoker
            .rings
            .iter_mut()
            .find(|ring| ring.owner == caster)
        {
            Some(ring) => ring.push(orb),
            None => {
                if self.invoker.rings.len() >= MAX_ORB_RINGS {
                    self.invoker
                        .rings
                        .retain(|ring| self.entities.contains(ring.owner));
                }
                if self.invoker.rings.len() >= MAX_ORB_RINGS {
                    return false;
                }
                let mut ring = OrbRing {
                    owner: caster,
                    orbs: [None; crate::game::MAX_ORBS],
                };
                ring.push(orb);
                self.invoker.rings.push(ring);
            }
        }
        self.refresh_orb_modifiers(caster);
        true
    }

    pub(crate) fn cast_quas(&mut self, cast: CastCx) -> CastResult {
        let caster = cast.caster;
        plain(self.cast_orb(caster, 0))
    }

    pub(crate) fn cast_wex(&mut self, cast: CastCx) -> CastResult {
        let caster = cast.caster;
        plain(self.cast_orb(caster, 1))
    }

    pub(crate) fn cast_exort(&mut self, cast: CastCx) -> CastResult {
        let caster = cast.caster;
        plain(self.cast_orb(caster, 2))
    }

    /// After a point goes into an orb its passive attribute and instance values change.
    pub(crate) fn after_learning(&mut self, unit: Entity, learned: Ab) {
        if ORBS.contains(&learned) {
            self.refresh_orb_modifiers(unit);
        }
    }

    /// Re-lays the three orb modifiers from the active orbs and the orb levels.
    pub(crate) fn refresh_orb_modifiers(&mut self, unit: Entity) {
        let counts = self.invoker.ring(unit).map_or([0; 3], OrbRing::counts);
        for (at, &orb) in ORBS.iter().enumerate() {
            let effect = ORB_EFFECTS[at];
            self.remove_modifiers_where(unit, crate::game::RemovalReason::Replaced, |held| {
                held.kind.effect_id() == effect
            });
            let Some(delta) = self.wanted_orb_delta(unit, at, counts[at]) else {
                continue;
            };
            let kind = ModifierKind::stat_mod(effect, delta, ModFlags::NONE);
            self.apply_ability_mod(unit, kind, Some(unit), orb, None);
        }
        self.ensure_stats(unit);
    }

    /// Re-lays the orb modifiers of every orb carrier whose orb bonuses moved without an orb
    /// pressed or learned: a Scepter bought, sold or consumed, an upgrade option chosen, or a
    /// talent learned. An orb's bonuses are never a snapshot of what held when it was pressed.
    #[inline(never)]
    pub(crate) fn tick_orb_bonuses(&mut self) {
        for orb in ORBS {
            let carriers = self.snapshot_carrier(Carrier::Ability(orb), false);
            for &unit in carriers.iter() {
                if self.orb_bonuses_stale(unit) {
                    self.refresh_orb_modifiers(unit);
                }
            }
            self.recycle_entity_snapshot(carriers);
        }
    }

    fn orb_bonuses_stale(&self, unit: Entity) -> bool {
        let counts = self.invoker.ring(unit).map_or([0; 3], OrbRing::counts);
        (0..ORBS.len()).any(|at| {
            let laid = self.modifiers.get(unit).and_then(|on| {
                on.active().find_map(|held| match held.kind {
                    ModifierKind::StatMod { effect, .. } if effect == ORB_EFFECTS[at] => {
                        Some(self.modifiers.delta(held))
                    }
                    _ => None,
                })
            });
            laid != self.wanted_orb_delta(unit, at, counts[at])
        })
    }

    /// What orb `at` grants `unit` with `count` of it active, if `unit` learned it.
    fn wanted_orb_delta(&self, unit: Entity, at: usize, count: u8) -> Option<StatDelta> {
        (self.carried_level(unit, ORBS[at]) > 0).then(|| self.orb_delta(unit, at, count))
    }

    /// What `count` active orbs of kind `at` and the orb's current level grant: the attribute
    /// grows with every level, Aghanim's Scepter's included ("current and max level").
    fn orb_delta(&self, unit: Entity, at: usize, count: u8) -> StatDelta {
        let level = self.orb_level(unit, ORBS[at]);
        let index = usize::from(level.max(1) - 1);
        let values = self.caster_values(unit);
        let laying = Laying::new(index, &values).with_stacks(u16::from(count));
        Self::effect_stat(ORB_EFFECTS[at], &laying).delta
    }

    /// What `effect` does to stats, laid by `caster`'s invoked spell: each number at the level of
    /// the orb its `levelkey` names ([`World::invoked_value`]).
    pub(super) fn invoked_stat(&self, effect: Ef, caster: Entity) -> EffectStat {
        let values = |value: &Lv, _rank: usize| self.invoked_value(caster, value);
        Self::effect_stat(effect, &Laying::new(0, &values))
    }

    /// The numbered Aghanim's Scepter and Shard options `unit` chose; none for an upgrade it has
    /// not chosen from yet.
    pub(crate) fn upgrade_options(&self, unit: Entity) -> (Option<NonZeroU8>, Option<NonZeroU8>) {
        let choice = self
            .invoker
            .choices
            .iter()
            .find(|choice| choice.owner == unit);
        (
            choice.and_then(|choice| NonZeroU8::new(choice.scepter)),
            choice.and_then(|choice| NonZeroU8::new(choice.shard)),
        )
    }

    /// The consumed upgrades of `seat`, with the numbered options its hero chose.
    pub(crate) fn upgrades_chosen_by(
        &self,
        seat: &crate::game::Seat,
    ) -> dotaoss_proto::HeroUpgrades {
        let (scepter, shard) = seat
            .unit
            .map_or((None, None), |hero| self.upgrade_options(hero));
        dotaoss_proto::HeroUpgrades {
            scepter_option: scepter.map_or(0, NonZeroU8::get),
            shard_option: shard.map_or(0, NonZeroU8::get),
            ..seat.upgrades
        }
    }

    /// How many numbered options each of the Scepter and the Shard offers `unit`: the most any
    /// ability of its book offers, 0 for a body whose upgrades offer none.
    pub(crate) fn numbered_upgrade_options_of(&self, unit: Entity) -> u8 {
        self.abilities.get(unit).map_or(0, |book| {
            dotaoss_core::numbered_upgrade_options_among(book.slots.iter().map(|held| held.id))
        })
    }

    /// Whether `unit` holds the Scepter or the Shard but has not chosen the numbered option it
    /// offers: until it does, the upgrade does nothing for it, and Dota's `HasScepter` is false.
    pub(crate) fn awaits_upgrade_choice(&self, unit: Entity, upgrade: UpgradeKind) -> bool {
        self.numbered_upgrade_options_of(unit) > 0 && self.chosen_upgrade_option(unit, upgrade) == 0
    }

    fn chosen_upgrade_option(&self, unit: Entity, upgrade: UpgradeKind) -> u8 {
        let (scepter, shard) = self.upgrade_options(unit);
        let chosen = match upgrade {
            UpgradeKind::Scepter => scepter,
            UpgradeKind::Shard => shard,
        };
        chosen.map_or(0, NonZeroU8::get)
    }

    /// What refuses `unit` the choice of `option` of its `upgrade`, see
    /// [`dotaoss_core::upgrade_choice_refusal`]. The client reads the same rule off its view. A body
    /// that has chosen nothing yet also needs one of the [`MAX_UPGRADE_CHOICES`] places.
    pub(crate) fn upgrade_choice_refusal(
        &self,
        unit: Entity,
        upgrade: UpgradeKind,
        option: NonZeroU8,
    ) -> Result<NonZeroU8, RejectReason> {
        let held = match upgrade {
            UpgradeKind::Scepter => self.holds_scepter(unit),
            UpgradeKind::Shard => self.holds_shard(unit),
        };
        dotaoss_core::upgrade_choice_refusal(
            held,
            self.numbered_upgrade_options_of(unit),
            self.chosen_upgrade_option(unit, upgrade),
            option,
        )?;
        let choices = &self.invoker.choices;
        if choices.len() >= MAX_UPGRADE_CHOICES
            && !choices.iter().any(|choice| choice.owner == unit)
        {
            return Err(RejectReason::NoUpgradeToChoose);
        }
        Ok(option)
    }

    /// Chooses `unit`'s numbered Scepter or Shard option for good, as its upgrade panel does: one
    /// [`World::upgrade_choice_refusal`] allows.
    pub(crate) fn choose_upgrade(
        &mut self,
        unit: Entity,
        upgrade: UpgradeKind,
        option: NonZeroU8,
    ) -> Result<(), Drift> {
        let choices = &mut self.invoker.choices;
        let at = match choices.iter().position(|choice| choice.owner == unit) {
            Some(at) => at,
            None if choices.len() < MAX_UPGRADE_CHOICES => {
                choices.push(UpgradeChoice {
                    owner: unit,
                    scepter: 0,
                    shard: 0,
                });
                choices.len() - 1
            }
            None => return Err(Drift::new("there is no room for another upgrade chosen")),
        };
        match upgrade {
            UpgradeKind::Scepter => choices[at].scepter = option.get(),
            UpgradeKind::Shard => {
                choices[at].shard = option.get();
                self.consume_waiting_shard(unit);
            }
        }
        Ok(())
    }

    /// Invoke: the active orbs make a spell. A new one takes index 3 and pushes the last out of
    /// 4; the spell already at 4 trades places with 3; the spell already at 3 stays. Casting with
    /// fewer than three orbs leaves the invoked slots unchanged and still starts Invoke's cooldown
    /// (Dota 7.42a build 6997); only re-invoking an already-invoked spell skips the cooldown.
    pub(crate) fn cast_invoke(&mut self, cast: CastCx) -> CastResult {
        let caster = cast.caster;
        let counts = self.invoker.ring(caster).map_or([0; 3], OrbRing::counts);
        let Some(spell) = invoked_spell(counts) else {
            let base = self.invoke_cooldown(caster);
            return Some(CooldownAdjust::Set(self.cooldown_after_rate(caster, base)));
        };
        let book = self.abilities.get(caster)?;
        let entry = book.slots.iter().position(|held| held.id == spell)?;
        let entry = u8::try_from(entry).ok()?;
        let mut hud = *book.explicit_hud()?;
        let [front, back] = INVOKED_HUD;
        if hud[front] == Some(entry) {
            return Some(CooldownAdjust::Skip);
        }
        let fresh = hud[back] != Some(entry);
        hud[back] = hud[front];
        hud[front] = Some(entry);
        if !self.edit_ability_book(caster, |book| book.set_hud_slots(hud)) {
            return None;
        }
        if !fresh {
            return Some(CooldownAdjust::Skip);
        }
        let base = self.invoke_cooldown(caster);
        Some(CooldownAdjust::Set(self.cooldown_after_rate(caster, base)))
    }

    /// Invoke's cooldown: its base less a share for every orb level, Aghanim's Scepter's included.
    fn invoke_cooldown(&self, caster: Entity) -> u32 {
        let data = &d::INVOKER_INVOKE;
        let base = i64::from(data.cooldown[0].0);
        let per_orb = i64::from(d::INVOKER_INVOKE_V.cooldown_reduction_per_orb.at(0).0);
        let levels: i64 = ORBS
            .iter()
            .map(|&orb| i64::from(self.orb_level(caster, orb)))
            .sum();
        let ms = (base - per_orb * levels).max(0);
        u32::try_from(ms).map_or(0, |ms| dotaoss_core::Ms(ms).ticks())
    }

    #[inline(never)]
    pub(crate) fn tick_invoker(&mut self) {
        self.tick_invoker_blasts();
        self.tick_invoker_fronts();
        self.tick_invoker_twisters();
        self.tick_wall_chills();
        self.tick_ice_walls();
        self.tick_blast_knockbacks();
        self.tick_invoker_landings();
        self.tick_cold_snaps();
        self.tick_ghost_walk_auras();
    }

    /// Drops a body's orbs and every spell of its when it leaves the match or is reset: what a
    /// death leaves behind runs on, as Dota's does.
    pub(crate) fn teardown_invoker(&mut self, entity: Entity) {
        let state: &mut InvokerState = &mut self.invoker;
        state.rings.retain(|ring| ring.owner != entity);
        state
            .cold_snaps
            .retain(|snap| snap.target != entity && snap.owner != entity);
        state
            .landings
            .retain(|landing| landing.target != entity && landing.owner != entity);
        state.blasts.retain(|blast| blast.owner != entity);
        state.fronts.retain(|front| front.owner != entity);
        state.walls.retain(|wall| wall.owner != entity);
        state
            .chills
            .retain(|chill| chill.target != entity && chill.owner != entity);
        state.knockbacks.retain(|knock| knock.target != entity);
        state.choices.retain(|choice| choice.owner != entity);
    }

    /// The direction from `caster` to `to`, else its facing.
    pub(super) fn invoker_heading(&self, caster: Entity, from: Vec2, to: Vec2) -> Vec2 {
        let facing = self
            .transform
            .get(caster)
            .map(|t| t.facing)
            .unwrap_or_default();
        unit_direction(from, to, facing)
    }

    /// The unit vector a facing points along.
    pub(super) fn facing_dir(facing: dotaoss_proto::Angle) -> Vec2 {
        unit_direction(Vec2::ZERO, dotaoss_core::heading_of(facing), facing)
    }

    /// The point `distance` ahead of `from` along `dir`.
    pub(super) fn invoker_ahead(from: Vec2, dir: Vec2, distance: i32) -> Vec2 {
        dotaoss_core::clamp_to_map(step_in_direction(from, dir, rules::units(distance)))
    }

    /// Per-tick travel of a front moving `speed` units a second.
    pub(super) fn invoker_step(speed: i32) -> Fixed {
        Fixed {
            raw: rules::units(speed).raw / i32::try_from(rules::TICKS_PER_SECOND).unwrap_or(30),
        }
    }
}
