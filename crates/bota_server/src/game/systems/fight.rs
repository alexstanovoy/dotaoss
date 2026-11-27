//! Who stands and who is in reach, telling of blows, and clearing away what
//! has fallen.

use bota_core::{MAP2_ID, kind_def, respawn_wait, rules};
use bota_proto::{EventKind, Fixed, Team, UnitKind, Vec2};

use crate::game::{
    Entity, Event, EventVisibility, ItemStack, Landed, Missed, RespawnSpot, UnitOrder, World,
    wire_id,
};

use super::neutral_crafting::CampKillCredit;

impl World {
    /// An instant kill by HP removal: no damage, mitigation or damage
    /// reactions, with the ordinary death and bounty path still credited.
    pub(crate) fn kill_by_hp_removal(&mut self, source: Entity, target: Entity) {
        self.kill_by_hp_removal_from(Some(source), target);
    }

    pub(crate) fn kill_by_hp_removal_from(&mut self, source: Option<Entity>, target: Entity) {
        let target = self.nothl_soul_of_body(target).unwrap_or(target);
        if !self.alive(target) {
            return;
        }
        self.health
            .get_mut(target)
            .expect("a living unit has health")
            .hp = Fixed::ZERO;
        let fallen = vec![(target, source)];
        self.avenge(&fallen);
        let mut events = Vec::new();
        self.bury(fallen, &mut events);
        self.events.extend(events);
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
            bota_core::rules::units(bota_core::rules::WARD_MELEE_RANGE_BONUS)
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
    pub fn tell_of(&self, felt: &[Landed], events: &mut Vec<Event>) {
        for blow in felt {
            // Loot has attack health internally, but is not a unit on the wire.
            if self.loot.get(blow.target).is_some() {
                continue;
            }
            events.push(Event::Fact {
                kind: EventKind::Damaged {
                    source: blow.source.map(wire_id),
                    target: wire_id(blow.target),
                    amount: blow.amount,
                    kind: blow.kind,
                    inflictor: blow.inflictor,
                    removal: blow.removal,
                    critical: blow.critical,
                },
                visible_to: self.who_may_know(blow.target, None),
                gold_hidden_from: None,
                source_told_to: self.who_may_name(blow.source),
            });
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
        for follower in self.entities.iter().collect::<Vec<_>>() {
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
    }

    /// Clears away what has fallen and tells who may know.
    pub fn bury(&mut self, fallen: Vec<(Entity, Option<Entity>)>, events: &mut Vec<Event>) {
        self.settle_bear_falls(&fallen);
        let prepared = self.prepare_specialist_deaths(fallen);
        self.bury_reported(prepared.reports, events);
        // Keep the retired bodies available as credited damage sources until settlement ends.
        for body in prepared.retired {
            self.despawn(body);
        }
    }

    fn bury_reported(&mut self, fallen: Vec<(Entity, Option<Entity>)>, events: &mut Vec<Event>) {
        // A killer can fall in the same batch. Capture its attribution and who saw each
        // fall while all the participants still have their component rows.
        let falls: Vec<_> = fallen
            .into_iter()
            .map(|(entity, killer)| {
                let killer = killer.map(|unit| self.killer(unit));
                let told = self.told_of_fall(entity, killer);
                let camp = self
                    .camp_home
                    .get(entity)
                    .and_then(|home| home.camp)
                    .filter(|_| self.neutral_crafting.enabled)
                    .map(|camp| {
                        (
                            camp,
                            killer.and_then(|killer| self.camp_kill_credit(killer)),
                        )
                    });
                (entity, killer, told, camp)
            })
            .collect();
        let mut structure_fell = false;
        let mut tower_losses = [false; 2];
        let mut barracks_losses = [false; 2];
        let mut neutral_camp_kills: Vec<(u8, Option<CampKillCredit>)> = Vec::new();
        for (entity, killer, told, camp) in falls {
            if !self.entities.contains(entity) {
                continue;
            }
            let killer_entity = killer.map(|killer| killer.entity);
            self.remember_supernova_killer(entity, killer_entity);
            if self.bury_ground_item(entity, killer, events) {
                continue;
            }
            if self.begin_reincarnation(entity)
                || self.try_skeleton_respawn_or_wraith_delay(entity, killer_entity)
            {
                continue;
            }
            if let Some((camp, credit)) = camp {
                if let Some(entry) = neutral_camp_kills.iter_mut().find(|(c, _)| *c == camp) {
                    if entry.1.is_none() {
                        entry.1 = credit;
                    }
                } else {
                    neutral_camp_kills.push((camp, credit));
                }
            }
            self.refresh_glyph_for(entity);
            if let Some((kind, side)) = self.bury_entity(entity, killer, told, events) {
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
            structure_fell |= self.bury_entity(ancient, None, told, events).is_some();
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
        if self.map.id != MAP2_ID {
            return None;
        }
        let loser = match self.winner? {
            Team::Radiant => Team::Dire,
            Team::Dire => Team::Radiant,
            Team::Neutral => return None,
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
        if bota_core::item_def(loot.0.id).is_some_and(|def| def.public_loot) {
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
        self.carry_fights_on(entity);
        self.despawn(entity);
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
        entity: Entity,
        killer: Option<Killer>,
        told: Told,
        events: &mut Vec<Event>,
    ) -> Option<(UnitKind, Team)> {
        assert!(self.entities.contains(entity));
        let scythe = self.reapers_scythe_override(entity);
        let curse_killer = self.winters_curse_override(entity);
        let replacement = scythe.map(|(necro, _)| necro).or(curse_killer);
        let attribution = match (replacement, killer) {
            (Some(unit), Some(saved)) if unit == saved.entity => Some(saved),
            (Some(unit), _) => Some(self.killer(unit)),
            (None, saved) => saved,
        };
        let credited_hero = self.credited_hero(entity, attribution);
        let was_broken = self.broken(entity);
        let killer_team = attribution.and_then(|killer| killer.team);
        let killer = attribution.map(|killer| killer.entity);
        self.award_terrors(entity, credited_hero.or(killer));
        self.on_unit_death_legion_commander(entity);
        self.on_unit_death_drow_ranger(entity);
        self.on_hero_death_muerta(entity, credited_hero.or(killer));
        if let Some(k) = credited_hero.or(killer) {
            self.on_kill_goblins_greed(k, entity);
        }
        self.on_unit_death_windrunner(entity);
        self.on_unit_death_life_stealer(entity, killer);
        self.on_death_sand_king(entity);
        self.on_hero_death_silencer(entity, credited_hero.or(killer));
        self.teardown_unit_combat_state(entity, crate::game::TeardownReason::Death);
        self.drop_rapiers_on_death(entity);
        self.on_death_maledict_spread(entity);
        self.on_death_drop_gem(entity);
        self.shatter_crystal_clone(entity);
        self.carry_fights_on(entity);
        self.death_throes(entity, was_broken);
        self.bury_lair(entity, killer_team);
        self.bury_tormentor(entity, killer_team);
        self.feed_flesh_heaps(entity, credited_hero);
        self.feed_death_charges(entity);
        // Necromastery follows the physical OnDeath attacker; Flesh Heap follows credit.
        self.feed_souls(entity, killer);
        if let Some(k) = killer {
            self.clear_battle_hunger_on_kill(k);
            self.on_kill_slugger(k, entity);
            self.on_kill_marci(k, entity);
        }
        self.on_death_necrophos(entity, killer, scythe);
        self.on_death_sniper(entity, killer);
        self.on_unit_death_wraith_king(entity, attribution);
        self.on_death_lich(entity, killer);
        self.on_unit_death_mars(entity);
        self.on_death_undying(entity);
        self.on_unit_death_warlock(entity);
        self.on_unit_death_bloodseeker(entity, killer);
        self.on_death_underlord(entity);
        self.on_death_ember_spirit(entity, killer);
        self.on_unit_death_broodmother(entity, killer);
        self.on_unit_death_kotl(entity);
        self.on_unit_death_elder_titan(entity);
        self.on_hero_death_ringmaster(entity);
        let kind = self.kind.get(entity).copied();
        let side = self.team.get(entity).copied();
        let denied = killer_team.is_some_and(|team| Some(team) == side);
        let (paid, awards) = self.pay_for_report(entity, attribution, events);
        let assists = self.credit_assists(entity, credited_hero.or(killer));
        self.on_hero_death_lion(entity, credited_hero, killer, assists);
        self.on_hero_death_item_wave_b(entity, credited_hero, killer, assists);
        self.on_hero_death_tidehunter(entity, credited_hero, killer);
        self.on_hero_death_slark(entity, credited_hero.or(killer));
        self.on_hero_death_phantom_assassin(entity, credited_hero.or(killer));
        self.wave5a.clear_for(entity);
        self.on_hero_death_storm_spirit(entity, credited_hero.or(killer), assists);
        self.on_hero_death_neutral(entity, credited_hero, assists);
        events.push(Event::Fact {
            kind: EventKind::Died {
                unit: wire_id(entity),
                killer: killer.map(wire_id),
                denied,
                gold: 0,
                bounty: Some(paid),
                assists,
                awards: awards.map(Box::new),
                credited_hero: credited_hero.map(|hero| Box::new(wire_id(hero))),
            },
            visible_to: told.fall,
            gold_hidden_from: if self.seat_of(entity).is_some() {
                None
            } else {
                // NPC kills still award private team income. Without a playing-side
                // killer (an environmental or neutral kill), the fallen side earns none.
                killer_team
                    .filter(|team| *team != Team::Neutral)
                    .map(other_side)
                    .or(side)
            },
            source_told_to: told.killer,
        });
        let structure = kind.zip(side).filter(|(kind, _)| kind_def(*kind).structure);
        if let Some((kind, side)) = structure {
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
            if self.map.id != MAP2_ID
                && self.winner.is_none()
                && (kind == UnitKind::Ancient
                    || (self.map.tower_ends_it && kind == UnitKind::Tower))
            {
                self.winner = Some(other_side(side));
            }
        }
        let death_transform = self.transform.get(entity).copied();
        self.bury_seat(entity, killer_team.filter(|_| killer != Some(entity)));
        self.on_hero_death_vengefulspirit(entity, credited_hero.or(killer), death_transform);
        if let Some(index) = credited_hero.and_then(|k| self.seat_of(k))
            && kind == Some(UnitKind::Hero)
            && !denied
        {
            self.seats[index].kills += 1;
        }
        // A hero or a courier lies dead and stands again: the one entity, all
        // match long.
        if self.seat_of(entity).is_none() && self.seat_of_courier(entity).is_none() {
            self.despawn(entity);
            assert!(!self.entities.contains(entity));
        }
        structure
    }

    /// Credits an assist to each enemy hero that hurt a fallen hero within the window before it
    /// fell, but the killer, and answers their seats as the bits of [`EventKind::Died`]'s
    /// `assists`. The fallen's ledger is spent: nothing carries into its next life.
    fn credit_assists(&mut self, fallen: Entity, killer: Option<Entity>) -> u16 {
        let Some(index) = self.seat_of(fallen) else {
            return 0;
        };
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
                u32::from(slot.0) < u16::BITS,
                "a seat's bit is in an assist mask"
            );
            bits |= 1 << slot.0;
        }
        bits
    }

    fn bury_seat(&mut self, entity: Entity, killer_team: Option<Team>) {
        // A death credited to another playing unit grants a scroll. A neutral kill
        // gives the hero at least the neutral respawn delay.
        let scroll_due = matches!(killer_team, Some(Team::Radiant | Team::Dire));
        let by_neutrals = killer_team == Some(Team::Neutral);
        let mut fallen_hero_team = None;
        for index in 0..self.seats.len() {
            if self.seats[index].unit == Some(entity) {
                let level = self.seats[index].level;
                self.let_souls_go(entity);
                self.requiem_on_death(entity);
                if let Some(bag) = self.inventory.get_mut(entity) {
                    // What a body carried when it fell sells back at the full
                    // price no more (Dota: the sellback timer ends when the
                    // carrier dies).
                    bag.slots.iter_mut().flatten().for_each(|stack| {
                        stack.touched = true;
                        stack.for_sale = false;
                        // Nor does a build come apart (Dota: the window ends with its carrier).
                        stack.disassemble_until = 0;
                    });
                    if scroll_due {
                        // A town portal slot full to the byte keeps what it has.
                        bag.receive(ItemStack::free_scroll(self.seats[index].slot, self.tick));
                    }
                }
                let owner_slot = self.seats[index].slot;
                for stack in self.seats[index].stash.slots.iter_mut().flatten() {
                    if stack.owner == owner_slot {
                        stack.for_sale = false;
                    }
                }
                if let Some(courier) = self.seats[index].courier
                    && let Some(bag) = self.inventory.get_mut(courier)
                {
                    for stack in bag.slots.iter_mut().flatten() {
                        if stack.owner == owner_slot {
                            stack.for_sale = false;
                        }
                    }
                }
                self.seats[index].deaths += 1;
                // This death pays what a buyback left owed; a reincarnation
                // is no death and never comes here.
                let penalty = std::mem::take(&mut self.seats[index].buyback.respawn_penalty);
                // A match or map with a fixed respawn time keeps it whatever a buyback
                // left owing: buyback is there as anywhere, a bought-back hero rises where any
                // respawn raises it, and its penalty is paid and forgotten.
                let wait = self
                    .rule_overrides
                    .fixed_respawn
                    .or(self.map.fixed_respawn_ticks)
                    .unwrap_or_else(|| respawn_wait(level, penalty, by_neutrals));
                if self.map.respawn_where_fell {
                    self.seats[index].respawn_spot = RespawnSpot {
                        at: self.pos(entity),
                        waited: 0,
                    };
                }
                if let Some(at) = self.pos(entity) {
                    let vision = self.stats.get(entity).map_or_else(
                        || {
                            if self.time_of_day().night {
                                rules::HERO_NIGHT_VISION
                            } else {
                                rules::HERO_DAY_VISION
                            }
                        },
                        |stats| stats.vision.to_int(),
                    );
                    if vision > 0 {
                        self.add_ground_fow_viewer(
                            self.seats[index].team,
                            at,
                            vision,
                            rules::HERO_DEATH_VISION_TICKS,
                        );
                    }
                }
                let (wait, dirge_triggered) =
                    self.adjust_respawn_ceaseless_dirge(entity, index, wait);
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
                let wait = rules::courier_respawn_ticks(self.seats[index].level);
                self.lay_courier_down(index, wait);
            }
        }
        let death_limit = self
            .rule_overrides
            .death_limit
            .unwrap_or(self.map.death_limit);
        if let Some(team) = fallen_hero_team
            && self.map.id != MAP2_ID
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
        if self.map.id != MAP2_ID || self.winner.is_some() {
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
            .unwrap_or(self.map.death_limit);
        let lost = [
            (self.map.tower_ends_it && tower_losses[0])
                || (death_limit > 0 && deaths(Team::Radiant) >= death_limit),
            (self.map.tower_ends_it && tower_losses[1])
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
    pub(crate) fn bury_wraith_expired(&mut self, entity: Entity, killer: Option<Entity>) {
        if !self.entities.contains(entity) {
            return;
        }
        if let Some(hp) = self.health.get_mut(entity) {
            hp.hp = Fixed::ZERO;
        }
        let fallen = [(entity, killer)];
        self.avenge(&fallen);
        let killer = killer.map(|unit| self.killer(unit));
        let told = self.told_of_fall(entity, killer);
        self.refresh_glyph_for(entity);
        let mut events = Vec::new();
        self.bury_entity(entity, killer, told, &mut events);
        self.events.extend(events);
    }

    pub(crate) fn map2_finished(&self) -> bool {
        self.map.id == MAP2_ID && self.winner.is_some()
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
}

/// The killer's attribution before burial can remove its component rows.
#[derive(Clone, Copy)]
pub(super) struct Killer {
    pub(super) entity: Entity,
    pub(super) team: Option<Team>,
    pub(super) kind: Option<UnitKind>,
    pub(super) owner: Option<bota_proto::SlotId>,
    combat_owner: Option<bota_proto::SlotId>,
}

/// Who learns of one fall.
#[derive(Clone, Copy)]
struct Told {
    /// The sides told it fell.
    fall: EventVisibility,
    /// The sides told who brought it down.
    killer: EventVisibility,
}

/// The side that is not this one.
pub(super) fn other_side(team: Team) -> Team {
    match team {
        Team::Radiant => Team::Dire,
        Team::Dire => Team::Radiant,
        Team::Neutral => Team::Neutral,
    }
}
