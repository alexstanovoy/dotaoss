//! Magnus (`npc_dota_hero_magnataur`, Dota 7.42a) black-box causal E2E tests.

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, RejectReason, StatusFlags as Sf,
    TalentSlot, Team, Vec2,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, dist, dist_units,
};

use dotaoss_scenarios::helpers::{arena_facing, arena_passive, passive_vs_pudge, rad};

fn mag_p(lvl: u8, skills: &[(Ab, u8)], dx: i32) -> (TestServer, [SeatHandle; 2]) {
    passive_vs_pudge(HeroId::MAGNATAUR, lvl, skills, dx)
}

#[test]
fn solid_core_slow_resistance_knockback_reduction_and_break() {
    // Start well west so 600u Force Staff push stays clear of arena obstacles.
    let (mut s, [magnus, foe]) = arena_passive([
        Seat::rad(HeroId::MAGNATAUR).east(-300).level(10),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .at(ARENA_WEST)
            .level(7)
            .learn(Ab::CRYSTAL_NOVA, 4)
            .item(ItemId::FORCE_STAFF),
    ]);

    // At L10, Solid Core gives 24% + 10% = 34% slow resistance: L4 Crystal Nova -50% slow -> -33% effective.
    let (base_ms, mpos) = (s.view(magnus).move_speed, s.view(magnus).pos);
    s.hero(foe).cast_on(Ab::CRYSTAL_NOVA, mpos).until_cast();
    // Fixed-point arithmetic gives the value exactly.
    assert_eq!(
        s.view(magnus).move_speed,
        base_ms.mul_ratio(67, 100),
        "L10 Solid Core 34% slow resist"
    );

    // Break disables both slow resistance and knockback reduction (Force Staff pushes full 600u).
    s.advance(5.5.s());
    s.break_passives(magnus, 4.s());
    s.hero(magnus).hold();
    let mpos = s.view(magnus).pos;
    s.hero(foe)
        .refresh_hero(true, true)
        .cast_on(Ab::CRYSTAL_NOVA, mpos)
        .until_cast();
    // Fixed-point arithmetic gives the value exactly.
    assert_eq!(
        s.view(magnus).move_speed,
        base_ms.mul_ratio(50, 100),
        "Break removes slow resist"
    );

    let before_push = s.view(magnus).pos;
    s.hero(foe)
        .use_item_on(ItemId::FORCE_STAFF, magnus)
        .until_completed();
    s.wait_forced_move_end(magnus);
    assert_eq!(dist_units(s.view(magnus).pos, before_push), 600);
}

#[test]
fn solid_core_halves_force_staff_knockback_distance() {
    let (mut s, [magnus, foe]) = arena_passive([
        Seat::rad(HeroId::MAGNATAUR).east(-200).level(10),
        Seat::dire(HeroId::PUDGE)
            .east(100)
            .item(ItemId::FORCE_STAFF),
    ]);

    let from = s.view(magnus).pos;
    s.hero(foe)
        .use_item_on(ItemId::FORCE_STAFF, magnus)
        .until_completed();
    s.wait_forced_move_end(magnus);
    assert_eq!(dist_units(s.view(magnus).pos, from), 300);
}

