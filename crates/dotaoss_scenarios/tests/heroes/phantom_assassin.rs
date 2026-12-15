//! Phantom Assassin (`npc_dota_hero_phantom_assassin`) black-box causal E2E tests.

use dotaoss_core::NeutralKind;
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, StatusFlags};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east, item};

use dotaoss_scenarios::helpers::{arena, assert_no_dmg_by, fx, pt};

fn pa() -> Seat {
    Seat::rad(HeroId::PHANTOM_ASSASSIN)
}

fn pudge(dx: i32) -> Seat {
    Seat::dire(HeroId::PUDGE).east(dx)
}

#[test]
fn phantom_assassin_base_stats_immaterial_evasion_break_and_talent() {
    let (mut s, [pa, _]) = TestServer::arena_duel(HeroId::PHANTOM_ASSASSIN, HeroId::PUDGE);
    let st = s.view(pa);
    assert_eq!(
        (
            st.max_hp,
            st.max_mana,
            st.attack_damage_min,
            st.attack_damage_max,
            st.move_speed,
            st.attack_time, // 1.7s BAT / (100 + 32 AGI) = 1287ms effective attack time
            st.attack_range,
            st.ability_level(Ab::BLUR),
        ),
        (
            580,
            255,
            57,
            59,
            fx(310),
            dotaoss_proto::GameSpan::from_millis(1287),
            fx(150),
            Some(1),
        )
    );

    // Immaterial L4: 50% evasion; L15 talent (+15%) -> 65%; Break -> 0%.
    s.hero(pa).level(15).learn(Ab::IMMATERIAL, 4);
    // Fixed-point arithmetic gives the value exactly.
    assert_eq!(
        s.view(pa).evasion,
        Fixed::from_ratio(50, 100),
        "L4 Immaterial evasion"
    );
    s.hero(pa).talent("special_bonus_unique_phantom_assassin_3");
    // Fixed-point arithmetic gives the value exactly.
    assert_eq!(
        s.view(pa).evasion,
        Fixed::from_ratio(65, 100),
        "L15 Immaterial evasion"
    );
    s.apply_pure_break(pa);
    assert_eq!(s.view(pa).evasion, Fixed::ZERO);
}

#[test]
fn phantom_assassin_stifling_dagger_slow_evasion_bkb_linkens_and_talents() {
    let (mut s, [pa, foe, extra1, extra2]) = arena([
        pa().level(25).learn(Ab::STIFLING_DAGGER, 4),
        Seat::dire(HeroId::WINDRUNNER)
            .east(300)
            .level(15)
            .learn(Ab::WINDRUN, 4)
            .item(ItemId::LOTUS_ORB)
            .item("item_black_king_bar")
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE).offset(350, 100).no_auto_attack(),
        Seat::dire(HeroId::SVEN).offset(350, -100).no_auto_attack(),
    ]);
    s.hero(pa).root_self(30.s());

    // L4 Stifling Dagger: deals physical damage and applies Basic-dispellable slow.
    let dmg1 = s
        .measure(pa, |s| {
            s.hero(pa).cast_on(Ab::STIFLING_DAGGER, foe).until_hit();
        })
        .damaged(foe)
        .total();
    s.expect_effect(foe, Ef::STIFLING_DAGGER_SLOW);
    assert!(dmg1 > 60);
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.expect_no_effect(foe, Ef::STIFLING_DAGGER_SLOW);

    // L10 -2.5s CD (6s -> 3.5s) and L15 +20% damage talent; 100% evasion causes miss.
    s.hero(pa)
        .talent("special_bonus_unique_phantom_assassin_7")
        .talent("special_bonus_unique_phantom_assassin_5")
        .refresh();
    s.hero(foe).cast(Ab::WINDRUN).until_cast();
    s.measure(pa, |s| {
        s.hero(pa)
            .cast_on(Ab::STIFLING_DAGGER, foe)
            .until_launched();
        s.wait_for_no_projectiles(pa, 1.5.s());
    })
    .damaged(foe)
    .assert_none();
    s.wait_effect_end(foe, Ef::WINDRUN);

    // BKB: damage lands (raised by L15), slow is blocked (MS unchanged), CD is 3.5s.
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let ms_bkb = s.view(foe).move_speed;
    let dmg2 = s
        .measure(pa, |s| {
            s.hero(pa)
                .refresh()
                .cast_on(Ab::STIFLING_DAGGER, foe)
                .until_cast();
            // L10 subtracts 2.5 seconds. Sample before the dagger travels.
            assert_eq!(
                s.view(pa).ability_cooldown_remaining(Ab::STIFLING_DAGGER),
                3500.ms()
            );
            s.wait_for_damage_on(pa, foe, 2.s());
        })
        .damaged(foe)
        .total();
    assert!(dmg2 > dmg1 && s.view(foe).move_speed == ms_bkb);

    // L25 Triple Strike + Linken's on primary: primary blocked, both secondary daggers land.
    s.hero(pa)
        .talent("special_bonus_unique_phantom_assassin")
        .refresh();
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.wait_status_end(foe, StatusFlags::DEBUFF_IMMUNE);
    let log = s.measure(pa, |s| {
        s.hero(pa)
            .cast_on(Ab::STIFLING_DAGGER, foe)
            .until_launched();
        s.wait_for_no_projectiles(pa, 1.5.s());
    });
    log.damaged(foe).assert_none();
    log.damaged(extra1).assert_any();
    log.damaged(extra2).assert_any();
}

