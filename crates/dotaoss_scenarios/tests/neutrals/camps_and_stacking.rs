//! End-to-end tests for Dota 7.42a neutral camps, spawn blocking, stacking,
//! leashing, sleep/aggro, upgrades, and safe-lane pulling.

use dotaoss_scenarios::Build as _;
use std::cell::RefCell;
use std::time::Duration;

use dotaoss_core::{
    CAMPS, CampDef, CampKind, DOTA_ID, NeutralAbility, NeutralKind, ROSTERS, map_of, rules,
};
use dotaoss_proto::{
    AbilityId, Cheat, ControlKind, DamageKind, EffectId, EntityId, EventKind, Fixed, HeroId,
    ItemId, MapId, StatusFlags, Target, Team, UnitKind, UnitView, Vec2,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Seat, SeatHandle, SeatSpec, TestServer, UnitHandle, item,
};

use dotaoss_scenarios::helpers::{is_lane_creep, pt};

const DRY_CAMP: usize = 1;

fn dry_camp_center() -> Vec2 {
    let b = CAMPS[DRY_CAMP].spawn_box;
    pt(
        (b.min.x.to_int() + b.max.x.to_int()) / 2,
        (b.min.y.to_int() + b.max.y.to_int()) / 2,
    )
}

fn camp_beasts_full(s: &TestServer, camp: &CampDef) -> Vec<UnitView> {
    s.full_view()
        .units
        .iter()
        .filter(|u| u.team == Team::Neutral && u.hp > 0 && camp.spawn_box.contains(u.pos))
        .cloned()
        .collect()
}

fn dry_empty(s: &TestServer) -> bool {
    camp_beasts_full(s, &CAMPS[DRY_CAMP]).is_empty()
}

fn safe_lane_small_camp() -> &'static CampDef {
    CAMPS
        .iter()
        .find(|c| {
            c.pullable
                && c.kind == CampKind::Small
                && c.pos.x > Fixed::from_int(12_000)
                && c.pos.y < Fixed::from_int(5_000)
        })
        .expect("Radiant safe lane small camp")
}

fn dry_world<const N: usize>(seats: [SeatSpec; N]) -> (TestServer, [SeatHandle; N]) {
    let (mut s, h) = TestServer::builder()
        .no_creeps()
        .with_spectator()
        .seats(seats)
        .build();
    s.start_game();
    (s, h)
}

fn all_vision_world<const N: usize>(seats: [SeatSpec; N]) -> (TestServer, [SeatHandle; N]) {
    let (mut s, h) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .with_spectator()
        .day()
        .seats(seats)
        .build();
    s.start_game();
    (s, h)
}

fn all_vision_at<const N: usize>(
    game_secs: u32,
    seed: Option<u64>,
    seats: [SeatSpec; N],
) -> (TestServer, [SeatHandle; N]) {
    let mut b = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .with_spectator()
        .at_game_time(game_secs);
    if let Some(sd) = seed {
        b = b.seed(sd);
    }
    b.seats(seats).build()
}

fn dagon_neutral_kill(kind: NeutralKind, game_secs: u32, seed: Option<u64>) -> (i32, i32) {
    let (mut s, [axe]) = all_vision_at(
        game_secs,
        seed,
        [Seat::rad(HeroId::AXE).level(10).item("item_dagon_5")],
    );
    let (unit, camp_pos) = s.spawn_isolated_camp_neutral(axe, kind);
    s.hero(axe).at(camp_pos + pt(0, -250));
    let pos = s.unit_view(unit).pos;
    s.hero(axe).at(pos + pt(200, 0));
    let (xp0, u0) = (s.player(axe).xp(), s.player(axe).unreliable_gold().unwrap());
    s.hero(axe)
        .use_item_on("item_dagon_5", unit)
        .until_death_of(unit);
    (
        s.player(axe).xp() - xp0,
        s.player(axe).unreliable_gold().unwrap() - u0,
    )
}

fn radiant_bot_creeps(s: &TestServer) -> Vec<UnitView> {
    s.full_view()
        .units
        .iter()
        .filter(|u| {
            u.team == Team::Radiant
                && u.hp > 0
                && is_lane_creep(u.kind)
                && u.pos.y < Fixed::from_int(5_500)
        })
        .cloned()
        .collect()
}

fn safe_lane_wave_setup(
    hero: SeatSpec,
) -> (TestServer, SeatHandle, &'static CampDef, Vec2, UnitView) {
    let camp = safe_lane_small_camp();
    let wait_spot = pt(camp.pos.x.to_int(), camp.spawn_box.min.y.to_int() - 250);
    let (mut s, [axe]) = TestServer::builder()
        .all_vision(true)
        .with_spectator()
        .day()
        .seats([hero.at(wait_spot)])
        .build();
    s.start_game();
    s.set_game_time(59);
    s.wait_until(3.s(), "safe lane small camp fills at 1:00", |s| {
        !camp_beasts_full(s, camp).is_empty()
    });
    s.wait_until(
        35.s(),
        "Radiant safe lane wave approaches small camp",
        |s| {
            radiant_bot_creeps(s)
                .iter()
                .any(|c| c.pos.x < wait_spot.x && c.pos.within(wait_spot, Fixed::from_int(1300)))
        },
    );
    let front = radiant_bot_creeps(&s)
        .into_iter()
        .filter(|c| c.pos.x < wait_spot.x)
        .min_by_key(|c| c.pos.distance_squared(wait_spot))
        .expect("approaching wave creep");
    (s, axe, camp, wait_spot, front)
}

#[test]
fn no_camp_roster_contains_or_spawns_a_gold_variant() {
    let ordinary = |k: NeutralKind| !k.neutral().abilities.contains(&NeutralAbility::GoldUpgrade);
    for roster in &ROSTERS {
        assert!(roster.creeps.iter().copied().all(ordinary), "{roster:?}");
    }
    for camp in CAMPS.iter().filter(|c| c.flooded) {
        for evo in 0..=u32::from(camp.evolutions) * dotaoss_core::FLOODED_CREEPS as u32 {
            assert!(
                dotaoss_core::flooded_creeps(camp, evo)
                    .into_iter()
                    .all(ordinary)
            );
        }
    }
    for seed in 0..8u64 {
        let (mut s, [_]) = TestServer::builder()
            .no_creeps()
            .with_spectator()
            .seed(seed)
            .seats([Seat::rad(HeroId::AXE)])
            .build();
        s.start_game();
        s.spawn_neutrals();
        let neutrals: Vec<_> = s
            .full_view()
            .units
            .iter()
            .filter(|u| u.team == Team::Neutral && dotaoss_core::kind_def(u.kind).creep)
            .cloned()
            .collect();
        assert!(!neutrals.is_empty(), "seed {seed}: neutrals spawned");
        for u in &neutrals {
            assert!(
                !u.abilities
                    .iter()
                    .any(|a| a.id == NeutralAbility::GoldUpgrade.id()),
                "seed {seed}: no gold variant spawned, got {u:?}"
            );
        }
    }
}

#[test]
fn camps_fill_on_the_minute_and_stay_full() {
    let (mut s, [_]) = TestServer::builder()
        .map(MapId(1))
        .with_spectator()
        .at_game_time(59)
        .seats([Seat::rad(HeroId::AXE)])
        .build();
    let count = |s: &TestServer| {
        s.full_view()
            .units
            .iter()
            .filter(|u| u.team == Team::Neutral && dotaoss_core::kind_def(u.kind).creep && u.hp > 0)
            .count()
    };
    assert_eq!(count(&s), 0, "empty before 1:00");
    s.wait_until(3.s(), "camps fill at 1:00", |s| count(s) > 0);
    let filled = count(&s);
    s.set_game_time(119);
    s.advance(2.s());
    assert_eq!(
        count(&s),
        filled,
        "full camps spawn nothing more on next minute"
    );
}

