//! The hero demo game (Dota's Hero Demo on its own small map) as its one player meets it: an
//! in-process match of one seat with cheats on, driven by orders and cheats through the order
//! path, every check read from what the seat was sent.

use bota_client_core::{ClientSession, MatchStatic, SessionOptions, shop};
use bota_core::{
    DEMO_ID, DOTA_ID, attackable_from, default_rules, hero_demo_rules, map_of, rules, rules_for,
};
use bota_proto::{
    AbilitySlot, Cheat, DamageKind, EntityId, HeroId, ItemId, MapId, Order, OutgoingOrder,
    PlayerView, RejectReason, RulePreset, ServerMsg, SlotId, Target, Team, UnitKind, UnitView,
    Vec2, WorldView,
};

use super::support::{LocalDriver, config};
use crate::game::{MatchConfig, OrderDelay};
use crate::local::LocalMatch;

/// How far from its aim the landing search looks: its rings out to the last.
const LANDING_EXTENT: i32 = rules::SCROLL_LANDING_RINGS * rules::SCROLL_LANDING_STEP;
/// Ground no body stands on anywhere near: far outside the demo map.
const NO_GROUND: Vec2 = Vec2::from_ints(2000, 2000);

/// The ticks a hero of the hero demo lies dead.
const DEMO_WAIT: u32 = 4 * rules::TICKS_PER_SECOND;

/// A one-seat match, as a Demo Hero is started, and what its seat was last sent.
struct Demo {
    driver: LocalDriver<1>,
    info: bota_proto::MatchInfo,
}

impl std::ops::Deref for Demo {
    type Target = LocalDriver<1>;
    fn deref(&self) -> &Self::Target {
        &self.driver
    }
}

impl std::ops::DerefMut for Demo {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.driver
    }
}

impl Demo {
    fn from_config(cfg: &MatchConfig) -> Demo {
        Demo {
            driver: LocalDriver::new(cfg, false, false),
            info: cfg.info(),
        }
    }

    fn on(map: MapId) -> Demo {
        Self::on_preset(map, RulePreset::Default)
    }

    fn on_preset(map: MapId, preset: RulePreset) -> Demo {
        let cfg = MatchConfig {
            map,
            rules: rules_for(map, preset),
            cheats: true,
            ..config()
        };
        Self::from_config(&cfg)
    }

    fn hero_demo() -> Demo {
        Self::on_preset(DEMO_ID, RulePreset::HeroDemo)
    }

    fn step(&mut self, orders: &[Order]) {
        let named: Vec<_> = orders.iter().map(|&order| (None, order)).collect();
        self.driver.step_naming([&named]);
    }

    /// One tick with these orders, each to the unit it names (nobody: one's hero).
    fn step_naming(&mut self, orders: &[(Option<EntityId>, Order)]) {
        self.driver.step_naming([orders]);
    }

    fn teleport(&mut self, at: Vec2) {
        self.cheat(Cheat::Teleport { at });
    }

    fn create_hero(&mut self, hero: HeroId, enemy: bool, at: Vec2) {
        self.cheat(Cheat::CreateHero { hero, enemy, at });
    }

    fn cheat(&mut self, cheat: Cheat) {
        self.step(&[Order::Cheat { cheat }]);
        assert_eq!(self.driver.rejected[0], [], "{cheat:?} was turned down");
    }

    /// One order to a unit, which must not be turned down.
    fn order(&mut self, unit: EntityId, order: Order) {
        self.step_naming(&[(Some(unit), order)]);
        assert_eq!(
            self.driver.rejected[0],
            [],
            "{order:?} to {unit:?} was turned down"
        );
    }

    /// A cheat aimed at a unit, which must not be turned down.
    fn cheat_at(&mut self, unit: EntityId, cheat: Cheat) {
        self.order(unit, Order::Cheat { cheat });
    }

    /// A hero of `hero` stood up by the panel's ENEMY a little way along the lane, and its handle.
    fn spawn_enemy(&mut self, hero: HeroId) -> EntityId {
        let before = self.view().players.len();
        self.cheat(Cheat::CreateHero {
            hero,
            enemy: true,
            at: rules::DEMO_LANE_CORNERS[1],
        });
        assert_eq!(
            self.view().players.len(),
            before + 1,
            "a seat was made for it"
        );
        self.cheat(Cheat::AllVision { on: true });
        let row = self.view().players.last().expect("its row");
        assert_eq!(row.team, Team::Dire);
        row.unit.expect("its hero")
    }

    /// The seat a hero belongs to, as the view tells it.
    fn row_of(&self, hero: EntityId) -> &PlayerView {
        self.view()
            .players
            .iter()
            .find(|row| row.unit == Some(hero))
            .expect("the hero's seat")
    }

    fn unit(&self, id: EntityId) -> &UnitView {
        self.view().unit(id).expect("the unit is seen")
    }

    fn run(&mut self, ticks: u32) {
        self.driver.run(ticks);
    }

    fn view(&self) -> &WorldView {
        self.driver.view(0)
    }

    fn me(&self) -> &PlayerView {
        self.view().player(SlotId(0)).expect("the seat's row")
    }

    fn hero(&self) -> Option<&UnitView> {
        self.view().unit(self.me().unit?)
    }

    /// The seat's own client, caught up on what the match has sent it so far.
    fn seat_session(&mut self) -> ClientSession {
        let mut session = ClientSession::seat(
            MatchStatic::new(&self.info).expect("the match's statics"),
            SlotId(0),
            None,
            SessionOptions::default(),
        )
        .expect("a seat session");
        for message in self.driver.local.restate().remove(0) {
            session
                .ingest(message, &mut ())
                .expect("the projected seat stream");
        }
        session
    }

    /// Which shops the seat's own client finds in range of its hero, read from what it was sent.
    fn shops_in_range(&mut self) -> ShopsInRange {
        let session = self.seat_session();
        let statics = session.statics().clone();
        let view = session.current().expect("a snapshot");
        let hero = session.own_hero().expect("the seat's hero stands");
        ShopsInRange {
            home: shop::unit_at_home_shop(hero, &statics),
            secret: shop::unit_at_secret_shop(hero, &statics),
            stash: shop::stash_accessible(view, view.player(SlotId(0)).expect("the row"), &statics),
        }
    }

    fn units(&self, kind: UnitKind) -> impl Iterator<Item = &UnitView> {
        self.view()
            .units
            .iter()
            .filter(move |unit| unit.kind == kind)
    }

    /// Kills the hero by Dota's `-suicide` where it stands, and answers where that was.
    fn kill_hero(&mut self) -> Vec2 {
        let fell = self.hero().expect("the hero stands").pos;
        self.cheat(Cheat::Suicide);
        assert!(self.me().respawn_left > 0, "the hero lies dead");
        fell
    }
}

/// The shops a client finds in range of a hero: the home shop, a secret shop and the stash.
#[derive(Debug, PartialEq, Eq)]
struct ShopsInRange {
    home: bool,
    secret: bool,
    stash: bool,
}

fn lane_creep(kind: UnitKind) -> bool {
    matches!(
        kind,
        UnitKind::CreepMelee
            | UnitKind::CreepRanged
            | UnitKind::CreepFlagbearer
            | UnitKind::CreepSiege
    )
}

/// Whether two spots are no further apart than `units`.
fn near(one: Vec2, other: Vec2, units: i32) -> bool {
    one.within(other, rules::units(units))
}

#[test]
fn the_hero_demo_starts_the_hero_at_the_maps_player_start_between_roshan_and_the_lane() {
    let mut demo = Demo::hero_demo();
    demo.run(1);
    let at = demo.hero().expect("the hero stands").pos;
    assert_eq!(at, rules::DEMO_HERO_STARTS[0], "the hero came in at {at:?}");
}

#[test]
fn the_hero_demos_waves_walk_out_at_once_and_meet_between_the_two_towers() {
    let mut demo = Demo::hero_demo();
    demo.run(1);
    let walking = demo.units(UnitKind::CreepMelee).count();
    // A Dota wave opens with three melee creeps.
    assert_eq!(walking, 3, "creeps walk on the first tick of the game");
    // Each side's wave spawns at its own end of the lane; the first blows are struck where
    // the two meet, which is clear of both towers.
    let towers = [
        rules::DEMO_RADIANT_TOWERS[0].2,
        rules::DEMO_DIRE_TOWERS[0].2,
    ];
    let mut met = None;
    for _ in 0..60 * rules::TICKS_PER_SECOND {
        demo.step(&[]);
        let hurt = demo
            .view()
            .units
            .iter()
            .find(|unit| lane_creep(unit.kind) && unit.hp < unit.max_hp);
        if let Some(hurt) = hurt {
            met = Some(hurt.pos);
            break;
        }
    }
    let met = met.expect("the two waves never fought within a minute");
    // A quarter of the way from either tower: sixteen times the squared distance.
    let gap = towers[0].distance_squared(towers[1]);
    for tower in towers {
        assert!(
            16 * met.distance_squared(tower) > gap,
            "the waves met at {met:?}, beside the tower at {tower:?}"
        );
    }
}

#[test]
fn the_hero_demo_sends_a_wave_down_its_lane_every_thirty_seconds() {
    let mut demo = Demo::hero_demo();
    demo.cheat(Cheat::AllVision { on: true });
    let mut seen = std::collections::BTreeSet::new();
    let minutes = 2;
    for _ in 0..minutes * 60 * rules::TICKS_PER_SECOND {
        demo.step(&[]);
        for unit in demo
            .view()
            .units
            .iter()
            .filter(|unit| lane_creep(unit.kind))
        {
            seen.insert((unit.team, unit.id));
        }
    }
    let waves = minutes * 60 * rules::TICKS_PER_SECOND / rules::WAVE_PERIOD_TICKS + 1;
    let per_wave = (rules::MELEE_PER_WAVE + rules::RANGED_PER_WAVE) as usize;
    for team in [Team::Radiant, Team::Dire] {
        let count = seen.iter().filter(|(side, _)| *side == team).count();
        assert_eq!(count, waves as usize * per_wave, "{team:?}'s creeps");
    }
}

/// Where a hero stands in Roshan's pit on the demo map, a little off his spot.
const IN_THE_PIT: Vec2 = Vec2::from_ints(5800, 9300);

#[test]
fn roshan_stands_in_the_hero_demos_pit_and_is_struck_only_from_inside_it() {
    let mut demo = Demo::hero_demo();
    // The pit's walls hide him from the lane: the hero goes in to look.
    demo.cheat(Cheat::AllVision { on: true });
    assert_eq!(
        demo.units(UnitKind::Roshan).count(),
        0,
        "Roshan seen from outside his pit"
    );
    demo.teleport(IN_THE_PIT);
    let roshan = demo
        .units(UnitKind::Roshan)
        .next()
        .expect("Roshan stands on the demo map")
        .pos;
    assert_eq!(roshan, rules::DEMO_ROSHAN_PIT, "Roshan at {roshan:?}");
    let map = map_of(DEMO_ID);
    assert!(attackable_from(
        map,
        UnitKind::Roshan,
        rules::DEMO_ROSHAN_PIT
    ));
    assert!(!attackable_from(
        map,
        UnitKind::Roshan,
        rules::DEMO_HERO_STARTS[0]
    ));
}

#[test]
fn a_hero_of_the_hero_demo_rises_where_it_fell_four_seconds_later() {
    let mut demo = Demo::hero_demo();
    let lane = rules::DEMO_LANE_CORNERS[0];
    demo.teleport(lane);
    let fell = demo.kill_hero();

    // The tick it falls on counts as the first of its four seconds.
    demo.run(DEMO_WAIT - 2);
    assert!(
        demo.me().respawn_left > 0,
        "the hero rose before four seconds"
    );
    demo.run(1);

    let risen = demo.hero().expect("the hero stands again").pos;
    assert_eq!(risen, fell, "the hero fell at {fell:?} and rose elsewhere");
}

#[test]
fn a_hero_of_the_hero_demo_rises_where_it_fell_each_time_at_any_level() {
    let mut demo = Demo::hero_demo();
    demo.cheat(Cheat::Levels {
        count: rules::HERO_MAX_LEVEL,
    });
    for spot in rules::DEMO_LANE_CORNERS {
        demo.teleport(spot);
        let fell = demo.kill_hero();
        demo.run(DEMO_WAIT - 1);
        // The waves fight along the lane: where one stands on the spot, the hero rises on the
        // clear ground the landing search finds beside it.
        let risen = demo.hero().expect("the hero stands again").pos;
        assert!(
            demo.local.world_mut().clearance.stands_clear(risen),
            "it rose on closed ground at {risen:?}"
        );
        assert!(
            near(risen, fell, LANDING_EXTENT),
            "fell at {fell:?}, rose at {risen:?}"
        );
    }
}

#[test]
fn a_hero_of_the_sandbox_map_still_rises_at_its_fountain_after_the_games_wait() {
    let mut demo = Demo::on(DEMO_ID);
    demo.teleport(rules::DEMO_LANE_CORNERS[0]);
    demo.kill_hero();
    demo.run(DEMO_WAIT - 1);
    assert!(
        demo.me().respawn_left > 0,
        "the hero rose after four seconds"
    );
    demo.run(demo.me().respawn_left);
    let risen = demo.hero().expect("the hero stands again").pos;
    assert!(
        near(
            risen,
            bota_core::fountain_landing_aim(map_of(DEMO_ID), Team::Radiant),
            300
        ),
        "the hero rose at {risen:?}"
    );
}

#[test]
fn nothing_the_player_does_ends_the_hero_demo() {
    let mut demo = Demo::hero_demo();
    demo.cheat(Cheat::AllVision { on: true });
    demo.cheat(Cheat::Levels {
        count: rules::HERO_MAX_LEVEL,
    });
    // Both towers fall, Roshan falls, and the hero dies again and again.
    demo.teleport(IN_THE_PIT);
    let marks: Vec<_> = demo
        .view()
        .units
        .iter()
        .filter(|unit| matches!(unit.kind, UnitKind::Tower | UnitKind::Roshan))
        .map(|unit| unit.id)
        .collect();
    assert_eq!(marks.len(), 3, "two towers and Roshan");
    for mark in marks {
        for _ in 0..100 {
            if demo.view().unit(mark).is_none() {
                break;
            }
            demo.cheat(Cheat::Damage {
                target: bota_proto::Target::Unit(mark),
                amount: 1000,
                kind: DamageKind::Pure,
            });
        }
        assert!(demo.view().unit(mark).is_none(), "{mark:?} still stands");
    }
    for _ in 0..3 {
        demo.cheat(Cheat::Refresh);
        demo.kill_hero();
        demo.run(DEMO_WAIT - 1);
    }
    demo.run(2 * 60 * rules::TICKS_PER_SECOND);
    assert!(demo.over.is_none(), "the hero demo ended");
    assert!(demo.hero().is_some(), "the hero stands");
}

/// The levels of the abilities a point raises (those that go above one level), in slot order.
fn learned(unit: &UnitView) -> Vec<u8> {
    unit.abilities
        .iter()
        .filter(|ability| ability.max_level > 1)
        .map(|ability| ability.level.unwrap())
        .collect()
}

#[test]
fn a_player_orders_an_enemy_hero_the_panel_spawned_as_its_own() {
    let mut demo = Demo::hero_demo();
    let pudge = demo.spawn_enemy(HeroId::PUDGE);
    let from = demo.unit(pudge).pos;
    let to = rules::DEMO_LANE_CORNERS[2];
    demo.order(
        pudge,
        Order::Move {
            target: Target::Pos(to),
        },
    );
    demo.run(3 * rules::TICKS_PER_SECOND);
    let now = demo.unit(pudge).pos;
    assert!(
        now.distance_squared(to) < from.distance_squared(to),
        "the enemy hero stayed at {now:?}"
    );
    // Teleport, aimed at it, puts it where the player points.
    demo.cheat_at(pudge, Cheat::Teleport { at: to });
    assert_eq!(demo.unit(pudge).pos, to, "not teleported");
}

