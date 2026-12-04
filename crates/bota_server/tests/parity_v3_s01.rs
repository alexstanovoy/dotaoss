//! Gameplay regressions against Dota 7.42a build 6997 and bota's simulation contract.

mod common;
mod pv3_w3;

use std::time::Duration;

use bota_core::{DOTA_ID, NeutralAbility, NeutralKind, item_by_key, map_of, rosters_of, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, Fixed, HeroId, Inflictor, ItemId,
    ItemSlot, Order, OutgoingOrder, ReplayRecord, ServerMsg, SlotId, StatusFlags, Target, Team,
    UnitKind, UnitView, Vec2, WorldView,
};
use bota_replay::{project::TeamProjector, reader::ReplayPlayer, writer::ReplayWriter};
use bota_server::{game::OrderDelay, local::LocalMatch};

const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

fn has_status(unit: &UnitView, flag: u32) -> bool {
    unit.statuses.bits & flag != 0
}

struct Match {
    game: LocalMatch,
    views: Vec<WorldView>,
    events: Vec<Vec<EventKind>>,
}

impl Match {
    fn new(picks: &[(Team, HeroId)], seed: u8) -> Self {
        Self::start(picks, seed, LocalMatch::new)
    }

    fn start(
        picks: &[(Team, HeroId)],
        seed: u8,
        start: impl FnOnce(
            &bota_server::game::MatchConfig,
            &[OrderDelay],
        )
            -> Result<(LocalMatch, Vec<Vec<ServerMsg>>), bota_server::local::LocalError>,
    ) -> Self {
        let teams: Vec<_> = picks.iter().map(|&(team, _)| team).collect();
        let mut config = common::match_config(DOTA_ID, &teams);
        for (pick, &(_, hero)) in config.picks.iter_mut().zip(picks) {
            pick.hero = hero;
        }
        config.master_key = [seed; 32];
        config.immortal_heroes = false;
        let (game, streams) =
            start(&config, &vec![OrderDelay::NONE; picks.len()]).expect("match starts");
        let mut fixture = Self {
            game,
            views: vec![WorldView::default(); picks.len()],
            events: vec![Vec::new(); picks.len()],
        };
        fixture.record(streams);
        fixture.cheat(0, Cheat::CreepSpawning { on: false });
        fixture
    }

    fn record(&mut self, streams: Vec<Vec<ServerMsg>>) {
        for (seat, stream) in streams.into_iter().enumerate() {
            for message in stream {
                match message {
                    ServerMsg::Snapshot { view } => self.views[seat] = view,
                    ServerMsg::Events { events, .. } => self.events[seat].extend(events),
                    ServerMsg::OrderRejected { reason, .. } => {
                        panic!("fixture: seat {seat} order rejected with {reason:?}");
                    }
                    _ => {}
                }
            }
        }
    }

    fn issue(&mut self, seat: usize, unit: Option<EntityId>, order: Order) {
        self.issue_together(&[(seat, unit, order)]);
    }

    fn issue_together(&mut self, commands: &[(usize, Option<EntityId>, Order)]) {
        let tick = self.game.tick();
        let outgoing: Vec<_> = commands
            .iter()
            .map(|&(_, unit, order)| OutgoingOrder {
                seq: tick,
                seen: tick,
                unit,
                order,
                queue: false,
            })
            .collect();
        let mut orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
        for (&(seat, _, _), order) in commands.iter().zip(&outgoing) {
            orders[seat] = std::slice::from_ref(order);
        }
        let streams = self.game.step(&orders).expect("order steps the match");
        for &(seat, unit, order) in commands {
            let refusal = streams[seat].iter().find_map(|message| match message {
                ServerMsg::OrderRejected { reason, .. } => Some(reason),
                _ => None,
            });
            assert_eq!(
                refusal, None,
                "fixture rejected {order:?} from seat {seat}, unit {unit:?}"
            );
        }
        self.record(streams);
    }

    fn cheat(&mut self, seat: usize, cheat: Cheat) {
        self.issue(seat, None, Order::Cheat { cheat });
    }

    fn place(&mut self, seat: usize, at: Vec2) {
        self.cheat(seat, Cheat::Teleport { at });
        self.issue(
            seat,
            None,
            Order::Move {
                target: Target::None,
            },
        );
    }

    fn advance(&mut self, ticks: u32) {
        let orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
        for _ in 0..ticks {
            let streams = self.game.step(&orders).expect("idle step");
            self.record(streams);
        }
    }