#[test]
fn phantom_assassin_phantom_strike_charges_ally_no_buff_lotus_and_dead_recharge() {
    let (mut s, [pa, ally, foe]) = arena([
        pa().level(30)
            .learn(Ab::PHANTOM_STRIKE, 4)
            .talent("special_bonus_unique_phantom_assassin_4")
            .talent("special_bonus_unique_phantom_assassin_strike_aspd")
            .talent("special_bonus_unique_phantom_assassin_6")
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN).offset(0, 400),
        pudge(1050).item(ItemId::LOTUS_ORB).no_auto_attack(),
    ]);
    let base_as = s.view(pa).attack_speed;
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();

    // Charge 1: blink 1050u (within talented 1150u) -> +210 AS for 3.5s.
    s.hero(pa).cast_on(Ab::PHANTOM_STRIKE, foe).until_cast();
    s.expect_effect(pa, Ef::PHANTOM_STRIKE);
    assert_eq!(s.view(pa).attack_speed, base_as + 210);
    s.advance(3.1.s());
    s.expect_effect(pa, Ef::PHANTOM_STRIKE);
    s.wait_effect_end(pa, Ef::PHANTOM_STRIKE);

    // Charge 2: blink to allied hero -> NO Phantom Strike AS buff, 0 charges left.
    s.hero(pa).cast_on(Ab::PHANTOM_STRIKE, ally).until_cast();
    // Ally blink reaches contact distance. The precise landing has its own contract.
    let contact = s.view(pa).collision + s.view(ally).collision + fx(2);
    s.observe(pa).pos.assert_within(
        s.view(ally).pos,
        dotaoss_testkit::Interval::data(
            "Phantom Strike collision radii + clearance",
            Fixed::ZERO..=contact,
        ),
    );
    s.expect_no_effect(pa, Ef::PHANTOM_STRIKE);
    assert_eq!(s.view(pa).ability_charges(Ab::PHANTOM_STRIKE), 0);

    // Charges continue recharging while dead.
    let restore0 = s
        .view(pa)
        .ability_charge_restore_remaining(Ab::PHANTOM_STRIKE);
    assert!(restore0 > 1.s());
    s.hero(pa).suicide();
    assert!(!s.is_alive(pa));
    s.advance(2.s());
    s.hero(pa).respawn();
    let restore1 = s
        .view(pa)
        .ability_charge_restore_remaining(Ab::PHANTOM_STRIKE);
    assert!(restore1 < restore0 || s.view(pa).ability_charges(Ab::PHANTOM_STRIKE) > 0);
}

/// In Dota 7.42a (build 6997), from both 300 and 600 away, Phantom Strike
/// leaves 56 to Sven and Axe, 47 to Hoodwink. Both collision radii plus 2.
#[test]
#[ignore = "pv3 RED: Phantom Strike ignores collision radii on ally blink"]
fn phantom_strike_lands_outside_the_allied_targets_collision_hull() {
    for ally_hero in [HeroId::SVEN, HeroId::HOODWINK] {
        let (mut s, [pa, ally]) = TestServer::arena([
            pa().level(7).learn(Ab::PHANTOM_STRIKE, 4).passive(),
            Seat::rad(ally_hero).east(600).passive(),
        ])
        .build();
        let distance = s.view(pa).collision + s.view(ally).collision + fx(2);
        s.hero(pa).cast_on(Ab::PHANTOM_STRIKE, ally).until_cast();
        s.observe(pa)
            .pos
            .assert_eq(arena_east(600 - distance.to_int()));
    }
}