#[test]
fn a_neutral_led_too_far_gives_up_and_walks_home() {
    let camp = safe_lane_small_camp();
    let (mut s, [axe]) = all_vision_world([Seat::rad(HeroId::AXE)
        .level(20)
        .items(["item_heart", "item_travel_boots"])]);
    s.spawn_neutrals();
    s.hero(axe).at(camp.pos + pt(0, -180));

    let target = s.camp_neutrals(axe, camp)[0];
    let home = s.view_of(axe).unit(target).expect("neutral").pos;
    s.hero(axe).attack(target).until_hit_within(2.s());
    s.hero(axe).move_to(camp.pos + pt(0, -1400));

    let guard = Fixed::from_int(rules::NEUTRAL_GUARD_DISTANCE);
    s.wait_until(6.s(), "neutral chases past 400u guard distance", |s| {
        s.full_view().units.iter().any(|u| {
            u.team == Team::Neutral
                && u.hp > 0
                && !u.pos.within(home, guard)
                && u.pos.within(home, Fixed::from_int(1500))
        })
    });
    s.wait_until(14.s(), "neutral leashes and walks back home", |s| {
        !camp_beasts_full(s, camp).is_empty() && !s.view(axe).pos.within(home, guard)
    });
}

#[test]
fn an_empty_camp_box_fills_on_spawn() {
    let (mut s, [_]) = dry_world([Seat::rad(HeroId::AXE)]);
    s.spawn_neutrals();
    assert!(!dry_empty(&s), "empty box fills");
}

#[test]
fn observer_and_sentry_wards_block_neutral_camp_spawn() {
    let inside = dry_camp_center();
    for ward in ["item_ward_observer", "item_ward_sentry"] {
        let (mut s, [rad]) =
            dry_world([Seat::rad(HeroId::AXE).at(inside + pt(0, -300)).item(ward)]);
        s.hero(rad)
            .use_item_on(ward, inside)
            .until_cast_within(1.s());
        s.hero(rad).at(map_of(DOTA_ID).fountains[0]);
        s.spawn_neutrals();
        assert!(dry_empty(&s), "{ward} blocks camp");
    }
}

#[test]
fn plague_ward_and_healing_ward_block_neutral_camp_spawn() {
    let inside = dry_camp_center();
    for (hero, ability, y_off) in [
        (HeroId::VENOMANCER, AbilityId::PLAGUE_WARD, -350),
        (HeroId::JUGGERNAUT, AbilityId::HEALING_WARD, -300),
    ] {
        let (mut s, [h]) = dry_world([Seat::rad(hero)
            .at(inside + pt(0, y_off))
            .level(3)
            .learn(ability, 1)]);
        s.hero(h).cast_on(ability, inside).until_cast_within(1.s());
        s.hero(h).at(map_of(DOTA_ID).fountains[0]);
        s.spawn_neutrals();
        assert!(dry_empty(&s), "{ability:?} blocks camp");
    }
}

#[test]
fn standing_or_rooted_hero_blocks_neutral_camp_spawn() {
    let (mut s, [axe]) = dry_world([Seat::rad(HeroId::AXE).at(dry_camp_center())]);
    s.spawn_neutrals();
    assert!(dry_empty(&s), "hero blocks camp");
    s.hero(axe).control(axe, ControlKind::Root, 3.s());
    s.spawn_neutrals();
    assert!(dry_empty(&s), "rooted hero blocks camp");
}

#[test]
fn lane_creep_blocks_neutral_camp_spawn() {
    let (mut s, [rad]) = dry_world([Seat::rad(HeroId::AXE)]);
    s.create_creeps(rad, true, dry_camp_center());
    s.spawn_neutrals();
    assert!(dry_empty(&s), "lane creep blocks camp");
}

#[test]
fn a_dead_hero_does_not_block_neutral_camp_spawn() {
    let (mut s, [axe]) = dry_world([Seat::rad(HeroId::AXE).at(dry_camp_center())]);
    s.hero(axe).destroy(Target::None);
    s.wait_for_death(axe, 1.s());
    s.spawn_neutrals();
    assert!(!dry_empty(&s), "dead hero does not block");
}

#[test]
fn a_courier_does_not_block_neutral_camp_spawn() {
    let (mut s, [axe]) = dry_world([Seat::rad(HeroId::AXE)]);
    let courier = s.courier(axe).expect("courier");
    s.unit(courier).at(dry_camp_center());
    s.spawn_neutrals();
    assert!(!dry_empty(&s), "courier does not block");
}

#[test]
fn dropped_ground_loot_does_not_block_neutral_camp_spawn() {
    let inside = dry_camp_center();
    let (mut s, [axe]) = dry_world([Seat::rad(HeroId::AXE).at(inside).item(ItemId::IRON_BRANCH)]);
    s.hero(axe).drop_item(ItemId::IRON_BRANCH, inside);
    s.wait_until(1.s(), "Iron Branch lies on ground", |s| {
        !s.full_view().loot.is_empty()
    });
    s.hero(axe).at(map_of(DOTA_ID).fountains[0]);
    s.spawn_neutrals();
    assert!(!dry_empty(&s), "ground loot does not block");
}

#[test]
fn a_ward_blocks_to_the_edge_of_the_box_and_not_past_it() {
    let camp = safe_lane_small_camp();
    let b = camp.spawn_box;
    let find_open_edge = |pts: Vec<(Vec2, Vec2)>| -> (Vec2, Vec2) {
        let (mut s, [rad]) = dry_world([Seat::rad(HeroId::AXE)]);
        for (in_pt, out_pt) in pts {
            let ok = |s: &mut TestServer, at| {
                s.hero(rad).try_cheat(Cheat::Teleport { at }).is_accepted() && s.view(rad).pos == at
            };
            if ok(&mut s, in_pt) && ok(&mut s, out_pt) {
                return (in_pt, out_pt);
            }
        }
        panic!("no open boundary pair found on spawn box edge");
    };

    let xs: Vec<i32> = (b.min.x.to_int() + 40..=b.max.x.to_int() - 40)
        .step_by(32)
        .collect();
    let ys: Vec<i32> = (b.min.y.to_int() + 40..=b.max.y.to_int() - 40)
        .step_by(32)
        .collect();
    let (min_x, max_x, min_y, max_y) = (
        b.min.x.to_int(),
        b.max.x.to_int(),
        b.min.y.to_int(),
        b.max.y.to_int(),
    );
    let edges = [
        find_open_edge(
            ys.iter()
                .map(|&y| (pt(max_x, y), pt(max_x + 1, y)))
                .collect(),
        ),
        find_open_edge(
            ys.iter()
                .map(|&y| (pt(min_x, y), pt(min_x - 1, y)))
                .collect(),
        ),
        find_open_edge(
            xs.iter()
                .map(|&x| (pt(x, max_y), pt(x, max_y + 1)))
                .collect(),
        ),
        find_open_edge(
            xs.iter()
                .map(|&x| (pt(x, min_y), pt(x, min_y - 1)))
                .collect(),
        ),
    ];

    for (in_pt, out_pt) in edges {
        for (spot, blocks) in [(in_pt, true), (out_pt, false)] {
            let (mut s, [rad]) =
                dry_world([Seat::rad(HeroId::AXE).at(spot).item("item_ward_observer")]);
            s.hero(rad)
                .use_item_on("item_ward_observer", spot)
                .until_cast_within(2.s());
            let ward_pos = s
                .full_view()
                .units
                .iter()
                .find(|u| u.kind == UnitKind::Ward)
                .expect("ward")
                .pos;
            assert_eq!(ward_pos, spot, "ward landed at exact boundary spot");
            s.hero(rad).at(map_of(DOTA_ID).fountains[0]);
            s.spawn_neutrals();
            assert_eq!(
                camp_beasts_full(&s, camp).is_empty(),
                blocks,
                "ward at {spot:?}"
            );
        }
    }
}

