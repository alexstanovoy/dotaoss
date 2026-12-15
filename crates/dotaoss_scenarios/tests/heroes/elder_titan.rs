//! Black-box causal end-to-end tests for Elder Titan (`npc_dota_hero_elder_titan`, Dota 7.42a).

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, DraftedKit, EffectId as Ef, Fixed, HeroId, ItemId, SlotId,
    StatusFlags, TalentSlot, Team, UnitKind, Vec2,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, UnitHandle, arena_east, arena_offset,
};

fn et_duel(lvl: u8, skills: &[(Ab, u8)], foe: HeroId, dx: i32) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN).level(lvl).skills(skills),
        Seat::dire(foe).east(dx).passive(),
    ])
    .build()
}

fn wait_spirit(s: &mut TestServer, et: SeatHandle) -> UnitHandle {
    let slot = SlotId(et.index() as u8);
    s.wait_spawn(et, "Astral Spirit", |u| {
        u.owner == Some(slot) && u.kind != UnitKind::Hero && u.kind != UnitKind::Courier
    })
}

fn assert_echo_stomp_both_kinds(s: &mut TestServer, et: SeatHandle, foe: SeatHandle) {
    let log = s.measure(et, |s| {
        s.hero(et)
            .cast(Ab::ECHO_STOMP)
            .until_effect(foe, Ef::ECHO_STOMP_SLEEP);
    });
    assert!(
        log.damaged(foe)
            .by_ability(Ab::ECHO_STOMP)
            .kind(DamageKind::Physical)
            .any()
    );
    assert!(
        log.damaged(foe)
            .by_ability(Ab::ECHO_STOMP)
            .kind(DamageKind::Magical)
            .any()
    );
}

#[test]
fn elder_titan_l1_stats_momentum_innate_break_and_l25l_as() {
    let (mut s, [et, foe, second]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN),
        Seat::dire(HeroId::PUDGE).east(120).passive(),
        Seat::dire(HeroId::SVEN).east(220).passive(),
    ])
    .build();

    let v = s.view(et);
    assert_eq!(v.move_speed, Fixed::from_int(305));
    assert_eq!(v.attack_range, Fixed::from_int(150));
    let armor_no_boots = v.armor;

    // Boots of Speed (+45 MS) -> Momentum grants bonus armor; Break suppresses it.
    s.hero(et).item(ItemId::BOOTS);
    assert!(
        s.view(et).armor > armor_no_boots,
        "Momentum grants bonus armor from bonus MS"
    );
    s.hero(et).break_passives(1.s());
    s.expect_status(et, StatusFlags::BROKEN);
    assert_eq!(s.view(et).armor, armor_no_boots);
    s.wait_status_end(et, StatusFlags::BROKEN);

    // L25L (+40% bonus MS as attack speed) & L10R (+40% Cleave).
    s.hero(et).level(25);
    let as_before = s.view(et).attack_speed;
    s.hero(et).talent(TalentSlot(6));
    assert!(s.view(et).attack_speed > as_before);

    s.hero(et).talent(TalentSlot(1));
    assert!(
        s.hero(et)
            .attack(foe)
            .until_hit_on(foe)
            .damaged(second)
            .any()
    );
}

#[test]
fn elder_titan_echo_stomp_dual_damage_sleep_wake_and_shard_teleport() {
    let (mut s, [et, foe, far_foe]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .level(15)
            .skills(&[
                (Ab::ECHO_STOMP, 4),
                (Ab::ANCESTRAL_SPIRIT, 4),
                (Ab::EARTH_SPLITTER, 2),
            ])
            .talent(TalentSlot(0))
            .talent(TalentSlot(2))
            .shard(),
        Seat::dire(HeroId::PUDGE).east(200).passive(),
        Seat::dire(HeroId::SVEN).level(25).east(700).passive(),
    ])
    .build();

    // Deploy Astral Spirit at +700 and enable Echo Stomp Shard autocast.
    s.hero(et)
        .cast_on(Ab::ANCESTRAL_SPIRIT, arena_east(700))
        .until_cast()
        .toggle_auto(Ab::ECHO_STOMP);
    wait_spirit(&mut s, et);

    let mark = s.checkpoint();
    s.hero(et)
        .cast(Ab::ECHO_STOMP)
        .until_effect(foe, Ef::ECHO_STOMP_SLEEP);
    s.expect_effect(far_foe, Ef::ECHO_STOMP_SLEEP);
    assert!(s.events_for(et).since(mark).damaged(foe).any());
    assert!(s.events_for(et).since(mark).damaged(far_foe).any());

    // Shard reduces Echo Stomp L4 CD by 2s (11s -> 9s) & teleports ET to Astral Spirit.
    let cd = s.view(et).ability_cooldown_remaining(Ab::ECHO_STOMP);
    assert!(
        cd >= 7.3.s() && cd <= 9.s(),
        "expected Shard 9s CD, got {cd:?}"
    );
    assert!(s.view(et).pos.x > ARENA_WEST.x + Fixed::from_int(500));

    // After initial 0.2s stun, small hero damage (< 460 wake limit) keeps sleep; Dagon 5 wakes.
    s.advance(350.ms());
    s.hero(et)
        .item(ItemId::DAGON_5)
        .attack(far_foe)
        .until_hit()
        .stop();
    s.expect_effect(far_foe, Ef::ECHO_STOMP_SLEEP);
    s.hero(et).use_item_on(ItemId::DAGON_5, far_foe).until_hit();
    s.wait_effect_end(far_foe, Ef::ECHO_STOMP_SLEEP);
    assert!(s.is_alive(far_foe));
}

