//! Primal Beast (`npc_dota_hero_primal_beast`) black-box causal E2E tests.

use bota_proto::{
    AbilityId as Ab, ControlKind, EffectId as Ef, Fixed, HeroId, Inflictor, ItemId, StatusFlags,
    Vec2,
};
use bota_testkit::{ARENA_WEST, ScenarioBuilder, SeatSpec, ms, secs};

const FOE_120: Vec2 = Vec2::from_ints(8120, 5000);
const FOE_150: Vec2 = Vec2::from_ints(8150, 5000);
const FOE_250: Vec2 = Vec2::from_ints(8250, 5000);
const FOE_300: Vec2 = Vec2::from_ints(8300, 5000);
const FOE_450: Vec2 = Vec2::from_ints(8450, 5000);
const FOE_700: Vec2 = Vec2::from_ints(8700, 5000);
const FOE_FAR: Vec2 = Vec2::from_ints(9500, 5000);

#[test]
fn colossal_innate_grants_slow_resist_and_respects_break() {
    let (mut s, [pb, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PRIMAL_BEAST)
                .at(ARENA_WEST)
                .level(15),
            SeatSpec::dire(HeroId::VENOMANCER)
                .at(FOE_300)
                .level(7)
                .learn(Ab::VENOMOUS_GALE, 4),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));
    s.wait_for_effect(pb, Ef::COLOSSAL, secs(1.0));

    // Venomous Gale (-50% slow) is mitigated by Colossal's slow resistance (compared to Broken PB).
    let base_ms = s.view(pb).move_speed_f64();
    s.hero(foe)
        .cast_on(Ab::VENOMOUS_GALE, ARENA_WEST)
        .until_hit();
    let ms_with_colossal = s.view(pb).move_speed_f64();
    assert!(
        ms_with_colossal > base_ms * 0.55,
        "Colossal slow resistance must mitigate Venomous Gale slow ({ms_with_colossal:.1} vs 50% of {base_ms:.1})"
    );

    // Break suppresses Colossal innate.
    s.apply_pure_break(pb);
    s.wait_for_effect_end(pb, Ef::COLOSSAL, secs(1.0));
}

#[test]
fn onslaught_windup_release_rush_trample_combo_ally_knockback_and_bkb_no_displace() {
    // 1. Onslaught windup + Trample activation + Release rush damages & stuns enemy.
    let (mut s, [pb, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PRIMAL_BEAST)
                .at(ARENA_WEST)
                .level(15)
                .learn(Ab::ONSLAUGHT, 4)
                .learn(Ab::TRAMPLE, 4),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_450).level(15),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));
    let start_x = s.view(pb).pos.x;
    let hp0 = s.view(foe).hp;

    s.hero(pb)
        .cast_on(Ab::ONSLAUGHT, FOE_450 + Vec2::from_ints(500, 0))
        .until_cast();
    s.wait_for_effect(pb, Ef::ONSLAUGHT_WINDUP, secs(0.5));
    s.hero(pb).cast(Ab::TRAMPLE).until_cast();
    assert!(
        s.view(pb).has_effect(Ef::TRAMPLE),
        "Trample casts during Onslaught windup"
    );
    s.advance(secs(0.8));
    s.hero(pb).cast(Ab::ONSLAUGHT_RELEASE).until_cast();
    s.advance(secs(0.5));

    assert!(
        s.view(pb).pos.x > start_x + Fixed::from_int(400),
        "Onslaught rushes forward"
    );
    assert!(
        hp0 - s.view(foe).hp > 150,
        "Onslaught + Trample deals heavy damage"
    );
    assert!(
        s.view(foe).is_stunned(),
        "Onslaught collision stuns enemy hero"
    );

    // 2. Onslaught knocks ally back WITHOUT hurting or stunning the ally.
    let (mut s2, [pb2, ally, _foe2]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PRIMAL_BEAST)
                .at(ARENA_WEST)
                .level(15)
                .learn(Ab::ONSLAUGHT, 4),
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(250, 0))
                .level(15),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_FAR),
        ])
        .build();
    let ally_pos0 = s2.view(ally).pos;
    let mark = s2.checkpoint();
    s2.hero(pb2)
        .cast_on(Ab::ONSLAUGHT, ally_pos0 + Vec2::from_ints(500, 0))
        .until_cast();
    s2.advance(secs(1.0));
    s2.hero(pb2).cast(Ab::ONSLAUGHT_RELEASE).until_cast();
    s2.advance(secs(0.5));
    assert!(
        s2.view(ally).pos.x > ally_pos0.x + Fixed::from_int(80),
        "Onslaught knocks ally back ({:?} -> {:?})",
        ally_pos0,
        s2.view(ally).pos
    );
    s2.events_for(pb2).since(mark).damaged(ally).assert_none();
    assert!(!s2.view(ally).is_stunned());

    // 3. Onslaught does NOT displace a BKB (Debuff Immune) enemy.
    let (mut s3, [pb3, foe3]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PRIMAL_BEAST)
                .at(ARENA_WEST)
                .level(15)
                .learn(Ab::ONSLAUGHT, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(FOE_450)
                .level(15)
                .item("item_black_king_bar"),
        ])
        .build();
    s3.hero(foe3).control(foe3, ControlKind::Disarm, secs(10.0));
    s3.hero(foe3).use_item("item_black_king_bar").until_cast();
    let foe3_pos0 = s3.view(foe3).pos;
    s3.hero(pb3)
        .cast_on(Ab::ONSLAUGHT, foe3_pos0 + Vec2::from_ints(500, 0))
        .until_cast();
    s3.advance(secs(1.0));
    s3.hero(pb3).cast(Ab::ONSLAUGHT_RELEASE).until_cast();
    s3.advance(secs(0.6));
    assert_eq!(
        s3.view(foe3).pos,
        foe3_pos0,
        "Onslaught must not displace BKB enemy"
    );
}

