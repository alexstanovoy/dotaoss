//! Section C: W — Sleight of Fist (`ember_spirit_sleight_of_fist`).

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::spirit_bear_at;
use std::time::Duration;

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot, Team,
};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{ember_passive_vs_sven, fx};

#[test]
fn sleight_of_fist_rank_sweep_mana_cd_hero_bonus_damage_creep_and_invulnerable_return() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 60, CD = 13 / 11 / 9 / 7s, radius = 250 / 350 / 450 / 550, attack_interval = 0.25s.
    // bonus_hero_damage = 40 / 80 / 120 / 160 (heroes ONLY, NOT lane creeps!).
    // Use ranged L1 Lina (zero melee block, armor 23/6 = 3.833 -> keep 0.813) for clean exact damage!
    for (rank, cd_s, bonus_hero) in [(1u8, 13u64, 40), (2, 11, 80), (3, 9, 120), (4, 7, 160)] {
        let (mut s, [ember, lina]) = TestServer::arena([
            Seat::rad(HeroId::EMBER_SPIRIT)
                .level(7)
                .learn(Ab::SLEIGHT_OF_FIST, rank),
            Seat::dire(HeroId::LINA).east(400).item(ItemId::HEART),
        ])
        .passive()
        .build();
        s.hero(ember).set_vitals(None, Some(200));
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(ember)
            .cast_on(Ab::SLEIGHT_OF_FIST, arena_east(400))
            .until_cast();
        s.observe(ember)
            .mana
            .assert_in(Interval::data("Sleight 60 mana cost + regen", 139..=142));
        s.observe(ember)
            .ability(Ab::SLEIGHT_OF_FIST)
            .cooldown
            .assert_in(Interval::data(
                "Sleight CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));
        s.advance(0.6.s());
        // Returned to ARENA_WEST, invulnerability ended!
        s.observe(ember).pos.assert_eq(ARENA_WEST);
        s.observe(ember).invulnerable.assert_false();
        // L7 Ember avg base dmg = 30..34 + 40 AGI = 70..74 + bonus_hero; * 0.813 on Lina (+ 0..1 Immolation tick ~5 dmg)!
        let lo = (69 + bonus_hero) * 79 / 100;
        let hi = (75 + bonus_hero) * 84 / 100 + 8;
        s.observe_damage_since(m, lina).assert_in(Interval::data(
            "Sleight of Fist hero hit with bonus_hero_damage (+ 0..1 Immolation tick)",
            lo..=hi,
        ));
    }

    // Creep does NOT receive +160 bonus hero damage (L7 Ember ~72 dmg vs 2-armor melee creep keep 0.893 = ~64)!
    let (mut s2, [ember2, _sven2]) = ember_passive_vs_sven(7, &[(Ab::SLEIGHT_OF_FIST, 4)], 1100);
    let creep = s2.spawn_demo_melee_creep(ember2, Team::Dire, arena_east(400));
    s2.unit(creep).hold();
    s2.advance(100.ms());
    let mc = s2.checkpoint();
    s2.hero(ember2)
        .cast_on(Ab::SLEIGHT_OF_FIST, arena_east(400))
        .until_cast();
    s2.advance(0.6.s());
    s2.observe_damage_since(mc, creep).assert_in(Interval::data(
        "Sleight creep hit excludes +160 hero bonus (~64)",
        52..=78,
    ));
}

#[test]
fn sleight_of_fist_item_potency_cleave_talents_mid_sleight_actions_root_and_range() {
    // 1. 80% item potency (Diffusal Blade burns 32 mana instead of 40) + Desolator armor reduction
    //    + Battle Fury cleave onto secondary target + L20R TalentSlot::of::<5>() (+45 hero dmg -> +205)!
    let (mut s, [ember, lina, secondary]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(20)
            .learn(Ab::SLEIGHT_OF_FIST, 4)
            .items([
                ItemId::DIFFUSAL_BLADE,
                ItemId::DESOLATOR,
                ItemId::BATTLE_FURY,
            ]),
        Seat::dire(HeroId::LINA)
            .east(400)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .east(580)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(ember).talent(TalentSlot::of::<5>());
    s.hero(lina).set_vitals(None, Some(200));
    s.advance(100.ms());

    // Aim at east(300) with R1? No, R4 radius 550 hits both; place secondary at east(880) outside 550u of east(300)
    //? Even simpler: cleave hits secondary at east(580) when Sleight aims at east(200) (distance 380 -> outside 250 R1)!
    // Here test R4 Diffusal 80% potency (32 mana burn) + Desolator (-6*0.8 = -4.8 armor -> armor drops) + Battle Fury cleave!
    let m = s.checkpoint();
    s.hero(ember)
        .cast_on(Ab::SLEIGHT_OF_FIST, arena_east(400))
        .until_cast();
    s.advance(0.8.s());
    // Diffusal 80% potency burns 32 mana (200 - 32 = 168 + ~1 regen = 167..172; full 40 would be 160..162)!
    s.observe(lina).mana.assert_in(Interval::data(
        "Sleight 80% Diffusal potency burns 32 mana",
        166..=173,
    ));
    // Secondary Sven took Sleight slash + Battle Fury cleave (~739..813 across attack/block/order variance)!
    s.observe_damage_since(m, secondary)
        .assert_in(Interval::data(
            "Secondary Sven hit by Sleight + cleave",
            680..=850,
        ));

    // 2. Mid-Sleight invulnerability, Searing Chains + BKB allowed mid-Sleight!
    let (mut s2, [ember2, sven1, sven2]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(25)
            .skills(&[
                (Ab::SEARING_CHAINS, 4),
                (Ab::SLEIGHT_OF_FIST, 4),
                (Ab::FLAME_GUARD, 4),
            ])
            .item("item_black_king_bar"),
        Seat::dire(HeroId::SVEN).east(400).item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .at(offset(ARENA_WEST, 450, 80))
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s2.hero(ember2).cast(Ab::FLAME_GUARD).until_cast();
    s2.hero(ember2)
        .cast_on(Ab::SLEIGHT_OF_FIST, arena_east(400))
        .until_cast();
    s2.advance(100.ms());
    s2.observe(ember2).invulnerable.assert_true();
    s2.hero(ember2).cast(Ab::SEARING_CHAINS).until_cast();
    s2.hero(ember2).use_item("item_black_king_bar").until_cast();
    s2.advance(0.6.s());
    s2.observe(ember2).debuff_immune.assert_true();
    s2.observe(ember2).pos.assert_eq(ARENA_WEST);
    s2.observe(sven1)
        .has_effect(Ef::SEARING_CHAINS)
        .assert_true();

    // 3. Root disables Sleight of Fist (`ROOT_DISABLES`) + cast range 650 vs Aether Lens (+225 -> 875)!
    let (mut s3, [ember3, _sven3]) = ember_passive_vs_sven(7, &[(Ab::SLEIGHT_OF_FIST, 4)], 800);
    s3.hero(ember3).control(ember3, ControlKind::Root, 2.s());
    s3.advance(100.ms());
    s3.hero(ember3)
        .try_cast_on(Ab::SLEIGHT_OF_FIST, arena_east(400))
        .allow_rejected();
    s3.advance(0.4.s());
    s3.observe(ember3).invulnerable.assert_false();
    s3.advance(2.s()); // wait for Root to expire

    s3.hero(ember3)
        .cast_on(Ab::SLEIGHT_OF_FIST, arena_east(800));
    s3.advance(200.ms());
    s3.observe(ember3).pos.assert_outside(ARENA_WEST, fx(20));

    s3.hero(ember3)
        .hold()
        .at(ARENA_WEST)
        .item(ItemId::AETHER_LENS)
        .refresh_hero(true, true);
    s3.advance(100.ms());
    s3.hero(ember3)
        .cast_on(Ab::SLEIGHT_OF_FIST, arena_east(800))
        .until_cast();
    s3.advance(0.6.s());
    s3.observe(ember3).pos.assert_eq(ARENA_WEST);
    let _ = sven2;
}

#[test]
fn sleight_of_fist_l25r_grants_two_charges_and_recharges_after_cast() {
    // L25R TalentSlot::of::<7>(): grants 2 Sleight of Fist charges (7s restore time at R4).
    // Picking L25R off-cooldown starts immediately at 2 charges in both live Dota 7029 and dotaoss!
    let (mut s, [ember, _sven]) = ember_passive_vs_sven(25, &[(Ab::SLEIGHT_OF_FIST, 4)], 400);
    s.hero(ember).talent(TalentSlot::of::<7>());
    s.advance(100.ms());
    s.observe(ember)
        .ability(Ab::SLEIGHT_OF_FIST)
        .charges
        .assert_eq(2);
    s.hero(ember)
        .cast_on(Ab::SLEIGHT_OF_FIST, arena_east(400))
        .until_cast();
    s.observe(ember)
        .ability(Ab::SLEIGHT_OF_FIST)
        .charges
        .assert_eq(1);
    s.advance(0.6.s());
    s.hero(ember)
        .cast_on(Ab::SLEIGHT_OF_FIST, arena_east(400))
        .until_cast();
    s.observe(ember)
        .ability(Ab::SLEIGHT_OF_FIST)
        .charges
        .assert_eq(0);
    s.advance(7.2.s());
    s.observe(ember)
        .ability(Ab::SLEIGHT_OF_FIST)
        .charges
        .assert_eq(1);
}

#[test]
fn sleight_of_fist_skips_unseen_and_mid_sleight_invisible_targets() {
    // 1. Skips invisible enemy (Nyx Vendetta)!
    // Place Nyx at east(680): 280u from Sven (outside Ember's 175u+hull Immolation aura when slashing Sven),
    // yet well inside R4 Sleight's 550u radius centered at east(400).
    let (mut s, [ember, sven, nyx]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(7)
            .learn(Ab::SLEIGHT_OF_FIST, 4),
        Seat::dire(HeroId::SVEN).east(400).item(ItemId::HEART),
        Seat::dire(HeroId::NYX_ASSASSIN)
            .east(680)
            .level(6)
            .learn(Ab::VENDETTA, 1),
    ])
    .passive()
    .build();
    s.hero(nyx).cast(Ab::VENDETTA).until_cast();
    s.advance(150.ms());
    let m = s.checkpoint();
    s.hero(ember)
        .cast_on(Ab::SLEIGHT_OF_FIST, arena_east(400))
        .until_cast();
    s.advance(0.8.s());
    s.observe_damage_since(m, sven)
        .assert_in(Interval::data("Visible Sven hit by Sleight", 150..=260));
    s.observe_damage_since(m, nyx).assert_eq(0);

    // 2. Skips target turning invisible mid-Sleight (with extra creeps extending Sleight duration)!
    let (mut s2, [ember2, sven2, nyx2]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(7)
            .learn(Ab::SLEIGHT_OF_FIST, 4),
        Seat::dire(HeroId::SVEN).east(350).item(ItemId::HEART),
        Seat::dire(HeroId::NYX_ASSASSIN)
            .east(680)
            .level(6)
            .learn(Ab::VENDETTA, 1)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    let c1 = s2.spawn_demo_melee_creep(ember2, Team::Dire, offset(ARENA_WEST, 250, -90));
    let c2 = s2.spawn_demo_melee_creep(ember2, Team::Dire, offset(ARENA_WEST, 420, -90));
    s2.unit(c1).hold();
    s2.unit(c2).hold();
    s2.advance(100.ms());

    let m2 = s2.checkpoint();
    s2.hero(ember2)
        .cast_on(Ab::SLEIGHT_OF_FIST, arena_east(420))
        .until_cast();
    s2.hero(nyx2).cast(Ab::VENDETTA).until_cast();
    let m_invis = s2.checkpoint();
    s2.advance(1.5.s());
    s2.observe_damage_since(m_invis, nyx2).assert_eq(0);
    s2.observe_damage_since(m2, sven2).assert_in(Interval::data(
        "Visible Sven hit during multi-target Sleight",
        150..=260,
    ));
}

/// Dota disarms Ember Spirit during Sleight of Fist. The caster modifier in
/// `crates/dotaoss_server/src/game/systems/ember_spirit.rs:198` leaves the disarm flag clear.
#[test]
fn dotaoss_bug_sleight_of_fist_disarms_ember() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [ember, _, _]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(7)
            .learn(Ab::SLEIGHT_OF_FIST, 4)
            .passive(),
        Seat::dire(HeroId::SVEN).east(170).passive(),
        Seat::dire(HeroId::AXE).offset(255, 150).passive(),
    ])
    .build();
    s.hero(ember)
        .cast_on(Ab::SLEIGHT_OF_FIST, arena_east(240))
        .until_cast();
    s.advance(66.ms());
    s.observe(ember).invulnerable.assert_true();
    s.observe(ember).disarmed.assert_true();
}