#[test]
fn elder_titan_astral_spirit_move_return_buffs_and_scepter_immunity() {
    // Dry ground north of stream so Wandering Waters stream bonus does not alter MS.
    let base_pos = arena_offset(0, 600);
    let (mut s, [et, foe]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .at(base_pos)
            .level(20)
            .skills(&[
                (Ab::ECHO_STOMP, 4),
                (Ab::ANCESTRAL_SPIRIT, 4),
                (Ab::EARTH_SPLITTER, 3),
            ])
            .talent(TalentSlot(3))
            .talent(TalentSlot(5))
            .scepter(),
        Seat::dire(HeroId::PUDGE)
            .at(base_pos + Vec2::from_ints(500, 0))
            .passive(),
    ])
    .build();

    let (dmg_before, ms_before) = (s.view(et).attack_damage, s.view(et).move_speed);
    let mark = s.checkpoint();
    s.hero(et)
        .cast_on(Ab::ANCESTRAL_SPIRIT, base_pos + Vec2::from_ints(200, 0))
        .until_cast();
    let spirit = wait_spirit(&mut s, et);

    // Move Astral Spirit through foe -> deals Magical pass-through damage.
    s.unit(spirit)
        .move_to(base_pos + Vec2::from_ints(500, 0))
        .until_arrived();
    assert!(
        s.events_for(et).since(mark).damaged(foe).any(),
        "Spirit pass-through damages"
    );

    // Recall Spirit -> bonus damage (+110), MS (+10.5%), and Scepter Debuff Immunity.
    s.hero(et)
        .cast(Ab::RETURN_SPIRIT)
        .until_effect(et, Ef::ANCESTRAL_SPIRIT_BUFF);
    s.expect_effect(et, Ef::ANCESTRAL_SPIRIT_IMMUNITY);
    s.expect_status(et, StatusFlags::DEBUFF_IMMUNE);
    assert_eq!(s.view(et).attack_damage, dmg_before + 110);
    assert_eq!(s.view(et).move_speed, ms_before.mul_ratio(1105, 1000));
}

#[test]
fn elder_titan_natural_order_dual_aura_base_armor_and_mr_break_and_talent() {
    let (mut s, [et, foe, mid_foe]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN),
        Seat::dire(HeroId::PUDGE).east(250).passive(),
        Seat::dire(HeroId::SVEN).east(450).passive(),
    ])
    .build();
    let mr_before = s.view(foe).magic_resist;
    assert!(s.view(foe).armor > Fixed::ZERO && mr_before > Fixed::ZERO);

    s.hero(et)
        .level(20)
        .skills(&[(Ab::ANCESTRAL_SPIRIT, 4), (Ab::NATURAL_ORDER, 4)]);
    s.wait_effect(foe, Ef::NATURAL_ORDER_ARMOR);
    s.expect_effect(foe, Ef::NATURAL_ORDER_MAGIC_RESIST);
    assert_eq!(s.view(foe).armor, Fixed::ZERO);
    assert_eq!(s.view(foe).magic_resist, Fixed::ZERO);

    // Send Spirit far away: foe near ET keeps armor strip, MR aura moves to Spirit.
    s.hero(et)
        .cast_on(Ab::ANCESTRAL_SPIRIT, arena_east(900))
        .until_cast();
    s.wait_effect_end(foe, Ef::NATURAL_ORDER_MAGIC_RESIST);
    assert_eq!(s.view(foe).armor, Fixed::ZERO);
    assert_eq!(s.view(foe).magic_resist, mr_before);

    // L20L (+150 Natural Order radius -> 525) reaches mid_foe at 450u.
    s.hero(et).talent(TalentSlot(4));
    s.wait_effect(mid_foe, Ef::NATURAL_ORDER_ARMOR);
}