#[test]
fn a_player_levels_an_enemy_hero_and_learns_unlearns_and_maxes_its_abilities() {
    let mut demo = Demo::hero_demo();
    let pudge = demo.spawn_enemy(HeroId::PUDGE);
    let learned_enemy = |demo: &Demo| {
        let world = demo.local.world();
        learned(
            world
                .view_full()
                .unit(crate::game::wire_id(world.seats[1].unit.unwrap()))
                .unwrap(),
        )
    };
    demo.cheat_at(pudge, Cheat::Levels { count: 1 });
    assert_eq!(
        demo.row_of(pudge).level,
        2,
        "LEVEL UP raised the aimed hero"
    );
    assert_eq!(demo.me().level, 1, "and not the player's");
    demo.order(
        pudge,
        Order::Learn {
            slot: AbilitySlot(0),
        },
    );
    assert_eq!(
        learned_enemy(&demo)[0],
        1,
        "a point learned its first ability"
    );
    demo.cheat_at(
        pudge,
        Cheat::Levels {
            count: rules::HERO_MAX_LEVEL,
        },
    );
    demo.cheat_at(pudge, Cheat::MaxAbilities);
    let maxed: Vec<u8> = demo
        .unit(pudge)
        .abilities
        .iter()
        .filter(|ability| ability.max_level > 1)
        .map(|ability| ability.max_level)
        .collect();
    assert_eq!(learned_enemy(&demo), maxed, "LEVEL MAX learned everything");
    demo.cheat_at(pudge, Cheat::UnlearnAbilities);
    assert!(
        learned_enemy(&demo).iter().all(|level| *level == 0),
        "every point came back: {:?}",
        learned_enemy(&demo)
    );
    assert_eq!(
        demo.row_of(pudge).level,
        rules::HERO_MAX_LEVEL,
        "its level stayed"
    );
    demo.order(
        pudge,
        Order::Learn {
            slot: AbilitySlot(3),
        },
    );
    assert_eq!(
        learned_enemy(&demo)[3],
        1,
        "the points are there to spend again"
    );
}

#[test]
fn a_player_buys_an_item_for_an_enemy_hero_and_it_lands_in_that_heros_bag() {
    let mut demo = Demo::hero_demo();
    let pudge = demo.spawn_enemy(HeroId::PUDGE);
    // At its own fountain, its home shop; the Hero Demo's purchases cost nothing.
    let home = bota_core::fountain_landing_aim(map_of(DEMO_ID), Team::Dire);
    demo.cheat_at(pudge, Cheat::Teleport { at: home });
    let gold = demo.me().gold;
    demo.order(
        pudge,
        Order::Buy {
            item: ItemId::BLINK_DAGGER,
        },
    );
    let carried = demo
        .unit(pudge)
        .items
        .iter()
        .flatten()
        .any(|item| item.id == ItemId::BLINK_DAGGER);
    assert!(carried, "the Blink Dagger is in the enemy hero's bag");
    assert_eq!(demo.me().gold, gold, "the player paid nothing");
}

#[test]
fn a_purchase_in_the_hero_demo_costs_nothing() {
    let mut demo = Demo::hero_demo();
    demo.teleport(bota_core::fountain_landing_aim(
        map_of(DEMO_ID),
        Team::Radiant,
    ));
    let gold = demo.me().gold;
    demo.step(&[Order::Buy {
        item: ItemId::BLINK_DAGGER,
    }]);
    assert_eq!(
        demo.rejected[0],
        [],
        "a Blink Dagger costs more than the starting gold"
    );
    assert_eq!(demo.me().gold, gold);
}

#[test]
fn a_removed_hero_leaves_the_match_and_its_place_serves_the_next() {
    let mut demo = Demo::hero_demo();
    let pudge = demo.spawn_enemy(HeroId::PUDGE);
    let slot = demo.row_of(pudge).slot;
    demo.cheat_at(pudge, Cheat::RemoveHero);
    assert!(demo.view().player(slot).is_none(), "its seat is gone");
    assert!(demo.view().unit(pudge).is_none(), "its hero is gone");
    let next = demo.spawn_enemy(HeroId::SHADOW_FIEND);
    assert_eq!(
        demo.row_of(next).slot,
        slot,
        "the next hero takes the place"
    );
}

#[test]
fn the_panel_cannot_remove_the_players_own_hero_nor_aim_at_nothing() {
    let mut demo = Demo::hero_demo();
    let own = demo.me().unit.expect("the hero");
    for unit in [None, Some(own)] {
        demo.step_naming(&[(
            unit,
            Order::Cheat {
                cheat: Cheat::RemoveHero,
            },
        )]);
        assert_eq!(
            demo.rejected[0],
            [RejectReason::BadCheat],
            "aimed at {unit:?}"
        );
    }
    assert!(demo.hero().is_some());
}

#[test]
fn a_hero_the_panel_spawned_dies_and_rises_where_it_fell() {
    let mut demo = Demo::hero_demo();
    let pudge = demo.spawn_enemy(HeroId::PUDGE);
    let spot = rules::DEMO_LANE_CORNERS[2];
    demo.cheat_at(pudge, Cheat::Teleport { at: spot });
    demo.cheat_at(pudge, Cheat::Suicide);
    assert!(demo.view().unit(pudge).is_none(), "it lies dead");
    demo.run(DEMO_WAIT - 1);
    assert!(near(demo.unit(pudge).pos, spot, 150), "it rose elsewhere");
}

/// The new cheats of the Hero Demo, each as the panel gives it.
const PANEL_CHEATS: [Cheat; 3] = [
    Cheat::RemoveHero,
    Cheat::MaxAbilities,
    Cheat::UnlearnAbilities,
];

/// The demo map's Radiant tower, whose footprint nothing may stand in.
fn radiant_tower() -> Vec2 {
    rules::DEMO_RADIANT_TOWERS[0].2
}

#[test]
fn hero_demo_respawn_landing_rules() {
    let home = bota_core::fountain_landing_aim(map_of(DEMO_ID), Team::Radiant);
    let enemy_fountain = map_of(DEMO_ID).fountains[1];
    let lane = rules::DEMO_LANE_CORNERS[0];
    let reach = crate::game::systems::fountain_reach(
        bota_core::hero_def(HeroId::SHADOW_FIEND)
            .expect("Shadow Fiend")
            .unit,
    )
    .to_int();
    let diag_out = |d: i32| {
        let s = d * 7071 / 10000;
        enemy_fountain - Vec2::from_ints(s, s)
    };

    // Table-driven landing cases: (label, spot, expect_home, expect_invuln, check_clear).
    for (label, spot, expect_home, expect_invuln, check_clear) in [
        ("tower footprint", radiant_tower(), false, false, true),
        (
            "under enemy fountain",
            enemy_fountain + Vec2::from_ints(-600, -600),
            true,
            true,
            false,
        ),
        (
            "inside enemy fountain reach",
            diag_out(reach - 60),
            true,
            false,
            false,
        ),
        (
            "outside enemy fountain reach",
            diag_out(reach + 60),
            false,
            false,
            false,
        ),
    ] {
        let mut demo = Demo::hero_demo();
        demo.kill_hero();
        demo.local.world_mut().seats[0].respawn_spot.at = Some(spot);
        demo.run(DEMO_WAIT - 1);
        let (pos, bits) = {
            let hero = demo.hero().expect("the hero stands again");
            (hero.pos, hero.statuses.bits)
        };
        assert_eq!(near(pos, home, 300), expect_home, "{label}: {pos:?}");
        if check_clear {
            assert!(
                demo.local.world_mut().clearance.stands_clear(pos),
                "{label}"
            );
            assert!(near(pos, spot, LANDING_EXTENT), "{label}: {pos:?}");
        }
        if expect_invuln {
            assert!(bits & bota_proto::StatusFlags::INVULNERABLE != 0, "{label}");
        }
    }

    // Spot held by another hero: rises beside it without overlapping its hull.
    let mut demo = Demo::hero_demo();
    demo.teleport(lane);
    let fell = demo.kill_hero();
    demo.create_hero(HeroId::PUDGE, false, fell);
    let ally = demo
        .view()
        .players
        .last()
        .and_then(|r| r.unit)
        .expect("ally");
    assert_eq!(demo.unit(ally).pos, fell);
    demo.run(DEMO_WAIT - 2);
    let risen = demo.hero().expect("risen").pos;
    let apart = rules::units(bota_core::hero_def(HeroId::PUDGE).unwrap().unit.collision);
    assert!(!risen.within(demo.unit(ally).pos, apart) && near(risen, fell, 400));

    // Buyback rises where it fell and owes no longer wait on the next death.
    let mut demo = Demo::hero_demo();
    demo.cheat(Cheat::Gold { amount: 10_000 });
    demo.teleport(rules::DEMO_LANE_CORNERS[1]);
    let fell = demo.kill_hero();
    demo.step(&[Order::Buyback]);
    assert_eq!(demo.rejected[0], []);
    assert_eq!(demo.hero().expect("bought back").pos, fell);
    demo.kill_hero();
    demo.run(DEMO_WAIT - 1);
    assert!(demo.hero().is_some(), "no buyback penalty wait");

    // No clear ground: waits DEMO_RISE_WAIT_TICKS then rises at fountain; clearing mid-wait rises at spot.
    for clears_mid_wait in [false, true] {
        let mut demo = Demo::hero_demo();
        demo.kill_hero();
        demo.local.world_mut().seats[0].respawn_spot.at = Some(NO_GROUND);
        let wait = if clears_mid_wait {
            5
        } else {
            rules::DEMO_RISE_WAIT_TICKS - 1
        };
        demo.run(DEMO_WAIT - 1 + wait);
        assert!(demo.me().respawn_left > 0, "still waiting with no ground");
        if clears_mid_wait {
            demo.local.world_mut().seats[0].respawn_spot.at = Some(lane);
        }
        demo.run(1);
        let risen = demo.hero().expect("risen").pos;
        let (target, tol) = if clears_mid_wait {
            (lane, LANDING_EXTENT)
        } else {
            (home, 300)
        };
        assert!(
            near(risen, target, tol),
            "clears={clears_mid_wait}: {risen:?}"
        );
    }
}

/// Two players in one match with cheats on, Radiant in seat 0 and Dire in seat 1, as a lobby
/// whose owner turned cheats on plays the Hero Demo.
struct Pair {
    driver: LocalDriver<2>,
    info: bota_proto::MatchInfo,
}

impl std::ops::Deref for Pair {
    type Target = LocalDriver<2>;
    fn deref(&self) -> &Self::Target {
        &self.driver
    }
}

impl std::ops::DerefMut for Pair {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.driver
    }
}

impl Pair {
    fn on(map: MapId, cheats: bool) -> Pair {
        Self::on_preset(map, RulePreset::Default, cheats)
    }

    fn on_preset(map: MapId, preset: RulePreset, cheats: bool) -> Pair {
        let cfg = MatchConfig {
            map,
            rules: rules_for(map, preset),
            cheats,
            picks: super::support::fiend_against_fiend(),
            ..config()
        };
        Pair {
            driver: LocalDriver::new(&cfg, false, false),
            info: cfg.info(),
        }
    }

    fn hero_demo(cheats: bool) -> Pair {
        Self::on_preset(DEMO_ID, RulePreset::HeroDemo, cheats)
    }

    /// The hero seat 1 stands up on its own side with the panel's ALLY, a created hero of Dire.
    fn dire_creates_an_ally(&mut self) -> EntityId {
        self.give(
            1,
            None,
            Order::Cheat {
                cheat: Cheat::CreateHero {
                    hero: HeroId::PUDGE,
                    enemy: false,
                    at: rules::DEMO_LANE_CORNERS[2],
                },
            },
        );
        assert_eq!(self.rejected[1], []);
        let row = self.view(1).players.last().expect("the created seat");
        assert!(row.slot.0 >= 2 && row.team == Team::Dire, "{row:?}");
        row.unit.expect("its hero")
    }

    /// Reveals the last created hero to seat 0 and returns seat 0's wire handle for it.
    fn seat0_handle_of_last(&mut self) -> EntityId {
        self.give(
            0,
            None,
            Order::Cheat {
                cheat: Cheat::AllVision { on: true },
            },
        );
        self.view(0)
            .players
            .last()
            .expect("the created seat")
            .unit
            .expect("seat 0 sees the created hero")
    }

    /// Walks both heroes to mid until seat 0 sees seat 1's hero and returns its handle.
    fn walk_until_seat0_sees_seat1(&mut self) -> EntityId {
        let f = map_of(DEMO_ID).fountains;
        let mid = Vec2 {
            x: bota_proto::Fixed {
                raw: (f[0].x.raw + f[1].x.raw) / 2,
            },
            y: bota_proto::Fixed {
                raw: (f[0].y.raw + f[1].y.raw) / 2,
            },
        };
        let walk = Order::Move {
            target: Target::Pos(mid),
        };
        for _ in 0..1000 {
            if let Some(enemy) = self.view(0).player(SlotId(1)).and_then(|row| row.unit) {
                return enemy;
            }
            self.give(0, None, walk);
            self.give(1, None, walk);
        }
        panic!("seat 0 never saw seat 1's hero");
    }
}

#[test]
fn a_player_who_did_not_create_a_hero_controls_it_too() {
    let mut pair = Pair::hero_demo(true);
    let pudge1 = pair.dire_creates_an_ally();
    let pudge0 = pair.seat0_handle_of_last();
    // Seat 0, of the other side, orders the hero seat 1 created.
    let to = rules::DEMO_LANE_CORNERS[0];
    pair.give(
        0,
        Some(pudge0),
        Order::Move {
            target: Target::Pos(to),
        },
    );
    assert_eq!(
        pair.rejected[0],
        [],
        "the second player's order was turned down"
    );
    // Its own side sees it walk.
    let at = |pair: &Pair| pair.view(1).unit(pudge1).expect("its side sees it").pos;
    let from = at(&pair);
    pair.run(3 * rules::TICKS_PER_SECOND);
    let now = at(&pair);
    assert!(
        now.distance_squared(to) < from.distance_squared(to),
        "it stayed at {now:?}"
    );
}

#[test]
fn a_player_ordering_the_other_sides_created_hero_spends_only_its_own_sides_glyph_and_scan() {
    let mut pair = Pair::hero_demo(true);
    pair.dire_creates_an_ally();
    let pudge = pair.seat0_handle_of_last();
    // Both sides' Glyphs ready and both sides' first Scan charges in.
    pair.run(rules::GLYPH_FIRST_USE_AFTER_HORN);
    let world = pair.local.world_mut();
    let now = world.tick;
    assert!(world.glyphs.iter().all(|glyph| glyph.ready_after(now) == 0));
    let charges =
        |world: &crate::game::World| [world.scan_ledger(0).charges, world.scan_ledger(1).charges];
    let before = charges(world);
    assert_eq!(before, [1, 1], "each side's first Scan charge is in");
    // Seat 0 (Radiant) names Dire's created hero for the Glyph and the Scan.
    pair.give(0, Some(pudge), Order::Glyph);
    assert_eq!(pair.rejected[0], []);
    pair.give(
        0,
        Some(pudge),
        Order::Scan {
            at: rules::DEMO_LANE_CORNERS[1],
        },
    );
    assert_eq!(pair.rejected[0], []);
    let world = pair.local.world_mut();
    let now = world.tick;
    assert!(
        world.glyphs[0].ready_after(now) > 0,
        "Radiant's Glyph was not the one used"
    );
    assert!(
        world.glyphs[1].ready_after(now) == 0,
        "Dire's Glyph was spent by a Radiant player"
    );
    assert_eq!(
        charges(world),
        [before[0] - 1, before[1]],
        "Dire's Scan was spent by a Radiant player"
    );
}

#[test]
fn every_order_names_whose_it_is_and_only_a_heros_doing_reaches_a_controlled_hero() {
    use crate::game::systems::{Reach, order_reach};
    let none = Target::None;
    let unit = [
        Order::Move { target: none },
        Order::Attack { target: none },
        Order::Cast {
            slot: AbilitySlot(0),
            target: none,
        },
        Order::Buy {
            item: ItemId::BLINK_DAGGER,
        },
        Order::Learn {
            slot: AbilitySlot(0),
        },
        Order::LearnAttributeBonus,
    ];
    let seat = [
        Order::Glyph,
        Order::Buyback,
        Order::Scan { at: Vec2::ZERO },
        Order::Cheat {
            cheat: Cheat::Refresh,
        },
    ];
    assert!(unit.iter().all(|order| order_reach(order) == Reach::Unit));
    assert!(seat.iter().all(|order| order_reach(order) == Reach::Seat));
}

#[test]
fn with_cheats_off_nobody_controls_a_created_hero_through_the_same_door() {
    let mut pair = Pair::hero_demo(true);
    let pudge1 = pair.dire_creates_an_ally();
    let pudge0 = pair.seat0_handle_of_last();
    // The same world with its cheats gone: the one gate closes control.
    pair.local.world_mut().cheats = false;
    pair.give(
        0,
        Some(pudge0),
        Order::Move {
            target: Target::None,
        },
    );
    assert_eq!(pair.rejected[0], [RejectReason::NotYourUnit]);
    pair.give(
        1,
        Some(pudge1),
        Order::Move {
            target: Target::None,
        },
    );
    assert_eq!(pair.rejected[1], [RejectReason::NotYourUnit]);
}

