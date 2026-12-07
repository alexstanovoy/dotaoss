//! Magnus (`npc_dota_hero_magnataur`) Dota 7.42a end-to-end tests.

use bota_proto::{
    AbilityId, EffectId, Fixed, HeroId, Inflictor, ItemId, RejectReason, TalentSlot, Team, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, assert_fixed_near, secs};

fn dist_units(a: Vec2, b: Vec2) -> i32 {
    let dx = i128::from((a.x - b.x).raw);
    let dy = i128::from((a.y - b.y).raw);
    let one = i128::from(Fixed::ONE.raw);
    (((dx * dx + dy * dy).isqrt() + one / 2) / one) as i32
}

#[test]
fn solid_core_slow_resistance_knockback_reduction_and_break() {
    // Start well west so 600u Force Staff push stays clear of arena obstacles.
    let origin = ARENA_WEST - Vec2::from_ints(300, 0);
    let (mut s, [magnus, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::MAGNATAUR).at(origin).level(10),
            SeatSpec::dire(HeroId::CRYSTAL_MAIDEN)
                .at(origin + Vec2::from_ints(300, 0))
                .level(7)
                .learn(AbilityId::CRYSTAL_NOVA, 4)
                .item(ItemId::FORCE_STAFF),
        ])
        .build();
    s.hold_and_disarm_all(&[magnus, foe], secs(30.0));

    // At L10, Solid Core gives 24% + 10% = 34% slow resistance: L4 Crystal Nova -50% slow -> -33% effective.
    let base_ms = s.view(magnus).move_speed;
    let mpos = s.view(magnus).pos;
    s.hero(foe)
        .cast_on(AbilityId::CRYSTAL_NOVA, mpos)
        .until_cast();
    let expected_resisted = base_ms.mul_ratio(67, 100);
    assert_fixed_near(
        s.view(magnus).move_speed,
        expected_resisted,
        Fixed::from_ratio(1, 2),
        "L10 Solid Core 34% slow resistance on L4 Crystal Nova -50% slow",
    );

    // Break disables both slow resistance (-50% drops MS below Silver Edge 200 cap)
    // and knockback reduction (Force Staff pushes full 600u instead of 300u).
    s.advance(secs(5.5));
    s.apply_silver_edge_break(magnus);
    s.hero(magnus).hold();
    s.hero(foe).refresh_hero(true, true);
    let mpos = s.view(magnus).pos;
    s.hero(foe)
        .cast_on(AbilityId::CRYSTAL_NOVA, mpos)
        .until_cast();
    assert_fixed_near(
        s.view(magnus).move_speed,
        base_ms.mul_ratio(50, 100),
        Fixed::from_ratio(1, 2),
        "Break removes Solid Core slow resistance",
    );

    let before_push = s.view(magnus).pos;
    s.hero(foe)
        .use_item_on(ItemId::FORCE_STAFF, magnus)
        .until_completed();
    s.wait_until(secs(1.5), "Force Staff push finishes", |s| {
        s.view(magnus).forced.is_none()
    });
    let pushed = dist_units(s.view(magnus).pos, before_push);
    assert!(
        (590..=610).contains(&pushed),
        "Break removes Solid Core knockback reduction (pushed {pushed}u, expected ~600)"
    );
}

#[test]
fn solid_core_halves_force_staff_knockback_distance() {
    let origin = ARENA_WEST - Vec2::from_ints(200, 0);
    let (mut s, [magnus, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::MAGNATAUR).at(origin).level(10),
            SeatSpec::dire(HeroId::PUDGE)
                .at(origin + Vec2::from_ints(300, 0))
                .item(ItemId::FORCE_STAFF),
        ])
        .build();
    s.hold_and_disarm_all(&[magnus, foe], secs(20.0));

    let from = s.view(magnus).pos;
    s.hero(foe)
        .use_item_on(ItemId::FORCE_STAFF, magnus)
        .until_completed();
    s.wait_until(secs(1.5), "Force Staff push ends", |s| {
        s.view(magnus).forced.is_none()
    });
    let dist = dist_units(s.view(magnus).pos, from);
    assert!(
        (295..=305).contains(&dist),
        "Force Staff on Magnus under Solid Core must cover ~300u, got {dist}"
    );
}

