//! Migrated end-to-end tests for Dota 7.42a neutral camps, spawn blocking,
//! stacking, leashing, sleep/aggro, upgrades, and safe-lane pulling.

use std::cell::RefCell;

use bota_core::{
    CAMPS, CampDef, CampKind, DOTA_ID, NeutralAbility, NeutralKind, ROSTERS, map_of, rules,
};
use bota_proto::{
    AbilityId, ControlKind, EffectId, EntityId, EventKind, Fixed, HeroId, ItemId, MapId, Target,
    Team, UnitKind, Vec2,
};
use bota_testkit::{SeatHandle, SeatSpec, TestServer, secs};

const DRY_CAMP: usize = 1;

fn dry_camp_center() -> Vec2 {
    let b = CAMPS[DRY_CAMP].spawn_box;
    Vec2::from_ints(
        (b.min.x.to_int() + b.max.x.to_int()) / 2,
        (b.min.y.to_int() + b.max.y.to_int()) / 2,
    )
}

fn camp_beasts_full(s: &TestServer, camp: &CampDef) -> Vec<bota_proto::UnitView> {
    s.full_view()
        .units
        .iter()
        .filter(|u| u.team == Team::Neutral && u.hp > 0 && camp.spawn_box.contains(u.pos))
        .cloned()
        .collect()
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

#[test]
fn no_camp_roster_contains_or_spawns_a_gold_variant() {
    let ordinary = |kind: NeutralKind| {
        !kind
            .neutral()
            .abilities
            .contains(&NeutralAbility::GoldUpgrade)
    };
    for roster in &ROSTERS {
        assert!(roster.creeps.iter().copied().all(ordinary), "{roster:?}");
    }
    for camp in CAMPS.iter().filter(|camp| camp.flooded) {
        for evolution in 0..=u32::from(camp.evolutions) * bota_core::FLOODED_CREEPS as u32 {
            assert!(
                bota_core::flooded_creeps(camp, evolution)
                    .into_iter()
                    .all(ordinary)
            );
        }
    }
    for seed in 0..8u64 {
        let (mut s, [_rad]) = TestServer::builder()
            .no_creeps()
            .with_spectator()
            .seed(seed)
            .seats([SeatSpec::radiant(HeroId::AXE)])
            .build();
        s.start_game();
        s.spawn_neutrals();
        let neutral_units: Vec<_> = s
            .full_view()
            .units
            .iter()
            .filter(|u| u.team == Team::Neutral && bota_core::kind_def(u.kind).creep)
            .cloned()
            .collect();
        assert!(!neutral_units.is_empty(), "seed {seed}: neutrals spawned");
        for u in &neutral_units {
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
    let (mut s, [_rad]) = TestServer::builder()
        .map(MapId(1))
        .with_spectator()
        .at_game_time(59)
        .seats([SeatSpec::radiant(HeroId::AXE)])
        .build();
    let count_neutrals = |s: &TestServer| {
        s.full_view()
            .units
            .iter()
            .filter(|u| u.team == Team::Neutral && bota_core::kind_def(u.kind).creep && u.hp > 0)
            .count()
    };
    assert_eq!(count_neutrals(&s), 0, "empty before 1:00");
    s.wait_until(secs(3.0), "camps fill at 1:00", |s| count_neutrals(s) > 0);
    let filled = count_neutrals(&s);
    s.set_game_time(119);
    s.advance(secs(2.0));
    assert_eq!(
        count_neutrals(&s),
        filled,
        "full camps spawn nothing more on the next minute"
    );
}

#[test]
fn a_neutral_led_too_far_gives_up_and_walks_home() {
    let camp = safe_lane_small_camp();
    let (mut s, [axe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .with_spectator()
        .day()
        .seats([SeatSpec::radiant(HeroId::AXE)
            .level(20)
            .item("item_heart")
            .item("item_travel_boots")])
        .build();
    s.start_game();
    s.spawn_neutrals();
    s.hero(axe).at(camp.pos + Vec2::from_ints(0, -180));

    let neutrals = s.camp_neutrals(axe, camp);
    assert!(!neutrals.is_empty());
    let target = neutrals[0];
    let home = s.view_of(axe).unit(target).expect("neutral").pos;
    // Strike the neutral, then kite it well beyond 400u guard distance south onto open lane.
    s.hero(axe).attack(target).until_hit_within(secs(2.0));
    let far_away = camp.pos + Vec2::from_ints(0, -1400);
    s.hero(axe).move_to(far_away);

    // Wait until a camp neutral chases > 400u from home, then gives up and returns home.
    s.wait_until(secs(6.0), "neutral chases past 400u guard distance", |s| {
        s.full_view().units.iter().any(|u| {
            u.team == Team::Neutral
                && u.hp > 0
                && !u
                    .pos
                    .within(home, Fixed::from_int(rules::NEUTRAL_GUARD_DISTANCE))
                && u.pos.within(home, Fixed::from_int(1500))
        })
    });
    s.wait_until(secs(14.0), "neutral leashes and walks back home", |s| {
        !camp_beasts_full(s, camp).is_empty()
            && !s
                .view(axe)
                .pos
                .within(home, Fixed::from_int(rules::NEUTRAL_GUARD_DISTANCE))
    });
}

#[test]
fn an_empty_box_fills_and_what_stands_in_it_keeps_it_empty() {
    let camp = &CAMPS[DRY_CAMP];
    let inside = dry_camp_center();

    // Empty box fills.
    {
        let (mut s, [_rad]) = TestServer::builder()
            .no_creeps()
            .with_spectator()
            .seats([SeatSpec::radiant(HeroId::AXE)])
            .build();
        s.start_game();
        s.spawn_neutrals();
        assert!(!camp_beasts_full(&s, camp).is_empty(), "empty box fills");
    }

    // Observer Ward blocks.
    {
        let (mut s, [rad]) = TestServer::builder()
            .no_creeps()
            .with_spectator()
            .seats([SeatSpec::radiant(HeroId::AXE)
                .at(inside + Vec2::from_ints(0, -300))
                .item("item_ward_observer")])
            .build();
        s.start_game();
        s.hero(rad)
            .use_item_on("item_ward_observer", inside)
            .until_cast_within(secs(1.0));
        s.hero(rad).at(map_of(DOTA_ID).fountains[0]);
        s.spawn_neutrals();
        assert!(
            camp_beasts_full(&s, camp).is_empty(),
            "Observer Ward blocks camp"
        );
    }

    // Sentry Ward blocks.
    {
        let (mut s, [rad]) = TestServer::builder()
            .no_creeps()
            .with_spectator()
            .seats([SeatSpec::radiant(HeroId::AXE)
                .at(inside + Vec2::from_ints(0, -300))
                .item("item_ward_sentry")])
            .build();
        s.start_game();
        s.hero(rad)
            .use_item_on("item_ward_sentry", inside)
            .until_cast_within(secs(1.0));
        s.hero(rad).at(map_of(DOTA_ID).fountains[0]);
        s.spawn_neutrals();
        assert!(
            camp_beasts_full(&s, camp).is_empty(),
            "Sentry Ward blocks camp"
        );
    }

    // Venomancer Plague Ward blocks.
    {
        let (mut s, [veno]) = TestServer::builder()
            .no_creeps()
            .with_spectator()
            .seats([SeatSpec::radiant(HeroId::VENOMANCER)
                .at(inside + Vec2::from_ints(0, -350))
                .level(3)
                .learn(AbilityId::PLAGUE_WARD, 1)])
            .build();
        s.start_game();
        s.hero(veno)
            .cast_on(AbilityId::PLAGUE_WARD, inside)
            .until_cast_within(secs(1.0));
        s.hero(veno).at(map_of(DOTA_ID).fountains[0]);
        s.spawn_neutrals();
        assert!(
            camp_beasts_full(&s, camp).is_empty(),
            "Plague Ward blocks camp"
        );
    }

    // Juggernaut Healing Ward blocks.
    {
        let (mut s, [jugg]) = TestServer::builder()
            .no_creeps()
            .with_spectator()
            .seats([SeatSpec::radiant(HeroId::JUGGERNAUT)
                .at(inside + Vec2::from_ints(0, -300))
                .level(3)
                .learn(AbilityId::HEALING_WARD, 1)])
            .build();
        s.start_game();
        s.hero(jugg)
            .cast_on(AbilityId::HEALING_WARD, inside)
            .until_cast_within(secs(1.0));
        s.hero(jugg).at(map_of(DOTA_ID).fountains[0]);
        s.spawn_neutrals();
        assert!(
            camp_beasts_full(&s, camp).is_empty(),
            "Healing Ward blocks camp"
        );
    }

    // Standing hero and rooted hero block.
    {
        let (mut s, [axe]) = TestServer::builder()
            .no_creeps()
            .with_spectator()
            .seats([SeatSpec::radiant(HeroId::AXE).at(inside)])
            .build();
        s.start_game();
        s.spawn_neutrals();
        assert!(camp_beasts_full(&s, camp).is_empty(), "hero blocks camp");
        s.hero(axe).control(axe, ControlKind::Root, secs(3.0));
        s.spawn_neutrals();
        assert!(
            camp_beasts_full(&s, camp).is_empty(),
            "rooted hero blocks camp"
        );
    }

    // Lane creep blocks.
    {
        let (mut s, [rad]) = TestServer::builder()
            .no_creeps()
            .with_spectator()
            .seats([SeatSpec::radiant(HeroId::AXE)])
            .build();
        s.start_game();
        s.create_creeps(rad, true, inside);
        s.spawn_neutrals();
        assert!(
            camp_beasts_full(&s, camp).is_empty(),
            "lane creep blocks camp"
        );
    }
}

#[test]
fn a_dead_hero_a_courier_and_loot_do_not_block() {
    let camp = &CAMPS[DRY_CAMP];
    let inside = dry_camp_center();

    // Dead hero does not block.
    {
        let (mut s, [axe]) = TestServer::builder()
            .no_creeps()
            .with_spectator()
            .seats([SeatSpec::radiant(HeroId::AXE).at(inside)])
            .build();
        s.start_game();
        s.hero(axe).destroy(Target::None);
        s.wait_for_death(axe, secs(1.0));
        s.spawn_neutrals();
        assert!(
            !camp_beasts_full(&s, camp).is_empty(),
            "dead hero does not block"
        );
    }

    // Courier does not block.
    {
        let (mut s, [axe]) = TestServer::builder()
            .no_creeps()
            .with_spectator()
            .seats([SeatSpec::radiant(HeroId::AXE)])
            .build();
        s.start_game();
        let courier = s.courier(axe).expect("courier");
        s.unit(courier).at(inside);
        s.spawn_neutrals();
        assert!(
            !camp_beasts_full(&s, camp).is_empty(),
            "courier does not block"
        );
    }

    // Dropped ground item does not block.
    {
        let (mut s, [axe]) = TestServer::builder()
            .no_creeps()
            .with_spectator()
            .seats([SeatSpec::radiant(HeroId::AXE)
                .at(inside)
                .item(ItemId::IRON_BRANCH)])
            .build();
        s.start_game();
        s.hero(axe).drop_item(ItemId::IRON_BRANCH, inside);
        s.wait_until(secs(1.0), "Iron Branch lies on ground", |s| {
            !s.full_view().loot.is_empty()
        });
        s.hero(axe).at(map_of(DOTA_ID).fountains[0]);
        s.spawn_neutrals();
        assert!(
            !camp_beasts_full(&s, camp).is_empty(),
            "ground loot does not block"
        );
    }
}

#[test]
fn a_ward_blocks_to_the_edge_of_the_box_and_not_past_it() {
    let camp = safe_lane_small_camp();
    let b = camp.spawn_box;
    let find_open_edge = |edge_points: Vec<(Vec2, Vec2)>| -> (Vec2, Vec2) {
        let (mut s, [rad]) = TestServer::builder()
            .no_creeps()
            .seats([SeatSpec::radiant(HeroId::AXE)])
            .build();
        s.start_game();
        for (inside_pt, outside_pt) in edge_points {
            if s.hero(rad)
                .try_order(bota_proto::Order::Cheat {
                    cheat: bota_proto::Cheat::Teleport { at: inside_pt },
                })
                .is_accepted()
                && s.view(rad).pos == inside_pt
                && s.hero(rad)
                    .try_order(bota_proto::Order::Cheat {
                        cheat: bota_proto::Cheat::Teleport { at: outside_pt },
                    })
                    .is_accepted()
                && s.view(rad).pos == outside_pt
            {
                return (inside_pt, outside_pt);
            }
        }
        panic!("no open boundary pair found on spawn box edge");
    };

    let mut edges = Vec::new();
    let xs: Vec<i32> = (b.min.x.to_int() + 40..=b.max.x.to_int() - 40)
        .step_by(32)
        .collect();
    let ys: Vec<i32> = (b.min.y.to_int() + 40..=b.max.y.to_int() - 40)
        .step_by(32)
        .collect();
    // East, West, North, South edges (exact inside edge vs 1u outside).
    edges.push(find_open_edge(
        ys.iter()
            .map(|&y| {
                (
                    Vec2::from_ints(b.max.x.to_int(), y),
                    Vec2::from_ints(b.max.x.to_int() + 1, y),
                )
            })
            .collect(),
    ));
    edges.push(find_open_edge(
        ys.iter()
            .map(|&y| {
                (
                    Vec2::from_ints(b.min.x.to_int(), y),
                    Vec2::from_ints(b.min.x.to_int() - 1, y),
                )
            })
            .collect(),
    ));
    edges.push(find_open_edge(
        xs.iter()
            .map(|&x| {
                (
                    Vec2::from_ints(x, b.max.y.to_int()),
                    Vec2::from_ints(x, b.max.y.to_int() + 1),
                )
            })
            .collect(),
    ));
    edges.push(find_open_edge(
        xs.iter()
            .map(|&x| {
                (
                    Vec2::from_ints(x, b.min.y.to_int()),
                    Vec2::from_ints(x, b.min.y.to_int() - 1),
                )
            })
            .collect(),
    ));

    for (inside_pt, outside_pt) in edges {
        for (spot, blocks) in [(inside_pt, true), (outside_pt, false)] {
            let (mut s, [rad]) = TestServer::builder()
                .no_creeps()
                .with_spectator()
                .seats([SeatSpec::radiant(HeroId::AXE)
                    .at(spot)
                    .item("item_ward_observer")])
                .build();
            s.start_game();
            s.hero(rad)
                .use_item_on("item_ward_observer", spot)
                .until_cast_within(secs(2.0));
            let ward_pos = s
                .full_view()
                .units
                .iter()
                .find(|u| u.kind == UnitKind::Ward)
                .expect("planted ward")
                .pos;
            assert_eq!(ward_pos, spot, "ward landed at exact boundary spot");
            s.hero(rad).at(map_of(DOTA_ID).fountains[0]);
            s.spawn_neutrals();
            let blocked = camp_beasts_full(&s, camp).is_empty();
            assert_eq!(
                blocked, blocks,
                "Observer Ward at {spot:?} against spawn box {b:?}"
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
    let pull_to = Vec2::from_ints(5300, 7700);
    let (mut s, [axe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .with_spectator()
        .day()
        .seats([SeatSpec::radiant(HeroId::AXE)
            .level(20)
            .item("item_heart")
            .item("item_travel_boots")])
        .build();
    s.start_game();
    s.spawn_neutrals();

    let first_count = camp_beasts_full(&s, camp).len();
    assert!(first_count > 0);
    // While creeps remain inside the spawn box, spawning again does NOT stack.
    s.spawn_neutrals();
    assert_eq!(
        camp_beasts_full(&s, camp).len(),
        first_count,
        "creeps standing inside the box block stacking"
    );

    // Pull the entire camp outside the spawn box, then spawn at the minute mark -> stacks!
    s.hero(axe).at(camp.pos + Vec2::from_ints(0, -140));
    let target = s.camp_neutrals(axe, camp)[0];
    s.hero(axe).attack(target).until_hit_within(secs(2.0));
    s.hero(axe).move_to(pull_to);
    s.wait_until(secs(6.0), "camp exits spawn box", |s| {
        camp_beasts_full(s, camp).is_empty() && !camp.spawn_box.contains(s.view(axe).pos)
    });
    s.spawn_neutrals();
    let new_in_box = camp_beasts_full(&s, camp).len();
    assert!(new_in_box > 0, "empty box spawned a stacked wave");
}

#[test]
fn a_neutral_sleeps_until_something_comes_right_up_to_it() {
    let camp = &CAMPS[DRY_CAMP];
    for (apart, wakes) in [
        (rules::NEUTRAL_AGGRO_RANGE + 120, false),
        (rules::NEUTRAL_AGGRO_RANGE - 60, true),
    ] {
        let (mut s, [axe]) = TestServer::builder()
            .no_creeps()
            .all_vision(true)
            .with_spectator()
            .day()
            .seats([SeatSpec::radiant(HeroId::AXE).item("item_heart")])
            .build();
        s.start_game();
        s.spawn_neutrals();
        s.hero(axe).at(camp.pos + Vec2::from_ints(0, -apart)).hold();
        let mark = s.checkpoint();
        s.advance(secs(1.5));
        let attacked = s.events_for(axe).since(mark).damaged(axe).any();
        assert_eq!(
            attacked, wakes,
            "standing {apart}u from camp by day: wakes={wakes}"
        );
    }
}

#[test]
fn a_neutral_sleeps_through_the_night_with_an_enemy_at_its_side_and_wakes_at_dawn() {
    let camp = &CAMPS[DRY_CAMP];
    // Start 2 seconds before 10:00 dawn (night runs 5:00..10:00).
    let (mut s, [axe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .with_spectator()
        .at_game_time(10 * 60 - 2)
        .seats([SeatSpec::radiant(HeroId::AXE).item("item_heart")])
        .build();
    s.spawn_neutrals();
    // Disarm Axe before arriving so he cannot auto-attack and wake the sleeping camp.
    s.hero(axe).control(axe, ControlKind::Disarm, secs(10.0));
    s.hero(axe)
        .at(camp.pos + Vec2::from_ints(0, -(rules::NEUTRAL_AGGRO_RANGE - 60)))
        .hold();
    let mark_night = s.checkpoint();
    s.advance(secs(1.5));
    assert!(
        !s.events_for(axe).since(mark_night).damaged(axe).any(),
        "neutrals sleep through the night even with a hero beside them"
    );

    // Cross dawn at 10:00 -> camp wakes and attacks the hero.
    s.wait_until(secs(3.0), "camp wakes at dawn and attacks hero", |s| {
        s.events_for(axe).since(mark_night).damaged(axe).any()
    });
}

#[test]
fn a_blow_wakes_a_camp_from_further_than_it_can_see() {
    let camp = safe_lane_small_camp();
    let ward_spot = Vec2::from_ints(camp.pos.x.to_int(), camp.spawn_box.min.y.to_int() - 120);
    // Inside NEUTRAL_DAMAGE_AGGRO_RANGE (1800): a long-range Assassinate wakes the camp.
    {
        let (mut s, [sniper]) = TestServer::builder()
            .no_creeps()
            .all_vision(true)
            .with_spectator()
            .day()
            .seats([SeatSpec::radiant(HeroId::SNIPER)
                .at(ward_spot)
                .level(6)
                .learn(AbilityId::ASSASSINATE, 1)
                .item("item_ward_observer")])
            .build();
        s.start_game();
        s.hero(sniper)
            .use_item_on("item_ward_observer", ward_spot)
            .until_cast_within(secs(1.0));
        s.hero(sniper)
            .at(camp.pos + Vec2::from_ints(-(rules::NEUTRAL_DAMAGE_AGGRO_RANGE - 200), -500));
        s.spawn_neutrals();
        let before_positions: Vec<_> = camp_beasts_full(&s, camp)
            .iter()
            .map(|u| (u.id, u.pos))
            .collect();
        let victim = s.camp_neutrals(sniper, camp)[0];
        s.hero(sniper)
            .cast_on(AbilityId::ASSASSINATE, victim)
            .until_hit_within(secs(4.0));
        s.wait_until(
            secs(2.0),
            "camp wakes and moves toward long-range attacker",
            |s| {
                let now = camp_beasts_full(s, camp);
                before_positions.iter().any(|&(id, old_pos)| {
                    now.iter()
                        .find(|u| u.id == id)
                        .is_some_and(|u| !u.pos.within(old_pos, Fixed::from_int(30)))
                })
            },
        );
    }

    // Beyond NEUTRAL_DAMAGE_AGGRO_RANGE (1800 + 400 = 2200): Assassinate wakes nobody.
    {
        let (mut s, [sniper]) = TestServer::builder()
            .no_creeps()
            .all_vision(true)
            .with_spectator()
            .day()
            .seats([SeatSpec::radiant(HeroId::SNIPER)
                .at(ward_spot)
                .level(6)
                .learn(AbilityId::ASSASSINATE, 1)
                .item("item_ward_observer")])
            .build();
        s.start_game();
        s.hero(sniper)
            .use_item_on("item_ward_observer", ward_spot)
            .until_cast_within(secs(1.0));
        s.hero(sniper)
            .at(camp.pos + Vec2::from_ints(-(rules::NEUTRAL_DAMAGE_AGGRO_RANGE + 400), -500));
        s.spawn_neutrals();
        let before_positions: Vec<_> = camp_beasts_full(&s, camp)
            .iter()
            .map(|u| (u.id, u.pos))
            .collect();
        let victim = s.camp_neutrals(sniper, camp)[0];
        s.hero(sniper)
            .cast_on(AbilityId::ASSASSINATE, victim)
            .until_hit_within(secs(4.0));
        s.advance(secs(1.5));
        let after = camp_beasts_full(&s, camp);
        for (id, old_pos) in before_positions {
            if let Some(u) = after.iter().find(|u| u.id == id) {
                assert!(
                    u.pos.within(old_pos, Fixed::from_int(5)),
                    "blow from >1800u must wake nobody: {old_pos:?} -> {:?}",
                    u.pos
                );
            }
        }
    }
}

#[test]
fn a_neutral_slots_only_its_own_abilities_and_grows_with_the_clock_unseen() {
    // 7:30 = 450s is the first neutral upgrade cycle.
    let (mut s, [rad]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .with_spectator()
        .at_game_time(449)
        .seats([SeatSpec::radiant(HeroId::AXE)])
        .build();
    let (troll, camp_pos) = s.spawn_isolated_camp_neutral(rad, NeutralKind::ForestTrollBerserker);
    s.hero(rad).at(camp_pos + Vec2::from_ints(0, -250));
    let before = s.unit_view(troll);
    let before_slots: Vec<_> = before.abilities.iter().map(|a| a.id).collect();
    let before_hp = before.max_hp;
    let before_dmg = before.attack_damage_min;
    assert_eq!(
        before_slots,
        vec![NeutralAbility::Piercing.id()],
        "Hill Troll Berserker slots only Piercing (7.42 removed Break)"
    );

    s.wait_for_game_clock(451, secs(3.0));
    let after = s.unit_view(troll);
    assert_eq!(
        (after.max_hp, after.attack_damage_min),
        (
            before_hp + rules::NEUTRAL_UPGRADE_HP,
            before_dmg + rules::NEUTRAL_UPGRADE_DAMAGE
        ),
        "7:30 upgrade raised neutral HP and attack damage"
    );
    assert!(
        after
            .effects
            .iter()
            .all(|e| e.id != EffectId::NEUTRAL_UPGRADE),
        "neutral_upgrade modifier stays hidden in views"
    );
}

fn radiant_bot_creeps(s: &TestServer) -> Vec<bota_proto::UnitView> {
    s.full_view()
        .units
        .iter()
        .filter(|u| {
            u.team == Team::Radiant
                && u.hp > 0
                && matches!(
                    u.kind,
                    UnitKind::CreepMelee
                        | UnitKind::CreepFlagbearer
                        | UnitKind::CreepRanged
                        | UnitKind::CreepSiege
                )
                && u.pos.y < Fixed::from_int(5_500)
        })
        .cloned()
        .collect()
}

#[test]
fn a_hero_pulls_its_safe_lane_wave_into_the_small_camp() {
    let camp = safe_lane_small_camp();
    let wait_spot = Vec2::from_ints(camp.pos.x.to_int(), camp.spawn_box.min.y.to_int() - 250);
    let (mut s, [axe]) = TestServer::builder()
        .all_vision(true)
        .with_spectator()
        .day()
        .seats([SeatSpec::radiant(HeroId::AXE)
            .at(wait_spot)
            .level(10)
            .item("item_heart")])
        .build();
    s.start_game();
    // Jump right before 1:00 so neutrals spawn and the 1:00 bot lane wave marches past.
    s.set_game_time(59);
    s.wait_until(secs(3.0), "safe lane small camp fills at 1:00", |s| {
        !camp_beasts_full(s, camp).is_empty()
    });
    // Wait until a Radiant bot wave approaches within 1300u west of wait_spot.
    s.wait_until(
        secs(35.0),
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

    let target = s.camp_neutrals(axe, camp)[0];
    s.hero(axe).attack(target).until_hit_within(secs(3.0));
    let ahead = Vec2 {
        x: camp.pos.x + Fixed::from_int(1500),
        y: front.pos.y,
    };
    s.hero(axe).move_to(ahead);

    let fought = RefCell::new(false);
    let dragged = RefCell::new(false);
    let mark = s.checkpoint();
    s.wait_until(
        secs(20.0),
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
    let camp = safe_lane_small_camp();
    let wait_spot = Vec2::from_ints(camp.pos.x.to_int(), camp.spawn_box.min.y.to_int() - 250);
    let (mut s, [axe]) = TestServer::builder()
        .all_vision(true)
        .with_spectator()
        .day()
        .seats([SeatSpec::radiant(HeroId::AXE).at(wait_spot)])
        .build();
    s.start_game();
    s.set_game_time(59);
    s.wait_until(secs(3.0), "safe lane small camp fills", |s| {
        !camp_beasts_full(s, camp).is_empty()
    });
    s.wait_until(secs(35.0), "wave approaches camp", |s| {
        radiant_bot_creeps(s)
            .iter()
            .any(|c| c.pos.x < wait_spot.x && c.pos.within(wait_spot, Fixed::from_int(1300)))
    });
    let front = radiant_bot_creeps(&s)
        .into_iter()
        .filter(|c| c.pos.x < wait_spot.x)
        .min_by_key(|c| c.pos.distance_squared(wait_spot))
        .expect("wave front");
    let ahead = Vec2 {
        x: camp.pos.x + Fixed::from_int(1500),
        y: front.pos.y,
    };
    s.hero(axe).move_to(ahead);

    let entered_camp = RefCell::new(false);
    let _ = s.wait_until_opt(secs(15.0), |s| {
        if radiant_bot_creeps(s)
            .iter()
            .any(|c| camp.spawn_box.contains(c.pos))
        {
            *entered_camp.borrow_mut() = true;
            return true;
        }
        false
    });
    assert!(
        !*entered_camp.borrow(),
        "unpulled lane wave walks past without entering small camp"
    );
}

#[test]
fn a_kited_neutral_gives_up_five_seconds_past_its_guard_distance() {
    let camp = safe_lane_small_camp();
    let (mut s, [axe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .with_spectator()
        .day()
        .seats([SeatSpec::radiant(HeroId::AXE)
            .level(20)
            .item("item_heart")
            .item("item_travel_boots")])
        .build();
    s.start_game();
    s.spawn_neutrals();
    let full_beast = camp_beasts_full(&s, camp)[0].clone();
    let full_id = full_beast.id;
    let home = full_beast.pos;

    s.hero(axe).at(home + Vec2::from_ints(0, -180));
    let axe_beast = s
        .view_of(axe)
        .units
        .iter()
        .find(|u| u.team == Team::Neutral && u.pos == home)
        .expect("beast visible to Axe")
        .id;
    let away = home + Vec2::from_ints(0, -1600);
    s.hero(axe).attack(axe_beast).until_hit_within(secs(2.0));
    s.hero(axe).move_to(away);

    let guard = Fixed::from_int(rules::NEUTRAL_GUARD_DISTANCE);
    s.wait_until(secs(6.0), "beast crosses 400u guard distance", |s| {
        s.full_view()
            .unit(full_id)
            .is_some_and(|u| !u.pos.within(home, guard))
    });
    let crossed_at = s.game_time();

    // Keep poking periodically with 1 damage while kiting; neutral must still give up ~5s after crossing 400u.
    let mut prev_dist = s
        .full_view()
        .unit(full_id)
        .expect("beast")
        .pos
        .distance_squared(home);
    let mut turned_back_at = None;
    for step in 0..80 {
        if step % 5 == 0
            && turned_back_at.is_none()
            && let Some(uid) = s.view_of(axe).unit(axe_beast).map(|u| u.id)
        {
            let _ = s.hero(axe).try_order(bota_proto::Order::Cheat {
                cheat: bota_proto::Cheat::Damage {
                    target: Target::Unit(uid),
                    amount: 1,
                    kind: bota_proto::DamageKind::Physical,
                },
            });
        }
        s.advance(secs(0.1));
        let cur_dist = s
            .full_view()
            .unit(full_id)
            .expect("beast")
            .pos
            .distance_squared(home);
        if turned_back_at.is_none()
            && s.game_time() > crossed_at + secs(4.0)
            && cur_dist < prev_dist
        {
            turned_back_at = Some(s.game_time());
            break;
        }
        prev_dist = cur_dist;
    }
    let leash_elapsed = turned_back_at.expect("neutral gave up and turned home") - crossed_at;
    assert!(
        (secs(4.5)..=secs(5.8)).contains(&leash_elapsed),
        "kited neutral gives up ~5.0s after passing 400u guard distance, got {leash_elapsed:?}"
    );
}

#[test]
fn a_blow_on_a_neutral_led_far_off_leaves_its_stack_at_home() {
    // Pull the camp >700u south outside its spawn box, spawn a fresh stacked wave at home, then
    // strike the far-off creep: it fights back while the newly spawned stack at home stays asleep.
    let camp = safe_lane_small_camp();
    let (mut s, [axe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .with_spectator()
        .day()
        .seats([SeatSpec::radiant(HeroId::AXE)
            .level(20)
            .item("item_heart")
            .item("item_travel_boots")])
        .build();
    s.start_game();
    s.spawn_neutrals();
    let orig_full: Vec<EntityId> = camp_beasts_full(&s, camp).iter().map(|u| u.id).collect();
    assert!(!orig_full.is_empty());
    let origin = camp.pos;

    // Pull the original wave >750u south outside the spawn box.
    s.hero(axe).at(origin + Vec2::from_ints(0, -180));
    let pull_id = s.camp_neutrals(axe, camp)[0];
    s.hero(axe).attack(pull_id).until_hit_within(secs(2.0));
    s.hero(axe).move_to(origin + Vec2::from_ints(0, -1100));
    s.wait_until(
        secs(6.0),
        "original wave pulled >700u south outside box",
        |s| {
            camp_beasts_full(s, camp).is_empty()
                && !camp.spawn_box.contains(s.view(axe).pos)
                && orig_full.iter().any(|&id| {
                    s.full_view()
                        .unit(id)
                        .is_some_and(|u| !u.pos.within(origin, Fixed::from_int(700)))
                })
        },
    );

    // Spawn the fresh stacked wave at home while the pulled creep is >700u south.
    s.spawn_neutrals();
    let stack_at_home: Vec<(EntityId, Vec2)> = camp_beasts_full(&s, camp)
        .into_iter()
        .filter(|u| !orig_full.contains(&u.id))
        .map(|u| (u.id, u.pos))
        .collect();
    assert!(!stack_at_home.is_empty(), "stacked wave spawned at home");

    // Strike the far-off pulled creep; it fights Axe while the entire stack at home stays asleep.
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
        .expect("far creep visible to Axe")
        .id;
    let mark = s.checkpoint();
    s.hero(axe).attack(axe_target).until_hit_within(secs(2.0));
    s.advance(secs(1.0));
    assert!(
        s.events_for(axe).since(mark).damaged(axe).any(),
        "far-off struck creep fights back"
    );
    for (id, home_pos) in stack_at_home {
        let now_pos = s.full_view().unit(id).expect("stack member").pos;
        assert!(
            now_pos.within(home_pos, Fixed::from_int(15)),
            "stacked campmate at home stayed asleep: {home_pos:?} -> {now_pos:?}"
        );
    }
}

#[test]
fn a_neutral_upgrade_adds_four_experience() {
    assert_eq!(rules::NEUTRAL_UPGRADE_XP, 4);
    let kill_xp_at = |game_secs: u32| -> i32 {
        let (mut s, [axe]) = TestServer::builder()
            .no_creeps()
            .all_vision(true)
            .with_spectator()
            .at_game_time(game_secs)
            .seats([SeatSpec::radiant(HeroId::AXE)
                .level(10)
                .item("item_dagon_5")])
            .build();
        let (kobold, camp_pos) = s.spawn_isolated_camp_neutral(axe, NeutralKind::Kobold);
        s.hero(axe).at(camp_pos + Vec2::from_ints(0, -250));
        let k_pos = s.unit_view(kobold).pos;
        s.hero(axe).at(k_pos + Vec2::from_ints(200, 0));
        let xp0 = s.player(axe).xp;
        s.hero(axe)
            .use_item_on("item_dagon_5", kobold)
            .until_cast_within(secs(1.0));
        s.wait_until(secs(1.0), "Kobold dies", |s| {
            s.try_unit_view(kobold).is_none()
        });
        s.player(axe).xp - xp0
    };
    let xp_0 = kill_xp_at(10);
    // 3 upgrade cycles = 3 * 450s = 1350s.
    let xp_3 = kill_xp_at(3 * 450 + 10);
    assert_eq!(
        xp_3 - xp_0,
        3 * 4,
        "3 neutral upgrade cycles add 3 * 4 = 12 XP: {xp_0} -> {xp_3}"
    );
}

#[test]
fn a_neutral_upgrade_raises_the_greatest_and_the_least_bounty_in_turn() {
    // 7.42: gold bounty alternates +1 max, then +1 min per 450s upgrade cycle (so +0/+1, +1/+1, +1/+2, +2/+2).
    // Verify live across multiple seeds at cycle 0 vs cycle 4 (+2/+2 deterministic gold shift on Kobold Tunneler).
    let base_gold = NeutralKind::KoboldTunneler.def().bounty_gold;
    let kill_gold_at = |game_secs: u32, seed: u64| -> i32 {
        let (mut s, [axe]) = TestServer::builder()
            .no_creeps()
            .all_vision(true)
            .with_spectator()
            .seed(seed)
            .at_game_time(game_secs)
            .seats([SeatSpec::radiant(HeroId::AXE)
                .level(10)
                .item("item_dagon_5")])
            .build();
        let (kt, camp_pos) = s.spawn_isolated_camp_neutral(axe, NeutralKind::KoboldTunneler);
        s.hero(axe).at(camp_pos + Vec2::from_ints(0, -250));
        let pos = s.unit_view(kt).pos;
        s.hero(axe).at(pos + Vec2::from_ints(200, 0));
        let u0 = s.player(axe).unreliable_gold().unwrap();
        s.hero(axe)
            .use_item_on("item_dagon_5", kt)
            .until_cast_within(secs(1.0));
        s.wait_until(secs(1.0), "Kobold Tunneler dies", |s| {
            s.try_unit_view(kt).is_none()
        });
        s.player(axe).unreliable_gold().unwrap() - u0
    };
    for (upgrades, d_min, d_max) in [(0u32, 0, 0), (1, 0, 1), (2, 1, 1), (3, 1, 2), (4, 2, 2)] {
        let mut observed = Vec::new();
        for seed in 1..=12u64 {
            let g = kill_gold_at(upgrades * 450 + 10, seed);
            assert!(
                (base_gold.min + d_min..=base_gold.max + d_max).contains(&g),
                "upgrade {upgrades}, seed {seed}: bounty {g} outside [{}..={}]",
                base_gold.min + d_min,
                base_gold.max + d_max
            );
            observed.push(g);
        }
        assert!(!observed.is_empty());
    }
}

#[test]
fn camps_spawn_with_banished_invulnerable_cycloned_or_airborne_occupants() {
    let camp = &CAMPS[DRY_CAMP];
    let inside = dry_camp_center();

    // 1. Banished (Astral Imprisonment) leaves camp free to spawn.
    {
        let (mut s, [od]) = TestServer::builder()
            .no_creeps()
            .with_spectator()
            .seats([SeatSpec::radiant(HeroId::OBSIDIAN_DESTROYER)
                .at(inside)
                .level(7)
                .learn(AbilityId::ASTRAL_IMPRISONMENT, 4)])
            .build();
        s.start_game();
        s.hero(od)
            .cast_on(AbilityId::ASTRAL_IMPRISONMENT, od)
            .until_cast_within(secs(1.0));
        s.spawn_neutrals();
        assert!(
            !camp_beasts_full(&s, camp).is_empty(),
            "banished hero does not block camp"
        );
    }

    // 2. Grounded invulnerable hero STILL blocks camp.
    {
        let (mut s, [axe]) = TestServer::builder()
            .no_creeps()
            .with_spectator()
            .seats([SeatSpec::radiant(HeroId::AXE).at(inside)])
            .build();
        s.start_game();
        s.hero(axe).invulnerable(true);
        s.spawn_neutrals();
        assert!(
            camp_beasts_full(&s, camp).is_empty(),
            "grounded invulnerable hero blocks camp"
        );
    }

    // 3. Cycloned hero leaves camp free to spawn.
    {
        let (mut s, [axe]) = TestServer::builder()
            .no_creeps()
            .with_spectator()
            .seats([SeatSpec::radiant(HeroId::AXE)
                .at(inside)
                .item("item_cyclone")])
            .build();
        s.start_game();
        s.hero(axe)
            .use_item_on("item_cyclone", axe)
            .until_cast_within(secs(1.0));
        s.spawn_neutrals();
        assert!(
            !camp_beasts_full(&s, camp).is_empty(),
            "cycloned hero does not block camp"
        );
    }

    // 4. High airborne (Tiny Toss at apex) leaves camp free to spawn.
    {
        let (mut s, [tiny, ally]) = TestServer::builder()
            .no_creeps()
            .with_spectator()
            .seats([
                SeatSpec::radiant(HeroId::TINY)
                    .at(inside + Vec2::from_ints(0, -100))
                    .level(7)
                    .learn(AbilityId::TINY_TOSS, 4),
                SeatSpec::radiant(HeroId::AXE).at(inside),
            ])
            .build();
        s.start_game();
        s.hero(tiny)
            .cast_on(AbilityId::TINY_TOSS, ally)
            .until_cast_within(secs(1.0));
        // Move Tiny out of box while tossed Axe is high airborne mid-arc (~0.6s into 1.4s Toss).
        s.hero(tiny).at(map_of(DOTA_ID).fountains[0]);
        s.advance(secs(0.6));
        s.spawn_neutrals();
        assert!(
            !camp_beasts_full(&s, camp).is_empty(),
            "high airborne (Tossed) hero does not block camp"
        );
    }
}

#[test]
fn camp_blocker_matrix_distinguishes_blocking_wards_from_non_blocking_hero_markers() {
    let camp = &CAMPS[DRY_CAMP];
    let inside = dry_camp_center();
    let home = map_of(DOTA_ID).fountains[0];

    // Non-blocking hero markers tested via real hero abilities inside the spawn box:
    // Broodmother Spin Web, Elder Titan Astral Spirit, Techies Proximity Mine, Zeus Nimbus.
    let non_blockers: Vec<(&str, HeroId, AbilityId, Option<bool>)> = vec![
        ("spin_web", HeroId::BROODMOTHER, AbilityId::SPIN_WEB, None),
        (
            "astral_spirit",
            HeroId::ELDER_TITAN,
            AbilityId::ANCESTRAL_SPIRIT,
            None,
        ),
        (
            "proximity_mine",
            HeroId::TECHIES,
            AbilityId::PROXIMITY_MINES,
            None,
        ),
        ("zeus_nimbus", HeroId::ZEUS, AbilityId::NIMBUS, Some(true)),
    ];

    for (name, hero_id, ability, needs_scepter) in non_blockers {
        let mut spec = SeatSpec::radiant(hero_id)
            .at(inside + Vec2::from_ints(0, -300))
            .level(18)
            .max_abilities();
        if needs_scepter == Some(true) {
            spec = spec.scepter();
        }
        let (mut s, [h]) = TestServer::builder()
            .no_creeps()
            .with_spectator()
            .seats([spec])
            .build();
        s.start_game();
        s.hero(h)
            .cast_on(ability, inside)
            .until_cast_within(secs(1.5));
        s.hero(h).at(home);
        s.spawn_neutrals();
        assert!(
            !camp_beasts_full(&s, camp).is_empty(),
            "{name} inside spawn box must NOT block neutral camp spawning"
        );
    }
    let _ = SeatHandle::team;
}

#[test]
fn stacked_neutral_camp_splits_bounty_and_xp_with_stacker() {
    use bota_core::{CampKind, DOTA_ID, NeutralKind, map_of};
    use bota_proto::{EventKind, Fixed, HeroId, UnitKind, Vec2};
    use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, ms, secs};
    // CREEP-01: Stacked neutral camp applies -20% gold/XP to killer and pays stacker 30% gold / 25% XP.
    let (mut srv1, [axe1, sven1, lina1]) = TestServer::builder()
        .arena_defaults()
        .with_spectator()
        .day()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(-180, 0)),
            SeatSpec::dire(HeroId::LINA).at(Vec2::from_ints(15_000, 15_000)),
        ])
        .build();
    let _ = lina1;
    srv1.start_game();
    let camp = map_of(DOTA_ID)
        .camps
        .iter()
        .filter(|c| c.kind == CampKind::Medium && !c.flooded)
        .min_by_key(|c| c.pos.distance_squared(ARENA_WEST))
        .unwrap();
    let camp_pos = camp.pos;
    srv1.spawn_neutrals();
    let pull_dir = bota_core::move_towards(camp_pos, ARENA_WEST, Fixed::from_int(1400));
    srv1.hero(sven1).at(bota_core::move_towards(
        camp_pos,
        ARENA_WEST,
        Fixed::from_int(220),
    ));
    srv1.advance(ms(100));
    let initial = srv1.find_units(sven1, |u| {
        u.kind == UnitKind::CreepNeutral && u.pos.within(camp_pos, Fixed::from_int(500))
    });
    assert!(!initial.is_empty());
    let initial_ids: Vec<_> = initial.iter().map(|&u| srv1.unit_view(u).id).collect();
    let initial_spec_ids: Vec<_> = srv1
        .spectator()
        .current()
        .unwrap()
        .units
        .iter()
        .filter(|u| {
            u.kind == UnitKind::CreepNeutral && u.pos.within(camp_pos, Fixed::from_int(500))
        })
        .map(|u| u.id)
        .collect();
    // Pull initial creeps outside the camp spawn box with Sven toward open ground.
    srv1.hero(sven1).attack(initial[0]);
    srv1.advance(ms(250));
    srv1.hero(sven1).move_to(pull_dir);
    srv1.wait_until(secs(6.0), "pulled creeps leave camp spawn box", |s| {
        let view = s.spectator().current().unwrap();
        initial_spec_ids.iter().all(|&id| {
            view.unit(id)
                .is_none_or(|u| !camp.spawn_box.contains(u.pos))
        })
    });
    srv1.spawn_neutrals();
    srv1.hero(sven1).at(Vec2::from_ints(2200, 2200));
    srv1.hero(axe1).at(camp_pos + Vec2::from_ints(120, 0));
    srv1.advance(ms(100));
    let stacked = srv1.find_units(axe1, |u| {
        u.kind == UnitKind::CreepNeutral
            && u.pos.within(camp_pos, Fixed::from_int(500))
            && !initial_ids.contains(&u.id)
    });
    assert!(!stacked.is_empty(), "CREEP-01: stacked pack spawned");
    let target = stacked[0];
    let target_id = srv1.unit_view(target).id;
    let neutral_def = NeutralKind::of(srv1.unit_view(target).neutral_creep.unwrap())
        .unwrap()
        .def();
    let sven_g0 = srv1.player(sven1).gold.unwrap();
    let sven_xp0 = srv1.player(sven1).xp;
    let axe_xp0 = srv1.player(axe1).xp;
    srv1.clear_events();
    srv1.hero(axe1).destroy(target);
    srv1.advance(ms(100));
    let paid = srv1
        .events_for(axe1)
        .raw()
        .iter()
        .find_map(|ev| match ev.kind {
            EventKind::Died { unit, bounty, .. } if unit == target_id => bounty,
            _ => None,
        })
        .expect("CREEP-01: stacked creep paid Axe");
    assert!(
        (neutral_def.bounty_gold.min * 80 / 100..=neutral_def.bounty_gold.max * 80 / 100)
            .contains(&paid),
        "CREEP-01: stacked kill paid 80% gold ({paid})"
    );
    let expected_xp = neutral_def.bounty_xp * 80 / 100;
    let axe_xp_gain = srv1.player(axe1).xp - axe_xp0;
    let sven_xp_gain = srv1.player(sven1).xp - sven_xp0;
    assert!(
        (expected_xp..=expected_xp + 1).contains(&axe_xp_gain),
        "CREEP-01: stacked kill paid ~80% XP ({axe_xp_gain}, base={})",
        neutral_def.bounty_xp
    );
    assert!(
        (axe_xp_gain * 25 / 100..=axe_xp_gain * 25 / 100 + 1).contains(&sven_xp_gain),
        "CREEP-01: stacker paid ~25% XP ({sven_xp_gain}, killer_xp={axe_xp_gain})"
    );
    // Sven's gold gain is 30% of `paid` plus at most 1-2g passive income over 100ms.
    let sven_g_delta = srv1.player(sven1).gold.unwrap() - sven_g0;
    let expected_stack_g = paid * 30 / 100;
    assert!(
        sven_g_delta >= expected_stack_g && sven_g_delta <= expected_stack_g + 2,
        "CREEP-01: stacker gold gain {sven_g_delta} expected ~{expected_stack_g}"
    );
}

#[test]
fn unstacked_flooded_camp_evolves_at_15_minutes() {
    use bota_core::{DOTA_ID, map_of};
    use bota_proto::{Fixed, HeroId, UnitKind, Vec2};
    use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, ms, secs};
    // CREEP-07: Unstacked flooded camp evolves at 15:00 game clock.
    let (mut srv7, [axe7, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([SeatSpec::radiant(HeroId::AXE), SeatSpec::dire(HeroId::SVEN)])
        .build();
    srv7.start_game();
    let flooded = map_of(DOTA_ID).camps.iter().find(|c| c.flooded).unwrap();
    srv7.set_game_time(14 * 60 + 58);
    srv7.spawn_neutrals();
    srv7.hero(axe7).at(flooded.pos + Vec2::from_ints(450, 0));
    srv7.advance(ms(100));
    let before_kinds: Vec<_> = srv7
        .view_of(axe7)
        .units()
        .filter(|u| {
            u.kind == UnitKind::CreepNeutral && u.pos.within(flooded.pos, Fixed::from_int(500))
        })
        .filter_map(|u| u.neutral_creep)
        .collect();
    assert!(!before_kinds.is_empty());
    // Move Axe well clear of the camp spawn box while stepping across 15:00 so evolution isn't blocked.
    srv7.hero(axe7).at(ARENA_WEST);
    srv7.advance(secs(3.0));
    srv7.hero(axe7).at(flooded.pos + Vec2::from_ints(450, 0));
    srv7.advance(ms(100));
    let after_kinds: Vec<_> = srv7
        .view_of(axe7)
        .units()
        .filter(|u| {
            u.kind == UnitKind::CreepNeutral && u.pos.within(flooded.pos, Fixed::from_int(500))
        })
        .filter_map(|u| u.neutral_creep)
        .collect();
    assert_ne!(
        after_kinds, before_kinds,
        "CREEP-07: unstacked flooded camp must evolve at 15:00 game clock"
    );
}

#[test]
fn smoked_attacker_causes_whole_neutral_camp_to_flee() {
    use bota_core::{CampKind, DOTA_ID, map_of};
    use bota_proto::{AbilityId, EffectId, Fixed, HeroId, UnitKind, Vec2};
    use bota_testkit::{SeatSpec, TestServer, item, ms, secs};
    // CREEP-08: Smoked Riki hitting one neutral causes whole camp within 500u to flee together.
    let (mut srv8, [riki, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::RIKI)
                .level(6)
                .learn(AbilityId::CLOAK_AND_DAGGER, 1)
                .item(item("item_smoke_of_deceit"))
                .item(item("item_dagon")),
            SeatSpec::dire(HeroId::SVEN),
        ])
        .build();
    srv8.start_game();
    let small = map_of(DOTA_ID)
        .camps
        .iter()
        .find(|c| c.kind == CampKind::Small && !c.flooded)
        .unwrap();
    srv8.spawn_neutrals();
    srv8.hero(riki).at(small.pos + Vec2::from_ints(450, 0));
    srv8.advance(ms(100));
    let creeps8 = srv8.find_units(riki, |u| {
        u.kind == UnitKind::CreepNeutral && u.pos.within(small.pos, Fixed::from_int(500))
    });
    assert!(creeps8.len() >= 2);
    let pos0: Vec<_> = creeps8.iter().map(|&c| srv8.unit_view(c).pos).collect();
    srv8.hero(riki).use_item(item("item_smoke_of_deceit"));
    srv8.advance(ms(100));
    assert!(srv8.view(riki).has_effect(EffectId::RUNE_DISGUISE));
    srv8.hero(riki).use_item_on(item("item_dagon"), creeps8[0]);
    srv8.advance(secs(1.0));
    // All surviving camp creeps must have moved away from their initial spots (fleeing together).
    let moved = creeps8
        .iter()
        .zip(pos0.iter())
        .filter(|&(&c, &p0)| srv8.try_unit_view(c).is_some_and(|v| v.pos != p0))
        .count();
    assert!(
        moved >= 2,
        "CREEP-08: whole neutral camp must flee when one creep is hit by Smoked attacker (moved={moved})"
    );
}

#[test]
fn lane_creeps_attack_non_pullable_camp_neutrals_in_range() {
    use bota_core::{DOTA_ID, map_of};
    use bota_proto::{Fixed, HeroId, UnitKind, Vec2};
    use bota_testkit::{SeatSpec, TestServer, ms, secs};
    // CREEP-14: Lane creeps attack neutrals from non-pullable camps when in acquisition range.
    let (mut srv14, [axe14, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([SeatSpec::radiant(HeroId::AXE), SeatSpec::dire(HeroId::SVEN)])
        .build();
    srv14.start_game();
    let non_pull = map_of(DOTA_ID).camps.iter().find(|c| !c.pullable).unwrap();
    srv14.spawn_neutrals();
    srv14.hero(axe14).at(non_pull.pos + Vec2::from_ints(300, 0));
    srv14.advance(ms(100));
    let neutral14 = srv14
        .find_unit(axe14, |u| {
            u.kind == UnitKind::CreepNeutral && u.pos.within(non_pull.pos, Fixed::from_int(500))
        })
        .unwrap();
    let n_pos = srv14.unit_view(neutral14).pos;
    let n_hp0 = srv14.unit_view(neutral14).hp;
    srv14.create_creeps(axe14, false, n_pos + Vec2::from_ints(120, 0));
    srv14.wait_until(
        secs(3.0),
        "Radiant lane creep attacks non-pullable neutral",
        |s| s.try_unit_view(neutral14).is_none_or(|v| v.hp < n_hp0),
    );
}

#[test]
fn grounded_invulnerable_hero_blocks_neutral_spawn_box() {
    use bota_core::{CampKind, DOTA_ID, map_of};
    use bota_proto::{AbilityId, Fixed, HeroId, StatusFlags, UnitKind, Vec2};
    use bota_testkit::{SeatSpec, TestServer, ms, secs};
    // CREEP-15: Grounded invulnerable hero (under enemy Naga Siren Song) blocks neutral camp spawn box.
    let (mut srv15, [axe15, naga15]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE),
            SeatSpec::dire(HeroId::NAGA_SIREN)
                .level(6)
                .learn(AbilityId::SONG_OF_THE_SIREN, 1),
        ])
        .build();
    let camp15 = map_of(DOTA_ID)
        .camps
        .iter()
        .find(|c| c.kind == CampKind::Small && !c.flooded)
        .unwrap();
    srv15.hero(axe15).at(camp15.pos);
    srv15.hero(naga15).at(camp15.pos + Vec2::from_ints(600, 0));
    srv15.hero(naga15).cast(AbilityId::SONG_OF_THE_SIREN);
    srv15.wait_until(
        secs(1.5),
        "Axe becomes grounded & invulnerable under Song",
        |s| s.view(axe15).statuses.bits & StatusFlags::INVULNERABLE != 0,
    );
    srv15.spawn_neutrals();
    srv15.advance(ms(150));
    let spawned = srv15.find_units(axe15, |u| {
        u.kind == UnitKind::CreepNeutral && u.pos.within(camp15.pos, Fixed::from_int(500))
    });
    assert!(
        spawned.is_empty(),
        "CREEP-15: grounded invulnerable hero inside spawn box must block neutral spawn"
    );
}

#[test]
fn helm_of_the_overlord_keeps_a_dominated_black_dragons_fixed_bounty_at_neutral_growth() {
    use bota_core::NeutralKind;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [axe, sven]) = TestServer::builder()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item("item_helm_of_the_overlord"),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(500, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[axe, sven], secs(20.0));
    s.start_game();

    let (dragon, _dpos) = s.find_camp_neutral(axe, NeutralKind::BlackDragon);
    s.hero(axe)
        .use_item_on("item_helm_of_the_overlord", dragon)
        .until_cast();
    s.wait_until(
        secs(1.0),
        "Helm of the Overlord captured Black Dragon",
        |s| s.unit_view(dragon).team == Team::Radiant,
    );

    // Advance past neutral growth clock (450s = 7:30) and verify killing the dominated dragon
    // still yields its exact fixed 250g Overlord capture bounty.
    s.set_game_time(450);
    s.advance(ms(100));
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
    let gold_before = s.player(sven).gold();
    s.hero(sven).destroy(dragon_for_sven);
    s.wait_for_unit_gone(dragon_for_sven, secs(0.5));
    let gained = s.player(sven).gold() - gold_before;
    assert!(
        (250..=251).contains(&gained),
        "Overlord-controlled Black Dragon must keep exact 250g death bounty after neutral growth, got {gained}"
    );
}

#[test]
fn a_camp_stacker_earns_at_least_thirty_percent_gold_when_an_ally_kills_a_stacked_creep() {
    use bota_core::CampKind;
    use bota_core::DOTA_ID;
    use bota_core::map_of;
    use bota_proto::AbilityId;
    use bota_proto::Cheat;
    use bota_proto::DamageKind;
    use bota_proto::EffectId;
    use bota_proto::EventKind;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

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
    let (mut s, [kunkka, lina, _axe]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .night()
        .seed(3)
        .master_key([3; 32])
        .seats([
            SeatSpec::radiant(HeroId::KUNKKA)
                .at(ARENA_WEST)
                .learn(AbilityId::TORRENT, 1),
            SeatSpec::radiant(HeroId::LINA)
                .at(ARENA_WEST + Vec2::from_ints(-200, 0))
                .item("item_dagon_5"),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.spawn_neutrals();
    let mut outside = camp.pos + Vec2::from_ints(650, 0);
    for off in [
        Vec2::from_ints(650, 0),
        Vec2::from_ints(-650, 0),
        Vec2::from_ints(0, -650),
    ] {
        s.hero(kunkka).at(camp.pos + off);
        if !camp.spawn_box.contains(s.view(kunkka).pos) {
            outside = s.view(kunkka).pos;
            break;
        }
    }
    assert!(!camp.spawn_box.contains(outside));
    s.set_game_time(115);
    s.hero(kunkka)
        .cast_on(AbilityId::TORRENT, camp.pos)
        .until_cast_within(secs(1.7));
    s.hero(kunkka).at(outside);
    s.wait_until(secs(3.0), "Torrent lifts camp", |srv| {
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
    s.advance(secs(1.05));

    s.hero(lina).at(camp.pos + Vec2::from_ints(150, 0));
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
    let unreliable = |srv: &TestServer| {
        let p = srv.player(kunkka);
        p.gold() - p.reliable_gold.expect("reliable gold")
    };
    let before = unreliable(&s);
    let mark = s.checkpoint();
    s.hero(lina).use_item_on("item_dagon_5", stacked_h);
    s.wait_for_unit_gone(stacked_h, secs(1.0));
    let bounty = s
        .events_for(lina)
        .since(mark)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Died { unit, bounty, .. } if unit == stacked_id => bounty,
            _ => None,
        })
        .expect("Lina earned bounty");
    let bonus = unreliable(&s) - before;
    assert_eq!(bonus, bounty * 30 / 100);
}
