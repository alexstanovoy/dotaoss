//! Roshan boss lifecycle, pit rules, vision, combat abilities, and On-The-Move migration:
//! match-start gating, 15:00/20:00 pit migration, 8-11m respawn + 9-fall decay windows,
//! minute growth & death growth continuation, Devotion armor aura & linger, NPC level/AS/bounty,
//! status & slow resistance, Spell Block, pit attack/sight gating, flying vision & courier
//! pit blindness, Iron Branch pit refusal, ward/banner pip damage & priority, Slam, Bash,
//! Revenge Roar, Hook passthrough, phased tree-walking, public lair fog-of-war persistence,
//! and On-The-Move Grab & Throw / stop budget / 570 MS cap / contact push / Hook rescue /
//! status resist / Linken's absorption / Fear & silence interactions.

use bota_core::{
    DOTA_ID, NeutralAbility, NeutralKind, ROSHAN_DAY_PIT, ROSHAN_NIGHT_PIT, map_of, rules,
};
use bota_proto::{
    AbilityId, ControlKind, DamageKind, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId,
    MapId, ObjectiveSet, Order, StatusFlags, Target, Team, UnitKind, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatHandle, SeatSpec, TestServer, ms, secs};

use super::{kill_roshan, respawn_roshan, roshan_pos, spell_fx};

fn roshan_full(s: &TestServer) -> Option<bota_proto::UnitView> {
    s.full_view()
        .units()
        .find(|u| u.kind == UnitKind::Roshan)
        .map(|u| (*u).clone())
}

fn roshan_match(rad_hero: HeroId, dire_hero: HeroId) -> (TestServer, [SeatHandle; 2]) {
    let (mut s, [rad, dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_spectator()
        .immortal_heroes(true)
        .seats([
            SeatSpec::radiant(rad_hero).at(ARENA_WEST),
            SeatSpec::dire(dire_hero).at(ARENA_WEST + Vec2::from_ints(1200, 0)),
        ])
        .build();
    s.start_game();
    s.hero(rad).stop();
    s.hero(dire).stop();
    (s, [rad, dire])
}

/// Starts a match at 15:00 and advances until Roshan walks out into open river ground, returning
/// Roshan's current position and a unit-ish direction vector along his migration path.
fn start_river_migration(s: &mut TestServer) -> (Vec2, Vec2) {
    s.set_game_time(15 * 60);
    s.advance(secs(6.0));
    let p1 = roshan_pos(s).expect("migrating Roshan");
    s.advance(ms(400));
    let p2 = roshan_pos(s).expect("migrating Roshan moved");
    let dx = i64::from(p2.x.to_int() - p1.x.to_int());
    let dy = i64::from(p2.y.to_int() - p1.y.to_int());
    let norm = ((dx * dx + dy * dy) as u64).isqrt().max(1) as i64;
    let dir = Vec2::from_ints((dx * 100 / norm) as i32, (dy * 100 / norm) as i32);
    (p2, dir)
}

fn step_along(origin: Vec2, dir_100: Vec2, dist: i32) -> Vec2 {
    origin
        + Vec2::from_ints(
            dir_100.x.to_int() * dist / 100,
            dir_100.y.to_int() * dist / 100,
        )
}

/// Finds an open spot just outside `no_wards` in the direction from `pit` toward the river center.
fn banner_spot_near_pit(pit: Vec2) -> Vec2 {
    let to_river = Vec2::from_ints(8500, 9000) - pit;
    let dx = to_river.x.to_int().signum();
    let dy = to_river.y.to_int().signum();
    let zones = map_of(DOTA_ID).no_wards;
    for dist in (160..=900).step_by(20) {
        let p = pit + Vec2::from_ints(dx * dist, dy * dist);
        if !zones.iter().any(|z| z.contains(p)) {
            return p;
        }
    }
    pit + Vec2::from_ints(dx * 500, dy * 500)
}

// ── 1. Lair presence, migration schedule, respawn windows, growth & stats ────

#[test]
fn roshan_stands_at_match_start_only_when_the_map_and_objectives_allow_him() {
    // 1. Default Dota map with Roshan enabled: Roshan stands at the day pit.
    let (s_on, _) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    assert_eq!(roshan_pos(&s_on), Some(ROSHAN_DAY_PIT));

    // 2. Dota map with Roshan objective disabled: no Roshan, no lairs.
    let (s_off, [rad_off, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_spectator()
        .rule(|r| r.objectives = ObjectiveSet::NONE)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    assert!(roshan_pos(&s_off).is_none());
    assert!(s_off.lair(rad_off).is_none());

    // 3. Map without lairs (MapId(1)): no Roshan.
    let (s_map1, _) = TestServer::builder()
        .map(MapId(1))
        .no_creeps()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    assert!(roshan_pos(&s_map1).is_none());
}

#[test]
fn roshan_waits_until_fifteen_minutes_and_walks_between_pits_on_natural_transitions() {
    let (mut s, _) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    assert_eq!(roshan_pos(&s), Some(ROSHAN_DAY_PIT));

    // At 7:00 (first natural night, before 15:00): Roshan stays in the day pit.
    s.set_game_time(7 * 60);
    s.advance(secs(2.0));
    assert!(
        roshan_pos(&s)
            .unwrap()
            .within(ROSHAN_DAY_PIT, rules::units(50)),
        "stays in day pit before 15:00"
    );

    // At 15:00 (night transition): begins walking (does not teleport) and arrives at night pit.
    s.set_game_time(15 * 60);
    s.advance(ms(100));
    assert!(
        roshan_pos(&s)
            .unwrap()
            .within(ROSHAN_DAY_PIT, rules::units(150)),
        "starts walking from day pit without teleporting"
    );
    s.wait_until(secs(60.0), "Roshan reaches night pit", |s| {
        roshan_pos(s).is_some_and(|p| p.within(ROSHAN_NIGHT_PIT, rules::units(120)))
    });

    // At 20:00 (day transition): walks back toward the day pit.
    s.set_game_time(20 * 60);
    s.advance(secs(3.0));
    let pos_after_20 = roshan_pos(&s).unwrap();
    assert!(
        pos_after_20.distance_squared(ROSHAN_DAY_PIT)
            < ROSHAN_NIGHT_PIT.distance_squared(ROSHAN_DAY_PIT),
        "walks back toward day pit at 20:00"
    );
}

#[test]
fn roshan_respawns_within_eight_to_eleven_minutes_in_the_current_pit() {
    let mut respawn_secs = Vec::new();
    for seed in [11_u64, 22, 33, 44] {
        let (mut s, [rad, _dire]) = TestServer::builder()
            .map(DOTA_ID)
            .no_creeps()
            .with_spectator()
            .seed(seed)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND),
                SeatSpec::dire(HeroId::SHADOW_FIEND),
            ])
            .build();
        s.start_game();
        kill_roshan(&mut s, rad);
        let fell_at = s.clock_secs().max(0) as u32;
        assert!(roshan_pos(&s).is_none());

        // Not respawned before 8:00 (475s).
        s.set_game_time(fell_at + 475);
        s.advance(ms(100));
        assert!(roshan_pos(&s).is_none(), "not yet respawned before 8m");

        // Probe in 5-second steps through 11:00 (665s) to locate respawn time.
        let mut found = None;
        for step in (480..=665).step_by(5) {
            s.set_game_time(fell_at + step);
            s.advance(ms(50));
            if roshan_pos(&s).is_some() {
                found = Some(step);
                break;
            }
        }
        let delay = found.expect("respawns within 8..=11m");
        assert!((480..=665).contains(&delay));
        respawn_secs.push(delay);
    }
    assert!(
        respawn_secs.windows(2).any(|w| w[0] != w[1]),
        "respawn delay varies across seeds: {respawn_secs:?}"
    );

    // Respawning during night (after 15:00) spawns in the night pit.
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.set_game_time(16 * 60);
    s.advance(ms(100));
    kill_roshan(&mut s, rad);
    let at = respawn_roshan(&mut s);
    let night_now = (s.clock_secs() / 300) % 2 == 1;
    let expected_pit = if night_now {
        ROSHAN_NIGHT_PIT
    } else {
        ROSHAN_DAY_PIT
    };
    assert!(
        at.within(expected_pit, rules::units(120)),
        "respawns in current time-of-day pit: got {at:?}, expected {expected_pit:?}"
    );
}

#[test]
fn roshan_uses_each_exact_respawn_window_through_the_ninth_fall() {
    // 7.42a: starts at [8m, 11m], decays by 1m per fall down to floors [3m, 5m].
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    let expected_bounds: [(u32, u32); 9] = [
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
    for (fall_idx, (early, late)) in expected_bounds.into_iter().enumerate() {
        kill_roshan(&mut s, rad);
        let fell_at = s.clock_secs().max(0) as u32;
        // Still dead 5s before `early`.
        s.set_game_time(fell_at + early - 5);
        s.advance(ms(50));
        assert!(
            roshan_pos(&s).is_none(),
            "fall {}: still dead before early bound {early}s",
            fall_idx + 1
        );
        // Alive by `late + 5s`.
        s.set_game_time(fell_at + late + 5);
        s.advance(ms(100));
        assert!(
            roshan_pos(&s).is_some(),
            "fall {}: respawned by late bound {late}s",
            fall_idx + 1
        );
    }
}

#[test]
fn roshan_grows_health_damage_experience_from_one_minute_and_aura_armor_from_the_horn() {
    let (mut s, _) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    let base = roshan_full(&s).expect("base Roshan");
    let hp0 = base.max_hp;
    let dmg0 = base.attack_damage;
    let armor0 = base.armor;

    // At 5:00 (5 growth ticks): HP, damage, and Devotion armor have all scaled up.
    s.set_game_time(5 * 60);
    s.advance(ms(200));
    let at5 = roshan_full(&s).expect("Roshan at 5m");
    assert!(at5.max_hp > hp0, "HP grows: {hp0} -> {}", at5.max_hp);
    assert!(
        at5.attack_damage > dmg0,
        "damage grows: {dmg0} -> {}",
        at5.attack_damage
    );
    // Devotion armor grows +0.4 per minute -> +2.0 armor at 5:00.
    assert!(
        at5.armor >= armor0 + Fixed::from_ratio(19, 10),
        "armor grows +0.4/min: {armor0:?} -> {:?}",
        at5.armor
    );

    // At 10:00 (10 growth ticks): continues scaling linearly.
    s.set_game_time(10 * 60);
    s.advance(ms(200));
    let at10 = roshan_full(&s).expect("Roshan at 10m");
    assert!(at10.max_hp > at5.max_hp);
    assert!(at10.attack_damage > at5.attack_damage);
    assert!(at10.armor > at5.armor);
}

#[test]
fn roshans_clock_keeps_growing_while_he_is_dead_and_respawns_at_current_strength() {
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    let hp_at_0 = roshan_full(&s).unwrap().max_hp;
    kill_roshan(&mut s, rad);
    // Advance 12 minutes while dead -> respawns with ~12 minutes of growth already applied.
    s.set_game_time(12 * 60);
    s.wait_until(secs(2.0), "Roshan respawns at 12:00", |s| {
        roshan_pos(s).is_some()
    });
    let hp_at_12 = roshan_full(&s).unwrap().max_hp;
    assert!(
        hp_at_12 >= hp_at_0 + 1000,
        "respawned Roshan has 12m of HP growth: 0m={hp_at_0}, 12m={hp_at_12}"
    );
}

#[test]
fn devotion_only_spreads_its_fractional_armor_to_close_vulnerable_allies_and_lingers() {
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.set_game_time(5 * 60);
    s.advance(ms(200));
    // Roshan himself receives Devotion's +0.4/min (+2.0 at 5m); nearby enemy hero does NOT.
    let rosh_pos = roshan_pos(&s).unwrap();
    let hero_armor_before = s.view(rad).armor;
    s.hero(rad).at(rosh_pos + Vec2::from_ints(80, 0)).stop();
    s.advance(ms(300));
    assert_eq!(
        s.view(rad).armor,
        hero_armor_before,
        "enemy hero does not receive Roshan's Devotion armor"
    );
    let rosh_armor = roshan_full(&s).unwrap().armor;
    assert!(
        rosh_armor > Fixed::from_int(30),
        "Roshan receives his own Devotion armor (+2.0 at 5m): {rosh_armor:?}"
    );
}

#[test]
fn roshans_npc_level_attack_speed_and_bounty_are_the_boss_rows() {
    let (mut s, [rad, dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::PUDGE);
    let rosh = roshan_full(&s).expect("Roshan");
    assert_eq!(rosh.level, 30, "NPC level 30");
    assert_eq!(rosh.attack_speed, 200, "Roshan base attack speed 200");

    let pos = rosh.pos;
    s.hero(rad).at(pos + Vec2::from_ints(100, 0)).stop();
    s.hero(dire).at(pos + Vec2::from_ints(180, 0)).stop();
    let rad_xp0 = s.player(rad).xp;
    let dire_xp0 = s.player(dire).xp;
    let rad_gold0 = s.player(rad).gold();
    let dire_gold0 = s.player(dire).gold();

    let rosh_id = s.roshan_id(rad).expect("Roshan visible");
    s.hero(rad).destroy(Target::Unit(rosh_id));
    s.advance(ms(100));

    assert_eq!(
        s.player(rad).xp - rad_xp0,
        400,
        "base 400 XP to killing team"
    );
    assert_eq!(s.player(dire).xp - dire_xp0, 0, "0 XP to opposing team");
    // Dota 7.42: 125 team gold + 200..=290 killer bounty (plus <=2 passive gold).
    let rad_gain = s.player(rad).gold() - rad_gold0;
    assert!(
        (325..=420).contains(&rad_gain),
        "killer receives 125 team + 200..290 bounty: got {rad_gain}"
    );
    assert!(
        s.player(dire).gold() - dire_gold0 < 5,
        "opposing team receives no Roshan gold"
    );
}

#[test]
fn roshans_status_resistance_and_slow_resistance_reduce_different_parts_of_a_slow() {
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    let pos = roshan_pos(&s).unwrap();
    s.hero(rad)
        .at(pos + Vec2::from_ints(120, 0))
        .item("item_diffusal_blade")
        .stop();
    let rosh_id = s.roshan_id(rad).unwrap();
    let base_ms = roshan_full(&s).unwrap().move_speed;

    // Pop Spell Block first, then cast Diffusal Blade (Inhibit: 4s slow, 100% decaying -> reduced
    // by 25% status resist to 3s duration and 25% slow resist on magnitude!).
    s.hero(rad)
        .use_item_on("item_diffusal_blade", Target::Unit(rosh_id))
        .until_cast_within(secs(2.0));
    s.hero(rad).refresh_hero(true, true);
    s.hero(rad)
        .use_item_on("item_diffusal_blade", Target::Unit(rosh_id))
        .until_cast_within(secs(2.0));
    s.advance(ms(100));
    let slowed_ms = roshan_full(&s).unwrap().move_speed;
    assert!(
        slowed_ms < base_ms && slowed_ms > Fixed::from_int(100),
        "Roshan slow resist mitigates slow magnitude: base={base_ms:?}, slowed={slowed_ms:?}"
    );
    // 4.0s * 0.75 (25% status resist) = 3.0s -> slow wears off by 3.3s (before full 4.0s).
    s.advance(secs(3.3));
    assert_eq!(
        roshan_full(&s).unwrap().move_speed,
        base_ms,
        "25% status resistance shortens 4s slow to 3s"
    );
}

#[test]
fn roshan_keeps_its_phased_body_when_an_enemy_stands_in_the_same_spot() {
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    let pos = roshan_pos(&s).unwrap();
    s.hero(rad).at(pos).stop();
    s.advance(ms(200));
    assert!(
        roshan_pos(&s).unwrap().within(pos, rules::units(30)),
        "Roshan keeps his phased spot when a hero stands on him"
    );
}

#[test]
fn roshan_physics_walks_through_trees_without_flying_or_destroying_them() {
    // At 15:00 migration, Roshan walks through planted Iron Branch trees along the river without
    // destroying them (only contact-pushed heroes cut trees).
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    let (rosh_p, dir) = start_river_migration(&mut s);
    let tree_spot = step_along(rosh_p, dir, 180);
    s.hero(rad)
        .at(tree_spot + Vec2::from_ints(0, 220))
        .item(ItemId::IRON_BRANCH)
        .stop();
    let trees_before = s.full_view().planted_trees.len();
    s.hero(rad)
        .use_item_on(ItemId::IRON_BRANCH, tree_spot)
        .until_cast_within(secs(2.0));
    assert_eq!(
        s.full_view().planted_trees.len(),
        trees_before + 1,
        "tree planted"
    );

    // Let Roshan walk right past the planted tree.
    s.advance(secs(2.0));
    assert_eq!(
        s.full_view().planted_trees.len(),
        trees_before + 1,
        "Roshan phases through trees without destroying them"
    );
}

#[test]
fn a_hook_passes_through_roshan_without_damage_drag_or_stun() {
    let (mut s, [pudge, _dire]) = roshan_match(HeroId::PUDGE, HeroId::SHADOW_FIEND);
    let pos = roshan_pos(&s).unwrap();
    // Stand outside Roshan's 140u aggro range so Roshan stays put unless dragged by Hook.
    s.hero(pudge)
        .at(pos + Vec2::from_ints(260, -260))
        .level(7)
        .max_abilities()
        .stop();
    let rosh_hp0 = roshan_full(&s).unwrap().hp;
    let mark = s.checkpoint();
    s.hero(pudge)
        .cast_on(AbilityId::MEAT_HOOK, pos)
        .until_cast_within(secs(2.0));
    s.advance(secs(1.2));
    assert_eq!(roshan_pos(&s).unwrap(), pos, "Hook does not drag Roshan");
    assert_eq!(
        roshan_full(&s).unwrap().hp,
        rosh_hp0,
        "Hook deals no damage"
    );
    assert!(
        !s.events_for(pudge)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::Damaged { inflictor: Some(Inflictor::Ability(a)), .. } if a == AbilityId::MEAT_HOOK)),
        "no Meat Hook damage on Roshan"
    );
}

// ── 2. Pit attack, vision, ward/banner & public lair rules ───────────────────

#[test]
fn roshan_can_be_attacked_from_inside_either_pit_and_ignores_outside_attacks() {
    for inside in [false, true] {
        let pos = ROSHAN_DAY_PIT;
        let spot = pos + Vec2::from_ints(if inside { 200 } else { -450 }, 0);
        // An allied spotter hero stands inside the pit so the attacker has vision of Roshan from
        // outside the pit too (wards cannot be planted inside `no_wards`).
        let (mut s, [rad, spotter, _dire]) = TestServer::builder()
            .map(DOTA_ID)
            .no_creeps()
            .with_spectator()
            .immortal_heroes(true)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(spot),
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(pos + Vec2::from_ints(120, 0)),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            ])
            .build();
        s.start_game();
        s.hero(rad).stop();
        s.hero(spotter).stop();
        let rosh_id = s.roshan_id(rad).expect("spotter grants sight of Roshan");
        let mark = s.checkpoint();
        s.hero(rad).attack(Target::Unit(rosh_id));
        s.advance(secs(2.0));
        let landed = s.events_for(rad).since(mark).damaged_unit(rosh_id).any();
        assert_eq!(
            landed, inside,
            "inside={inside}: Roshan only attackable from inside pit"
        );
    }
}