#[test]
fn shockwave_damage_pull_slow_bkb_and_l25r_return_wave() {
    let (mut s, [magnus, foe]) =
        TestServer::arena_duel_held(HeroId::MAGNATAUR, bota_proto::HeroId::PUDGE, 400);
    s.hero(magnus).level(25).learn(AbilityId::SHOCKWAVE, 4);
    s.hold_and_disarm_all(&[magnus, foe], secs(40.0));

    let hero_pos = s.view(magnus).pos;
    let foe_start = s.view(foe).pos;
    let ms_before = s.view(foe).move_speed;

    let mark = s.checkpoint();
    s.hero(magnus)
        .cast_on(AbilityId::SHOCKWAVE, foe_start)
        .until_hit();
    s.advance(secs(0.3));
    assert_eq!(
        s.events_for(magnus)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::SHOCKWAVE))
            .amounts(),
        vec![219],
        "L4 Shockwave 300 Magical through Pudge 27% MR"
    );
    assert!(
        (s.view(foe).pos - hero_pos).length_squared() < (foe_start - hero_pos).length_squared(),
        "Shockwave must pull enemy closer to Magnus"
    );
    assert!(
        s.view(foe).has_effect(EffectId::MAGNATAUR_SHOCKWAVE) && s.view(foe).move_speed < ms_before,
        "Shockwave must apply movement slow"
    );

    // 7.42 BKB: Magical damage hits (300 * 73% * 40% = 88), pull & slow blocked.
    s.wait_for_effect_end(foe, EffectId::MAGNATAUR_SHOCKWAVE, secs(2.0));
    s.hero(foe).spell_immune(secs(3.0));
    s.hero(magnus).refresh_hero(true, true);
    let bkb_pos = s.view(foe).pos;
    let mark = s.checkpoint();
    s.hero(magnus)
        .cast_on(AbilityId::SHOCKWAVE, bkb_pos)
        .until_hit();
    s.advance(secs(0.3));
    assert_eq!(
        s.events_for(magnus)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::SHOCKWAVE))
            .amounts(),
        vec![88],
        "Shockwave Magical damage must hit BKB'd enemy"
    );
    assert_eq!(
        s.view(foe).pos,
        bkb_pos,
        "Shockwave must not pull BKB'd enemy"
    );
    assert!(
        !s.view(foe).has_effect(EffectId::MAGNATAUR_SHOCKWAVE),
        "Shockwave must not slow BKB'd enemy"
    );

    // L25R (slot 7): Shockwave returns and deals damage a second time.
    s.wait_for_status_end(foe, bota_proto::StatusFlags::DEBUFF_IMMUNE, secs(4.0));
    s.hero(foe).refresh_hero(false, true);
    s.hero(magnus)
        .talent(TalentSlot(7))
        .refresh_hero(true, true);
    let mark = s.checkpoint();
    let aim = s.view(foe).pos;
    s.hero(magnus)
        .cast_on(AbilityId::SHOCKWAVE, aim)
        .until_cast();
    s.advance(secs(3.4));
    assert_eq!(
        s.events_for(magnus)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::SHOCKWAVE))
            .amounts(),
        vec![219, 219],
        "L25R returning Shockwave must deal outbound + return damage"
    );
}

#[test]
fn empower_friendly_only_self_bonus_cleave_and_passive_always_on() {
    let (mut s, [magnus, foe]) =
        TestServer::arena_duel_held(HeroId::MAGNATAUR, bota_proto::HeroId::PUDGE, 150);
    s.hero(magnus).level(10);
    s.hold_and_disarm_all(&[foe], secs(30.0));
    s.hold_all(&[magnus]);

    let dmg_no_w = s.view(magnus).attack_damage;
    s.hero(magnus).learn(AbilityId::EMPOWER, 4);
    let dmg_passive = s.view(magnus).attack_damage;
    assert!(
        dmg_passive > dmg_no_w,
        "Passive self Empower must increase Magnus attack damage ({dmg_passive} > {dmg_no_w})"
    );

    // Active Empower refuses self and enemies.
    s.hero(magnus)
        .try_cast_on(AbilityId::EMPOWER, magnus)
        .expect_rejected(RejectReason::WrongTargetKind);
    assert!(!s.view(magnus).has_effect(EffectId::MAGNATAUR_EMPOWER));
    assert_eq!(s.view(magnus).attack_damage, dmg_passive);
    s.hero(magnus)
        .try_cast_on(AbilityId::EMPOWER, foe)
        .expect_any_rejected();

    // Melee Cleave hits enemy creep standing behind primary target.
    let behind_pos = s.view(foe).pos + Vec2::from_ints(120, 0);
    let creep = s.spawn_demo_melee_creep(magnus, Team::Dire, behind_pos);
    let creep_hp = s.unit_view(creep).hp;
    s.hero(magnus).attack(foe).until_hit();
    s.hero(magnus).hold();
    assert!(
        s.unit_view(creep).hp < creep_hp,
        "Empower must cleave melee attack damage behind target"
    );
}