/// Live Dota 7029: casting Sleight of Fist while Disarmed (Heaven's Halberd) spends the cast
/// and starts the 6.5 s cooldown, but deals 0 Sleight of Fist attack damage while Disarmed.
#[test]
fn sleight_of_fist_deals_zero_attack_damage_while_disarmed() {
    let (mut s, [ember, axe]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(7)
            .learn(Ab::SLEIGHT_OF_FIST, 4),
        Seat::dire(HeroId::AXE)
            .east(350)
            .item("item_heavens_halberd")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(axe)
        .use_item_on("item_heavens_halberd", ember)
        .until_cast();
    s.advance(100.ms());
    // Control: Ember is Disarmed, and Sleight of Fist still casts and enters its 6.5 s cooldown.
    s.observe(ember).disarmed.assert_true();
    let m = s.checkpoint();
    s.hero(ember)
        .cast_on(Ab::SLEIGHT_OF_FIST, arena_east(350))
        .until_cast();
    s.advance(0.6.s());
    s.observe(ember)
        .ability(Ab::SLEIGHT_OF_FIST)
        .cooldown
        .assert_in(Interval::data(
            "R4 Sleight of Fist 6.5s CD",
            5.5.s()..=6.6.s(),
        ));
    // Live Dota 7029 deals 0 Sleight of Fist attack damage while Disarmed (only 1 tiny Immolation
    // aura tick of ~3); dotaoss ignores Disarm in perform_instant_attack and deals ~163.
    s.observe_damage_since(m, axe).by_attack().assert_eq(0);
    s.observe_damage_since(m, axe)
        .total()
        .assert_in(Interval::data(
            "At most 0..=10 Immolation aura burn during brief blink, zero Sleight slash damage",
            0..=10,
        ));
}

/// Sleight of Fist adds 160 to its blow on a hero at rank 4. Without it Ember Spirit deals the
/// bear about 60.
#[test]
#[ignore = "pv3 RED: Sleight of Fist deals its hero bonus to a Spirit Bear (live 143 to 153; dotaoss 54)"]
fn sleight_of_fist_deals_its_hero_bonus_to_a_spirit_bear() {
    let (mut s, [ember, druid]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(20)
            .learn(Ab::SLEIGHT_OF_FIST, 4),
        Seat::dire(HeroId::LONE_DRUID).east(1700).level(20),
    ])
    .passive()
    .build();
    let bear = spirit_bear_at(&mut s, druid, arena_east(500));
    let mark = s.checkpoint();
    s.hero(ember)
        .cast_on(Ab::SLEIGHT_OF_FIST, arena_east(500))
        .until_cast();
    s.advance(100.ms());
    s.observe_damage_since(mark, bear)
        .by_ability(Ab::SLEIGHT_OF_FIST)
        .assert_gt(120);
}

/// Ember Spirit strikes from 50 units short of his target, on the side he came from.
#[test]
#[ignore = "pv3 RED: Sleight of Fist stops 50 units short of its target (live 50; dotaoss 1)"]
fn sleight_of_fist_strikes_from_fifty_units_away() {
    let (mut s, [ember, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(20)
            .learn(Ab::SLEIGHT_OF_FIST, 4),
        Seat::dire(HeroId::PUDGE).east(1900),
    ])
    .passive()
    .build();
    s.spawn_demo_melee_creep(ember, Team::Dire, arena_east(400));
    s.advance(100.ms());
    s.hero(ember)
        .cast_on(Ab::SLEIGHT_OF_FIST, arena_east(400))
        .until_cast();
    s.advance(100.ms());
    s.observe(ember)
        .pos
        .assert_outside(arena_east(400), Fixed::from_int(45));
}