#[test]
fn pulling_a_camp_out_of_its_box_before_the_minute_stacks_it() {
    let camp = CAMPS
        .iter()
        .filter(|c| c.kind == CampKind::Ancient && !c.flooded)
        .min_by_key(|c| c.pos.y.raw)
        .expect("dry ancient camp");
    let (mut s, [axe]) = all_vision_world([Seat::rad(HeroId::AXE)
        .level(20)
        .items(["item_heart", "item_travel_boots"])]);
    s.spawn_neutrals();

    let first_count = camp_beasts_full(&s, camp).len();
    assert!(first_count > 0);
    s.spawn_neutrals();
    assert_eq!(
        camp_beasts_full(&s, camp).len(),
        first_count,
        "occupied box does not stack"
    );

    s.hero(axe).at(camp.pos + pt(0, -140));
    let target = s.camp_neutrals(axe, camp)[0];
    s.hero(axe).attack(target).until_hit_within(2.s());
    s.hero(axe).move_to(pt(5300, 7700));
    s.wait_until(6.s(), "camp exits spawn box", |s| {
        camp_beasts_full(s, camp).is_empty() && !camp.spawn_box.contains(s.view(axe).pos)
    });
    s.spawn_neutrals();
    assert!(
        !camp_beasts_full(&s, camp).is_empty(),
        "empty box spawned a stacked wave"
    );
}

#[test]
fn a_neutral_sleeps_until_something_comes_right_up_to_it() {
    let camp = &CAMPS[DRY_CAMP];
    for (apart, wakes) in [
        (rules::NEUTRAL_AGGRO_RANGE + 120, false),
        (rules::NEUTRAL_AGGRO_RANGE - 60, true),
    ] {
        let (mut s, [axe]) = all_vision_world([Seat::rad(HeroId::AXE).item("item_heart")]);
        s.spawn_neutrals();
        s.hero(axe).at(camp.pos + pt(0, -apart)).hold();
        let ev = s.measure(axe, |s| s.advance(1.5.s()));
        assert_eq!(
            ev.damaged(axe).any(),
            wakes,
            "standing {apart}u by day: wakes={wakes}"
        );
    }
}

#[test]
fn a_neutral_sleeps_through_the_night_with_an_enemy_at_its_side_and_wakes_at_dawn() {
    let camp = &CAMPS[DRY_CAMP];
    let (mut s, [axe]) = all_vision_at(
        10 * 60 - 2,
        None,
        [Seat::rad(HeroId::AXE).item("item_heart")],
    );
    s.spawn_neutrals();
    s.hero(axe).control(axe, ControlKind::Disarm, 10.s());
    s.hero(axe)
        .at(camp.pos + pt(0, -(rules::NEUTRAL_AGGRO_RANGE - 60)))
        .hold();
    let mark = s.checkpoint();
    s.advance(1.5.s());
    s.events_for(axe).since(mark).damaged(axe).assert_none();
    s.wait_until(3.s(), "camp wakes at dawn and attacks hero", |s| {
        s.events_for(axe).since(mark).damaged(axe).any()
    });
}

#[test]
fn a_blow_wakes_a_camp_from_further_than_it_can_see() {
    let camp = safe_lane_small_camp();
    let ward_spot = pt(camp.pos.x.to_int(), camp.spawn_box.min.y.to_int() - 120);
    for (dx, wakes) in [
        (-(rules::NEUTRAL_DAMAGE_AGGRO_RANGE - 200), true),
        (-(rules::NEUTRAL_DAMAGE_AGGRO_RANGE + 400), false),
    ] {
        let (mut s, [sniper]) = all_vision_world([Seat::rad(HeroId::SNIPER)
            .at(ward_spot)
            .level(6)
            .learn(AbilityId::ASSASSINATE, 1)
            .item("item_ward_observer")]);
        s.hero(sniper)
            .use_item_on("item_ward_observer", ward_spot)
            .until_cast_within(1.s());
        s.hero(sniper).at(camp.pos + pt(dx, -500));
        s.spawn_neutrals();
        let before: Vec<_> = camp_beasts_full(&s, camp)
            .iter()
            .map(|u| (u.id, u.pos))
            .collect();
        let victim = s.camp_neutrals(sniper, camp)[0];
        s.hero(sniper)
            .cast_on(AbilityId::ASSASSINATE, victim)
            .until_hit_within(4.s());
        if wakes {
            s.wait_until(2.s(), "camp wakes toward long-range attacker", |s| {
                let now = camp_beasts_full(s, camp);
                before.iter().any(|&(id, p0)| {
                    now.iter()
                        .find(|u| u.id == id)
                        .is_some_and(|u| !u.pos.within(p0, Fixed::from_int(30)))
                })
            });
        } else {
            s.advance(1.5.s());
            let after = camp_beasts_full(&s, camp);
            for (id, p0) in before {
                if let Some(u) = after.iter().find(|u| u.id == id) {
                    assert!(
                        u.pos.within(p0, Fixed::from_int(5)),
                        "blow from >1800u wakes nobody"
                    );
                }
            }
        }
    }
}

#[test]
fn a_neutral_slots_only_its_own_abilities_and_grows_with_the_clock_unseen() {
    let (mut s, [rad]) = all_vision_at(449, None, [Seat::rad(HeroId::AXE)]);
    let (troll, camp_pos) = s.spawn_isolated_camp_neutral(rad, NeutralKind::ForestTrollBerserker);
    s.hero(rad).at(camp_pos + pt(0, -250));
    let (before_hp, before_dmg) = {
        let b = s.unit_view(troll);
        assert_eq!(
            b.abilities.iter().map(|a| a.id).collect::<Vec<_>>(),
            [
                NeutralAbility::Piercing.id(),
                NeutralAbility::NeutralUpgrade.id(),
            ]
        );
        (b.max_hp, b.attack_damage_min)
    };

    s.wait_for_game_clock(451, 3.s());
    let after = s.unit_view(troll);
    assert_eq!(
        (after.max_hp, after.attack_damage_min),
        (
            before_hp + rules::NEUTRAL_UPGRADE_HP,
            before_dmg + rules::NEUTRAL_UPGRADE_DAMAGE
        ),
    );
    assert!(
        after
            .effects
            .iter()
            .all(|e| e.id != EffectId::NEUTRAL_UPGRADE)
    );
}

#[test]
fn a_hero_pulls_its_safe_lane_wave_into_the_small_camp() {
    let (mut s, axe, camp, _, front) =
        safe_lane_wave_setup(Seat::rad(HeroId::AXE).level(10).item("item_heart"));
    let target = s.camp_neutrals(axe, camp)[0];
    s.hero(axe).attack(target).until_hit_within(3.s());
    s.hero(axe).move_to(Vec2 {
        x: camp.pos.x + Fixed::from_int(1500),
        y: front.pos.y,
    });

    let (fought, dragged) = (RefCell::new(false), RefCell::new(false));
    let mark = s.checkpoint();
    s.wait_until(
        20.s(),
        "safe lane wave fights neutrals and enters pull camp",
        |s| {
            let wave = radiant_bot_creeps(s);
            if wave.iter().any(|c| camp.spawn_box.contains(c.pos)) {
                *dragged.borrow_mut() = true;
            }
            if s.events_for(axe)
                .since(mark)
                .all()
                .any(|e| matches!(e.kind, EventKind::AttackLaunched { .. }))
                && wave
                    .iter()
                    .any(|c| c.pos.y > front.pos.y + Fixed::from_int(250))
            {
                *fought.borrow_mut() = true;
            }
            *fought.borrow() && *dragged.borrow()
        },
    );
}

#[test]
fn a_wave_nobody_pulls_walks_on_past_the_camp() {
    let (mut s, axe, camp, _, front) = safe_lane_wave_setup(Seat::rad(HeroId::AXE));
    s.hero(axe).move_to(Vec2 {
        x: camp.pos.x + Fixed::from_int(1500),
        y: front.pos.y,
    });
    let entered = s.wait_until_opt(15.s(), |s| {
        radiant_bot_creeps(s)
            .iter()
            .any(|c| camp.spawn_box.contains(c.pos))
    });
    assert!(
        !entered,
        "unpulled lane wave walks past without entering small camp"
    );
}