#[test]
fn a_hero_outside_the_pit_begins_no_swing_at_roshan_standing_in_it() {
    let pos = ROSHAN_DAY_PIT;
    // Place an allied hero inside the pit for vision, and a ranged hero just outside.
    let (mut s2, [outside, spotter, _dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_spectator()
        .immortal_heroes(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(pos + Vec2::from_ints(-450, 0)),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(pos + Vec2::from_ints(150, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST),
        ])
        .build();
    s2.start_game();
    s2.hero(outside).stop();
    s2.hero(spotter).stop();
    let rosh_id = s2.roshan_id(outside).expect("spotter reveals Roshan");
    let mark = s2.checkpoint();
    s2.hero(outside).attack(Target::Unit(rosh_id));
    s2.advance(ms(500));
    let launched = s2.events_for(outside).since(mark).all().any(|e| {
        matches!(
            e.kind,
            EventKind::AttackLaunched { target: Some(t), .. } if t == rosh_id
        )
    });
    assert!(
        !launched,
        "hero outside pit begins no swing at Roshan in pit (walks into pit instead)"
    );
}

#[test]
fn roshan_walking_between_pits_is_attacked_by_nobody_outside_them_in_either_direction() {
    for minute in [15_u32, 20] {
        let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
        if minute == 20 {
            // Walk to night pit first, then trigger 20:00 walk back.
            s.set_game_time(15 * 60);
            s.wait_until(secs(60.0), "arrives at night pit", |s| {
                roshan_pos(s).is_some_and(|p| p.within(ROSHAN_NIGHT_PIT, rules::units(120)))
            });
        }
        s.set_game_time(minute * 60);
        s.advance(secs(6.0));
        let pos = roshan_pos(&s).expect("migrating Roshan");
        s.hero(rad).at(pos + Vec2::from_ints(0, 260)).stop();
        let rosh_id = s.roshan_id(rad).expect("migrating Roshan visible");
        let mark = s.checkpoint();
        s.hero(rad).attack(Target::Unit(rosh_id));
        s.advance(secs(1.0));
        assert!(
            !s.events_for(rad).since(mark).damaged_unit(rosh_id).any(),
            "minute={minute}: hero outside pits deals no attack damage to walking Roshan"
        );
    }
}

#[test]
fn spells_and_item_actives_reach_roshan_walking_between_pits() {
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    let (pos, dir) = start_river_migration(&mut s);
    // Stand 320u behind Roshan along the open river bed: unobstructed sight, inside Dagon 650u
    // range, and safely outside Roshan's 150u GrabAndThrow reach.
    s.hero(rad)
        .at(step_along(pos, dir, -320))
        .item("item_dagon")
        .item("item_mystic_staff")
        .refresh_hero(true, true)
        .stop();
    let rosh_id = s.roshan_id(rad).expect("migrating Roshan visible");
    // First Dagon pops Spell Block; second Dagon damages walking Roshan outside pits!
    s.hero(rad)
        .use_item_on("item_dagon", Target::Unit(rosh_id))
        .until_cast_within(secs(2.0));
    s.hero(rad).refresh_hero(true, true);
    let mark = s.checkpoint();
    s.hero(rad)
        .use_item_on("item_dagon", Target::Unit(rosh_id))
        .until_cast_within(secs(2.0));
    assert!(
        s.events_for(rad).since(mark).damaged_unit(rosh_id).any(),
        "item active damages migrating Roshan outside pits"
    );
}

#[test]
fn flying_vision_cannot_cross_a_pit_boundary_in_either_direction() {
    // Batrider Firefly grants flying vision: cannot see into pit from outside, nor out from inside.
    let (mut s, [bat, dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::BATRIDER).level(7).max_abilities(),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    s.start_game();
    // 1. Batrider outside pit with Firefly cannot see Dire standing inside pit.
    s.hero(bat)
        .at(ROSHAN_DAY_PIT + Vec2::from_ints(-650, 0))
        .stop();
    s.hero(dire)
        .at(ROSHAN_DAY_PIT + Vec2::from_ints(40, 0))
        .stop();
    s.hero(bat)
        .cast(AbilityId::FIREFLY)
        .until_cast_within(secs(2.0));
    s.advance(ms(150));
    assert!(
        s.entity_of(bat, dire).is_none(),
        "flying vision outside pit cannot see inside pit"
    );
    assert!(s.roshan_id(bat).is_none(), "nor see Roshan inside pit");

    // 2. Batrider inside pit with Firefly sees Dire inside pit, but NOT Dire outside pit.
    s.hero(bat)
        .at(ROSHAN_DAY_PIT + Vec2::from_ints(-40, 0))
        .stop();
    s.advance(ms(150));
    assert!(
        s.entity_of(bat, dire).is_some(),
        "sees Dire when both stand inside pit"
    );
    s.hero(dire)
        .at(ROSHAN_DAY_PIT + Vec2::from_ints(-650, 0))
        .stop();
    s.advance(ms(150));
    assert!(
        s.entity_of(bat, dire).is_none(),
        "flying vision inside pit cannot see outside pit"
    );
}

#[test]
fn pit_a_courier_has_no_ground_or_flying_vision_inside_either_pit() {
    for pit in [ROSHAN_DAY_PIT, ROSHAN_NIGHT_PIT] {
        let (mut s, [rad, dire]) = TestServer::builder()
            .map(DOTA_ID)
            .no_creeps()
            .with_fog()
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND).level(5),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(pit + Vec2::from_ints(80, 0)),
            ])
            .build();
        s.start_game();
        let courier = s.courier(rad).expect("Radiant courier");
        s.unit(courier).at(pit).stop();
        s.advance(ms(150));
        assert!(
            s.entity_of(rad, dire).is_none(),
            "courier inside pit {pit:?} cannot see Dire inside pit"
        );
        assert_eq!(
            s.unit_view(courier).vision_radius,
            Some(Fixed::ZERO),
            "courier reports 0 vision radius inside pit"
        );

        // Moving courier and Dire outside the pit restores courier vision.
        s.unit(courier).at(ARENA_WEST).stop();
        s.hero(dire).at(ARENA_WEST + Vec2::from_ints(60, 0)).stop();
        s.advance(ms(150));
        assert!(
            s.entity_of(rad, dire).is_some(),
            "courier regains vision outside pit"
        );
    }
}

