//! Who stands and who is in reach, telling of blows, and clearing away what
//! has fallen.

use dotaoss_core::{kind_def, respawn_wait, rules};
use dotaoss_proto::{
    DamageKind, EventKind, Fixed, GoldAward, Inflictor, SceneAudience, Team, UnitKind, Vec2,
};

use crate::game::{
    Entity, Event, EventVisibility, HeroBodyRole, ItemStack, Landed, Missed, RespawnSpot,
    UnitOrder, World, wire_id,
};

use super::econ::Payout;
use super::neutral_crafting::CampKillCredit;
use super::reincarnation::UnitDied;

/// How a body left the fight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DeathCause {
    /// Brought down by a blow, or when the Wraith Delay that held it off ran out.
    Killed,
    /// Its time ran out (a Tempest Double): no bounty, no credit, no announcement, and what it
    /// cast runs its course.
    Expired,
}

/// One fall as it stood before anything was settled: the body that took the blow, with its
/// place, modifiers and bag still on it, and the root whose death the fall is (a linked group's
/// main, a substituted original, or the body itself).
///
/// What reads the victim (Finger of Death, Flesh Heap, the experience centre, the drops)
/// reads `body`; what a fall credits once (the scoreboard, the bounty, the announcement, the
/// permanent kill stacks of a seat's hero) goes by `root`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FallenBody {
    pub body: Entity,
    pub root: Entity,
    /// Where `body` fell.
    pub pos: Option<Vec2>,
    pub killer: Option<Entity>,
    pub role: Option<HeroBodyRole>,
    pub cause: DeathCause,
    pub(crate) respawn_elapsed: u32,
}

impl FallenBody {
    /// The body that fell, then its root when that is another.
    pub(crate) fn bodies(&self) -> impl Iterator<Item = Entity> + use<> {
        let root = (self.root != self.body).then_some(self.root);
        std::iter::once(self.body).chain(root)
    }
}

impl World {
    /// An instant kill by HP removal: no damage, mitigation or damage
    /// reactions, with the ordinary death and bounty path still credited.
    pub(crate) fn kill_by_hp_removal(&mut self, source: Entity, target: Entity) {
        self.kill_by_hp_removal_from(Some(source), target, None);
    }

    pub(crate) fn kill_by_hp_removal_from(
        &mut self,
        source: Option<Entity>,
        target: Entity,
        inflictor: Option<Inflictor>,
    ) {
        let target = self.nothl_soul_of_body(target).unwrap_or(target);
        if !self.alive(target) {
            return;
        }
        let pool = self
            .health
            .get_mut(target)
            .expect("a living unit has health");
        let hp = std::mem::replace(&mut pool.hp, Fixed::ZERO);
        if inflictor.is_some() {
            self.events.push(self.damage_fact(
                source,
                EventKind::Damaged {
                    source: source.map(wire_id),
                    target: wire_id(target),
                    amount: hp.to_int(),
                    kind: DamageKind::Pure,
                    inflictor,
                    removal: true,
                    critical: false,
                },
                target,
            ));
        }
        let fallen = vec![(target, source)];
        self.avenge(&fallen);
        let mut events = Vec::new();
        self.bury(fallen, &mut events);
        self.events.extend(events);
    }

    pub(crate) fn change_pips(
        &mut self,
        unit: Entity,
        quarter_pips: i32,
        source: Entity,
        inflictor: Inflictor,
    ) {
        let Some(stats) = self
            .stats
            .get(unit)
            .filter(|stats| stats.hit_count.is_some())
        else {
            return;
        };
        if !self.alive(unit) {
            return;
        }
        let maximum = stats.max_hp;
        let health = self
            .health
            .get_mut(unit)
            .expect("a living pip unit has health");
        let next = (health.hp + Fixed::from_int(quarter_pips)).clamp(Fixed::ZERO, maximum);
        if next == Fixed::ZERO {
            self.kill_by_hp_removal_from(Some(source), unit, Some(inflictor));
        } else {
            health.hp = next;
        }
    }

    /// Whether an entity is still standing.
    pub fn alive(&self, entity: Entity) -> bool {
        self.entities.contains(entity)
            && self.health.get(entity).is_some_and(|h| h.hp > Fixed::ZERO)
    }

    pub(crate) fn pos(&self, entity: Entity) -> Option<Vec2> {
        self.transform.get(entity).map(|t| t.pos)
    }

    /// Edge-to-edge attack range against `target`, including melee ward reach bonus.
    pub(crate) fn attack_range_against(&self, attacker: Entity, target: Entity) -> Fixed {
        let Some(stats) = self.stats.get(attacker) else {
            return Fixed::ZERO;
        };
        let surely_struck = self
            .kind
            .get(target)
            .is_some_and(|kind| kind_def(*kind).surely_struck);
        let bonus = if surely_struck && stats.projectile_speed.is_none() {
            dotaoss_core::rules::units(dotaoss_core::rules::WARD_MELEE_RANGE_BONUS)
        } else {
            Fixed::ZERO
        };
        self.swing_range_against(attacker, target) + bonus
    }

    pub(super) fn swing_range_against(&self, attacker: Entity, target: Entity) -> Fixed {
        self.stats
            .get(attacker)
            .map_or(Fixed::ZERO, |stats| stats.attack_range)
            + self.enchant_bonus_attack_range(attacker, target)
    }

