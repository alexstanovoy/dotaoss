//! Unstable Concoction & Throw (`alchemist_unstable_concoction`, `alchemist_unstable_concoction_throw`)
//! and Corrosive Weaponry (`alchemist_corrosive_weaponry`) tests.

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, EffectId as Ef, Fixed, HeroId, ItemId, StatusFlags, TalentSlot,
    Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::{alch_vs_sven, fx};

#[test]
fn unstable_concoction_brew_movespeed_ranks_1_to_4_cd_and_octarine() {
    // Unstable Concoction brew: mana 100 (L10 Alch max_mana 567 -> 467), CD 17s (starts on brew;
    // Octarine Core -20% CDR in 7.42a -> 13.6s), MS bonus = 4/8/12/16% on 290 -> 301.6/313.2/324.8/336.4.
    let (mut s, [alch, foe]) = alch_vs_sven(10, &[(Ab::UNSTABLE_CONCOCTION, 1)], 500);
    s.advance(100.ms());
    s.observe(alch).move_speed.assert_eq(fx(290));
    s.observe(alch).max_mana.assert_eq(567);

    let expected_ms = [
        (1, Fixed::from_ratio(301, 1)..=Fixed::from_ratio(302, 1)),
        (2, Fixed::from_ratio(313, 1)..=Fixed::from_ratio(314, 1)),
        (3, Fixed::from_ratio(324, 1)..=Fixed::from_ratio(325, 1)),
        (4, Fixed::from_ratio(336, 1)..=Fixed::from_ratio(337, 1)),
    ];
    for (rank, ms_range) in expected_ms {
        if rank > 1 {
            s.hero(alch).learn(Ab::UNSTABLE_CONCOCTION, 1);
        }
        s.hero(alch).refresh_hero(true, true);
        s.hero(alch)
            .cast(Ab::UNSTABLE_CONCOCTION)
            .until_effect(alch, Ef::UNSTABLE_CONCOCTION_BREW);
        s.advance(100.ms());
        s.observe(alch)
            .mana
            .assert_in(Interval::data("L10 mana 567 - 100 + 0.1s regen", 466..=469));
        s.observe(alch)
            .ability(Ab::UNSTABLE_CONCOCTION)
            .cooldown
            .assert_in(Interval::data("Concoction CD 17s", 16.5.s()..=17.0.s()));
        s.observe(alch)
            .move_speed
            .assert_in(Interval::data(&format!("R{rank} brew MS"), ms_range));
        s.hero(alch)
            .cast_on(Ab::UNSTABLE_CONCOCTION_THROW, foe)
            .until_cast();
        s.advance(800.ms());
    }

    // Octarine Core (-20% CDR in 7.42a): 17s * 0.80 = 13.6s.
    s.hero(alch)
        .item("item_octarine_core")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(alch)
        .cast(Ab::UNSTABLE_CONCOCTION)
        .until_effect(alch, Ef::UNSTABLE_CONCOCTION_BREW);
    s.advance(100.ms());
    s.observe(alch)
        .ability(Ab::UNSTABLE_CONCOCTION)
        .cooldown
        .assert_in(Interval::data(
            "Concoction CD with Octarine 13.6s - 0.1s",
            13.2.s()..=13.7.s(),
        ));
}