#[test]
fn a_kited_neutral_gives_up_five_seconds_past_its_guard_distance() {
    let camp = safe_lane_small_camp();
    let (mut s, [axe]) = all_vision_world([Seat::rad(HeroId::AXE)
        .level(20)
        .items(["item_heart", "item_travel_boots"])]);
    s.spawn_neutrals();
    let full_beast = camp_beasts_full(&s, camp)[0].clone();
    let (full_id, home) = (full_beast.id, full_beast.pos);

    s.hero(axe).at(home + pt(0, -180));
    let axe_beast = s
        .view_of(axe)
        .units
        .iter()
        .find(|u| u.team == Team::Neutral && u.pos == home)
        .unwrap()
        .id;
    s.hero(axe).attack(axe_beast).until_hit_within(2.s());
    s.hero(axe).move_to(home + pt(0, -1600));

    let guard = Fixed::from_int(rules::NEUTRAL_GUARD_DISTANCE);
    s.wait_until(6.s(), "beast crosses 400u guard distance", |s| {
        s.full_view()
            .unit(full_id)
            .is_some_and(|u| !u.pos.within(home, guard))
    });
    let crossed_at = s.game_time();

    let mut prev_dist = s
        .full_view()
        .unit(full_id)
        .unwrap()
        .pos
        .distance_squared(home);
    let mut turned_back_at = None;
    for step in 0..80 {
        if step % 5 == 0
            && let Some(uid) = s.view_of(axe).unit(axe_beast).map(|u| u.id)
        {
            s.hero(axe)
                .damage_on(Target::Unit(uid), 1, DamageKind::Physical);
        }
        s.advance(0.1.s());
        let cur_dist = s
            .full_view()
            .unit(full_id)
            .unwrap()
            .pos
            .distance_squared(home);
        if s.game_time() > crossed_at + 4.s() && cur_dist < prev_dist {
            turned_back_at = Some(s.game_time());
            break;
        }
        prev_dist = cur_dist;
    }
    let elapsed = turned_back_at.expect("neutral turned home") - crossed_at;
    assert!(
        (4.5.s()..=5.8.s()).contains(&elapsed),
        "leash elapsed={elapsed:?}"
    );
}

#[test]
fn a_blow_on_a_neutral_led_far_off_leaves_its_stack_at_home() {
    let camp = safe_lane_small_camp();
    let (mut s, [axe]) = all_vision_world([Seat::rad(HeroId::AXE)
        .level(20)
        .items(["item_heart", "item_travel_boots"])]);
    s.spawn_neutrals();
    let orig_full: Vec<EntityId> = camp_beasts_full(&s, camp).iter().map(|u| u.id).collect();
    let origin = camp.pos;

    s.hero(axe).at(origin + pt(0, -180));
    let pull_id = s.camp_neutrals(axe, camp)[0];
    s.hero(axe).attack(pull_id).until_hit_within(2.s());
    s.hero(axe).move_to(origin + pt(0, -1100));
    s.wait_until(6.s(), "original wave pulled >700u south outside box", |s| {
        camp_beasts_full(s, camp).is_empty()
            && !camp.spawn_box.contains(s.view(axe).pos)
            && orig_full.iter().any(|&id| {
                s.full_view()
                    .unit(id)
                    .is_some_and(|u| !u.pos.within(origin, Fixed::from_int(700)))
            })
    });

    s.spawn_neutrals();
    let stack_at_home: Vec<(EntityId, Vec2)> = camp_beasts_full(&s, camp)
        .into_iter()
        .filter(|u| !orig_full.contains(&u.id))
        .map(|u| (u.id, u.pos))
        .collect();
    assert!(!stack_at_home.is_empty(), "stacked wave spawned at home");

    let far_pos = orig_full
        .iter()
        .find_map(|&id| {
            let u = s.full_view().unit(id)?;
            (!u.pos.within(origin, Fixed::from_int(700))).then_some(u.pos)
        })
        .expect("far pulled creep");
    let axe_target = s
        .view_of(axe)
        .units
        .iter()
        .find(|u| u.team == Team::Neutral && u.pos.within(far_pos, Fixed::from_int(80)))
        .expect("far creep visible")
        .id;
    let ev = s.measure(axe, |s| {
        s.hero(axe).attack(axe_target).until_hit_within(2.s());
        s.advance(1.s());
    });
    ev.damaged(axe).assert_any();
    for (id, home_pos) in stack_at_home {
        assert!(
            s.full_view()
                .unit(id)
                .unwrap()
                .pos
                .within(home_pos, Fixed::from_int(15)),
            "stack stayed asleep"
        );
    }
}

#[test]
fn a_neutral_upgrade_adds_four_experience() {
    assert_eq!(rules::NEUTRAL_UPGRADE_XP, 4);
    let xp_0 = dagon_neutral_kill(NeutralKind::Kobold, 10, None).0;
    let xp_3 = dagon_neutral_kill(NeutralKind::Kobold, 3 * 450 + 10, None).0;
    assert_eq!(
        xp_3 - xp_0,
        12,
        "3 neutral upgrade cycles add 12 XP: {xp_0} -> {xp_3}"
    );
}

#[test]
fn a_neutral_upgrade_raises_the_greatest_and_the_least_bounty_in_turn() {
    let base_gold = NeutralKind::KoboldTunneler.def().bounty_gold;
    for (upgrades, d_min, d_max) in [(0u32, 0, 0), (1, 0, 1), (2, 1, 1), (3, 1, 2), (4, 2, 2)] {
        for seed in 1..=12u64 {
            let g =
                dagon_neutral_kill(NeutralKind::KoboldTunneler, upgrades * 450 + 10, Some(seed)).1;
            assert!(
                (base_gold.min + d_min..=base_gold.max + d_max).contains(&g),
                "upgrade {upgrades}, seed {seed}: bounty {g}"
            );
        }
    }
}

#[test]
fn banished_hero_does_not_block_neutral_camp_spawn() {
    let (mut s, [od]) = dry_world([Seat::rad(HeroId::OBSIDIAN_DESTROYER)
        .at(dry_camp_center())
        .level(7)
        .learn(AbilityId::ASTRAL_IMPRISONMENT, 4)]);
    s.hero(od)
        .cast_on(AbilityId::ASTRAL_IMPRISONMENT, od)
        .until_cast_within(1.s());
    s.spawn_neutrals();
    assert!(!dry_empty(&s), "banished hero does not block camp");
}

#[test]
fn cheat_invulnerable_grounded_hero_blocks_neutral_camp_spawn() {
    let (mut s, [axe]) = dry_world([Seat::rad(HeroId::AXE).at(dry_camp_center())]);
    s.hero(axe).invulnerable(true);
    s.spawn_neutrals();
    assert!(dry_empty(&s), "grounded invulnerable hero blocks camp");
}

#[test]
fn cycloned_hero_does_not_block_neutral_camp_spawn() {
    let (mut s, [axe]) = dry_world([Seat::rad(HeroId::AXE)
        .at(dry_camp_center())
        .item("item_cyclone")]);
    s.hero(axe)
        .use_item_on("item_cyclone", axe)
        .until_cast_within(1.s());
    s.spawn_neutrals();
    assert!(!dry_empty(&s), "cycloned hero does not block camp");
}

#[test]
fn airborne_tossed_hero_does_not_block_neutral_camp_spawn() {
    let inside = dry_camp_center();
    let (mut s, [tiny, ally]) = dry_world([
        Seat::rad(HeroId::TINY)
            .at(inside + pt(0, -100))
            .level(7)
            .learn(AbilityId::TINY_TOSS, 4),
        Seat::rad(HeroId::AXE).at(inside),
    ]);
    s.hero(tiny)
        .cast_on(AbilityId::TINY_TOSS, ally)
        .until_cast_within(1.s());
    s.hero(tiny).at(map_of(DOTA_ID).fountains[0]);
    s.advance(0.6.s());
    s.spawn_neutrals();
    assert!(!dry_empty(&s), "high airborne hero does not block camp");
}