#[test]
fn trample_hits_bkb_mr_talent_ignores_blink_jump_and_respects_break() {
    let (mut s, [pb, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PRIMAL_BEAST)
                .at(ARENA_WEST)
                .level(25)
                .learn(Ab::TRAMPLE, 4)
                .talent("special_bonus_unique_primal_beast_trample_magic_resist")
                .talent("special_bonus_unique_primal_beast_colossal_trample")
                .item("item_blink"),
            SeatSpec::dire(HeroId::PUDGE)
                .at(FOE_120)
                .level(15)
                .item("item_black_king_bar"),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(20.0));
    s.hero(foe).use_item("item_black_king_bar").until_cast();

    // L10L +25% MR during Trample combines multiplicatively with base MR.
    let mr0 = s.view(pb).magic_resist_bp();
    s.hero(pb).cast(Ab::TRAMPLE).until_cast();
    let gained = s.view(pb).magic_resist_bp() - mr0;
    let expected = (10_000 - mr0) * 25 / 100;
    assert!(
        (gained - expected).abs() <= 5,
        "L10L +25% Trample MR: gained={gained}, expected~{expected}"
    );

    // Walking deals Magical step damage through BKB.
    let m_walk = s.checkpoint();
    let _ = s.hero(pb).move_to(FOE_120 + Vec2::from_ints(300, 0));
    s.advance(secs(1.0));
    s.events_for(pb)
        .since(m_walk)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::TRAMPLE))
        .assert_any();

    // Blink Dagger >400u instant teleport jump does NOT trigger burst Trample stomps.
    s.hero(pb).at(ARENA_WEST).refresh();
    s.hero(pb).cast(Ab::TRAMPLE).until_cast();
    let m_blink = s.checkpoint();
    s.hero(pb)
        .use_item_on("item_blink", ARENA_WEST + Vec2::from_ints(1000, 0))
        .until_cast();
    s.advance(ms(100));
    s.events_for(pb)
        .since(m_blink)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::TRAMPLE))
        .assert_none();

    // Break suppresses Trample stomps while walking.
    s.hero(pb).at(FOE_120).refresh();
    s.hero(pb).cast(Ab::TRAMPLE).until_cast();
    s.apply_pure_break(pb);
    let m_brk = s.checkpoint();
    let _ = s.hero(pb).move_to(FOE_120 + Vec2::from_ints(300, 0));
    s.advance(secs(0.8));
    s.events_for(pb)
        .since(m_brk)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::TRAMPLE))
        .assert_none();
}