    /// Whether an attacker reaches its target, edge to edge. A melee
    /// attacker reaches [`rules::WARD_MELEE_RANGE_BONUS`] further at a ward,
    /// as in Dota.
    pub fn in_reach(&self, attacker: Entity, target: Entity) -> bool {
        if !self.stats.contains(attacker) {
            return false;
        }
        self.within_reach(
            attacker,
            target,
            self.attack_range_against(attacker, target),
        )
    }

    /// Tells each side of the blows on what it sees, and on its own; who
    /// dealt one only to a side that sees the dealer.
    pub fn tell_of(&mut self, felt: &[Landed], events: &mut Vec<Event>) {
        for blow in felt {
            // Loot has attack health internally, but is not a unit on the wire.
            if self.loot.get(blow.target).is_some() {
                continue;
            }
            events.push(self.damage_fact(
                blow.source,
                EventKind::Damaged {
                    source: blow.source.map(wire_id),
                    target: wire_id(blow.target),
                    amount: blow.reported_damage(),
                    kind: blow.kind,
                    inflictor: blow.inflictor,
                    removal: blow.removal,
                    critical: blow.critical,
                },
                blow.target,
            ));
        }
    }

    fn damage_fact(&self, source: Option<Entity>, kind: EventKind, target: Entity) -> Event {
        Event::Fact {
            kind,
            visible_to: self.who_may_know(target, None),
            gold_hidden_from: None,
            source_told_to: self.who_may_name(source),
        }
    }

    /// Tells each side of the attacks it sees miss, on the terms of
    /// [`World::tell_of`].
    pub fn tell_of_misses(&self, missed: &[Missed], events: &mut Vec<Event>) {
        for miss in missed {
            events.push(Event::Fact {
                kind: EventKind::Missed {
                    source: miss.source.map(wire_id),
                    target: wire_id(miss.target),
                },
                visible_to: self.who_may_know(miss.target, None),
                gold_hidden_from: None,
                source_told_to: self.who_may_name(miss.source),
            });
        }
    }

    /// Hands on the fights and follows aimed at a fallen entity.
    ///
    /// An attack order at it becomes an attack-move to the spot it was last
    /// seen; a follow becomes a walk to that spot. A follower with orders
    /// queued is done with it instead, and takes up the next.
    pub(crate) fn carry_fights_on(&mut self, fallen: Entity) {
        self.retarget_charge_on_death(fallen);
        let entities = self.take_entity_snapshot();
        for follower in entities.iter().copied() {
            let queued = self.has_queued(follower);
            match self.orders.get(follower).map(|o| o.current) {
                Some(UnitOrder::Follow { target, .. } | UnitOrder::Attack { target, .. })
                    if target == fallen && queued =>
                {
                    self.set_order(follower, UnitOrder::Idle);
                }
                Some(UnitOrder::Follow { target, last_seen }) if target == fallen => {
                    self.set_order(follower, UnitOrder::Move { pos: last_seen });
                }
                Some(UnitOrder::Attack { target, last_seen }) if target == fallen => {
                    self.set_order(follower, UnitOrder::AttackMove { pos: last_seen });
                }
                _ => {}
            }
        }
        self.recycle_entity_snapshot(entities);
    }

    /// The fall of `body` as it stands now, credited to `root`.
    pub(crate) fn fallen_body(
        &self,
        body: Entity,
        root: Entity,
        killer: Option<Entity>,
        cause: DeathCause,
    ) -> FallenBody {
        FallenBody {
            body,
            root,
            pos: self.pos(body),
            killer,
            role: self.hero_body_role.get(body).copied(),
            cause,
            respawn_elapsed: 0,
        }
    }

    /// Clears away what has fallen and tells who may know.
    pub fn bury(&mut self, fallen: Vec<(Entity, Option<Entity>)>, events: &mut Vec<Event>) {
        self.bury_with_slugger_filter(fallen, &[], events);
    }

    pub(crate) fn bury_with_slugger_filter(
        &mut self,
        mut fallen: Vec<(Entity, Option<Entity>)>,
        slugger_ineligible: &[Entity],
        events: &mut Vec<Event>,
    ) {
        for at in 0..fallen.len() {
            let (body, killer) = fallen[at];
            if let Some(druid) = self.fall_of_stored_druid(body)
                && !fallen.iter().any(|&(unit, _)| unit == druid)
            {
                fallen.push((druid, killer));
            }
        }
        let fallen = self.hold_linked_wraiths(fallen);
        let prepared = self.prepare_specialist_deaths(fallen);
        self.bury_reported(prepared.reports, slugger_ineligible, events);
        self.retire(prepared.retired);
    }

    /// Takes the bodies that fell with another off the map, once the settlement that may credit
    /// them with damage is over.
    fn retire(&mut self, bodies: Vec<Entity>) {
        for body in bodies {
            self.end_effects_anchored_on(body);
            self.despawn(body);
        }
    }