#[test]
fn camp_blocker_matrix_distinguishes_blocking_wards_from_non_blocking_hero_markers() {
    let inside = dry_camp_center();
    let home = map_of(DOTA_ID).fountains[0];
    for (name, hero_id, ability, scepter) in [
        ("spin_web", HeroId::BROODMOTHER, AbilityId::SPIN_WEB, false),
        (
            "astral_spirit",
            HeroId::ELDER_TITAN,
            AbilityId::ANCESTRAL_SPIRIT,
            false,
        ),
        (
            "proximity_mine",
            HeroId::TECHIES,
            AbilityId::PROXIMITY_MINES,
            false,
        ),
        ("zeus_nimbus", HeroId::ZEUS, AbilityId::NIMBUS, true),
    ] {
        let mut spec = Seat::rad(hero_id)
            .at(inside + pt(0, -300))
            .level(18)
            .max_abilities();
        if scepter {
            spec = spec.scepter();
        }
        let (mut s, [h]) = dry_world([spec]);
        s.hero(h)
            .cast_on(ability, inside)
            .until_cast_within(1.5.s());
        s.hero(h).at(home);
        s.spawn_neutrals();
        assert!(!dry_empty(&s), "{name} must not block camp");
    }
}

#[test]
fn stacked_neutral_camp_splits_bounty_and_xp_with_stacker() {
    let (mut s, [axe, sven, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::rad(HeroId::SVEN).east(-180),
        Seat::dire(HeroId::LINA).at(pt(15_000, 15_000)),
    ])
    .with_spectator()
    .day()
    .build();
    s.start_game();
    let camp = map_of(DOTA_ID)
        .camps
        .iter()
        .filter(|c| c.kind == CampKind::Medium && !c.flooded)
        .min_by_key(|c| c.pos.distance_squared(ARENA_WEST))
        .unwrap();
    let camp_pos = camp.pos;
    s.spawn_neutrals();
    let pull_dir = dotaoss_core::move_towards(camp_pos, ARENA_WEST, Fixed::from_int(1400));
    s.hero(sven).at(dotaoss_core::move_towards(
        camp_pos,
        ARENA_WEST,
        Fixed::from_int(220),
    ));
    s.advance(100.ms());
    let initial = s.find_units(sven, |u| {
        u.kind == UnitKind::CreepNeutral && u.pos.within(camp_pos, Fixed::from_int(500))
    });
    assert!(!initial.is_empty());
    let initial_ids: Vec<_> = initial.iter().map(|&u| s.unit_view(u).id).collect();
    let initial_spec_ids: Vec<_> = s
        .full_view()
        .units
        .iter()
        .filter(|u| {
            u.kind == UnitKind::CreepNeutral && u.pos.within(camp_pos, Fixed::from_int(500))
        })
        .map(|u| u.id)
        .collect();
    let sven_pos = s.view(sven).pos;
    let pull_target = *initial
        .iter()
        .min_by_key(|&&u| s.unit_view(u).pos.distance_squared(sven_pos))
        .unwrap();
    let target_hp0 = s.unit_view(pull_target).hp;
    s.hero(sven).attack(pull_target);
    s.wait_until(2.s(), "Sven hits neutral to aggro full camp", |s| {
        s.try_unit_view(pull_target)
            .is_none_or(|v| v.hp < target_hp0)
    });
    s.hero(sven).move_to(pull_dir);
    s.wait_until(6.s(), "pulled creeps leave camp spawn box", |s| {
        let view = s.full_view();
        initial_spec_ids.iter().all(|&id| {
            view.unit(id)
                .is_none_or(|u| !camp.spawn_box.contains(u.pos))
        })
    });
    s.spawn_neutrals();
    s.hero(sven).at(pt(2200, 2200));
    s.hero(axe).at(camp_pos + pt(120, 0));
    s.advance(100.ms());
    let stacked = s.find_units(axe, |u| {
        u.kind == UnitKind::CreepNeutral
            && u.pos.within(camp_pos, Fixed::from_int(500))
            && !initial_ids.contains(&u.id)
    });
    assert!(!stacked.is_empty(), "stacked pack spawned");
    let target = stacked[0];
    let target_id = s.unit_view(target).id;
    let ndef = NeutralKind::of(s.unit_view(target).neutral_creep.unwrap())
        .unwrap()
        .def();
    let (sven_g0, sven_xp0, axe_xp0) = (
        s.player(sven).gold(),
        s.player(sven).xp(),
        s.player(axe).xp(),
    );
    let mark = s.checkpoint();
    s.hero(axe).destroy(target);
    s.advance(100.ms());
    let paid = s
        .events_for(axe)
        .since(mark)
        .all()
        .find_map(|ev| match ev.kind {
            EventKind::Paid {
                payment:
                    dotaoss_proto::Payment::Gold {
                        amount,
                        why: dotaoss_proto::GoldWhy::KillBounty,
                        ..
                    },
                from: Some(u),
                ..
            } if u == target_id => Some(amount),
            _ => None,
        })
        .expect("stacked creep paid Axe");
    assert!((ndef.bounty_gold.min * 80 / 100..=ndef.bounty_gold.max * 80 / 100).contains(&paid));
    let expected_xp = ndef.bounty_xp * 80 / 100;
    let (axe_xp_gain, sven_xp_gain) =
        (s.player(axe).xp() - axe_xp0, s.player(sven).xp() - sven_xp0);
    assert!((expected_xp..=expected_xp + 1).contains(&axe_xp_gain));
    assert!((axe_xp_gain * 25 / 100..=axe_xp_gain * 25 / 100 + 1).contains(&sven_xp_gain));
    let expected_stack_g = paid * 30 / 100;
    assert!((expected_stack_g..=expected_stack_g + 2).contains(&(s.player(sven).gold() - sven_g0)));
}

#[test]
fn unstacked_flooded_camp_evolves_at_15_minutes() {
    let (mut s, [axe, _]) = all_vision_world([Seat::rad(HeroId::AXE), Seat::dire(HeroId::SVEN)]);
    let flooded = map_of(DOTA_ID).camps.iter().find(|c| c.flooded).unwrap();
    s.set_game_time(14 * 60 + 58);
    s.spawn_neutrals();
    let kinds_at = |s: &mut TestServer| -> Vec<_> {
        s.hero(axe).at(flooded.pos + pt(450, 0));
        s.advance(100.ms());
        s.view_of(axe)
            .units()
            .filter(|u| {
                u.kind == UnitKind::CreepNeutral && u.pos.within(flooded.pos, Fixed::from_int(500))
            })
            .filter_map(|u| u.neutral_creep)
            .collect()
    };
    let before_kinds = kinds_at(&mut s);
    assert!(!before_kinds.is_empty());
    s.hero(axe).at(ARENA_WEST);
    s.advance(3.s());
    assert_ne!(
        kinds_at(&mut s),
        before_kinds,
        "unstacked flooded camp evolves at 15:00"
    );
}

/// Where each creep of the camp stands, in the order the camp was filled. The spectator sees them
/// through trees and fog.
fn camp_places(s: &TestServer, creeps: &[EntityId]) -> Vec<Vec2> {
    let seen = s.full_view();
    let place = |id: &EntityId| seen.units.iter().find(|u| u.id == *id).unwrap().pos;
    creeps.iter().map(place).collect()
}

/// The safe lane's small camp, struck once by a smoked Riki 450 units off: the creeps and where each
/// of them stood.
fn camp_struck_from_smoke() -> (TestServer, SeatHandle, Vec<EntityId>, Vec<Vec2>) {
    let (mut s, [riki, _]) = all_vision_world([
        Seat::rad(HeroId::RIKI)
            .level(6)
            .item(item("item_smoke_of_deceit")),
        Seat::dire(HeroId::SVEN),
    ]);
    let camp = safe_lane_small_camp();
    s.spawn_neutrals();
    s.hero(riki).at(camp.pos + pt(450, 0));
    s.advance(100.ms());
    let of_camp = |u: &UnitView| u.team == Team::Neutral && camp.spawn_box.contains(u.pos);
    let struck = s.find_units(riki, of_camp)[0];
    let seen = s.full_view();
    let creeps: Vec<_> = seen
        .units
        .iter()
        .filter(|u| of_camp(u))
        .map(|u| u.id)
        .collect();
    assert!(creeps.len() >= 2);
    let homes = camp_places(&s, &creeps);
    s.hero(riki)
        .use_item(item("item_smoke_of_deceit"))
        .until_effect(riki, EffectId::RUNE_DISGUISE);
    s.hero(riki).hit(struck, 10, DamageKind::Pure);
    (s, riki, creeps, homes)
}