#[test]
fn elder_titan_earth_splitter_delay_pull_slow_bkb_pierce_and_teardown() {
    let (mut s, [et, foe]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .level(25)
            .learn(Ab::EARTH_SPLITTER, 3)
            .talent(TalentSlot(7)),
        Seat::dire(HeroId::PUDGE).offset(500, 200).passive(),
    ])
    .build();
    s.activate_bkb(foe);

    let before_x = s.view(foe).pos.x;
    let mark = s.checkpoint();
    s.hero(et)
        .cast_on(Ab::EARTH_SPLITTER, arena_east(800))
        .until_cast();
    // L25R -60s CD: 90s -> 30s.
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(et).ability_cooldown_remaining(Ab::EARTH_SPLITTER),
        30.s(),
        "L25R Earth Splitter CD must be 30s"
    );

    s.wait_effect(foe, Ef::EARTH_SPLITTER);
    assert!(s.events_for(et).since(mark).damaged(foe).total() > 100);
    assert_eq!(
        s.view(foe).pos,
        Vec2 {
            x: before_x,
            y: ARENA_WEST.y
        }
    );

    // ResetHero tears down in-flight Earth Splitter cleanly.
    s.hero(et)
        .refresh()
        .cast_on(Ab::EARTH_SPLITTER, arena_east(800))
        .until_cast()
        .reset_hero();
    let mark_post = s.checkpoint();
    s.advance(3.5.s());
    s.expect_no_damage(et, mark_post, foe);
}

#[test]
fn natural_order_keeps_the_deployed_spirits_aura_during_break() {
    let (mut s, [et, foe]) = et_duel(
        20,
        &[(Ab::ANCESTRAL_SPIRIT, 4), (Ab::NATURAL_ORDER, 4)],
        HeroId::PUDGE,
        900,
    );
    s.hero(et)
        .cast_on(Ab::ANCESTRAL_SPIRIT, arena_east(900))
        .until_effect(foe, Ef::NATURAL_ORDER_MAGIC_RESIST);

    // Break ET: deployed Spirit keeps stripping foe's MR while ET's armor aura is suppressed.
    s.hero(et).break_passives(2.s());
    s.expect_status(et, StatusFlags::BROKEN);
    s.advance(500.ms());
    s.expect_effect(foe, Ef::NATURAL_ORDER_MAGIC_RESIST);
    assert_eq!(s.view(foe).magic_resist, Fixed::ZERO);
    s.expect_no_effect(foe, Ef::NATURAL_ORDER_ARMOR);
}

#[test]
fn echo_stomp_draft_without_astral_spirit_fires_both_damage_types() {
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [Ab::ECHO_STOMP, Ab::NATURAL_ORDER, Ab::BREATHE_FIRE],
            Ab::EARTH_SPLITTER,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [Ab::MEAT_HOOK, Ab::ROT, Ab::FLESH_HEAP],
            Ab::DISMEMBER,
        ),
    ];
    let (mut s, [et, foe]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(kits)
        .seats([
            Seat::rad(HeroId::ELDER_TITAN)
                .at(ARENA_WEST)
                .level(20)
                .skills(&[(Ab::ECHO_STOMP, 4), (Ab::NATURAL_ORDER, 4)]),
            Seat::dire(HeroId::PUDGE).east(200).passive(),
        ])
        .build();

    assert_echo_stomp_both_kinds(&mut s, et, foe);
    s.expect_effect(foe, Ef::NATURAL_ORDER_ARMOR);
    s.expect_no_effect(foe, Ef::NATURAL_ORDER_MAGIC_RESIST);
}

#[test]
fn undeployed_learned_spirit_supplies_native_magical_stomp() {
    let (mut s, [et, foe]) = et_duel(
        20,
        &[
            (Ab::ECHO_STOMP, 4),
            (Ab::ANCESTRAL_SPIRIT, 4),
            (Ab::NATURAL_ORDER, 4),
        ],
        HeroId::PUDGE,
        200,
    );
    s.hero(foe).level(20);

    // 1. Learned Spirit undeployed -> both Physical & Magical stomp fire at ET.
    assert_echo_stomp_both_kinds(&mut s, et, foe);

    // 2. Deploy and return Spirit, then Echo Stomp again -> both components still fire.
    s.hero(et)
        .cast_on(Ab::ANCESTRAL_SPIRIT, arena_offset(0, 500))
        .until_cast();
    wait_spirit(&mut s, et);
    s.hero(et)
        .cast(Ab::RETURN_SPIRIT)
        .until_effect(et, Ef::ANCESTRAL_SPIRIT_BUFF)
        .refresh();
    s.hero(foe).at(arena_east(200)).refresh();
    s.wait_effect_end(foe, Ef::ECHO_STOMP_SLEEP);
    assert_echo_stomp_both_kinds(&mut s, et, foe);
}