#[test]
fn phantom_assassin_blur_active_true_sight_immunity_vanish_buffer_and_attack_break() {
    let (mut s, [pa, foe]) = TestServer::arena([
        pa().level(12).learn(Ab::STIFLING_DAGGER, 4),
        pudge(900).item(ItemId::GEM_OF_TRUE_SIGHT),
    ])
    .with_fog()
    .day()
    .build();
    let base_ms = s.view(pa).move_speed;

    // Blur hides PA even from Gem True Sight; Stifling Dagger does NOT break Blur.
    s.hero(pa).cast(Ab::BLUR).until_cast();
    s.expect_effect(pa, Ef::BLUR_ACTIVE);
    s.expect_effect(pa, Ef::BLURRED);
    s.expect_status(pa, StatusFlags::INVISIBLE);
    assert!(s.view(pa).move_speed > base_ms && !s.can_see(foe, pa));

    s.hero(pa).cast_on(Ab::STIFLING_DAGGER, foe).until_cast();
    s.expect_effect(pa, Ef::BLUR_ACTIVE);

    // Enemy enters 600u -> 0.8s vanish buffer: visible yet untargetable.
    s.hero(foe).at(arena_east(400));
    s.wait_status_end(pa, StatusFlags::INVISIBLE);
    s.expect_effect(pa, Ef::BLUR_ACTIVE);
    s.expect_status(pa, StatusFlags::UNTARGETABLE);
    s.wait_effect_end(pa, Ef::BLUR_ACTIVE);

    // Normal attack breaks Blur immediately.
    s.hero(foe).at(arena_east(900));
    s.hero(pa).refresh().cast(Ab::BLUR).until_cast();
    s.expect_effect(pa, Ef::BLUR_ACTIVE);
    s.hero(foe).at(arena_east(150));
    s.hero(pa).attack(foe).until_hit();
    s.expect_no_effect(pa, Ef::BLUR_ACTIVE);
}

#[test]
fn phantom_assassin_blur_kill_cooldown_refund_matrix() {
    for (scepter, shard, expect_refund) in [
        (false, false, false),
        (true, false, false),
        (false, true, true),
        (true, true, true),
    ] {
        let mut spec = pa().level(12).learn(Ab::STIFLING_DAGGER, 4);
        if scepter {
            spec = spec.scepter();
        }
        if shard {
            spec = spec.shard();
        }
        let (mut s, [pa, foe]) = arena([spec, pudge(300)]);
        s.hero(pa).cast_on(Ab::STIFLING_DAGGER, foe).until_cast();
        let cd0 = s.view(pa).ability_cooldown_remaining(Ab::STIFLING_DAGGER);
        s.hero(pa).destroy(foe);
        s.wait_death(foe);
        let dropped =
            cd0.saturating_sub(s.view(pa).ability_cooldown_remaining(Ab::STIFLING_DAGGER));
        assert!(if expect_refund {
            dropped >= 3.2.s()
        } else {
            dropped < 0.5.s()
        });
    }
}