#[test]
fn an_order_naming_a_removed_hero_is_refused_even_after_its_place_is_taken_again() {
    let mut demo = Demo::hero_demo();
    let removed = demo.spawn_enemy(HeroId::PUDGE);
    let place = demo.row_of(removed).slot;
    demo.cheat_at(removed, Cheat::RemoveHero);
    let still = Order::Move {
        target: Target::None,
    };
    demo.step_naming(&[(Some(removed), still)]);
    assert_eq!(
        demo.rejected[0],
        [RejectReason::NotYourUnit],
        "the removed hero took an order"
    );
    let next = demo.spawn_enemy(HeroId::SHADOW_FIEND);
    assert_eq!(
        demo.row_of(next).slot,
        place,
        "the new hero took the old one's place"
    );
    assert_ne!(next, removed);
    demo.step_naming(&[(Some(removed), still)]);
    assert_eq!(
        demo.rejected[0],
        [RejectReason::NotYourUnit],
        "the old handle reached the new hero"
    );
    demo.order(next, still);
}

#[test]
fn a_match_set_up_in_process_refuses_the_hero_demo_without_cheats() {
    // In process, as tests and environments build a match.
    let cfg = MatchConfig {
        map: DEMO_ID,
        rules: hero_demo_rules(map_of(DEMO_ID)),
        cheats: false,
        ..config()
    };
    let refused = LocalMatch::new(&cfg, &[OrderDelay::NONE])
        .err()
        .expect("refused");
    assert_eq!(
        refused.to_string(),
        "match setup was refused: rules 'hero_demo' require cheats on"
    );
}

#[test]
fn a_controlled_heros_purchases_and_sales_are_its_own_seats_and_the_givers_gold_never_moves() {
    // A cheat match on the sandbox map, whose purchases cost what the shop asks.
    let mut pair = Pair::on(DEMO_ID, true);
    pair.dire_creates_an_ally();
    let pudge = pair.seat0_handle_of_last();
    let place = pair.view(1).players.last().expect("its row").slot;
    let gold = |pair: &mut Pair, slot: SlotId| {
        let world = pair.local.world_mut();
        world.seat(slot).expect("the seat").gold
    };
    // Seat 0 gives the created hero gold (a cheat lands on the hero it is aimed at), takes it
    // to its own fountain's shop, and buys and sells for it.
    pair.give(
        0,
        Some(pudge),
        Order::Cheat {
            cheat: Cheat::Gold { amount: 5_000 },
        },
    );
    assert_eq!(pair.rejected[0], []);
    let home = bota_core::fountain_landing_aim(map_of(DEMO_ID), Team::Dire);
    pair.give(
        0,
        Some(pudge),
        Order::Cheat {
            cheat: Cheat::Teleport { at: home },
        },
    );
    assert_eq!(pair.rejected[0], []);
    let (giver, hero) = (gold(&mut pair, SlotId(0)), gold(&mut pair, place));
    assert_eq!(hero, 5_000);
    pair.give(
        0,
        Some(pudge),
        Order::Buy {
            item: ItemId::BLINK_DAGGER,
        },
    );
    assert_eq!(pair.rejected[0], []);
    // items.txt: item_blink ItemCost.
    let cost = 2250;
    assert_eq!(gold(&mut pair, place), hero - cost, "the hero's seat paid");
    assert_eq!(gold(&mut pair, SlotId(0)), giver, "the giver paid nothing");
    pair.give(
        0,
        Some(pudge),
        Order::Sell {
            slot: bota_proto::ItemSlot(0),
        },
    );
    assert_eq!(pair.rejected[0], []);
    assert_eq!(
        gold(&mut pair, place),
        hero,
        "an immediate resale refunds the hero's seat in full"
    );
    assert_eq!(
        gold(&mut pair, SlotId(0)),
        giver,
        "the sale credited the giver nothing"
    );
}

#[test]
fn a_player_cannot_buy_back_a_hero_it_controls_for_it_is_another_seats() {
    let mut pair = Pair::hero_demo(true);
    pair.dire_creates_an_ally();
    let pudge = pair.seat0_handle_of_last();
    pair.give(
        0,
        Some(pudge),
        Order::Cheat {
            cheat: Cheat::Suicide,
        },
    );
    assert_eq!(pair.rejected[0], []);
    pair.give(0, Some(pudge), Order::Buyback);
    assert_eq!(pair.rejected[0], [RejectReason::NotYourUnit]);
}

#[test]
fn removing_a_non_last_created_hero_and_creating_another_keeps_seats_sorted_and_assists_intact() {
    use bota_client_core::{ClientSession, MatchStatic, SessionOptions};

    let cfg = MatchConfig {
        map: DEMO_ID,
        rules: hero_demo_rules(map_of(DEMO_ID)),
        cheats: true,
        ..config()
    };
    let (mut local, opening) = LocalMatch::new(&cfg, &[OrderDelay::NONE]).expect("a match");
    let mut session: Option<ClientSession> = None;
    let mut seq = 0u32;
    let mut fold = |streams: Vec<Vec<ServerMsg>>| -> (WorldView, Vec<RejectReason>) {
        let mut rejected = Vec::new();
        for msg in streams.into_iter().flatten() {
            if let ServerMsg::MatchStart { ref info } = msg {
                let statics = MatchStatic::new(info).expect("valid match info");
                session = Some(
                    ClientSession::seat(statics, SlotId(0), None, SessionOptions::default())
                        .expect("a client session"),
                );
                continue;
            }
            if let ServerMsg::OrderRejected { reason, .. } = msg {
                rejected.push(reason);
            }
            session
                .as_mut()
                .expect("session started")
                .ingest(msg, &mut ())
                .expect("client session accepts every server message");
        }
        let view = session
            .as_ref()
            .and_then(|s| s.current())
            .expect("a snapshot")
            .clone();
        (view, rejected)
    };
    let _ = fold(opening);
    let mut step = |given: Option<(Option<EntityId>, Order)>| -> WorldView {
        let out: Vec<OutgoingOrder> = given
            .into_iter()
            .map(|(unit, order)| {
                seq += 1;
                OutgoingOrder {
                    seq,
                    unit,
                    order,
                    seen: local.tick(),
                    queue: false,
                }
            })
            .collect();
        let (next, rejected) = fold(local.step(&[&out]).expect("a step"));
        assert_eq!(rejected, [], "{given:?} was refused");
        next
    };

    let _ = step(Some((
        None,
        Order::Cheat {
            cheat: Cheat::AllVision { on: true },
        },
    )));
    let spot = rules::DEMO_LANE_CORNERS[1];
    let view = step(Some((
        None,
        Order::Cheat {
            cheat: Cheat::CreateHero {
                hero: HeroId::PUDGE,
                enemy: true,
                at: spot,
            },
        },
    )));
    let hero_a = view
        .player(SlotId(1))
        .and_then(|row| row.unit)
        .expect("hero A in slot 1");

    let view = step(Some((
        None,
        Order::Cheat {
            cheat: Cheat::CreateHero {
                hero: HeroId::SHADOW_FIEND,
                enemy: true,
                at: spot + Vec2::from_ints(200, 0),
            },
        },
    )));
    let hero_b = view
        .player(SlotId(2))
        .and_then(|row| row.unit)
        .expect("hero B in slot 2");

    // Hero B hurts the player's hero so seat 0 records hero B's seat index in its assist ledger.
    let own = view
        .player(SlotId(0))
        .and_then(|row| row.unit)
        .expect("own hero");
    let own_pos = view.unit(own).expect("own unit").pos;
    let _ = step(Some((
        Some(hero_b),
        Order::Cheat {
            cheat: Cheat::Teleport {
                at: own_pos + Vec2::from_ints(150, 0),
            },
        },
    )));
    let mut view = step(Some((
        Some(hero_b),
        Order::Attack {
            target: Target::Unit(own),
        },
    )));
    let hp_before = view.unit(own).expect("own unit").hp;
    for _ in 0..3 * rules::TICKS_PER_SECOND {
        view = step(None);
        if view.unit(own).is_some_and(|u| u.hp < hp_before) {
            break;
        }
    }
    assert!(
        view.unit(own).expect("own unit").hp < hp_before,
        "hero B damaged own hero"
    );

    // Remove the non-last created hero (slot 1), then create another hero that reuses slot 1.
    let view = step(Some((
        Some(hero_a),
        Order::Cheat {
            cheat: Cheat::RemoveHero,
        },
    )));
    assert!(view.player(SlotId(1)).is_none(), "slot 1 is free");

    let view = step(Some((
        None,
        Order::Cheat {
            cheat: Cheat::CreateHero {
                hero: HeroId::PUDGE,
                enemy: true,
                at: spot,
            },
        },
    )));
    assert!(
        view.players.windows(2).all(|w| w[0].slot < w[1].slot),
        "players must be sorted by slot: {:?}",
        view.players.iter().map(|p| p.slot).collect::<Vec<_>>()
    );
    assert!(
        view.talents.windows(2).all(|w| w[0].slot < w[1].slot),
        "talents must be sorted by slot: {:?}",
        view.talents.iter().map(|t| t.slot).collect::<Vec<_>>()
    );
    let hero_c = view
        .player(SlotId(1))
        .and_then(|row| row.unit)
        .expect("hero C looked up via sorted players");

    // Orders to hero C work.
    let from = view.unit(hero_c).expect("hero C stands").pos;
    let to = rules::DEMO_LANE_CORNERS[2];
    let mut view = step(Some((
        Some(hero_c),
        Order::Move {
            target: Target::Pos(to),
        },
    )));
    for _ in 0..2 * rules::TICKS_PER_SECOND {
        view = step(None);
    }
    let now = view.unit(hero_c).expect("hero C stands").pos;
    assert!(
        now.distance_squared(to) < from.distance_squared(to),
        "hero C moved toward {to:?}, stayed at {now:?}"
    );

    // Kill the player's hero with sourceless cheat damage: hero B (slot 2) keeps its assist,
    // and hero C (slot 1, newly inserted before hero B) gets none.
    for _ in 0..10 {
        if view.player(SlotId(0)).expect("own row").respawn_left > 0 {
            break;
        }
        view = step(Some((
            None,
            Order::Cheat {
                cheat: Cheat::Damage {
                    target: Target::None,
                    amount: 1000,
                    kind: DamageKind::Pure,
                },
            },
        )));
    }
    assert!(
        view.player(SlotId(0)).expect("own row").respawn_left > 0,
        "own hero died"
    );
    assert_eq!(
        view.player(SlotId(2)).expect("hero B").assists,
        1,
        "hero B kept its assist credit across seat insertion"
    );
    assert_eq!(
        view.player(SlotId(1)).expect("hero C").assists,
        0,
        "hero C did not inherit hero B's assist credit"
    );
}

/// The ability slot of `ability` on `unit`, as the view lists its book.
fn ability_slot_of(unit: &UnitView, ability: bota_proto::AbilityId) -> AbilitySlot {
    let idx = unit
        .abilities
        .iter()
        .position(|a| a.id == ability)
        .unwrap_or_else(|| panic!("{ability:?} missing from unit book"));
    AbilitySlot(idx as u8)
}

#[test]
fn removing_a_created_hero_with_rot_on_clears_the_rot_mark() {
    use bota_proto::{AbilityId, Inflictor};

    let mut demo = Demo::hero_demo();
    let pudge = demo.spawn_enemy(HeroId::PUDGE);
    let rot = ability_slot_of(demo.unit(pudge), AbilityId::ROT);
    demo.order(pudge, Order::Learn { slot: rot });
    demo.order(
        pudge,
        Order::Cast {
            slot: rot,
            target: Target::None,
        },
    );
    demo.run(2);
    assert!(
        demo.view()
            .projectiles
            .iter()
            .any(|p| p.inflictor == Some(Inflictor::Ability(AbilityId::ROT))),
        "Rot mark is shown while Rot burns"
    );

    demo.cheat_at(pudge, Cheat::RemoveHero);
    demo.run(1);
    assert!(
        demo.view()
            .projectiles
            .iter()
            .all(|p| p.inflictor != Some(Inflictor::Ability(AbilityId::ROT))),
        "Rot mark survived RemoveHero"
    );
}

#[test]
fn removing_a_created_hero_channelling_dismember_ends_stun_bites_and_mark() {
    use bota_proto::{AbilityId, Inflictor, StatusFlags};

    let mut demo = Demo::hero_demo();
    let own = demo.me().unit.expect("own hero");
    // Give own hero high max HP so Dismember bites never kill it and damage is cleanly observable.
    demo.cheat(Cheat::Levels { count: 25 });
    demo.cheat(Cheat::Refresh);
    let pudge = demo.spawn_enemy(HeroId::PUDGE);
    demo.cheat_at(pudge, Cheat::Levels { count: 10 });
    let dismember = ability_slot_of(demo.unit(pudge), AbilityId::DISMEMBER);
    demo.order(pudge, Order::Learn { slot: dismember });
    let own_pos = demo.unit(own).pos;
    demo.cheat_at(
        pudge,
        Cheat::Teleport {
            at: own_pos + Vec2::from_ints(120, 0),
        },
    );
    demo.order(
        pudge,
        Order::Cast {
            slot: dismember,
            target: Target::Unit(own),
        },
    );
    // Advance until Dismember takes hold (cast point finishes and victim is stunned).
    for _ in 0..rules::TICKS_PER_SECOND {
        demo.run(1);
        if demo.unit(own).statuses.bits & StatusFlags::STUNNED != 0 {
            break;
        }
    }
    assert_ne!(
        demo.unit(own).statuses.bits & StatusFlags::STUNNED,
        0,
        "Dismember stunned the victim"
    );
    assert!(
        demo.view()
            .projectiles
            .iter()
            .any(|p| p.inflictor == Some(Inflictor::Ability(AbilityId::DISMEMBER))),
        "Dismember mark is shown during channel"
    );

    demo.cheat_at(pudge, Cheat::RemoveHero);
    assert_eq!(
        demo.unit(own).statuses.bits & StatusFlags::STUNNED,
        0,
        "victim must not remain stunned after RemoveHero"
    );
    assert!(
        demo.view()
            .projectiles
            .iter()
            .all(|p| p.inflictor != Some(Inflictor::Ability(AbilityId::DISMEMBER))),
        "Dismember mark must not survive RemoveHero"
    );
    let hp_after_removal = demo.unit(own).hp;
    // Run through the rest of the channel duration: no phantom bites may reduce HP.
    for _ in 0..4 * rules::TICKS_PER_SECOND {
        demo.run(1);
        let hp = demo.unit(own).hp;
        assert!(
            hp >= hp_after_removal,
            "victim took post-removal Dismember bite: hp {hp} < {hp_after_removal}"
        );
    }
}

#[test]
fn removing_a_created_hero_channelling_a_twin_gate_warp_puts_both_gates_out() {
    use bota_core::DOTA_TWIN_GATES;
    use bota_proto::{EffectId, ObjectiveKind, ObjectiveSet};

    let mut rules = bota_core::solo_mid_rules(map_of(DOTA_ID));
    rules.objectives = ObjectiveSet::of(ObjectiveKind::TwinGates);
    rules.runes = bota_proto::RuneSet::NONE;
    let cfg = MatchConfig {
        map: DOTA_ID,
        rules,
        cheats: true,
        ..config()
    };
    let mut demo = Demo::from_config(&cfg);
    demo.cheat(Cheat::AllVision { on: true });

    let gate_pos = DOTA_TWIN_GATES[0].at;
    let far_gate_pos = DOTA_TWIN_GATES[1].at;
    // Stand own hero near the far gate so Radiant sees both gates' glow.
    demo.teleport(far_gate_pos + Vec2::from_ints(0, 170));
    let gate_id = demo
        .view()
        .units
        .iter()
        .find(|u| u.kind == UnitKind::TwinGate && u.pos == gate_pos)
        .expect("north-west Twin Gate")
        .id;

    demo.create_hero(HeroId::PUDGE, false, gate_pos + Vec2::from_ints(0, -170));
    let created = demo
        .view()
        .player(SlotId(1))
        .and_then(|row| row.unit)
        .expect("created hero");
    demo.order(
        created,
        Order::Move {
            target: Target::Unit(gate_id),
        },
    );
    for _ in 0..2 * rules::TICKS_PER_SECOND {
        demo.run(1);
        let lit = demo
            .units(UnitKind::TwinGate)
            .filter(|g| g.effects.iter().any(|e| e.id == EffectId::TWIN_GATE_ACTIVE))
            .count();
        if lit == 2 {
            break;
        }
    }
    assert_eq!(
        demo.units(UnitKind::TwinGate)
            .filter(|g| g.effects.iter().any(|e| e.id == EffectId::TWIN_GATE_ACTIVE))
            .count(),
        2,
        "both Twin Gates glow while channelling warp"
    );

    demo.cheat_at(created, Cheat::RemoveHero);
    demo.run(1);
    let still_lit = demo
        .units(UnitKind::TwinGate)
        .filter(|g| g.effects.iter().any(|e| e.id == EffectId::TWIN_GATE_ACTIVE))
        .count();
    assert_eq!(still_lit, 0, "Twin Gates stayed lit after RemoveHero");
}