/// How far each creep of the camp stands from its place, squared.
fn strayed(s: &TestServer, creeps: &[EntityId], homes: &[Vec2]) -> Vec<i64> {
    let off = |(at, home): (Vec2, &Vec2)| at.distance_squared(*home);
    camp_places(s, creeps)
        .into_iter()
        .zip(homes)
        .map(off)
        .collect()
}

#[test]
fn a_camp_struck_from_smoke_runs_and_never_answers() {
    let (mut s, riki, creeps, homes) = camp_struck_from_smoke();
    let mark = s.checkpoint();
    s.advance(1.s());
    let all_off = strayed(&s, &creeps, &homes).iter().all(|&off| off > 0);
    assert!(all_off, "every creep of the camp runs");
    s.advance(8.s());
    let answers = s.events_for(riki).since(mark).damaged(riki).count();
    assert_eq!(answers, 0);
}

/// Live 7029: the whole camp runs straight on for 3 s, some 800 to 900 units, before it turns.
#[test]
fn a_camp_struck_from_smoke_runs_for_three_seconds() {
    let (mut s, _, creeps, homes) = camp_struck_from_smoke();
    let still_running = |s: &mut TestServer| {
        let before = strayed(s, &creeps, &homes);
        s.advance(500.ms());
        let after = strayed(s, &creeps, &homes);
        after.iter().zip(&before).all(|(now, then)| now > then)
    };
    s.advance(300.ms());
    assert!(still_running(&mut s), "0.3 to 0.8 s after the blow");
    s.advance(1200.ms());
    assert!(still_running(&mut s), "2.0 to 2.5 s after the blow");
}

/// Live 7029: they turn after 3 s and 6.3 s after the blow each is back within a unit of its spot.
#[test]
fn a_camp_that_ran_comes_all_the_way_home() {
    let (mut s, _, creeps, homes) = camp_struck_from_smoke();
    let two_units = Fixed::from_int(2);
    let at_home = |s: &TestServer| {
        let places = camp_places(s, &creeps);
        let back = |(at, home): &(&Vec2, &Vec2)| at.within(**home, two_units);
        places.iter().zip(&homes).filter(back).count()
    };
    s.advance(1.s());
    assert_eq!(at_home(&s), 0);
    s.advance(11.s());
    assert_eq!(at_home(&s), creeps.len());
}

/// Riki strikes a camp out of Tricks of the Trade, breaks it off with an attack order and fights on.
/// Live 7029: the camp holds its place while he is gone and every creep of it is back at him within
/// 0.5 s; after 3 s each has hit him.
#[test]
fn a_camp_fights_on_when_riki_breaks_off_tricks_of_the_trade() {
    let (mut s, [riki, _]) = all_vision_world([
        Seat::rad(HeroId::RIKI)
            .level(6)
            .learn(AbilityId::TRICKS_OF_THE_TRADE, 1)
            .items([item("item_heart"); 2]),
        Seat::dire(HeroId::SVEN),
    ]);
    let camp = safe_lane_small_camp();
    s.spawn_neutrals();
    s.hero(riki).at(camp.pos + pt(0, 150)).hold();
    s.advance(100.ms());
    let beasts = s.find_units(riki, |u| {
        u.team == Team::Neutral && camp.spawn_box.contains(u.pos)
    });
    let health = |b: &&UnitHandle| s.unit_view(**b).hp;
    let sturdiest = *beasts.iter().max_by_key(health).expect("a camp");
    let biters = |s: &mut TestServer, span: Duration| {
        let mark = s.checkpoint();
        s.advance(span);
        let blows = |beast| s.events_for(riki).damaged(riki).by_source(beast);
        let bit = |beast: &&UnitHandle| blows(beast.id()).since(mark).any();
        beasts.iter().filter(bit).count()
    };
    s.hero(riki).hit(sturdiest, 1, DamageKind::Pure);
    s.advance(1.s());
    assert_eq!(biters(&mut s, 3.s()), beasts.len(), "all answer a blow");

    let here = s.view(riki).pos;
    s.hero(riki)
        .cast_on(AbilityId::TRICKS_OF_THE_TRADE, here)
        .until_cast();
    s.advance(300.ms());
    s.hero(riki).attack(sturdiest);
    assert_eq!(biters(&mut s, 3.s()), beasts.len());
}

#[test]
fn lane_creeps_attack_non_pullable_camp_neutrals_in_range() {
    let (mut s, [axe, _]) = all_vision_world([Seat::rad(HeroId::AXE), Seat::dire(HeroId::SVEN)]);
    let non_pull = map_of(DOTA_ID).camps.iter().find(|c| !c.pullable).unwrap();
    s.spawn_neutrals();
    s.hero(axe).at(non_pull.pos + pt(300, 0));
    s.advance(100.ms());
    let neutrals: Vec<_> = s
        .find_units(axe, |u| {
            u.kind == UnitKind::CreepNeutral && u.pos.within(non_pull.pos, Fixed::from_int(500))
        })
        .into_iter()
        .map(|u| (u, s.unit_view(u).hp))
        .collect();
    assert!(!neutrals.is_empty());
    let closest_pos = neutrals
        .iter()
        .map(|&(u, _)| s.unit_view(u).pos)
        .min_by_key(|p| p.distance_squared(non_pull.pos))
        .unwrap();
    s.create_creeps(axe, false, closest_pos + pt(120, 0));
    s.wait_until(
        3.s(),
        "Radiant lane creep attacks non-pullable neutral",
        |s| {
            neutrals
                .iter()
                .any(|&(u, hp0)| s.try_unit_view(u).is_none_or(|v| v.hp < hp0))
        },
    );
}

#[test]
fn grounded_invulnerable_hero_blocks_neutral_spawn_box() {
    let (mut s, [axe, naga]) = all_vision_world([
        Seat::rad(HeroId::AXE),
        Seat::dire(HeroId::NAGA_SIREN)
            .level(6)
            .learn(AbilityId::SONG_OF_THE_SIREN, 1),
    ]);
    let camp = map_of(DOTA_ID)
        .camps
        .iter()
        .find(|c| c.kind == CampKind::Small && !c.flooded)
        .unwrap();
    s.hero(axe).at(camp.pos);
    s.hero(naga)
        .at(camp.pos + pt(600, 0))
        .cast(AbilityId::SONG_OF_THE_SIREN);
    s.wait_status(axe, StatusFlags::INVULNERABLE);
    s.spawn_neutrals();
    s.advance(150.ms());
    let spawned = s.find_units(axe, |u| {
        u.kind == UnitKind::CreepNeutral && u.pos.within(camp.pos, Fixed::from_int(500))
    });
    assert!(
        spawned.is_empty(),
        "grounded invulnerable hero under Song blocks spawn"
    );
}

#[test]
fn helm_of_the_overlord_keeps_a_dominated_black_dragons_fixed_bounty_at_neutral_growth() {
    let (mut s, [axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE).item("item_helm_of_the_overlord"),
        Seat::dire(HeroId::SVEN).east(500),
    ])
    .with_spectator()
    .passive()
    .build();
    s.start_game();

    let (dragon, _) = s.find_camp_neutral(axe, NeutralKind::BlackDragon);
    s.hero(axe)
        .use_item_on("item_helm_of_the_overlord", dragon)
        .until_cast();
    s.wait_until(1.s(), "Overlord captures Black Dragon", |s| {
        s.unit_view(dragon).team == Team::Radiant
    });

    s.set_game_time(450);
    s.advance(100.ms());
    let dragon_for_sven = s.unit_handle(
        sven,
        s.view_of(sven)
            .units()
            .find(|u| {
                u.team == Team::Radiant && u.neutral_creep == Some(NeutralKind::BlackDragon.id())
            })
            .expect("dominated Black Dragon visible to Sven")
            .id,
    );
    let gold0 = s.player(sven).gold();
    s.hero(sven).destroy(dragon_for_sven);
    s.wait_for_unit_gone(dragon_for_sven, 0.5.s());
    let gained = s.player(sven).gold() - gold0;
    // The fixed 250 bounty; passive income pays at most one gold in the half second waited.
    assert!(
        (250..=251).contains(&gained),
        "Overlord Black Dragon fixed 250g bounty, got {gained}"
    );
}