    fn bury_reported(
        &mut self,
        fallen: Vec<FallenBody>,
        slugger_ineligible: &[Entity],
        events: &mut Vec<Event>,
    ) {
        // A killer can fall in the same batch. Capture its attribution and who saw each
        // fall while all the participants still have their component rows.
        let falls: Vec<_> = fallen
            .into_iter()
            .map(|fallen| {
                let entity = fallen.root;
                let killer = fallen.killer.map(|unit| self.killer(unit));
                let told = self.told_of_fall(entity, killer);
                let camp = self
                    .camp_home
                    .get(entity)
                    .and_then(|home| home.camp)
                    .filter(|_| self.neutral_crafting.enabled)
                    .map(|camp| {
                        (
                            camp,
                            killer.and_then(|killer| self.camp_kill_credit(killer, fallen.pos)),
                        )
                    });
                (fallen, killer, told, camp)
            })
            .collect();
        let mut structure_fell = false;
        let mut tower_losses = [false; 2];
        let mut barracks_losses = [false; 2];
        let mut neutral_camp_kills: Vec<(u8, Option<CampKillCredit>)> = Vec::new();
        for (fallen, killer, told, camp) in falls {
            let entity = fallen.root;
            if !self.entities.contains(entity) {
                continue;
            }
            let killer_entity = killer.map(|killer| killer.entity);
            self.remember_supernova_killer(fallen.body, killer_entity);
            if self.bury_ground_item(entity, killer, events) {
                continue;
            }
            if self.try_store_lone_druid(entity)
                || self.begin_reincarnation(&fallen, self.credit_of_fall(&fallen, killer).slayer())
                || self.try_skeleton_respawn_or_wraith_delay(entity, killer_entity)
            {
                continue;
            }
            if let Some(camp) = camp {
                note_camp_kill(&mut neutral_camp_kills, camp);
            }
            self.refresh_glyph_for(entity);
            if let Some((kind, side)) =
                self.bury_entity(&fallen, killer, told, slugger_ineligible, events)
            {
                structure_fell = true;
                if kind == UnitKind::Tower {
                    self.pugna.destroyed_towers = self.pugna.destroyed_towers.saturating_add(1);
                }
                match (kind, side) {
                    (UnitKind::Tower, Team::Radiant) => tower_losses[0] = true,
                    (UnitKind::Tower, Team::Dire) => tower_losses[1] = true,
                    (UnitKind::Barracks, Team::Radiant) => barracks_losses[0] = true,
                    (UnitKind::Barracks, Team::Dire) => barracks_losses[1] = true,
                    (UnitKind::Ancient, _) => self.record_ancient_fall(side),
                    _ => {}
                }
            }
        }
        if !neutral_camp_kills.is_empty() {
            self.award_cleared_camps(&neutral_camp_kills);
        }
        self.finish_falls(tower_losses, barracks_losses, structure_fell, events);
    }

    fn finish_falls(
        &mut self,
        tower_losses: [bool; 2],
        barracks_losses: [bool; 2],
        mut structure_fell: bool,
        events: &mut Vec<Event>,
    ) {
        for (index, side) in [Team::Radiant, Team::Dire].into_iter().enumerate() {
            // Announce after the last body is retired, even when several falls settle together.
            let barracks_left = self.entities.iter().any(|entity| {
                self.kind.get(entity) == Some(&UnitKind::Barracks)
                    && self.team.get(entity) == Some(&side)
            });
            if barracks_losses[index] {
                let t4_towers: Vec<Entity> = self
                    .entities
                    .iter()
                    .filter(|&e| {
                        self.kind.get(e) == Some(&UnitKind::Tower)
                            && self.team.get(e) == Some(&side)
                            && self.tier.get(e) == Some(&crate::game::Tier(4))
                    })
                    .collect();
                for tower in t4_towers {
                    self.ensure_stats(tower);
                }
            }
            if barracks_losses[index] && !barracks_left {
                events.push(Event::Fact {
                    kind: EventKind::MegaCreeps {
                        team: other_side(side),
                    },
                    visible_to: EventVisibility::Everyone,
                    gold_hidden_from: None,
                    source_told_to: EventVisibility::Everyone,
                });
            }
        }
        let undecided = self.winner.is_none();
        self.finish_map2_tick(tower_losses);
        if undecided && let Some(ancient) = self.ancient_lost_with_map2() {
            // Dota's 1v1 ends as a game does: the loser's Ancient is destroyed.
            let told = self.told_of_fall(ancient, None);
            let fallen = self.fallen_body(ancient, ancient, None, DeathCause::Killed);
            structure_fell |= self.bury_entity(&fallen, None, told, &[], events).is_some();
        }
        if structure_fell {
            self.lay_passability();
        }
    }

    /// The first Ancient can decide the match provisionally. A second Ancient lost
    /// on the same tick replaces that provisional result, even across burial batches.
    fn record_ancient_fall(&mut self, side: Team) {
        if side == Team::Neutral {
            return;
        }
        if let Some((tick, first)) = self.ancient_fall.first
            && tick == self.tick
        {
            if first != side {
                self.winner = Some(Team::Neutral);
            }
        } else if self.ancient_fall.first.is_none() {
            self.ancient_fall.first = Some((self.tick, side));
        }
    }

    fn ancient_lost_with_map2(&self) -> Option<Entity> {
        if !self.rules.simultaneous_end {
            return None;
        }
        let loser = match self.winner? {
            Team::Radiant => Team::Dire,
            Team::Dire => Team::Radiant,
            Team::Neutral | Team::Demo => return None,
        };
        self.entities.iter().find(|entity| {
            self.kind.get(*entity) == Some(&UnitKind::Ancient)
                && self.team.get(*entity) == Some(&loser)
        })
    }