#[test]
fn removing_a_created_hero_channelling_an_outpost_capture_releases_capture_progress() {
    use bota_core::CAPTURE_TICKS;
    use bota_proto::{ObjectiveKind, ObjectiveSet, StatusFlags};

    let dota_map = MapId(0);
    let mut rules = default_rules(map_of(dota_map));
    rules.objectives = ObjectiveSet::of(ObjectiveKind::Outposts);
    rules.runes = bota_proto::RuneSet::NONE;
    let cfg = MatchConfig {
        map: dota_map,
        rules,
        cheats: true,
        ..config()
    };
    let mut demo = Demo::from_config(&cfg);
    demo.cheat(Cheat::AllVision { on: true });
    demo.cheat(Cheat::StartGame);
    demo.run(2);

    // Bring down Dire's mid tier-1 and tier-2 towers so Dire's Outpost loses its capture guard.
    for tier in [1u8, 2u8] {
        let (_, _, tower_pos) = *map_of(dota_map)
            .dire_towers
            .iter()
            .find(|(lane, t, _)| *lane == rules::LANE_MID && *t == tier)
            .expect("a Dire mid tower");
        let tower = demo
            .view()
            .units
            .iter()
            .find(|u| u.kind == UnitKind::Tower && u.pos == tower_pos)
            .expect("Dire mid tower")
            .id;
        for _ in 0..20 {
            if demo.view().unit(tower).is_none() {
                break;
            }
            demo.cheat(Cheat::Damage {
                target: Target::Unit(tower),
                amount: 1000,
                kind: DamageKind::Pure,
            });
        }
        assert!(demo.view().unit(tower).is_none(), "Dire mid T{tier} fell");
    }

    let dire_outpost_pos = map_of(dota_map)
        .outposts
        .iter()
        .find(|o| o.home == Team::Dire)
        .expect("Dire outpost")
        .at;
    let outpost = demo
        .view()
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Outpost && u.pos == dire_outpost_pos)
        .expect("Dire outpost unit")
        .id;
    assert_eq!(demo.unit(outpost).team, Team::Dire);

    // Spawn a created Radiant hero beside Dire's Outpost and channel halfway through capture.
    demo.create_hero(
        HeroId::PUDGE,
        false,
        dire_outpost_pos + Vec2::from_ints(120, 0),
    );
    let created = demo
        .view()
        .player(SlotId(1))
        .and_then(|row| row.unit)
        .expect("created hero");
    demo.order(
        created,
        Order::Move {
            target: Target::Unit(outpost),
        },
    );
    for _ in 0..rules::TICKS_PER_SECOND {
        demo.run(1);
        if demo.unit(created).statuses.bits & StatusFlags::CHANNELLING != 0 {
            break;
        }
    }
    assert_ne!(
        demo.unit(created).statuses.bits & StatusFlags::CHANNELLING,
        0,
        "created hero is channelling Outpost capture"
    );
    demo.run(CAPTURE_TICKS / 2);
    assert_eq!(
        demo.unit(outpost).team,
        Team::Dire,
        "halfway, not yet captured"
    );

    // Remove the created hero mid-capture.
    demo.cheat_at(created, Cheat::RemoveHero);

    // Now the player's own Radiant hero channels the same Outpost: it must take a full
    // CAPTURE_TICKS from scratch rather than inheriting the removed hero's progress.
    demo.teleport(dire_outpost_pos + Vec2::from_ints(120, 0));
    demo.step(&[Order::Move {
        target: Target::Unit(outpost),
    }]);
    assert_eq!(demo.rejected[0], []);
    let mut channel_ticks = 0u32;
    for _ in 0..2 * CAPTURE_TICKS {
        demo.run(1);
        if demo.unit(outpost).team == Team::Radiant {
            break;
        }
        if demo
            .hero()
            .is_some_and(|h| h.statuses.bits & StatusFlags::CHANNELLING != 0)
        {
            channel_ticks += 1;
        }
    }
    assert_eq!(
        demo.unit(outpost).team,
        Team::Radiant,
        "player hero completed the capture"
    );
    assert_eq!(
        channel_ticks, CAPTURE_TICKS,
        "player hero inherited removed hero's capture progress"
    );
}

#[test]
fn unlearning_abilities_turns_off_active_rot_and_stops_its_burn() {
    use bota_proto::{AbilityId, EffectId, Inflictor};

    let mut demo = Demo::hero_demo();
    let pudge = demo.spawn_enemy(HeroId::PUDGE);
    let rot = ability_slot_of(demo.unit(pudge), AbilityId::ROT);
    demo.order(pudge, Order::Learn { slot: rot });
    demo.order(
        pudge,
        Order::Cast {
            slot: rot,
            target: Target::None,
        },
    );
    demo.run(2);
    assert!(
        demo.unit(pudge)
            .effects
            .iter()
            .any(|e| e.id == EffectId::ROT),
        "Rot is active before unlearning"
    );

    demo.cheat_at(pudge, Cheat::UnlearnAbilities);
    let world = demo.local.world();
    let real = world.seats[1].unit.expect("Pudge");
    let sheet = world.view_full();
    assert_eq!(
        sheet.unit(crate::game::wire_id(real)).unwrap().abilities[usize::from(rot.0)].level,
        Some(0),
        "Rot level was zeroed"
    );
    assert_eq!(
        demo.unit(pudge).abilities[usize::from(rot.0)].level,
        Some(0),
        "the player, who orders the hero, is told its level"
    );
    assert!(
        !demo.unit(pudge).abilities[usize::from(rot.0)].on,
        "Rot toggle must be off after unlearning"
    );
    assert!(
        demo.unit(pudge)
            .effects
            .iter()
            .all(|e| e.id != EffectId::ROT),
        "Rot effect must not remain after unlearning"
    );
    assert!(
        demo.view()
            .projectiles
            .iter()
            .all(|p| p.inflictor != Some(Inflictor::Ability(AbilityId::ROT))),
        "Rot mark must not remain after unlearning"
    );
    let hp_after = demo.unit(pudge).hp;
    for _ in 0..rules::TICKS_PER_SECOND {
        demo.run(1);
        let hp = demo.unit(pudge).hp;
        assert!(
            hp >= hp_after,
            "Pudge kept taking Rot burn after unlearning: hp {hp} < {hp_after}"
        );
    }
}

