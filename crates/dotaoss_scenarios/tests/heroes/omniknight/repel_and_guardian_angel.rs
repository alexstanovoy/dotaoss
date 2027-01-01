//! Section D: W — Repel (`omniknight_martyr`) & R — Guardian Angel (`omniknight_guardian_angel`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east,
};

use super::omni_passive_vs_pudge;

#[test]
fn repel_rank_sweep_mana_cd_regen_mr_debuff_immunity_no_dispel_and_l10r_range() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 90 / 105 / 120 / 135, CD = 40 / 35 / 30 / 25s, cast_point = 0.3s,
    // range = 700 (+200 L10R TalentSlot::of::<1>() -> 900), duration = 5.0s,
    // +8 / 12 / 16 / 20 HP regen, +60% MR, Debuff Immunity, NO basic dispel of existing debuffs!
    for (rank, mana_cost, cd_s, regen) in [
        (1u8, 90, 40u64, 8),
        (2, 105, 35, 12),
        (3, 120, 30, 16),
        (4, 135, 25, 20),
    ] {
        let (mut s, [omni, lina]) = TestServer::arena([
            Seat::rad(HeroId::OMNIKNIGHT)
                .level(7)
                .learn(Ab::REPEL, rank),
            Seat::dire(HeroId::LINA)
                .east(450)
                .level(7)
                .learn(Ab::DRAGON_SLAVE, 4),
        ])
        .passive()
        .build();
        s.hero(omni).set_vitals(Some(300), Some(300));
        s.advance(100.ms());

        let hp0 = s.observe(omni).hp;
        s.hero(omni).cast_on(Ab::REPEL, omni).until_cast();
        s.observe(omni).mana.assert_in(Interval::data(
            "300 - mana_cost + 0.3s regen",
            (300 - mana_cost)..=(300 - mana_cost + 2),
        ));
        s.observe(omni)
            .ability(Ab::REPEL)
            .cooldown
            .assert_in(Interval::data(
                "Repel CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));
        s.observe(omni)
            .has_effect(Ef::OMNIKNIGHT_MARTYR)
            .assert_true();
        s.observe(omni).debuff_immune.assert_true();

        // Advance 2.0s: base regen ~4.6/s + `regen`/s -> heals ~(9 + 2*regen) HP!
        s.advance(2.0.s());
        let exp_heal = 9 + 2 * regen;
        (s.observe(omni).hp - hp0).assert_in(Interval::data(
            "Repel 2s HP regen",
            (exp_heal - 3)..=(exp_heal + 4),
        ));

        // 5.0s duration: expires by 5.3s (remaining 3.3s)!
        s.advance(3.3.s());
        s.observe(omni)
            .has_effect(Ef::OMNIKNIGHT_MARTYR)
            .assert_false();
        s.observe(omni).debuff_immune.assert_false();
        let _ = lina;
    }

    // L10R (+200 range -> 900u), NO basic dispel of existing debuffs, +60% MR vs Dragon Slave, friendly-only!
    let (mut s2, [o2, ally, lina2]) = TestServer::arena([
        Seat::rad(HeroId::OMNIKNIGHT)
            .level(10)
            .learn(Ab::REPEL, 4)
            .talent(TalentSlot::of::<1>()), // L10R +200 cast range -> 900
        Seat::rad(HeroId::SVEN).east(850),
        Seat::dire(HeroId::LINA)
            .east(350)
            .level(7)
            .learn(Ab::DRAGON_SLAVE, 4),
    ])
    .passive()
    .build();
    s2.advance(100.ms());

    // Casts on ally at 850u without walking (L10R 900u range)!
    s2.hero(o2).cast_on(Ab::REPEL, ally).until_cast();
    s2.observe(o2).pos.assert_eq(ARENA_WEST);
    s2.observe(ally)
        .has_effect(Ef::OMNIKNIGHT_MARTYR)
        .assert_true();

    // Repel does NOT basic-dispel Lina's Slow Burn, and cuts magical damage by +60% MR!
    s2.hero(o2).refresh_hero(true, true);
    s2.hero(lina2).cast_on(Ab::DRAGON_SLAVE, o2).until_hit();
    s2.advance(150.ms());
    s2.observe(o2).has_effect(Ef::LINA_SLOW_BURN).assert_true();
    s2.hero(o2).cast_on(Ab::REPEL, o2).until_cast();
    s2.observe(o2).has_effect(Ef::LINA_SLOW_BURN).assert_true();
    s2.observe(o2).debuff_immune.assert_true();

    // Friendly-only: targeting enemy rejects! (hard-stopping check last!)
    s2.hero(o2).refresh_hero(true, true);
    s2.hero(o2)
        .try_cast_on(Ab::REPEL, lina2)
        .expect_any_rejected();
}

#[test]
fn guardian_angel_rank_sweep_mana_cd_duration_physical_immunity_gleipnir_l15l_and_scepter() {
    // Ranks 1..3 (Dota 7.42a build 7029):
    // Mana = 125 / 175 / 225, CD = 100 / 90 / 80s (-20s L15L TalentSlot::of::<2>() -> 60s),
    // cast_point = 0.4s, duration = 4.0 / 4.75 / 5.5s, radius = 700 (+60 Gleipnir -> 760),
    // grants physical immunity (0 attack dmg, magical still lands!), Scepter global + +50% heal amp!
    for (rank, mana_cost, cd_s, dur_ms) in [
        (1u8, 125, 100u64, 4000u64),
        (2, 175, 90, 4750),
        (3, 225, 80, 5500),
    ] {
        let (mut s, [omni, pudge]) = omni_passive_vs_pudge(18, &[(Ab::GUARDIAN_ANGEL, rank)], 180);
        s.hero(omni).set_vitals(None, Some(400));
        s.advance(100.ms());

        s.hero(omni).cast(Ab::GUARDIAN_ANGEL).until_cast();
        s.observe(omni).mana.assert_in(Interval::data(
            "400 - mana_cost + 0.4s regen",
            (400 - mana_cost)..=(400 - mana_cost + 3),
        ));
        s.observe(omni)
            .ability(Ab::GUARDIAN_ANGEL)
            .cooldown
            .assert_in(Interval::data(
                "Guardian Angel CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));
        s.observe(omni).has_effect(Ef::GUARDIAN_ANGEL).assert_true();

        // Physical attack from Pudge during Guardian Angel deals 0 damage!
        // (Do not use `.until_hit()` when asserting 0 damage; advance across a full swing!)
        let m_phys = s.checkpoint();
        s.hero(pudge).attack(omni);
        s.advance(1.5.s());
        s.hero(pudge).hold();
        s.observe_damage_since(m_phys, omni).assert_eq(0);

        // Still active just before duration ends, expired just after!
        s.advance(Duration::from_millis(dur_ms - 1800));
        s.observe(omni).has_effect(Ef::GUARDIAN_ANGEL).assert_true();
        s.advance(600.ms());
        s.observe(omni)
            .has_effect(Ef::GUARDIAN_ANGEL)
            .assert_false();
    }

    // L15L (-20s CD -> 60s), Gleipnir (+60 -> 760u radius), Scepter (global + +50% Purification heal: 300 -> 450)!
    let (mut s2, [o2, mid_ally, far_ally, lina]) = TestServer::arena([
        Seat::rad(HeroId::OMNIKNIGHT)
            .level(18)
            .skills(&[(Ab::PURIFICATION, 4), (Ab::GUARDIAN_ANGEL, 3)])
            .talent(TalentSlot::of::<2>()), // L15L -20s CD -> 60s
        Seat::rad(HeroId::SVEN).east(740), // > 700+24=724 bare, < 760+24=784 with Gleipnir!
        Seat::rad(HeroId::AXE).east(1500),
        Seat::dire(HeroId::LINA)
            .east(350)
            .level(7)
            .learn(Ab::DRAGON_SLAVE, 4),
    ])
    .passive()
    .build();
    s2.advance(100.ms());

    // Bare GA misses Sven at 740u & Axe at 1800u; Lina Dragon Slave still damages Omni (Magical)!
    let m_mag = s2.checkpoint();
    s2.hero(o2).cast(Ab::GUARDIAN_ANGEL).until_cast();
    s2.observe(o2)
        .ability(Ab::GUARDIAN_ANGEL)
        .cooldown
        .assert_in(Interval::data("L15L GA CD = 60s", 59.s()..=60.s()));
    s2.observe(mid_ally)
        .has_effect(Ef::GUARDIAN_ANGEL)
        .assert_false();
    s2.observe(far_ally)
        .has_effect(Ef::GUARDIAN_ANGEL)
        .assert_false();
    s2.hero(lina).cast_on(Ab::DRAGON_SLAVE, o2).until_hit();
    s2.observe_damage_since(m_mag, o2)
        .by_ability(Ab::DRAGON_SLAVE)
        .assert_eq(168);

    // Wait out GA, equip Scepter -> hits far_ally at 1800u globally + amplifies Purification 300 -> 450!
    s2.advance(5.8.s());
    s2.hero(o2)
        .scepter()
        .refresh_hero(true, true)
        .set_vitals(Some(400), None);
    s2.advance(100.ms());
    s2.hero(o2).cast(Ab::GUARDIAN_ANGEL).until_cast();
    s2.advance(100.ms());
    s2.observe(far_ally)
        .has_effect(Ef::GUARDIAN_ANGEL)
        .assert_true();
    let hp0 = s2.observe(o2).hp;
    s2.hero(o2).cast_on(Ab::PURIFICATION, o2).until_cast();
    // 300 * 1.50 = 450 heal!
    (s2.observe(o2).hp - hp0).assert_in(Interval::data(
        "Scepter GA +50% heal amp on R4 Purification = 450 + regen",
        448..=458,
    ));
}

#[test]
fn guardian_angel_is_an_aura_that_drops_when_ally_leaves_radius() {
    // Live Dota 7029 confirms Guardian Angel behaves as an aura around Omniknight:
    // moving Sven >1200u away drops `modifier_omninight_guardian_angel` in both engines!
    let (mut s, [omni, sven, _pudge]) = TestServer::arena([
        Seat::rad(HeroId::OMNIKNIGHT)
            .level(18)
            .learn(Ab::GUARDIAN_ANGEL, 3),
        Seat::rad(HeroId::SVEN).east(250),
        Seat::dire(HeroId::PUDGE).east(1500),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(omni).cast(Ab::GUARDIAN_ANGEL).until_cast();
    s.advance(100.ms());
    s.observe(sven).has_effect(Ef::GUARDIAN_ANGEL).assert_true();

    s.hero(sven).at(arena_east(1200)).hold();
    s.advance(0.7.s());
    s.observe(sven)
        .has_effect(Ef::GUARDIAN_ANGEL)
        .assert_false();
}

#[test]
fn guardian_angel_aura_ends_when_omniknight_dies() {
    let (mut s, [omni, ally, lion]) = TestServer::arena([
        Seat::rad(HeroId::OMNIKNIGHT)
            .level(6)
            .learn(Ab::GUARDIAN_ANGEL, 1),
        Seat::rad(HeroId::SVEN).east(200),
        Seat::dire(HeroId::LION)
            .east(700)
            .item(ItemId::HEART)
            .item("item_dagon_5"),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(omni).cast(Ab::GUARDIAN_ANGEL).until_cast();
    s.advance(200.ms());
    s.observe(ally).has_effect(Ef::GUARDIAN_ANGEL).assert_true();
    s.set_hp(omni, 100);
    s.hero(lion).use_item_on("item_dagon_5", omni).until_cast();
    s.advance(100.ms());
    s.observe(omni).alive.assert_false();
    // Guardian Angel is an aura on Omniknight: his death removes it from allies in both engines.
    s.advance(700.ms());
    s.observe(ally)
        .has_effect(Ef::GUARDIAN_ANGEL)
        .assert_false();
}

#[test]
fn omniknight_learn_and_cast_guardian_angel_via_wire_orders() {
    let (mut s, [omni, _pudge]) = TestServer::arena([
        Seat::rad(HeroId::OMNIKNIGHT).level(6),
        Seat::dire(HeroId::PUDGE).east(300),
    ])
    .build();
    s.hero(omni).learn_ability_order(Ab::GUARDIAN_ANGEL);
    s.observe(omni)
        .ability(Ab::GUARDIAN_ANGEL)
        .level
        .assert_eq(1);
    s.hero(omni).cast(Ab::GUARDIAN_ANGEL).until_cast();
    s.observe(omni).has_effect(Ef::GUARDIAN_ANGEL).assert_true();
}

#[test]
fn guardian_angel_protects_friendly_summons() {
    // Live Dota 7029: Guardian Angel grants `modifier_omninight_guardian_angel` (Physical damage
    // immunity) to friendly summons such as Lycan Wolves, just as it does to friendly heroes.
    let (mut s, [omni, lycan, foe]) = TestServer::arena([
        Seat::rad(HeroId::OMNIKNIGHT)
            .level(18)
            .learn(Ab::GUARDIAN_ANGEL, 3),
        Seat::rad(HeroId::LYCAN)
            .east(120)
            .level(7)
            .learn(Ab::SUMMON_WOLVES, 4),
        Seat::dire(HeroId::SVEN).east(240).item(ItemId::RAPIER),
    ])
    .passive()
    .build();

    s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_cast();
    let wolf = s.summoned(lycan, Ab::SUMMON_WOLVES, "npc_dota_lycan_wolf4", 0);
    s.unit(wolf).hold();
    s.advance(100.ms());

    s.hero(omni).cast(Ab::GUARDIAN_ANGEL).until_cast();
    s.advance(100.ms());

    // Control: allied Lycan hero receives Guardian Angel and takes 0 physical attack damage.
    s.observe(lycan)
        .has_effect(Ef::GUARDIAN_ANGEL)
        .assert_true();
    let m_hero = s.checkpoint();
    s.hero(foe).attack(lycan);
    s.advance(800.ms());
    s.hero(foe).hold();
    s.observe_damage_since(m_hero, lycan)
        .by_attack()
        .assert_eq(0);

    // Friendly summon (Lycan Wolf) inside Guardian Angel radius also receives Guardian Angel!
    s.observe(wolf).has_effect(Ef::GUARDIAN_ANGEL).assert_true();
}

/// Repel takes whatever counts as a hero, a Spirit Bear among them.
#[test]
#[ignore = "pv3 RED: Repel may be cast on an allied Spirit Bear (dotaoss refuses)"]
fn repel_protects_an_allied_spirit_bear() {
    let (mut s, [omni, druid]) = TestServer::arena([
        Seat::rad(HeroId::OMNIKNIGHT)
            .level(10)
            .learn(Ab::REPEL, 1)
            .passive(),
        Seat::rad(HeroId::LONE_DRUID).east(300).level(10).passive(),
    ])
    .build();
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).hold();
    s.advance(100.ms());
    s.hero(omni).try_cast_on(Ab::REPEL, bear).allow_rejected();
    s.advance(600.ms());
    s.observe(bear).debuff_immune.assert_true();
}

/// A Sven under Guardian Angel 300 east, and `attacker`, who is his enemy.
fn sven_under_guardian_angel(attacker: Seat) -> (TestServer, [SeatHandle; 2]) {
    let (mut s, [omni, sven, foe]) = TestServer::arena([
        Seat::rad(HeroId::OMNIKNIGHT)
            .level(18)
            .learn(Ab::GUARDIAN_ANGEL, 3)
            .passive(),
        Seat::rad(HeroId::SVEN).east(300).level(20).passive(),
        attacker.level(20).passive(),
    ])
    .build();
    s.hero(omni)
        .cast(Ab::GUARDIAN_ANGEL)
        .until_effect(sven, Ef::GUARDIAN_ANGEL);
    (s, [sven, foe])
}

/// Guardian Angel takes the physical damage out of an attack, which lands all the same: the pure
/// damage of Arcane Orb goes through.
#[test]
#[ignore = "pv3 RED: Arcane Orb's pure damage passes Guardian Angel (live 78, dotaoss 0)"]
fn guardian_angel_lets_the_pure_damage_of_arcane_orb_through() {
    let (mut s, [sven, od]) = sven_under_guardian_angel(
        Seat::dire(HeroId::OBSIDIAN_DESTROYER)
            .east(600)
            .learn(Ab::ARCANE_ORB, 4),
    );
    let mark = s.checkpoint();
    s.hero(od).cast_on(Ab::ARCANE_ORB, sven);
    s.advance(1500.ms());
    s.observe(sven).has_effect(Ef::GUARDIAN_ANGEL).assert_true();
    s.observe_damage_since(mark, sven).by_attack().assert_eq(0);
    s.observe_damage_since(mark, sven)
        .by_ability(Ab::ARCANE_ORB)
        .assert_gt(0);
}

/// What an attack lays on its target is laid under Guardian Angel too: Desolator takes its 6 armor.
#[test]
#[ignore = "pv3 RED: Desolator corrupts a target under Guardian Angel (live 3.97 armor of 9.97, dotaoss 9.97)"]
fn guardian_angel_lets_desolator_corrupt_its_target() {
    let (mut s, [sven, axe]) =
        sven_under_guardian_angel(Seat::dire(HeroId::AXE).east(430).item("item_desolator"));
    s.observe(sven).armor.assert_in(Interval::data(
        "his own",
        Fixed::from_ratio(99, 10)..=Fixed::from_ratio(101, 10),
    ));
    s.hero(axe).attack(sven);
    s.advance(1500.ms());
    s.observe(sven).has_effect(Ef::GUARDIAN_ANGEL).assert_true();
    s.observe(sven).armor.assert_in(Interval::data(
        "less the 6 of Desolator",
        Fixed::from_ratio(39, 10)..=Fixed::from_ratio(41, 10),
    ));
}