    fn bury_ground_item(
        &mut self,
        entity: Entity,
        killer: Option<Killer>,
        events: &mut Vec<Event>,
    ) -> bool {
        let Some(loot) = self.loot.get(entity) else {
            return false;
        };
        if dotaoss_core::item_def(loot.0.id).is_some_and(|def| def.public_loot) {
            let by = killer
                .and_then(|killer| self.seat_of(killer.entity))
                .map(|seat| self.seats[seat].slot);
            let team = killer
                .and_then(|killer| killer.team)
                .unwrap_or(Team::Neutral);
            events.push(Event::Fact {
                kind: EventKind::ItemDestroyed {
                    item: loot.0.id,
                    by,
                    team,
                },
                visible_to: EventVisibility::Everyone,
                gold_hidden_from: None,
                source_told_to: EventVisibility::Everyone,
            });
        }
        let stack = loot.0;
        self.carry_fights_on(entity);
        self.despawn(entity);
        self.on_item_gone(stack.owner, stack.id);
        true
    }

    /// Who is told of a fall, and who is told who brought it down: both
    /// sides of what Dota announces, otherwise the side that fell, the side
    /// that brought it down and whoever sees it fall.
    ///
    /// An illusion's fall is no hero's: Dota's feed tells none, so it is
    /// told as any unit's is. The feed names a killer only when a hero (a
    /// player) struck last; of any other it names the side alone, which
    /// the fall's own side already knows.
    fn told_of_fall(&self, fallen: Entity, killer: Option<Killer>) -> Told {
        let def = self
            .kind
            .get(fallen)
            .filter(|&&kind| kind != UnitKind::Hero || self.seat_of(fallen).is_some())
            .map(|kind| kind_def(*kind));
        let killer_team = killer.and_then(|killer| killer.team);
        let killer = killer.map(|killer| killer.entity);
        Told {
            fall: if def.is_some_and(|def| def.death_announced) {
                EventVisibility::Everyone
            } else {
                self.who_may_know(fallen, killer_team)
            },
            killer: if def.is_some_and(|def| def.killer_announced)
                && killer.is_some_and(|killer| self.is_non_illusion_hero(killer))
            {
                EventVisibility::Everyone
            } else {
                self.who_may_name(killer)
            },
        }
    }

    fn bury_entity(
        &mut self,
        fallen: &FallenBody,
        killer: Option<Killer>,
        told: Told,
        slugger_ineligible: &[Entity],
        events: &mut Vec<Event>,
    ) -> Option<(UnitKind, Team)> {
        assert!(self.entities.contains(fallen.root));
        debug_assert_eq!(fallen.cause, DeathCause::Killed);
        let pose = fallen
            .pos
            .zip(self.transform.get(fallen.body).map(|body| body.facing));
        let pose_visible_to = self.scene_actor_audience(fallen.body);
        let credit = self.credit_of_fall(fallen, killer);
        self.feel_fall_before_pay(fallen, &credit, slugger_ineligible);
        let entity = fallen.root;
        let kind = self.kind.get(entity).copied();
        let side = self.team.get(entity).copied();
        let denied = credit.killer_team.is_some_and(|team| Some(team) == side);
        let (paid, awards, assists) = self.pay_for_fall(fallen, &credit, denied, events);
        events.push(Event::Fact {
            kind: EventKind::Died {
                unit: wire_id(entity),
                killer: credit.killer.map(wire_id),
                denied,
                gold: 0,
                bounty: Some(paid.paid),
                assists,
                awards: awards.map(Box::new),
                credited_hero: credit.credited_hero.map(|hero| Box::new(wire_id(hero))),
                bounty_gross: Some(u16::try_from(paid.gross).unwrap_or(u16::MAX)),
            },
            visible_to: told.fall,
            gold_hidden_from: if self.seat_of(entity).is_some() {
                None
            } else {
                // NPC kills still award private team income. Without a playing-side
                // killer (an environmental or neutral kill), the fallen side earns none.
                credit
                    .killer_team
                    .filter(|team| *team != Team::Neutral)
                    .map(other_side)
                    .or(side)
            },
            source_told_to: told.killer,
        });
        if let Some((at, facing)) = pose {
            events.push(Event::Fact {
                kind: EventKind::UnitDeathPose {
                    unit: wire_id(fallen.body),
                    at,
                    facing,
                    audience: Some(SceneAudience {
                        event: pose_visible_to.seen_by(),
                        ..SceneAudience::default()
                    }),
                },
                visible_to: pose_visible_to,
                gold_hidden_from: None,
                source_told_to: pose_visible_to,
            });
        }
        let structure = kind.zip(side).filter(|(kind, _)| kind_def(*kind).structure);
        if let Some((kind, side)) = structure {
            self.announce_structure_fall(entity, kind, side, events);
        }
        self.lay_fallen_down(fallen, &credit, kind == Some(UnitKind::Hero) && !denied);
        structure
    }

    /// Who a fall is credited to: Reaper's Scythe and Winter's Curse take the kill over, and a
    /// seat's hero falling credits a hero.
    fn credit_of_fall(&self, fallen: &FallenBody, killer: Option<Killer>) -> FallCredit {
        let scythe = self.reapers_scythe_override(fallen);
        let curse_killer = self.winters_curse_override(fallen.body);
        let replacement = scythe.map(|(necro, _)| necro).or(curse_killer);
        let attribution = match (replacement, killer) {
            (Some(unit), Some(saved)) if unit == saved.entity => Some(saved),
            (Some(unit), _) => Some(self.killer(unit)),
            (None, saved) => saved,
        };
        FallCredit {
            scythe,
            attribution,
            credited_hero: self.credited_hero(fallen.root, attribution),
            killer_team: attribution.and_then(|killer| killer.team),
            killer: attribution.map(|killer| killer.entity),
        }
    }