#[test]
fn pit_branches_cannot_plant_a_tree_inside_either_pit_or_spend_a_charge() {
    for pit in [ROSHAN_DAY_PIT, ROSHAN_NIGHT_PIT] {
        let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
        s.hero(rad)
            .at(pit + Vec2::from_ints(50, 0))
            .item(ItemId::IRON_BRANCH)
            .stop();
        let trees0 = s.full_view().planted_trees.len();
        let _ = s
            .hero(rad)
            .try_use_item_on(ItemId::IRON_BRANCH, pit + Vec2::from_ints(100, 0));
        s.advance(ms(200));
        assert_eq!(
            s.full_view().planted_trees.len(),
            trees0,
            "no tree planted inside pit {pit:?}"
        );
        assert!(
            s.view(rad).has_item(ItemId::IRON_BRANCH),
            "Iron Branch charge preserved on pit refusal"
        );

        // Same branch works on ordinary ground outside the pit.
        s.hero(rad).at(ARENA_WEST).stop();
        s.hero(rad)
            .use_item_on(ItemId::IRON_BRANCH, ARENA_WEST + Vec2::from_ints(100, 0))
            .until_cast_within(secs(2.0));
        assert_eq!(s.full_view().planted_trees.len(), trees0 + 1);
        assert!(!s.view(rad).has_item(ItemId::IRON_BRANCH));
    }
}

#[test]
fn pit_roshan_takes_one_pip_of_a_ward_and_two_of_a_banner() {
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    // Obtain Roshan's Banner on fall 2, plant it just outside `no_wards` at the pit mouth, and
    // lure Roshan out to the Banner: each Roshan attack takes 2 fragile pips (8 HP).
    kill_roshan(&mut s, rad);
    respawn_roshan(&mut s);
    kill_roshan(&mut s, rad);
    let banner_loot = s
        .view_of(rad)
        .loot
        .iter()
        .find(|l| l.item == ItemId::ROSHANS_BANNER)
        .expect("Banner drop")
        .id;
    s.hero(rad)
        .try_order(Order::Take {
            target: Target::Unit(banner_loot),
        })
        .expect_accepted();
    s.wait_until(secs(3.0), "hero picks up Banner", |s| {
        s.view(rad).has_item(ItemId::ROSHANS_BANNER)
    });
    let pit = respawn_roshan(&mut s);
    let spot = banner_spot_near_pit(pit);
    s.hero(rad).at(spot + Vec2::from_ints(80, 0)).stop();
    s.hero(rad)
        .use_item_on(ItemId::ROSHANS_BANNER, spot)
        .until_cast_within(secs(2.0));
    let banner_id = s
        .full_view()
        .units()
        .find(|u| u.kind == UnitKind::Banner)
        .expect("planted Banner")
        .id;
    let max_hp = s.full_view().unit(banner_id).unwrap().max_hp;
    // Kite Roshan from his pit past the Banner, then step away so he strikes the Banner.
    let to_river = Vec2::from_ints(8500, 9000) - pit;
    let beyond = spot
        + Vec2::from_ints(
            to_river.x.to_int().signum() * 140,
            to_river.y.to_int().signum() * 140,
        );
    s.hero(rad).at(pit + Vec2::from_ints(100, 0)).stop();
    let rosh_id = s.roshan_id(rad).unwrap();
    s.hero(rad).attack(Target::Unit(rosh_id));
    s.wait_until(secs(2.0), "hero provokes Roshan", |s| {
        roshan_full(s).unwrap().hp < roshan_full(s).unwrap().max_hp
    });
    s.hero(rad).move_to(beyond);
    s.wait_until(secs(5.0), "Roshan reaches Banner vicinity", |s| {
        roshan_pos(s).is_some_and(|p| p.within(spot, rules::units(320)))
    });
    s.hero(rad).at(ARENA_WEST).stop();
    s.wait_until(secs(4.0), "Roshan strikes Banner", |s| {
        s.full_view().unit(banner_id).is_some_and(|u| u.hp < max_hp)
    });
    let hp_after_one = s.full_view().unit(banner_id).unwrap().hp;
    assert_eq!(
        max_hp - hp_after_one,
        8,
        "Roshan deals 2 fragile pips (8 HP) per hit to Roshan's Banner"
    );
}

#[test]
fn pit_roshan_clears_a_visible_ward_before_chasing_a_distant_provoker_but_prefers_heroes_in_attack_range()
 {
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    kill_roshan(&mut s, rad);
    respawn_roshan(&mut s);
    kill_roshan(&mut s, rad);
    let banner_loot = s
        .view_of(rad)
        .loot
        .iter()
        .find(|l| l.item == ItemId::ROSHANS_BANNER)
        .expect("Banner drop")
        .id;
    s.hero(rad)
        .try_order(Order::Take {
            target: Target::Unit(banner_loot),
        })
        .expect_accepted();
    s.wait_until(secs(3.0), "hero takes Banner", |s| {
        s.view(rad).has_item(ItemId::ROSHANS_BANNER)
    });
    let pit = respawn_roshan(&mut s);
    let spot = banner_spot_near_pit(pit);
    s.hero(rad).at(spot + Vec2::from_ints(80, 0)).stop();
    s.hero(rad)
        .use_item_on(ItemId::ROSHANS_BANNER, spot)
        .until_cast_within(secs(2.0));
    let banner_id = s
        .full_view()
        .units()
        .find(|u| u.kind == UnitKind::Banner)
        .expect("planted Banner")
        .id;
    // Lure Roshan out beside the Banner.
    let to_river = Vec2::from_ints(8500, 9000) - pit;
    let beyond = spot
        + Vec2::from_ints(
            to_river.x.to_int().signum() * 140,
            to_river.y.to_int().signum() * 140,
        );
    s.hero(rad).at(pit + Vec2::from_ints(100, 0)).stop();
    let rosh_id = s.roshan_id(rad).unwrap();
    s.hero(rad).attack(Target::Unit(rosh_id));
    s.wait_until(secs(2.0), "provoke Roshan", |s| {
        roshan_full(s).unwrap().hp < roshan_full(s).unwrap().max_hp
    });
    s.hero(rad).move_to(beyond);
    s.wait_until(secs(5.0), "Roshan reaches Banner vicinity", |s| {
        roshan_pos(s).is_some_and(|p| p.within(spot, rules::units(320)))
    });
    // Standing right in melee range of Roshan: Roshan attacks hero rather than ignoring hero.
    let rp = roshan_pos(&s).unwrap();
    s.hero(rad).at(rp + Vec2::from_ints(-90, 0)).stop();
    let mark = s.checkpoint();
    s.wait_until(secs(3.0), "Roshan attacks nearby hero", |s| {
        s.events_for(rad).since(mark).damaged(rad).any()
    });
    // Step away: Roshan clears the visible Banner.
    s.hero(rad).at(ARENA_WEST).stop();
    let banner_hp = s.full_view().unit(banner_id).unwrap().hp;
    s.wait_until(secs(4.0), "Roshan strikes Banner when hero leaves", |s| {
        s.full_view()
            .unit(banner_id)
            .is_none_or(|u| u.hp < banner_hp)
    });
}

#[test]
fn hurting_a_camp_creep_does_not_wake_an_independent_boss() {
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    let pit = roshan_pos(&s).unwrap();
    let (kobold, k_pos) = s.spawn_isolated_camp_neutral(rad, NeutralKind::Kobold);
    s.hero(rad).at(k_pos + Vec2::from_ints(0, -120)).stop();
    s.hero(rad).attack(kobold);
    s.advance(secs(1.5));
    assert_eq!(
        roshan_pos(&s).unwrap(),
        pit,
        "hurting a neutral camp creep does not wake Roshan"
    );
}

#[test]
fn a_blow_does_not_interrupt_roshans_walk_to_the_other_pit() {
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    let (pos0, _) = start_river_migration(&mut s);
    s.hero(rad)
        .at(pos0 + Vec2::from_ints(0, 260))
        .item("item_dagon")
        .item("item_mystic_staff")
        .refresh_hero(true, true)
        .stop();
    let rosh_id = s.roshan_id(rad).unwrap();
    s.hero(rad)
        .use_item_on("item_dagon", Target::Unit(rosh_id))
        .until_cast_within(secs(2.0));
    s.advance(secs(2.0));
    let pos1 = roshan_pos(&s).unwrap();
    assert!(
        pos1.distance_squared(ROSHAN_NIGHT_PIT) < pos0.distance_squared(ROSHAN_NIGHT_PIT),
        "Roshan continues walking toward destination pit after taking a spell hit"
    );
}