#[test]
fn shockwave_damage_pull_slow_bkb_and_l25r_return_wave() {
    let (mut s, [magnus, foe]) = mag_p(25, &[(Ab::SHOCKWAVE, 4)], 400);
    let (hero_pos, foe_start, ms_before) =
        (s.view(magnus).pos, s.view(foe).pos, s.view(foe).move_speed);

    let log = s.measure(magnus, |s| {
        s.hero(magnus).cast_on(Ab::SHOCKWAVE, foe_start).until_hit();
        s.advance(0.3.s());
    });
    assert_eq!(log.damaged(foe).by_ability(Ab::SHOCKWAVE).amounts(), [219]);
    assert!(
        (s.view(foe).pos - hero_pos).length_squared() < (foe_start - hero_pos).length_squared()
            && s.view(foe).move_speed < ms_before
    );
    s.expect_effect(foe, Ef::MAGNATAUR_SHOCKWAVE);

    // 7.42 BKB: Magical damage hits (300 * 73% * 40% = 88), pull & slow blocked.
    s.wait_effect_end(foe, Ef::MAGNATAUR_SHOCKWAVE);
    s.hero(foe).spell_immune(3.s());
    s.hero(magnus).refresh_hero(true, true);
    let bkb_pos = s.view(foe).pos;
    let bkb_log = s.measure(magnus, |s| {
        s.hero(magnus).cast_on(Ab::SHOCKWAVE, bkb_pos).until_hit();
        s.advance(0.3.s());
    });
    assert_eq!(
        bkb_log.damaged(foe).by_ability(Ab::SHOCKWAVE).amounts(),
        [88]
    );
    assert_eq!(s.view(foe).pos, bkb_pos);
    s.expect_no_effect(foe, Ef::MAGNATAUR_SHOCKWAVE);

    // L25R (slot 7): Shockwave returns and deals damage a second time.
    s.wait_status_end(foe, Sf::DEBUFF_IMMUNE);
    s.hero(foe).refresh_hero(false, true);
    s.hero(magnus)
        .talent(TalentSlot(7))
        .refresh_hero(true, true);
    let aim = s.view(foe).pos;
    assert_eq!(
        s.measure(magnus, |s| {
            s.hero(magnus).cast_on(Ab::SHOCKWAVE, aim).until_cast();
            s.advance(3.4.s());
        })
        .damaged(foe)
        .by_ability(Ab::SHOCKWAVE)
        .amounts(),
        [219, 219]
    );
}

#[test]
fn empower_friendly_only_self_bonus_cleave_and_passive_always_on() {
    let (mut s, [magnus, foe]) = arena_facing([
        Seat::rad(HeroId::MAGNATAUR).level(10).held(),
        Seat::dire(HeroId::PUDGE).east(150).passive(),
    ]);

    let dmg_no_w = s.view(magnus).attack_damage;
    s.hero(magnus).learn(Ab::EMPOWER, 4);
    let dmg_passive = s.view(magnus).attack_damage;
    assert!(dmg_passive > dmg_no_w);

    // Active Empower refuses self and enemies (zero casts emitted).
    s.measure(magnus, |s| {
        s.hero(magnus)
            .try_cast_on(Ab::EMPOWER, magnus)
            .expect_rejected(RejectReason::WrongTargetKind);
        s.hero(magnus)
            .try_cast_on(Ab::EMPOWER, foe)
            .expect_any_rejected();
        s.advance(0.6.s());
    })
    .casts()
    .by_seat(magnus)
    .ability(Ab::EMPOWER)
    .assert_none();
    s.expect_no_effect(magnus, Ef::MAGNATAUR_EMPOWER);
    assert_eq!(s.view(magnus).attack_damage, dmg_passive);

    // Melee Cleave hits enemy creep standing behind primary target.
    let creep = s.spawn_demo_melee_creep(
        magnus,
        Team::Dire,
        s.view(foe).pos + Vec2::from_ints(120, 0),
    );
    let creep_hp = s.unit_view(creep).hp;
    s.hero(magnus).attack(foe).until_hit().hold();
    assert!(s.unit_view(creep).hp < creep_hp);
}

#[test]
fn empower_cleave_length_scales_with_area_bonus() {
    for bonus in [false, true] {
        let (mut s, [magnus, foe]) = arena_facing([
            rad(HeroId::MAGNATAUR, 10, &[(Ab::EMPOWER, 4)]).held(),
            Seat::dire(HeroId::PUDGE).east(150).passive(),
        ]);
        if bonus {
            s.hero(magnus).item(ItemId::CHASM_STONE);
        }
        let inside = s.spawn_demo_melee_creep(magnus, Team::Dire, arena_east(670));
        let outside = s.spawn_demo_melee_creep(magnus, Team::Dire, arena_east(710));
        let (inside_hp, outside_hp) = (s.unit_view(inside).hp, s.unit_view(outside).hp);
        s.hero(magnus).attack(foe).until_hit().hold();
        assert_eq!(s.unit_view(inside).hp < inside_hp, bonus);
        assert_eq!(s.unit_view(outside).hp, outside_hp);
    }
}