#[test]
fn unstable_concoction_ranks_1_to_4_full_brew_damage_and_max_stun() {
    // Full brew (5.0s) Physical damage: 150 / 220 / 290 / 360.
    // On L1 Sven (armor 3.0 -> phys mult 1 / 1.18 = 0.847458): 127 / 186 / 246 / 305.
    // Max stun: 1.7 / 2.2 / 2.7 / 3.2s.
    let (mut s, [alch, foe]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(10)
            .skills(&[(Ab::UNSTABLE_CONCOCTION, 1)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(200)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let cases = [
        (1, 127, 1.55.s(), 1.95.s()),
        (2, 186, 2.05.s(), 2.45.s()),
        (3, 246, 2.55.s(), 2.95.s()),
        (4, 305, 3.05.s(), 3.45.s()),
    ];
    for (rank, exp_dmg, still_stunned_at, unstunned_at) in cases {
        if rank > 1 {
            s.hero(alch).learn(Ab::UNSTABLE_CONCOCTION, 1);
        }
        s.hero(alch).refresh_hero(true, true);
        s.hero(foe).refresh_hero(false, true);
        s.hero(alch)
            .cast(Ab::UNSTABLE_CONCOCTION)
            .until_effect(alch, Ef::UNSTABLE_CONCOCTION_BREW);
        s.advance(5.05.s());
        let mk = s.checkpoint();
        s.hero(alch)
            .cast_on(Ab::UNSTABLE_CONCOCTION_THROW, foe)
            .until_hit_on(foe);
        s.observe_damage_since(mk, foe)
            .by_ability(Ab::UNSTABLE_CONCOCTION_THROW)
            .assert_in(Interval::data(
                &format!("R{rank} full brew dmg"),
                exp_dmg - 1..=exp_dmg + 1,
            ));
        s.observe(foe).stunned.assert_true();
        s.advance(still_stunned_at);
        s.observe(foe).stunned.assert_true();
        s.advance(unstunned_at - still_stunned_at);
        s.observe(foe).stunned.assert_false();
    }
}

#[test]
fn unstable_concoction_partial_brew_snapshots_on_throw_not_flight() {
    // Live Dota 7029 verified: R4 Unstable Concoction stops brewing upon throw (does NOT scale
    // during projectile flight). 2.0s brew + 0.2s throw cast point = ~2.2s/5.0s of 360 * 0.8475 = 136..139.
    let (mut s, [alch, foe]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(10)
            .skills(&[(Ab::UNSTABLE_CONCOCTION, 4)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(750)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: full 5.0s brew from 750u caps at 360 raw -> 305 dmg.
    s.hero(alch)
        .cast(Ab::UNSTABLE_CONCOCTION)
        .until_effect(alch, Ef::UNSTABLE_CONCOCTION_BREW);
    s.advance(5.05.s());
    let m_ctrl = s.checkpoint();
    s.hero(alch)
        .cast_on(Ab::UNSTABLE_CONCOCTION_THROW, foe)
        .until_hit_on(foe);
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::UNSTABLE_CONCOCTION_THROW)
        .assert_in(Interval::data("Full-brew control 305 dmg", 304..=306));
    s.wait_status_end(foe, StatusFlags::STUNNED);

    // Partial 2.0s brew thrown from 750u (~0.83s flight): damage ~136..140 (NOT ~183).
    s.hero(alch).refresh_hero(true, true);
    s.hero(alch)
        .cast(Ab::UNSTABLE_CONCOCTION)
        .until_effect(alch, Ef::UNSTABLE_CONCOCTION_BREW);
    s.advance(2.0.s());
    let mk = s.checkpoint();
    s.hero(alch)
        .cast_on(Ab::UNSTABLE_CONCOCTION_THROW, foe)
        .until_hit_on(foe);
    s.observe_damage_since(mk, foe)
        .by_ability(Ab::UNSTABLE_CONCOCTION_THROW)
        .assert_in(Interval::data(
            "R4 2.0s brew + 0.2s cast point (snapshotted on throw, ~136..140)",
            133..=142,
        ));
}

#[test]
fn unstable_concoction_l20l_max_damage_l10l_radius_and_heroes_only_splash() {
    // R4 + L20L TalentSlot::of::<4>() (+400 max dmg -> 760 raw * 0.8475 = 644 dmg on L1 Sven).
    // Bare radius = 250 (+24 hull -> misses bystander at 320u); L10L TalentSlot::of::<0>() (+150 -> 400) hits 320u!
    // Splash affects enemy heroes only (lane creep at 120u is NOT stunned!).
    let (mut s, [alch, primary, bystander]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(20)
            .skills(&[(Ab::UNSTABLE_CONCOCTION, 4)])
            .talent(TalentSlot::of::<4>()),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(300)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(620)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(alch, Team::Dire, arena_east(420));
    s.advance(100.ms());

    // Without L10L: bystander at 320u missed; primary takes 644 dmg; creep at 120u NOT stunned.
    s.hero(alch)
        .cast(Ab::UNSTABLE_CONCOCTION)
        .until_effect(alch, Ef::UNSTABLE_CONCOCTION_BREW);
    s.advance(5.05.s());
    let m1 = s.checkpoint();
    s.hero(alch)
        .cast_on(Ab::UNSTABLE_CONCOCTION_THROW, primary)
        .until_hit_on(primary);
    s.advance(100.ms());
    s.observe_damage_since(m1, primary)
        .by_ability(Ab::UNSTABLE_CONCOCTION_THROW)
        .assert_in(Interval::data("R4 + L20L 760 * 0.8475 = 644", 642..=646));
    s.observe_damage_since(m1, bystander).assert_eq(0);
    s.observe(bystander).stunned.assert_false();
    s.observe(creep).stunned.assert_false();

    // Learn L10L (+150 radius -> 400u): now bystander at 320u IS hit and stunned!
    s.wait_status_end(primary, StatusFlags::STUNNED);
    s.hero(alch)
        .talent(TalentSlot::of::<0>())
        .refresh_hero(true, true);
    s.hero(alch)
        .cast(Ab::UNSTABLE_CONCOCTION)
        .until_effect(alch, Ef::UNSTABLE_CONCOCTION_BREW);
    s.advance(5.05.s());
    let m2 = s.checkpoint();
    s.hero(alch)
        .cast_on(Ab::UNSTABLE_CONCOCTION_THROW, primary)
        .until_hit_on(primary);
    s.advance(100.ms());
    s.observe_damage_since(m2, bystander)
        .by_ability(Ab::UNSTABLE_CONCOCTION_THROW)
        .assert_in(Interval::data(
            "L10L splash hits bystander at 320u",
            642..=646,
        ));
    s.observe(bystander).stunned.assert_true();
}

#[test]
fn unstable_concoction_self_detonation_aoe_and_euls_dodge() {
    // At 5.5s unthrown: self-detonates on Alchemist AND nearby enemy in 250u radius.
    // Under Eul's (invulnerable) at 5.5s: avoids self-damage and self-stun.
    let (mut s, [alch, foe]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(10)
            .skills(&[(Ab::UNSTABLE_CONCOCTION, 4)])
            .items(["item_cyclone", "item_heart"]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(150)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Normal self-detonation at 5.5s damages and stuns both Alchemist and nearby Sven.
    let m1 = s.checkpoint();
    s.hero(alch)
        .cast(Ab::UNSTABLE_CONCOCTION)
        .until_effect(alch, Ef::UNSTABLE_CONCOCTION_BREW);
    s.wait_effect_end(alch, Ef::UNSTABLE_CONCOCTION_BREW);
    s.advance(100.ms());
    s.observe(alch).stunned.assert_true();
    s.observe(foe).stunned.assert_true();
    s.observe_damage_since(m1, foe).assert_in(Interval::data(
        "Self-detonate hits nearby Sven for 305",
        304..=306,
    ));
    s.wait_status_end(alch, StatusFlags::STUNNED);
    s.wait_status_end(foe, StatusFlags::STUNNED);

    // 2. Under Eul's invulnerability at 5.5s: Alchemist takes 0 damage and is not stunned after Eul's.
    s.hero(alch).refresh_hero(true, true);
    s.hero(alch)
        .cast(Ab::UNSTABLE_CONCOCTION)
        .until_effect(alch, Ef::UNSTABLE_CONCOCTION_BREW);
    s.advance(4.5.s());
    let m2 = s.checkpoint();
    s.hero(alch).use_item_on("item_cyclone", alch).until_cast();
    s.advance(3.0.s());
    s.observe(alch).stunned.assert_false();
    s.observe_damage_since(m2, alch).assert_eq(0);
}

#[test]
fn unstable_concoction_self_detonation_can_kill_low_hp_alchemist() {
    // Self-detonation at 5.5s is lethal (denies Alchemist) when Alch is at 50 HP.
    let (mut s, [alch, _]) = alch_vs_sven(10, &[(Ab::UNSTABLE_CONCOCTION, 4)], 800);
    s.set_hp(alch, 50);
    s.advance(100.ms());
    s.hero(alch)
        .cast(Ab::UNSTABLE_CONCOCTION)
        .until_effect(alch, Ef::UNSTABLE_CONCOCTION_BREW);
    s.advance(5.7.s());
    s.observe(alch).alive.assert_false();
}

#[test]
fn unstable_concoction_self_detonation_under_bkb_blocks_stun_keeps_physical_damage() {
    // Both live Dota 7029 and dotaoss: BKB blocks Unstable Concoction self-stun while Physical
    // self-damage still applies (360 raw on L10 Alch armor 5.417 -> mult 0.7547 -> 272 dmg).
    let (mut s, [alch, _]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(10)
            .skills(&[(Ab::UNSTABLE_CONCOCTION, 4)])
            .items(["item_black_king_bar", "item_heart"]),
        Seat::dire(HeroId::SVEN).level(1).east(800),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(alch)
        .cast(Ab::UNSTABLE_CONCOCTION)
        .until_effect(alch, Ef::UNSTABLE_CONCOCTION_BREW);
    s.advance(4.0.s());
    s.hero(alch).use_item("item_black_king_bar").until_cast();
    s.observe(alch).debuff_immune.assert_true();
    let mk = s.checkpoint();
    s.advance(1.8.s());
    s.observe(alch).stunned.assert_false();
    s.observe_damage_since(mk, alch).assert_in(Interval::data(
        "BKB blocks self-stun, Physical self-dmg 272 lands",
        270..=275,
    ));
}

#[test]
fn unstable_concoction_linkens_lotus_and_strong_vs_basic_dispel() {
    // 1. Linken's Sphere blocks Throw on primary AND prevents AoE splash on adjacent bystander.
    // 2. Lotus Orb reflects brewed Concoction back at Alchemist without Corrosive Weaponry.
    // 3. Basic dispel does NOT remove Concoction stun; Strong dispel DOES remove it.
    let (mut s, [alch, target, bystander]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(15)
            .skills(&[(Ab::UNSTABLE_CONCOCTION, 4), (Ab::CORROSIVE_WEAPONRY, 4)])
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN).level(1).east(350).items([
            "item_sphere",
            "item_lotus_orb",
            "item_heart",
        ]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(480)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(alch)
        .cast(Ab::UNSTABLE_CONCOCTION)
        .until_effect(alch, Ef::UNSTABLE_CONCOCTION_BREW);
    s.advance(3.0.s());
    let m_link = s.checkpoint();
    s.hero(alch)
        .cast_on(Ab::UNSTABLE_CONCOCTION_THROW, target)
        .until_cast();
    s.advance(700.ms());
    s.observe(target).stunned.assert_false();
    s.observe_damage_since(m_link, target).assert_eq(0);
    s.observe(bystander).stunned.assert_false();
    s.observe_damage_since(m_link, bystander).assert_eq(0);

    s.hero(alch).refresh_hero(true, true);
    s.hero(alch)
        .cast(Ab::UNSTABLE_CONCOCTION)
        .until_effect(alch, Ef::UNSTABLE_CONCOCTION_BREW);
    s.advance(2.5.s());
    s.hero(target)
        .use_item_on("item_lotus_orb", target)
        .until_effect(target, Ef::LOTUS_ORB_ACTIVE);
    s.hero(alch)
        .cast_on(Ab::UNSTABLE_CONCOCTION_THROW, target)
        .until_hit_on(target);
    s.wait_status(alch, StatusFlags::STUNNED);
    s.observe(alch).stunned.assert_true();
    s.observe(alch)
        .has_effect(Ef::CORROSIVE_WEAPONRY)
        .assert_false();

    s.dispel(target, false, false);
    s.observe(target).stunned.assert_true();
    s.dispel(target, true, false);
    s.observe(target).stunned.assert_false();
}

#[test]
fn unstable_concoction_target_restrictions_and_undisjointable_by_blink() {
    // 1. Throw rejects enemy lane creep and ally hero.
    // 2. Live Dota 7029 verified: Unstable Concoction Throw is UNDISJOINTABLE by Blink Dagger;
    //    blinking 850u east mid-flight still gets hit and stunned upon arrival (~1.72s total flight).
    let (mut s, [alch, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(10)
            .skills(&[(Ab::UNSTABLE_CONCOCTION, 4)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(700)
            .items(["item_blink", "item_heart"]),
        Seat::rad(HeroId::LION).east(200),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(alch, Team::Dire, arena_east(300));
    s.advance(100.ms());

    s.hero(alch)
        .cast(Ab::UNSTABLE_CONCOCTION)
        .until_effect(alch, Ef::UNSTABLE_CONCOCTION_BREW);
    s.advance(2.0.s());
    s.hero(alch)
        .try_cast_on(Ab::UNSTABLE_CONCOCTION_THROW, creep)
        .expect_any_rejected();
    s.hero(alch)
        .try_cast_on(Ab::UNSTABLE_CONCOCTION_THROW, ally)
        .expect_any_rejected();

    let mk = s.checkpoint();
    s.hero(alch)
        .cast_on(Ab::UNSTABLE_CONCOCTION_THROW, foe)
        .until_cast();
    s.advance(200.ms());
    s.hero(foe)
        .use_item_on("item_blink", arena_east(1550))
        .until_cast();
    s.advance(1.8.s());
    s.observe(foe).stunned.assert_true();
    s.observe_damage_since(mk, foe).assert_in(Interval::data(
        "Undisjointable Concoction Throw hits blinked Sven for ~141",
        135..=148,
    ));
}

#[test]
fn unstable_concoction_interrupts_tp_scroll_and_scales_with_status_resistance() {
    // 1. Concoction Throw cancels enemy TP Scroll channel.
    // 2. Sange & Yasha (20% status resistance) reduces R4 full-brew stun (3.2s * 0.8 = 2.56s).
    let (mut s, [alch, foe]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(10)
            .skills(&[(Ab::UNSTABLE_CONCOCTION, 4)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(300)
            .items(["item_sange_and_yasha", "item_heart"]),
    ])
    .passive()
    .build();
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());

    s.hero(alch)
        .cast(Ab::UNSTABLE_CONCOCTION)
        .until_effect(alch, Ef::UNSTABLE_CONCOCTION_BREW);
    s.advance(5.05.s());
    s.hero(foe).use_item_on(
        "item_tpscroll",
        dotaoss_proto::Vec2::from_ints(15_000, 15_000),
    );
    s.advance(100.ms());
    s.hero(alch)
        .cast_on(Ab::UNSTABLE_CONCOCTION_THROW, foe)
        .until_hit_on(foe);
    s.observe(foe).stunned.assert_true();
    s.advance(2.2.s());
    s.observe(foe).stunned.assert_true();
    s.advance(700.ms());
    s.observe(foe).stunned.assert_false();
    s.observe(foe).pos.assert_within(
        arena_east(300),
        Interval::data("TP cancelled by Concoction stun", fx(0)..=fx(24)),
    );
}

#[test]
fn corrosive_weaponry_base_damage_only_l10r_fresh_hit_and_expiry() {
    // Corrosive Weaponry: 2 stacks/attack, 4.0s duration, R4 = 4%/stack (+1% with L10R = 5%/stack).
    // Reduces BASE attack damage only (Rapier +350 bonus damage unaffected!).
    // L1 Sven (65 base) + Heart (+47 STR = +47 base -> 112 base) + Rapier (+350 bonus) = 462 total.
    let (mut s, [alch, foe]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(10)
            .skills(&[(Ab::CORROSIVE_WEAPONRY, 4)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(120)
            .items(["item_rapier", "item_heart"]),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.observe(foe).move_speed.assert_eq(fx(325));
    s.observe(foe).attack_damage.assert_eq(462);

    // 1 attack = 2 stacks @ R4 (4%/stack = 8%):
    //   MS: 325 * 0.92 = 299.
    //   Base dmg cut: 112 * 0.08 = 8.96 -> 462 - 8 = 454 (Rapier +350 untouched!).
    s.hero(alch).attack(foe).until_hit_on(foe);
    s.hero(alch).stop();
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::CORROSIVE_WEAPONRY)
        .assert_true();
    s.observe(foe).move_speed.assert_eq(fx(299));
    s.observe(foe).attack_damage.assert_in(Interval::data(
        "2 stacks R4 cut 8% of 112 base dmg",
        453..=455,
    ));

    // Wait past 4.0s duration -> debuff expires completely.
    s.advance(4.2.s());
    s.observe(foe)
        .has_effect(Ef::CORROSIVE_WEAPONRY)
        .assert_false();
    s.observe(foe).move_speed.assert_eq(fx(325));
    s.observe(foe).attack_damage.assert_eq(462);

    // Learn L10R (+1% -> 5%/stack) and apply a fresh attack (2 stacks = 10% slow -> 325 * 0.90 = 292.5).
    s.hero(alch).talent(TalentSlot::of::<1>());
    s.advance(100.ms());
    s.hero(alch).attack(foe).until_hit_on(foe);
    s.hero(alch).stop();
    s.advance(100.ms());
    s.observe(foe).move_speed.assert_in(Interval::data(
        "Fresh 2 stacks R4+L10R 10% slow on 325 = 292.5",
        Fixed::from_ratio(292, 1)..=Fixed::from_ratio(293, 1),
    ));
}

#[test]
fn corrosive_weaponry_break_dispel_bkb_and_concoction_stacks() {
    // 1. Basic dispel removes Corrosive Weaponry.
    // 2. Break suppresses applying Corrosive Weaponry on attacks AND on Concoction Throw.
    // 3. Unbroken 2.5s brew Concoction Throw applies Corrosive Weaponry stacks.
    let (mut s, [alch, foe]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(12)
            .skills(&[(Ab::UNSTABLE_CONCOCTION, 4), (Ab::CORROSIVE_WEAPONRY, 4)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(120)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Attack applies debuff -> Basic Dispel removes it.
    s.hero(alch).attack(foe).until_hit_on(foe);
    s.hero(alch).stop();
    s.observe(foe)
        .has_effect(Ef::CORROSIVE_WEAPONRY)
        .assert_true();
    s.dispel(foe, false, false);
    s.observe(foe)
        .has_effect(Ef::CORROSIVE_WEAPONRY)
        .assert_false();

    // Under Break: Alchemist melee attacks do NOT apply Corrosive Weaponry.
    s.hero(foe).control(alch, ControlKind::Break, 4.s());
    s.advance(100.ms());
    s.hero(alch).attack(foe).until_hit_on(foe);
    s.hero(alch).stop();
    s.observe(foe)
        .has_effect(Ef::CORROSIVE_WEAPONRY)
        .assert_false();

    // Wait for Break end; unbroken 2.5s brew Concoction Throw DOES apply Corrosive Weaponry.
    s.wait_status_end(alch, StatusFlags::BROKEN);
    s.hero(alch).refresh_hero(true, true);
    s.hero(alch)
        .cast(Ab::UNSTABLE_CONCOCTION)
        .until_effect(alch, Ef::UNSTABLE_CONCOCTION_BREW);
    s.advance(2.5.s());
    s.hero(alch)
        .cast_on(Ab::UNSTABLE_CONCOCTION_THROW, foe)
        .until_hit_on(foe);
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::CORROSIVE_WEAPONRY)
        .assert_true();
    s.observe(foe).move_speed.assert_in(Interval::data(
        "Concoction 2.5s brew Corrosive Weaponry slow",
        fx(273)..=fx(299),
    ));
}

#[test]
fn corrosive_weaponry_concoction_applies_stacks_when_broken_before_throw() {
    // Live Dota 7029: while Alchemist is Broken, melee attacks do NOT apply Corrosive Weaponry
    // (the control), but Unstable Concoction Throw STILL applies Corrosive Weaponry
    // (`modifier_alchemist_corrosive_weaponry_debuff = true`).
    let (mut s, [alch, foe]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(12)
            .skills(&[(Ab::UNSTABLE_CONCOCTION, 4), (Ab::CORROSIVE_WEAPONRY, 4)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(120)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(alch)
        .cast(Ab::UNSTABLE_CONCOCTION)
        .until_effect(alch, Ef::UNSTABLE_CONCOCTION_BREW);
    s.advance(2.0.s());
    s.hero(foe).control(alch, ControlKind::Break, 4.s());
    s.advance(100.ms());
    // Control: melee attack while Broken applies no Corrosive Weaponry.
    s.observe(alch).broken.assert_true();
    s.hero(alch).attack(foe).until_hit_on(foe);
    s.hero(alch).stop();
    s.observe(foe)
        .has_effect(Ef::CORROSIVE_WEAPONRY)
        .assert_false();

    // Throw while Broken: live Dota 7029 applies Corrosive Weaponry.
    s.hero(alch)
        .cast_on(Ab::UNSTABLE_CONCOCTION_THROW, foe)
        .until_hit_on(foe);
    s.observe(foe).stunned.assert_true();
    s.observe(foe)
        .has_effect(Ef::CORROSIVE_WEAPONRY)
        .assert_true();
}

#[test]
fn corrosive_weaponry_manta_illusions_do_not_apply_stacks() {
    // Manta illusions of Alchemist do NOT apply Corrosive Weaponry on attack.
    let (mut s, [alch, foe]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(12)
            .skills(&[(Ab::CORROSIVE_WEAPONRY, 4)])
            .item("item_manta"),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(200)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(alch).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(alch, 0);
    s.unit(ill).at(arena_east(120)).hold();
    s.advance(100.ms());
    s.unit(ill).attack(foe).until_hit_on(foe);
    s.unit(ill).stop();
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::CORROSIVE_WEAPONRY)
        .assert_false();
}

#[test]
fn unstable_concoction_throw_full_brew_stun_uses_throw_kv_3_25s() {
    // R4 full brew: the throw's own KV says max_stun 3.25s (97.5 ticks); the brewing ability's KV
    // says 3.2s (96 ticks). Live Dota 7029 keeps the target stunned 97 ticks after impact and frees
    // it at 98.
    let (mut s, [alch, foe]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(10)
            .skills(&[(Ab::UNSTABLE_CONCOCTION, 4)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(200)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(alch)
        .cast(Ab::UNSTABLE_CONCOCTION)
        .until_effect(alch, Ef::UNSTABLE_CONCOCTION_BREW);
    s.advance(5.05.s());
    s.hero(alch)
        .cast_on(Ab::UNSTABLE_CONCOCTION_THROW, foe)
        .until_hit_on(foe);
    // Control: still stunned 95 ticks after impact.
    s.advance(3.1.s());
    s.advance(33.ms());
    s.advance(33.ms());
    s.observe(foe).stunned.assert_true();
    // 96 ticks: past 3.2s, inside 3.25s.
    s.advance(33.ms());
    s.observe(foe).stunned.assert_true();
    // Control: free 99 ticks after impact.
    s.advance(100.ms());
    s.observe(foe).stunned.assert_false();
}

#[test]
fn unstable_concoction_throw_l10l_radius_uses_throw_kv() {
    // R4 + L10L full-brew throw at `primary` (east 500): a bystander 395u away is stunned; one 410u
    // away is missed in live Dota 7029 (375 radius + 24 hull = 399 reach).
    let (mut s, [alch, primary, near, far]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(20)
            .skills(&[(Ab::UNSTABLE_CONCOCTION, 4)])
            .talent(TalentSlot::of::<0>()),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(500)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(105)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(910)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(alch)
        .cast(Ab::UNSTABLE_CONCOCTION)
        .until_effect(alch, Ef::UNSTABLE_CONCOCTION_BREW);
    s.advance(5.05.s());
    let m = s.checkpoint();
    s.hero(alch)
        .cast_on(Ab::UNSTABLE_CONCOCTION_THROW, primary)
        .until_hit_on(primary);
    s.advance(100.ms());
    // Controls: the target and the 395u bystander are stunned.
    s.observe(primary).stunned.assert_true();
    s.observe(near).stunned.assert_true();
    // The 410u bystander is outside the throw's 375 radius in live Dota 7029.
    s.observe(far).stunned.assert_false();
    s.observe_damage_since(m, far).assert_eq(0);
}

#[test]
fn unstable_concoction_throw_physical_damage_hits_bkb_target_and_bystander() {
    // R4 Unstable Concoction Throw deals Physical damage (360 max at 5.0s; ~195 at 2.5s + 0.2s
    // cast point). On live Dota 7.42a (`build 7029`), BKB blocks the stun but Physical damage
    // still lands on both a target who pops BKB mid-flight and a BKB bystander within 250u splash.
    let (mut s, [alch, primary, bkb_bystander, ctrl]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(10)
            .skills(&[(Ab::UNSTABLE_CONCOCTION, 4)]),
        Seat::dire(HeroId::AXE)
            .level(10)
            .east(600)
            .items(["item_black_king_bar", "item_heart"]),
        Seat::dire(HeroId::AXE)
            .level(10)
            .offset(600, 120)
            .items(["item_black_king_bar", "item_heart"]),
        Seat::dire(HeroId::AXE)
            .level(10)
            .offset(600, -120)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(alch)
        .cast(Ab::UNSTABLE_CONCOCTION)
        .until_effect(alch, Ef::UNSTABLE_CONCOCTION_BREW);
    s.advance(2.5.s());
    s.hero(bkb_bystander)
        .use_item("item_black_king_bar")
        .until_cast();
    let mk = s.checkpoint();
    s.hero(alch)
        .cast_on(Ab::UNSTABLE_CONCOCTION_THROW, primary)
        .until_cast();
    s.advance(250.ms());
    s.hero(primary).use_item("item_black_king_bar").until_cast();
    s.advance(1.2.s());

    // Positive control: non-BKB bystander 120u away takes splash Physical damage and is stunned.
    s.observe(ctrl).stunned.assert_true();
    s.observe_damage_since(mk, ctrl)
        .by_ability(Ab::UNSTABLE_CONCOCTION_THROW)
        .assert_in(Interval::data(
            "Non-BKB bystander takes 2.5s R4 Concoction Physical splash",
            115..=170,
        ));
    // BKB blocks stun on both primary and BKB bystander, but Physical damage still lands on both.
    s.observe(primary).stunned.assert_false();
    s.observe(bkb_bystander).stunned.assert_false();
    s.observe_damage_since(mk, primary)
        .by_ability(Ab::UNSTABLE_CONCOCTION_THROW)
        .assert_in(Interval::data(
            "Primary popping BKB mid-flight still takes Physical Concoction damage",
            115..=170,
        ));
    s.observe_damage_since(mk, bkb_bystander)
        .by_ability(Ab::UNSTABLE_CONCOCTION_THROW)
        .assert_in(Interval::data(
            "BKB bystander 120u away still takes Physical Concoction splash",
            115..=170,
        ));
}

#[test]
fn unstable_concoction_self_detonation_physical_damage_hits_nearby_bkb_enemy() {
    // R4 Unstable Concoction self-detonation at 5.5s deals 360 raw Physical damage within 250u.
    // On live Dota 7.42a (`build 7029`), a nearby BKB enemy avoids the stun but still takes the
    // armor-reduced Physical splash damage, just like BKB Alchemist himself.
    let (mut s, [alch, bkb_foe, ctrl_foe]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(10)
            .skills(&[(Ab::UNSTABLE_CONCOCTION, 4)])
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .level(10)
            .east(120)
            .items(["item_black_king_bar", "item_heart"]),
        Seat::dire(HeroId::AXE)
            .level(10)
            .offset(0, 120)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(alch)
        .cast(Ab::UNSTABLE_CONCOCTION)
        .until_effect(alch, Ef::UNSTABLE_CONCOCTION_BREW);
    s.advance(4.2.s());
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    let mk = s.checkpoint();
    s.advance(1.6.s());

    // Positive control: non-BKB enemy 120u away takes full Physical splash and is stunned.
    s.observe(ctrl_foe).stunned.assert_true();
    s.observe_damage_since(mk, ctrl_foe)
        .assert_in(Interval::data(
            "Non-BKB enemy takes 360 raw Physical self-detonation splash",
            200..=300,
        ));
    // BKB enemy avoids stun, yet still takes armor-reduced Physical splash on live Dota 7029.
    s.observe(bkb_foe).stunned.assert_false();
    s.observe_damage_since(mk, bkb_foe)
        .assert_in(Interval::data(
            "BKB enemy 120u away takes Physical self-detonation splash",
            200..=300,
        ));
}

#[test]
fn unstable_concoction_five_second_brew_applies_six_corrosive_weaponry_stacks() {
    // Live Dota 7.42a (`build 7029`): R4 Corrosive Weaponry slows MS by 4% per stack.
    // On L10 Axe (315 MS):
    //   - 0.5 s brew throw -> 1 stack (-4% -> 302.4 MS) [control].
    //   - 5.0 s brew throw (+0.2 s cast point) -> 6 stacks (-24% -> 239.4 MS) on live 7029,
    //     whereas dotaoss clamps elapsed brew ticks at 5.0 s -> 5 stacks (-20% -> 252.0 MS).
    let (mut s, [alch, foe]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(10)
            .skills(&[(Ab::UNSTABLE_CONCOCTION, 4), (Ab::CORROSIVE_WEAPONRY, 4)]),
        Seat::dire(HeroId::AXE)
            .level(10)
            .east(300)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.observe(foe).move_speed.assert_eq(fx(315));

    // Positive control: 0.5 s brew throw applies 1 stack (-4% of 315 = 302.4 MS) in both engines.
    s.hero(alch)
        .cast(Ab::UNSTABLE_CONCOCTION)
        .until_effect(alch, Ef::UNSTABLE_CONCOCTION_BREW);
    s.advance(500.ms());
    s.hero(alch)
        .cast_on(Ab::UNSTABLE_CONCOCTION_THROW, foe)
        .until_effect(foe, Ef::CORROSIVE_WEAPONRY);
    s.observe(foe).move_speed.assert_in(Interval::data(
        "1 stack of R4 Corrosive Weaponry (-4% of 315 = 302.4)",
        Fixed::from_ratio(302, 1)..=Fixed::from_ratio(303, 1),
    ));

    // Wait for debuff & stun to clear, refresh, then brew for 5.0 s and throw.
    s.advance(5.0.s());
    s.hero(alch).refresh_hero(true, true);
    s.observe(foe).move_speed.assert_eq(fx(315));
    s.hero(alch)
        .cast(Ab::UNSTABLE_CONCOCTION)
        .until_effect(alch, Ef::UNSTABLE_CONCOCTION_BREW);
    s.advance(5.0.s());
    s.hero(alch)
        .cast_on(Ab::UNSTABLE_CONCOCTION_THROW, foe)
        .until_effect(foe, Ef::CORROSIVE_WEAPONRY);
    // Live applies 6 stacks (-24% of 315 = 239.4 MS); dotaoss clamps at 5 stacks (-20% = 252.0 MS).
    s.observe(foe).move_speed.assert_in(Interval::data(
        "6 stacks of R4 Corrosive Weaponry (-24% of 315 = 239.4)",
        Fixed::from_ratio(239, 1)..=Fixed::from_ratio(240, 1),
    ));
}

#[test]
#[ignore = "pv3 RED: Status Resistance shortens Corrosive Weaponry"]
fn corrosive_weaponry_lasts_its_four_seconds_through_status_resistance() {
    let (mut s, [alchemist, foe]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(20)
            .learn(Ab::CORROSIVE_WEAPONRY, 4),
        Seat::dire(HeroId::SVEN)
            .level(20)
            .east(120)
            .item("item_sange_and_yasha"),
    ])
    .passive()
    .build();
    s.hero(alchemist)
        .attack(foe)
        .until_effect(foe, Ef::CORROSIVE_WEAPONRY)
        .stop();
    s.advance(3700.ms());
    s.observe(foe)
        .has_effect(Ef::CORROSIVE_WEAPONRY)
        .assert_true();
    s.advance(500.ms());
    s.observe(foe)
        .has_effect(Ef::CORROSIVE_WEAPONRY)
        .assert_false();
}