#[test]
fn unlearning_abilities_cancels_an_active_dismember_channel() {
    use bota_proto::{AbilityId, EffectId, EventKind, Inflictor, StatusFlags};

    let mut demo = Demo::hero_demo();
    let own = demo.me().unit.expect("own hero");
    demo.cheat(Cheat::Levels { count: 25 });
    demo.cheat(Cheat::Refresh);
    let pudge = demo.spawn_enemy(HeroId::PUDGE);
    demo.cheat_at(pudge, Cheat::Levels { count: 10 });
    let dismember = ability_slot_of(demo.unit(pudge), AbilityId::DISMEMBER);
    demo.order(pudge, Order::Learn { slot: dismember });
    let own_pos = demo.unit(own).pos;
    demo.cheat_at(
        pudge,
        Cheat::Teleport {
            at: own_pos + Vec2::from_ints(120, 0),
        },
    );
    demo.order(
        pudge,
        Order::Cast {
            slot: dismember,
            target: Target::Unit(own),
        },
    );
    for _ in 0..rules::TICKS_PER_SECOND {
        demo.run(1);
        if demo.unit(own).statuses.bits & StatusFlags::STUNNED != 0 {
            break;
        }
    }
    assert_ne!(
        demo.unit(own).statuses.bits & StatusFlags::STUNNED,
        0,
        "Dismember stunned the victim"
    );
    assert!(
        demo.unit(own)
            .effects
            .iter()
            .any(|e| e.id == EffectId::DISMEMBERED),
        "victim wears Dismembered effect"
    );
    assert_ne!(
        demo.unit(pudge).statuses.bits & StatusFlags::CHANNELLING,
        0,
        "Pudge is channelling Dismember"
    );

    demo.cheat_at(pudge, Cheat::UnlearnAbilities);
    assert_eq!(
        demo.unit(pudge).statuses.bits & StatusFlags::CHANNELLING,
        0,
        "Pudge must stop channelling Dismember after unlearning"
    );
    assert_eq!(
        demo.unit(own).statuses.bits & StatusFlags::STUNNED,
        0,
        "victim must not remain stunned after Dismember is unlearned"
    );
    assert!(
        demo.unit(own)
            .effects
            .iter()
            .all(|e| e.id != EffectId::DISMEMBERED),
        "victim must not keep Dismembered effect after unlearning"
    );
    assert!(
        demo.view()
            .projectiles
            .iter()
            .all(|p| p.inflictor != Some(Inflictor::Ability(AbilityId::DISMEMBER))),
        "Dismember mark must be cleared when unlearned"
    );
    // Run through the rest of the channel duration: no magical Dismember bites may land.
    for _ in 0..4 * rules::TICKS_PER_SECOND {
        let streams = demo.local.step(&[&[]]).expect("a step");
        for msg in streams.into_iter().flatten() {
            if let ServerMsg::Events { events, .. } = msg {
                for event in events {
                    if let EventKind::Damaged {
                        target,
                        kind: DamageKind::Magical,
                        ..
                    } = event
                    {
                        assert_ne!(
                            target, own,
                            "victim took magical Dismember bite after unlearning"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn deferred_cast_point_wait_overflow_on_a_controlled_hero_refuses_to_the_giver() {
    use bota_proto::AbilityId;

    let mut demo = Demo::hero_demo();
    let sf = demo.spawn_enemy(HeroId::SHADOW_FIEND);
    demo.cheat_at(sf, Cheat::Levels { count: 10 });
    let requiem = ability_slot_of(demo.unit(sf), AbilityId::REQUIEM);
    let raze = ability_slot_of(demo.unit(sf), AbilityId::RAZE_NEAR);
    demo.order(sf, Order::Learn { slot: requiem });
    demo.order(sf, Order::Learn { slot: raze });
    // Requiem of Souls has a 1.67 s (50-tick) cast point, long enough to overflow the
    // cast-point wait queue (32 entries) at one order per tick through the delay line.
    demo.order(
        sf,
        Order::Cast {
            slot: requiem,
            target: Target::None,
        },
    );
    assert_ne!(
        demo.unit(sf).statuses.bits & bota_proto::StatusFlags::CASTING,
        0,
        "Shadow Fiend stands in Requiem's cast point"
    );

    let cast_raze = Order::Cast {
        slot: raze,
        target: Target::None,
    };
    for _ in 0..rules::MAX_QUEUED_ORDERS {
        demo.order(sf, cast_raze);
    }
    assert_ne!(
        demo.unit(sf).statuses.bits & bota_proto::StatusFlags::CASTING,
        0,
        "still in Requiem's cast point when the 33rd cast arrives"
    );
    demo.step_naming(&[(Some(sf), cast_raze)]);
    assert_eq!(
        demo.rejected[0],
        [RejectReason::QueueFull],
        "the giver must receive QueueFull when overflowing a controlled hero's cast-point wait"
    );
}

#[test]
fn deferred_cast_point_wait_refusal_on_release_goes_to_the_giver() {
    use bota_proto::AbilityId;

    let mut pair = Pair::hero_demo(true);
    let pudge = pair.dire_creates_an_ally();
    let hook = ability_slot_of(
        pair.view(1).unit(pudge).expect("pudge stands"),
        AbilityId::MEAT_HOOK,
    );
    pair.give(1, Some(pudge), Order::Learn { slot: hook });
    assert_eq!(pair.rejected[1], []);
    let aim = pair.view(1).unit(pudge).expect("pudge").pos + Vec2::from_ints(-400, -400);
    let cast_hook = Order::Cast {
        slot: hook,
        target: Target::Pos(aim),
    };
    // Seat 1 casts Meat Hook on the created hero, then while in its cast point issues a second
    // cast that waits for release; once the first cast fires, Meat Hook is on cooldown and the
    // waiting cast must be refused to Seat 1 (not Seat 0 and not dropped on the created seat).
    pair.give(1, Some(pudge), cast_hook);
    assert_eq!(pair.rejected[1], []);
    assert!(
        pair.view(1).unit(pudge).expect("pudge").cast.is_some(),
        "Pudge stands in Meat Hook's cast point"
    );
    pair.give(1, Some(pudge), cast_hook);
    assert_eq!(pair.rejected[1], [], "second cast waited behind cast point");

    let mut seat1_refusals = Vec::new();
    let mut seat0_refusals = Vec::new();
    for _ in 0..rules::TICKS_PER_SECOND {
        pair.run(1);
        seat0_refusals.extend_from_slice(&pair.rejected[0]);
        seat1_refusals.extend_from_slice(&pair.rejected[1]);
        if !seat1_refusals.is_empty() {
            break;
        }
    }
    assert_eq!(
        seat1_refusals,
        [RejectReason::OnCooldown],
        "Seat 1 must hear OnCooldown when its waiting cast is released"
    );
    assert_eq!(seat0_refusals, [], "Seat 0 gave no order");
}

#[test]
fn deferred_shift_queued_order_refusal_on_take_up_goes_to_the_giver() {
    use bota_proto::AbilityId;

    let mut pair = Pair::hero_demo(true);
    let pudge = pair.dire_creates_an_ally();
    let hook = ability_slot_of(
        pair.view(1).unit(pudge).expect("pudge stands"),
        AbilityId::MEAT_HOOK,
    );
    pair.give(1, Some(pudge), Order::Learn { slot: hook });
    assert_eq!(pair.rejected[1], []);
    let from = pair.view(1).unit(pudge).expect("pudge").pos;
    let nearby = from + Vec2::from_ints(120, 0);
    // Walk a short distance, then Shift-queue Meat Hook behind the walk from Seat 1.
    pair.give(
        1,
        Some(pudge),
        Order::Move {
            target: Target::Pos(nearby),
        },
    );
    assert_eq!(pair.rejected[1], []);

    pair.seq += 1;
    let queued = [OutgoingOrder {
        seq: pair.seq,
        unit: Some(pudge),
        order: Order::Cast {
            slot: hook,
            target: Target::Pos(nearby + Vec2::from_ints(400, 0)),
        },
        seen: pair.local.tick(),
        queue: true,
    }];
    let streams = pair.local.step(&[&[], &queued]).expect("a step");
    pair.take(streams);
    assert_eq!(pair.rejected[1], [], "queued cast was admitted");

    // Empty the created hero's mana while it walks so the queued cast fails on take-up.
    pair.give(
        1,
        Some(pudge),
        Order::Cheat {
            cheat: Cheat::SetPools {
                health: 100,
                mana: 0,
            },
        },
    );
    assert_eq!(pair.rejected[1], []);

    let mut seat1_refusals = Vec::new();
    let mut seat0_refusals = Vec::new();
    for _ in 0..3 * rules::TICKS_PER_SECOND {
        pair.run(1);
        seat0_refusals.extend_from_slice(&pair.rejected[0]);
        seat1_refusals.extend_from_slice(&pair.rejected[1]);
        if !seat1_refusals.is_empty() {
            break;
        }
    }
    assert_eq!(
        seat1_refusals,
        [RejectReason::NotEnoughMana],
        "Seat 1 must hear NotEnoughMana when its Shift-queued cast fails on take-up"
    );
    assert_eq!(seat0_refusals, [], "Seat 0 gave no order");
}

#[test]
fn removing_a_created_hero_removes_ground_items_it_owned() {
    use bota_proto::ItemSlot;

    let mut demo = Demo::hero_demo();
    let hero_a = demo.spawn_enemy(HeroId::PUDGE);
    let slot = demo.row_of(hero_a).slot;
    demo.cheat_at(
        hero_a,
        Cheat::Item {
            item: ItemId::BLINK_DAGGER,
        },
    );
    demo.order(
        hero_a,
        Order::Put {
            slot: ItemSlot(0),
            target: Target::None,
        },
    );
    for _ in 0..rules::TICKS_PER_SECOND {
        demo.run(1);
        if demo
            .view()
            .loot
            .iter()
            .any(|loot| loot.item == ItemId::BLINK_DAGGER)
        {
            break;
        }
    }
    assert!(
        demo.view()
            .loot
            .iter()
            .any(|loot| loot.item == ItemId::BLINK_DAGGER),
        "dropped Blink Dagger lies on the ground"
    );

    demo.cheat_at(hero_a, Cheat::RemoveHero);
    assert!(
        demo.view()
            .loot
            .iter()
            .all(|loot| loot.item != ItemId::BLINK_DAGGER),
        "ground items owned by the removed hero must be removed with it"
    );

    // Spawning another hero in the reused slot finds nothing left on the ground from the old hero.
    let hero_b = demo.spawn_enemy(HeroId::SHADOW_FIEND);
    assert_eq!(demo.row_of(hero_b).slot, slot);
    assert!(demo.view().loot.is_empty());
}

#[test]
fn items_of_a_removed_hero_held_by_another_unit_become_that_holders() {
    use bota_proto::ItemSlot;

    // Sandbox map (DEMO_ID): items have prices and selling refunds gold.
    let mut demo = Demo::on(DEMO_ID);
    demo.cheat(Cheat::AllVision { on: true });
    let own = demo.me().unit.expect("own hero");
    let home = bota_core::fountain_landing_aim(map_of(DEMO_ID), Team::Radiant);
    demo.teleport(home);

    // Create an allied Radiant hero beside the player's hero at the Radiant fountain.
    demo.create_hero(HeroId::PUDGE, false, home + Vec2::from_ints(100, 0));
    let hero_a = demo
        .view()
        .player(SlotId(1))
        .and_then(|row| row.unit)
        .expect("ally hero A in slot 1");
    demo.cheat_at(
        hero_a,
        Cheat::Item {
            item: ItemId::BLINK_DAGGER,
        },
    );
    // Hero A hands its Blink Dagger to the player's own hero.
    demo.order(
        hero_a,
        Order::Put {
            slot: ItemSlot(0),
            target: Target::Unit(own),
        },
    );
    for _ in 0..2 * rules::TICKS_PER_SECOND {
        demo.run(1);
        if demo
            .unit(own)
            .items
            .iter()
            .flatten()
            .any(|item| item.id == ItemId::BLINK_DAGGER)
        {
            break;
        }
    }
    let blink_slot = demo
        .unit(own)
        .items
        .iter()
        .position(|slot| {
            slot.as_ref()
                .is_some_and(|item| item.id == ItemId::BLINK_DAGGER)
        })
        .expect("player hero holds hero A's Blink Dagger");
    assert_eq!(
        demo.unit(own).items[blink_slot]
            .as_ref()
            .expect("item")
            .owner,
        SlotId(1),
        "before removal, hero A owns the handed item"
    );
    // Before removal, the player cannot sell hero A's item.
    demo.step(&[Order::Sell {
        slot: ItemSlot(blink_slot as u8),
    }]);
    assert_eq!(demo.rejected[0], [RejectReason::NotYourItem]);

    // Remove hero A, then spawn hero B reusing SlotId(1).
    demo.cheat_at(hero_a, Cheat::RemoveHero);
    let owner_after = demo.unit(own).items[blink_slot]
        .as_ref()
        .expect("player still holds Blink Dagger")
        .owner;
    assert_eq!(
        owner_after,
        SlotId(0),
        "held item must transfer ownership to its holder (and never carry a sentinel)"
    );
    assert_ne!(owner_after, SlotId(u8::MAX));

    demo.create_hero(HeroId::SHADOW_FIEND, false, home + Vec2::from_ints(100, 0));
    let hero_b_row = demo.view().player(SlotId(1)).expect("hero B reused slot 1");
    let hero_b_gold_before = hero_b_row.gold.expect("ally gold visible");

    // The player (new owner) can now sell the Blink Dagger and receives the gold; hero B gets none.
    let own_gold_before = demo.me().gold.expect("own gold");
    demo.step(&[Order::Sell {
        slot: ItemSlot(blink_slot as u8),
    }]);
    assert_eq!(demo.rejected[0], [], "holder can sell the transferred item");
    assert_eq!(
        demo.me().gold.expect("own gold"),
        own_gold_before + 2250 / 2,
        "holder received the sale gold"
    );
    assert_eq!(
        demo.view().player(SlotId(1)).expect("hero B").gold,
        Some(hero_b_gold_before),
        "next hero in slot 1 received nothing"
    );
}

#[test]
fn aimed_body_cheats_on_a_dead_created_hero_refuse_with_hero_dead_like_own_dead_hero() {
    use bota_proto::ModifierSpec;

    let mut demo = Demo::hero_demo();
    let pudge = demo.spawn_enemy(HeroId::PUDGE);
    let spot = rules::DEMO_LANE_CORNERS[1];
    let body_cheats = [
        Cheat::Teleport { at: spot },
        Cheat::ApplyModifier {
            target: Target::None,
            spec: ModifierSpec::NOMINAL,
            ticks: 30,
        },
        Cheat::ClearModifiers {
            target: Target::None,
        },
        Cheat::SpellImmunity {
            target: Target::None,
            ticks: 30,
        },
        Cheat::SetPools {
            health: 50,
            mana: 50,
        },
        Cheat::MaxAbilities,
        Cheat::UnlearnAbilities,
    ];

    // Kill own hero first and record that each body cheat returns HeroDead.
    demo.kill_hero();
    for cheat in body_cheats {
        demo.step(&[Order::Cheat { cheat }]);
        assert_eq!(
            demo.rejected[0],
            [RejectReason::HeroDead],
            "own dead hero must refuse {cheat:?} with HeroDead"
        );
    }
    demo.cheat(Cheat::Respawn);

    // Kill the created hero: every body-requiring cheat must give the same HeroDead refusal.
    demo.cheat_at(pudge, Cheat::Suicide);
    assert!(
        demo.view()
            .player(SlotId(1))
            .expect("created hero's seat")
            .respawn_left
            > 0,
        "created hero lies dead"
    );
    for cheat in body_cheats {
        demo.step_naming(&[(Some(pudge), Order::Cheat { cheat })]);
        assert_eq!(
            demo.rejected[0],
            [RejectReason::HeroDead],
            "dead created hero must refuse {cheat:?} with HeroDead"
        );
    }
    // Removing a dead created hero still works.
    demo.cheat_at(pudge, Cheat::RemoveHero);
    assert!(demo.view().player(SlotId(1)).is_none());
}

#[test]
fn hero_scoped_cheats_aimed_at_an_illusion_are_refused_as_not_a_hero_and_never_hit_giver() {
    use bota_proto::{RuneKind, RuneSet};

    let map = DOTA_ID;
    let mut rules = bota_core::solo_mid_rules(map_of(DOTA_ID));
    rules.objectives = bota_proto::ObjectiveSet::NONE;
    rules.runes = RuneSet::of(RuneKind::Illusion);
    let cfg = MatchConfig {
        map,
        rules,
        cheats: true,
        ..config()
    };
    let mut demo = Demo::from_config(&cfg);
    demo.cheat(Cheat::AllVision { on: true });

    let rune_spot = map_of(map).rune_spots[0].at;
    demo.create_hero(HeroId::PUDGE, false, rune_spot + Vec2::from_ints(120, 0));
    let pudge = demo
        .view()
        .player(SlotId(1))
        .and_then(|row| row.unit)
        .expect("created Pudge");
    demo.cheat(Cheat::SpawnRune {
        kind: RuneKind::Illusion,
        at: rune_spot,
    });
    let rune = demo.view().runes.first().expect("Illusion rune spawned").id;
    demo.order(
        pudge,
        Order::Move {
            target: Target::Unit(rune),
        },
    );
    let mut illusion = None;
    for _ in 0..3 * rules::TICKS_PER_SECOND {
        demo.run(1);
        illusion = demo
            .view()
            .units
            .iter()
            .find(|u| {
                u.kind == UnitKind::Hero
                    && u.owner == Some(SlotId(1))
                    && u.id != pudge
                    && u.effects
                        .iter()
                        .any(|e| e.id == bota_proto::EffectId::ILLUSION)
            })
            .map(|u| u.id);
        if illusion.is_some() {
            break;
        }
    }
    let illusion = illusion.expect("created hero's rune illusion");

    let own_gold_before = demo.me().gold;
    let own_level_before = demo.me().level;
    for cheat in [
        Cheat::Suicide,
        Cheat::Gold { amount: 1000 },
        Cheat::Levels { count: 2 },
        Cheat::Item {
            item: ItemId::BLINK_DAGGER,
        },
        Cheat::Invulnerable { on: true },
        Cheat::ResetHero,
        Cheat::Respawn,
        Cheat::ResetBuyback,
        Cheat::RemoveHero,
        Cheat::MaxAbilities,
        Cheat::UnlearnAbilities,
    ] {
        demo.step_naming(&[(Some(illusion), Order::Cheat { cheat })]);
        assert_eq!(
            demo.rejected[0],
            [RejectReason::NotAHero],
            "{cheat:?} aimed at a created hero's illusion must be refused as NotAHero"
        );
    }
    assert_eq!(
        demo.me().respawn_left,
        0,
        "Suicide aimed at an illusion must never kill the giver's hero"
    );
    assert_eq!(demo.me().gold, own_gold_before, "giver's gold untouched");
    assert_eq!(demo.me().level, own_level_before, "giver's level untouched");
}

#[test]
fn a_match_without_cheats_refuses_every_order_kind_aimed_at_another_players_hero() {
    use bota_proto::ItemSlot;

    let mut pair = Pair::on(DEMO_ID, false);
    let enemy = pair.walk_until_seat0_sees_seat1();
    assert_eq!(
        pair.local
            .handle_of(0, pair.local.hero_of(1).expect("seat 1 hero")),
        Some(enemy)
    );
    for cheat in PANEL_CHEATS {
        for (unit, why) in [
            (None, RejectReason::NoCheats),
            (Some(enemy), RejectReason::NotYourUnit),
        ] {
            pair.give(0, unit, Order::Cheat { cheat });
            assert_eq!(pair.rejected[0], [why], "{cheat:?} aimed at {unit:?}");
        }
    }
    for order in [
        Order::Move {
            target: Target::None,
        },
        Order::Attack {
            target: Target::None,
        },
        Order::Cast {
            slot: AbilitySlot(0),
            target: Target::None,
        },
        Order::Buy {
            item: ItemId::IRON_BRANCH,
        },
        Order::Sell { slot: ItemSlot(0) },
        Order::Swap {
            from: ItemSlot(0),
            to: ItemSlot(1),
        },
        Order::Learn {
            slot: AbilitySlot(0),
        },
        Order::LearnAttributeBonus,
        Order::Buyback,
    ] {
        pair.give(0, Some(enemy), order);
        assert_eq!(
            pair.rejected[0],
            [RejectReason::NotYourUnit],
            "without cheats, {order:?} naming Seat 1's hero must be refused"
        );
    }

    // Team-scoped Glyph and Scan naming the enemy hero still affect only Radiant's own side.
    let wait = default_rules(map_of(DEMO_ID)).pregame_ticks + rules::GLYPH_FIRST_USE_AFTER_HORN;
    pair.run(wait);
    let charges_before = [
        pair.local.world_mut().scan_ledger(0).charges,
        pair.local.world_mut().scan_ledger(1).charges,
    ];
    pair.give(0, Some(enemy), Order::Glyph);
    assert_eq!(pair.rejected[0], []);
    pair.give(
        0,
        Some(enemy),
        Order::Scan {
            at: rules::DEMO_LANE_CORNERS[1],
        },
    );
    assert_eq!(pair.rejected[0], []);
    let world = pair.local.world_mut();
    let now = world.tick;
    assert!(
        world.glyphs[0].ready_after(now) > 0,
        "Radiant's Glyph spent"
    );
    assert!(
        world.glyphs[1].ready_after(now) == 0,
        "Dire's Glyph untouched"
    );
    assert_eq!(
        [world.scan_ledger(0).charges, world.scan_ledger(1).charges,],
        [charges_before[0] - 1, charges_before[1]],
        "only Radiant's Scan spent"
    );
}

#[test]
fn with_cheats_on_a_player_cannot_control_buy_learn_or_cheat_another_players_hero() {
    let mut pair = Pair::hero_demo(true);
    let other = pair
        .view(0)
        .player(SlotId(1))
        .and_then(|row| row.unit)
        .expect("Seat 1's hero in Seat 0's snapshot");
    assert_eq!(
        pair.local
            .handle_of(0, pair.local.hero_of(1).expect("seat 1 hero")),
        Some(other)
    );
    let dire_gold_before = pair.local.world_mut().seats[1].gold;
    for order in [
        Order::Move {
            target: Target::None,
        },
        Order::Attack {
            target: Target::None,
        },
        Order::Cast {
            slot: AbilitySlot(0),
            target: Target::None,
        },
        Order::Buy {
            item: ItemId::BLINK_DAGGER,
        },
        Order::Learn {
            slot: AbilitySlot(0),
        },
        Order::Buyback,
        Order::Cheat {
            cheat: Cheat::RemoveHero,
        },
        Order::Cheat {
            cheat: Cheat::MaxAbilities,
        },
        Order::Cheat {
            cheat: Cheat::UnlearnAbilities,
        },
        Order::Cheat {
            cheat: Cheat::Gold { amount: 5_000 },
        },
        Order::Cheat {
            cheat: Cheat::Suicide,
        },
    ] {
        pair.give(0, Some(other), order);
        assert_eq!(
            pair.rejected[0],
            [RejectReason::NotYourUnit],
            "with cheats on, {order:?} naming another player's hero must be refused"
        );
    }
    assert_eq!(
        pair.view(1).player(SlotId(1)).expect("Seat 1").respawn_left,
        0,
        "Seat 1's hero stayed alive"
    );
    assert_eq!(
        pair.view(1).player(SlotId(1)).expect("Seat 1").level,
        1,
        "Seat 1's level untouched"
    );
    assert_eq!(
        pair.local.world_mut().seats[1].gold,
        dire_gold_before,
        "Seat 1's gold untouched"
    );
}

#[test]
fn a_full_queue_refuses_a_queued_order_for_a_controlled_hero_to_the_giver() {
    use crate::game::{Command, RefusedOrder, wire_id};

    let mut pair = Pair::hero_demo(true);
    pair.dire_creates_an_ally();
    let giver = SlotId(1);
    let world = pair.local.world_mut();
    let hero = world
        .seats
        .last()
        .and_then(|seat| seat.unit)
        .expect("the created hero");
    assert!(
        world.seats.last().is_some_and(|seat| seat.slot > giver),
        "the hero belongs to a seat of its own"
    );
    let far = rules::DEMO_LANE_CORNERS[0];
    let command = |seq: u32, queue: bool| Command {
        slot: giver,
        unit: Some(wire_id(hero)),
        order: Order::Move {
            target: Target::Pos(far),
        },
        queue,
        seq,
    };
    // The trusted path does not check capacity beforehand, so the queue itself has to refuse.
    let overflow = rules::MAX_QUEUED_ORDERS as u32 + 2;
    let commands: Vec<Command> = (1..=overflow).map(|seq| command(seq, seq > 1)).collect();
    world.advance_trusted(&commands);
    assert_eq!(
        world.refused,
        [RefusedOrder {
            slot: giver,
            seq: overflow,
            reason: RejectReason::QueueFull,
        }]
    );
}

#[test]
fn unlearning_a_spell_the_hero_walks_to_cast_ends_the_walk() {
    use bota_proto::AbilityId;

    let mut demo = Demo::hero_demo();
    let own = demo.me().unit.expect("own hero");
    let pudge = demo.spawn_enemy(HeroId::PUDGE);
    demo.cheat_at(pudge, Cheat::Levels { count: 10 });
    let dismember = ability_slot_of(demo.unit(pudge), AbilityId::DISMEMBER);
    demo.order(pudge, Order::Learn { slot: dismember });
    let start = demo.unit(pudge).pos;
    demo.order(
        pudge,
        Order::Cast {
            slot: dismember,
            target: Target::Unit(own),
        },
    );
    demo.run(10);
    let walking = demo.unit(pudge).pos;
    assert_ne!(walking, start, "Pudge walks toward Dismember's target");

    demo.cheat_at(pudge, Cheat::UnlearnAbilities);
    let stopped = demo.unit(pudge).pos;
    demo.run(30);
    assert_eq!(
        demo.unit(pudge).pos,
        stopped,
        "Pudge keeps walking to cast the spell it no longer knows"
    );
}

#[test]
fn removing_a_created_hero_that_a_hook_drags_takes_the_hook_away() {
    use bota_proto::{AbilityId, Inflictor, StatusFlags};

    let mut demo = Demo::hero_demo();
    let hooker = demo.spawn_enemy(HeroId::PUDGE);
    let hook = ability_slot_of(demo.unit(hooker), AbilityId::MEAT_HOOK);
    demo.order(hooker, Order::Learn { slot: hook });
    let spot = demo.unit(hooker).pos + Vec2::from_ints(400, 0);
    demo.create_hero(HeroId::SHADOW_FIEND, false, spot);
    let victim = demo
        .view()
        .players
        .last()
        .and_then(|row| row.unit)
        .expect("the victim's hero");
    assert_ne!(victim, hooker);
    demo.order(
        hooker,
        Order::Cast {
            slot: hook,
            target: Target::Pos(demo.unit(victim).pos),
        },
    );
    let chain = |demo: &Demo| {
        demo.view()
            .projectiles
            .iter()
            .any(|p| p.inflictor == Some(Inflictor::Ability(AbilityId::MEAT_HOOK)))
    };
    for _ in 0..2 * rules::TICKS_PER_SECOND {
        demo.run(1);
        if demo.unit(victim).statuses.bits & StatusFlags::STUNNED != 0 {
            break;
        }
    }
    assert_ne!(
        demo.unit(victim).statuses.bits & StatusFlags::STUNNED,
        0,
        "the hook caught the victim"
    );
    assert!(chain(&demo), "the hook's chain is shown");

    demo.cheat_at(victim, Cheat::RemoveHero);
    assert!(
        !chain(&demo),
        "a hook that held the removed hero was still flying"
    );
}

#[test]
fn removing_a_created_hero_takes_away_the_bursts_it_left() {
    use bota_proto::{AbilityId, Inflictor};

    let mut demo = Demo::hero_demo();
    let fiend = demo.spawn_enemy(HeroId::SHADOW_FIEND);
    let raze = ability_slot_of(demo.unit(fiend), AbilityId::RAZE_NEAR);
    demo.order(fiend, Order::Learn { slot: raze });
    demo.order(
        fiend,
        Order::Cast {
            slot: raze,
            target: Target::None,
        },
    );
    let burst = |demo: &Demo| {
        demo.view()
            .projectiles
            .iter()
            .any(|p| p.inflictor == Some(Inflictor::Ability(AbilityId::RAZE_NEAR)))
    };
    for _ in 0..rules::TICKS_PER_SECOND {
        demo.run(1);
        if burst(&demo) {
            break;
        }
    }
    assert!(burst(&demo), "the raze leaves a burst");

    demo.cheat_at(fiend, Cheat::RemoveHero);
    assert!(!burst(&demo), "the removed hero's burst was still shown");
}

/// Where a hero stands far from both fountains of the hero demo: the lane's first corner.
const FAR_FROM_SHOPS: Vec2 = rules::DEMO_LANE_CORNERS[1];
/// The same on the Dota map: its middle.
const DOTA_MIDDLE: Vec2 = Vec2::from_ints(8000, 8000);

/// An item the secret shop alone sells on the Dota map.
fn secret_item() -> ItemId {
    bota_core::sold_items()
        .filter_map(bota_core::item_def)
        .find(|def| def.secret_shop && def.stock.is_none() && def.recipes().next().is_none())
        .expect("a catalogued secret-shop item")
        .id
}

/// Walks the seat's hero to `FAR_FROM_SHOPS` and buys `item`: what the hero and its stash hold after.
fn buy_far_from_the_shops(map: MapId, preset: RulePreset, far: Vec2, item: ItemId) -> (bool, bool) {
    let mut demo = Demo::on_preset(map, preset);
    demo.run(1);
    demo.cheat(Cheat::Gold { amount: 9_000 });
    demo.teleport(far);
    demo.run(1);
    let hero = demo.hero().expect("the hero stands").pos;
    assert!(
        map_of(map)
            .fountains
            .iter()
            .all(|fountain| !near(hero, *fountain, rules::SHOP_RANGE)),
        "the hero stands at {hero:?}, away from either shop"
    );
    demo.step(&[Order::Buy { item }]);
    demo.run(1);
    let carried = demo
        .hero()
        .is_some_and(|unit| unit.items.iter().flatten().any(|held| held.id == item));
    let stashed = demo
        .me()
        .stash
        .iter()
        .flatten()
        .flatten()
        .any(|held| held.id == item);
    (carried, stashed)
}

#[test]
fn the_hero_demo_sells_the_shop_and_the_secret_shop_to_a_hero_standing_anywhere() {
    for item in [ItemId::BLINK_DAGGER, secret_item()] {
        assert_eq!(
            buy_far_from_the_shops(DEMO_ID, RulePreset::HeroDemo, FAR_FROM_SHOPS, item),
            (true, false),
            "{item:?} bought far from the shops goes into the hero's bag"
        );
    }
}

#[test]
fn a_hero_far_from_the_shops_of_the_dota_map_still_buys_into_the_stash() {
    assert_eq!(
        buy_far_from_the_shops(
            MapId(0),
            RulePreset::Default,
            DOTA_MIDDLE,
            ItemId::BLINK_DAGGER
        ),
        (false, true),
        "outside the hero demo a shop is where it stands"
    );
}

/// Dota's Hero Demo turns `dota_easybuy` on: "all shops are in range". `IsInRangeOfShop` answered
/// true for the home, side and secret shops at every point of a 14,000-unit square of the real demo.
const EVERY_SHOP: ShopsInRange = ShopsInRange {
    home: true,
    secret: true,
    stash: true,
};

#[test]
fn the_hero_demo_puts_every_shop_in_range_of_a_hero_standing_far_from_both_fountains() {
    let mut demo = Demo::hero_demo();
    demo.run(1);
    demo.teleport(FAR_FROM_SHOPS);
    demo.run(1);
    assert_eq!(demo.shops_in_range(), EVERY_SHOP);
}

#[test]
fn the_hero_demo_puts_every_shop_in_range_of_a_hero_in_the_middle_of_the_dota_map() {
    let mut demo = Demo::on_preset(DOTA_ID, RulePreset::HeroDemo);
    demo.run(1);
    demo.teleport(DOTA_MIDDLE);
    demo.run(1);
    assert_eq!(demo.shops_in_range(), EVERY_SHOP);
}

/// A Demo Hero as the Dota map plays it: its default rules, with every shop in range or not.
fn dota_map_demo(easy_buy: bool) -> Demo {
    let mut rules = default_rules(map_of(DOTA_ID));
    rules.easy_buy = easy_buy;
    let cfg = MatchConfig {
        map: DOTA_ID,
        rules,
        cheats: true,
        ..config()
    };
    let mut demo = Demo::from_config(&cfg);
    demo.run(1);
    demo.cheat(Cheat::StartGame);
    demo.cheat(Cheat::Gold { amount: 90_000 });
    demo
}

/// An item whose recipe holds a part only the secret shop sells.
fn secret_compound() -> ItemId {
    bota_core::sold_items()
        .filter_map(bota_core::item_def)
        .find(|def| {
            def.stock.is_none()
                && def
                    .components
                    .iter()
                    .any(|part| bota_core::item_def(*part).is_some_and(|part| part.secret_shop))
        })
        .expect("a catalogued item with a secret-shop part")
        .id
}

/// Where a bought item landed, and what the seat was told when it was refused.
#[derive(Debug, PartialEq, Eq)]
struct Landing {
    carried: bool,
    stashed: bool,
    refused: Vec<RejectReason>,
}

/// Walks the hero to `at` and buys `item`: what the seat's views then show of it.
fn buy_at(demo: &mut Demo, at: Vec2, item: ItemId) -> Landing {
    demo.teleport(at);
    demo.run(1);
    demo.step(&[Order::Buy { item }]);
    let refused = demo.rejected[0].clone();
    demo.run(1);
    Landing {
        carried: demo
            .hero()
            .is_some_and(|unit| unit.items.iter().flatten().any(|held| held.id == item)),
        stashed: demo
            .me()
            .stash
            .iter()
            .flatten()
            .flatten()
            .any(|held| held.id == item),
        refused,
    }
}

const IN_THE_BAG: fn() -> Landing = || Landing {
    carried: true,
    stashed: false,
    refused: Vec::new(),
};

#[test]
fn with_every_shop_in_range_home_and_secret_items_bought_in_the_middle_of_the_dota_map_go_into_the_bag()
 {
    for item in [ItemId::BLINK_DAGGER, secret_item(), secret_compound()] {
        let mut demo = dota_map_demo(true);
        assert_eq!(
            buy_at(&mut demo, DOTA_MIDDLE, item),
            IN_THE_BAG(),
            "{item:?} bought in the middle of the Dota map"
        );
    }
}

#[test]
fn with_every_shop_in_range_no_item_the_shops_sell_waits_in_the_stash_wherever_the_hero_buys() {
    let spots = [
        DOTA_MIDDLE,
        Vec2::from_ints(4000, 12000),
        Vec2::from_ints(12000, 4000),
    ];
    // What opens its stock later in the game (Aghanim's Shard) is not on sale at the start.
    let on_sale: Vec<_> = bota_core::sold_items()
        .filter(|item| {
            bota_core::item_def(*item)
                .is_some_and(|def| def.stock.is_none_or(|stock| stock.opens_ticks == 0))
        })
        .collect();
    for at in spots {
        for &item in &on_sale {
            let mut demo = dota_map_demo(true);
            let landing = buy_at(&mut demo, at, item);
            assert_eq!(landing.refused, [], "{item:?} bought at {at:?}");
            assert!(
                !landing.stashed,
                "{item:?} bought at {at:?} waits in the stash"
            );
        }
    }
}

#[test]
fn without_every_shop_in_range_a_home_item_bought_in_the_middle_of_the_dota_map_waits_in_the_stash()
{
    let mut demo = dota_map_demo(false);
    assert_eq!(
        buy_at(&mut demo, DOTA_MIDDLE, ItemId::BLINK_DAGGER),
        Landing {
            carried: false,
            stashed: true,
            refused: Vec::new(),
        }
    );
}

#[test]
fn without_every_shop_in_range_a_secret_item_bought_in_the_middle_of_the_dota_map_is_refused() {
    let mut demo = dota_map_demo(false);
    assert_eq!(
        buy_at(&mut demo, DOTA_MIDDLE, secret_item()),
        Landing {
            carried: false,
            stashed: false,
            refused: vec![RejectReason::NotAtShop],
        }
    );
}

#[test]
fn the_client_finds_a_secret_item_legal_where_the_server_delivers_it_to_the_bag() {
    use bota_client_core::order_legality::Verdict;
    let item = secret_item();
    let mut demo = dota_map_demo(true);
    demo.teleport(DOTA_MIDDLE);
    demo.run(1);
    let mut session = ClientSession::seat(
        MatchStatic::new(&demo.info).expect("the match's statics"),
        SlotId(0),
        None,
        SessionOptions::default(),
    )
    .expect("a seat session");
    for message in demo.driver.local.restate().remove(0) {
        session
            .ingest(message, &mut ())
            .expect("the projected seat stream");
    }
    let verdict = session.order_context().expect("the seat's context").check(
        None,
        Order::Buy { item },
        false,
    );
    assert_eq!(verdict, Verdict::Legal, "the client's verdict");
    assert_eq!(buy_at(&mut demo, DOTA_MIDDLE, item), IN_THE_BAG());
}

/// A hero demo whose player drives `hero`.
fn demo_of(hero: HeroId) -> Demo {
    let mut cfg = MatchConfig {
        map: DEMO_ID,
        rules: hero_demo_rules(map_of(DEMO_ID)),
        cheats: true,
        ..config()
    };
    cfg.picks[0].hero = hero;
    let mut demo = Demo::from_config(&cfg);
    demo.run(1);
    demo
}

/// The talent row of the demo's own seat.
fn own_talents(demo: &Demo) -> bota_proto::TalentView {
    *demo
        .view()
        .talents
        .iter()
        .find(|row| row.slot == SlotId(0))
        .expect("the hero's talents")
}

#[test]
fn level_max_leaves_no_point_for_the_attribute_bonus_at_any_level_for_pudge_and_shadow_fiend() {
    for hero in [HeroId::PUDGE, HeroId::SHADOW_FIEND] {
        for level in 1..=rules::HERO_MAX_LEVEL {
            let mut demo = demo_of(hero);
            demo.cheat(Cheat::Levels { count: level - 1 });
            demo.cheat(Cheat::MaxAbilities);
            let row = own_talents(&demo);
            assert!(
                row.attribute_bonus * rules::ATTRIBUTE_BONUS_LEVELS_APART <= level,
                "{hero:?} at level {level} took a level of the Attribute Bonus before its floor"
            );
            assert_eq!(
                row.may_learn_attribute_bonus,
                Some(false),
                "{hero:?} at level {level} keeps a point for the Attribute Bonus (it holds {})",
                row.attribute_bonus
            );
        }
    }
}

#[test]
fn level_max_takes_the_attribute_bonus_to_its_last_level_for_pudge_and_shadow_fiend() {
    for hero in [HeroId::PUDGE, HeroId::SHADOW_FIEND] {
        let mut demo = demo_of(hero);
        demo.cheat(Cheat::Levels {
            count: rules::HERO_MAX_LEVEL,
        });
        demo.cheat(Cheat::MaxAbilities);
        assert_eq!(
            own_talents(&demo).attribute_bonus,
            rules::ATTRIBUTE_BONUS_MAX_LEVEL,
            "{hero:?} at the last level"
        );
    }
}

#[test]
fn a_learn_ability_cheat_raises_one_ability_of_the_selected_enemy_without_a_point() {
    let mut demo = Demo::hero_demo();
    let enemy = demo.spawn_enemy(HeroId::PUDGE);
    let level_of = |demo: &Demo, slot: usize| {
        let world = demo.local.world();
        let body = world.seats[1].unit.unwrap();
        world.abilities.get(body).unwrap().slots[slot].level
    };
    assert_eq!(demo.unit(enemy).level, 1, "a hero of the first level");
    assert_eq!(level_of(&demo, 0), 0);
    let max = demo.unit(enemy).abilities[0].max_level;
    for want in 1..=max {
        demo.cheat_at(enemy, Cheat::LearnAbility { slot: 0 });
        demo.run(1);
        assert_eq!(level_of(&demo, 0), want, "level {want} of the ability");
    }
    assert!(
        demo.unit(enemy).level < max,
        "no hero level paid for it, the point is not the tester's"
    );
    assert_eq!(
        level_of(&demo, 1),
        0,
        "the other abilities stay where they were"
    );
    demo.step_naming(&[(
        Some(enemy),
        Order::Cheat {
            cheat: Cheat::LearnAbility { slot: 0 },
        },
    )]);
    assert_eq!(
        demo.rejected[0],
        [RejectReason::BadCheat],
        "an ability at its last level takes no more"
    );
    demo.step_naming(&[(
        Some(enemy),
        Order::Cheat {
            cheat: Cheat::LearnAbility { slot: 200 },
        },
    )]);
    assert_eq!(
        demo.rejected[0],
        [RejectReason::BadCheat],
        "a slot the hero has not"
    );
}

#[test]
fn a_free_level_leaves_the_heros_own_point_for_an_ordinary_learn_at_the_same_level() {
    let mut demo = demo_of(HeroId::PUDGE);
    assert_eq!(
        demo.me().level,
        1,
        "a hero of the first level holds one point"
    );
    demo.cheat(Cheat::LearnAbility { slot: 0 });
    demo.run(1);
    let levels = |demo: &Demo| {
        demo.hero()
            .expect("the hero")
            .abilities
            .iter()
            .map(|ability| ability.level.unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        levels(&demo)[0],
        1,
        "the cheat gave the first ability a level"
    );
    demo.step(&[Order::Learn {
        slot: AbilitySlot(1),
    }]);
    assert_eq!(demo.rejected[0], [], "the point was not spent by the cheat");
    demo.run(1);
    assert_eq!(
        levels(&demo)[1],
        1,
        "the hero's own point learned the second ability"
    );
}

#[test]
fn a_free_level_raises_the_whole_learn_group_of_the_slot_and_nothing_else() {
    let mut demo = demo_of(HeroId::SHADOW_FIEND);
    let before: Vec<_> = demo.hero().expect("the hero").abilities.clone();
    let group = bota_core::learn_group(before[0].id);
    demo.cheat(Cheat::LearnAbility { slot: 0 });
    demo.run(1);
    let after = &demo.hero().expect("the hero").abilities;
    assert_eq!(
        before
            .iter()
            .filter(|a| bota_core::learn_group(a.id) == group)
            .count(),
        3,
        "Shadow Fiend's razes learn together"
    );
    for (was, now) in before.iter().zip(after) {
        let together = bota_core::learn_group(was.id) == group;
        assert_eq!(
            now.level,
            was.level.map(|level| level + u8::from(together)),
            "{:?}",
            was.id
        );
    }
}

#[test]
fn a_secret_shop_item_is_still_refused_far_from_the_shops_on_the_dota_map() {
    let mut demo = Demo::on(MapId(0));
    demo.run(1);
    demo.cheat(Cheat::Gold { amount: 9_000 });
    demo.teleport(DOTA_MIDDLE);
    demo.run(1);
    demo.step(&[Order::Buy {
        item: secret_item(),
    }]);
    assert_eq!(demo.rejected[0], [RejectReason::NotAtShop]);
}

#[test]
fn every_view_of_a_cheat_match_tells_how_its_switches_stand() {
    let mut demo = Demo::hero_demo();
    demo.run(1);
    let told = |demo: &Demo| {
        demo.view()
            .cheats
            .expect("a cheat match tells its switches")
    };
    let start = told(&demo);
    assert!(
        !start.all_vision && start.creeps && !start.free_spells,
        "{start:?}"
    );
    demo.cheat(Cheat::AllVision { on: true });
    demo.cheat(Cheat::CreepSpawning { on: false });
    demo.cheat(Cheat::Wtf { on: true });
    demo.run(1);
    let now = told(&demo);
    assert!(now.all_vision && !now.creeps && now.free_spells, "{now:?}");
    demo.cheat(Cheat::AllVision { on: false });
    demo.run(1);
    assert!(!told(&demo).all_vision);
}

#[test]
fn a_match_without_cheats_tells_no_switches() {
    let cfg = MatchConfig {
        cheats: false,
        ..config()
    };
    let (mut local, opening) = LocalMatch::new(&cfg, &[OrderDelay::NONE]).expect("a match");
    let mut view = None;
    for msg in opening.into_iter().flatten() {
        if let ServerMsg::Snapshot { view: seen } = msg {
            view = Some(seen);
        }
    }
    let _ = &mut local;
    assert_eq!(view.expect("a snapshot").cheats, None);
}

#[test]
fn the_upgrade_buttons_toggle_the_shard_and_the_scepter_of_the_hero() {
    let mut demo = Demo::hero_demo();
    demo.run(1);
    let held = |demo: &Demo| demo.me().upgrades.expect("the player is told its upgrades");
    assert!(!held(&demo).shard && !held(&demo).scepter_blessing);
    demo.cheat(Cheat::ToggleUpgrade { scepter: false });
    demo.run(1);
    assert!(held(&demo).shard && !held(&demo).scepter_blessing);
    demo.cheat(Cheat::ToggleUpgrade { scepter: true });
    demo.run(1);
    assert!(held(&demo).shard && held(&demo).scepter_blessing);
    demo.cheat(Cheat::ToggleUpgrade { scepter: false });
    demo.run(1);
    assert!(
        !held(&demo).shard && held(&demo).scepter_blessing,
        "a second press gives it up"
    );
}

#[test]
fn refresh_spells_readies_the_abilities_and_refresh_health_fills_the_pools_each_alone() {
    let mut demo = demo_of(HeroId::PUDGE);
    demo.cheat(Cheat::Levels { count: 5 });
    demo.cheat(Cheat::MaxAbilities);
    let at = demo.hero().expect("the hero").pos + Vec2::from_ints(300, 0);
    demo.step(&[Order::Cast {
        slot: AbilitySlot(0),
        target: Target::Pos(at),
    }]);
    demo.run(40);
    demo.cheat(Cheat::SetPools {
        health: 20,
        mana: 5,
    });
    demo.run(1);
    let hero = |demo: &Demo| demo.hero().expect("the hero").clone();
    assert!(
        hero(&demo).abilities.iter().any(|a| a.cooldown_left > 0),
        "a spell waits"
    );
    let before = hero(&demo);
    demo.cheat(Cheat::RefreshHero {
        spells: false,
        health: true,
    });
    demo.run(1);
    let after = hero(&demo);
    assert_eq!(after.hp, after.max_hp);
    assert!(
        after.abilities.iter().any(|a| a.cooldown_left > 0),
        "health alone readies no spell"
    );
    assert!(before.hp < before.max_hp);
    demo.cheat(Cheat::SetPools {
        health: 20,
        mana: 5,
    });
    demo.cheat(Cheat::RefreshHero {
        spells: true,
        health: false,
    });
    demo.run(1);
    let ready = hero(&demo);
    assert!(ready.abilities.iter().all(|a| a.cooldown_left == 0));
    assert!(ready.hp < ready.max_hp, "spells alone fill no pool");
}

#[test]
fn reset_hero_finds_walkable_ground_by_either_fountain() {
    use super::support::advance_validated;
    for team in [Team::Radiant, Team::Dire] {
        let mut setup = super::support::config_on(MapId(0));
        setup.cheats = true;
        setup.picks[0].team = team;
        let mut world = crate::game::World::for_match(&setup, setup.rng());
        let hero = world.seats[0].unit.expect("a hero");
        advance_validated(
            &mut world,
            None,
            Order::Cheat {
                cheat: Cheat::ResetHero,
            },
        );
        let at = world.pos(hero).expect("the reset hero stands");
        assert!(
            world.landing_clear(hero, at),
            "{team:?} reset to blocked ground {at:?}"
        );
    }
}

/// Where the Dire fountain's landing is: far from the player's hero, out of its sight.
fn dire_fountain() -> Vec2 {
    bota_core::fountain_landing_aim(map_of(DEMO_ID), Team::Dire)
}

impl Demo {
    /// A Pudge the panel's ENEMY stood up at the Dire fountain, with no help from AllVision, as
    /// the player's view names it.
    fn spawn_enemy_pudge_in_the_fog(&mut self) -> EntityId {
        self.create_hero(HeroId::PUDGE, true, dire_fountain());
        let row = self.view().players.last().expect("its row");
        assert_eq!(row.team, Team::Dire);
        let hero = row
            .unit
            .expect("the player is told of the hero it controls");
        let world = self.driver.local.world();
        let body = world.seats[1].unit.expect("the created hero stands");
        assert!(!world.shows(Team::Radiant, body), "it stands in the fog");
        hero
    }

    /// The enemy Pudge at level 4 with the hook learned, a Blink Dagger bought, and both used.
    fn enemy_pudge_that_cast_its_hook_and_blinked(&mut self) -> EntityId {
        let pudge = self.spawn_enemy_pudge_in_the_fog();
        self.cheat_at(pudge, Cheat::Levels { count: 3 });
        self.order(
            pudge,
            Order::Learn {
                slot: AbilitySlot(0),
            },
        );
        self.order(
            pudge,
            Order::Buy {
                item: ItemId::BLINK_DAGGER,
            },
        );
        let at = self.unit(pudge).pos + Vec2::from_ints(300, 0);
        self.order(
            pudge,
            Order::Cast {
                slot: AbilitySlot(0),
                target: Target::Pos(at),
            },
        );
        self.run(40);
        let blink = self
            .unit(pudge)
            .items
            .iter()
            .position(|item| {
                item.as_ref()
                    .is_some_and(|item| item.id == ItemId::BLINK_DAGGER)
            })
            .expect("the Blink Dagger is in the bag");
        self.order(
            pudge,
            Order::Use {
                slot: bota_proto::ItemSlot(u8::try_from(blink).expect("a slot")),
                target: Target::Pos(at + Vec2::from_ints(300, 0)),
            },
        );
        self.run(40);
        pudge
    }

    /// What the whole world says of the hero the demo created, whatever the player was told.
    fn truth_of_the_created_hero(&self) -> UnitView {
        let world = self.driver.local.world();
        let body = world.seats[1].unit.expect("the created hero stands");
        world
            .view_full()
            .unit(crate::game::wire_id(body))
            .expect("the unit stands")
            .clone()
    }
}

#[test]
fn an_enemy_hero_the_player_controls_stays_in_its_view_in_the_fog_with_the_player_among_its_controllers()
 {
    let mut demo = Demo::hero_demo();
    let pudge = demo.spawn_enemy_pudge_in_the_fog();
    let told = demo.unit(pudge);
    assert_eq!(told.team, Team::Dire);
    assert_eq!(
        told.controllable_by,
        Some(0b11),
        "the created seat and the player"
    );
}

#[test]
fn the_player_is_told_the_levels_cooldowns_mana_and_items_of_an_enemy_hero_it_controls() {
    let mut demo = Demo::hero_demo();
    let pudge = demo.enemy_pudge_that_cast_its_hook_and_blinked();
    let (told, truth) = (demo.unit(pudge), demo.truth_of_the_created_hero());
    assert_eq!(told.level, 4);
    assert_eq!(told.abilities[0].level, Some(1), "the hook is at level 1");
    assert_eq!(told.abilities[1].level, Some(0), "a spell not learned");
    assert_eq!(told.abilities[1].learnable, Some(true), "a point waits");
    assert!(told.abilities[0].cooldown_left > 0, "the hook is cooling");
    assert_eq!(told.abilities, truth.abilities);
    let blink = told
        .items
        .iter()
        .flatten()
        .find(|item| item.id == ItemId::BLINK_DAGGER)
        .expect("the Blink Dagger");
    assert!(blink.cooldown_left > 0, "the Blink Dagger is cooling");
    assert_eq!(told.items, truth.items);
    assert_eq!((told.mana, told.max_mana), (truth.mana, truth.max_mana));
    assert!(
        told.mana < told.max_mana,
        "the hook and the Blink cost mana"
    );
}

#[test]
fn the_player_is_told_the_gold_upgrades_and_talents_of_the_enemy_hero_it_selected() {
    let mut demo = Demo::hero_demo();
    let pudge = demo.spawn_enemy_pudge_in_the_fog();
    demo.cheat_at(pudge, Cheat::Gold { amount: 1234 });
    demo.cheat_at(pudge, Cheat::ToggleUpgrade { scepter: false });
    demo.cheat_at(pudge, Cheat::Levels { count: 9 });
    demo.run(1);
    let row = demo.row_of(pudge);
    assert_eq!(row.gold, Some(1234), "its gold, not the player's");
    assert_eq!(row.level, 10);
    assert!(row.upgrades.expect("its upgrades").shard);
    let talents = demo
        .view()
        .talents
        .iter()
        .find(|row| row.slot == SlotId(1))
        .expect("its talents are told to the player");
    assert_eq!(talents.learned, bota_proto::Talents::default());
    assert_eq!(
        talents.may_learn,
        Some(
            bota_proto::Talents::default()
                .with(bota_proto::TalentSlot(0))
                .with(bota_proto::TalentSlot(1))
        )
    );
    assert_eq!(talents.may_learn_attribute_bonus, Some(true));
}

#[test]
fn a_player_learns_a_talent_and_an_attribute_bonus_for_an_enemy_hero_it_controls() {
    use bota_client_core::order_legality::Verdict;
    let mut demo = Demo::hero_demo();
    let pudge = demo.spawn_enemy_pudge_in_the_fog();
    demo.cheat_at(pudge, Cheat::Levels { count: 9 });
    let taken = Order::LearnTalent {
        talent: bota_proto::TalentSlot(1),
    };
    let locked = Order::LearnTalent {
        talent: bota_proto::TalentSlot(2),
    };
    demo.run(1);
    let session = demo.seat_session();
    let context = session.order_context().expect("the seat's context");
    assert_eq!(context.check(Some(pudge), taken, false), Verdict::Legal);
    assert_eq!(
        context.check(Some(pudge), Order::LearnAttributeBonus, false),
        Verdict::Legal
    );
    assert_eq!(
        context.check(Some(pudge), locked, false),
        Verdict::Illegal(RejectReason::CannotLearn),
        "the level-15 tier is not open at level 10"
    );
    demo.order(pudge, taken);
    demo.order(pudge, Order::LearnAttributeBonus);
    demo.run(1);
    let talents = demo
        .view()
        .talents
        .iter()
        .find(|row| row.slot == SlotId(1))
        .expect("its talents are told to the player");
    assert_eq!(
        talents.learned,
        bota_proto::Talents::default().with(bota_proto::TalentSlot(1))
    );
    assert_eq!(talents.attribute_bonus, 1);
    let own = own_talents(&demo);
    assert_eq!(
        (own.learned, own.attribute_bonus),
        (bota_proto::Talents::default(), 0),
        "the player's own hero learned nothing"
    );
}

#[test]
fn a_player_buys_for_an_enemy_hero_standing_in_the_lane_and_the_client_finds_it_legal() {
    use bota_client_core::order_legality::Verdict;
    let mut demo = Demo::hero_demo();
    let pudge = demo.spawn_enemy_pudge_in_the_fog();
    demo.cheat_at(
        pudge,
        Cheat::Teleport {
            at: rules::DEMO_LANE_CORNERS[1],
        },
    );
    let gold = demo.me().gold;
    let session = demo.seat_session();
    let verdict = session.order_context().expect("the seat's context").check(
        Some(pudge),
        Order::Buy {
            item: ItemId::BLINK_DAGGER,
        },
        false,
    );
    assert_eq!(verdict, Verdict::Legal, "the client's verdict");
    demo.order(
        pudge,
        Order::Buy {
            item: ItemId::BLINK_DAGGER,
        },
    );
    let carried = demo
        .unit(pudge)
        .items
        .iter()
        .flatten()
        .any(|item| item.id == ItemId::BLINK_DAGGER);
    assert!(carried, "the Blink Dagger is in the enemy hero's bag");
    assert_eq!(demo.me().gold, gold, "the player paid nothing");
}

#[test]
fn the_refresh_button_readies_the_spells_of_the_enemy_hero_it_is_aimed_at() {
    let mut demo = Demo::hero_demo();
    let pudge = demo.enemy_pudge_that_cast_its_hook_and_blinked();
    assert!(demo.unit(pudge).abilities[0].cooldown_left > 0);
    demo.cheat_at(
        pudge,
        Cheat::RefreshHero {
            spells: true,
            health: false,
        },
    );
    demo.run(1);
    assert_eq!(demo.unit(pudge).abilities[0].cooldown_left, 0);
}

#[test]
fn a_hero_another_player_owns_stays_as_the_enemy_sees_it_beside_a_created_hero_told_in_full() {
    let mut pair = Pair::hero_demo(true);
    let at = rules::DEMO_LANE_CORNERS[2];
    pair.give(
        1,
        None,
        Order::Cheat {
            cheat: Cheat::Teleport { at },
        },
    );
    pair.dire_creates_an_ally();
    let created = pair
        .view(0)
        .players
        .last()
        .and_then(|row| row.unit)
        .expect("seat 0 is told of the created hero it controls, fog or not");
    let told = pair.view(0).unit(created).expect("it stands in the view");
    assert_eq!(
        told.controllable_by,
        Some(0b111),
        "seats 0, 1 and the created one"
    );
    assert!(told.abilities.iter().all(|ability| ability.level.is_some()));
    // Seat 1's own hero stands on the same ground, out of seat 0's sight, and is not told.
    assert!(
        pair.view(0)
            .units
            .iter()
            .all(|unit| unit.owner != Some(SlotId(1))),
        "seat 1's hero is in the fog"
    );
    pair.walk_until_seat0_sees_seat1();
    let rival = pair
        .view(0)
        .units
        .iter()
        .find(|unit| unit.owner == Some(SlotId(1)))
        .expect("seat 0 sees seat 1's hero now");
    assert_eq!(rival.controllable_by, None);
    assert!(
        rival
            .abilities
            .iter()
            .all(|ability| ability.level.is_none() && ability.cooldown_left == 0),
        "its levels and cooldowns are its own: {:?}",
        rival.abilities
    );
    let row = pair.view(0).player(SlotId(1)).expect("its row");
    assert_eq!(
        (row.gold, row.upgrades, row.stash.is_some()),
        (None, None, false)
    );
    assert!(
        pair.view(0).talents.iter().all(|row| row.slot != SlotId(1)),
        "its talents are its own"
    );
    assert!(
        pair.view(0).talents.iter().any(|row| row.slot == SlotId(2)),
        "those of the created hero are told"
    );
}

#[test]
fn a_dire_player_is_told_a_hero_radiant_created_in_full_in_the_fog_too() {
    let mut pair = Pair::hero_demo(true);
    pair.give(
        0,
        None,
        Order::Cheat {
            cheat: Cheat::CreateHero {
                hero: HeroId::PUDGE,
                enemy: false,
                at: rules::DEMO_LANE_CORNERS[0],
            },
        },
    );
    assert_eq!(pair.rejected[0], []);
    let created = pair
        .view(1)
        .players
        .last()
        .and_then(|row| row.unit)
        .expect("seat 1 is told of the created hero it controls, fog or not");
    let told = pair.view(1).unit(created).expect("it stands in the view");
    assert_eq!(told.team, Team::Radiant);
    assert_eq!(
        told.controllable_by,
        Some(0b111),
        "seats 0, 1 and the created one"
    );
    assert!(told.abilities.iter().all(|ability| ability.level.is_some()));
}

#[test]
fn with_cheats_off_a_created_hero_of_the_other_side_is_told_as_an_enemys_again() {
    let mut pair = Pair::hero_demo(true);
    pair.dire_creates_an_ally();
    assert!(
        pair.view(0)
            .players
            .last()
            .is_some_and(|row| row.unit.is_some())
    );
    pair.local.world_mut().cheats = false;
    pair.run(1);
    let row = pair.view(0).players.last().expect("the created seat's row");
    assert_eq!(row.unit, None, "a hero in the fog is not told");
    assert_eq!(
        (row.gold, row.upgrades, row.stash.is_some()),
        (None, None, false)
    );
    assert!(
        pair.view(0).talents.iter().all(|row| row.slot.0 < 2),
        "the created hero's talents are its side's again"
    );
}

#[test]
fn a_client_still_refuses_a_view_that_tells_a_rivals_hero_beside_a_created_hero_it_may_drive() {
    use bota_client_core::{IngestError, SessionError};
    let mut pair = Pair::hero_demo(true);
    pair.dire_creates_an_ally();
    pair.walk_until_seat0_sees_seat1();
    let mut session = ClientSession::seat(
        MatchStatic::new(&pair.info).expect("the match's statics"),
        SlotId(0),
        None,
        SessionOptions::default(),
    )
    .expect("a seat session");
    for message in pair.driver.local.restate().remove(0) {
        session
            .ingest(message, &mut ())
            .expect("the created hero is told in full and the client takes it");
    }
    let mut leaked = session.current().expect("a snapshot").clone();
    leaked.tick += 1;
    let rival = leaked
        .units
        .iter_mut()
        .find(|unit| unit.owner == Some(SlotId(1)))
        .expect("seat 0 sees seat 1's hero");
    rival.abilities[0].level = Some(1);
    assert!(matches!(
        session.ingest(ServerMsg::Snapshot { view: leaked }, &mut ()),
        Err(IngestError::Session(SessionError::Stream(
            "a side's view tells what the other side keeps to itself"
        )))
    ));
}

#[test]
fn demo_panel_towers_hide_restore_and_respawn_the_mid_tier_one_pair() {
    let mut demo = Demo::hero_demo();
    demo.run(1);
    let towers: Vec<_> = demo
        .view()
        .units
        .iter()
        .filter(|u| u.kind == UnitKind::Tower)
        .map(|u| u.id)
        .collect();
    assert_eq!(towers.len(), 2);
    demo.cheat(Cheat::DemoTowers { on: false });
    demo.run(1);
    assert!(!demo.view().cheats.unwrap().towers);
    assert!(
        !demo
            .view()
            .units
            .iter()
            .any(|unit| unit.kind == UnitKind::Tower && unit.has_world_body())
    );
    let own_hidden = demo
        .view()
        .units
        .iter()
        .find(|unit| unit.kind == UnitKind::Tower && unit.team == demo.me().team)
        .expect("own hidden tower's sheet");
    assert_eq!(
        own_hidden.statuses.bits & bota_proto::StatusFlags::OUT_OF_GAME,
        0
    );
    assert_ne!(
        own_hidden.statuses.bits & bota_proto::StatusFlags::DISARMED,
        0
    );
    assert_eq!(own_hidden.vision_radius, Some(bota_proto::Fixed::ZERO));
    demo.cheat(Cheat::DemoTowers { on: true });
    demo.run(1);
    for id in &towers {
        assert!(!(demo.unit(*id).statuses.bits & bota_proto::StatusFlags::HIDDEN_BODY != 0));
    }
    demo.cheat(Cheat::Destroy {
        target: Target::Unit(towers[0]),
    });
    demo.cheat(Cheat::DemoTowers { on: true });
    demo.run(1);
    assert_eq!(
        demo.view()
            .units
            .iter()
            .filter(|u| u.kind == UnitKind::Tower && u.hp > 0)
            .count(),
        2
    );
}

#[test]
fn demo_panel_swap_team_changes_the_selected_hero_and_grants_its_player_gold() {
    let mut demo = Demo::hero_demo();
    demo.run(1);
    demo.cheat(Cheat::Levels { count: 2 });
    demo.cheat(Cheat::Item {
        item: ItemId::BLINK_DAGGER,
    });
    let hero = demo.me().unit.unwrap();
    let before = demo.me().clone();
    demo.cheat(Cheat::DemoSwapTeam);
    demo.run(1);
    assert_eq!(demo.me().team, before.team.enemy());
    let new_hero = demo.me().unit.expect("replacement hero");
    assert_ne!(new_hero, hero);
    // Handles belong to each team's view; a switch can reuse an old handle for another body.
    assert_eq!(demo.unit(new_hero).team, before.team.enemy());
    assert_eq!(demo.me().gold, Some(rules::MAX_HELD_GOLD));
    assert_eq!(demo.me().level, before.level);
    assert!(
        demo.unit(new_hero)
            .items
            .iter()
            .flatten()
            .any(|item| item.id == ItemId::BLINK_DAGGER)
    );
    assert_eq!(demo.seat_session().team(), before.team.enemy());
    demo.cheat(Cheat::DemoSwapTeam);
    demo.run(1);
    assert_eq!(demo.me().team, before.team);
    assert_eq!(demo.seat_session().team(), before.team);
}

#[test]
fn demo_panel_dummy_is_a_shared_stationary_target_at_the_players_hero() {
    let mut demo = Demo::hero_demo();
    demo.run(1);
    let before: Vec<_> = demo.view().units.iter().map(|u| u.id).collect();
    let at = demo.hero().unwrap().pos;
    demo.cheat(Cheat::DemoDummy);
    demo.run(1);
    let dummy = demo
        .view()
        .units
        .iter()
        .find(|u| !before.contains(&u.id))
        .expect("one dummy appears")
        .clone();
    assert_eq!(dummy.kind, UnitKind::TargetDummy);
    assert_eq!(dummy.team, Team::Demo);
    assert_eq!(dummy.hp, 5620);
    assert_eq!(dummy.max_hp, 5620);
    assert_eq!(dummy.armor, bota_proto::Fixed::ZERO);
    assert_eq!(dummy.magic_resist, bota_proto::Fixed::from_ratio(1, 4));
    assert_eq!(dummy.move_speed, bota_proto::Fixed::from_int(270));
    assert_eq!(dummy.controllable_by, Some(1));
    assert!(dummy.pos.distance_squared(at) <= i64::from(200 * 200) << 32);
    demo.run(90);
    assert_eq!(demo.unit(dummy.id).pos, dummy.pos, "no idle acquisition");
    for _ in 0..6 {
        demo.cheat_at(
            dummy.id,
            Cheat::Damage {
                target: Target::None,
                amount: 1000,
                kind: DamageKind::Pure,
            },
        );
    }
    demo.run(1);
    assert_eq!(
        demo.unit(dummy.id).hp,
        2810,
        "the target's health floor is half its maximum"
    );
    demo.seat_session();
    demo.cheat_at(dummy.id, Cheat::RemoveHero);
    assert!(
        demo.view().unit(dummy.id).is_none(),
        "Remove destroys the unkillable target"
    );
    let fell_at = demo.hero().unwrap().pos;
    demo.cheat(Cheat::Suicide);
    assert!(demo.me().respawn_left > 0);
    demo.cheat(Cheat::DemoDummy);
    let after_death = demo
        .view()
        .units
        .iter()
        .find(|unit| unit.kind == UnitKind::TargetDummy)
        .expect("the panel still spawns at its player's fallen hero");
    assert!(near(after_death.pos, fell_at, 200));
}

#[test]
fn demo_panel_change_my_hero_replaces_the_players_body_with_the_picked_kit() {
    let mut demo = Demo::hero_demo();
    demo.run(1);
    demo.cheat(Cheat::Levels { count: 8 });
    demo.cheat(Cheat::Item {
        item: ItemId::BLINK_DAGGER,
    });
    demo.cheat(Cheat::Gold { amount: 1000 });
    demo.run(1);
    let gold = demo.me().gold;
    let pos = demo.hero().unwrap().pos;
    let before = demo.me().unit.unwrap();
    let chosen = bota_core::HEROES
        .iter()
        .find(|h| h.id != demo.me().hero)
        .unwrap()
        .id;
    demo.cheat(Cheat::DemoChangeHero { hero: chosen });
    demo.run(1);
    assert_eq!(demo.me().hero, chosen);
    assert_eq!(demo.me().level, 1);
    assert_eq!(demo.me().gold, gold);
    assert_eq!(demo.hero().unwrap().pos, pos);
    assert!(
        !demo
            .hero()
            .unwrap()
            .items
            .iter()
            .flatten()
            .any(|item| item.id == ItemId::BLINK_DAGGER)
    );
    demo.seat_session();
    assert_ne!(demo.me().unit, Some(before));
    assert!(demo.view().unit(before).is_none());
    assert_eq!(demo.hero().unwrap().hero, Some(chosen));
    assert_eq!(
        demo.hero().unwrap().abilities[0].id,
        bota_core::hero_def(chosen).unwrap().abilities[0]
    );
}

#[test]
fn demo_panel_creep_switch_spawns_immediately_and_removes_only_uncontrolled_creeps() {
    let mut demo = Demo::hero_demo();
    demo.run(1);
    demo.cheat(Cheat::AllVision { on: true });
    demo.cheat(Cheat::CreepSpawning { on: false });
    demo.cheat(Cheat::KillCreeps {
        which: bota_proto::CreepSide::All,
    });
    demo.cheat(Cheat::DemoCreeps { on: true });
    demo.run(1);
    assert_eq!(
        demo.view()
            .units
            .iter()
            .filter(|u| bota_core::kind_def(u.kind).lane_creep)
            .count(),
        8,
        "one 3 melee + 1 ranged wave on each side"
    );
    demo.cheat(Cheat::DemoSpawnUnit {
        unit: bota_proto::DemoUnit::LaneCreep {
            kind: UnitKind::CreepMelee,
            tier: bota_proto::CreepTier::Normal,
        },
    });
    let kept = demo
        .view()
        .units
        .iter()
        .find(|unit| unit.kind == UnitKind::CreepMelee && unit.controllable_by == Some(1))
        .expect("a controlled creep")
        .id;
    demo.cheat(Cheat::DemoCreeps { on: false });
    demo.run(1);
    let creeps: Vec<_> = demo
        .view()
        .units
        .iter()
        .filter(|u| bota_core::kind_def(u.kind).creep)
        .map(|u| u.id)
        .collect();
    assert_eq!(creeps, [kept], "only the player-controlled creep remains");
    assert!(!demo.view().cheats.unwrap().creeps);
    demo.seat_session();
}

#[test]
fn a_demo_lane_creep_is_told_as_the_unit_of_the_side_whose_model_it_wears() {
    let mut demo = Demo::hero_demo();
    demo.run(1);
    demo.cheat(Cheat::CreepSpawning { on: false });
    demo.cheat(Cheat::DemoSpawnUnit {
        unit: bota_proto::DemoUnit::LaneCreep {
            kind: UnitKind::CreepMelee,
            tier: bota_proto::CreepTier::Normal,
        },
    });
    demo.run(1);
    let creep = demo
        .view()
        .units
        .iter()
        .find(|unit| unit.kind == UnitKind::CreepMelee && unit.controllable_by == Some(1))
        .expect("the panel's creep");
    assert_eq!(creep.team, Team::Demo);
    assert_eq!(creep.model_team_override, Some(Team::Radiant));
    assert_eq!(
        creep.template,
        bota_proto::UnitTemplateId::of_key("npc_dota_creep_goodguys_melee")
    );
    demo.seat_session();
}

#[test]
fn demo_panel_rune_flyout_places_each_rune_ahead_and_separates_duplicates() {
    let mut demo = Demo::hero_demo();
    demo.run(1);
    let origin = demo.hero().unwrap().pos;
    for kind in [bota_proto::RuneKind::Haste, bota_proto::RuneKind::Arcane] {
        demo.cheat(Cheat::DemoRune { kind });
    }
    demo.run(1);
    let runes: Vec<_> = demo
        .view()
        .runes
        .iter()
        .filter(|r| {
            matches!(
                r.kind,
                bota_proto::RuneKind::Haste | bota_proto::RuneKind::Arcane
            )
        })
        .collect();
    assert_eq!(runes.len(), 2);
    assert_ne!(runes[0].pos, runes[1].pos);
    assert!(runes[0].pos.distance_squared(origin) <= i64::from(300 * 300) << 32);
    demo.seat_session();
}

#[test]
fn demo_panel_creep_flyout_spawns_one_shared_creep_that_stands_in_place() {
    let mut demo = Demo::hero_demo();
    demo.run(1);
    demo.cheat(Cheat::DemoSpawnUnit {
        unit: bota_proto::DemoUnit::LaneCreep {
            kind: UnitKind::CreepRanged,
            tier: bota_proto::CreepTier::Normal,
        },
    });
    demo.run(1);
    let creep = demo
        .view()
        .units
        .iter()
        .find(|u| u.kind == UnitKind::CreepRanged && u.controllable_by == Some(1))
        .expect("shared ranged creep")
        .clone();
    assert_eq!(creep.team, Team::Demo);
    assert_eq!(
        creep.model_team(),
        Team::Radiant,
        "the addon creates the goodguys NPC"
    );
    let world = demo.local.world();
    for (body, _) in world.demo_shared.iter() {
        assert_eq!(
            world.stats.get(body).unwrap().acquisition,
            bota_proto::Fixed::ZERO,
            "the addon sets acquisition range to zero"
        );
        assert!(
            world.auto_attack_disabled(body),
            "the addon disables idle acquisition independently of the standing order"
        );
    }
    demo.run(90);
    assert_eq!(demo.unit(creep.id).pos, creep.pos);
    demo.seat_session();
}

#[test]
fn demo_panel_neutral_flyout_spawns_the_selected_neutral_with_control_and_its_abilities() {
    let mut demo = Demo::hero_demo();
    demo.run(1);
    let chosen = &bota_core::NEUTRALS[0];
    demo.cheat(Cheat::DemoSpawnUnit {
        unit: bota_proto::DemoUnit::Neutral {
            id: bota_proto::NeutralId(0),
        },
    });
    demo.run(1);
    let neutral = demo
        .view()
        .units
        .iter()
        .find(|u| u.neutral_creep == Some(bota_proto::NeutralId(0)) && u.controllable_by == Some(1))
        .expect("shared neutral");
    assert_eq!(neutral.hp, chosen.def.max_hp);
    assert_eq!(neutral.abilities.len(), chosen.abilities.len());
    assert_eq!(neutral.team, Team::Demo);
    demo.seat_session();
}

#[test]
fn demo_panel_rules_require_cheats() {
    let cfg = MatchConfig {
        map: DEMO_ID,
        cheats: false,
        ..config()
    };
    let mut demo = Demo::from_config(&cfg);
    demo.run(1);
    for cheat in [
        Cheat::DemoTowers { on: false },
        Cheat::DemoSwapTeam,
        Cheat::DemoDummy,
        Cheat::DemoChangeHero {
            hero: bota_core::HEROES[0].id,
        },
        Cheat::DemoCreeps { on: false },
        Cheat::DemoRune {
            kind: bota_proto::RuneKind::Haste,
        },
        Cheat::DemoSpawnUnit {
            unit: bota_proto::DemoUnit::Neutral {
                id: bota_proto::NeutralId(0),
            },
        },
    ] {
        demo.step(&[Order::Cheat { cheat }]);
        assert_eq!(demo.rejected[0], [RejectReason::NoCheats], "{cheat:?}");
    }
}

/// A client gathers bodies by what the view tells it the player drives, so each clone of a Meepo
/// the panel made must be told as the hero is, or a box and a Ctrl-click never reach the clones.
#[test]
fn every_clone_of_an_ally_meepo_the_player_controls_is_told_as_the_player_to_drive() {
    let mut demo = Demo::hero_demo();
    demo.cheat(Cheat::AllVision { on: true });
    demo.create_hero(HeroId::MEEPO, false, rules::DEMO_LANE_CORNERS[1]);
    let meepo = demo.created_hero();
    let divide = ability_slot_of(demo.unit(meepo), bota_proto::AbilityId::DIVIDED_WE_STAND);
    for _ in 0..3 {
        demo.cheat_at(meepo, Cheat::LearnAbility { slot: divide.0 });
    }
    demo.run(40);
    let bodies: Vec<_> = demo
        .view()
        .units
        .iter()
        .filter(|unit| unit.hero == Some(HeroId::MEEPO))
        .map(|unit| (unit.id, unit.owner, unit.controllable_by))
        .collect();
    assert!(bodies.len() > 1, "the hero divided into clones: {bodies:?}");
    for (id, owner, controllable_by) in &bodies {
        let drives = controllable_by.map_or(*owner == Some(SlotId(0)), |seats| seats & 1 != 0);
        assert!(
            drives,
            "{id:?} owned by {owner:?} is told controllable by {controllable_by:?}"
        );
    }
}

impl Demo {
    /// The hero the last created seat stands in, as the player is told of it.
    fn created_hero(&self) -> EntityId {
        self.view()
            .players
            .last()
            .and_then(|row| row.unit)
            .expect("the created hero")
    }
}