    /// What answers to the fall before its bounty is paid, on the body that took the blow with
    /// its place, modifiers and bag intact; a linked root lies down beside it.
    #[inline(never)]
    fn feel_fall_before_pay(
        &mut self,
        fallen: &FallenBody,
        credit: &FallCredit,
        slugger_ineligible: &[Entity],
    ) {
        let body = fallen.body;
        let was_broken = self.broken(body);
        let (credited_hero, killer) = (credit.credited_hero, credit.killer);
        self.award_terrors(fallen, credited_hero.or(killer));
        self.unit_died(UnitDied {
            victim: fallen,
            killer: credit.slayer(),
            reincarnating: false,
        });
        if let Some(k) = credited_hero.or(killer) {
            self.on_kill_goblins_greed(k, body);
        }
        self.on_unit_death_life_stealer(fallen, killer);
        self.on_death_sand_king(body);
        self.on_hero_death_silencer(fallen, credited_hero.or(killer));
        self.preserve_tempest_double_spells(fallen);
        for unit in fallen.bodies() {
            self.remove_modifiers_where(unit, crate::game::RemovalReason::Death, |held| {
                matches!(
                    held.kind.effect_id(),
                    dotaoss_proto::EffectId::ENIGMA_MALEFICE
                        | dotaoss_proto::EffectId::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS
                )
            });
        }
        self.teardown_unit_combat_state(fallen.root, crate::game::TeardownReason::Death);
        self.drop_owned_on_death(fallen);
        self.shatter_crystal_clone(body);
        for unit in fallen.bodies() {
            self.carry_fights_on(unit);
            self.clear_caster_tornados(unit);
        }
        self.death_throes(body, was_broken);
        self.on_death_demonicon_warrior(body, killer, was_broken);
        self.bury_lair(body, killer, credit.killer_team);
        self.bury_tormentor(body, credit.killer_team);
        self.feed_flesh_heaps(fallen, credited_hero);
        self.feed_death_charges(fallen);
        // Necromastery follows the physical OnDeath attacker; Flesh Heap follows credit.
        self.feed_souls(body, killer);
        if let Some(k) = killer {
            self.clear_battle_hunger_on_kill(k);
            if !slugger_ineligible.contains(&body) {
                self.on_kill_slugger(k, body);
            }
            self.on_kill_marci(k, body);
        }
        for unit in fallen.bodies() {
            self.refresh_objurgation_on_death(unit);
        }
        self.settle_summon_fall(fallen);
        self.feel_fall_by_kits(fallen, credit);
    }

    /// Drops each body's Rapier and Gem, then transfers a fallen Spirit Bear's bag to its druid.
    fn drop_owned_on_death(&mut self, fallen: &FallenBody) {
        for unit in fallen.bodies() {
            self.drop_rapiers_on_death(unit);
        }
        for unit in fallen.bodies() {
            self.on_death_drop_gem(unit);
        }
        self.settle_bear_fall(fallen.body);
    }

    /// The kits' own answers to a unit falling, on the body that fell.
    fn feel_fall_by_kits(&mut self, fallen: &FallenBody, credit: &FallCredit) {
        let (body, killer) = (fallen.body, credit.killer);
        self.on_death_necrophos(fallen, killer, credit.scythe);
        self.on_hero_kill(fallen.root, credit.credited_hero);
        self.on_unit_death_wraith_king(body, credit.attribution);
        self.on_death_lich(body, killer);
        self.on_unit_death_mars(fallen);
        self.on_death_undying(body);
        self.on_unit_death_warlock(body, credit);
        self.on_unit_death_bloodseeker(body, killer);
        self.on_death_underlord(body);
        self.on_death_ember_spirit(body, killer);
        self.on_unit_death_broodmother(body, killer);
        self.on_unit_death_kotl(body);
        self.on_unit_death_elder_titan(body);
        self.on_hero_death_ringmaster(fallen);
    }

    fn on_hero_kill(&mut self, victim: Entity, killer: Option<Entity>) {
        if let Some(killer) = killer
            && self.is_non_illusion_hero(victim)
            && self.foes(killer, victim)
        {
            self.refresh_assassinate_on_hero_kill(killer);
        }
    }

    /// The bounty and experience of a fall, centred where its body fell, its assists, and what
    /// feeds on a seat's hero's death once paid. Answers the bounty, its awards and the assists.
    /// Book of the Dead Demonic Warrior Last Will (build 6997 rank 3: deals 800 magical damage
    /// to the enemy unit that kills the Warrior; respects Break).
    #[inline(never)]
    fn on_death_demonicon_warrior(
        &mut self,
        body: Entity,
        killer: Option<Entity>,
        was_broken: bool,
    ) {
        if was_broken {
            return;
        }
        let is_warrior = self
            .def
            .get(body)
            .is_some_and(|def| def.0.template == dotaoss_core::NECRONOMICON_WARRIOR.template);
        let Some(killer) = killer.filter(|&k| is_warrior && self.foes(body, k)) else {
            return;
        };
        if !self.is_debuff_immune(killer) {
            self.push_hit(Some(body), killer, 800, DamageKind::Magical, None);
        }
    }