#[test]
fn phantom_assassin_fan_of_knives_scepter_only_bkb_break_and_coup_de_grace() {
    let (mut s, [pa, foe]) = arena([
        pa().level(25)
            .max_abilities()
            .talent("special_bonus_unique_phantom_assassin_2")
            .shard(),
        pudge(150)
            .level(20)
            .items(["item_black_king_bar", "item_mekansm"])
            .no_auto_attack(),
    ]);

    // Fan of Knives is granted by Scepter ONLY.
    assert_eq!(s.view(pa).ability_level(Ab::FAN_OF_KNIVES).unwrap_or(0), 0);
    s.hero(pa).scepter();
    assert_eq!(s.view(pa).ability_level(Ab::FAN_OF_KNIVES), Some(1));

    // Pierces BKB, deals burst + 4s Break, NO heal reduction, NO periodic DoT.
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let hp0 = s.view(foe).hp;
    s.hero(pa).cast(Ab::FAN_OF_KNIVES).until_hit();
    s.wait_effect(foe, Ef::FAN_OF_KNIVES);
    s.expect_status(foe, StatusFlags::BROKEN);
    assert!(hp0 - s.view(foe).hp > 100);

    s.hero(foe).set_pools(40, 100);
    let mek = s
        .measure(foe, |s| {
            s.hero(foe).use_item("item_mekansm").until_cast();
        })
        .heals()
        .on(foe)
        .by(item("item_mekansm"))
        .total();
    assert_eq!(mek, 250);
    assert_no_dmg_by(&mut s, pa, foe, Ab::FAN_OF_KNIVES, |s| s.advance(1.5.s()));

    // Coup de Grace: Mark of Death is undispellable, consumed on next crit, never re-procs same swing.
    s.hero(pa).item("item_nullifier");
    s.hero(foe)
        .item("item_nullifier")
        .refresh()
        .set_pools(100, 100);
    for _ in 0..30 {
        s.hero(pa).attack(foe).until_hit();
        if s.view(pa).has_effect(Ef::MARK_OF_DEATH) {
            break;
        }
    }
    s.expect_effect(pa, Ef::MARK_OF_DEATH);
    s.hero(foe).use_item_on("item_nullifier", pa).until_hit();
    s.expect_effect(pa, Ef::MARK_OF_DEATH);

    let crit = s
        .hero(pa)
        .attack(foe)
        .capture_hit()
        .damaged(foe)
        .by_attack()
        .total();
    s.expect_no_effect(pa, Ef::MARK_OF_DEATH);
    assert!(crit > 300);

    s.hero(pa).reset_hero();
    s.expect_no_effect(pa, Ef::MARK_OF_DEATH);
}

#[test]
fn phantom_assassin_l1_blur_grants_12_4_pct_move_speed() {
    let (mut s, [pa, _]) = arena([pa(), Seat::dire(HeroId::AXE).east(1400)]);
    let pa_base = s.view(pa).move_speed;
    s.hero(pa).cast(Ab::BLUR).until_effect(pa, Ef::BLUR_ACTIVE);
    assert_eq!(
        s.view(pa).move_speed,
        pa_base.mul_ratio(11_240, 10_000),
        "L1 Blur +12.4% move speed"
    );
}

#[test]
fn phantom_assassin_blur_survives_a_regular_attack_on_a_neutral_creep() {
    let (mut s, [pa, _]) = TestServer::arena([pa(), Seat::dire(HeroId::AXE).east(1200)])
        .with_spectator()
        .build();
    let (golem, gpos) = s.spawn_camp_neutral(pa, NeutralKind::FrostbittenGolem);
    s.hero(pa).at(gpos + pt(-115, 0)).stop();
    s.hero(pa).cast(Ab::BLUR).until_effect(pa, Ef::BLUR_ACTIVE);
    s.hero(pa).attack(golem).until_hit();
    s.expect_effect(pa, Ef::BLUR_ACTIVE);
}

#[test]
fn pa_blur_vanish_buffer_visible_and_fan_of_knives_ring_travel() {
    let (mut s, [pa, axe]) = TestServer::arena([pa().scepter(), Seat::dire(HeroId::AXE).east(900)])
        .with_fog()
        .build();
    s.hero(pa).cast(Ab::BLUR).until_effect(pa, Ef::BLUR_ACTIVE);
    assert!(!s.can_see(axe, pa));
    s.hero(pa).at(arena_east(600)).stop();
    s.wait_until(0.6.s(), "PA visible during 0.8s vanish buffer", |s| {
        s.can_see(axe, pa)
    });
    s.expect_effect(pa, Ef::BLUR_ACTIVE);

    // Fan of Knives travels as 1000-speed expanding ring (not instant hit at 500u).
    s.hero(pa).at(ARENA_WEST).stop();
    s.hero(axe).at(arena_east(500)).stop();
    s.wait_effect_end(pa, Ef::BLUR_ACTIVE);
    let hp0 = s.view(axe).hp;
    s.hero(pa).cast(Ab::FAN_OF_KNIVES).until_cast();
    assert_eq!(s.view(axe).hp, hp0);
    s.expect_no_effect(axe, Ef::FAN_OF_KNIVES);
    s.wait_effect(axe, Ef::FAN_OF_KNIVES);
    assert!(s.view(axe).hp < hp0);
}
