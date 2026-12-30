use crate::kits::{InvokerTicksKit, InvokerTicksKit2, InvokerTicksKit3};
use core::num::NonZeroU8;
use dotaoss_core::heroes::invoker::{ORBS, data as d, invoked_spell, orb_of};
use dotaoss_core::{Dec, EffectStat, Laying, Lv, ModFlags, ModifierKind, StatDelta};
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, UpgradeKind, Vec2};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::carriers::Carrier;
use dotaoss_sim::game::systems::cast_helpers::unit_direction;
use dotaoss_sim::game::systems::invoker::{INVOKED_HUD, ORB_EFFECTS};
use dotaoss_sim::game::{
    CastCx, CastResult, CooldownAdjust, Drift, InvokerState, MAX_ORB_RINGS, MAX_UPGRADE_CHOICES,
    OrbRing, SlotProvenance, UpgradeChoice, World, plain,
};

#[dotaoss_derive::kit(InvokerKit)]
impl World {
    /// An orb's level for its spells: what was learned, and Aghanim's Scepter's level on top (see
    /// [`Self::carried_level`]); for a body that learned none, the level its stolen invoked spells
    /// keep from their donor.
    pub fn orb_level(&self, unit: Entity, orb: Ab) -> u8 {
        let level = self.carried_level(unit, orb);
        let Some(at) = ORBS.iter().position(|&o| o == orb) else {
            return level;
        };
        if level == 0 {
            return self.stolen_orb_level(unit, at);
        }
        level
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
    pub fn invoked_value(&self, unit: Entity, value: &Lv) -> Dec {
        let at = match orb_of(value.value.level_key) {
            Some(orb) => dotaoss_core::Rank::learned(self.orb_level(unit, orb))
                .map_or(0, dotaoss_core::Rank::index),
            None => 0,
        };
        self.lv_talented(unit, value, at)
    }

    pub fn invoked_int(&self, unit: Entity, value: &Lv) -> i32 {
        self.invoked_value(unit, value).trunc()
    }

    pub fn invoked_ticks(&self, unit: Entity, value: &Lv) -> u32 {
        self.invoked_value(unit, value).secs().ticks()
    }

    /// [`World::invoked_aoe`] for an area query: a radius widened once already, or never.
    pub fn invoked_radius(&self, unit: Entity, value: &Lv) -> dotaoss_sim::game::Radius {
        dotaoss_sim::game::Radius::Widened(self.invoked_aoe(unit, value))
    }

    /// Quas, Wex or Exort: conjures one orb, replacing the oldest of three.
    pub fn cast_orb(&mut self, caster: Entity, orb: u8) -> bool {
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
                    orbs: [None; dotaoss_sim::game::MAX_ORBS],
                };
                ring.push(orb);
                self.invoker.rings.push(ring);
            }
        }
        self.refresh_orb_modifiers(caster);
        true
    }

    pub fn cast_quas(&mut self, cast: CastCx) -> CastResult {
        let caster = cast.caster;
        plain(self.cast_orb(caster, 0))
    }

    pub fn cast_wex(&mut self, cast: CastCx) -> CastResult {
        let caster = cast.caster;
        plain(self.cast_orb(caster, 1))
    }

    pub fn cast_exort(&mut self, cast: CastCx) -> CastResult {
        let caster = cast.caster;
        plain(self.cast_orb(caster, 2))
    }

    /// After a point goes into an orb its passive attribute and instance values change.
    pub fn after_learning(&mut self, unit: Entity, learned: Ab) {
        if ORBS.contains(&learned) {
            self.refresh_orb_modifiers(unit);
        }
    }

    /// Re-lays one modifier row for each active orb `unit` holds, oldest first.
    pub fn refresh_orb_modifiers(&mut self, unit: Entity) {
        self.remove_modifiers_where(unit, dotaoss_sim::game::RemovalReason::Replaced, |held| {
            ORB_EFFECTS.contains(&held.kind.effect_id())
        });
        if let Some(ring) = self.invoker.ring(unit).copied() {
            for at in ring.orbs.into_iter().flatten().map(usize::from) {
                if let Some(delta) = self.wanted_orb_delta(unit, at, 1) {
                    let kind =
                        ModifierKind::stat_mod_stackable(ORB_EFFECTS[at], delta, ModFlags::NONE);
                    self.apply_ability_mod(unit, kind, Some(unit), ORBS[at], None);
                }
            }
        }
        self.ensure_stats(unit);
    }

    /// Re-lays the orb modifiers of every orb carrier whose orb bonuses moved without an orb
    /// pressed or learned: a Scepter bought, sold or consumed, an upgrade option chosen, or a
    /// talent learned. An orb's bonuses are never a snapshot of what held when it was pressed.
    #[inline(never)]
    pub fn tick_orb_bonuses(&mut self) {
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
        let wanted: Vec<(Ef, StatDelta)> = self
            .invoker
            .ring(unit)
            .into_iter()
            .flat_map(|ring| ring.orbs.into_iter().flatten().map(usize::from))
            .filter_map(|at| Some((ORB_EFFECTS[at], self.wanted_orb_delta(unit, at, 1)?)))
            .collect();
        let laid: Vec<(Ef, StatDelta)> = self
            .modifiers
            .get(unit)
            .into_iter()
            .flat_map(|on| on.active())
            .filter_map(|held| match held.kind {
                ModifierKind::StatMod { effect, .. } if ORB_EFFECTS.contains(&effect) => {
                    Some((effect, self.modifiers.delta(held)))
                }
                _ => None,
            })
            .collect();
        laid != wanted
    }

    /// What orb `at` grants `unit` with `count` of it active, if `unit` learned it.
    fn wanted_orb_delta(&self, unit: Entity, at: usize, count: u8) -> Option<StatDelta> {
        (self.carried_level(unit, ORBS[at]) > 0).then(|| self.orb_delta(unit, at, count))
    }

    /// What `count` active orbs of kind `at` and the orb's current level grant: the attribute
    /// grows with every level, Aghanim's Scepter's included ("current and max level").
    fn orb_delta(&self, unit: Entity, at: usize, count: u8) -> StatDelta {
        let level = self.orb_level(unit, ORBS[at]);
        let index = dotaoss_core::Rank::learned(level).map_or(0, dotaoss_core::Rank::index);
        let values = self.caster_values(unit);
        let laying = Laying::new(index, &values).with_stacks(u16::from(count));
        Self::effect_stat(ORB_EFFECTS[at], &laying).delta
    }

    /// What `effect` does to stats, laid by `caster`'s invoked spell: each number at the level of
    /// the orb its `levelkey` names ([`World::invoked_value`]).
    pub fn invoked_stat(&self, effect: Ef, caster: Entity) -> EffectStat {
        let values = |value: &Lv, _rank: usize| self.invoked_value(caster, value);
        Self::effect_stat(effect, &Laying::new(0, &values))
    }

    fn chosen_upgrade_option(&self, unit: Entity, upgrade: UpgradeKind) -> u8 {
        let (scepter, shard) = self.upgrade_options(unit);
        let chosen = match upgrade {
            UpgradeKind::Scepter => scepter,
            UpgradeKind::Shard => shard,
        };
        chosen.map_or(0, NonZeroU8::get)
    }

    /// Chooses `unit`'s numbered Scepter or Shard option for good, as its upgrade panel does: one
    /// [`World::upgrade_choice_refusal`] allows.
    pub fn choose_upgrade(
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
    pub fn cast_invoke(&mut self, cast: CastCx) -> CastResult {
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
    pub fn tick_invoker(&mut self) {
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
    pub fn teardown_invoker(&mut self, entity: Entity) {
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
        state.ghost_walkers.retain(|&unit| unit != entity);
    }

    /// The direction from `caster` to `to`, else its facing.
    pub fn invoker_heading(&self, caster: Entity, from: Vec2, to: Vec2) -> Vec2 {
        let facing = self
            .transform
            .get(caster)
            .map(|t| t.facing)
            .unwrap_or_default();
        unit_direction(from, to, facing)
    }
}
