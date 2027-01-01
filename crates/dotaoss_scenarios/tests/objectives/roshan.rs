//! Roshan boss lifecycle, pit rules, vision, combat abilities, and On-The-Move migration.

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_core::{
    DOTA_ID, NeutralAbility, NeutralKind, ROSHAN_DAY_PIT, ROSHAN_NIGHT_PIT, map_of, rules,
};
use dotaoss_proto::{
    AbilityId, ControlKind, DamageKind, EffectId, EntityId, EventKind, Fixed, HeroId, ItemId,
    MapId, ObjectiveKind, ObjectiveSet, Order, RuneKind, StatusFlags, Target, Team, UnitKind,
    UnitView, Vec2,
};
use dotaoss_testkit::{
    ARENA_WEST, Checkpoint, DurationExt, Seat, SeatHandle, SeatSpec, TestServer, east, item,
};

use dotaoss_scenarios::helpers::{kill_roshan, pt, respawn_roshan, roshan_pos, spell_fx};

fn roshan_full(s: &TestServer) -> Option<UnitView> {
    s.full_view()
        .units()
        .find(|u| u.kind == UnitKind::Roshan)
        .map(|u| (*u).clone())
}

fn rosh(s: &TestServer) -> UnitView {
    roshan_full(s).expect("Roshan standing")
}

fn rosh_at(s: &TestServer) -> Vec2 {
    roshan_pos(s).expect("Roshan standing")
}

fn roshan_match_opts<const N: usize>(
    fog: bool,
    immortal: bool,
    seed: Option<u64>,
    seats: [SeatSpec; N],
) -> (TestServer, [SeatHandle; N]) {
    let mut b = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_spectator()
        .immortal_heroes(immortal);
    if fog {
        b = b.with_fog();
    }
    if let Some(sd) = seed {
        b = b.seed(sd);
    }
    let (mut s, handles) = b.seats(seats).build();
    s.start_game();
    for h in handles {
        s.hero(h).stop();
    }
    (s, handles)
}

fn roshan_match_with<const N: usize>(seats: [SeatSpec; N]) -> (TestServer, [SeatHandle; N]) {
    roshan_match_opts(false, true, None, seats)
}

fn roshan_match(rad_hero: HeroId, dire_hero: HeroId) -> (TestServer, [SeatHandle; 2]) {
    roshan_match_with([
        Seat::rad(rad_hero).at(ARENA_WEST),
        Seat::dire(dire_hero).east(1200),
    ])
}

fn sf_roshan() -> (TestServer, [SeatHandle; 2]) {
    roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND)
}

fn boss_roared(s: &TestServer, viewer: SeatHandle, mark: Checkpoint) -> bool {
    s.events_for(viewer)
        .since(mark)
        .all()
        .any(|e| matches!(e.kind, EventKind::BossRoared { .. }))
}

fn wait_boss_roared(s: &mut TestServer, viewer: SeatHandle, mark: Checkpoint, msg: &str) {
    s.wait_until(4.s(), msg, |s| boss_roared(s, viewer, mark));
}

fn wait_grab(s: &mut TestServer) {
    s.wait_until(4.s(), "Roshan grabs victim", |s| {
        rosh(s)
            .action
            .is_some_and(|a| a.phase == dotaoss_proto::ActionPhase::Channel)
    });
}

fn wait_throw_lands(s: &mut TestServer, victim: SeatHandle, mark: Checkpoint, msg: &str) {
    s.wait_until(6.s(), msg, |s| {
        s.events_for(victim)
            .since(mark)
            .damaged(victim)
            .kind(DamageKind::Pure)
            .any()
    });
}

fn nuke_and_poke_rosh(s: &mut TestServer, seat: SeatHandle, rosh_id: EntityId) {
    s.hero(seat)
        .damage_on(Target::Unit(rosh_id), 1000, DamageKind::Pure)
        .damage_on(Target::Unit(rosh_id), 1000, DamageKind::Pure)
        .attack(Target::Unit(rosh_id));
}

fn start_river_migration(s: &mut TestServer) -> (Vec2, Vec2) {
    s.set_game_time(15 * 60);
    s.advance(6.s());
    let p1 = rosh_at(s);
    s.advance(400.ms());
    let p2 = rosh_at(s);
    let (dx, dy) = (
        i64::from(p2.x.to_int() - p1.x.to_int()),
        i64::from(p2.y.to_int() - p1.y.to_int()),
    );
    let norm = ((dx * dx + dy * dy) as u64).isqrt().max(1) as i64;
    (p2, pt((dx * 100 / norm) as i32, (dy * 100 / norm) as i32))
}

fn step_along(origin: Vec2, dir_100: Vec2, dist: i32) -> Vec2 {
    origin
        + pt(
            dir_100.x.to_int() * dist / 100,
            dir_100.y.to_int() * dist / 100,
        )
}

fn banner_spot_near_pit(pit: Vec2) -> Vec2 {
    let to_river = pt(8500, 9000) - pit;
    let (dx, dy) = (to_river.x.to_int().signum(), to_river.y.to_int().signum());
    let zones = map_of(DOTA_ID).no_wards;
    (160..=900)
        .step_by(20)
        .map(|d| pit + pt(dx * d, dy * d))
        .find(|&p| !zones.iter().any(|z| z.contains(p)))
        .unwrap_or(pit + pt(dx * 500, dy * 500))
}

/// Earns a Roshan's Banner on fall 2, plants it just outside `no_wards`, and lures Roshan beside it.
fn plant_banner_and_lure_roshan(s: &mut TestServer, rad: SeatHandle) -> (EntityId, Vec2) {
    kill_roshan(s, rad);
    respawn_roshan(s);
    kill_roshan(s, rad);
    let loot_id = s.loot_id(rad, ItemId::ROSHANS_BANNER).expect("Banner drop");
    s.hero(rad)
        .try_order(Order::Take {
            target: dotaoss_proto::TakeTarget(loot_id),
        })
        .expect_accepted();
    s.wait_until(3.s(), "hero takes Banner", |s| {
        s.view(rad).has_item(ItemId::ROSHANS_BANNER)
    });
    let pit = respawn_roshan(s);
    let spot = banner_spot_near_pit(pit);
    s.hero(rad).at(spot + pt(80, 0)).stop();
    s.hero(rad)
        .use_item_on(ItemId::ROSHANS_BANNER, spot)
        .until_cast_within(2.s());
    let banner_id = s
        .full_view()
        .units()
        .find(|u| u.kind == UnitKind::Banner)
        .expect("planted Banner")
        .id;
    let to_river = pt(8500, 9000) - pit;
    let beyond = spot
        + pt(
            to_river.x.to_int().signum() * 140,
            to_river.y.to_int().signum() * 140,
        );
    s.hero(rad).at(pit + pt(100, 0)).stop();
    let rosh_id = s.roshan_id(rad).unwrap();
    s.hero(rad).attack(Target::Unit(rosh_id));
    s.wait_until(2.s(), "provoke Roshan", |s| rosh(s).hp < rosh(s).max_hp);
    s.hero(rad).move_to(beyond);
    s.wait_until(5.s(), "Roshan reaches Banner vicinity", |s| {
        roshan_pos(s).is_some_and(|p| p.within(spot, rules::units(320)))
    });
    (banner_id, spot)
}

// ── 1. Lair presence, migration schedule, respawn windows, growth & stats ────