    fn pay_for_fall(
        &mut self,
        fallen: &FallenBody,
        credit: &FallCredit,
        denied: bool,
        events: &mut Vec<Event>,
    ) -> (Payout, Option<Vec<GoldAward>>, u16) {
        let (credited_hero, killer) = (credit.credited_hero, credit.killer);
        let (paid, awards) = self.pay_for_report(fallen, credit.attribution, events);
        let assists = self.credit_assists(fallen.root, credited_hero.or(killer), denied);
        self.on_hero_death_lion(fallen, credited_hero, assists);
        self.on_death_soul_stealer(fallen, credited_hero, killer, assists);
        self.on_hero_death_tidehunter(fallen, credited_hero, killer);
        self.on_hero_death_slark(fallen, credited_hero.or(killer));
        for unit in fallen.bodies() {
            self.wave5a.clear_for(unit);
        }
        self.on_hero_death_storm_spirit(fallen, credited_hero.or(killer), assists);
        self.on_hero_death_neutral(fallen, credited_hero, assists);
        (paid, awards, assists)
    }

    fn announce_structure_fall(
        &mut self,
        entity: Entity,
        kind: UnitKind,
        side: Team,
        events: &mut Vec<Event>,
    ) {
        events.push(Event::Fact {
            kind: EventKind::StructureDestroyed {
                unit: wire_id(entity),
                team: side,
                kind,
                lane: self.lane.get(entity).map(|lane| lane.0),
                tier: self.tier.get(entity).map(|tier| tier.0),
                ranged: self.rax.get(entity).map(|rax| rax.ranged),
            },
            visible_to: EventVisibility::Everyone,
            gold_hidden_from: None,
            source_told_to: EventVisibility::Everyone,
        });
        if !self.rules.simultaneous_end
            && self.winner.is_none()
            && (kind == UnitKind::Ancient || (self.rules.tower_ends_it && kind == UnitKind::Tower))
        {
            self.winner = Some(other_side(side));
        }
    }

    /// The root lies down for its seat (or leaves, when it holds none), and the kill is counted
    /// once.
    #[inline(never)]
    fn lay_fallen_down(&mut self, fallen: &FallenBody, credit: &FallCredit, counts_kill: bool) {
        let entity = fallen.root;
        let death_transform = self.transform.get(fallen.body).copied();
        let recap = self
            .seat_of(entity)
            .and_then(|index| self.death_recap(index, fallen.killer));
        self.bury_seat(
            entity,
            credit.killer_team.filter(|_| credit.killer != Some(entity)),
            fallen.respawn_elapsed,
        );
        if let Some(index) = self.seat_of(entity) {
            self.seats[index].death_recap = recap;
        }
        self.on_hero_death_vengefulspirit(fallen, death_transform);
        if let Some(index) = credit.credited_hero.and_then(|k| self.seat_of(k))
            && counts_kill
        {
            self.seats[index].kills += 1;
        }
        // A hero or a courier lies dead and stands again: the one entity, all
        // match long.
        if self.seat_of(entity).is_none() && self.seat_of_courier(entity).is_none() {
            self.despawn(entity);
            assert!(!self.entities.contains(entity));
        }
    }

    /// Credits an assist to each enemy hero that hurt a fallen hero within the window before it
    /// fell, but the killer, and answers their seats as the bits of [`EventKind::Died`]'s
    /// `assists`. The fallen's ledger is spent: nothing carries into its next life.
    fn credit_assists(&mut self, fallen: Entity, killer: Option<Entity>, denied: bool) -> u16 {
        let Some(index) = self.seat_of(fallen) else {
            return 0;
        };
        if denied {
            self.seats[index].hurt_by.clear();
            return 0;
        }
        let killer_slot = killer
            .and_then(|k| self.seat_of(k))
            .map(|seat| self.seats[seat].slot);
        let helpers = self.seats[index].assisted_by(self.tick, killer_slot);
        self.seats[index].hurt_by.clear();
        let mut bits = 0u16;
        for slot in helpers {
            let Some(seat) = self.seats.iter().position(|s| s.slot == slot) else {
                continue;
            };
            self.seats[seat].assists += 1;
            assert!(
                u32::from(slot.index()) < u16::BITS,
                "a seat's bit is in an assist mask"
            );
            bits |= 1 << slot.index();
        }
        bits
    }

    /// How long a hero of `level` lies dead when it falls owing `penalty` ticks of buyback, to
    /// neutrals or not: the match's fixed respawn time where it has one, else its level's wait.
    pub(crate) fn respawn_wait_of(&self, level: u8, penalty: u32, by_neutrals: bool) -> u32 {
        self.rule_overrides
            .fixed_respawn
            .or(self
                .rules
                .fixed_respawn_ticks
                .map(dotaoss_proto::Ticks::count))
            .unwrap_or_else(|| respawn_wait(level, penalty, by_neutrals))
    }