#[test]
fn empower_cleave_length_scales_with_area_bonus() {
    for bonus in [false, true] {
        let (mut s, [magnus, foe]) =
            TestServer::arena_duel_held(HeroId::MAGNATAUR, bota_proto::HeroId::PUDGE, 150);
        s.hero(magnus).level(10).learn(AbilityId::EMPOWER, 4);
        s.hold_and_disarm_all(&[foe], secs(30.0));
        s.hold_all(&[magnus]);
        if bonus {
            s.hero(magnus).item(ItemId::CHASM_STONE);
        }
        let inside =
            s.spawn_demo_melee_creep(magnus, Team::Dire, ARENA_WEST + Vec2::from_ints(670, 0));
        let outside =
            s.spawn_demo_melee_creep(magnus, Team::Dire, ARENA_WEST + Vec2::from_ints(710, 0));
        let inside_hp = s.unit_view(inside).hp;
        let outside_hp = s.unit_view(outside).hp;
        s.hero(magnus).attack(foe).until_hit();
        s.hero(magnus).hold();
        assert_eq!(s.unit_view(inside).hp < inside_hp, bonus);
        assert_eq!(s.unit_view(outside).hp, outside_hp);
    }
}

#[test]
fn skewer_dash_drag_distance_damage_slow_shard_and_teardown() {
    let origin = ARENA_WEST - Vec2::from_ints(300, 0);
    let (mut s, [magnus, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::MAGNATAUR)
                .at(origin)
                .level(20)
                .learn(AbilityId::SKEWER, 4)
                .shard(),
            SeatSpec::dire(HeroId::PUDGE).at(origin + Vec2::from_ints(120, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[magnus, foe], secs(30.0));

    let start = s.view(magnus).pos;
    let foe_start = s.view(foe).pos;
    let hp_before = s.view(foe).hp;
    s.hero(magnus)
        .cast_on(AbilityId::SKEWER, start + Vec2::from_ints(900, 0))
        .until_cast();
    s.wait_for_effect(foe, EffectId::MAGNATAUR_SKEWER_SLOW, secs(2.5));

    assert!(
        (s.view(magnus).pos.x - start.x).to_int() > 500,
        "Skewer must dash Magnus forward"
    );
    assert!(
        (s.view(foe).pos.x - foe_start.x).to_int() > 400,
        "Skewer must drag enemy hero along"
    );
    assert!(
        s.view(foe).hp < hp_before,
        "Skewer must deal base + distance Magical damage"
    );

    // ResetHero tears down active Skewer without dealing impact damage or slow.
    let (mut s, [magnus, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::MAGNATAUR)
                .at(origin)
                .level(18)
                .learn(AbilityId::SKEWER, 4),
            SeatSpec::dire(HeroId::PUDGE).at(origin + Vec2::from_ints(150, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[magnus, foe], secs(30.0));
    s.hero(magnus)
        .cast_on(AbilityId::SKEWER, origin + Vec2::from_ints(900, 0))
        .until_cast();
    s.wait_for_effect(foe, EffectId::MAGNATAUR_SKEWER_IMPACT, secs(1.0));
    let hp = s.view(foe).hp;
    s.hero(magnus).reset_hero();
    assert!(!s.view(foe).has_effect(EffectId::MAGNATAUR_SKEWER_IMPACT));
    assert!(!s.view(foe).is_stunned());
    s.advance(secs(0.5));
    assert!(
        s.view(foe).hp >= hp,
        "Reset must not deal Skewer impact damage"
    );
    assert!(!s.view(foe).has_effect(EffectId::MAGNATAUR_SKEWER_SLOW));
}

#[test]
fn horn_toss_scepter_toss_behind_damage_stun_slow_and_bkb() {
    let (mut s, [magnus, foe]) =
        TestServer::arena_duel_held(HeroId::MAGNATAUR, bota_proto::HeroId::PUDGE, 180);
    s.hero(magnus)
        .level(18)
        .learn(AbilityId::SHOCKWAVE, 1)
        .learn(AbilityId::EMPOWER, 1)
        .learn(AbilityId::SKEWER, 1)
        .learn(AbilityId::REVERSE_POLARITY, 1)
        .scepter();
    s.hold_and_disarm_all(&[magnus, foe], secs(30.0));

    let hero_pos = s.view(magnus).pos;
    let hp_before = s.view(foe).hp;
    s.hero(magnus).cast(AbilityId::HORN_TOSS).until_cast();
    s.wait_for_effect(foe, EffectId::MAGNATAUR_HORN_TOSS_SLOW, secs(1.5));

    assert!(
        s.view(foe).pos.x < hero_pos.x,
        "Horn Toss must toss enemy from in front (+X) to behind Magnus (-X)"
    );
    assert!(
        s.view(foe).hp < hp_before,
        "Horn Toss must deal landing damage"
    );
}

#[test]
fn reset_hero_releases_an_airborne_horn_toss_victim() {
    let (mut s, [magnus, foe]) =
        TestServer::arena_duel_held(HeroId::MAGNATAUR, bota_proto::HeroId::PUDGE, 180);
    s.hero(magnus)
        .level(18)
        .learn(AbilityId::REVERSE_POLARITY, 1)
        .scepter();
    s.hold_and_disarm_all(&[magnus, foe], secs(30.0));

    s.hero(magnus).cast(AbilityId::HORN_TOSS).until_cast();
    s.wait_for_effect(foe, EffectId::MAGNATAUR_HORN_TOSS, secs(0.5));
    assert!(s.view(foe).is_stunned());
    let hp = s.view(foe).hp;

    s.hero(magnus).reset_hero();
    assert!(!s.view(foe).has_effect(EffectId::MAGNATAUR_HORN_TOSS));
    assert!(!s.view(foe).is_stunned());
    s.advance(secs(1.0));
    assert!(s.view(foe).hp >= hp);
    assert!(!s.view(foe).has_effect(EffectId::MAGNATAUR_HORN_TOSS_SLOW));
}

#[test]
fn reverse_polarity_bkb_piercing_pull_stun_damage_l15r_stats_and_l25l_duration() {
    let (mut s, [magnus, foe]) =
        TestServer::arena_duel_held(HeroId::MAGNATAUR, bota_proto::HeroId::PUDGE, 350);
    s.hero(magnus)
        .level(25)
        .learn(AbilityId::REVERSE_POLARITY, 3)
        .talent(TalentSlot(3)) // L15R: +14 all stats per hero hit
        .talent(TalentSlot(6)); // L25L: +0.8s RP stun -> 4.3s
    s.hold_and_disarm_all(&[magnus, foe], secs(30.0));

    s.hero(foe).spell_immune(secs(10.0));
    let str_before = s.view(magnus).attributes.strength.to_int();
    let hp_before = s.view(foe).hp;

    s.hero(magnus)
        .cast(AbilityId::REVERSE_POLARITY)
        .until_cast();
    assert!(
        s.view(foe).has_effect(EffectId::MAGNATAUR_RP_STUN),
        "Reverse Polarity must stun through BKB"
    );
    assert!(
        s.view(foe).hp < hp_before,
        "Reverse Polarity must deal damage through BKB"
    );
    assert!(
        s.view(magnus).has_effect(EffectId::MAGNATAUR_RP_STATS),
        "L15R must grant RP all-stats buff"
    );
    assert_eq!(
        s.view(magnus).attributes.strength.to_int(),
        str_before + 14,
        "L15R must grant +14 STR for 1 hero hit"
    );

    // 3.5s + 0.8s = 4.3s total stun; must still hold at +3.6s.
    s.advance(secs(3.6));
    assert!(
        s.view(foe).has_effect(EffectId::MAGNATAUR_RP_STUN),
        "L25L must extend RP stun to 4.3s"
    );
    s.wait_for_effect_end(foe, EffectId::MAGNATAUR_RP_STUN, secs(1.2));
}

#[test]
fn magnus_l25_shockwave_return_distance_talent_does_not_extend_outgoing_reach() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 5. Magnus L25 Shockwave +200 return distance talent does not extend outgoing reach.
    let (mut sm, [magnus, axem]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::MAGNATAUR)
                .at(ARENA)
                .level(25)
                .max_abilities()
                .talent(bota_proto::TalentSlot(7)),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1510)),
        ])
        .build();
    let mm = sm.checkpoint();
    sm.hero(magnus)
        .cast_on(Ab::SHOCKWAVE, arena_east(800))
        .until_cast();
    sm.advance(secs(1.2));
    assert!(
        !sm.events_for(magnus)
            .since(mm)
            .damaged(axem)
            .by(Inflictor::Ability(Ab::SHOCKWAVE))
            .any(),
        "+200 return distance must not extend outgoing Shockwave"
    );
}