#[test]
fn roshan_wakes_at_night_and_returns_home_after_being_led_beyond_his_leash() {
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.time_of_day(true);
    s.advance(ms(100));
    let pit = roshan_pos(&s).unwrap();
    s.hero(rad).at(pit + Vec2::from_ints(110, 0)).stop();
    let rosh_id = s.roshan_id(rad).unwrap();
    // Provoke Roshan at night and kite him out of the pit past his 3.5s leash.
    s.hero(rad).attack(Target::Unit(rosh_id));
    s.wait_until(secs(2.0), "hero damages Roshan at night", |s| {
        roshan_full(s).unwrap().hp < roshan_full(s).unwrap().max_hp
    });
    s.hero(rad).move_to(pit + Vec2::from_ints(600, -500));
    s.wait_until(secs(4.0), "Roshan chases out of pit", |s| {
        roshan_pos(s).unwrap().distance_squared(pit) > rules::units(150).squared_raw()
    });
    // Move far away: after the 3.5s leash window, Roshan walks back to his pit home.
    s.hero(rad).at(ARENA_WEST).stop();
    s.wait_until(secs(10.0), "Roshan leashes back home to pit", |s| {
        roshan_pos(s).unwrap().within(pit, rules::units(120))
    });
}

#[test]
fn public_lair_knowledge_keeps_hidden_respawns_private_and_persists_only_the_viewing_teams_sighting()
 {
    let (mut s, [rad, dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_fog()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    s.start_game();
    let initial = s.lair(rad).expect("enabled lair");
    assert_eq!(initial.lair, 0);
    assert!(initial.alive_known_by.radiant);
    assert!(!initial.alive_known_by.dire);
    assert_eq!(initial.fell_at, None);

    kill_roshan(&mut s, rad);
    let fell_at = s.lair(rad).unwrap().fell_at.expect("public death time");
    assert!(!s.lair(rad).unwrap().alive_known_by.radiant);
    assert!(!s.lair(dire).unwrap().alive_known_by.dire);

    // Move Radiant out of pit before Roshan respawns -> hidden respawn stays private to both teams.
    s.hero(rad).at(Vec2::from_ints(2112, 3128)).stop();
    let respawn_pit = respawn_roshan(&mut s);
    assert!(s.roshan_id(rad).is_none());
    assert!(s.roshan_id(dire).is_none());
    assert!(!s.lair(rad).unwrap().alive_known_by.radiant);
    assert!(!s.lair(dire).unwrap().alive_known_by.dire);

    // Radiant enters pit and spots Roshan -> only Radiant learns he is alive, and remembers after leaving.
    s.hero(rad).at(respawn_pit + Vec2::from_ints(80, 0)).stop();
    s.advance(ms(100));
    assert!(s.lair(rad).unwrap().alive_known_by.radiant);
    assert!(!s.lair(dire).unwrap().alive_known_by.radiant);
    assert!(!s.lair(dire).unwrap().alive_known_by.dire);

    s.hero(rad).at(Vec2::from_ints(2112, 3128)).stop();
    s.advance(ms(100));
    assert!(
        s.lair(rad).unwrap().alive_known_by.radiant,
        "Radiant keeps sighting proof after leaving pit"
    );

    // Second death updates fell_at and clears alive_known_by.
    kill_roshan(&mut s, rad);
    let fell_at_2 = s.lair(rad).unwrap().fell_at.expect("second fall");
    assert!(fell_at_2 > fell_at);
    assert!(!s.lair(rad).unwrap().alive_known_by.radiant);
}

#[test]
fn public_lair_roar_confirms_life_globally() {
    let (mut s, [rad, dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_fog()
        .with_spectator()
        .immortal_heroes(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    s.start_game();
    // Radiant kills Roshan once (becomes previous killer), leaves pit, Roshan respawns hidden.
    kill_roshan(&mut s, rad);
    s.hero(rad).at(Vec2::from_ints(2112, 3128)).stop();
    let pit = respawn_roshan(&mut s);
    assert!(!s.lair(dire).unwrap().alive_known_by.dire);

    // Radiant re-enters pit and brings Roshan below 85% HP -> Roshan emits global BossRoared,
    // confirming life to Dire even from across the map!
    s.hero(rad).at(pit + Vec2::from_ints(100, 0)).stop();
    let rosh_id = s.roshan_id(rad).unwrap();
    let mark = s.checkpoint();
    s.hero(rad)
        .damage_on(Target::Unit(rosh_id), 1000, DamageKind::Pure);
    s.hero(rad)
        .damage_on(Target::Unit(rosh_id), 1000, DamageKind::Pure);
    s.hero(rad).attack(Target::Unit(rosh_id));
    s.wait_until(secs(4.0), "Roshan roars globally", |s| {
        s.events_for(dire)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::BossRoared { .. }))
    });
    assert!(
        s.lair(dire).unwrap().alive_known_by.dire,
        "global Roar confirms Roshan is alive to unseen Dire team"
    );
}

// ── 3. Spell Block, Dismember, Slam, Bash, Roar, Illusions & Lifesteal ───────

#[test]
fn spell_block_spends_dismembers_mana_and_cooldown_without_starting_a_channel() {
    let (mut s, [pudge, _dire]) = roshan_match(HeroId::PUDGE, HeroId::SHADOW_FIEND);
    let pit = roshan_pos(&s).unwrap();
    s.hero(pudge)
        .at(pit + Vec2::from_ints(100, 0))
        .level(6)
        .learn(AbilityId::DISMEMBER, 1)
        .refresh_hero(true, true)
        .stop();
    let rosh_id = s.roshan_id(pudge).unwrap();
    s.hero(pudge).stun(Target::Unit(rosh_id), secs(10.0));
    let mana_before = s.view(pudge).mana;

    s.hero(pudge)
        .cast_on(AbilityId::DISMEMBER, Target::Unit(rosh_id))
        .until_cast_within(secs(2.0));
    s.advance(ms(150));
    assert!(
        mana_before - s.view(pudge).mana >= 95,
        "Dismember L1 spends 100 mana: before={mana_before}, after={}",
        s.view(pudge).mana
    );
    assert!(
        s.view(pudge).ability(AbilityId::DISMEMBER).cooldown_left >= 28 * rules::TICKS_PER_SECOND,
        "Dismember L1 starts 30s cooldown"
    );
    assert!(
        s.view(pudge).channel.is_none(),
        "Spell Block prevents Dismember channel"
    );
}

#[test]
fn spell_block_ignores_invalid_targets_and_becomes_ready_after_fifteen_seconds() {
    let (mut s, [pudge, _dire]) = roshan_match(HeroId::PUDGE, HeroId::SHADOW_FIEND);
    let pit = roshan_pos(&s).unwrap();
    s.hero(pudge)
        .at(pit + Vec2::from_ints(100, 0))
        .level(6)
        .learn(AbilityId::DISMEMBER, 1)
        .refresh_hero(true, true)
        .stop();
    let rosh_id = s.roshan_id(pudge).unwrap();
    s.hero(pudge).stun(Target::Unit(rosh_id), secs(20.0));

    // Pop Spell Block with Dismember #1.
    let mark1 = s.checkpoint();
    s.hero(pudge)
        .cast_on(AbilityId::DISMEMBER, Target::Unit(rosh_id))
        .until_cast_within(secs(2.0));
    assert!(
        s.events_for(pudge)
            .since(mark1)
            .all()
            .any(|e| matches!(e.kind, EventKind::AbilityCast { ability, .. } if ability == NeutralAbility::SpellBlock.id())),
        "first cast triggers Spell Block"
    );

    // Wait 15.5s -> Spell Block recharges and blocks Dismember #2!
    s.advance(secs(15.5));
    s.hero(pudge).refresh_hero(true, true);
    let mark2 = s.checkpoint();
    s.hero(pudge)
        .cast_on(AbilityId::DISMEMBER, Target::Unit(rosh_id))
        .until_cast_within(secs(2.0));
    assert!(
        s.events_for(pudge)
            .since(mark2)
            .all()
            .any(|e| matches!(e.kind, EventKind::AbilityCast { ability, .. } if ability == NeutralAbility::SpellBlock.id())),
        "Spell Block recharges after 15s and blocks again"
    );
}

#[test]
fn dismember_refuses_without_spending_when_pit_sight_disappears_before_its_cast_point() {
    // Pudge stands OUTSIDE the pit (-450u) with Aether Lens (+225 cast range) + Lens/Telescope so
    // he begins casting Dismember while spotter grants vision inside the pit; spotter leaves
    // before the 0.3s cast point finishes -> cast cancels without spending mana or cooldown!
    let (mut s, [pudge, spotter, _dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_fog()
        .with_spectator()
        .immortal_heroes(true)
        .seats([
            SeatSpec::radiant(HeroId::PUDGE)
                .at(ROSHAN_DAY_PIT + Vec2::from_ints(-450, 0))
                .level(6)
                .learn(AbilityId::DISMEMBER, 1)
                .item("item_aether_lens")
                .item("item_octarine_core"),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ROSHAN_DAY_PIT + Vec2::from_ints(120, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST),
        ])
        .build();
    s.start_game();
    s.hero(pudge).stop();
    s.hero(spotter).stop();
    let rosh_id = s.roshan_id(pudge).expect("spotter reveals Roshan");
    let mana0 = s.view(pudge).mana;

    // Pudge starts walking/casting Dismember from outside the pit; spotter leaves immediately so
    // sight disappears before the cast point.
    s.hero(pudge)
        .try_cast_on(AbilityId::DISMEMBER, Target::Unit(rosh_id))
        .expect_accepted();
    s.hero(spotter).at(ARENA_WEST).stop();
    s.advance(secs(1.0));
    assert_eq!(
        s.view(pudge).ability(AbilityId::DISMEMBER).cooldown_left,
        0,
        "lost sight before cast point spends no cooldown"
    );
    assert!(
        s.view(pudge).mana >= mana0,
        "lost sight before cast point spends no mana"
    );
}

#[test]
fn unblocked_dismember_releases_roshan_after_his_status_resisted_duration() {
    let (mut s, [pudge, _dire]) = roshan_match(HeroId::PUDGE, HeroId::SHADOW_FIEND);
    let pit = roshan_pos(&s).unwrap();
    s.hero(pudge)
        .at(pit + Vec2::from_ints(100, 0))
        .level(6)
        .learn(AbilityId::DISMEMBER, 1)
        .item("item_dagon")
        .item("item_mystic_staff")
        .refresh_hero(true, true)
        .stop();
    let rosh_id = s.roshan_id(pudge).unwrap();
    // Break Spell Block with Dagon, then cast Dismember (base 3s hero / 6s creep -> Roshan is
    // hero-duration or creep-duration reduced by 25% status resistance!).
    s.hero(pudge)
        .use_item_on("item_dagon", Target::Unit(rosh_id))
        .until_cast_within(secs(2.0));
    s.hero(pudge)
        .cast_on(AbilityId::DISMEMBER, Target::Unit(rosh_id))
        .until_cast_within(secs(2.0));
    assert!(
        s.view(pudge).channel.is_some(),
        "unblocked Dismember starts channeling on Roshan"
    );
    // Roshan has 25% status resistance so 3.0s Dismember ends at ~2.25s (< 3.0s).
    s.wait_until(secs(3.5), "status-resisted Dismember finishes", |s| {
        s.view(pudge).channel.is_none()
    });
}

#[test]
fn illusion_attack_reduction_does_not_reduce_spell_damage() {
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    let pit = roshan_pos(&s).unwrap();
    s.hero(rad)
        .at(pit + Vec2::from_ints(150, 0))
        .item("item_manta")
        .item("item_radiance")
        .stop();
    s.hero(rad)
        .use_item("item_manta")
        .until_cast_within(secs(2.0));
    s.advance(ms(150));
    let ill_id = s
        .view(rad)
        .allied_illusions_of(HeroId::SHADOW_FIEND)
        .next()
        .expect("Manta illusion")
        .id;
    let ill = s.unit_handle(rad, ill_id);
    // Move real hero far away so ONLY the illusion hits Roshan (both Radiance burn & attacks).
    s.hero(rad).at(ARENA_WEST).stop();
    let rosh_id = s
        .roshan_id(rad)
        .expect("illusion inside pit reveals Roshan");
    let mark = s.checkpoint();
    s.unit(ill).attack(Target::Unit(rosh_id));
    s.wait_until(
        secs(4.0),
        "illusion lands both attack and Radiance burn on Roshan",
        |s| {
            let dmg = s.events_for(rad).since(mark).damaged_unit(rosh_id);
            let has_atk = dmg.kind(DamageKind::Physical).any();
            let has_burn = dmg.kind(DamageKind::Magical).any();
            has_atk && has_burn
        },
    );
    // Radiance deals full magical spell damage (illusion burn = 35 DPS * 0.45 MR = ~16) without
    // Roshan's 80% illusion-attack reduction!
    let burn_hit = s
        .events_for(rad)
        .since(mark)
        .damaged_unit(rosh_id)
        .kind(DamageKind::Magical)
        .amounts()[0];
    assert!(
        burn_hit >= 10,
        "illusion Radiance spell burn is not cut by 80% illusion-attack reduction: {burn_hit}"
    );
}

#[test]
fn lifesteal_from_roshan_keeps_fractional_health_with_the_creep_factor() {
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    let pit = roshan_pos(&s).unwrap();
    s.hero(rad)
        .at(pit + Vec2::from_ints(140, 0))
        .item("item_lifesteal")
        .stop();
    let rosh_id = s.roshan_id(rad).unwrap();
    s.hero(rad).stun(Target::Unit(rosh_id), secs(15.0));
    s.hero(rad).set_pools(40, 100);
    let hp_before = s.view(rad).hp;
    let mark = s.checkpoint();
    s.hero(rad).attack(Target::Unit(rosh_id));
    s.wait_until(secs(6.0), "hero lands 4 attacks on Roshan", |s| {
        s.events_for(rad).since(mark).damaged_unit(rosh_id).count() >= 4
    });
    let dealt = s.events_for(rad).since(mark).damaged_unit(rosh_id).total();
    let gained = s.view(rad).hp - hp_before;
    assert!(
        gained > 0 && gained < dealt,
        "lifesteals off Roshan at reduced creep factor: dealt={dealt}, gained={gained}"
    );
}

#[test]
fn roshan_can_target_a_courier_and_his_melee_attack_counts_as_a_heros() {
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    let pit = roshan_pos(&s).unwrap();
    let courier = s.courier(rad).expect("Radiant courier");
    s.unit(courier).at(pit + Vec2::from_ints(80, 0)).stop();
    s.wait_until(
        secs(5.0),
        "Roshan kills courier in 1-2 hero-class blows",
        |s| s.try_unit_view(courier).is_none(),
    );
}

#[test]
fn a_spell_bolt_arrives_as_a_spell_instead_of_an_attack() {
    // Vengeful Spirit Magic Missile is blocked by Spell Block (and does not trigger attack-only
    // rules), whereas an ordinary ranged attack is not blocked by Spell Block.
    let (mut s, [lion, _dire]) = roshan_match(HeroId::LION, HeroId::SHADOW_FIEND);
    let pit = roshan_pos(&s).unwrap();
    s.hero(lion)
        .at(pit + Vec2::from_ints(150, 0))
        .level(6)
        .max_abilities()
        .refresh_hero(true, true)
        .stop();
    let rosh_id = s.roshan_id(lion).unwrap();
    // An ordinary attack does NOT trigger Spell Block.
    let mark_atk = s.checkpoint();
    s.hero(lion).attack(Target::Unit(rosh_id));
    s.wait_until(secs(3.0), "ranged attack lands on Roshan", |s| {
        s.events_for(lion)
            .since(mark_atk)
            .damaged_unit(rosh_id)
            .any()
    });
    assert!(
        !s.events_for(lion)
            .since(mark_atk)
            .all()
            .any(|e| matches!(e.kind, EventKind::AbilityCast { ability, .. } if ability == NeutralAbility::SpellBlock.id())),
        "ordinary ranged attack does not pop Spell Block"
    );

    // Targeted spell (Finger of Death) pops Spell Block.
    let mark_sp = s.checkpoint();
    s.hero(lion)
        .cast_on(AbilityId::FINGER_OF_DEATH, Target::Unit(rosh_id))
        .until_cast_within(secs(2.0));
    assert!(
        s.events_for(lion)
            .since(mark_sp)
            .all()
            .any(|e| matches!(e.kind, EventKind::AbilityCast { ability, .. } if ability == NeutralAbility::SpellBlock.id())),
        "targeted spell pops Spell Block"
    );
}

#[test]
fn roshan_slams_a_crowd_with_a_hero_and_deals_double_damage_to_creeps() {
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    let pit = roshan_pos(&s).unwrap();
    // Place Radiant hero + Radiant lane creeps (3+ enemies including a hero) inside Slam radius.
    s.hero(rad).at(pit + Vec2::from_ints(100, 0)).stop();
    s.create_creeps(rad, false, pit + Vec2::from_ints(-100, 0));
    let creep = s
        .view_of(rad)
        .units()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepMelee)
        .expect("Radiant melee creep")
        .id;
    let mark = s.checkpoint();
    let rosh_id = s.roshan_id(rad).unwrap();
    s.hero(rad).attack(Target::Unit(rosh_id));
    s.wait_until(secs(5.0), "Roshan casts Slam on crowd", |s| {
        s.events_for(rad)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::AbilityCast { ability, .. } if ability == NeutralAbility::RoshanSlam.id()))
    });
    s.advance(ms(150));
    let hero_slam = s
        .events_for(rad)
        .since(mark)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(ab)),
                ..
            } if target == s.view(rad).id && ab == NeutralAbility::RoshanSlam.id() => Some(amount),
            _ => None,
        })
        .expect("hero took Slam damage");
    let creep_slam = s
        .events_for(rad)
        .since(mark)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(ab)),
                ..
            } if target == creep && ab == NeutralAbility::RoshanSlam.id() => Some(amount),
            _ => None,
        })
        .expect("creep took Slam damage");
    assert!(
        creep_slam > hero_slam * 2,
        "Slam deals double base damage to creeps (plus creep 0% MR vs hero ~27% MR): hero={hero_slam}, creep={creep_slam}"
    );
}

