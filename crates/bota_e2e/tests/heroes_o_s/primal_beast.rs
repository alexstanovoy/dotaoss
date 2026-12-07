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

#[test]
fn primal_beast_rock_throw_forward_fragment_hits_525u_past_impact() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 4. Primal Beast Rock Throw forward fragment hits Axe 525u past impact.
    let (mut sp, [pb, centaur, axep]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::PRIMAL_BEAST).at(ARENA).shard(),
            SeatSpec::dire(HeroId::CENTAUR).at(arena_east(700)),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1225)),
        ])
        .build();
    let impact = sp.view(centaur).pos;
    sp.hero(axep).at(impact + Vec2::from_ints(525, 0)).stop();
    let mp = sp.checkpoint();
    sp.hero(pb).cast_on(Ab::ROCK_THROW, impact).until_cast();
    sp.advance(secs(3.0));
    assert!(
        sp.events_for(centaur)
            .since(mp)
            .damaged(centaur)
            .by(Inflictor::Ability(Ab::ROCK_THROW))
            .any()
    );
    assert!(
        sp.events_for(axep)
            .since(mp)
            .damaged(axep)
            .by(Inflictor::Ability(Ab::ROCK_THROW))
            .any()
    );
}

#[test]
fn primal_beast_onslaught_knocks_back_allies_and_ignores_chasm_stone_aoe() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 1. Onslaught knocks back allied hero in its path.
    let (mut s, [pb, axe, sven]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::PRIMAL_BEAST)
                .at(ARENA)
                .learn(Ab::ONSLAUGHT, 1),
            SeatSpec::radiant(HeroId::AXE).at(arena_east(250)),
            SeatSpec::dire(HeroId::SVEN).at(arena_east(550)),
        ])
        .build();
    let m = s.checkpoint();
    s.hero(pb)
        .cast_on(Ab::ONSLAUGHT, arena_east(1000))
        .until_cast();
    let ally_forced = std::cell::Cell::new(false);
    s.wait_until(secs(4.5), "Onslaught damages Sven after passing Axe", |s| {
        if s.view(axe).is_forced_moving() {
            ally_forced.set(true);
        }
        s.events_for(pb)
            .since(m)
            .damaged(sven)
            .by(Inflictor::Ability(Ab::ONSLAUGHT))
            .any()
    });
    assert!(
        ally_forced.get(),
        "Onslaught must knock back allied Axe in its path"
    );

    // 2. Onslaught collision radius ignores Chasm Stone AoE bonus.
    let hits_bystander = |with_chasm: bool| {
        let (mut sc, [pbc, axec, svenc]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::PRIMAL_BEAST)
                    .at(ARENA)
                    .learn(Ab::ONSLAUGHT, 1),
                SeatSpec::dire(HeroId::AXE).at(arena_east(530)),
                SeatSpec::dire(HeroId::SVEN).at(ARENA + Vec2::from_ints(420, 244)),
            ])
            .build();
        if with_chasm {
            sc.hero(pbc).item("item_chasm_stone");
        }
        let mc = sc.checkpoint();
        sc.hero(pbc)
            .cast_on(Ab::ONSLAUGHT, arena_east(1000))
            .until_cast();
        sc.advance(secs(4.2));
        assert!(
            sc.events_for(pbc)
                .since(mc)
                .damaged(axec)
                .by(Inflictor::Ability(Ab::ONSLAUGHT))
                .any()
        );
        sc.events_for(pbc)
            .since(mc)
            .damaged(svenc)
            .by(Inflictor::Ability(Ab::ONSLAUGHT))
            .any()
    };
    assert!(!hits_bystander(false));
    assert!(
        !hits_bystander(true),
        "Chasm Stone must not widen Onslaught hit radius"
    );
}

#[test]
fn primal_beast_l25_colossal_trample_talent_misimplemented() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ItemId;
    use bota_proto::TalentSlot;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let measure = |with_talent: bool| -> (i32, i32) {
        let (mut s, [pb, sven]) =
            TestServer::arena_duel_at(HeroId::PRIMAL_BEAST, HeroId::SVEN, 120);
        s.hero(pb).level(25).skills(&[(AbilityId::TRAMPLE, 1)]);
        if with_talent {
            s.hero(pb).talent(TalentSlot(7));
        }
        s.hero(sven)
            .item(ItemId::DIFFUSAL_BLADE)
            .root_self(secs(10.0))
            .disarm_self(secs(10.0))
            .at(arena_east(120));
        let mark = s.checkpoint();
        s.hero(pb).cast(AbilityId::TRAMPLE).until_cast();
        s.hero(sven)
            .use_item_on(ItemId::DIFFUSAL_BLADE, pb)
            .until_cast();
        let slowed_ms = s.view(pb).move_speed.to_int();
        s.hero(pb).move_to(arena_east(220));
        s.wait_until(secs(1.5), "Trample stomps Sven", |s| {
            s.events_for(sven)
                .since(mark)
                .damaged(sven)
                .by(Inflictor::Ability(AbilityId::TRAMPLE))
                .count()
                >= 1
        });
        let dmg = s
            .events_for(sven)
            .since(mark)
            .damaged(sven)
            .by(Inflictor::Ability(AbilityId::TRAMPLE))
            .amounts()[0];
        (dmg, slowed_ms)
    };
    let (d0, ms0) = measure(false);
    let (d1, ms1) = measure(true);
    assert!(
        d1 == d0 && ms1 >= ms0 + 50 && ms1 >= 180,
        "without=({d0},{ms0}), with=({d1},{ms1})"
    );
}