#[test]
fn a_camp_stacker_earns_at_least_thirty_percent_gold_when_an_ally_kills_a_stacked_creep() {
    let camp = map_of(DOTA_ID)
        .camps
        .iter()
        .find(|c| {
            c.kind == CampKind::Large
                && c.pullable
                && !c.flooded
                && c.pos.x > Fixed::from_int(12_000)
        })
        .expect("Radiant dry large pull camp");
    let (mut s, [kunkka, lina, _]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .night()
        .seed(3)
        .master_key([3; 32])
        .seats([
            Seat::rad(HeroId::KUNKKA)
                .at(ARENA_WEST)
                .learn(AbilityId::TORRENT, 1),
            Seat::rad(HeroId::LINA).east(-200).item("item_dagon_5"),
            Seat::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.spawn_neutrals();
    let outside = [pt(650, 0), pt(-650, 0), pt(0, -650)]
        .into_iter()
        .find_map(|off| {
            s.hero(kunkka).at(camp.pos + off);
            let p = s.view(kunkka).pos;
            (!camp.spawn_box.contains(p)).then_some(p)
        })
        .expect("spot outside spawn box");
    s.set_game_time(115);
    s.hero(kunkka)
        .cast_on(AbilityId::TORRENT, camp.pos)
        .until_cast_within(1.7.s());
    s.hero(kunkka).at(outside);
    s.wait_until(3.s(), "Torrent lifts camp", |srv| {
        let lifted: Vec<bool> = srv
            .view_of(kunkka)
            .units()
            .filter(|u| u.team == Team::Neutral && camp.spawn_box.contains(u.pos))
            .map(|u| u.effects.iter().any(|e| e.id == EffectId::TORRENT_STUN))
            .collect();
        !lifted.is_empty() && lifted.into_iter().all(|b| b)
    });
    s.world_cheat(Cheat::CreepSpawning { on: true });
    s.set_game_time(119);
    s.advance(1.05.s());

    s.hero(lina).at(camp.pos + pt(150, 0));
    let stacked = s
        .view_of(lina)
        .units()
        .filter(|u| {
            u.team == Team::Neutral
                && camp.spawn_box.contains(u.pos)
                && u.effects.iter().any(|e| e.id == EffectId::STACKED_NEUTRAL)
        })
        .max_by_key(|u| u.max_hp)
        .expect("stacked neutral spawned at 2:00");
    let (stacked_id, hp) = (stacked.id, stacked.hp);
    let stacked_h = s.unit_handle(lina, stacked_id);
    if hp > 650 {
        s.hero(lina)
            .damage_on(stacked_h, (hp - 300) as u16, DamageKind::Pure);
    }
    let before = s.player(kunkka).unreliable_gold().unwrap();
    let mark = s.checkpoint();
    s.hero(lina)
        .use_item_on("item_dagon_5", stacked_h)
        .until_death_of(stacked_h);
    let bounty = s
        .events_for(lina)
        .since(mark)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Paid {
                payment:
                    dotaoss_proto::Payment::Gold {
                        amount,
                        why: dotaoss_proto::GoldWhy::KillBounty,
                        ..
                    },
                from: Some(u),
                ..
            } if u == stacked_id => Some(amount),
            _ => None,
        })
        .expect("Lina earned bounty");
    assert_eq!(
        s.player(kunkka).unreliable_gold().unwrap() - before,
        bounty * 30 / 100
    );
}

#[test]
fn living_neutral_creeps_upgrade_ability_levels_at_15_and_30_minutes() {
    let (mut s, [rad, _dire]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).passive(),
        Seat::dire(HeroId::AXE).east(1500).passive(),
    ])
    .at_game_time(65)
    .build();
    let specs = [
        (
            NeutralKind::ForestTrollHighPriest,
            NeutralAbility::Heal,
            [350, 375, 400],
        ),
        (
            NeutralKind::SatyrTrickster,
            NeutralAbility::Purge,
            [400, 450, 500],
        ),
        (
            NeutralKind::DarkTroll,
            NeutralAbility::Ensnare,
            [550, 625, 700],
        ),
        (
            NeutralKind::IceShaman,
            NeutralAbility::IcefireBomb,
            [700, 725, 750],
        ),
    ];
    let creeps: Vec<_> = specs
        .iter()
        .enumerate()
        .map(|(i, &(kind, _, _))| {
            s.spawn_demo_neutral_at(rad, kind, ARENA_WEST + pt(200 + i as i32 * 80, 0))
        })
        .collect();
    // All living neutral creeps start at ability level 1 before 15:00.
    for (&creep, &(_, ab, ranges)) in creeps.iter().zip(&specs) {
        assert_eq!(s.unit_view(creep).ability_level(ab.id()), Some(1));
        assert_eq!(
            dotaoss_core::ability_cast_range(ab.id(), 1),
            ranges[0],
            "{ab:?} L1 range"
        );
    }
    // At 15:00, the SAME living neutral creeps upgrade from level 1 -> 2.
    s.set_game_time(15 * 60 + 5);
    s.advance(100.ms());
    for (&creep, &(_, ab, _)) in creeps.iter().zip(&specs) {
        assert_eq!(
            s.unit_view(creep).ability_level(ab.id()),
            Some(2),
            "living {ab:?} must upgrade to level 2 at 15:00"
        );
    }
    // At 30:00, the SAME living neutral creeps upgrade from level 2 -> 3.
    s.set_game_time(30 * 60 + 5);
    s.advance(100.ms());
    for (&creep, &(_, ab, _)) in creeps.iter().zip(&specs) {
        assert_eq!(
            s.unit_view(creep).ability_level(ab.id()),
            Some(3),
            "living {ab:?} must upgrade to level 3 at 30:00"
        );
    }
}