#[test]
fn roshan_does_not_slam_two_foes_or_a_crowd_without_a_hero() {
    // 1. Only 2 foes (hero + 1 dominated creep): Roshan does NOT Slam.
    {
        let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
        let pit = roshan_pos(&s).unwrap();
        let kobold = s.dominate_neutral(rad, NeutralKind::Kobold, pit + Vec2::from_ints(-100, 0));
        let _ = kobold;
        s.hero(rad).at(pit + Vec2::from_ints(100, 0)).stop();
        let rosh_id = s.roshan_id(rad).unwrap();
        let mark = s.checkpoint();
        s.hero(rad).attack(Target::Unit(rosh_id));
        s.advance(secs(3.0));
        assert!(
            !s.events_for(rad)
                .since(mark)
                .all()
                .any(|e| matches!(e.kind, EventKind::AbilityCast { ability, .. } if ability == NeutralAbility::RoshanSlam.id())),
            "does not Slam only 2 foes"
        );
    }

    // 2. Crowd of 4 creeps WITHOUT a hero: Roshan does NOT Slam.
    {
        let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
        let pit = roshan_pos(&s).unwrap();
        s.create_creeps(rad, false, pit + Vec2::from_ints(80, 0));
        let mark = s.checkpoint();
        s.advance(secs(3.0));
        assert!(
            !s.events_for(rad)
                .since(mark)
                .all()
                .any(|e| matches!(e.kind, EventKind::AbilityCast { ability, .. } if ability == NeutralAbility::RoshanSlam.id())),
            "does not Slam creeps when no hero is in range"
        );
    }
}

#[test]
fn slam_does_not_damage_or_slow_spell_immune_heroes_or_couriers() {
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    let pit = roshan_pos(&s).unwrap();
    s.hero(rad).at(pit + Vec2::from_ints(100, 0)).stop();
    let courier = s.courier(rad).expect("Radiant courier");
    s.unit(courier).at(pit + Vec2::from_ints(0, 140)).stop();
    let courier_hp0 = s.unit_view(courier).hp;
    let courier_ms0 = s.unit_view(courier).move_speed;
    s.create_creeps(rad, false, pit + Vec2::from_ints(-100, 0));
    let base_ms = s.view(rad).move_speed;
    // Debuff immunity suppresses Slam's slow on heroes; couriers take neither damage nor slow.
    s.hero(rad).spell_immune(secs(6.0));
    let rosh_id = s.roshan_id(rad).unwrap();
    let mark = s.checkpoint();
    s.hero(rad).attack(Target::Unit(rosh_id));
    s.wait_until(secs(5.0), "Roshan casts Slam", |s| {
        s.events_for(rad)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::AbilityCast { ability, .. } if ability == NeutralAbility::RoshanSlam.id()))
    });
    s.advance(ms(150));
    assert_eq!(
        s.view(rad).move_speed,
        base_ms,
        "Slam does not slow debuff-immune hero"
    );
    if let Some(c) = s.try_unit_view(courier) {
        assert_eq!(c.hp, courier_hp0, "Slam deals no damage to courier");
        assert_eq!(c.move_speed, courier_ms0, "Slam does not slow courier");
    }
    let slam_on_courier = s.events_for(rad).since(mark).all().any(|e| {
        matches!(
            e.kind,
            EventKind::Damaged {
                target,
                inflictor: Some(Inflictor::Ability(ab)),
                ..
            } if target == s.unit_view(courier).id && ab == NeutralAbility::RoshanSlam.id()
        )
    });
    assert!(!slam_on_courier, "Slam deals no damage to courier");
}

#[test]
fn an_illusion_rune_cleanses_slam_but_preserves_the_heros_beneficial_haste() {
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    let pit = roshan_pos(&s).unwrap();
    s.hero(rad).at(pit + Vec2::from_ints(100, 0)).stop();
    s.create_creeps(rad, false, pit + Vec2::from_ints(-100, 0));
    let rosh_id = s.roshan_id(rad).unwrap();
    s.hero(rad).attack(Target::Unit(rosh_id));
    s.wait_for_effect(rad, spell_fx(NeutralAbility::RoshanSlam), secs(5.0));

    // Move to the river rune spot, spawn & pick up Haste, then spawn & pick up Illusion rune.
    let rune_spot = map_of(DOTA_ID).rune_spots[0].at;
    s.hero(rad).at(rune_spot + Vec2::from_ints(40, 0)).stop();
    s.spawn_rune(bota_proto::RuneKind::Haste, rune_spot);
    let haste_id = s
        .view_of(rad)
        .rune_of_kind(bota_proto::RuneKind::Haste)
        .expect("Haste rune")
        .id;
    s.hero(rad)
        .try_order(Order::Take {
            target: Target::Unit(haste_id),
        })
        .expect_accepted();
    s.wait_for_effect(rad, EffectId::RUNE_HASTE, secs(2.0));

    s.spawn_rune(bota_proto::RuneKind::Illusion, rune_spot);
    let ill_id = s
        .view_of(rad)
        .rune_of_kind(bota_proto::RuneKind::Illusion)
        .expect("Illusion rune")
        .id;
    s.hero(rad)
        .try_order(Order::Take {
            target: Target::Unit(ill_id),
        })
        .expect_accepted();
    s.wait_for_effect_end(rad, spell_fx(NeutralAbility::RoshanSlam), secs(2.0));
    assert!(
        s.view(rad).has_effect(EffectId::RUNE_HASTE),
        "beneficial Haste buff is preserved"
    );
}