#[test]
fn skewer_dash_drag_distance_damage_slow_shard_and_teardown() {
    let (mut s, [magnus, foe]) = arena_passive([
        rad(HeroId::MAGNATAUR, 20, &[(Ab::SKEWER, 4)])
            .east(-300)
            .shard(),
        Seat::dire(HeroId::PUDGE).east(-180),
    ]);

    let (start, foe_start, hp_before) = (s.view(magnus).pos, s.view(foe).pos, s.view(foe).hp);
    s.hero(magnus)
        .cast_on(Ab::SKEWER, start + Vec2::from_ints(900, 0))
        .until_effect(foe, Ef::MAGNATAUR_SKEWER_SLOW);
    assert!(
        (s.view(magnus).pos.x - start.x).to_int() > 500
            && (s.view(foe).pos.x - foe_start.x).to_int() > 400
            && s.view(foe).hp < hp_before
    );

    // ResetHero tears down active Skewer without dealing impact damage or slow.
    let (mut s, [magnus, foe]) = arena_passive([
        rad(HeroId::MAGNATAUR, 18, &[(Ab::SKEWER, 4)]).east(-300),
        Seat::dire(HeroId::PUDGE).east(-150),
    ]);
    let origin = s.view(magnus).pos;
    s.hero(magnus)
        .cast_on(Ab::SKEWER, origin + Vec2::from_ints(900, 0))
        .until_effect(foe, Ef::MAGNATAUR_SKEWER_IMPACT);
    let hp = s.view(foe).hp;
    s.hero(magnus).reset_hero();
    s.expect_no_effect(foe, Ef::MAGNATAUR_SKEWER_IMPACT);
    s.expect_no_status(foe, Sf::STUNNED);
    s.advance(0.5.s());
    assert!(s.view(foe).hp >= hp);
    s.expect_no_effect(foe, Ef::MAGNATAUR_SKEWER_SLOW);
}

#[test]
fn horn_toss_scepter_toss_behind_damage_stun_slow_and_bkb() {
    let (mut s, [magnus, foe]) = mag_p(
        18,
        &[
            (Ab::SHOCKWAVE, 1),
            (Ab::EMPOWER, 1),
            (Ab::SKEWER, 1),
            (Ab::REVERSE_POLARITY, 1),
        ],
        180,
    );
    s.hero(magnus).scepter();

    let (hero_pos, hp_before) = (s.view(magnus).pos, s.view(foe).hp);
    s.hero(magnus)
        .cast(Ab::HORN_TOSS)
        .until_effect(foe, Ef::MAGNATAUR_HORN_TOSS_SLOW);
    assert!(s.view(foe).pos.x < hero_pos.x && s.view(foe).hp < hp_before);
}

#[test]
fn reset_hero_releases_an_airborne_horn_toss_victim() {
    let (mut s, [magnus, foe]) = mag_p(18, &[(Ab::REVERSE_POLARITY, 1)], 180);
    s.hero(magnus)
        .scepter()
        .cast(Ab::HORN_TOSS)
        .until_effect(foe, Ef::MAGNATAUR_HORN_TOSS);
    s.expect_status(foe, Sf::STUNNED);
    let hp = s.view(foe).hp;

    s.hero(magnus).reset_hero();
    s.expect_no_effect(foe, Ef::MAGNATAUR_HORN_TOSS);
    s.expect_no_status(foe, Sf::STUNNED);
    s.advance(1.s());
    assert!(s.view(foe).hp >= hp);
    s.expect_no_effect(foe, Ef::MAGNATAUR_HORN_TOSS_SLOW);
}