#[test]
fn a_drafted_meepo_clone_carries_its_own_natural_order() {
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [Ab::ECHO_STOMP, Ab::ANCESTRAL_SPIRIT, Ab::NATURAL_ORDER],
            Ab::DIVIDED_WE_STAND,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [Ab::MEAT_HOOK, Ab::ROT, Ab::FLESH_HEAP],
            Ab::DISMEMBER,
        ),
    ];
    let (mut s, [axe, foe]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(kits)
        .seats([
            Seat::rad(HeroId::AXE)
                .at(ARENA_WEST)
                .level(6)
                .skills(&[(Ab::NATURAL_ORDER, 1), (Ab::DIVIDED_WE_STAND, 1)]),
            Seat::dire(HeroId::PUDGE).east(300).passive(),
        ])
        .build();

    let clone = s.require_unit(axe, |u| {
        u.team == Team::Radiant && u.id != s.view(axe).id && u.kind == UnitKind::Hero
    });
    assert_eq!(s.unit_view(clone).ability_level(Ab::NATURAL_ORDER), Some(1));

    // Move prime Axe far away while keeping clone next to foe.
    s.unit(clone).at(arena_east(200));
    s.hero(axe).at(arena_east(-4000));
    s.wait_effect(foe, Ef::NATURAL_ORDER_ARMOR);
}

#[test]
fn elder_titan_astral_spirit_matches_move_speed_with_and_without_wind_lace() {
    for with_lace in [false, true] {
        let (mut s, [et, _]) = et_duel(1, &[(Ab::ANCESTRAL_SPIRIT, 1)], HeroId::AXE, 800);
        if with_lace {
            s.hero(et).item(ItemId::WIND_LACE);
        }
        let owner_ms = s.view(et).move_speed;
        s.hero(et)
            .cast_on(Ab::ANCESTRAL_SPIRIT, arena_east(250))
            .until_cast();
        let spirit = wait_spirit(&mut s, et);
        assert_eq!(s.unit_view(spirit).move_speed, owner_ms, "lace={with_lace}");
    }
}

#[test]
fn elder_titan_shard_echo_stomp_does_not_swap_while_frostbitten() {
    let (mut s, [et, cm]) = et_duel(
        7,
        &[(Ab::ANCESTRAL_SPIRIT, 1), (Ab::ECHO_STOMP, 1)],
        HeroId::CRYSTAL_MAIDEN,
        250,
    );
    s.hero(et).shard().disarm_self(20.s());
    s.hero(cm).level(7).learn(Ab::FROSTBITE, 4);

    s.hero(et)
        .toggle_auto(Ab::ECHO_STOMP)
        .cast_on(Ab::ANCESTRAL_SPIRIT, arena_east(480))
        .until_cast();
    s.hero(cm).cast_on(Ab::FROSTBITE, et).until_cast();
    s.wait_status(et, StatusFlags::ROOTED);
    let origin = s.view(et).pos;
    s.hero(et)
        .cast(Ab::ECHO_STOMP)
        .until_effect(cm, Ef::ECHO_STOMP_SLEEP);
    s.expect_status(et, StatusFlags::ROOTED);
    assert_eq!(s.view(et).pos, origin);
}

#[test]
fn elder_titan_echo_stomp_spirit_damage_and_sleep_match_742a() {
    let (mut s, [et, axe]) = et_duel(8, &[(Ab::ECHO_STOMP, 4)], HeroId::AXE, 200);
    let mr = s.view(axe).magic_resist;
    let magic_dmg = s
        .measure(axe, |s| {
            s.hero(et)
                .cast(Ab::ECHO_STOMP)
                .until_effect(axe, Ef::ECHO_STOMP_SLEEP);
            s.advance(100.ms());
        })
        .damaged(axe)
        .by_ability(Ab::ECHO_STOMP)
        .kind(DamageKind::Magical)
        .total();
    assert_eq!(
        s.view(axe).effect_duration(Ef::ECHO_STOMP_SLEEP),
        Some(4.4.s())
    );
    // One 200 magical packet, rounded up after resistance.
    let keep = 10_000 - dotaoss_core::magic_resist_bp(mr);
    assert_eq!(magic_dmg, (200 * keep + 9999) / 10_000);
}

/// Dota disarms enemies for the Echo Stomp sleep.
/// Rule class is sleep status.
#[test]
fn dotaoss_bug_echo_stomp_disarms_sleeping_enemies() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [titan, axe]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .learn(Ab::ECHO_STOMP, 1)
            .passive(),
        Seat::dire(HeroId::AXE).east(165).passive(),
    ])
    .build();
    s.hero(titan).cast(Ab::ECHO_STOMP).until_damage_on(axe);
    s.advance(200.ms());
    let sleeping = s.observe(axe);
    sleeping.stunned.assert_true();
    sleeping.disarmed.assert_true();
}