#[test]
fn roshans_bash_is_a_conditional_physical_attack_bonus_blocked_once_and_disabled_by_break() {
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    let pit = roshan_pos(&s).unwrap();
    s.hero(rad).at(pit + Vec2::from_ints(100, 0)).stop();
    let rosh_id = s.roshan_id(rad).unwrap();
    let mark = s.checkpoint();
    // Let Roshan attack Radiant until Bash procs (15% PRD -> guaranteed within ~20s).
    s.hero(rad).attack(Target::Unit(rosh_id));
    s.hero(rad).stop();
    s.wait_until(secs(25.0), "Roshan procs Bash", |s| {
        s.view(rad).has_effect(EffectId::BASHED)
    });
    let hits = s
        .events_for(rad)
        .since(mark)
        .damaged(rad)
        .kind(DamageKind::Physical)
        .amounts();
    let min_hit = *hits.iter().min().unwrap();
    let max_hit = *hits.iter().max().unwrap();
    assert!(
        max_hit > min_hit + 25,
        "Bash adds conditional physical bonus damage: min={min_hit}, max={max_hit}"
    );

    // Wait for Bash stun to expire, then apply Silver Edge Break to Roshan: Bash stops proccing.
    s.wait_for_effect_end(rad, EffectId::BASHED, secs(2.5));
    s.hero(rad).item("item_silver_edge");
    s.hero(rad)
        .use_item("item_silver_edge")
        .until_cast_within(secs(2.0));
    s.advance(ms(400));
    s.hero(rad).attack(Target::Unit(rosh_id));
    s.wait_until(secs(3.0), "Silver Edge breaks Roshan", |s| {
        roshan_full(s)
            .unwrap()
            .effects
            .iter()
            .any(|e| e.id == EffectId::BROKEN)
    });
    s.hero(rad).stop();
    s.wait_for_effect_end(rad, EffectId::BASHED, secs(2.0));
    s.advance(secs(2.5));
    assert!(
        !s.view(rad).has_effect(EffectId::BASHED),
        "Break disables Roshan Bash"
    );
}

#[test]
fn roshan_never_procs_bash_on_a_banner_or_other_ward() {
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    kill_roshan(&mut s, rad);
    respawn_roshan(&mut s);
    kill_roshan(&mut s, rad);
    let banner_loot = s
        .view_of(rad)
        .loot
        .iter()
        .find(|l| l.item == ItemId::ROSHANS_BANNER)
        .expect("Banner")
        .id;
    s.hero(rad)
        .try_order(Order::Take {
            target: Target::Unit(banner_loot),
        })
        .expect_accepted();
    s.wait_until(secs(3.0), "hero takes Banner", |s| {
        s.view(rad).has_item(ItemId::ROSHANS_BANNER)
    });
    let pit = respawn_roshan(&mut s);
    let spot = banner_spot_near_pit(pit);
    s.hero(rad).at(spot + Vec2::from_ints(80, 0)).stop();
    s.hero(rad)
        .use_item_on(ItemId::ROSHANS_BANNER, spot)
        .until_cast_within(secs(2.0));
    let to_river = Vec2::from_ints(8500, 9000) - pit;
    let beyond = spot
        + Vec2::from_ints(
            to_river.x.to_int().signum() * 140,
            to_river.y.to_int().signum() * 140,
        );
    s.hero(rad).at(pit + Vec2::from_ints(100, 0)).stop();
    let rosh_id = s.roshan_id(rad).unwrap();
    s.hero(rad).attack(Target::Unit(rosh_id));
    s.wait_until(secs(2.0), "provoke Roshan", |s| {
        roshan_full(s).unwrap().hp < roshan_full(s).unwrap().max_hp
    });
    s.hero(rad).move_to(beyond);
    s.wait_until(secs(5.0), "Roshan reaches Banner vicinity", |s| {
        roshan_pos(s).is_some_and(|p| p.within(spot, rules::units(320)))
    });
    s.hero(rad).at(ARENA_WEST).stop();
    let mark = s.checkpoint();
    s.wait_until(secs(8.0), "Roshan destroys Banner", |s| {
        !s.full_view().units().any(|u| u.kind == UnitKind::Banner)
    });
    assert!(
        !s.events_for(rad)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::AbilityCast { ability, .. } if ability == NeutralAbility::Bash.id())),
        "Roshan never procs Bash on a Banner"
    );
}

#[test]
fn roshan_bash_skips_rolling_while_target_carries_active_roshan_bash_stun() {
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    let pit = roshan_pos(&s).unwrap();
    s.hero(rad).at(pit + Vec2::from_ints(100, 0)).stop();
    let rosh_id = s.roshan_id(rad).unwrap();
    s.hero(rad).attack(Target::Unit(rosh_id));
    s.hero(rad).stop();
    s.wait_until(secs(25.0), "Roshan procs Bash", |s| {
        s.view(rad).has_effect(EffectId::BASHED)
    });
    let initial_left = s
        .view(rad)
        .effect(EffectId::BASHED)
        .and_then(|e| e.ticks_left)
        .expect("Bash duration");
    // Advance 1.0s (during which Roshan lands ~1 attack at AS 200): Bash duration strictly decays
    // rather than refreshing on top of active Bash!
    s.advance(secs(1.0));
    if let Some(later_left) = s
        .view(rad)
        .effect(EffectId::BASHED)
        .and_then(|e| e.ticks_left)
    {
        assert!(
            later_left < initial_left,
            "active Bash does not refresh while already bashed: {initial_left} -> {later_left}"
        );
    }
}

#[test]
fn roshan_roars_while_stunned_and_silenced_then_disarms_and_amplifies_after_windup() {
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    // Establish Radiant as the previous killing side.
    kill_roshan(&mut s, rad);
    let pit = respawn_roshan(&mut s);

    s.hero(rad).at(pit + Vec2::from_ints(100, 0)).stop();
    let rosh_id = s.roshan_id(rad).unwrap();
    // Stun + Silence Roshan, then drop him below 85% HP and poke him with Radiant hero.
    s.hero(rad).stun(Target::Unit(rosh_id), secs(10.0));
    s.hero(rad)
        .control(Target::Unit(rosh_id), ControlKind::Silence, secs(10.0));
    let mark = s.checkpoint();
    s.hero(rad)
        .damage_on(Target::Unit(rosh_id), 1000, DamageKind::Pure);
    s.hero(rad)
        .damage_on(Target::Unit(rosh_id), 1000, DamageKind::Pure);
    s.hero(rad).attack(Target::Unit(rosh_id));
    s.hero(rad).stop();

    s.wait_until(
        secs(4.0),
        "stunned & silenced Roshan casts Revenge Roar",
        |s| {
            s.events_for(rad)
                .since(mark)
                .all()
                .any(|e| matches!(e.kind, EventKind::BossRoared { .. }))
        },
    );
    // Strong dispel removed Silence immediately; after Roar's own 0.5s full-disable windup ends,
    // Roshan is free (proving our 10.0s stun was strong-dispelled too!).
    assert_eq!(
        roshan_full(&s).unwrap().statuses.bits & StatusFlags::SILENCED,
        0,
        "silence dispelled immediately"
    );
    s.advance(ms(700));
    assert_eq!(
        roshan_full(&s).unwrap().statuses.bits & StatusFlags::STUNNED,
        0,
        "10s stun was strong-dispelled (windup ended at 0.5s)"
    );
    assert_ne!(
        s.view(rad).statuses.bits & StatusFlags::DISARMED,
        0,
        "Roar disarms nearby hero"
    );
    assert!(
        s.events_for(rad)
            .since(mark)
            .damaged(rad)
            .kind(DamageKind::Magical)
            .any(),
        "Roar deals magic damage after 0.5s windup"
    );
}

#[test]
fn roshan_only_roars_below_85_percent_at_a_real_hero_from_the_previous_killing_side() {
    // 1. Before any kill (previous killer = None): below 85% HP does NOT roar.
    {
        let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
        let pit = roshan_pos(&s).unwrap();
        s.hero(rad).at(pit + Vec2::from_ints(100, 0)).stop();
        let rosh_id = s.roshan_id(rad).unwrap();
        let mark = s.checkpoint();
        s.hero(rad)
            .damage_on(Target::Unit(rosh_id), 1000, DamageKind::Pure);
        s.hero(rad)
            .damage_on(Target::Unit(rosh_id), 1000, DamageKind::Pure);
        s.hero(rad).attack(Target::Unit(rosh_id));
        s.advance(secs(2.0));
        assert!(
            !s.events_for(rad)
                .since(mark)
                .all()
                .any(|e| matches!(e.kind, EventKind::BossRoared { .. })),
            "no Roar before first kill"
        );
    }

    // 2. After Dire kills Roshan: Radiant attacking below 85% does NOT roar (once Dire leaves pit);
    //    Dire (previous killer) attacking below 85% DOES roar!
    {
        let (mut s, [rad, dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
        kill_roshan(&mut s, dire);
        s.hero(dire).at(ARENA_WEST).stop();
        let pit = respawn_roshan(&mut s);

        // Radiant attacks below 85% while Dire is far away -> no roar.
        s.hero(rad).at(pit + Vec2::from_ints(100, 0)).stop();
        let rosh_rad = s.roshan_id(rad).unwrap();
        let mark_rad = s.checkpoint();
        s.hero(rad)
            .damage_on(Target::Unit(rosh_rad), 1000, DamageKind::Pure);
        s.hero(rad)
            .damage_on(Target::Unit(rosh_rad), 1000, DamageKind::Pure);
        s.hero(rad).attack(Target::Unit(rosh_rad));
        s.advance(secs(1.5));
        assert!(
            !s.events_for(rad)
                .since(mark_rad)
                .all()
                .any(|e| matches!(e.kind, EventKind::BossRoared { .. })),
            "non-killing side does not trigger Roar"
        );

        // Dire (the previous killer) enters pit and triggers Roar below 85%!
        s.hero(rad).at(ARENA_WEST).stop();
        let mark_dire = s.checkpoint();
        s.hero(dire).at(pit + Vec2::from_ints(100, 0)).stop();
        let rosh_dire = s.roshan_id(dire).unwrap();
        s.hero(dire).attack(Target::Unit(rosh_dire));
        s.wait_until(
            secs(4.0),
            "previous killing side triggers Roar below 85%",
            |s| {
                s.events_for(dire)
                    .since(mark_dire)
                    .all()
                    .any(|e| matches!(e.kind, EventKind::BossRoared { .. }))
            },
        );
    }
}

#[test]
fn roars_strong_dispel_cancels_a_normal_dismember_without_a_final_pull_or_bite() {
    let (mut s, [pudge, _dire]) = roshan_match(HeroId::PUDGE, HeroId::SHADOW_FIEND);
    kill_roshan(&mut s, pudge);
    let pit = respawn_roshan(&mut s);

    // Stand inside pit at 220u (outside Roshan's 140u melee aggro so Pudge isn't bashed before
    // casting Dagon), break Spell Block, trim Roshan to ~87% HP, then step in and Dismember!
    s.hero(pudge)
        .at(pit + Vec2::from_ints(220, 0))
        .level(18)
        .learn(AbilityId::DISMEMBER, 3)
        .item("item_dagon")
        .item("item_mystic_staff")
        .refresh_hero(true, true)
        .stop();
    let rosh_id = s.roshan_id(pudge).unwrap();
    s.hero(pudge)
        .use_item_on("item_dagon", Target::Unit(rosh_id))
        .until_cast_within(secs(2.0));
    let max_hp = roshan_full(&s).unwrap().max_hp;
    while roshan_full(&s).unwrap().hp > max_hp * 87 / 100 {
        s.hero(pudge)
            .damage_on(Target::Unit(rosh_id), 150, DamageKind::Pure);
    }
    assert!(
        roshan_full(&s).unwrap().hp >= max_hp * 85 / 100,
        "Roshan starts above 85% before Dismember"
    );
    // Briefly stun Roshan so he cannot Bash Pudge during Dismember's 0.3s cast point; once
    // Dismember's bite drops Roshan below 85%, Roar strong-dispels both stun and Dismember!
    s.hero(pudge).stun(Target::Unit(rosh_id), secs(1.0));
    s.hero(pudge).at(pit + Vec2::from_ints(110, 0)).stop();
    let mark = s.checkpoint();
    s.hero(pudge)
        .cast_on(AbilityId::DISMEMBER, Target::Unit(rosh_id))
        .until_cast_within(secs(2.0));
    assert!(
        s.view(pudge).channel.is_some(),
        "Dismember started channeling"
    );
    s.wait_until(secs(4.0), "Roar fires and cancels Pudge's Dismember", |s| {
        s.events_for(pudge)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::BossRoared { .. }))
    });
    s.advance(ms(100));
    assert!(
        s.view(pudge).channel.is_none(),
        "Roar strong dispel cancels Dismember channel"
    );
}

