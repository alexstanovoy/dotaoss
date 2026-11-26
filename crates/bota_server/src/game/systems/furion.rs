//! Nature's Prophet (`npc_dota_hero_furion`):
//! - Q — Sprout (`furion_sprout`)
//! - W — Teleportation (`furion_teleportation`)
//! - E — Nature's Call (`furion_force_of_nature`)
//! - D (Shard passive) — Curse of the Oldgrowth (`furion_curse_of_the_forest`)
//! - Innate — Spirit of the Forest (`furion_spirit_of_the_forest`)
//! - R — Wrath of Nature (`furion_wrath_of_nature`)

use bota_core::heroes::furion::TREANT_UNIT;
use bota_core::heroes::furion::data::{
    FURION_CURSE_OF_THE_FOREST, FURION_FORCE_OF_NATURE, FURION_SPIRIT_OF_THE_FOREST, FURION_SPROUT,
    FURION_TELEPORTATION, FURION_WRATH_OF_NATURE,
};
use bota_core::{
    BarrierKind, Dispel as CoreDispel, ModFlags, ModifierKind as Mk, StatDelta, rules as r,
};
use bota_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, EventKind, Fixed, Inflictor,
    MAX_PLANTED_TREES, Target, Team, UnitKind, Vec2,
};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::{Category, Entity, Event, GroundZone, StatBonus, Tree, World, wire_id};

/// Radius of Sprout's 8-tree ring in world units.
const SPROUT_RING_RADIUS: i32 = 150;
/// Maximum active Treants per owner (FIFO cap).
const MAX_TREANTS_PER_OWNER: usize = 12;
/// Bounded cap on concurrent Wrath of Nature bounce chains across a match.
const MAX_WRATH_CHAINS: usize = 16;

/// 8-point unit circle offsets scaled to `SPROUT_RING_RADIUS = 150` (`150 * cos/sin(k * 45 deg)`).
const SPROUT_RING_OFFSETS: [(i32, i32); 8] = [
    (SPROUT_RING_RADIUS, 0),
    (106, 106),
    (0, SPROUT_RING_RADIUS),
    (-106, 106),
    (-SPROUT_RING_RADIUS, 0),
    (-106, -106),
    (0, -SPROUT_RING_RADIUS),
    (106, -106),
];

/// Active global Wrath of Nature bounce chain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WrathOfNatureChain {
    pub caster: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub current_damage: i32,
    pub pct_add: i32,
    pub bounces_done: u8,
    pub max_targets: u8,
    pub jump_delay: u16,
    pub next_bounce_tick: u32,
    pub amp_bp: i32,
    pub scepter_min_ticks: u32,
    pub scepter_max_ticks: u32,
    pub hit: Vec<Entity>,
}

state_hash!(WrathOfNatureChain {
    caster,
    team,
    pos,
    current_damage,
    pct_add,
    bounces_done,
    max_targets,
    jump_delay,
    next_bounce_tick,
    amp_bp,
    scepter_min_ticks,
    scepter_max_ticks,
    hit
});

/// Match-scoped Nature's Prophet runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FurionState {
    pub wrath_chains: Vec<WrathOfNatureChain>,
}

impl StateHash for FurionState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.wrath_chains.is_empty() {
            return;
        }
        fnv.u8(0x72);
        self.wrath_chains.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for FurionState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            wrath_chains: vec![WrathOfNatureChain {
                caster: crate::engine::Specimen::high(),
                team: Team::Radiant,
                pos: Vec2::from_ints(500, 500),
                current_damage: 180,
                pct_add: 10,
                bounces_done: 1,
                max_targets: 16,
                jump_delay: 5,
                next_bounce_tick: 15,
                amp_bp: 0,
                scepter_min_ticks: 45,
                scepter_max_ticks: 90,
                hit: vec![crate::engine::Specimen::low()],
            }],
        }
    }
}

struct TreantSpawnSpec {
    dur: u32,
    hp_delta: i32,
    dmg_delta: i32,
    armor_delta: i16,
    ms_delta: i16,
}

impl World {
    fn treant_owner(&self, entity: Entity) -> Option<Entity> {
        if self.kind.get(entity) != Some(&UnitKind::CreepNeutral) {
            return None;
        }
        self.timed_summons
            .iter()
            .find(|s| s.entity == entity && s.ability == Ab::FORCE_OF_NATURE)
            .map(|s| s.owner)
    }