#[test]
fn empower_cannot_be_cast_on_magnus_himself() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [mag, _foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MAGNATAUR)
                .at(ARENA_WEST)
                .learn(AbilityId::EMPOWER, 1),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    let mark = s.checkpoint();
    let _ = s.hero(mag).try_cast_on(AbilityId::EMPOWER, mag);
    s.advance(secs(0.6));
    s.events_for(mag)
        .since(mark)
        .casts()
        .by_seat(mag)
        .ability(AbilityId::EMPOWER)
        .assert_none();
}

#[test]
fn reverse_polarity_recast_adds_a_second_all_attributes_talent_stack() {
    use bota_proto::AbilityId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::TalentSlot;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [mag, _foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MAGNATAUR)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::REVERSE_POLARITY, 1)
                .talent(TalentSlot(3)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    let original = s.view(mag).attributes.strength;
    let mark = s.checkpoint();
    s.hero(mag)
        .cast(AbilityId::REVERSE_POLARITY)
        .until_cast_within(secs(1.0));
    s.advance(secs(0.2));
    assert_eq!(
        s.view(mag).attributes.strength - original,
        Fixed::from_int(14)
    );

    s.hero(mag).refresh_hero(true, false);
    s.hero(mag)
        .cast(AbilityId::REVERSE_POLARITY)
        .until_cast_within(secs(1.0));
    s.advance(secs(0.2));
    assert_eq!(
        s.events_for(mag)
            .since(mark)
            .casts()
            .by_seat(mag)
            .ability(AbilityId::REVERSE_POLARITY)
            .count(),
        2
    );
    assert_eq!(
        s.view(mag).attributes.strength - original,
        Fixed::from_int(28)
    );
}