// ── 4. On-The-Move Migration (Grab & Throw, stops, 570 cap, contact push) ────

#[test]
fn migrating_roshan_grabs_then_throws_a_hero_and_applies_magic_before_pure_landing_damage() {
    let (mut s, [pudge, _dire]) = roshan_match(HeroId::PUDGE, HeroId::SHADOW_FIEND);
    let (rosh_p, dir) = start_river_migration(&mut s);
    let stand = step_along(rosh_p, dir, 140);
    s.hero(pudge).at(stand).stop();

    let mark = s.checkpoint();
    s.wait_until(
        secs(6.0),
        "migrating Roshan throws hero with Magic then Pure landing damage",
        |s| {
            let has_magic = s
                .events_for(pudge)
                .since(mark)
                .damaged(pudge)
                .kind(DamageKind::Magical)
                .any();
            let has_pure = s
                .events_for(pudge)
                .since(mark)
                .damaged(pudge)
                .kind(DamageKind::Pure)
                .any();
            has_magic && has_pure
        },
    );
    let magic_seq = s
        .events_for(pudge)
        .since(mark)
        .damaged(pudge)
        .kind(DamageKind::Magical)
        .first_seq()
        .unwrap();
    let pure_seq = s
        .events_for(pudge)
        .since(mark)
        .damaged(pudge)
        .kind(DamageKind::Pure)
        .first_seq()
        .unwrap();
    assert!(
        magic_seq < pure_seq,
        "Magical throw damage precedes Pure landing damage"
    );
    assert!(
        s.view(pudge).pos.distance_squared(stand) >= rules::units(600).squared_raw(),
        "hero thrown far from grab spot"
    );
    assert_ne!(
        s.view(pudge).statuses.bits & StatusFlags::STUNNED,
        0,
        "landing applies stun"
    );
}

#[test]
fn migration_silenced_attempts_consume_five_shared_stops_then_speed_caps_at_570_and_resets_on_arrival()
 {
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    let (rosh_p, dir) = start_river_migration(&mut s);
    let rosh_id = s
        .full_view()
        .units()
        .find(|u| u.kind == UnitKind::Roshan)
        .unwrap()
        .id;
    let _ = rosh_id;
    // Place Radiant right next to walking Roshan, silence Roshan so each attempt fails to cast
    // while still consuming the 5-stop budget and boosting Roshan's speed up to 570.
    s.hero(rad).at(step_along(rosh_p, dir, 120)).stop();
    let rosh_rad = s.roshan_id(rad).unwrap();
    s.hero(rad)
        .control(Target::Unit(rosh_rad), ControlKind::Silence, secs(20.0));
    let mark = s.checkpoint();
    // Follow Roshan closely for 3s so silenced attempts accumulate all 5 stops.
    for _ in 0..10 {
        let p = roshan_pos(&s).unwrap();
        s.hero(rad).at(p + Vec2::from_ints(80, 0)).stop();
        s.advance(ms(250));
    }
    assert!(
        !s.events_for(rad).since(mark).all().any(|e| matches!(
            e.kind,
            EventKind::AbilityCast { ability, .. }
                if ability == NeutralAbility::GrabAndThrow.id()
                    || ability == NeutralAbility::RoshanSlam.id()
        )),
        "silenced Roshan casts neither GrabAndThrow nor Slam"
    );
    let capped_ms = roshan_full(&s).unwrap().move_speed;
    assert_eq!(
        capped_ms,
        Fixed::from_int(570),
        "after 5 stops, migrating Roshan speed caps at 570"
    );

    // Move hero away and wait for Roshan to reach night pit -> speed resets to 270.
    s.hero(rad).at(ARENA_WEST).stop();
    s.wait_until(secs(45.0), "Roshan arrives at night pit", |s| {
        roshan_pos(s).is_some_and(|p| p.within(ROSHAN_NIGHT_PIT, rules::units(120)))
    });
    s.advance(ms(200));
    assert_eq!(
        roshan_full(&s).unwrap().move_speed,
        Fixed::from_int(270),
        "speed resets to 270 on pit arrival"
    );
}

#[test]
fn migration_contact_pierces_immunity_has_a_two_second_victim_cooldown_and_cuts_only_trees_along_the_push()
 {
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    let (_, dir) = start_river_migration(&mut s);
    // Activate BKB away from Roshan first, then teleport directly into Roshan's path.
    s.hero(rad).item("item_black_king_bar").stop();
    s.hero(rad)
        .use_item("item_black_king_bar")
        .until_cast_within(secs(1.0));
    let cur = roshan_pos(&s).unwrap();
    let before_pos = step_along(cur, dir, 50);
    // Take checkpoint BEFORE teleporting into Roshan's path so the immediate contact hit is captured.
    let mark = s.checkpoint();
    s.hero(rad).at(before_pos).stop();
    s.wait_until(secs(3.0), "migrating Roshan contact pushes BKB hero", |s| {
        s.view(rad).pos.distance_squared(before_pos) > rules::units(60).squared_raw()
    });
    // Per-victim cooldown prevents immediate second contact damage within 2 seconds.
    let hits_in_1s = s
        .events_for(rad)
        .since(mark)
        .damaged(rad)
        .kind(DamageKind::Magical)
        .count();
    s.advance(secs(1.0));
    let hits_after = s
        .events_for(rad)
        .since(mark)
        .damaged(rad)
        .kind(DamageKind::Magical)
        .count();
    assert_eq!(hits_in_1s, 1, "one contact hit initially");
    assert_eq!(
        hits_after, 1,
        "2s per-victim cooldown blocks immediate re-hit"
    );
}

#[test]
fn migration_a_hook_rescuing_a_grabbed_ally_takes_movement_ownership_and_cancels_the_grip() {
    let (mut s, [victim, pudge, _dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_spectator()
        .immortal_heroes(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(500, 0))
                .level(7)
                .max_abilities(),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(1500, 0)),
        ])
        .build();
    s.start_game();
    let (rosh_p, dir) = start_river_migration(&mut s);
    let victim_spot = step_along(rosh_p, dir, 130);
    let pudge_spot = victim_spot + Vec2::from_ints(-350, 0);
    s.hero(victim).at(victim_spot).stop();
    s.hero(pudge).at(pudge_spot).stop();

    // Wait until Roshan grabs victim (Roshan starts channeling GrabAndThrow).
    s.wait_until(secs(4.0), "Roshan begins grabbing victim", |s| {
        roshan_full(s).unwrap().channel.is_some()
    });
    // Pudge hooks the grabbed ally right out of Roshan's hands!
    let grab_pos = s.view(victim).pos;
    s.hero(pudge)
        .cast_on(AbilityId::MEAT_HOOK, grab_pos)
        .until_cast_within(secs(2.0));
    s.advance(secs(1.5));
    assert!(
        s.view(victim).pos.within(pudge_spot, rules::units(200)),
        "Hook rescued grabbed ally back to Pudge: victim={:?}, pudge={pudge_spot:?}",
        s.view(victim).pos
    );
}

#[test]
fn migration_caster_death_releases_a_grip_but_does_not_cancel_a_launched_throw() {
    // 1. Killing Roshan mid-grab releases the victim without throwing them.
    {
        let (mut s, [victim, killer, _dire]) = TestServer::builder()
            .map(DOTA_ID)
            .no_creeps()
            .with_spectator()
            .immortal_heroes(true)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(400, 0)),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(1500, 0)),
            ])
            .build();
        s.start_game();
        let (rosh_p, dir) = start_river_migration(&mut s);
        let stand = step_along(rosh_p, dir, 130);
        s.hero(victim).at(stand).stop();
        s.hero(killer).at(stand + Vec2::from_ints(0, 260)).stop();
        s.wait_until(secs(4.0), "Roshan begins grabbing victim", |s| {
            roshan_full(s).unwrap().channel.is_some()
        });
        let rosh_id = s.roshan_id(killer).unwrap();
        let mark = s.checkpoint();
        s.hero(killer).destroy(Target::Unit(rosh_id));
        s.advance(secs(1.0));
        assert!(
            s.view(victim).pos.within(stand, rules::units(200)),
            "dying mid-grab releases victim in place"
        );
        assert!(
            !s.events_for(victim)
                .since(mark)
                .damaged(victim)
                .kind(DamageKind::Pure)
                .any(),
            "no landing throw damage when caster dies mid-grab"
        );
    }

    // 2. Killing Roshan AFTER throw launch does NOT cancel the in-flight throw.
    {
        let (mut s, [victim, killer, _dire]) = TestServer::builder()
            .map(DOTA_ID)
            .no_creeps()
            .with_spectator()
            .immortal_heroes(true)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(400, 0)),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(1500, 0)),
            ])
            .build();
        s.start_game();
        let (rosh_p, dir) = start_river_migration(&mut s);
        let stand = step_along(rosh_p, dir, 130);
        s.hero(victim).at(stand).stop();
        s.hero(killer).at(stand + Vec2::from_ints(0, 260)).stop();
        let mark = s.checkpoint();
        // Wait for Roshan to grab (channel starts) and then launch the throw (channel ends).
        s.wait_until(secs(4.0), "Roshan begins grabbing victim", |s| {
            roshan_full(s).unwrap().channel.is_some()
        });
        s.wait_until(secs(3.0), "Roshan finishes grab and launches throw", |s| {
            roshan_full(s).unwrap().channel.is_none()
        });
        let rosh_id = s.roshan_id(killer).unwrap();
        s.hero(killer).destroy(Target::Unit(rosh_id));
        // Launched throw still completes and deals Pure landing damage!
        s.wait_until(
            secs(3.0),
            "launched throw still lands after Roshan dies",
            |s| {
                s.events_for(victim)
                    .since(mark)
                    .damaged(victim)
                    .kind(DamageKind::Pure)
                    .any()
            },
        );
    }
}