    fn bury_seat(&mut self, entity: Entity, killer_team: Option<Team>, respawn_elapsed: u32) {
        let by_neutrals = killer_team == Some(Team::Neutral);
        let mut fallen_hero_team = None;
        for index in 0..self.seats.len() {
            if self.seats[index].unit == Some(entity) {
                let level = self.seats[index].level;
                let enemy_kill = killer_team == Some(other_side(self.seats[index].team));
                self.let_souls_go(entity);
                self.requiem_on_death(entity);
                if let Some(bag) = self.inventory.get_mut(entity) {
                    // What a body carried when it fell sells back at the full
                    // price no more (Dota: the sellback timer ends when the
                    // carrier dies).
                    bag.slots.iter_mut().flatten().for_each(|stack| {
                        stack.touched = true;
                        // Nor does a build come apart (Dota: the window ends with its carrier).
                        stack.disassemble_until = 0;
                    });
                    // ECON-07: no free TP scroll on suicide, allied deny, neutral death, or while
                    // carrying Boots of Travel 1/2.
                    let has_travel_boots = bag.held().any(|s| {
                        matches!(
                            s.id,
                            dotaoss_proto::ItemId::TRAVEL_BOOTS
                                | dotaoss_proto::ItemId::TRAVEL_BOOTS_2
                        )
                    });
                    if enemy_kill && !has_travel_boots {
                        bag.receive(ItemStack::free_scroll(self.seats[index].slot, self.tick));
                    }
                }
                self.clear_bear_sale_marks(entity);
                self.seats[index].deaths += 1;
                // This death pays what a buyback left owed; a reincarnation
                // is no death and never comes here.
                let penalty = std::mem::take(&mut self.seats[index].buyback.respawn_penalty);
                // A match or map with a fixed respawn time keeps it whatever a buyback
                // left owing: buyback is there as anywhere, a bought-back hero rises where any
                // respawn raises it, and its penalty is paid and forgotten.
                let wait = self.respawn_wait_of(level, penalty, by_neutrals);
                if self.rules.respawn_where_fell {
                    self.seats[index].respawn_spot = RespawnSpot {
                        at: self.pos(entity),
                        waited: 0,
                    };
                }
                if let Some(at) = self.pos(entity) {
                    let (base_day, base_night) = self.def.get(entity).map_or(
                        (rules::HERO_DAY_VISION, rules::HERO_NIGHT_VISION),
                        |crate::game::Def(def, _)| (def.day_vision, def.night_vision),
                    );
                    let was_night = self.time_of_day().night;
                    let live = self.stats.get(entity).map(|stats| stats.vision.to_int());
                    let day_radius = if was_night {
                        base_day
                    } else {
                        live.unwrap_or(base_day)
                    };
                    let night_radius = if was_night {
                        live.unwrap_or(base_night)
                    } else {
                        base_night
                    };
                    if day_radius > 0 || night_radius > 0 {
                        self.add_death_vision(
                            self.seats[index].team,
                            at,
                            day_radius,
                            night_radius,
                            rules::HERO_DEATH_VISION_TICKS,
                        );
                    }
                }
                let (wait, dirge_triggered) = self.adjust_respawn_ceaseless_dirge(
                    entity,
                    index,
                    wait.saturating_sub(respawn_elapsed).max(1),
                );
                self.lay_hero_down(index, wait);
                if dirge_triggered {
                    self.mark_ceaseless_dirge_pending(entity, wait);
                }
                fallen_hero_team = Some(self.seats[index].team);
            }
            if self.seats[index].courier == Some(entity) {
                // What a courier carried when it fell sells back at the full
                // price no more, as a hero's, nor does a build come apart.
                if let Some(bag) = self.inventory.get_mut(entity) {
                    bag.slots.iter_mut().flatten().for_each(|stack| {
                        stack.touched = true;
                        stack.disassemble_until = 0;
                    });
                }
                let wait = rules::courier_respawn_ticks(self.courier_effective_level(index));
                self.lay_courier_down(index, wait);
            }
        }
        let death_limit = self
            .rule_overrides
            .death_limit
            .unwrap_or(self.rules.death_limit);
        if let Some(team) = fallen_hero_team
            && !self.rules.simultaneous_end
            && death_limit > 0
            && self.winner.is_none()
        {
            // A hero a cheat created dies at no cost to its side.
            let deaths = self
                .seats
                .iter()
                .filter(|seat| seat.team == team && !seat.created)
                .map(|seat| u32::from(seat.deaths))
                .sum::<u32>();
            if deaths >= u32::from(death_limit) {
                self.winner = Some(other_side(team));
            }
        }
    }

    fn finish_map2_tick(&mut self, tower_losses: [bool; 2]) {
        if !self.rules.simultaneous_end || self.winner.is_some() {
            return;
        }
        let deaths = |team| {
            self.seats
                .iter()
                .filter(|seat| seat.team == team && !seat.created)
                .fold(0u16, |total, seat| total.saturating_add(seat.deaths))
        };
        let death_limit = self
            .rule_overrides
            .death_limit
            .unwrap_or(self.rules.death_limit);
        let lost = [
            (self.rules.tower_ends_it && tower_losses[0])
                || (death_limit > 0 && deaths(Team::Radiant) >= death_limit),
            (self.rules.tower_ends_it && tower_losses[1])
                || (death_limit > 0 && deaths(Team::Dire) >= death_limit),
        ];
        self.winner = match lost {
            [true, true] => Some(Team::Neutral),
            [true, false] => Some(Team::Dire),
            [false, true] => Some(Team::Radiant),
            [false, false] => None,
        };
    }