    /// Q — Sprout: spawns a ring of 8 temporary trees around the target unit or ground point,
    /// grants temporary vision, and deals AoE Magical damage to enemies.
    pub(crate) fn cast_sprout(&mut self, np: Entity, lvl: usize, target: Target) -> bool {
        let range = self.ability_cast_range(np, Ab::SPROUT, (lvl + 1) as u8, false);
        let (center, side) = match target {
            Target::Unit(_) => {
                let Some(uc) = self.validate_unit_cast(np, Ab::SPROUT, target, Some(range), false)
                else {
                    return false;
                };
                if self.def.get(uc.target).is_some_and(|def| def.0.ancient) {
                    return false;
                }
                if !self.resolve_unit_spell_target(
                    np,
                    uc.target,
                    Ab::SPROUT,
                    self.item_wave_c.reflecting,
                ) {
                    return true;
                }
                (uc.to, uc.side)
            }
            Target::Pos(_) => {
                let Some((_from, to, side)) =
                    self.validate_point_cast(np, Ab::SPROUT, target, Some(range))
                else {
                    return false;
                };
                (to, side)
            }
            Target::None | Target::Vector { .. } | Target::VectorUnit { .. } => return false,
        };

        let d = &FURION_SPROUT;
        let dur = self.ab_ticks(np, d, "duration", lvl);
        let dmg = self.ab_int(np, d, "sprout_damage", lvl);
        let dmg_radius = self.ab_int(np, d, "sprout_damage_radius", lvl);
        let vision_r = self
            .widened_of(np, self.ab_int(np, d, "vision_range", lvl))
            .to_int();

        self.plant_sprout_ring(np, side, center, dur, vision_r);
        if dmg > 0 && dmg_radius > 0 {
            let amp = self.outgoing_spell_amp_bp(Some(np), Dk::Magical);
            for v in self.enemies_in_radius(np, center, dmg_radius, true) {
                self.push_piercing_spell_hit(Some(np), Ab::SPROUT, v, dmg, Dk::Magical, amp);
            }
        }
        true
    }

    fn plant_sprout_ring(&mut self, np: Entity, side: Team, center: Vec2, dur: u32, vision_r: i32) {
        let until = self.tick.saturating_add(dur);
        let mut planted_any = false;
        for (dx, dy) in SPROUT_RING_OFFSETS {
            if self.trees.planted().len() >= MAX_PLANTED_TREES {
                break;
            }
            self.trees
                .plant_owned(center + Vec2::from_ints(dx, dy), until, Some(np));
            planted_any = true;
        }
        if planted_any {
            self.lay_sight_block();
            self.lay_passability();
        }
        self.spawn_ground_zone(GroundZone {
            owner: np,
            team: side,
            ability: Ab::SPROUT,
            center,
            radius: 0,
            remaining_ticks: dur,
            interval_ticks: dur.max(1) as u16,
            next_tick_in: dur.max(1) as u16,
            damage: 0,
            damage_kind: Dk::Magical,
            damage_amp_bp: 0,
            is_heal: false,
            affect_enemies: false,
            affect_allies: false,
            pierces_bkb: true,
            heroes_only: false,
            modifier: None,
            modifier_ticks: 0,
            vision_radius: vision_r,
        });
    }

    /// W — Teleportation: after its 3.0s cast point, teleports globally to the target spot,
    /// disjoints projectiles, and grants any configured damage barrier.
    pub(crate) fn cast_teleportation(&mut self, np: Entity, lvl: usize, target: Target) -> bool {
        let Some((_from, to, _side)) =
            self.validate_point_cast(np, Ab::TELEPORTATION, target, None)
        else {
            return false;
        };
        let dest = self.resolve_landing_for(np, to).at;
        self.disjoint(np);
        if let Some(tr) = self.transform.get_mut(np) {
            tr.pos = dest;
        }
        self.set_order(np, crate::game::UnitOrder::Idle);

        let d = &FURION_TELEPORTATION;
        let barrier = self.ab_int(np, d, "barrier", lvl);
        let buff_dur = self.ab_ticks(np, d, "buff_duration", lvl);
        if barrier > 0 && buff_dur > 0 {
            let shield = Mk::Barrier {
                effect: Ef::TELEPORTATION_SHIELD,
                dispel: CoreDispel::Basic,
                kind: BarrierKind::All,
                remaining: barrier,
            };
            self.apply_ability_mod(np, shield, Some(np), Ab::TELEPORTATION, Some(buff_dur));
            self.refresh_stats_of(np);
        }
        true
    }