#[test]
fn stacked_ancient_camp_projects_the_stacked_neutral_modifier() {
    use dotaoss_core::CampKind;
    use dotaoss_core::DOTA_ID;
    use dotaoss_core::effect_def;
    use dotaoss_core::map_of;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::Team;
    use dotaoss_proto::Vec2;
    use dotaoss_testkit::ARENA_EAST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let camp = map_of(DOTA_ID)
        .camps
        .iter()
        .filter(|c| !c.flooded && c.kind == CampKind::Ancient)
        .min_by_key(|c| c.pos.y.raw)
        .unwrap();
    let pull_to = Vec2::from_ints(5300, 7700);
    let (mut s, [axe, _]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .with_spectator()
        .day()
        .seats([
            Seat::rad(HeroId::AXE)
                .at(pull_to)
                .level(20)
                .items(["item_heart", "item_travel_boots"]),
            Seat::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    s.start_game();
    s.spawn_neutrals();

    s.hero(axe).at(camp.pos + Vec2::from_ints(0, -140));
    let original = s.camp_neutrals(axe, camp);
    assert!(!original.is_empty());
    s.hero(axe).attack(original[0]).until_hit_within(2.s());
    s.hero(axe).move_to(pull_to);
    s.wait_until(6.s(), "original ancient creeps leave spawn box", |s| {
        !s.full_view()
            .units
            .iter()
            .any(|u| u.team == Team::Neutral && u.hp > 0 && camp.spawn_box.contains(u.pos))
            && !camp.spawn_box.contains(s.view(axe).pos)
    });

    s.spawn_neutrals();
    assert!(
        s.full_view()
            .units
            .iter()
            .any(|u| u.team == Team::Neutral && u.hp > 0 && camp.spawn_box.contains(u.pos))
    );
    s.hero(axe).at(camp.pos + Vec2::from_ints(0, -140));
    let newly_stacked: Vec<_> = s
        .camp_neutrals(axe, camp)
        .into_iter()
        .filter(|id| !original.contains(id))
        .collect();
    assert!(!newly_stacked.is_empty());
    for id in newly_stacked {
        let u = s.view_of(axe).unit(id).unwrap();
        assert!(
            u.effects
                .iter()
                .any(|e| effect_def(e.id).is_some_and(|d| d.key == "modifier_stacked_neutral"))
        );
    }
}

#[test]
fn clockwerk_power_cogs_allow_a_flooded_camp_to_spawn() {
    use dotaoss_core::CampKind;
    use dotaoss_core::DOTA_ID;
    use dotaoss_core::map_of;
    use dotaoss_proto::AbilityId;
    use dotaoss_proto::EffectId;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::Vec2;
    use dotaoss_scenarios::helpers::arena_all;
    use dotaoss_testkit::ARENA_EAST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let camp = map_of(DOTA_ID)
        .camps
        .iter()
        .find(|c| c.flooded && c.kind == CampKind::Small)
        .unwrap();
    let (mut s, [clock, _]) = arena_all([
        Seat::rad(HeroId::RATTLETRAP)
            .at(camp.pos)
            .learn(AbilityId::POWER_COGS, 1),
        Seat::dire(HeroId::AXE).at(ARENA_EAST),
    ]);
    s.hero(clock)
        .cast(AbilityId::POWER_COGS)
        .until_cast_within(1.s());
    let has_cog = |s: &TestServer| {
        s.view_of(clock)
            .units()
            .any(|u| camp.spawn_box.contains(u.pos) && u.has_effect(EffectId::POWER_COG))
    };
    s.wait_until(1.s(), "Power Cogs inside flooded box", has_cog);
    s.hero(clock).at(camp.pos + Vec2::from_ints(0, -800));
    s.spawn_neutrals();
    assert!(has_cog(&s) && !s.camp_neutrals(clock, camp).is_empty());
}

#[test]
fn stacked_returning_wave_settles_and_aggros_when_home_spot_is_occupied() {
    let cases = [
        (pt(4192, 9120), pt(0, -140), pt(5300, 7700)),
        (pt(13568, 9264), pt(-140, 0), pt(12100, 9264)),
    ];
    for (camp_pos, approach_offset, pull_to) in cases {
        let camp = CAMPS
            .iter()
            .find(|c| c.kind == CampKind::Ancient && !c.flooded && c.pos == camp_pos)
            .expect("dry ancient camp");
        let (mut s, [axe]) = all_vision_world([Seat::rad(HeroId::AXE)
            .level(20)
            .items(["item_heart", "item_travel_boots"])
            .passive()]);
        s.spawn_neutrals();

        assert!(
            !camp_beasts_full(&s, camp).is_empty(),
            "initial wave spawned at {camp_pos:?}"
        );

        // Pull wave 1 out of the spawn box so wave 2 spawns on top of wave 1's home spots.
        s.hero(axe).at(camp.pos + approach_offset);
        let wave1_ids = s.camp_neutrals(axe, camp);
        let pulled = wave1_ids[0];
        s.hero(axe).attack(pulled).until_hit_within(2.s());
        s.hero(axe).move_to(pull_to);
        s.wait_until(8.s(), "wave 1 exits spawn box", |s| {
            camp_beasts_full(s, camp).is_empty() && !camp.spawn_box.contains(s.view(axe).pos)
        });
        s.spawn_neutrals();
        let wave2_count = camp_beasts_full(&s, camp).len();
        assert!(wave2_count > 0, "stacked wave 2 spawned at {camp_pos:?}");

        // Step away and let wave 1 walk back, meet wave 2 occupying its home spots, and settle.
        s.hero(axe).at(pt(2000, 2000)).stop();
        s.advance(20.s());
        assert!(
            camp_beasts_full(&s, camp).len() >= wave1_ids.len() + wave2_count,
            "both waves returned inside the camp box at {camp_pos:?}"
        );

        // Before any blow wakes the camp, every stacked creep must have exited `returning`.
        let still_returning: Vec<_> = s
            .full_view()
            .aggro
            .iter()
            .filter(|a| a.returning)
            .map(|a| a.unit)
            .collect();
        assert!(
            still_returning.is_empty(),
            "no creep at {camp_pos:?} may stay stuck in returning after settling: {still_returning:?}"
        );

        // Strike a wave-1 creep directly and verify it fights back immediately.
        s.hero(axe).at(camp.pos + approach_offset).stop();
        let target_pos = s.view_of(axe).unit(pulled).expect("wave 1 creep").pos;
        s.hero(axe).at(target_pos + approach_offset).stop();
        let mark = s.checkpoint();
        s.hero(axe)
            .damage_on(pulled, 10, dotaoss_proto::DamageKind::Pure);
        s.advance(2.5.s());
        let retaliated = s.events_for(axe).since(mark).damaged(axe).iter().any(|ev| {
            matches!(
                ev.kind,
                dotaoss_proto::EventKind::Damaged {
                    source: Some(src),
                    ..
                } if wave1_ids.contains(&src)
            )
        });
        assert!(
            retaliated,
            "stacked wave-1 creep at {camp_pos:?} must attack back when struck"
        );
    }
}

#[test]
fn returning_neutral_netted_mid_retreat_finishes_walking_home() {
    let (mut s, [naga, _]) = all_vision_world([
        Seat::rad(HeroId::NAGA_SIREN)
            .level(7)
            .learn(AbilityId::ENSNARE, 4)
            .item(item("item_smoke_of_deceit"))
            .passive(),
        Seat::dire(HeroId::SVEN),
    ]);
    let camp = safe_lane_small_camp();
    s.spawn_neutrals();
    s.hero(naga).at(camp.pos + pt(450, 0));
    s.advance(100.ms());

    let of_camp = |u: &UnitView| u.team == Team::Neutral && camp.spawn_box.contains(u.pos);
    let target = s.find_units(naga, of_camp)[0];
    let target_home = s.unit_view(target).pos;
    let target_full_id = s
        .full_view()
        .units
        .iter()
        .find(|u| of_camp(u) && u.pos == target_home)
        .expect("target in spectator view")
        .id;

    // Strike from Smoke so the camp flees past guard distance and then walks back home.
    s.hero(naga)
        .use_item(item("item_smoke_of_deceit"))
        .until_effect(naga, EffectId::RUNE_DISGUISE);
    s.hero(naga).hit(target, 10, DamageKind::Pure);

    // Wait until the creep is returning and enters guard distance (~320..395u from home).
    let inner = Fixed::from_int(320);
    let outer = Fixed::from_int(395);
    s.wait_until(
        10.s(),
        "returning creep reaches ~385u from home spot",
        |s| {
            let full = s.full_view();
            let returning = full
                .aggro
                .iter()
                .any(|a| a.unit == target_full_id && a.returning);
            let Some(at) = full
                .units
                .iter()
                .find(|u| u.id == target_full_id)
                .map(|u| u.pos)
            else {
                return false;
            };
            returning && at.within(target_home, outer) && !at.within(target_home, inner)
        },
    );

    // Root the returning creep with damage-free Ensnare (>1s root) while inside guard distance.
    let net_pos = s
        .full_view()
        .units
        .iter()
        .find(|u| u.id == target_full_id)
        .expect("returning creep in spectator view")
        .pos;
    s.hero(naga).at(net_pos + pt(250, 0)).stop();
    s.hero(naga)
        .cast_on(AbilityId::ENSNARE, target)
        .until_cast();
    s.wait_until(2.s(), "returning creep is rooted by Ensnare", |s| {
        s.full_view()
            .units
            .iter()
            .find(|u| u.id == target_full_id)
            .is_some_and(|u| u.statuses.bits & StatusFlags::ROOTED != 0)
    });

    // Leave the camp alone so the creep resumes its walk home once Ensnare expires.
    s.hero(naga).at(pt(2000, 2000)).stop();
    s.advance(20.s());

    let final_pos = s
        .full_view()
        .units
        .iter()
        .find(|u| u.id == target_full_id)
        .expect("netted creep survives")
        .pos;
    let still_returning = s
        .full_view()
        .aggro
        .iter()
        .any(|a| a.unit == target_full_id && a.returning);
    assert!(!still_returning, "creep finished returning home");
    assert!(
        final_pos.within(target_home, Fixed::from_int(2)),
        "returning creep netted at {net_pos:?} must finish walking home to {target_home:?}, stopped at {final_pos:?}"
    );
}