    /// Finalizes a hero death when Vampiric Spirit's Wraith Delay expires, crediting the original
    /// killer and bypassing Reincarnation / Aegis / Wraith Delay ("Cannot reincarnate after being a Wraith").
    ///
    /// A linked body falls with its whole group: Wraith Delay on any Meepo ends in every
    /// Meepo's death, for one kill.
    pub(crate) fn bury_wraith_expired(
        &mut self,
        entity: Entity,
        killer: Option<Entity>,
        duration: u32,
    ) {
        if !self.entities.contains(entity) {
            return;
        }
        if let Some(hp) = self.health.get_mut(entity) {
            hp.hp = Fixed::ZERO;
        }
        let fallen = vec![(entity, killer)];
        self.avenge(&fallen);
        let prepared = self.prepare_specialist_deaths(fallen);
        let mut events = Vec::new();
        for mut fallen in prepared.reports {
            fallen.respawn_elapsed = duration;
            if !self.entities.contains(fallen.root) {
                continue;
            }
            let killer = fallen.killer.map(|unit| self.killer(unit));
            let told = self.told_of_fall(fallen.root, killer);
            self.refresh_glyph_for(fallen.root);
            self.bury_entity(&fallen, killer, told, &[], &mut events);
        }
        self.retire(prepared.retired);
        self.finish_falls([false; 2], [false; 2], false, &mut events);
        self.events.extend(events);
    }

    /// Settles a body whose time ran out ([`DeathCause::Expired`]): no bounty, no kill credit
    /// and no announcement. A Tempest Double hands what it cast to its main hero first, so its
    /// Magnetic Fields, Spark Wraiths and Fluxes run their course.
    pub(crate) fn bury_expired(&mut self, fallen: FallenBody) {
        debug_assert_eq!(fallen.cause, DeathCause::Expired);
        self.preserve_tempest_double_spells(&fallen);
        self.carry_fights_on(fallen.body);
        self.despawn(fallen.body);
    }

    fn preserve_tempest_double_spells(&mut self, fallen: &FallenBody) {
        if let Some(HeroBodyRole::TempestDouble { main, .. }) = fallen.role
            && self.entities.contains(main)
        {
            self.hand_double_spells_to(fallen.body, main);
        }
    }

    pub(crate) fn map2_finished(&self) -> bool {
        self.rules.simultaneous_end && self.winner.is_some()
    }

    pub(super) fn attributed_combat_seat(&self, killer: Killer) -> Option<usize> {
        let owner = killer.combat_owner?;
        self.seats.iter().position(|seat| seat.slot == owner)
    }

    pub(super) fn killer(&self, entity: Entity) -> Killer {
        let attribution = self
            .entities
            .death_attribution(entity)
            .unwrap_or_else(|| self.death_attribution(entity));
        Killer {
            entity,
            team: attribution.team,
            kind: attribution.kind,
            owner: attribution.owner,
            combat_owner: attribution.combat_owner,
        }
    }

    /// Detaches `unit` from its neutral camp home (if any) when captured or converted by
    /// `controller`, clearing any wild Tornado it summoned and awarding Madstone once if `unit`'s
    /// departure clears the last member of that camp.
    pub(crate) fn depart_camp_on_capture(&mut self, controller: Entity, unit: Entity) {
        let camp = self.camp_home.remove(unit).and_then(|home| home.camp);
        self.neutral_ai.remove(unit);
        if camp.is_some() {
            self.clear_caster_tornados(unit);
        }
        if let Some(camp) = camp.filter(|_| self.neutral_crafting.enabled) {
            let credit = self.camp_kill_credit(self.killer(controller), self.pos(unit));
            self.award_cleared_camps(&[(camp, credit)]);
        }
    }
}

/// The killer's attribution before burial can remove its component rows.
#[derive(Clone, Copy)]
pub(super) struct Killer {
    pub(super) entity: Entity,
    pub(super) team: Option<Team>,
    pub(super) kind: Option<UnitKind>,
    pub(super) owner: Option<dotaoss_proto::SlotId>,
    combat_owner: Option<dotaoss_proto::SlotId>,
}

/// Who one fall is credited to, worked out once before any of it is settled.
pub(super) struct FallCredit {
    scythe: Option<(Entity, u8)>,
    attribution: Option<Killer>,
    credited_hero: Option<Entity>,
    killer_team: Option<Team>,
    pub(super) killer: Option<Entity>,
}

impl FallCredit {
    /// The credited hero, or else whoever dealt the blow.
    fn slayer(&self) -> Option<Entity> {
        self.credited_hero.or(self.killer)
    }
}

/// Who learns of one fall.
#[derive(Clone, Copy)]
struct Told {
    /// The sides told it fell.
    fall: EventVisibility,
    /// The sides told who brought it down.
    killer: EventVisibility,
}

/// Counts a neutral camp's fall once, keeping the first credit any of its creeps gave.
fn note_camp_kill(
    kills: &mut Vec<(u8, Option<CampKillCredit>)>,
    (camp, credit): (u8, Option<CampKillCredit>),
) {
    match kills.iter_mut().find(|(held, _)| *held == camp) {
        Some(entry) if entry.1.is_none() => entry.1 = credit,
        Some(_) => {}
        None => kills.push((camp, credit)),
    }
}

/// The side that is not this one.
pub(super) fn other_side(team: Team) -> Team {
    match team {
        Team::Radiant => Team::Dire,
        Team::Dire => Team::Radiant,
        Team::Neutral | Team::Demo => Team::Neutral,
    }
}