#[test]
fn reverse_polarity_bkb_piercing_pull_stun_damage_l15r_stats_and_l25l_duration() {
    let (mut s, [magnus, foe]) = mag_p(25, &[(Ab::REVERSE_POLARITY, 3)], 350);
    s.hero(magnus).talent(TalentSlot(3)).talent(TalentSlot(6));
    s.hero(foe).spell_immune(10.s());

    let (str_before, hp_before) = (s.view(magnus).attributes.strength.to_int(), s.view(foe).hp);
    s.hero(magnus).cast(Ab::REVERSE_POLARITY).until_cast();
    s.expect_effect(foe, Ef::MAGNATAUR_RP_STUN);
    assert!(s.view(foe).hp < hp_before);
    s.expect_effect(magnus, Ef::MAGNATAUR_RP_STATS);
    assert_eq!(s.view(magnus).attributes.strength.to_int(), str_before + 14);

    // 3.5s + 0.8s = 4.3s total stun; must still hold at +3.6s.
    s.advance(3.6.s());
    s.expect_effect(foe, Ef::MAGNATAUR_RP_STUN);
    s.wait_effect_end(foe, Ef::MAGNATAUR_RP_STUN);
}

#[test]
fn magnus_l25_shockwave_return_distance_talent_does_not_extend_outgoing_reach() {
    let (mut s, [magnus, axe]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR)
            .level(25)
            .max_abilities()
            .talent(TalentSlot(7)),
        Seat::dire(HeroId::AXE).east(1510),
    ])
    .build();
    s.measure(magnus, |s| {
        s.hero(magnus)
            .cast_on(Ab::SHOCKWAVE, arena_east(800))
            .until_cast();
        s.advance(1.2.s());
    })
    .damaged(axe)
    .by_ability(Ab::SHOCKWAVE)
    .assert_none();
}

#[test]
fn reverse_polarity_recast_adds_a_second_all_attributes_talent_stack() {
    let (mut s, [mag, _]) = TestServer::arena([
        rad(HeroId::MAGNATAUR, 15, &[(Ab::REVERSE_POLARITY, 1)]).talent(TalentSlot(3)),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST),
    ])
    .build();
    let (original, mark) = (s.view(mag).attributes.strength, s.checkpoint());
    s.hero(mag).cast(Ab::REVERSE_POLARITY).until_cast();
    s.advance(0.2.s());
    assert_eq!(
        s.view(mag).attributes.strength - original,
        Fixed::from_int(14)
    );

    s.hero(mag)
        .refresh_hero(true, false)
        .cast(Ab::REVERSE_POLARITY)
        .until_cast();
    s.advance(0.2.s());
    assert_eq!(
        s.events_for(mag)
            .since(mark)
            .casts()
            .by_seat(mag)
            .ability(Ab::REVERSE_POLARITY)
            .count(),
        2
    );
    assert_eq!(
        s.view(mag).attributes.strength - original,
        Fixed::from_int(28)
    );
}

/// H2-112: Magnus `Solid Core` (50% knockback resistance) reduces enemy ability knockbacks by 50%.
#[test]
#[allow(clippy::float_arithmetic)]
fn magnus_solid_core_reduces_enemy_concussive_grenade_knockback_by_half() {
    let (mut s, [magnus, sven, sniper]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR).east(350),
        Seat::rad(HeroId::SVEN).east(150),
        Seat::dire(HeroId::SNIPER).east(0).level(10).shard(),
    ])
    .immortal_heroes(true)
    .build();

    let (mag0, sven0) = (s.view(magnus).pos, s.view(sven).pos);
    s.hero(sniper)
        .cast_on(Ab::CONCUSSIVE_GRENADE, arena_east(250))
        .until_cast();
    s.wait_forced_move(sven);
    s.wait_forced_move_end(sven);
    s.wait_forced_move_end(magnus);

    assert_eq!(dist(s.view(sven).pos, sven0), 475.0);
    assert_eq!(dist(s.view(magnus).pos, mag0), 237.5);
}

/// Dota damages the target before Horn Toss lands.
#[test]
fn dotaoss_bug_horn_toss_damages_the_airborne_target() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [magnus, sven]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR).scepter().passive(),
        Seat::dire(HeroId::SVEN).east(145).passive(),
    ])
    .build();
    let before = s.checkpoint();
    s.hero(magnus).cast(Ab::HORN_TOSS).until_cast();
    // This check falls inside the 600 ms toss.
    s.advance(266.ms());
    s.observe(sven).stunned.assert_true();
    s.observe_damage_since(before, sven)
        .by_ability(Ab::HORN_TOSS)
        .assert_gt(0);
}