#[test]
fn uproar_stacks_roar_buffs_l20_dispel_scepter_bkb_and_damage_sources() {
    let (mut s, [pb, ally, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PRIMAL_BEAST)
                .at(ARENA_WEST)
                .level(20)
                .learn(Ab::UPROAR, 4)
                .talent("special_bonus_unique_primal_beast_uproar_armor")
                .talent("special_bonus_unique_primal_beast_roar_dispells")
                .scepter(),
            SeatSpec::radiant(HeroId::ORACLE)
                .at(ARENA_WEST + Vec2::from_ints(-200, 0))
                .level(7)
                .learn(Ab::PURIFYING_FLAMES, 4),
            SeatSpec::dire(HeroId::NIGHT_STALKER)
                .at(FOE_250)
                .level(15)
                .learn(Ab::VOID, 4)
                .item("item_black_king_bar"),
        ])
        .build();
    s.hero(pb).control(pb, ControlKind::Disarm, secs(20.0));
    s.hero(foe).control(foe, ControlKind::Disarm, secs(20.0));

    // Allied hero spell damage (Oracle Purifying Flames >= 50) + enemy hits build 3 Uproar stacks.
    s.hero(ally).cast_on(Ab::PURIFYING_FLAMES, pb).until_cast();
    s.hero(foe).cast_on(Ab::VOID, pb).until_cast();
    s.wait_for_status_end(pb, StatusFlags::STUNNED, secs(1.0));
    s.hero(foe)
        .refresh_hero(true, true)
        .cast_on(Ab::VOID, pb)
        .until_cast();
    s.wait_for_status_end(pb, StatusFlags::STUNNED, secs(1.0));
    assert_eq!(s.view(pb).effect_stacks(Ef::UPROAR_STACKS), Some(3));
    assert!(s.view(pb).has_effect(Ef::NIGHT_STALKER_VOID));

    // Activate Uproar: +40 dmg/stack (+120), +(5+6) armor/stack (+33), L20 Basic Dispels Void,
    // slows foe, and Scepter waves deal Magical damage through BKB while Break is suppressed by BKB.
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let dmg0 = s.view(pb).attack_damage;
    let arm0 = s.view(pb).armor;
    let m_roar = s.checkpoint();
    s.hero(pb).cast(Ab::UPROAR).until_cast();
    assert!(s.view(pb).has_effect(Ef::UPROAR_ROAR));
    assert_eq!(s.view(pb).attack_damage - dmg0, 3 * 40);
    assert_eq!(s.view(pb).armor - arm0, Fixed::from_int(3 * 11));
    assert!(
        !s.view(pb).has_effect(Ef::NIGHT_STALKER_VOID),
        "L20 Uproar Basic Dispels self"
    );

    s.advance(secs(0.8));
    s.events_for(pb)
        .since(m_roar)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::UPROAR))
        .assert_any();
    assert!(
        !s.view(foe).is_broken(),
        "BKB suppresses Uproar Scepter Break while allowing Magical wave damage"
    );
}

#[test]
fn rock_throw_shard_min_range_damage_stun_and_pulverize_bkb_lotus_reset() {
    // 1. Shard Rock Throw rejects < 550u min range, lands at 700u with Physical damage + stun.
    let (mut s, [pb, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PRIMAL_BEAST)
                .at(ARENA_WEST)
                .level(25)
                .learn(Ab::PULVERIZE, 3)
                .talent("special_bonus_unique_primal_beast_pulverize_duration")
                .shard(),
            SeatSpec::dire(HeroId::PUDGE)
                .at(FOE_700)
                .level(15)
                .item("item_black_king_bar")
                .item(ItemId::LOTUS_ORB),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(20.0));

    let too_close = ARENA_WEST + Vec2::from_ints(300, 0);
    let m_close = s.checkpoint();
    let _ = s.hero(pb).try_cast_on(Ab::ROCK_THROW, too_close);
    s.advance(ms(200));
    s.events_for(pb)
        .since(m_close)
        .casts()
        .by_seat(pb)
        .ability(Ab::ROCK_THROW)
        .assert_none();

    let m_rock = s.checkpoint();
    s.hero(pb).cast_on(Ab::ROCK_THROW, FOE_700).until_hit();
    s.events_for(pb)
        .since(m_rock)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::ROCK_THROW))
        .assert_any();
    assert!(s.view(foe).is_stunned());

    // 2. Pulverize pierces BKB to grab & stun and slams for Magical damage; ResetHero cleans up.
    s.wait_for_status_end(foe, StatusFlags::STUNNED, secs(3.0));
    s.hero(foe)
        .at(FOE_150)
        .use_item("item_black_king_bar")
        .until_cast();
    let m_pulv = s.checkpoint();
    s.hero(pb).cast_on(Ab::PULVERIZE, foe).until_cast();
    s.advance(secs(1.2));
    assert!(s.view(foe).has_effect(Ef::PULVERIZE_TARGET));
    assert!(s.view(foe).is_stunned(), "Pulverize pierces BKB");
    s.events_for(pb)
        .since(m_pulv)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::PULVERIZE))
        .assert_any();
    s.hero(pb).reset_hero();
    assert!(!s.view(foe).has_effect(Ef::PULVERIZE_TARGET));

    // 3. Lotus reflection of Pulverize does NOT leave reflector disarmed with PULVERIZE_SELF.
    s.hero(pb)
        .at(ARENA_WEST)
        .level(18)
        .learn(Ab::PULVERIZE, 3)
        .refresh();
    s.hero(foe).at(FOE_150).refresh();
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.hero(pb).cast_on(Ab::PULVERIZE, foe).until_cast();
    s.advance(secs(0.6));
    assert!(!s.view(foe).has_effect(Ef::PULVERIZE_SELF));
}