    fn until(&mut self, ticks: u32, ready: impl Fn(&Self) -> bool) {
        for _ in 0..ticks {
            if ready(self) {
                return;
            }
            self.advance(1);
        }
        assert!(
            ready(self),
            "fixture condition did not occur within {ticks} ticks"
        );
    }

    fn hero_as_seen_by(&self, viewer: usize, owner: usize) -> Option<&UnitView> {
        let owner = SlotId(u8::try_from(owner).expect("seat slot"));
        self.views[viewer]
            .units
            .iter()
            .find(|unit| unit.kind == UnitKind::Hero && unit.owner == Some(owner))
    }

    fn hero(&self, seat: usize) -> &UnitView {
        self.hero_as_seen_by(seat, seat).expect("own hero in view")
    }

    fn ability_slot(&self, seat: usize, ability: AbilityId) -> AbilitySlot {
        let slot = self
            .hero(seat)
            .abilities
            .iter()
            .position(|known| known.id == ability)
            .unwrap_or_else(|| panic!("fixture: seat {seat} has no {ability:?}"));
        AbilitySlot(u8::try_from(slot).expect("ability slot"))
    }

    fn learn(&mut self, seat: usize, ability: AbilityId) {
        self.cheat(
            seat,
            Cheat::LearnAbility {
                slot: self.ability_slot(seat, ability).0,
            },
        );
    }

    fn cast(&mut self, seat: usize, ability: AbilityId, target: Target) {
        self.issue(
            seat,
            None,
            Order::Cast {
                slot: self.ability_slot(seat, ability),
                target,
            },
        );
    }

    fn give(&mut self, seat: usize, item: ItemId) {
        self.cheat(seat, Cheat::Item { item });
    }

    fn use_order(&self, seat: usize, item: ItemId, target: Target) -> Order {
        let slot = self
            .hero(seat)
            .items
            .iter()
            .position(|held| held.as_ref().is_some_and(|entry| entry.id == item))
            .expect("fixture item equipped");
        Order::Use {
            slot: ItemSlot(u8::try_from(slot).expect("item slot")),
            target,
        }
    }

    fn use_item(&mut self, seat: usize, item: ItemId, target: Target) {
        self.issue(seat, None, self.use_order(seat, item, target));
    }

    fn charges(&self, seat: usize, item: ItemId) -> u8 {
        self.hero(seat)
            .items
            .iter()
            .flatten()
            .find(|held| held.id == item)
            .expect("charged item equipped")
            .charges
            .expect("item charges in own view")
    }

    fn dominate_neutral(&mut self, kind: NeutralKind) -> EntityId {
        self.cheat(0, Cheat::SpawnNeutrals);
        let mut nearby = None;
        for camp in map_of(DOTA_ID)
            .camps
            .iter()
            .filter(|camp| rosters_of(camp).any(|(_, roster)| roster.creeps.contains(&kind)))
        {
            self.place(0, camp.pos);
            let hero_pos = self.hero(0).pos;
            nearby = self.views[0]
                .units
                .iter()
                .filter(|unit| unit.neutral_creep == Some(kind.id()))
                .min_by_key(|unit| unit.pos.distance_squared(hero_pos))
                .filter(|unit| unit.pos.within(hero_pos, Fixed::from_int(600)))
                .map(|unit| unit.id);
            if nearby.is_some() {
                break;
            }
        }
        let creep = nearby.unwrap_or_else(|| panic!("fixture did not find {kind:?} in any camp"));
        let helm = item_by_key("item_helm_of_the_dominator").expect("Dominator item ID");
        self.give(0, helm);
        self.use_item(0, helm, Target::Unit(creep));
        self.until(35, |game| {
            game.views[0]
                .unit(creep)
                .is_some_and(|unit| unit.team == Team::Radiant)
        });
        self.issue(
            0,
            Some(creep),
            Order::Cheat {
                cheat: Cheat::Teleport { at: ARENA },
            },
        );
        self.issue(
            0,
            Some(creep),
            Order::Move {
                target: Target::None,
            },
        );
        creep
    }

    fn cast_neutral(&mut self, creep: EntityId, ability: NeutralAbility, target: Target) {
        let slot = self.views[0]
            .unit(creep)
            .expect("controlled creep")
            .abilities
            .iter()
            .position(|entry| entry.id == ability.id())
            .expect("neutral ability slot");
        self.issue(
            0,
            Some(creep),
            Order::Cast {
                slot: AbilitySlot(u8::try_from(slot).expect("neutral ability slot")),
                target,
            },
        );
    }