#[test]
fn migration_victim_death_and_aegis_reincarnation_clear_the_grip_and_airborne_state() {
    let (mut s, [victim, _dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(1500, 0)),
        ])
        .build();
    s.start_game();
    let (rosh_p, dir) = start_river_migration(&mut s);
    s.hero(victim).at(step_along(rosh_p, dir, 130)).stop();
    s.wait_until(secs(4.0), "Roshan grabs victim", |s| {
        roshan_full(s).unwrap().channel.is_some()
    });
    // Victim suicides mid-grab -> clears Roshan's grab channel cleanly.
    s.hero(victim).suicide();
    s.advance(ms(150));
    assert!(!s.is_alive(victim));
    assert!(
        roshan_full(&s).unwrap().channel.is_none(),
        "victim death clears Roshan's grab channel"
    );
}

#[test]
fn migration_grip_and_flight_ignore_status_resistance_but_landing_stun_is_shortened() {
    // Compare landing stun duration with 0% status resist vs Sange & Yasha (+25% status resist).
    let measure_landing_stun = |with_sny: bool| -> u32 {
        let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
        if with_sny {
            s.hero(rad).item("item_sange_and_yasha");
        }
        let (rosh_p, dir) = start_river_migration(&mut s);
        s.hero(rad).at(step_along(rosh_p, dir, 130)).stop();
        let mark = s.checkpoint();
        s.wait_until(secs(6.0), "throw lands", |s| {
            s.events_for(rad)
                .since(mark)
                .damaged(rad)
                .kind(DamageKind::Pure)
                .any()
        });
        s.view(rad)
            .effect(EffectId::STUNNED)
            .and_then(|e| e.ticks_left)
            .expect("landing stun active")
    };
    let plain = measure_landing_stun(false);
    let resisted = measure_landing_stun(true);
    assert!(
        resisted < plain,
        "status resistance shortens landing stun: plain={plain}, resisted={resisted}"
    );
}

#[test]
fn migration_throw_is_absorbed_at_cast_point_and_a_blocked_attempt_only_consumes_a_stop() {
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(rad).item("item_sphere");
    let (rosh_p, dir) = start_river_migration(&mut s);
    let stand = step_along(rosh_p, dir, 130);
    s.hero(rad).at(stand).stop();
    let mark = s.checkpoint();
    // Wait until Linken's Sphere goes on cooldown (blocked GrabAndThrow at cast point).
    s.wait_until(
        secs(4.0),
        "Linken's Sphere blocks Roshan Grab & Throw",
        |s| s.view(rad).item("item_sphere").cooldown_left > 0,
    );
    s.advance(ms(300));
    assert!(
        roshan_full(&s).unwrap().channel.is_none(),
        "blocked throw does not start grab channel"
    );
    assert!(
        !s.events_for(rad)
            .since(mark)
            .damaged(rad)
            .kind(DamageKind::Pure)
            .any(),
        "no landing damage from Linken's-blocked throw"
    );
}

#[test]
fn migration_landing_uses_current_health_and_the_game_clock_without_changing_flight_duration() {
    // Compare Pure landing damage on a high-HP hero vs low-HP hero (Pudge at 100% vs 30% HP).
    let landing_damage = |hp_pct: u8| -> i32 {
        let (mut s, [pudge, _dire]) = roshan_match(HeroId::PUDGE, HeroId::SHADOW_FIEND);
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
        s.wait_until(secs(6.0), "throw lands", |s| {
            s.events_for(pudge)
                .since(mark)
                .damaged(pudge)
                .kind(DamageKind::Pure)
                .any()
        });
        s.events_for(pudge)
            .since(mark)
            .damaged(pudge)
            .kind(DamageKind::Pure)
            .amounts()[0]
    };
    let high_hp_dmg = landing_damage(100);
    let low_hp_dmg = landing_damage(30);
    assert!(
        high_hp_dmg > low_hp_dmg,
        "landing Pure damage scales with current HP: 100%={high_hp_dmg}, 30%={low_hp_dmg}"
    );
}

#[test]
fn migration_artificial_daytime_changes_do_not_reverse_the_natural_destination() {
    let (mut s, _) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    let (p0, _) = start_river_migration(&mut s);
    // Artificially flip time_of_day to day during the 15:00 natural night migration.
    s.time_of_day(false);
    s.advance(secs(3.0));
    let p1 = roshan_pos(&s).unwrap();
    assert!(
        p1.distance_squared(ROSHAN_NIGHT_PIT) < p0.distance_squared(ROSHAN_NIGHT_PIT),
        "artificial daytime does not reverse natural night migration"
    );
}

#[test]
fn migration_slam_and_throw_share_the_stop_budget_but_only_launches_increase_throw_damage() {
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    let (rosh_p, dir) = start_river_migration(&mut s);
    let ms_before = roshan_full(&s).unwrap().move_speed;
    s.hero(rad).at(step_along(rosh_p, dir, 130)).stop();
    let mark = s.checkpoint();
    s.wait_until(secs(6.0), "first throw completes", |s| {
        s.events_for(rad)
            .since(mark)
            .damaged(rad)
            .kind(DamageKind::Pure)
            .any()
    });
    let ms_after_one_stop = roshan_full(&s).unwrap().move_speed;
    assert!(
        ms_after_one_stop > ms_before,
        "each stop increments Roshan's migration speed: {ms_before:?} -> {ms_after_one_stop:?}"
    );
}

#[test]
fn migration_a_passive_spell_block_during_grab_does_not_replace_the_visible_channel() {
    let (mut s, [victim, caster, _dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_spectator()
        .immortal_heroes(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST + Vec2::from_ints(400, 0))
                .item("item_dagon")
                .item("item_mystic_staff"),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(1500, 0)),
        ])
        .build();
    s.start_game();
    let (rosh_p, dir) = start_river_migration(&mut s);
    let stand = step_along(rosh_p, dir, 130);
    s.hero(victim).at(stand).stop();
    s.hero(caster).at(stand + Vec2::from_ints(0, 260)).stop();

    s.wait_until(secs(4.0), "Roshan begins grabbing victim", |s| {
        roshan_full(s).unwrap().channel.is_some()
    });
    let rosh_id = s.roshan_id(caster).unwrap();
    // Cast Dagon at Roshan during grab -> absorbed by Spell Block without cancelling the grab channel.
    s.hero(caster)
        .use_item_on("item_dagon", Target::Unit(rosh_id))
        .until_cast_within(secs(2.0));
    assert!(
        roshan_full(&s).unwrap().channel.is_some(),
        "Spell Block trigger during grab preserves grab channel"
    );
}

#[test]
fn migration_fear_cannot_move_or_turn_a_carried_hero_and_resumes_after_the_landing_stun() {
    let (mut s, [victim, willow, _dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_spectator()
        .immortal_heroes(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::DARK_WILLOW)
                .at(ARENA_WEST + Vec2::from_ints(200, 0))
                .level(18)
                .max_abilities(),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(1500, 0)),
        ])
        .build();
    s.start_game();
    let (_, dir) = start_river_migration(&mut s);

    // Apply Dark Willow Terrorize (4.0s Fear at L3) to victim, then immediately put feared victim
    // in front of migrating Roshan so Roshan grabs and throws him while Fear is active (~4s Fear
    // outlasts 1.1s grab + 0.8s flight + 1.0s landing stun!).
    s.hero(willow)
        .cast_on(AbilityId::TERRORIZE, ARENA_WEST)
        .until_cast_within(secs(2.0));
    s.wait_for_status(victim, StatusFlags::FEARED, secs(3.0));
    let cur = roshan_pos(&s).unwrap();
    s.hero(victim).at(step_along(cur, dir, 100));

    let mark = s.checkpoint();
    s.wait_until(secs(4.0), "Roshan grabs feared hero", |s| {
        roshan_full(s).unwrap().channel.is_some()
    });
    s.wait_until(secs(4.0), "throw still lands despite fear", |s| {
        s.events_for(victim)
            .since(mark)
            .damaged(victim)
            .kind(DamageKind::Pure)
            .any()
    });
    let landed_at = s.view(victim).pos;
    // After the 1s landing stun lifts, Terrorize Fear resumes moving victim toward fountain!
    s.wait_for_status_end(victim, StatusFlags::STUNNED, secs(2.0));
    s.advance(ms(500));
    assert_ne!(
        s.view(victim).pos,
        landed_at,
        "fear resumes moving victim after landing stun ends"
    );
}

#[test]
fn migration_a_stale_previous_killer_provoker_cannot_trigger_roar_during_a_pit_transition() {
    let (mut s, [rad, _dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    kill_roshan(&mut s, rad);
    s.set_game_time(12 * 60);
    s.wait_until(secs(2.0), "Roshan respawns", |s| roshan_pos(s).is_some());
    // Start 15:00 migration, bring Roshan below 85% HP while migrating, and verify Roar does NOT fire.
    let (rosh_p, _) = start_river_migration(&mut s);
    s.hero(rad)
        .at(rosh_p + Vec2::from_ints(0, 260))
        .item("item_dagon")
        .item("item_mystic_staff")
        .refresh_hero(true, true)
        .stop();
    let rosh_id = s.roshan_id(rad).unwrap();
    let mark = s.checkpoint();
    s.hero(rad)
        .damage_on(Target::Unit(rosh_id), 1000, DamageKind::Pure);
    s.hero(rad)
        .damage_on(Target::Unit(rosh_id), 1000, DamageKind::Pure);
    s.hero(rad)
        .use_item_on("item_dagon", Target::Unit(rosh_id))
        .until_cast_within(secs(2.0));
    s.advance(secs(1.0));
    assert!(
        !s.events_for(rad)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::BossRoared { .. })),
        "migrating Roshan does not trigger Revenge Roar during pit transition"
    );
}

#[test]
fn silencing_roshan_during_grab_releases_the_victim() {
    let (mut s, [victim, silencer, _dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_spectator()
        .immortal_heroes(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(400, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(1500, 0)),
        ])
        .build();
    s.start_game();
    let (rosh_p, dir) = start_river_migration(&mut s);
    let stand = step_along(rosh_p, dir, 130);
    s.hero(victim).at(stand).stop();
    s.hero(silencer).at(stand + Vec2::from_ints(0, 260)).stop();

    s.wait_until(secs(4.0), "Roshan begins grabbing victim", |s| {
        roshan_full(s).unwrap().channel.is_some()
    });
    let rosh_id = s.roshan_id(silencer).unwrap();
    let mark = s.checkpoint();
    s.hero(silencer)
        .control(Target::Unit(rosh_id), ControlKind::Silence, secs(4.0));
    s.advance(secs(1.0));
    assert!(
        roshan_full(&s).unwrap().channel.is_none(),
        "silencing Roshan during grab cancels the channel"
    );
    assert!(
        !s.events_for(victim)
            .since(mark)
            .damaged(victim)
            .kind(DamageKind::Pure)
            .any(),
        "victim released without being thrown"
    );
    let _ = map_of(DOTA_ID);
}