#[test]
fn primal_beast_rock_throw_grants_no_uproar_stacks() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let (mut s, [pb, sven]) = TestServer::arena_duel_at(HeroId::PRIMAL_BEAST, HeroId::SVEN, 650);
    s.hero(pb)
        .level(6)
        .skills(&[(AbilityId::UPROAR, 1)])
        .shard();
    s.hero(sven)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0))
        .at(arena_east(650));
    assert_eq!(
        s.view(pb)
            .effect_stacks(EffectId::UPROAR_STACKS)
            .unwrap_or(0),
        0
    );
    let mark = s.checkpoint();
    s.hero(pb)
        .cast_on(AbilityId::ROCK_THROW, arena_east(650))
        .until_cast();
    s.advance(secs(2.3));
    assert!(s.ability_damage_since(sven, mark, AbilityId::ROCK_THROW, sven) > 0);
    assert_eq!(s.view(pb).effect_stacks(EffectId::UPROAR_STACKS), Some(2));
}

#[test]
#[allow(clippy::float_arithmetic)]
fn primal_beast_onslaught_cannot_be_cancelled_with_stop() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;
    fn distance_int(a: Vec2, b: Vec2) -> i32 {
        let dx = f64::from(a.x.to_int() - b.x.to_int());
        let dy = f64::from(a.y.to_int() - b.y.to_int());
        dx.hypot(dy).round() as i32
    }

    let (mut s, [pb, _sven]) = TestServer::arena_duel_at(HeroId::PRIMAL_BEAST, HeroId::SVEN, 2500);
    s.hero(pb).skills(&[(AbilityId::ONSLAUGHT, 1)]);
    s.hero(pb)
        .cast_on(AbilityId::ONSLAUGHT, arena_east(1800))
        .until_cast();
    s.wait_for_effect(pb, EffectId::ONSLAUGHT_RUSH, secs(3.0));
    let pos_at_stop = s.view(pb).pos;
    s.hero(pb).stop();
    s.advance(ms(400));
    assert!(!s.view(pb).has_effect(EffectId::ONSLAUGHT_RUSH));
    assert!(distance_int(s.view(pb).pos, pos_at_stop) <= 40);
}

#[test]
fn primal_beast_scepter_uproar_projectiles_never_splinter() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::arena_offset;
    use bota_testkit::ms;
    use bota_testkit::secs;
    use std::collections::BTreeSet;

    let (mut s, [pb, sven]) = TestServer::arena_duel_at(HeroId::PRIMAL_BEAST, HeroId::SVEN, 150);
    s.hero(pb)
        .level(6)
        .skills(&[(AbilityId::UPROAR, 1)])
        .scepter();
    s.hero(sven).root_self(secs(10.0)).at(arena_east(150));
    s.hero(sven).attack(pb);
    s.wait_until(secs(2.0), "1 Uproar stack", |s| {
        s.view(pb)
            .effect_stacks(EffectId::UPROAR_STACKS)
            .unwrap_or(0)
            >= 1
    });
    s.hero(sven).stop().at(arena_offset(0, 2500));
    s.hero(pb).cast(AbilityId::UPROAR).until_cast();
    let mut seen_ids = BTreeSet::new();
    let mut max_pos_y = 0i32;
    let mut min_neg_y = 0i32;
    for _ in 0..160 {
        s.advance(ms(33));
        for p in &s.view_of(pb).projectiles {
            if p.inflictor == Some(Inflictor::Ability(AbilityId::UPROAR)) {
                seen_ids.insert(p.id);
                let dy = (p.pos.y - ARENA_WEST.y).to_int();
                max_pos_y = max_pos_y.max(dy);
                min_neg_y = min_neg_y.min(dy);
            }
        }
    }
    assert_eq!(seen_ids.len(), 18);
    assert!(max_pos_y > 100 && min_neg_y < -100);
}

/// H2-230: Primal Beast Colossal grants +% AoE (1107u at ~4660 HP), NOT flat +23u (923u).
#[test]
fn primal_beast_colossal_grants_percentage_aoe_not_flat() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ItemId;
    use bota_proto::StatusFlags;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;

    let (mut s, [pb, axe]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .level(25)
            .learn(AbilityId::UPROAR, 4)
            .items([ItemId::HEART; 2]),
        Seat::dire(HeroId::AXE)
            .east(500)
            .level(15)
            .item(ItemId::DAGON_5),
    ])
    .immortal_heroes(true)
    .build();

    // Accumulate 1 Uproar stack from real enemy hero damage (>= 50 post-mitigation).
    s.hero(axe)
        .use_item_on(ItemId::DAGON_5, pb)
        .until_effect(pb, EffectId::UPROAR_STACKS);
    // Move 1040u away: inside 1107u (+23%), outside 923u (+23 flat).
    s.hero(axe).at(arena_east(1040)).stop();
    s.hero(pb).cast(AbilityId::UPROAR).until_cast();

    let slowed = s.view(axe).has_status(StatusFlags::SLOWED)
        || s.view(axe)
            .has_effect_from(Inflictor::Ability(AbilityId::UPROAR));
    assert!(
        slowed,
        "Primal Beast Colossal should scale Uproar 900u radius by +% (~1107u) to hit enemy at 1040u (H2-230)"
    );
}