    /// E — Nature's Call: converts up to `max_treants` trees in AoE into controllable Treants.
    pub(crate) fn cast_force_of_nature(&mut self, np: Entity, lvl: usize, target: Target) -> bool {
        let Some((_from, to, side)) =
            self.validate_point_cast(np, Ab::FORCE_OF_NATURE, target, None)
        else {
            return false;
        };
        let d = &FURION_FORCE_OF_NATURE;
        let reach = self.widened_of(np, self.ab_int(np, d, "area_of_effect", lvl));
        let max_treants = self.ab_int(np, d, "max_treants", lvl).max(1) as usize;
        let (chosen_planted, chosen_rooted, spots) =
            self.collect_trees_in_aoe(to, reach, max_treants);
        if spots.is_empty() {
            return false;
        }
        self.fell_chosen_trees(np, side, chosen_planted, &chosen_rooted);

        let spec = TreantSpawnSpec {
            dur: self.ab_ticks(np, d, "treant_duration", lvl),
            hp_delta: self.ab_int(np, d, "treant_health", lvl) - TREANT_UNIT.max_hp,
            dmg_delta: self.ab_int(np, d, "treant_damage", lvl) - TREANT_UNIT.damage,
            armor_delta: ((self.ab_int(np, d, "treant_armor", lvl) - TREANT_UNIT.armor) * 10)
                as i16,
            ms_delta: (self.ab_int(np, d, "treant_movespeed", lvl) - TREANT_UNIT.move_speed) as i16,
        };
        for spot in spots {
            self.spawn_treant_at(np, spot, &spec);
        }
        true
    }

    fn collect_trees_in_aoe(
        &self,
        to: Vec2,
        reach: Fixed,
        max_treants: usize,
    ) -> (Vec<u32>, Vec<usize>, Vec<Vec2>) {
        let reach_raw = i64::from(reach.raw);
        let mut planted_hits: Vec<(i64, u32, Vec2)> = self
            .trees
            .planted()
            .iter()
            .filter(|t| t.at.within(to, reach))
            .map(|t| (to.distance_squared(t.at), t.id, t.at))
            .collect();
        planted_hits.sort_unstable_by_key(|&(dist, idx, _)| (dist, idx));

        let mut rooted_hits: Vec<(i64, usize, Vec2)> = self
            .trees
            .rooted_near(to, reach_raw)
            .filter_map(|i| {
                let at = self.trees.spots()[i];
                at.within(to, reach)
                    .then_some((to.distance_squared(at), i, at))
            })
            .collect();
        rooted_hits.sort_unstable_by_key(|&(dist, idx, _)| (dist, idx));

        let mut chosen_planted = Vec::new();
        let mut chosen_rooted = Vec::new();
        let mut spots = Vec::new();
        for (_, idx, at) in planted_hits {
            if spots.len() >= max_treants {
                break;
            }
            chosen_planted.push(idx);
            spots.push(at);
        }
        for (_, idx, at) in rooted_hits {
            if spots.len() >= max_treants {
                break;
            }
            chosen_rooted.push(idx);
            spots.push(at);
        }
        (chosen_planted, chosen_rooted, spots)
    }

    fn fell_chosen_trees(
        &mut self,
        np: Entity,
        side: Team,
        chosen_planted: Vec<u32>,
        chosen_rooted: &[usize],
    ) {
        for idx in chosen_planted {
            if let Some(at) = self.trees.spot(Tree::Planted(idx)) {
                self.trees.fell(Tree::Planted(idx), self.tick);
                self.events.push(Event::Fact {
                    kind: EventKind::TreeFelled {
                        at,
                        by: Some(wire_id(np)),
                    },
                    visible_to: self.who_sees_spot(at, side),
                    gold_hidden_from: None,
                    source_told_to: self.who_may_name(Some(np)),
                });
            }
        }
        for &idx in chosen_rooted {
            let at = self.trees.spots()[idx];
            self.trees.fell(Tree::Rooted(idx), self.tick);
            self.events.push(Event::Fact {
                kind: EventKind::TreeFelled {
                    at,
                    by: Some(wire_id(np)),
                },
                visible_to: self.who_sees_spot(at, side),
                gold_hidden_from: None,
                source_told_to: self.who_may_name(Some(np)),
            });
        }
        self.lay_sight_block();
        self.lay_passability();
    }