    fn damage_targets(
        &self,
        seat: usize,
        ability: AbilityId,
    ) -> impl Iterator<Item = EntityId> + '_ {
        self.events[seat]
            .iter()
            .filter_map(move |event| match event {
                EventKind::Damaged {
                    target,
                    inflictor: Some(Inflictor::Ability(reported)),
                    ..
                } if *reported == ability => Some(*target),
                _ => None,
            })
    }
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn wrath_of_nature_damages_visible_targets_past_its_sixteenth_hit() {
    let mut game = Match::new(
        &[(Team::Radiant, HeroId::FURION), (Team::Dire, HeroId::AXE)],
        7,
    );
    game.cheat(0, Cheat::AllVision { on: true });
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(550, 0));
    game.learn(0, AbilityId::WRATH_OF_NATURE);
    for dy in [-320, -160, 0, 160, 320] {
        game.cheat(
            0,
            Cheat::CreateCreeps {
                enemy: true,
                at: ARENA + Vec2::from_ints(550, dy),
            },
        );
    }
    let creeps: Vec<_> = game.views[0]
        .units
        .iter()
        .filter(|unit| {
            unit.team == Team::Dire
                && matches!(
                    unit.kind,
                    UnitKind::CreepMelee | UnitKind::CreepFlagbearer | UnitKind::CreepRanged
                )
        })
        .map(|unit| unit.id)
        .collect();
    assert!(
        creeps.len() >= 18,
        "fixture: at least 18 visible creeps, got {}",
        creeps.len()
    );

    game.cast(0, AbilityId::WRATH_OF_NATURE, Target::Pos(ARENA));
    game.advance(150);
    let hit: std::collections::BTreeSet<_> =
        game.damage_targets(0, AbilityId::WRATH_OF_NATURE).collect();
    let axe = game.hero_as_seen_by(0, 1).expect("Axe visible").id;
    let eligible: std::collections::BTreeSet<_> = creeps.iter().copied().chain([axe]).collect();
    assert_eq!(
        hit,
        eligible,
        "Wrath of Nature must hit every visible enemy (7.37: damage stops growing past the 16th bounce, the chain does not), got {} of {}",
        hit.len(),
        eligible.len()
    );
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn wrath_of_nature_breaks_equal_distance_ties_by_match_seed() {
    fn first_target(seed: u8) -> (usize, usize) {
        let mut game = Match::new(
            &[
                (Team::Radiant, HeroId::FURION),
                (Team::Dire, HeroId::AXE),
                (Team::Dire, HeroId::SVEN),
            ],
            seed,
        );
        game.cheat(0, Cheat::AllVision { on: true });
        game.place(0, ARENA);
        game.place(1, Vec2::from_ints(15528, 15304));
        game.place(2, Vec2::from_ints(15578, 15160));
        game.learn(0, AbilityId::WRATH_OF_NATURE);
        game.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
        let earlier = game.hero_as_seen_by(0, 1).expect("Axe visible").pos;
        let later = game.hero_as_seen_by(0, 2).expect("Sven visible").pos;
        // Teleport clearance may put a body on an odd fixed-point coordinate.
        // Match the low bits so their exact midpoint is representable.
        let adjustment = Vec2 {
            x: Fixed {
                raw: (earlier.x.raw ^ later.x.raw) & 1,
            },
            y: Fixed {
                raw: (earlier.y.raw ^ later.y.raw) & 1,
            },
        };
        if adjustment != Vec2::ZERO {
            game.place(2, later + adjustment);
        }
        let earlier = game.hero_as_seen_by(0, 1).expect("Axe visible");
        let later = game.hero_as_seen_by(0, 2).expect("Sven visible");
        let aim = earlier.pos + (later.pos - earlier.pos) * Fixed::from_ratio(1, 2);
        assert_eq!(
            earlier.pos.distance_squared(aim),
            later.pos.distance_squared(aim),
            "fixture: initial Wrath targets must be equidistant, with Axe at {:?}, Sven at {:?}, aim {aim:?}",
            earlier.pos,
            later.pos
        );
        let candidates = [earlier.id, later.id];

        game.cast(0, AbilityId::WRATH_OF_NATURE, Target::Pos(aim));
        game.advance(35);
        let hits: Vec<_> = game.damage_targets(0, AbilityId::WRATH_OF_NATURE).collect();
        let first = hits.first().expect("fixture: Wrath hit an enemy");
        let index = candidates
            .iter()
            .position(|id| id == first)
            .expect("fixture: Wrath picked a hero");
        (index, hits.len())
    }

    let mut wins = [0; 2];
    for seed in 1..=8 {
        let (first, hits) = first_target(seed);
        assert_eq!(hits, 2, "fixture: both tie candidates were hit");
        wins[first] += 1;
    }
    assert!(
        wins.into_iter().all(|count| count > 0),
        "equal-distance Wrath ties must use the match seed, got first-hit counts {wins:?} in spawn order over eight fixed seeds"
    );
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn spirit_vessel_excludes_the_same_holders_urn_from_enemy_death_charges() {
    let urn = ItemId::URN_OF_SHADOWS;
    let vessel = ItemId::SPIRIT_VESSEL;
    let charges = [[urn, vessel], [vessel, urn]].map(|items| {
        let mut game = Match::new(
            &[(Team::Radiant, HeroId::LION), (Team::Dire, HeroId::AXE)],
            7,
        );
        game.place(0, ARENA);
        game.place(1, ARENA + Vec2::from_ints(250, 0));
        for item in items {
            game.give(0, item);
            assert_eq!(game.charges(0, item), 0, "fixture: item starts empty");
        }
        let axe = game.hero_as_seen_by(0, 1).expect("Axe visible").id;
        game.cheat(
            0,
            Cheat::Destroy {
                target: Target::Unit(axe),
            },
        );
        (game.charges(0, urn), game.charges(0, vessel))
    });
    assert_eq!(
        charges,
        [(0, 2); 2],
        "only Vessel charges in either slot order"
    );
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn homing_missile_crosshair_is_visible_only_to_gyrocopters_team() {
    let mut start = None;
    let mut game = Match::start(
        &[
            (Team::Radiant, HeroId::GYROCOPTER),
            (Team::Dire, HeroId::AXE),
        ],
        7,
        |config, delays| {
            start = Some(ServerMsg::MatchStart { info: config.info() });
            LocalMatch::new_recorded(config, delays)
        },
    );
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(350, 0));
    game.learn(0, AbilityId::HOMING_MISSILE);
    let axe = game.hero_as_seen_by(0, 1).expect("Axe visible").id;
    game.cast(0, AbilityId::HOMING_MISSILE, Target::Unit(axe));
    game.advance(25);

    let crosshairs = |unit: &UnitView| {
        unit.effects
            .iter()
            .filter(|effect| effect.id == EffectId::HOMING_MISSILE)
            .count()
    };
    assert_eq!(
        crosshairs(game.hero_as_seen_by(0, 1).expect("marked Axe visible")),
        1,
        "fixture: Gyrocopter's team sees the active crosshair"
    );
    assert_eq!(
        crosshairs(game.hero(1)),
        0,
        "the victim's team must see no Homing Missile crosshair in its snapshot"
    );

    let tick = game.views[0].tick;
    let records = game.game.take_records();
    let start = start.expect("fixture match start");
    for (team, expected) in [(Team::Radiant, 1), (Team::Dire, 0)] {
        let mut projector = TeamProjector::new(team);
        let _ = projector.project_msg(&start);
        let at_tick = records.iter().find_map(|record| match record {
            ReplayRecord::Msg(message @ ServerMsg::Snapshot { view }) if view.tick <= tick => {
                match projector.project_msg(message) {
                    Some(ServerMsg::Snapshot { view }) if view.tick == tick => Some(view),
                    _ => None,
                }
            }
            _ => None,
        });
        let view = at_tick.expect("fixture records the live crosshair tick");
        let axe = view.units.iter().find(|unit| unit.hero == Some(HeroId::AXE))
            .expect("Axe is visible on the crosshair tick");
        assert_eq!(crosshairs(axe), expected, "{team:?} team's replay crosshair");
    }
}

#[test]
fn team_replay_shows_the_same_meat_hook_followthrough_stun_as_live() {
    let mut writer = ReplayWriter::buffered(None, false).expect("buffered replay writer");
    let mut game = Match::start(
        &[(Team::Radiant, HeroId::PUDGE), (Team::Dire, HeroId::AXE)],
        7,
        |config, delays| {
            writer.record(&ReplayRecord::Msg(ServerMsg::MatchStart {
                info: config.info(),
            }));
            LocalMatch::new_recorded(config, delays)
        },
    );
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(0, 650));
    game.learn(0, AbilityId::MEAT_HOOK);
    game.cast(
        0,
        AbilityId::MEAT_HOOK,
        Target::Pos(ARENA + Vec2::from_ints(450, 0)),
    );
    game.until(60, |game| has_status(game.hero(0), StatusFlags::STUNNED));
    let tick = game.views[0].tick;
    let hook_stun = |view: &WorldView| {
        let pudge = view
            .units
            .iter()
            .find(|unit| unit.hero == Some(HeroId::PUDGE))
            .expect("Pudge is visible");
        (
            has_status(pudge, StatusFlags::STUNNED),
            pudge
                .effects
                .iter()
                .any(|effect| effect.id == EffectId::HOOK_FOLLOWTHROUGH),
        )
    };
    assert_eq!(hook_stun(&game.views[0]), (true, false));
    assert_eq!(hook_stun(&game.views[1]), (false, false));
    assert!(
        game.events[0].iter().any(|event| matches!(
            event,
            EventKind::AbilityCast {
                ability: AbilityId::MEAT_HOOK,
                ..
            }
        )),
        "fixture confirms the live stun came from Meat Hook followthrough"
    );

    for record in game.game.take_records() {
        writer.record(&record);
    }
    let (stats, buffers) = writer.finish_buffered();
    assert!(!stats.truncated, "fixture wrote the complete replay");
    let bytes = buffers.expect("buffered replay").replay;
    for (team, live) in [Team::Radiant, Team::Dire].into_iter().zip(&game.views) {
        let mut replay = ReplayPlayer::from_bytes(bytes.clone());
        let mut projector = TeamProjector::new(team);
        let recorded_view = (0..60)
            .find_map(|_| {
                replay
                    .poll_elapsed(Duration::from_millis(100))
                    .iter()
                    .find_map(|message| match projector.project_msg(message) {
                        Some(ServerMsg::Snapshot { view }) if view.tick == tick => Some(view),
                        _ => None,
                    })
            })
            .unwrap_or_else(|| {
                panic!(
                    "fixture did not decode tick {tick}, replay error {:?}",
                    replay.error()
                )
            });
        pv3_w3::assert_team_view(live, &recorded_view, hook_stun);
    }
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn cold_blooded_ignores_enemy_unit_target_casts_beyond_2000_range() {
    fn counter_cooldown(distance: i32) -> u32 {
        let mut game = Match::new(
            &[
                (Team::Radiant, HeroId::FURION),
                (Team::Dire, HeroId::MEDUSA),
            ],
            7,
        );
        game.cheat(0, Cheat::AllVision { on: true });
        game.place(1, ARENA);
        game.place(0, ARENA + Vec2::from_ints(distance, 0));
        game.learn(0, AbilityId::WRATH_OF_NATURE);
        game.learn(1, AbilityId::MYSTIC_SNAKE);
        game.cheat(1, Cheat::ToggleUpgrade { scepter: false });
        let medusa = game.hero_as_seen_by(0, 1).expect("Medusa visible");
        assert_eq!(
            game.hero(0).pos.within(medusa.pos, Fixed::from_int(2000)),
            distance < 2000,
            "fixture actual cast range must be on the intended side of 2000"
        );
        let medusa = medusa.id;
        let slot = usize::from(game.ability_slot(1, AbilityId::COLD_BLOODED).0);
        assert_eq!(
            game.hero(1).abilities[slot].cooldown_left,
            0,
            "fixture counter ready"
        );
        game.cast(0, AbilityId::WRATH_OF_NATURE, Target::Unit(medusa));
        game.until(65, |game| {
            game.damage_targets(0, AbilityId::WRATH_OF_NATURE)
                .any(|target| target == medusa)
        });
        game.hero(1).abilities[slot].cooldown_left
    }

    let near = counter_cooldown(550);
    assert!(
        near > 0,
        "fixture confirms unit-target Wrath triggers Cold Blooded within range"
    );
    assert_eq!(
        counter_cooldown(2800),
        0,
        "Cold Blooded must remain ready when unit-target Wrath is cast from beyond 2000 range"
    );
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn radigull_egg_survives_the_first_illusion_attack_with_three_quarter_pips() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::TERRORBLADE),
        ],
        7,
    );
    game.cheat(0, Cheat::AllVision { on: true });
    let radigull = game.dominate_neutral(NeutralKind::Radigull);
    let pos = game.views[0]
        .unit(radigull)
        .expect("dominated Radigull")
        .pos;
    game.place(1, pos + Vec2::from_ints(330, 0));
    game.learn(1, AbilityId::CONJURE_IMAGE);
    game.cast(1, AbilityId::CONJURE_IMAGE, Target::None);
    game.until(40, |game| {
        game.views[1].units.iter().any(|unit| {
            unit.team == Team::Dire
                && unit
                    .effects
                    .iter()
                    .any(|effect| effect.id == EffectId::ILLUSION)
        })
    });
    let illusion = game.views[1]
        .units
        .iter()
        .find(|unit| {
            unit.team == Team::Dire
                && unit
                    .effects
                    .iter()
                    .any(|effect| effect.id == EffectId::ILLUSION)
        })
        .expect("Terrorblade illusion")
        .id;
    game.cast_neutral(
        radigull,
        NeutralAbility::Eggstremism,
        Target::Pos(pos + Vec2::from_ints(250, 0)),
    );
    let eggs = |game: &Match| -> Vec<EntityId> {
        let attacker = game.views[1].unit(illusion).expect("illusion in own view");
        let mut eggs: Vec<_> = game.views[1]
            .units
            .iter()
            .filter(|unit| {
                unit.team == Team::Radiant
                    && unit.kind == UnitKind::WardCombat
                    && unit.pos.within(pos, Fixed::from_int(300))
            })
            .collect();
        eggs.sort_unstable_by_key(|unit| (unit.pos.distance_squared(attacker.pos), unit.id));
        eggs.into_iter().map(|unit| unit.id).collect()
    };
    game.until(48, |game| eggs(game).len() == 2);
    let egg = eggs(&game)[0];
    let position = game.views[1]
        .unit(egg)
        .expect("egg visible to Terrorblade")
        .pos;
    game.issue(
        1,
        Some(illusion),
        Order::Cheat {
            cheat: Cheat::Teleport {
                at: position + Vec2::from_ints(60, 0),
            },
        },
    );
    let start = game.events[1].len();
    game.issue(
        1,
        Some(illusion),
        Order::Attack {
            target: Target::Unit(egg),
        },
    );
    game.until(50, |game| {
        game.events[1][start..].iter().any(|event| {
            matches!(
                event,
                EventKind::Damaged { source: Some(source), target, .. }
                    | EventKind::Died { killer: Some(source), unit: target, .. }
                    if *source == illusion && *target == egg
            )
        })
    });
    assert_eq!(
        game.views[1].unit(egg).and_then(|unit| unit.hit_health),
        Some(Fixed::from_int(3)),
        "one illusion attack must leave three quarters of the Radigull egg's single pip"
    );
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn starforge_burn_starts_when_hex_expires_during_the_same_casters_stun() {
    let mut game = Match::new(
        &[(Team::Radiant, HeroId::LION), (Team::Dire, HeroId::AXE)],
        7,
    );
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(200, 0));
    game.learn(0, AbilityId::EARTH_SPIKE);
    let starforge = item_by_key("item_starforge").expect("Starforge item ID");
    let scythe = item_by_key("item_sheepstick").expect("Scythe of Vyse item ID");
    game.give(0, starforge);
    game.give(0, scythe);
    let axe = game.hero_as_seen_by(0, 1).expect("Axe visible").id;
    game.use_item(0, scythe, Target::Unit(axe));
    assert!(
        has_status(game.hero(1), StatusFlags::HEXED),
        "fixture Lion hexed Axe"
    );
    game.advance(60);
    game.cast(0, AbilityId::EARTH_SPIKE, Target::Unit(axe));
    game.until(38, |game| !has_status(game.hero(1), StatusFlags::HEXED));
    assert!(
        has_status(game.hero(1), StatusFlags::STUNNED),
        "fixture Lion's Earth Spike still stuns Axe"
    );
    let burn_count = game
        .hero(1)
        .effects
        .iter()
        .filter(|effect| effect.id == EffectId::STARFORGE_FROSTFIRE_BURN)
        .count();
    assert_eq!(
        burn_count, 1,
        "Starforge must start Celestial Flare when Lion's Hex ends during his own Earth Spike stun"
    );
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn rocket_barrage_target_draws_leave_a_separate_fights_hit_order_unchanged() {
    fn simultaneous_hits(seed: u8, fire_rockets: bool) -> [usize; 2] {
        let mut game = Match::new(
            &[
                (Team::Radiant, HeroId::GYROCOPTER),
                (Team::Radiant, HeroId::LION),
                (Team::Radiant, HeroId::PUGNA),
                (Team::Dire, HeroId::AXE),
                (Team::Dire, HeroId::SVEN),
            ],
            seed,
        );
        game.cheat(0, Cheat::AllVision { on: true });
        game.place(0, ARENA);
        game.place(3, ARENA + Vec2::from_ints(180, 0));
        let other_fight = ARENA + Vec2::from_ints(2300, 0);
        game.place(1, other_fight);
        game.place(2, other_fight + Vec2::from_ints(-100, 0));
        game.place(4, other_fight + Vec2::from_ints(150, 0));
        game.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
        game.learn(0, AbilityId::ROCKET_BARRAGE);
        let dagon = item_by_key("item_dagon").expect("Dagon item ID");
        game.give(1, dagon);
        game.give(2, dagon);
        if fire_rockets {
            game.cast(0, AbilityId::ROCKET_BARRAGE, Target::None);
        } else {
            game.advance(1);
        }
        game.advance(135);
        if fire_rockets {
            assert!(
                game.damage_targets(0, AbilityId::ROCKET_BARRAGE)
                    .next()
                    .is_some(),
                "fixture Rocket Barrage struck an enemy"
            );
        }
        let left = game.hero(1).id;
        let right = game
            .hero_as_seen_by(1, 2)
            .expect("Pugna visible to teammate")
            .id;
        let victim = game.hero_as_seen_by(1, 4).expect("Sven visible").id;
        let target = |seat| {
            Target::Unit(
                game.hero_as_seen_by(seat, 4)
                    .expect("Sven visible to caster")
                    .id,
            )
        };
        let commands = [
            (1, None, game.use_order(1, dagon, target(1))),
            (2, None, game.use_order(2, dagon, target(2))),
        ];
        let start = game.events[1].len();
        game.issue_together(&commands);
        assert!(game.hero(4).hp > 0, "fixture Sven survived both hits");
        let hits: Vec<_> = game.events[1][start..]
            .iter()
            .filter_map(|event| match event {
                EventKind::Damaged {
                    source: Some(source),
                    target,
                    inflictor: Some(Inflictor::Item(item)),
                    ..
                } if *target == victim && *item == dagon => {
                    [left, right].iter().position(|id| id == source)
                }
                _ => None,
            })
            .collect();
        hits.try_into()
            .expect("fixture the two Dagon hits landed in the same tick")
    }

    let changes: Vec<_> = (1..=8)
        .filter_map(|seed| {
            let control = simultaneous_hits(seed, false);
            let with_barrage = simultaneous_hits(seed, true);
            (control != with_barrage).then_some((seed, control, with_barrage))
        })
        .collect();
    assert!(
        changes.is_empty(),
        "earlier Rocket Barrage target draws must leave the two simultaneous Dagon hits in the same order, got (seed, control, with Barrage) {changes:?}"
    );
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn onslaught_knocks_back_an_allied_hero_in_its_path() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::PRIMAL_BEAST),
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ],
        7,
    );
    game.cheat(0, Cheat::AllVision { on: true });
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(250, 0));
    game.place(2, ARENA + Vec2::from_ints(550, 0));
    game.learn(0, AbilityId::ONSLAUGHT);
    let ally = game.hero(1).pos;
    let enemy = game.hero(2).pos;
    let origin = game.hero(0).pos;
    let aim = origin + Vec2::from_ints(1000, 0);
    assert!(
        bota_core::segment_distance_squared(ally, origin, aim) < Fixed::from_int(100).squared_raw(),
        "fixture Axe must stand close to the rush axis"
    );
    let enemy_id = game.hero_as_seen_by(0, 2).expect("Sven visible").id;
    game.cast(0, AbilityId::ONSLAUGHT, Target::Pos(aim));

    let mut ally_forced = false;
    for _ in 0..125 {
        game.advance(1);
        ally_forced |= game.hero(1).forced.is_some();
        if game
            .damage_targets(0, AbilityId::ONSLAUGHT)
            .any(|id| id == enemy_id)
        {
            break;
        }
    }
    assert!(
        game.damage_targets(0, AbilityId::ONSLAUGHT)
            .any(|id| id == enemy_id),
        "fixture Onslaught damaged Sven behind Axe at {enemy:?}"
    );
    assert!(
        ally_forced,
        "Onslaught must knock back allied Axe before hitting Sven, got no forced motion and Axe moved from {ally:?} to {:?}",
        game.hero(1).pos
    );
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn onslaught_collision_radius_ignores_chasm_stones_area_bonus() {
    fn hit_outside_base_radius(with_chasm_stone: bool) -> bool {
        let mut game = Match::new(
            &[
                (Team::Radiant, HeroId::PRIMAL_BEAST),
                (Team::Dire, HeroId::AXE),
                (Team::Dire, HeroId::SVEN),
            ],
            7,
        );
        game.cheat(0, Cheat::AllVision { on: true });
        game.place(0, ARENA);
        let origin = game.hero(0).pos;
        game.place(1, origin + Vec2::from_ints(530, 0));
        game.place(2, origin + Vec2::from_ints(420, 244));
        game.learn(0, AbilityId::ONSLAUGHT);
        if with_chasm_stone {
            let chasm_stone = item_by_key("item_chasm_stone").expect("Chasm Stone item ID");
            game.give(0, chasm_stone);
        } else {
            game.advance(1);
        }
        let axe = game.hero_as_seen_by(0, 1).expect("Axe visible").id;
        let sven = game.hero_as_seen_by(0, 2).expect("Sven visible");
        let offset = (sven.pos.y - origin.y).abs() - sven.bound;
        assert!(
            offset > Fixed::from_int(200) && offset < Fixed::from_int(228),
            "fixture Sven's hull must lie between the fixed and inflated 190-unit radius, edge offset {offset:?}"
        );
        let sven = sven.id;
        game.cast(
            0,
            AbilityId::ONSLAUGHT,
            Target::Pos(origin + Vec2::from_ints(1000, 0)),
        );
        game.advance(125);
        assert!(
            game.damage_targets(0, AbilityId::ONSLAUGHT)
                .any(|id| id == axe),
            "fixture Onslaught reached the target directly along the rush"
        );
        game.damage_targets(0, AbilityId::ONSLAUGHT)
            .any(|id| id == sven)
    }

    let control = hit_outside_base_radius(false);
    assert!(
        !control,
        "fixture Onslaught without Chasm Stone missed the bystander"
    );
    assert!(
        !hit_outside_base_radius(true),
        "Onslaught with Chasm Stone must still miss the bystander outside the fixed radius, got a hit"
    );
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn balmhook_mends_the_friendly_unit_that_marci_targets_with_vector_rebound() {
    let mut game = Match::start(
        &[
            (Team::Radiant, HeroId::MARCI),
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ],
        1,
        |config, delays| {
            let mut config = config.clone();
            config.neutral_items = true;
            LocalMatch::new(&config, delays)
        },
    );
    let balmhook = item_by_key("item_balmhook").expect("Balmhook item ID");
    game.cheat(0, Cheat::SetGameTime { seconds: 1800 });
    for tier in 1..=3 {
        game.cheat(0, Cheat::Madstone { amount: 30 });
        let offer = game.events[0]
            .iter()
            .rev()
            .find_map(|event| match event {
                EventKind::NeutralCrafting(offer) if offer.slot == SlotId(0) => Some(offer),
                _ => None,
            })
            .expect("fixture has its neutral craft offer");
        assert_eq!(offer.offer_tier, Some(tier));
        let artifact = if tier == 3 {
            offer
                .artifacts
                .iter()
                .position(|&item| item == balmhook)
                .unwrap_or_else(|| {
                    panic!("fixture Balmhook offer missing from {:?}", offer.artifacts)
                })
        } else {
            0
        };
        game.issue(
            0,
            None,
            Order::CraftNeutral {
                artifact: u8::try_from(artifact).expect("offer index"),
                enchantment: 0,
            },
        );
    }
    assert_eq!(
        game.hero(0)
            .neutral
            .as_ref()
            .expect("neutral equipped")
            .artifact,
        balmhook
    );
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(200, 0));
    game.learn(0, AbilityId::MARCI_REBOUND);
    game.learn(0, AbilityId::MARCI_BODYGUARD);
    let ally = game.hero_as_seen_by(0, 1).expect("Axe visible");
    let target = ally.id;
    let end = ally.pos + Vec2::from_ints(300, 0);
    game.cast(
        0,
        AbilityId::MARCI_REBOUND,
        Target::VectorUnit { unit: target, end },
    );
    game.until(55, |game| {
        game.hero(1)
            .effects
            .iter()
            .any(|effect| effect.id == EffectId::MARCI_REBOUND_SPEED)
    });
    let balm = |game: &Match| {
        game.hero(1)
            .effects
            .iter()
            .filter(|effect| effect.id == EffectId::BALMHOOK_PROTECTION)
            .count()
    };
    let rebound = balm(&game);

    game.until(40, |game| game.hero(0).forced.is_none());
    game.place(0, ARENA);
    game.cast(0, AbilityId::MARCI_BODYGUARD, Target::Unit(target));
    game.until(35, |game| {
        game.hero(1)
            .effects
            .iter()
            .any(|effect| effect.id == EffectId::MARCI_BODYGUARD_BARRIER)
    });
    assert_eq!(
        balm(&game),
        1,
        "fixture an ordinary ally-targeted Bodyguard procs Balmhook"
    );
    assert_eq!(
        rebound, 1,
        "Balmhook must grant Shepherd's Protection to Rebound's allied vector anchor"
    );
}