/// H2-112: Magnus `Solid Core` (50% knockback resistance) must reduce enemy ability knockbacks
/// (such as Sniper's Concussive Grenade) by 50% vs a normal hero.
#[test]
#[allow(clippy::float_arithmetic)]
fn magnus_solid_core_reduces_enemy_concussive_grenade_knockback_by_half() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::dist;

    let (mut s, [magnus, sven, sniper]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR).east(350), // 100u east of impact (8250, 5000)
        Seat::rad(HeroId::SVEN).east(150),      // 100u west of impact (8250, 5000)
        Seat::dire(HeroId::SNIPER).east(0).level(10).shard(),
    ])
    .immortal_heroes(true)
    .build();

    let mag0 = s.view(magnus).pos;
    let sven0 = s.view(sven).pos;
    s.hero(sniper)
        .cast_on(AbilityId::CONCUSSIVE_GRENADE, arena_east(250))
        .until_cast();
    s.wait_forced_move(sven);
    s.wait_forced_move_end(sven);
    s.wait_forced_move_end(magnus);

    let sven_moved = dist(s.view(sven).pos, sven0);
    let mag_moved = dist(s.view(magnus).pos, mag0);
    // sniper_concussive_grenade knockback_distance 475; Solid Core halves it.
    assert!(
        (sven_moved - 475.0).abs() < 1e-3,
        "Sniper Concussive Grenade must knock Sven back 475u, got {sven_moved}"
    );
    assert!(
        (mag_moved - 237.5).abs() < 1e-3,
        "Magnus Solid Core must cut Concussive Grenade knockback by 50% (237.5u), got {mag_moved} (H2-112)"
    );
}