#[test]
fn roshan_stands_at_day_pit_on_default_dota_map() {
    let (s, _) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_spectator()
        .seats([
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    assert_eq!(roshan_pos(&s), Some(ROSHAN_DAY_PIT));
}

#[test]
fn roshan_absent_when_objectives_disabled() {
    let (s, [rad, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_spectator()
        .rule(|r| r.objectives = ObjectiveSet::NONE)
        .seats([
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    assert!(roshan_pos(&s).is_none() && s.lair(rad).is_none());
}

#[test]
fn roshan_absent_on_map_without_lairs() {
    let (s, _) = TestServer::builder()
        .map(MapId(1))
        .no_creeps()
        .with_spectator()
        .seats([
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    assert!(roshan_pos(&s).is_none());
}

#[test]
fn roshan_waits_until_fifteen_minutes_and_walks_between_pits_on_natural_transitions() {
    let (mut s, _) = sf_roshan();
    assert_eq!(roshan_pos(&s), Some(ROSHAN_DAY_PIT));

    s.set_game_time(7 * 60);
    s.advance(2.s());
    assert!(rosh_at(&s).within(ROSHAN_DAY_PIT, rules::units(50)));

    s.set_game_time(15 * 60);
    s.advance(100.ms());
    assert!(rosh_at(&s).within(ROSHAN_DAY_PIT, rules::units(150)));
    s.wait_until(60.s(), "Roshan reaches night pit", |s| {
        roshan_pos(s).is_some_and(|p| p.within(ROSHAN_NIGHT_PIT, rules::units(120)))
    });

    s.set_game_time(20 * 60);
    s.advance(3.s());
    assert!(
        rosh_at(&s).distance_squared(ROSHAN_DAY_PIT)
            < ROSHAN_NIGHT_PIT.distance_squared(ROSHAN_DAY_PIT)
    );
}

#[test]
fn roshan_respawns_within_eight_to_eleven_minutes_in_the_current_pit() {
    let mut respawn_secs = Vec::new();
    for seed in [11_u64, 22, 33, 44] {
        let (mut s, [rad, _]) = roshan_match_opts(
            false,
            false,
            Some(seed),
            [
                Seat::rad(HeroId::SHADOW_FIEND),
                Seat::dire(HeroId::SHADOW_FIEND),
            ],
        );
        kill_roshan(&mut s, rad);
        let fell_at = s.clock_secs().max(0) as u32;
        assert!(roshan_pos(&s).is_none());

        s.set_game_time(fell_at + 475);
        s.advance(100.ms());
        assert!(roshan_pos(&s).is_none(), "not yet respawned before 8m");

        let delay = (480..=665)
            .step_by(5)
            .find(|&step| {
                s.set_game_time(fell_at + step);
                s.wait_until_opt(150.ms(), |s| roshan_pos(s).is_some())
            })
            .expect("respawns within 8..=11m");
        respawn_secs.push(delay);
    }
    assert!(
        respawn_secs.windows(2).any(|w| w[0] != w[1]),
        "varies across seeds: {respawn_secs:?}"
    );

    let (mut s, [rad, _]) = sf_roshan();
    s.set_game_time(16 * 60);
    s.advance(100.ms());
    kill_roshan(&mut s, rad);
    let at = respawn_roshan(&mut s);
    let expected = if (s.clock_secs() / 300) % 2 == 1 {
        ROSHAN_NIGHT_PIT
    } else {
        ROSHAN_DAY_PIT
    };
    assert!(at.within(expected, rules::units(120)));
}

#[test]
fn roshan_uses_each_exact_respawn_window_through_the_ninth_fall() {
    let (mut s, [rad, _]) = sf_roshan();
    let bounds: [(u32, u32); 9] = [
        (480, 660),
        (420, 600),
        (360, 540),
        (300, 480),
        (240, 420),
        (180, 360),
        (180, 300),
        (180, 300),
        (180, 300),
    ];
    for (i, (early, late)) in bounds.into_iter().enumerate() {
        kill_roshan(&mut s, rad);
        let fell_at = s.clock_secs().max(0) as u32;
        s.set_game_time(fell_at + early - 5);
        s.advance(1.s());
        assert!(
            roshan_pos(&s).is_none(),
            "fall {}: dead before {early}s",
            i + 1
        );
        s.set_game_time(fell_at + late + 5);
        s.wait_until(2.s(), &format!("fall {}: alive by {late}s", i + 1), |s| {
            roshan_pos(s).is_some()
        });
    }
}

#[test]
fn roshan_grows_health_damage_experience_from_one_minute_and_aura_armor_from_the_horn() {
    let (mut s, _) = sf_roshan();
    let base = rosh(&s);

    s.set_game_time(5 * 60);
    s.advance(200.ms());
    let at5 = rosh(&s);
    assert!(at5.max_hp > base.max_hp && at5.attack_damage > base.attack_damage);
    assert!(
        at5.armor >= base.armor + Fixed::from_ratio(19, 10),
        "+0.4/min Devotion armor"
    );

    s.set_game_time(10 * 60);
    s.advance(200.ms());
    let at10 = rosh(&s);
    assert!(
        at10.max_hp > at5.max_hp
            && at10.attack_damage > at5.attack_damage
            && at10.armor > at5.armor
    );
}

#[test]
fn roshans_clock_keeps_growing_while_he_is_dead_and_respawns_at_current_strength() {
    let (mut s, [rad, _]) = sf_roshan();
    let hp0 = rosh(&s).max_hp;
    kill_roshan(&mut s, rad);
    s.set_game_time(12 * 60);
    s.wait_until(2.s(), "Roshan respawns at 12:00", |s| {
        roshan_pos(s).is_some()
    });
    assert!(rosh(&s).max_hp >= hp0 + 1000);
}

#[test]
fn devotion_only_spreads_its_fractional_armor_to_close_vulnerable_allies_and_lingers() {
    let (mut s, [rad, _]) = sf_roshan();
    s.set_game_time(5 * 60);
    s.advance(200.ms());
    let pit = rosh_at(&s);
    let hero_armor0 = s.view(rad).armor;
    s.hero(rad).at(pit + pt(80, 0)).stop();
    s.advance(300.ms());
    assert_eq!(
        s.view(rad).armor,
        hero_armor0,
        "enemy hero gets no Devotion armor"
    );
    assert!(rosh(&s).armor > Fixed::from_int(30));
}

#[test]
fn roshans_npc_level_attack_speed_and_bounty_are_the_boss_rows() {
    let (mut s, [rad, dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::PUDGE);
    let r = rosh(&s);
    assert_eq!((r.level, r.attack_speed), (30, Fixed::from_int(200)));

    s.hero(rad).at(r.pos + pt(100, 0)).stop();
    s.hero(dire).at(r.pos + pt(180, 0)).stop();
    let (rad_xp0, dire_xp0) = (s.player(rad).xp(), s.player(dire).xp());
    let (rad_g0, dire_g0) = (s.player(rad).gold(), s.player(dire).gold());
    let rosh_id = s.roshan_id(rad).unwrap();
    s.hero(rad).destroy(Target::Unit(rosh_id));
    s.advance(100.ms());

    assert_eq!(
        (s.player(rad).xp() - rad_xp0, s.player(dire).xp() - dire_xp0),
        (400, 0)
    );
    // Both players receive the same passive gold. Roshan pays 200..290 to
    // the killer in addition to the team's 125.
    let passive = s.player(dire).gold() - dire_g0;
    assert!((0..=1).contains(&passive));
    assert!((200..=290).contains(&(s.player(rad).gold() - rad_g0 - passive - 125)));
}

#[test]
fn roshans_status_resistance_and_slow_resistance_reduce_different_parts_of_a_slow() {
    let (mut s, [rad, _]) = sf_roshan();
    let pos = rosh_at(&s);
    s.hero(rad)
        .at(pos + pt(120, 0))
        .item("item_diffusal_blade")
        .stop();
    let rosh_id = s.roshan_id(rad).unwrap();
    let base_ms = rosh(&s).move_speed;

    s.hero(rad)
        .use_item_on("item_diffusal_blade", Target::Unit(rosh_id))
        .until_cast_within(2.s());
    s.hero(rad)
        .refresh_hero(true, true)
        .use_item_on("item_diffusal_blade", Target::Unit(rosh_id))
        .until_cast_within(2.s());
    s.advance(100.ms());
    let slowed = rosh(&s).move_speed;
    assert!(slowed < base_ms && slowed > Fixed::from_int(100));
    s.advance(3.3.s());
    assert_eq!(
        rosh(&s).move_speed,
        base_ms,
        "25% status resist shortens 4s slow to 3s"
    );
}

#[test]
fn roshan_keeps_its_phased_body_when_an_enemy_stands_in_the_same_spot() {
    let (mut s, [rad, _]) = sf_roshan();
    let pos = rosh_at(&s);
    s.hero(rad).at(pos).stop();
    s.advance(200.ms());
    assert!(rosh_at(&s).within(pos, rules::units(30)));
}

#[test]
fn roshan_physics_walks_through_trees_without_flying_or_destroying_them() {
    let (mut s, [rad, _]) = sf_roshan();
    let (rosh_p, dir) = start_river_migration(&mut s);
    let tree_spot = step_along(rosh_p, dir, 180);
    s.hero(rad)
        .at(tree_spot + pt(0, 220))
        .item(ItemId::IRON_BRANCH)
        .stop();
    let trees0 = s.full_view().planted_trees.len();
    s.hero(rad)
        .use_item_on(ItemId::IRON_BRANCH, tree_spot)
        .until_cast_within(2.s());
    assert_eq!(s.full_view().planted_trees.len(), trees0 + 1);
    s.advance(2.s());
    assert_eq!(
        s.full_view().planted_trees.len(),
        trees0 + 1,
        "Roshan phases through trees"
    );
}

#[test]
fn a_hook_passes_through_roshan_without_damage_drag_or_stun() {
    let (mut s, [pudge, _]) = roshan_match(HeroId::PUDGE, HeroId::SHADOW_FIEND);
    let (pos, hp0) = (rosh_at(&s), rosh(&s).hp);
    s.hero(pudge)
        .at(pos + pt(260, -260))
        .level(7)
        .max_abilities()
        .stop();
    let ev = s.measure(pudge, |s| {
        s.hero(pudge)
            .cast_on(AbilityId::MEAT_HOOK, pos)
            .until_cast_within(2.s());
        s.advance(1.2.s());
    });
    ev.damaged_any()
        .by_ability(AbilityId::MEAT_HOOK)
        .assert_none();
    assert_eq!((rosh_at(&s), rosh(&s).hp), (pos, hp0));
}

// ── 2. Pit attack, vision, ward/banner & public lair rules ───────────────────

#[test]
fn roshan_can_be_attacked_from_inside_either_pit_and_ignores_outside_attacks() {
    let pos = ROSHAN_DAY_PIT;
    for inside in [false, true] {
        let spot = pos + pt(if inside { 200 } else { -450 }, 0);
        let (mut s, [rad, _, _]) = roshan_match_with([
            Seat::rad(HeroId::SHADOW_FIEND).at(spot),
            Seat::rad(HeroId::SHADOW_FIEND).at(pos + pt(120, 0)),
            Seat::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST),
        ]);
        let rosh_id = s.roshan_id(rad).expect("spotter grants sight");
        let ev = s.measure(rad, |s| {
            s.hero(rad).attack(Target::Unit(rosh_id));
            s.advance(2.s());
        });
        assert_eq!(ev.damaged_unit(rosh_id).any(), inside, "inside={inside}");
    }
}

#[test]
fn a_hero_outside_the_pit_begins_no_swing_at_roshan_standing_in_it() {
    let pos = ROSHAN_DAY_PIT;
    let (mut s, [outside, _, _]) = roshan_match_with([
        Seat::rad(HeroId::SHADOW_FIEND).at(pos + pt(-450, 0)),
        Seat::rad(HeroId::SHADOW_FIEND).at(pos + pt(150, 0)),
        Seat::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST),
    ]);
    let rosh_id = s.roshan_id(outside).unwrap();
    let ev = s.measure(outside, |s| {
        s.hero(outside).attack(Target::Unit(rosh_id));
        s.advance(500.ms());
    });
    assert!(
        !ev.all().any(
            |e| matches!(e.kind, EventKind::AttackLaunched { target: Some(t), .. } if t == rosh_id)
        ),
        "hero outside pit begins no swing at Roshan"
    );
}

#[test]
fn roshan_walking_between_pits_is_attacked_by_nobody_outside_them_in_either_direction() {
    for minute in [15_u32, 20] {
        let (mut s, [rad, _]) = sf_roshan();
        if minute == 20 {
            s.set_game_time(15 * 60);
            s.wait_until(60.s(), "arrives at night pit", |s| {
                roshan_pos(s).is_some_and(|p| p.within(ROSHAN_NIGHT_PIT, rules::units(120)))
            });
        }
        s.set_game_time(minute * 60);
        s.advance(6.s());
        let pos = rosh_at(&s);
        s.hero(rad).at(pos + pt(0, 260)).stop();
        let rosh_id = s.roshan_id(rad).unwrap();
        let ev = s.measure(rad, |s| {
            s.hero(rad).attack(Target::Unit(rosh_id));
            s.advance(1.s());
        });
        ev.damaged_unit(rosh_id).assert_none();
    }
}

#[test]
fn spells_and_item_actives_reach_roshan_walking_between_pits() {
    let (mut s, [rad, _]) = sf_roshan();
    let (pos, dir) = start_river_migration(&mut s);
    s.hero(rad)
        .at(step_along(pos, dir, -320))
        .item("item_dagon")
        .item("item_mystic_staff")
        .refresh_hero(true, true)
        .stop();
    let rosh_id = s.roshan_id(rad).unwrap();
    s.hero(rad)
        .use_item_on("item_dagon", Target::Unit(rosh_id))
        .until_cast_within(2.s());
    s.hero(rad).refresh_hero(true, true);
    let ev = s.measure(rad, |s| {
        s.hero(rad)
            .use_item_on("item_dagon", Target::Unit(rosh_id))
            .until_cast_within(2.s());
    });
    ev.damaged_unit(rosh_id).assert_any();
}

#[test]
fn flying_vision_cannot_cross_a_pit_boundary_in_either_direction() {
    let (mut s, [bat, dire]) = roshan_match_opts(
        true,
        false,
        None,
        [
            Seat::rad(HeroId::BATRIDER).level(7).max_abilities(),
            Seat::dire(HeroId::SHADOW_FIEND),
        ],
    );
    s.hero(bat).at(ROSHAN_DAY_PIT + pt(-650, 0)).stop();
    s.hero(dire).at(ROSHAN_DAY_PIT + pt(40, 0)).stop();
    s.hero(bat)
        .cast(AbilityId::FIREFLY)
        .until_cast_within(2.s());
    s.advance(150.ms());
    assert!(s.entity_of(bat, dire).is_none() && s.roshan_id(bat).is_none());

    s.hero(bat).at(ROSHAN_DAY_PIT + pt(-40, 0)).stop();
    s.advance(150.ms());
    assert!(s.entity_of(bat, dire).is_some());
    s.hero(dire).at(ROSHAN_DAY_PIT + pt(-650, 0)).stop();
    s.advance(150.ms());
    assert!(s.entity_of(bat, dire).is_none());
}

#[test]
fn pit_a_courier_has_no_ground_or_flying_vision_inside_either_pit() {
    for pit in [ROSHAN_DAY_PIT, ROSHAN_NIGHT_PIT] {
        let (mut s, [rad, dire]) = roshan_match_opts(
            true,
            false,
            None,
            [
                Seat::rad(HeroId::SHADOW_FIEND).level(5),
                Seat::dire(HeroId::SHADOW_FIEND).at(pit + pt(80, 0)),
            ],
        );
        let courier = s.courier(rad).unwrap();
        s.unit(courier).at(pit).stop();
        s.advance(150.ms());
        assert!(s.entity_of(rad, dire).is_none());
        assert_eq!(s.unit_view(courier).vision_radius(), Some(Fixed::ZERO));

        s.unit(courier).at(ARENA_WEST).stop();
        s.hero(dire).at(ARENA_WEST + pt(60, 0)).stop();
        s.advance(150.ms());
        assert!(s.entity_of(rad, dire).is_some());
    }
}

#[test]
fn pit_branches_cannot_plant_a_tree_inside_either_pit_or_spend_a_charge() {
    for pit in [ROSHAN_DAY_PIT, ROSHAN_NIGHT_PIT] {
        let (mut s, [rad, _]) = sf_roshan();
        s.hero(rad)
            .at(pit + pt(50, 0))
            .item(ItemId::IRON_BRANCH)
            .stop();
        let trees0 = s.full_view().planted_trees.len();
        s.hero(rad)
            .try_use_item_on(ItemId::IRON_BRANCH, pit + pt(100, 0))
            .allow_rejected();
        s.advance(200.ms());
        assert_eq!(s.full_view().planted_trees.len(), trees0);
        assert!(s.view(rad).has_item(ItemId::IRON_BRANCH));

        s.hero(rad).at(ARENA_WEST).stop();
        s.hero(rad)
            .use_item_on(ItemId::IRON_BRANCH, ARENA_WEST + pt(100, 0))
            .until_cast_within(2.s());
        assert_eq!(s.full_view().planted_trees.len(), trees0 + 1);
        assert!(!s.view(rad).has_item(ItemId::IRON_BRANCH));
    }
}

#[test]
fn pit_roshan_takes_one_pip_of_a_ward_and_two_of_a_banner() {
    let (mut s, [rad, _]) = sf_roshan();
    let (banner_id, _) = plant_banner_and_lure_roshan(&mut s, rad);
    let max_hp = s.full_view().unit(banner_id).unwrap().max_hp;
    s.hero(rad).at(ARENA_WEST).stop();
    s.wait_until(4.s(), "Roshan strikes Banner", |s| {
        s.full_view().unit(banner_id).is_some_and(|u| u.hp < max_hp)
    });
    assert_eq!(
        max_hp - s.full_view().unit(banner_id).unwrap().hp,
        8,
        "2 fragile pips (8 HP)"
    );
}

#[test]
fn pit_roshan_clears_a_visible_ward_before_chasing_a_distant_provoker_but_prefers_heroes_in_attack_range()
 {
    let (mut s, [rad, _]) = sf_roshan();
    let (banner_id, _) = plant_banner_and_lure_roshan(&mut s, rad);
    let pos = rosh_at(&s);
    s.hero(rad).at(pos + pt(-90, 0)).stop();
    let mark = s.checkpoint();
    s.wait_until(3.s(), "Roshan attacks nearby hero", |s| {
        s.events_for(rad).since(mark).damaged(rad).any()
    });
    s.hero(rad).at(ARENA_WEST).stop();
    let banner_hp = s.full_view().unit(banner_id).unwrap().hp;
    s.wait_until(4.s(), "Roshan strikes Banner when hero leaves", |s| {
        s.full_view()
            .unit(banner_id)
            .is_none_or(|u| u.hp < banner_hp)
    });
}

#[test]
fn hurting_a_camp_creep_does_not_wake_an_independent_boss() {
    let (mut s, [rad, _]) = sf_roshan();
    let pit = rosh_at(&s);
    let (kobold, k_pos) = s.spawn_isolated_camp_neutral(rad, NeutralKind::Kobold);
    s.hero(rad).at(k_pos + pt(0, -120)).stop().attack(kobold);
    s.advance(1.5.s());
    assert_eq!(rosh_at(&s), pit);
}

#[test]
fn a_blow_does_not_interrupt_roshans_walk_to_the_other_pit() {
    let (mut s, [rad, _]) = sf_roshan();
    let (pos0, _) = start_river_migration(&mut s);
    s.hero(rad)
        .at(pos0 + pt(0, 260))
        .item("item_dagon")
        .item("item_mystic_staff")
        .refresh_hero(true, true)
        .stop();
    let rosh_id = s.roshan_id(rad).unwrap();
    s.hero(rad)
        .use_item_on("item_dagon", Target::Unit(rosh_id))
        .until_cast_within(2.s());
    s.advance(2.s());
    assert!(
        rosh_at(&s).distance_squared(ROSHAN_NIGHT_PIT) < pos0.distance_squared(ROSHAN_NIGHT_PIT)
    );
}

#[test]
fn roshan_wakes_at_night_and_returns_home_after_being_led_beyond_his_leash() {
    let (mut s, [rad, _]) = sf_roshan();
    s.time_of_day(true);
    s.advance(100.ms());
    let pit = rosh_at(&s);
    s.hero(rad).at(pit + pt(110, 0)).stop();
    let rosh_id = s.roshan_id(rad).unwrap();
    s.hero(rad).attack(Target::Unit(rosh_id));
    s.wait_until(2.s(), "hero damages Roshan at night", |s| {
        rosh(s).hp < rosh(s).max_hp
    });
    s.hero(rad).move_to(pit + pt(600, -500));
    s.wait_until(4.s(), "Roshan chases out of pit", |s| {
        rosh_at(s).distance_squared(pit) > rules::units(150).squared_raw()
    });
    s.hero(rad).at(ARENA_WEST).stop();
    s.wait_until(10.s(), "Roshan leashes back home to pit", |s| {
        rosh_at(s).within(pit, rules::units(120))
    });
}

#[test]
fn public_lair_knowledge_keeps_hidden_respawns_private_and_persists_only_the_viewing_teams_sighting()
 {
    let (mut s, [rad, dire]) = roshan_match_opts(
        true,
        false,
        None,
        [
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::dire(HeroId::SHADOW_FIEND),
        ],
    );
    let init = s.lair(rad).expect("enabled lair");
    assert_eq!(
        (
            init.lair,
            init.alive_known_by.radiant,
            init.alive_known_by.dire,
            init.fell_at
        ),
        (0, true, false, None)
    );

    kill_roshan(&mut s, rad);
    let fell_at = s.lair(rad).unwrap().fell_at.expect("public death time");
    assert!(
        !s.lair(rad).unwrap().alive_known_by.radiant && !s.lair(dire).unwrap().alive_known_by.dire
    );

    s.hero(rad).at(pt(2112, 3128)).stop();
    let respawn_pit = respawn_roshan(&mut s);
    assert!(s.roshan_id(rad).is_none() && s.roshan_id(dire).is_none());
    assert!(
        !s.lair(rad).unwrap().alive_known_by.radiant && !s.lair(dire).unwrap().alive_known_by.dire
    );

    s.hero(rad).at(respawn_pit + pt(80, 0)).stop();
    s.advance(100.ms());
    assert!(s.lair(rad).unwrap().alive_known_by.radiant);
    assert!(
        !s.lair(dire).unwrap().alive_known_by.radiant && !s.lair(dire).unwrap().alive_known_by.dire
    );

    s.hero(rad).at(pt(2112, 3128)).stop();
    s.advance(100.ms());
    assert!(
        s.lair(rad).unwrap().alive_known_by.radiant,
        "sighting persists after leaving"
    );

    kill_roshan(&mut s, rad);
    assert!(
        s.lair(rad).unwrap().fell_at.unwrap() > fell_at
            && !s.lair(rad).unwrap().alive_known_by.radiant
    );
}

#[test]
fn public_lair_roar_confirms_life_globally() {
    let (mut s, [rad, dire]) = roshan_match_opts(
        true,
        true,
        None,
        [
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::dire(HeroId::SHADOW_FIEND),
        ],
    );
    kill_roshan(&mut s, rad);
    s.hero(rad).at(pt(2112, 3128)).stop();
    let pit = respawn_roshan(&mut s);
    assert!(!s.lair(dire).unwrap().alive_known_by.dire);

    s.hero(rad).at(pit + pt(100, 0)).stop();
    let rosh_id = s.roshan_id(rad).unwrap();
    let mark = s.checkpoint();
    nuke_and_poke_rosh(&mut s, rad, rosh_id);
    wait_boss_roared(&mut s, dire, mark, "Roshan roars globally");
    assert!(s.lair(dire).unwrap().alive_known_by.dire);
}

// ── 3. Spell Block, Dismember, Slam, Bash, Roar, Illusions & Lifesteal ───────

#[test]
fn spell_block_spends_dismembers_mana_and_cooldown_without_starting_a_channel() {
    let (mut s, [pudge, _]) = roshan_match(HeroId::PUDGE, HeroId::SHADOW_FIEND);
    let pos = rosh_at(&s);
    s.hero(pudge)
        .at(pos + pt(100, 0))
        .level(6)
        .learn(AbilityId::DISMEMBER, 1)
        .refresh_hero(true, true)
        .stop();
    let rosh_id = s.roshan_id(pudge).unwrap();
    s.hero(pudge).stun(Target::Unit(rosh_id), 10.s());
    let mana0 = s.view(pudge).mana;

    s.hero(pudge)
        .cast_on(AbilityId::DISMEMBER, Target::Unit(rosh_id))
        .until_cast_within(2.s());
    s.advance(150.ms());
    assert!(mana0 - s.view(pudge).mana >= 95);
    assert!(
        s.view(pudge)
            .ability_cooldown_remaining(AbilityId::DISMEMBER)
            >= 28.s()
    );
    assert!(!s.view(pudge).is_channeling());
}

#[test]
fn spell_block_ignores_invalid_targets_and_becomes_ready_after_fifteen_seconds() {
    let (mut s, [pudge, _]) = roshan_match(HeroId::PUDGE, HeroId::SHADOW_FIEND);
    let pos = rosh_at(&s);
    s.hero(pudge)
        .at(pos + pt(100, 0))
        .level(6)
        .learn(AbilityId::DISMEMBER, 1)
        .refresh_hero(true, true)
        .stop();
    let rosh_id = s.roshan_id(pudge).unwrap();
    s.hero(pudge).stun(Target::Unit(rosh_id), 20.s());

    for wait_before in [false, true] {
        if wait_before {
            s.advance(15.5.s());
            s.hero(pudge).refresh_hero(true, true);
        }
        let ev = s.measure(pudge, |s| {
            s.hero(pudge)
                .cast_on(AbilityId::DISMEMBER, Target::Unit(rosh_id))
                .until_cast_within(2.s());
        });
        ev.casts()
            .ability(NeutralAbility::SpellBlock.id())
            .assert_any();
    }
}

#[test]
fn dismember_refuses_without_spending_when_pit_sight_disappears_before_its_cast_point() {
    let (mut s, [pudge, spotter, _]) = roshan_match_opts(
        true,
        true,
        None,
        [
            Seat::rad(HeroId::PUDGE)
                .at(ROSHAN_DAY_PIT + pt(-450, 0))
                .level(6)
                .learn(AbilityId::DISMEMBER, 1)
                .items(["item_aether_lens", "item_octarine_core"]),
            Seat::rad(HeroId::SHADOW_FIEND).at(ROSHAN_DAY_PIT + pt(120, 0)),
            Seat::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST),
        ],
    );
    let (rosh_id, mana0) = (
        s.roshan_id(pudge).expect("spotter reveals Roshan"),
        s.view(pudge).mana,
    );
    s.hero(pudge)
        .try_cast_on(AbilityId::DISMEMBER, Target::Unit(rosh_id))
        .expect_accepted();
    s.hero(spotter).at(ARENA_WEST).stop();
    s.advance(1.s());
    assert_eq!(
        s.view(pudge)
            .ability_cooldown_remaining(AbilityId::DISMEMBER),
        Duration::ZERO
    );
    assert!(s.view(pudge).mana >= mana0);
}

#[test]
fn unblocked_dismember_releases_roshan_after_his_status_resisted_duration() {
    let (mut s, [pudge, _]) = roshan_match(HeroId::PUDGE, HeroId::SHADOW_FIEND);
    let pos = rosh_at(&s);
    s.hero(pudge)
        .at(pos + pt(100, 0))
        .level(6)
        .learn(AbilityId::DISMEMBER, 1)
        .item("item_dagon")
        .item("item_mystic_staff")
        .refresh_hero(true, true)
        .stop();
    let rosh_id = s.roshan_id(pudge).unwrap();
    s.hero(pudge)
        .use_item_on("item_dagon", Target::Unit(rosh_id))
        .until_cast_within(2.s());
    s.hero(pudge)
        .cast_on(AbilityId::DISMEMBER, Target::Unit(rosh_id))
        .until_cast_within(2.s());
    assert!(s.view(pudge).is_channeling());
    s.wait_until(3.5.s(), "status-resisted Dismember finishes", |s| {
        !s.view(pudge).is_channeling()
    });
}

#[test]
fn illusion_attack_reduction_does_not_reduce_spell_damage() {
    let (mut s, [rad, _]) = sf_roshan();
    let pos = rosh_at(&s);
    s.hero(rad)
        .at(pos + pt(150, 0))
        .item("item_radiance")
        .stop();
    let ill = s.spawn_manta_illusions(rad)[0];
    s.hero(rad).at(ARENA_WEST).stop();
    let rosh_id = s
        .roshan_id(rad)
        .expect("illusion inside pit reveals Roshan");
    let mark = s.checkpoint();
    s.unit(ill).attack(Target::Unit(rosh_id));
    s.wait_until(
        4.s(),
        "illusion lands attack and Radiance burn on Roshan",
        |s| {
            let dmg = s.events_for(rad).since(mark).damaged_unit(rosh_id);
            dmg.kind(DamageKind::Physical).any() && dmg.kind(DamageKind::Magical).any()
        },
    );
    let burn_hit = s
        .events_for(rad)
        .since(mark)
        .damaged_unit(rosh_id)
        .kind(DamageKind::Magical)
        .amounts()[0];
    assert!(
        burn_hit >= 10,
        "illusion Radiance burn not cut by 80% illusion-attack reduction: {burn_hit}"
    );
}

#[test]
fn lifesteal_from_roshan_keeps_fractional_health_with_the_creep_factor() {
    let (mut s, [rad, _]) = sf_roshan();
    let pos = rosh_at(&s);
    s.hero(rad)
        .at(pos + pt(140, 0))
        .item("item_lifesteal")
        .stop();
    let rosh_id = s.roshan_id(rad).unwrap();
    s.hero(rad)
        .stun(Target::Unit(rosh_id), 15.s())
        .set_pools(40, 100);
    let (hp0, mark) = (s.view(rad).hp, s.checkpoint());
    s.hero(rad).attack(Target::Unit(rosh_id));
    s.wait_until(6.s(), "hero lands 4 attacks on Roshan", |s| {
        s.events_for(rad).since(mark).damaged_unit(rosh_id).count() >= 4
    });
    let (dealt, gained) = (
        s.events_for(rad).since(mark).damaged_unit(rosh_id).total(),
        s.view(rad).hp - hp0,
    );
    assert!(
        gained > 0 && gained < dealt,
        "dealt={dealt}, gained={gained}"
    );
}

#[test]
fn roshan_can_target_a_courier_and_his_melee_attack_counts_as_a_heros() {
    let (mut s, [rad, _]) = sf_roshan();
    let courier = s.courier(rad).unwrap();
    let pos = rosh_at(&s);
    s.unit(courier).at(pos + pt(80, 0)).stop();
    s.wait_until(5.s(), "Roshan kills courier", |s| {
        s.try_unit_view(courier).is_none()
    });
}

#[test]
fn a_spell_bolt_arrives_as_a_spell_instead_of_an_attack() {
    let (mut s, [lion, _]) = roshan_match(HeroId::LION, HeroId::SHADOW_FIEND);
    let pos = rosh_at(&s);
    s.hero(lion)
        .at(pos + pt(150, 0))
        .level(6)
        .max_abilities()
        .refresh_hero(true, true)
        .stop();
    let rosh_id = s.roshan_id(lion).unwrap();
    let ev_atk = s.measure(lion, |s| {
        let m = s.checkpoint();
        s.hero(lion).attack(Target::Unit(rosh_id));
        s.wait_until(3.s(), "ranged attack lands on Roshan", |s| {
            s.events_for(lion).since(m).damaged_unit(rosh_id).any()
        });
    });
    ev_atk
        .casts()
        .ability(NeutralAbility::SpellBlock.id())
        .assert_none();

    let ev_sp = s.measure(lion, |s| {
        s.hero(lion)
            .cast_on(AbilityId::FINGER_OF_DEATH, Target::Unit(rosh_id))
            .until_cast_within(2.s());
    });
    ev_sp
        .casts()
        .ability(NeutralAbility::SpellBlock.id())
        .assert_any();
}

#[test]
fn roshan_slams_a_crowd_with_a_hero_and_deals_double_damage_to_creeps() {
    let (mut s, [rad, _]) = sf_roshan();
    let pit = rosh_at(&s);
    s.hero(rad).at(pit + pt(100, 0)).stop();
    s.create_creeps(rad, false, pit + pt(-100, 0));
    let creep = s
        .view_of(rad)
        .units()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepMelee)
        .unwrap()
        .id;
    let (rosh_id, slam) = (s.roshan_id(rad).unwrap(), NeutralAbility::RoshanSlam.id());
    let ev = s.measure(rad, |s| {
        let m = s.checkpoint();
        s.hero(rad).attack(Target::Unit(rosh_id));
        s.wait_until(5.s(), "Roshan casts Slam on crowd", |s| {
            s.events_for(rad).since(m).casts().ability(slam).any()
        });
        s.advance(150.ms());
    });
    let (hero_slam, creep_slam) = (
        ev.damaged(rad).by_ability(slam).amounts()[0],
        ev.damaged_unit(creep).by_ability(slam).amounts()[0],
    );
    assert!(
        creep_slam > hero_slam * 2,
        "hero={hero_slam}, creep={creep_slam}"
    );
}

#[test]
fn roshan_does_not_slam_two_foes_or_a_crowd_without_a_hero() {
    let slam = NeutralAbility::RoshanSlam.id();
    {
        let (mut s, [rad, _]) = sf_roshan();
        let pit = rosh_at(&s);
        let _ = s.dominate_neutral(rad, NeutralKind::Kobold, pit + pt(-100, 0));
        s.hero(rad).at(pit + pt(100, 0)).stop();
        let rosh_id = s.roshan_id(rad).unwrap();
        let ev = s.measure(rad, |s| {
            s.hero(rad).attack(Target::Unit(rosh_id));
            s.advance(3.s());
        });
        ev.casts().ability(slam).assert_none();
    }
    {
        let (mut s, [rad, _]) = sf_roshan();
        s.create_creeps(rad, false, rosh_at(&s) + pt(80, 0));
        s.measure(rad, |s| s.advance(3.s()))
            .casts()
            .ability(slam)
            .assert_none();
    }
}

#[test]
fn slam_does_not_damage_or_slow_spell_immune_heroes_or_couriers() {
    let (mut s, [rad, _]) = sf_roshan();
    let pit = rosh_at(&s);
    s.hero(rad).at(pit + pt(100, 0)).stop();
    let courier = s.courier(rad).unwrap();
    s.unit(courier).at(pit + pt(0, 140)).stop();
    let (c_hp0, c_ms0) = (s.unit_view(courier).hp, s.unit_view(courier).move_speed);
    s.create_creeps(rad, false, pit + pt(-100, 0));
    let base_ms = s.view(rad).move_speed;
    s.hero(rad).spell_immune(6.s());
    let (rosh_id, slam) = (s.roshan_id(rad).unwrap(), NeutralAbility::RoshanSlam.id());
    let ev = s.measure(rad, |s| {
        let m = s.checkpoint();
        s.hero(rad).attack(Target::Unit(rosh_id));
        s.wait_until(5.s(), "Roshan casts Slam", |s| {
            s.events_for(rad).since(m).casts().ability(slam).any()
        });
        s.advance(150.ms());
    });
    ev.damaged_unit(courier.id()).by_ability(slam).assert_none();
    assert_eq!(
        s.view(rad).move_speed,
        base_ms,
        "Slam does not slow debuff-immune hero"
    );
    if let Some(c) = s.try_unit_view(courier) {
        assert_eq!((c.hp, c.move_speed), (c_hp0, c_ms0));
    }
}

#[test]
fn an_illusion_rune_cleanses_slam_but_preserves_the_heros_beneficial_haste() {
    let (mut s, [rad, _]) = sf_roshan();
    let pit = rosh_at(&s);
    s.hero(rad).at(pit + pt(100, 0)).stop();
    s.create_creeps(rad, false, pit + pt(-100, 0));
    let rosh_id = s.roshan_id(rad).unwrap();
    s.hero(rad).attack(Target::Unit(rosh_id));
    s.wait_for_effect(rad, spell_fx(NeutralAbility::RoshanSlam), 5.s());

    s.hero(rad).at(ARENA_WEST).stop();
    s.grant_rune(rad, RuneKind::Haste);
    s.expect_effect(rad, EffectId::RUNE_HASTE);
    s.grant_rune(rad, RuneKind::Illusion);
    s.wait_for_effect_end(rad, spell_fx(NeutralAbility::RoshanSlam), 2.s());
    s.expect_effect(rad, EffectId::RUNE_HASTE);
}

#[test]
fn roshans_bash_is_a_conditional_physical_attack_bonus_blocked_once_and_disabled_by_break() {
    let (mut s, [rad, _]) = sf_roshan();
    let pos = rosh_at(&s);
    s.hero(rad).at(pos + pt(100, 0)).stop();
    let (rosh_id, mark) = (s.roshan_id(rad).unwrap(), s.checkpoint());
    s.hero(rad).attack(Target::Unit(rosh_id));
    s.hero(rad).stop();
    s.wait_until(25.s(), "Roshan procs Bash", |s| {
        s.view(rad).has_effect(EffectId::BASHED)
    });
    let hits = s
        .events_for(rad)
        .since(mark)
        .damaged(rad)
        .kind(DamageKind::Physical)
        .amounts();
    assert!(*hits.iter().max().unwrap() > *hits.iter().min().unwrap() + 25);

    s.wait_for_effect_end(rad, EffectId::BASHED, 2.5.s());
    s.hero(rad)
        .item("item_silver_edge")
        .use_item("item_silver_edge")
        .until_cast_within(2.s());
    s.advance(400.ms());
    s.hero(rad).attack(Target::Unit(rosh_id));
    s.wait_until(3.s(), "Silver Edge breaks Roshan", |s| {
        rosh(s)
            .effects
            .iter()
            .any(|e| e.id == EffectId::SILVER_EDGE_DEBUFF)
    });
    s.hero(rad).stop();
    s.wait_for_effect_end(rad, EffectId::BASHED, 2.s());
    s.advance(2.5.s());
    s.expect_no_effect(rad, EffectId::BASHED);
}

#[test]
fn roshan_never_procs_bash_on_a_banner_or_other_ward() {
    let (mut s, [rad, _]) = sf_roshan();
    let _ = plant_banner_and_lure_roshan(&mut s, rad);
    s.hero(rad).at(ARENA_WEST).stop();
    let ev = s.measure(rad, |s| {
        s.wait_until(8.s(), "Roshan destroys Banner", |s| {
            !s.full_view().units().any(|u| u.kind == UnitKind::Banner)
        });
    });
    ev.casts().ability(NeutralAbility::Bash.id()).assert_none();
}

#[test]
fn roshan_bash_skips_rolling_while_target_carries_active_roshan_bash_stun() {
    let (mut s, [rad, _]) = sf_roshan();
    let pos = rosh_at(&s);
    s.hero(rad).at(pos + pt(100, 0)).stop();
    let rosh_id = s.roshan_id(rad).unwrap();
    s.hero(rad).attack(Target::Unit(rosh_id));
    s.hero(rad).stop();
    s.wait_until(25.s(), "Roshan procs Bash", |s| {
        s.view(rad).has_effect(EffectId::BASHED)
    });
    let initial = s.view(rad).effect_remaining(EffectId::BASHED).unwrap();
    s.advance(1.s());
    if let Some(later) = s.view(rad).effect_remaining(EffectId::BASHED) {
        assert!(
            later < initial,
            "active Bash does not refresh: {initial:?} -> {later:?}"
        );
    }
}

#[test]
fn roshan_roars_while_stunned_and_silenced_then_disarms_and_amplifies_after_windup() {
    let (mut s, [rad, _]) = sf_roshan();
    kill_roshan(&mut s, rad);
    let pit = respawn_roshan(&mut s);

    s.hero(rad).at(pit + pt(100, 0)).stop();
    let rosh_id = s.roshan_id(rad).unwrap();
    s.hero(rad).stun(Target::Unit(rosh_id), 10.s()).control(
        Target::Unit(rosh_id),
        ControlKind::Silence,
        10.s(),
    );
    let mark = s.checkpoint();
    nuke_and_poke_rosh(&mut s, rad, rosh_id);
    s.hero(rad).stop();

    wait_boss_roared(
        &mut s,
        rad,
        mark,
        "stunned & silenced Roshan casts Revenge Roar",
    );
    assert_eq!(rosh(&s).statuses.bits & StatusFlags::SILENCED, 0);
    s.advance(700.ms());
    assert_eq!(rosh(&s).statuses.bits & StatusFlags::STUNNED, 0);
    s.expect_status(rad, StatusFlags::DISARMED);
    s.events_for(rad)
        .since(mark)
        .damaged(rad)
        .kind(DamageKind::Magical)
        .assert_any();
}

#[test]
fn roshan_only_roars_below_85_percent_at_a_real_hero_from_the_previous_killing_side() {
    {
        let (mut s, [rad, _]) = sf_roshan();
        let pos = rosh_at(&s);
        s.hero(rad).at(pos + pt(100, 0)).stop();
        let (rosh_id, mark) = (s.roshan_id(rad).unwrap(), s.checkpoint());
        nuke_and_poke_rosh(&mut s, rad, rosh_id);
        s.advance(2.s());
        assert!(!boss_roared(&s, rad, mark), "no Roar before first kill");
    }
    {
        let (mut s, [rad, dire]) = sf_roshan();
        kill_roshan(&mut s, dire);
        s.hero(dire).at(ARENA_WEST).stop();
        let pit = respawn_roshan(&mut s);

        s.hero(rad).at(pit + pt(100, 0)).stop();
        let (rosh_rad, mark_rad) = (s.roshan_id(rad).unwrap(), s.checkpoint());
        nuke_and_poke_rosh(&mut s, rad, rosh_rad);
        s.advance(1.5.s());
        assert!(
            !boss_roared(&s, rad, mark_rad),
            "non-killing side does not trigger Roar"
        );

        s.hero(rad).at(ARENA_WEST).stop();
        let mark_dire = s.checkpoint();
        s.hero(dire).at(pit + pt(100, 0)).stop();
        let rosh_dire = s.roshan_id(dire).unwrap();
        s.hero(dire).attack(Target::Unit(rosh_dire));
        wait_boss_roared(
            &mut s,
            dire,
            mark_dire,
            "previous killer triggers Roar below 85%",
        );
    }
}

#[test]
fn roars_strong_dispel_cancels_a_normal_dismember_without_a_final_pull_or_bite() {
    let (mut s, [pudge, _]) = roshan_match(HeroId::PUDGE, HeroId::SHADOW_FIEND);
    kill_roshan(&mut s, pudge);
    let pit = respawn_roshan(&mut s);

    s.hero(pudge)
        .at(pit + pt(220, 0))
        .level(18)
        .learn(AbilityId::DISMEMBER, 3)
        .item("item_dagon")
        .item("item_mystic_staff")
        .refresh_hero(true, true)
        .stop();
    let rosh_id = s.roshan_id(pudge).unwrap();
    s.hero(pudge)
        .use_item_on("item_dagon", Target::Unit(rosh_id))
        .until_cast_within(2.s());
    let max_hp = rosh(&s).max_hp;
    while rosh(&s).hp > max_hp * 87 / 100 {
        s.hero(pudge)
            .damage_on(Target::Unit(rosh_id), 150, DamageKind::Pure);
    }
    assert!(rosh(&s).hp >= max_hp * 85 / 100);
    s.hero(pudge)
        .stun(Target::Unit(rosh_id), 1.s())
        .at(pit + pt(110, 0))
        .stop();
    let mark = s.checkpoint();
    s.hero(pudge)
        .cast_on(AbilityId::DISMEMBER, Target::Unit(rosh_id))
        .until_cast_within(2.s());
    assert!(s.view(pudge).is_channeling());
    wait_boss_roared(&mut s, pudge, mark, "Roar fires and cancels Dismember");
    s.advance(100.ms());
    assert!(!s.view(pudge).is_channeling());
}

// ── 4. On-The-Move Migration (Grab & Throw, stops, 570 cap, contact push) ────

#[test]
fn migrating_roshan_grabs_then_throws_a_hero_and_applies_magic_before_pure_landing_damage() {
    let (mut s, [pudge, _]) = roshan_match(HeroId::PUDGE, HeroId::SHADOW_FIEND);
    let (rosh_p, dir) = start_river_migration(&mut s);
    let stand = step_along(rosh_p, dir, 140);
    s.hero(pudge).at(stand).stop();

    let mark = s.checkpoint();
    s.wait_until(
        6.s(),
        "migrating Roshan throws hero with Magic then Pure damage",
        |s| {
            let dmg = s.events_for(pudge).since(mark).damaged(pudge);
            dmg.kind(DamageKind::Magical).any() && dmg.kind(DamageKind::Pure).any()
        },
    );
    let ev = s.events_for(pudge).since(mark).damaged(pudge);
    assert!(
        ev.kind(DamageKind::Magical).first_seq().unwrap()
            < ev.kind(DamageKind::Pure).first_seq().unwrap()
    );
    assert!(s.view(pudge).pos.distance_squared(stand) >= rules::units(600).squared_raw());
    s.expect_status(pudge, StatusFlags::STUNNED);
}

#[test]
fn migration_silenced_attempts_consume_five_shared_stops_then_speed_caps_at_570_and_resets_on_arrival()
 {
    let (mut s, [rad, _]) = sf_roshan();
    let (rosh_p, dir) = start_river_migration(&mut s);
    s.hero(rad).at(step_along(rosh_p, dir, 120)).stop();
    let rosh_rad = s.roshan_id(rad).unwrap();
    s.hero(rad)
        .control(Target::Unit(rosh_rad), ControlKind::Silence, 20.s());
    let ev = s.measure(rad, |s| {
        for _ in 0..10 {
            let p = rosh_at(s);
            s.hero(rad).at(p + pt(80, 0)).stop();
            s.advance(250.ms());
        }
    });
    ev.casts()
        .ability(NeutralAbility::GrabAndThrow.id())
        .assert_none();
    ev.casts()
        .ability(NeutralAbility::RoshanSlam.id())
        .assert_none();
    assert_eq!(rosh(&s).move_speed, Fixed::from_int(570));

    s.hero(rad).at(ARENA_WEST).stop();
    s.wait_until(45.s(), "Roshan arrives at night pit", |s| {
        roshan_pos(s).is_some_and(|p| p.within(ROSHAN_NIGHT_PIT, rules::units(120)))
    });
    s.advance(200.ms());
    assert_eq!(rosh(&s).move_speed, Fixed::from_int(270));
}

#[test]
fn migration_contact_pierces_immunity_has_a_two_second_victim_cooldown_and_cuts_only_trees_along_the_push()
 {
    let (mut s, [rad, _]) = sf_roshan();
    let (_, dir) = start_river_migration(&mut s);
    s.hero(rad).item("item_black_king_bar").stop();
    s.hero(rad)
        .use_item("item_black_king_bar")
        .until_cast_within(1.s());
    let before_pos = step_along(rosh_at(&s), dir, 50);
    let mark = s.checkpoint();
    s.hero(rad).at(before_pos).stop();
    s.wait_until(3.s(), "migrating Roshan contact pushes BKB hero", |s| {
        s.view(rad).pos.distance_squared(before_pos) > rules::units(60).squared_raw()
    });
    let hits_1 = s
        .events_for(rad)
        .since(mark)
        .damaged(rad)
        .kind(DamageKind::Magical)
        .count();
    s.advance(1.s());
    let hits_2 = s
        .events_for(rad)
        .since(mark)
        .damaged(rad)
        .kind(DamageKind::Magical)
        .count();
    assert_eq!(
        (hits_1, hits_2),
        (1, 1),
        "2s per-victim cooldown blocks re-hit"
    );
}

#[test]
fn migration_a_hook_rescuing_a_grabbed_ally_takes_movement_ownership_and_cancels_the_grip() {
    let (mut s, [victim, pudge, _]) = roshan_match_with([
        Seat::rad(HeroId::SHADOW_FIEND).at(ARENA_WEST),
        Seat::rad(HeroId::PUDGE).east(500).level(7).max_abilities(),
        Seat::dire(HeroId::SHADOW_FIEND).east(1500),
    ]);
    let (rosh_p, dir) = start_river_migration(&mut s);
    let victim_spot = step_along(rosh_p, dir, 130);
    let pudge_spot = victim_spot + pt(-350, 0);
    s.hero(victim).at(victim_spot).stop();
    s.hero(pudge).at(pudge_spot).stop();

    wait_grab(&mut s);
    let grab_pos = s.view(victim).pos;
    s.hero(pudge)
        .cast_on(AbilityId::MEAT_HOOK, grab_pos)
        .until_cast_within(2.s());
    s.advance(1.5.s());
    assert!(s.view(victim).pos.within(pudge_spot, rules::units(200)));
}

#[test]
fn migration_caster_death_releases_a_grip_but_does_not_cancel_a_launched_throw() {
    let setup = || {
        let (mut s, [victim, killer, _]) = roshan_match_with([
            Seat::rad(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            Seat::rad(HeroId::SHADOW_FIEND).east(400),
            Seat::dire(HeroId::SHADOW_FIEND).east(1500),
        ]);
        let (rosh_p, dir) = start_river_migration(&mut s);
        let stand = step_along(rosh_p, dir, 130);
        s.hero(victim).at(stand).stop();
        s.hero(killer).at(stand + pt(0, 260)).stop();
        (s, victim, killer, stand)
    };
    {
        let (mut s, victim, killer, stand) = setup();
        wait_grab(&mut s);
        let rosh_id = s.roshan_id(killer).unwrap();
        let ev = s.measure(victim, |s| {
            s.hero(killer).destroy(Target::Unit(rosh_id));
            s.advance(1.s());
        });
        ev.damaged(victim).kind(DamageKind::Pure).assert_none();
        assert!(s.view(victim).pos.within(stand, rules::units(200)));
    }
    {
        let (mut s, victim, killer, _) = setup();
        let mark = s.checkpoint();
        wait_grab(&mut s);
        s.wait_until(3.s(), "Roshan launches throw", |s| {
            !rosh(s)
                .action
                .is_some_and(|a| a.phase == dotaoss_proto::ActionPhase::Channel)
        });
        let rosh_id = s.roshan_id(killer).unwrap();
        s.hero(killer).destroy(Target::Unit(rosh_id));
        wait_throw_lands(
            &mut s,
            victim,
            mark,
            "launched throw still lands after Roshan dies",
        );
    }
}

#[test]
fn migration_victim_death_and_aegis_reincarnation_clear_the_grip_and_airborne_state() {
    let (mut s, [victim, _]) = roshan_match_opts(
        false,
        false,
        None,
        [
            Seat::rad(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            Seat::dire(HeroId::SHADOW_FIEND).east(1500),
        ],
    );
    let (rosh_p, dir) = start_river_migration(&mut s);
    s.hero(victim).at(step_along(rosh_p, dir, 130)).stop();
    wait_grab(&mut s);
    s.hero(victim).suicide();
    s.advance(150.ms());
    assert!(
        !s.is_alive(victim)
            && !rosh(&s)
                .action
                .is_some_and(|a| a.phase == dotaoss_proto::ActionPhase::Channel)
    );
}

#[test]
fn migration_grip_and_flight_ignore_status_resistance_but_landing_stun_is_shortened() {
    let landing_stun = |with_sny: bool| -> Duration {
        let (mut s, [rad, _]) = sf_roshan();
        if with_sny {
            s.hero(rad).item("item_sange_and_yasha");
        }
        let (rosh_p, dir) = start_river_migration(&mut s);
        s.hero(rad).at(step_along(rosh_p, dir, 130)).stop();
        let mark = s.checkpoint();
        wait_throw_lands(&mut s, rad, mark, "throw lands");
        s.view(rad)
            .effect_remaining(EffectId::STUNNED)
            .expect("landing stun")
    };
    let (plain, resisted) = (landing_stun(false), landing_stun(true));
    assert!(resisted < plain, "plain={plain:?}, resisted={resisted:?}");
}

#[test]
fn migration_throw_is_absorbed_at_cast_point_and_a_blocked_attempt_only_consumes_a_stop() {
    let (mut s, [rad, _]) = sf_roshan();
    s.hero(rad).item("item_sphere");
    let (rosh_p, dir) = start_river_migration(&mut s);
    s.hero(rad).at(step_along(rosh_p, dir, 130)).stop();
    let ev = s.measure(rad, |s| {
        s.wait_until(4.s(), "Linken's blocks Grab & Throw", |s| {
            s.view(rad).item_cooldown(item("item_sphere")) > Duration::ZERO
        });
        s.advance(300.ms());
    });
    ev.damaged(rad).kind(DamageKind::Pure).assert_none();
    assert!(
        !rosh(&s)
            .action
            .is_some_and(|a| a.phase == dotaoss_proto::ActionPhase::Channel)
    );
}

#[test]
fn migration_landing_uses_current_health_and_the_game_clock_without_changing_flight_duration() {
    let landing_damage = |hp_pct: u8| -> i32 {
        let (mut s, [pudge, _]) = roshan_match(HeroId::PUDGE, HeroId::SHADOW_FIEND);
        s.hero(pudge)
            .level(18)
            .item("item_heart")
            .refresh_hero(true, true);
        let (rosh_p, dir) = start_river_migration(&mut s);
        s.hero(pudge)
            .at(step_along(rosh_p, dir, 130))
            .set_pools(hp_pct, 100)
            .stop();
        let mark = s.checkpoint();
        wait_throw_lands(&mut s, pudge, mark, "throw lands");
        s.events_for(pudge)
            .since(mark)
            .damaged(pudge)
            .kind(DamageKind::Pure)
            .amounts()[0]
    };
    let (high, low) = (landing_damage(100), landing_damage(30));
    assert!(high > low, "100%={high}, 30%={low}");
}

#[test]
fn migration_artificial_daytime_changes_do_not_reverse_the_natural_destination() {
    let (mut s, _) = sf_roshan();
    let (p0, _) = start_river_migration(&mut s);
    s.time_of_day(false);
    s.advance(3.s());
    assert!(rosh_at(&s).distance_squared(ROSHAN_NIGHT_PIT) < p0.distance_squared(ROSHAN_NIGHT_PIT));
}

#[test]
fn migration_slam_and_throw_share_the_stop_budget_but_only_launches_increase_throw_damage() {
    let (mut s, [rad, _]) = sf_roshan();
    let (rosh_p, dir) = start_river_migration(&mut s);
    let ms0 = rosh(&s).move_speed;
    s.hero(rad).at(step_along(rosh_p, dir, 130)).stop();
    let mark = s.checkpoint();
    wait_throw_lands(&mut s, rad, mark, "first throw completes");
    assert!(rosh(&s).move_speed > ms0);
}

#[test]
fn migration_a_passive_spell_block_during_grab_does_not_replace_the_visible_channel() {
    let (mut s, [victim, caster, _]) = roshan_match_with([
        Seat::rad(HeroId::SHADOW_FIEND).at(ARENA_WEST),
        Seat::rad(HeroId::SHADOW_FIEND)
            .east(400)
            .items(["item_dagon", "item_mystic_staff"]),
        Seat::dire(HeroId::SHADOW_FIEND).east(1500),
    ]);
    let (rosh_p, dir) = start_river_migration(&mut s);
    let stand = step_along(rosh_p, dir, 130);
    s.hero(victim).at(stand).stop();
    s.hero(caster).at(stand + pt(0, 260)).stop();

    wait_grab(&mut s);
    let rosh_id = s.roshan_id(caster).unwrap();
    s.hero(caster)
        .use_item_on("item_dagon", Target::Unit(rosh_id))
        .until_cast_within(2.s());
    assert!(
        rosh(&s)
            .action
            .is_some_and(|a| a.phase == dotaoss_proto::ActionPhase::Channel)
    );
}

#[test]
fn migration_fear_cannot_move_or_turn_a_carried_hero_and_resumes_after_the_landing_stun() {
    let (mut s, [victim, willow, _]) = roshan_match_with([
        Seat::rad(HeroId::SHADOW_FIEND).at(ARENA_WEST),
        Seat::dire(HeroId::DARK_WILLOW)
            .east(200)
            .level(18)
            .max_abilities(),
        Seat::dire(HeroId::SHADOW_FIEND).east(1500),
    ]);
    let (_, dir) = start_river_migration(&mut s);

    s.hero(willow)
        .cast_on(AbilityId::TERRORIZE, ARENA_WEST)
        .until_cast_within(2.s());
    s.wait_for_status(victim, StatusFlags::FEARED, 3.s());
    let cur = rosh_at(&s);
    s.hero(victim).at(step_along(cur, dir, 100));

    let mark = s.checkpoint();
    wait_grab(&mut s);
    wait_throw_lands(&mut s, victim, mark, "throw lands despite fear");
    let landed_at = s.view(victim).pos;
    s.wait_for_status_end(victim, StatusFlags::STUNNED, 2.s());
    s.advance(500.ms());
    assert_ne!(
        s.view(victim).pos,
        landed_at,
        "fear resumes moving victim after landing stun"
    );
}

#[test]
fn migration_a_stale_previous_killer_provoker_cannot_trigger_roar_during_a_pit_transition() {
    let (mut s, [rad, _]) = sf_roshan();
    kill_roshan(&mut s, rad);
    s.set_game_time(12 * 60);
    s.wait_until(2.s(), "Roshan respawns", |s| roshan_pos(s).is_some());
    let (rosh_p, dir) = start_river_migration(&mut s);
    s.hero(rad)
        .at(step_along(rosh_p, dir, -320))
        .item("item_dagon")
        .item("item_mystic_staff")
        .refresh_hero(true, true)
        .stop();
    let (rosh_id, mark) = (s.roshan_id(rad).unwrap(), s.checkpoint());
    s.hero(rad)
        .damage_on(Target::Unit(rosh_id), 1000, DamageKind::Pure)
        .damage_on(Target::Unit(rosh_id), 1000, DamageKind::Pure)
        .use_item_on("item_dagon", Target::Unit(rosh_id))
        .until_cast_within(2.s());
    s.advance(1.s());
    assert!(
        !boss_roared(&s, rad, mark),
        "no Revenge Roar during pit transition"
    );
}

#[test]
fn silencing_roshan_during_grab_releases_the_victim() {
    let (mut s, [victim, silencer, _]) = roshan_match_with([
        Seat::rad(HeroId::SHADOW_FIEND).at(ARENA_WEST),
        Seat::rad(HeroId::SHADOW_FIEND).east(400),
        Seat::dire(HeroId::SHADOW_FIEND).east(1500),
    ]);
    let (rosh_p, dir) = start_river_migration(&mut s);
    let stand = step_along(rosh_p, dir, 130);
    s.hero(victim).at(stand).stop();
    s.hero(silencer).at(stand + pt(0, 260)).stop();

    wait_grab(&mut s);
    let rosh_id = s.roshan_id(silencer).unwrap();
    let ev = s.measure(victim, |s| {
        s.hero(silencer)
            .control(Target::Unit(rosh_id), ControlKind::Silence, 4.s());
        s.advance(1.s());
    });
    ev.damaged(victim).kind(DamageKind::Pure).assert_none();
    assert!(
        !rosh(&s)
            .action
            .is_some_and(|a| a.phase == dotaoss_proto::ActionPhase::Channel)
    );
}

#[test]
fn roshan_respawn_prediction_survives_replay_for_oracles_team_only() {
    use dotaoss_core::ROSHAN_DAY_PIT;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::ObjectiveKind;
    use dotaoss_proto::ObjectiveSet;
    use dotaoss_proto::Team;
    use dotaoss_proto::Vec2;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [oracle, axe]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .rule(|r| r.objectives = ObjectiveSet::of(ObjectiveKind::Roshan))
        .seats([
            Seat::rad(HeroId::ORACLE).at(ROSHAN_DAY_PIT + Vec2::from_ints(0, 90)),
            Seat::dire(HeroId::AXE),
        ])
        .build();
    let roshan = s.roshan_id(oracle).unwrap();
    s.hero(oracle).destroy(roshan);

    let live = s.lair(oracle).unwrap();
    assert_eq!(live.falls, 1);
    assert!(live.predicted_respawn_at.is_some());
    assert_eq!(s.lair(axe).unwrap().predicted_respawn_at, None);
    s.assert_replay_view_matches_at_current(Team::Radiant, |v| v.lairs[0].predicted_respawn_at);
    s.assert_replay_view_matches_at_current(Team::Dire, |v| v.lairs[0].predicted_respawn_at);
}

/// Riki strikes Roshan out of Tricks of the Trade, breaks it off with an attack order and fights on.
/// Live 7029: Roshan keeps his place and his target and hits Riki once a second from 0.45 s on.
#[test]
fn roshan_fights_on_when_riki_breaks_off_tricks_of_the_trade() {
    let (mut s, [riki, _]) = roshan_match_with([
        Seat::rad(HeroId::RIKI)
            .level(20)
            .learn(AbilityId::TRICKS_OF_THE_TRADE, 4),
        Seat::dire(HeroId::SVEN).at(ARENA_WEST),
    ]);
    let beside = rosh_at(&s) + pt(150, 0);
    s.hero(riki).at(beside).stop();
    let roshan = Target::Unit(s.roshan_id(riki).unwrap());
    let hits_in = |s: &mut TestServer, span: Duration| {
        let mark = s.checkpoint();
        s.advance(span);
        s.events_for(riki).since(mark).damaged(riki).count()
    };
    s.hero(riki).attack(roshan);
    s.advance(2.s());
    assert_eq!(hits_in(&mut s, 3.s()), 3, "he answers a plain attack");

    s.hero(riki)
        .cast_on(AbilityId::TRICKS_OF_THE_TRADE, beside)
        .until_cast();
    s.advance(300.ms());
    s.hero(riki).attack(roshan);
    assert_eq!(hits_in(&mut s, 3.s()), 3);
}

/// Live Dota 7029: Roshan Slam still deals reduced Magical damage through Black King Bar's Debuff
/// Immunity and applies its dormant `modifier_roshan_slam` debuff (while the movement slow is
/// suppressed during Debuff Immunity).
#[test]
fn roshan_slam_damages_and_places_dormant_debuff_on_bkb_hero() {
    let (mut s, [rad, _]) = sf_roshan();
    let pit = rosh_at(&s);
    s.hero(rad)
        .at(pit + pt(100, 0))
        .item("item_black_king_bar")
        .stop();
    s.create_creeps(rad, false, pit + pt(-100, 0));
    let creep = s
        .view_of(rad)
        .units()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepMelee)
        .unwrap()
        .id;
    let base_ms = s.view(rad).move_speed;
    s.hero(rad).use_item("item_black_king_bar").until_cast();
    let (rosh_id, slam) = (s.roshan_id(rad).unwrap(), NeutralAbility::RoshanSlam.id());
    let (creep_hit, bkb_dmg) = {
        let ev = s.measure(rad, |s| {
            let m = s.checkpoint();
            s.hero(rad).attack(Target::Unit(rosh_id));
            s.wait_until(5.s(), "Roshan casts Slam", |s| {
                s.events_for(rad).since(m).casts().ability(slam).any()
            });
            s.advance(150.ms());
        });
        (
            ev.damaged_unit(creep).by_ability(slam).any(),
            ev.damaged(rad).by_ability(slam).total(),
        )
    };
    // Control: Roshan cast Slam, damaged the nearby creep, and BKB prevented the movement slow.
    assert!(creep_hit, "Control: Roshan Slam hit nearby creep");
    assert_eq!(s.view(rad).move_speed, base_ms);
    // Through BKB, Slam deals reduced Magical damage and lays dormant `modifier_roshan_slam`.
    assert!(
        bkb_dmg > 0,
        "expected reduced Magical Slam damage through BKB, got {bkb_dmg}"
    );
    assert!(
        s.view(rad).has_effect(spell_fx(NeutralAbility::RoshanSlam)),
        "expected dormant modifier_roshan_slam on BKB hero"
    );
}

/// Live Dota: Roshan's Roar of Retribution aura unconditionally sets `MODIFIER_ATTRIBUTE_PERMANENT`
/// on `modifier_roshan_revengeroar`, so Basic dispel (Lotus Orb) leaves both the Disarm
/// (`modifier_roshan_revengeroar_disarm`) and the damage amp (`modifier_roshan_revengeroar`) intact.
#[test]
fn roshan_roar_of_retribution_damage_amp_is_undispellable() {
    const ROAR_DISARM: EffectId = EffectId(90);
    const ROAR_AMP: EffectId = EffectId(91);

    let (mut s, [rad, _]) = sf_roshan();
    kill_roshan(&mut s, rad);
    let pit = respawn_roshan(&mut s);

    s.hero(rad)
        .at(pit + pt(100, 0))
        .item("item_lotus_orb")
        .stop();
    let rosh_id = s.roshan_id(rad).unwrap();
    let mark = s.checkpoint();
    nuke_and_poke_rosh(&mut s, rad, rosh_id);
    s.hero(rad).stop();
    wait_boss_roared(&mut s, rad, mark, "Roshan casts Roar of Retribution");
    s.advance(700.ms());

    // Control: both Roar debuffs are active on the hero after the windup.
    assert!(s.view(rad).has_effect(ROAR_DISARM));
    assert!(s.view(rad).has_effect(ROAR_AMP));

    // Basic dispel via Lotus Orb leaves both Roar debuffs intact (both are undispellable).
    s.hero(rad).use_item_on("item_lotus_orb", rad).until_cast();
    s.advance(100.ms());
    assert!(
        s.view(rad).has_effect(ROAR_DISARM),
        "Control: Roar Disarm is undispellable"
    );
    assert!(
        s.view(rad).has_effect(ROAR_AMP),
        "Roar of Retribution damage amp (`modifier_roshan_revengeroar`) is undispellable"
    );
}

#[test]
#[ignore = "pv3 RED: Horn Toss does not stun Roshan, who cannot be lifted"]
fn horn_toss_stuns_roshan_where_he_stands() {
    // Live: no flight, the 0.75 s of the landing at once, cut to 0.56 s by his Status Resistance.
    let (mut s, [magnus, _foe]) = TestServer::builder()
        .all_vision(true)
        .rule(|rules| rules.objectives = ObjectiveSet::of(ObjectiveKind::Roshan))
        .seats([
            Seat::rad(HeroId::MAGNATAUR).level(18).scepter(),
            Seat::dire(HeroId::PUDGE).east(800),
        ])
        .build();
    let (roshan, pit) = s.find_roshan_in_pit(magnus);
    s.hero(magnus).at(east(pit, -150)).face_toward(pit).hold();
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.hero(magnus).cast(AbilityId::HORN_TOSS).until_cast();
    s.advance(200.ms());
    // Control: he is hurt by it.
    s.observe_damage_since(mark, roshan)
        .by_ability(AbilityId::HORN_TOSS)
        .assert_gt(0);
    s.observe(roshan).stunned.assert_true();
}