    fn spawn_treant_at(&mut self, np: Entity, spot: Vec2, spec: &TreantSpawnSpec) {
        let treant = self.spawn_timed_summon(
            np,
            Ab::FORCE_OF_NATURE,
            &TREANT_UNIT,
            spot,
            spec.dur,
            None,
            MAX_TREANTS_PER_OWNER,
        );
        if spec.hp_delta != 0 || spec.dmg_delta != 0 {
            self.stat_bonus.insert(
                treant,
                StatBonus {
                    max_hp: spec.hp_delta,
                    damage: spec.dmg_delta,
                },
            );
        }
        if spec.armor_delta != 0 || spec.ms_delta != 0 {
            let buff = Mk::StatMod {
                effect: Ef::PHASED,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta {
                    armor_tenths: spec.armor_delta,
                    move_speed: spec.ms_delta,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            };
            self.apply_ability_mod(treant, buff, Some(np), Ab::FORCE_OF_NATURE, Some(spec.dur));
        }
        self.refresh_stats_of(treant);
        self.fill_pools(treant);
    }

    /// R — Wrath of Nature: global bouncing Magical strike hitting up to 16 visible enemies
    /// across the map with +10% compounding damage per bounce; Scepter roots enemies hit.
    pub(crate) fn cast_wrath_of_nature(&mut self, np: Entity, lvl: usize, target: Target) -> bool {
        let Some(&side) = self.team.get(np) else {
            return false;
        };
        if !self.alive(np) {
            return false;
        }
        let (start_pos, first_unit) = match target {
            Target::Unit(wid) => {
                let Some(ent) = self.of_wire(wid) else {
                    return false;
                };
                if !self.is_valid_wrath_target(side, ent)
                    || (!self.item_wave_c.reflecting && !self.shows(side, ent))
                {
                    return false;
                }
                let Some(pos) = self.pos(ent) else {
                    return false;
                };
                if !self.resolve_unit_spell_target(
                    np,
                    ent,
                    Ab::WRATH_OF_NATURE,
                    self.item_wave_c.reflecting,
                ) {
                    return true;
                }
                (pos, Some(ent))
            }
            Target::Pos(p) => (bota_core::clamp_to_map(p), None),
            Target::None | Target::Vector { .. } | Target::VectorUnit { .. } => return false,
        };

        let d = &FURION_WRATH_OF_NATURE;
        let mut chain = WrathOfNatureChain {
            caster: np,
            team: side,
            pos: start_pos,
            current_damage: self.ab_int(np, d, "damage", lvl),
            pct_add: self.ab_int(np, d, "damage_percent_add", lvl).max(0),
            bounces_done: 0,
            max_targets: self.ab_int(np, d, "max_targets", lvl).clamp(1, 32) as u8,
            jump_delay: self.ab_ticks(np, d, "jump_delay", lvl).max(1) as u16,
            next_bounce_tick: self.tick,
            amp_bp: self.outgoing_spell_amp_bp(Some(np), Dk::Magical),
            scepter_min_ticks: self.ab_ticks(np, d, "scepter_min_entangle_duration", lvl),
            scepter_max_ticks: self.ab_ticks(np, d, "scepter_max_entangle_duration", lvl),
            hit: Vec::new(),
        };

        let initial = first_unit.or_else(|| self.next_wrath_target(&chain));
        if let Some(first) = initial {
            self.strike_wrath_target(&mut chain, first);
        }
        if chain.bounces_done > 0 && chain.bounces_done < chain.max_targets {
            if self.furion.wrath_chains.len() >= MAX_WRATH_CHAINS {
                self.furion.wrath_chains.remove(0);
            }
            self.furion.wrath_chains.push(chain);
        }
        true
    }

    fn is_valid_wrath_target(&self, side: Team, unit: Entity) -> bool {
        self.alive(unit)
            && self.team.get(unit).is_some_and(|&team| team != side)
            && self.spell_can_hit(Ab::WRATH_OF_NATURE, unit)
            && self
                .kind
                .get(unit)
                .is_some_and(|&kind| kind == UnitKind::Hero || bota_core::kind_def(kind).creep)
    }

    fn next_wrath_target(&self, chain: &WrathOfNatureChain) -> Option<Entity> {
        let mut best: Option<(i64, Entity)> = None;
        for e in self.entities.iter() {
            if chain.hit.contains(&e)
                || !self.shows(chain.team, e)
                || !self.is_valid_wrath_target(chain.team, e)
            {
                continue;
            }
            let Some(pos) = self.pos(e) else {
                continue;
            };
            let dist = chain.pos.distance_squared(pos);
            if best.is_none_or(|(b, _)| dist < b) {
                best = Some((dist, e));
            }
        }
        best.map(|(_, e)| e)
    }

    fn strike_wrath_target(&mut self, chain: &mut WrathOfNatureChain, target: Entity) {
        if let Some(pos) = self.pos(target) {
            chain.pos = pos;
        }
        chain.hit.push(target);
        if chain.current_damage > 0 {
            self.push_spell_hit(
                Some(chain.caster),
                Ab::WRATH_OF_NATURE,
                target,
                chain.current_damage,
                Dk::Magical,
                chain.amp_bp,
            );
        }
        if chain.scepter_max_ticks > 0 {
            let denom = u32::from(chain.max_targets.saturating_sub(1).max(1));
            let span = chain
                .scepter_max_ticks
                .saturating_sub(chain.scepter_min_ticks);
            let root_ticks =
                chain.scepter_min_ticks + (span * u32::from(chain.bounces_done)) / denom;
            if root_ticks > 0 {
                let root = Mk::StatMod {
                    effect: Ef::WRATH_OF_NATURE_ENTANGLE,
                    dispel: CoreDispel::Basic,
                    stackable: false,
                    delta: StatDelta::ZERO,
                    flags: ModFlags::ROOTED,
                };
                self.apply_ability_mod(
                    target,
                    root,
                    Some(chain.caster),
                    Ab::WRATH_OF_NATURE,
                    Some(root_ticks),
                );
                self.refresh_stats_of(target);
            }
        }
        chain.bounces_done = chain.bounces_done.saturating_add(1);
        chain.current_damage = (chain.current_damage * (100 + chain.pct_add)) / 100;
        chain.next_bounce_tick = self.tick.saturating_add(u32::from(chain.jump_delay));
    }

    /// On-attack hook for Treant bonus hero damage and Shard Curse of the Oldgrowth.
    pub(crate) fn on_attack_landed_furion(&mut self, by: Entity, on: Entity) {
        if !self.alive(on) || self.team.get(by) == self.team.get(on) {
            return;
        }
        let Some(&on_kind) = self.kind.get(on) else {
            return;
        };
        if bota_core::kind_def(on_kind).structure
            || matches!(on_kind, UnitKind::Ward | UnitKind::Courier)
        {
            return;
        }

        let treant_owner = self.treant_owner(by);
        if let Some(owner) = treant_owner
            && on_kind == UnitKind::Hero
        {
            self.apply_treant_hero_damage(owner, by, on);
        }
        let caster = treant_owner.unwrap_or(by);
        if !self.wears_illusion(by)
            && !self.broken(caster)
            && self.carried_level(caster, Ab::CURSE_OF_THE_FOREST) > 0
        {
            self.apply_curse_of_the_forest(caster, by, on);
        }
    }

    fn apply_treant_hero_damage(&mut self, owner: Entity, treant: Entity, target: Entity) {
        let level = self.carried_level(owner, Ab::FORCE_OF_NATURE);
        if level == 0 {
            return;
        }
        let bonus = self.ab_int(
            owner,
            &FURION_FORCE_OF_NATURE,
            "treant_bonus_hero_damage",
            usize::from(level - 1),
        );
        if bonus > 0 {
            self.push_splash_hit(
                Some(treant),
                target,
                bonus,
                Some(Inflictor::Ability(Ab::FORCE_OF_NATURE)),
                Category::Plain,
            );
        }
    }

    fn apply_curse_of_the_forest(&mut self, caster: Entity, attacker: Entity, target: Entity) {
        let d = &FURION_CURSE_OF_THE_FOREST;
        let dur = self.ab_ticks(caster, d, "duration", 0);
        let (damage_key, slow_key) = if caster == attacker {
            ("damage_per_second", "slow")
        } else {
            ("treant_damage_per_second", "treant_slow")
        };
        let dps = self.ab_int(caster, d, damage_key, 0);
        let slow = self.ab_int(caster, d, slow_key, 0);
        let since = self
            .modifiers
            .get(target)
            .and_then(|mods| {
                mods.active().find_map(|held| match held.kind {
                    Mk::Periodic {
                        effect: Ef::CURSE_OF_THE_FOREST,
                        since,
                        ..
                    } if held.source == Some(attacker) => Some(since),
                    _ => None,
                })
            })
            .unwrap_or(self.tick);
        let curse = Mk::Periodic {
            effect: Ef::CURSE_OF_THE_FOREST,
            dispel: CoreDispel::Basic,
            interval_ticks: r::TICKS_PER_SECOND as u16,
            amount: dps,
            kind: Dk::Magical,
            is_heal: false,
            lethal: true,
            since,
            delta: StatDelta {
                move_speed_pct: -(slow as i16),
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        self.apply_ability_mod(
            target,
            curse,
            Some(attacker),
            Ab::CURSE_OF_THE_FOREST,
            Some(dur),
        );
        self.refresh_stats_of(target);
    }

    pub(crate) fn tick_furion(&mut self) {
        if self.furion.wrath_chains.is_empty() {
            return;
        }
        let now = self.tick;
        let mut chains = std::mem::take(&mut self.furion.wrath_chains);
        chains.retain_mut(|chain| {
            if chain.bounces_done >= chain.max_targets {
                return false;
            }
            if now < chain.next_bounce_tick {
                return true;
            }
            let Some(next) = self.next_wrath_target(chain) else {
                return false;
            };
            self.strike_wrath_target(chain, next);
            chain.bounces_done < chain.max_targets
        });
        self.furion.wrath_chains = chains;
    }

    /// The base attack damage bonus uses trees around the victim at attack launch.
    pub(crate) fn spirit_of_the_forest_pct(&self, attacker: Entity, target: Entity) -> i32 {
        let owner = if self.carried_level(attacker, Ab::SPIRIT_OF_THE_FOREST) > 0 {
            attacker
        } else if let Some(owner) = self.treant_owner(attacker) {
            owner
        } else {
            return 0;
        };
        if self.carried_level(owner, Ab::SPIRIT_OF_THE_FOREST) == 0
            || self.broken(owner)
            || self.wears_illusion(attacker)
        {
            return 0;
        }
        let Some(pos) = self.pos(target) else {
            return 0;
        };
        let data = &FURION_SPIRIT_OF_THE_FOREST;
        let reach = self.widened_of(owner, self.ab_int(owner, data, "radius_base", 0));
        let rooted = self
            .trees
            .rooted_near(pos, i64::from(reach.raw))
            .filter(|&i| self.trees.spots()[i].within(pos, reach))
            .count() as i32;
        let planted = self
            .trees
            .planted()
            .iter()
            .filter(|t| t.at.within(pos, reach))
            .count() as i32;
        let treants = self
            .timed_summons
            .iter()
            .filter(|s| {
                s.owner == owner
                    && s.entity != attacker
                    && s.ability == Ab::FORCE_OF_NATURE
                    && self.alive(s.entity)
                    && self.pos(s.entity).is_some_and(|p| p.within(pos, reach))
            })
            .count() as i32;
        let weight = self.ab_int(owner, data, "multiplier", 0);
        (rooted + planted + treants * weight) * self.ab_int(owner, data, "damage_per_tree_pct", 0)
    }

    /// Cleans up Nature's Prophet state on ResetHero or despawn.
    pub(crate) fn teardown_furion(&mut self, entity: Entity, full: bool) {
        if full {
            self.furion.wrath_chains.retain(|c| c.caster != entity);
            if self.trees.remove_plantings_of(entity) {
                self.lay_sight_block();
                self.lay_passability();
            }
        }
    }
}
