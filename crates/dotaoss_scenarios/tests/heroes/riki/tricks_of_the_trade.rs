//! Riki Tricks of the Trade tests: ranks, talents, Scepter, procs, immunities, and attack speed (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset, item,
};

#[test]
fn tricks_of_the_trade_ranks_mana_cd_l15r_l25r_gleipnir_interval_targets_and_smoke() {
    let (mut s, [riki, foe1, foe2, foe3]) = TestServer::arena([
        Seat::rad(HeroId::RIKI)
            .level(25)
            .skills(&[(Ab::SMOKE_SCREEN, 1)])
            .items([
                item("item_arcane_boots"),
                ItemId::DIFFUSAL_BLADE,
                ItemId::DESOLATOR,
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(150)
            .level(1)
            .items([ItemId::HEART; 3])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .at(arena_offset(150, 150))
            .level(1)
            .items([ItemId::HEART; 3])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(470) // outside 425+24=449, inside Gleipnir 500+24=524
            .level(1)
            .items([ItemId::HEART; 3])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // R1..R4 mana (65) and CD (21/18/15/12s).
    for (cd_lo, cd_hi) in [(20.2, 21.0), (17.2, 18.0), (14.2, 15.0), (11.2, 12.0)] {
        s.hero(riki)
            .at(ARENA_WEST)
            .hold()
            .learn(Ab::TRICKS_OF_THE_TRADE, 1)
            .refresh_hero(true, true);
        s.set_mana(riki, 300);
        s.hero(riki)
            .cast_on(Ab::TRICKS_OF_THE_TRADE, ARENA_WEST)
            .until_cast();
        s.hero(riki).hold(); // cancel channel immediately after checking CD & mana
        s.advance(100.ms());
        s.observe(riki)
            .mana
            .assert_in(Interval::data("Tricks mana 65 (300-65=235)", 233..=238));
        s.observe(riki)
            .ability(Ab::TRICKS_OF_THE_TRADE)
            .cooldown
            .assert_in(Interval::data("Tricks rank CD", cd_lo.s()..=cd_hi.s()));
    }

    // Full R4 channel at ARENA_WEST: hits foe1 (150u) & foe2 (212u), misses foe3 (470u);
    // applies Backstab + Diffusal mana burn + Desolator armor reduction; Smoke Screen does NOT cancel!
    s.hero(riki).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(foe1).set_pools(100, 100);
    s.set_mana(foe1, 300);
    s.hero(foe2).set_pools(100, 100);
    s.hero(foe3).set_pools(100, 100);
    let m_bare = s.checkpoint();
    s.hero(riki)
        .cast_on(Ab::TRICKS_OF_THE_TRADE, ARENA_WEST)
        .until_cast();
    s.advance(200.ms());
    s.observe(riki).invulnerable.assert_true();
    // Cast Smoke Screen mid-Tricks: keeps Tricks running AND silences foe1!
    s.hero(riki)
        .cast_on(Ab::SMOKE_SCREEN, arena_east(150))
        .until_cast();
    s.advance(200.ms());
    s.observe(riki).invulnerable.assert_true();
    s.observe(foe1).silenced.assert_true();
    s.advance(2.2.s());
    s.observe(riki).invulnerable.assert_false();

    // foe1 & foe2 both hit (interval_targets = 2), foe3 untouched (470u > 425u).
    s.observe_damage_since(m_bare, foe1).total().assert_eq(1568);
    s.observe_damage_since(m_bare, foe2).total().assert_eq(1568);
    s.observe_damage_since(m_bare, foe3).total().assert_eq(0);
    s.observe(foe1).mana.assert_in(Interval::data(
        "Tricks Diffusal burn on foe1 (300 - 4*48 = 108)",
        80..=140,
    ));
    // Lion base armor 3.0 - 6*1.20 (+20% Backstab potency at L25) = -4.2 (-21/5).
    s.observe(foe1).armor.assert_in(Interval::data(
        "Desolator -6 armor amplified by L25 +20% Backstab potency (-4.2)",
        Fixed::from_ratio(-44, 10)..=Fixed::from_ratio(-40, 10),
    ));

    // L15R (+15% base dmg) + L25R (-4s CD -> 8s) + Gleipnir (+75 radius -> 500u hits foe3 at 470u!).
    s.hero(foe1).at(arena_east(1200)).hold();
    s.hero(foe2).at(arena_east(1300)).hold();
    s.hero(foe3).set_pools(100, 100);
    s.hero(riki)
        .at(ARENA_WEST)
        .hold()
        .talent("special_bonus_unique_riki_tricks_dmg")
        .talent("special_bonus_unique_riki_6")
        .item(item("item_gungir"))
        .refresh_hero(true, true);
    s.advance(100.ms());
    let m_gl = s.checkpoint();
    s.hero(riki)
        .cast_on(Ab::TRICKS_OF_THE_TRADE, ARENA_WEST)
        .until_cast();
    s.observe(riki)
        .ability(Ab::TRICKS_OF_THE_TRADE)
        .cooldown
        .assert_in(Interval::data("L25R Tricks 8s CD", 7.3.s()..=8.1.s()));
    s.advance(2.4.s());
    s.observe_damage_since(m_gl, foe3)
        .total()
        .assert_in(Interval::data(
            "Gleipnir Tricks reaches foe3 at 470u",
            1200..=2000,
        ));
}

#[test]
fn tricks_of_the_trade_root_ethereal_and_bkb() {
    let (mut s, [riki, foe_bkb, foe_eth, rooter]) = TestServer::arena([
        Seat::rad(HeroId::RIKI)
            .level(15)
            .learn(Ab::TRICKS_OF_THE_TRADE, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(150)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART, item("item_black_king_bar")])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .at(arena_offset(150, 150))
            .level(1)
            .items([ItemId::HEART, item("item_ghost")])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .at(arena_offset(0, 240))
            .level(6)
            .learn(Ab::FROSTBITE, 1)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Root disables Tricks of the Trade!
    s.hero(rooter).cast_on(Ab::FROSTBITE, riki).until_cast();
    s.wait_effect(riki, Ef::FROSTBITE);
    s.observe(riki).rooted.assert_true();
    s.hero(riki)
        .try_cast_on(Ab::TRICKS_OF_THE_TRADE, arena_east(100))
        .allow_rejected();
    s.advance(500.ms());
    s.observe(riki)
        .ability(Ab::TRICKS_OF_THE_TRADE)
        .cooldown
        .assert_eq(0.s());
    s.wait_effect_end(riki, Ef::FROSTBITE);

    // Move rooter away so only the 2 test foes are in range.
    s.hero(rooter).at(arena_east(1200)).hold();

    // Activate BKB and Ghost Scepter, then cast Tricks!
    s.hero(foe_bkb)
        .use_item(item("item_black_king_bar"))
        .until_cast();
    s.hero(foe_eth).use_item(item("item_ghost")).until_cast();
    s.advance(200.ms());

    let m = s.checkpoint();
    s.hero(riki)
        .cast_on(Ab::TRICKS_OF_THE_TRADE, ARENA_WEST)
        .until_cast();
    s.advance(2.3.s());

    // BKB enemy IS hit (physical + Backstab pierce BKB); Ethereal enemy takes 0!
    s.observe_damage_since(m, foe_bkb)
        .total()
        .assert_in(Interval::data("Tricks pierces BKB (~604)", 520..=680));
    s.observe_damage_since(m, foe_eth).total().assert_eq(0);
}

#[test]
fn tricks_of_the_trade_ignores_invisible_enemies() {
    // Live Dota 7029: Tricks of the Trade hits visible enemy (control: 604 dmg) and ignores
    // invisible Shadow Blade enemy without True Sight (0 dmg).
    let (mut s, [riki, foe_vis, foe_inv]) = TestServer::arena([
        Seat::rad(HeroId::RIKI)
            .level(15)
            .learn(Ab::TRICKS_OF_THE_TRADE, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(150)
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .at(arena_offset(150, -150))
            .level(1)
            .items([ItemId::HEART, ItemId::HEART, item("item_invis_sword")])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(foe_inv)
        .use_item(item("item_invis_sword"))
        .until_cast();
    s.advance(450.ms());
    s.observe(foe_inv).invisible.assert_true();

    let m = s.checkpoint();
    s.hero(riki)
        .cast_on(Ab::TRICKS_OF_THE_TRADE, ARENA_WEST)
        .until_cast();
    s.advance(2.3.s());

    // Control: visible foe_vis takes full Tricks damage (~604).
    s.observe_damage_since(m, foe_vis).total().assert_eq(604);
    // Invisible enemy takes 0 damage on live Dota 7029.
    s.observe_damage_since(m, foe_inv).total().assert_eq(0);
}

#[test]
fn tricks_of_the_trade_scepter_ground_vs_ally_pocket_no_scepter_and_ally_death_probe() {
    let (mut s, [riki, ally, foe, killer]) = TestServer::arena([
        Seat::rad(HeroId::RIKI)
            .level(12)
            .learn(Ab::TRICKS_OF_THE_TRADE, 4)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN)
            .east(250)
            .level(1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(150)
            .level(1)
            .items([ItemId::HEART; 3])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .at(arena_offset(250, 220))
            .level(18)
            .learn(Ab::FINGER_OF_DEATH, 3)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Part 1: WITHOUT Scepter, targeting an ally hero must be rejected (pocket_riki_enabled == 0)!
    s.hero(riki)
        .try_cast_on(Ab::TRICKS_OF_THE_TRADE, ally)
        .allow_rejected();
    s.advance(400.ms());
    s.observe(riki)
        .ability(Ab::TRICKS_OF_THE_TRADE)
        .cooldown
        .assert_eq(0.s());
    s.observe(riki).invulnerable.assert_false();

    // Part 2: Baseline bare ground cast (2.0s, 4 attacks): record total damage on foe.
    let m_bare = s.checkpoint();
    s.hero(riki)
        .cast_on(Ab::TRICKS_OF_THE_TRADE, ARENA_WEST)
        .until_cast();
    s.advance(1.5.s());
    s.observe(riki).invulnerable.assert_true();
    s.advance(0.9.s()); // t=2.4s: bare 2.0s Tricks finished
    s.observe(riki).invulnerable.assert_false();
    let dmg_bare = s.observe_damage_since(m_bare, foe).total();
    dmg_bare.assert_eq(548);

    // Part 3: WITH Scepter, GROUND cast stays 2.0s / 4 attacks (same as bare ~548)!
    s.hero(riki).scepter().refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.advance(100.ms());
    let m_sg = s.checkpoint();
    s.hero(riki)
        .cast_on(Ab::TRICKS_OF_THE_TRADE, ARENA_WEST)
        .until_cast();
    s.advance(2.4.s()); // past 2.0s: Scepter ground-cast is already finished!
    s.observe(riki).invulnerable.assert_false();
    s.observe_damage_since(m_sg, foe).total().assert_eq(548);

    // Part 4: WITH Scepter, ALLY cast at 850u (400 + 500 = 900 range): +15% MS (373.75), 3.0s / 6 attacks (~822)!
    s.hero(ally).at(arena_east(850)).hold();
    s.hero(foe).at(arena_east(1050)).set_pools(100, 100).hold();
    s.hero(killer).at(arena_east(1450)).hold();
    s.hero(riki).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.advance(100.ms());
    let m_ally = s.checkpoint();
    s.hero(riki)
        .cast_on(Ab::TRICKS_OF_THE_TRADE, ally)
        .until_cast();
    s.advance(200.ms());
    s.observe(riki).invulnerable.assert_true();
    s.observe(ally)
        .move_speed
        .assert_eq(Fixed::from_ratio(37_375, 100));
    s.advance(2.2.s()); // t=2.4s: past 2.0s, STILL active for 3.0s Scepter ally duration!
    s.observe(riki).invulnerable.assert_true();
    s.advance(1.0.s()); // t=3.4s: finished!
    s.observe(riki).invulnerable.assert_false();
    s.observe_damage_since(m_ally, foe).total().assert_eq(822);
}

#[test]
fn tricks_of_the_trade_scepter_continues_when_ally_host_dies() {
    // Live Dota 7029: when the allied host dies mid-Scepter-Tricks, Riki stays invulnerable
    // and keeps channeling Tricks at the ally's death spot (control: Tricks starts on ally +15% MS).
    let (mut s, [riki, ally, foe, killer]) = TestServer::arena([
        Seat::rad(HeroId::RIKI)
            .level(12)
            .learn(Ab::TRICKS_OF_THE_TRADE, 4)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN)
            .east(250)
            .level(1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(450)
            .level(1)
            .items([ItemId::HEART; 3])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(850) // 600u east of ally: outside Tricks 425u, inside Finger 900u
            .level(18)
            .learn(Ab::FINGER_OF_DEATH, 3)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(ally).set_pools(25, 100);
    s.hero(riki)
        .cast_on(Ab::TRICKS_OF_THE_TRADE, ally)
        .until_cast();
    s.advance(200.ms());
    // Control: pocket Tricks active with +15% MS on ally.
    s.observe(riki).invulnerable.assert_true();
    s.observe(ally)
        .move_speed
        .assert_eq(Fixed::from_ratio(37_375, 100));

    // Kill ally mid-channel -> Riki stays in Tricks and keeps hitting foe!
    s.hero(killer)
        .cast_on(Ab::FINGER_OF_DEATH, ally)
        .until_cast();
    s.wait_death(ally);
    let m_after = s.checkpoint();
    s.advance(300.ms());
    s.observe(riki).invulnerable.assert_true();
    s.advance(1.5.s());
    s.observe_damage_since(m_after, foe)
        .total()
        .assert_in(Interval::data(
            "Pocket Tricks keeps attacking after host dies: 3 strikes of 137 (live 411)",
            408..=411,
        ));
    s.advance(1.6.s());
    s.observe(riki).invulnerable.assert_false();
}

#[test]
fn tricks_of_the_trade_attack_speed_scaling_probe() {
    // VPK has `speed_per_attack = 180`: probe whether +560 AS (4x Moon Shard) adds extra attacks vs bare!
    let (mut s, [riki, foe]) = TestServer::arena([
        Seat::rad(HeroId::RIKI)
            .level(12)
            .learn(Ab::TRICKS_OF_THE_TRADE, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(150)
            .level(1)
            .items([ItemId::HEART; 4])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Bare: 4 attacks over 2.0s.
    let m_bare = s.checkpoint();
    s.hero(riki)
        .cast_on(Ab::TRICKS_OF_THE_TRADE, ARENA_WEST)
        .until_cast();
    s.advance(2.4.s());
    let dmg_bare = s.observe_damage_since(m_bare, foe).total();
    dmg_bare.assert_eq(548);

    // With 4x Moon Shard (+560 pure AS, 0 AGI / 0 damage): if speed_per_attack=180 works, fires 7 attacks!
    s.hero(riki)
        .item(item("item_moon_shard"))
        .item(item("item_moon_shard"))
        .item(item("item_moon_shard"))
        .item(item("item_moon_shard"))
        .refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.advance(100.ms());
    let m_as = s.checkpoint();
    s.hero(riki)
        .cast_on(Ab::TRICKS_OF_THE_TRADE, ARENA_WEST)
        .until_cast();
    s.advance(2.4.s());
    let dmg_as = s.observe_damage_since(m_as, foe).total();
    dmg_as.assert_eq(548);
}

#[test]
fn tricks_of_the_trade_does_not_make_riki_ethereal() {
    let (mut s, [riki, _foe]) = TestServer::arena([
        Seat::rad(HeroId::RIKI)
            .level(12)
            .learn(Ab::TRICKS_OF_THE_TRADE, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(150)
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(riki)
        .cast_on(Ab::TRICKS_OF_THE_TRADE, ARENA_WEST)
        .until_cast();
    s.advance(200.ms());
    // Control: Riki is invulnerable while phased out during Tricks of the Trade.
    s.observe(riki).invulnerable.assert_true();
    // Live Dota 7029: Riki is NOT ethereal during Tricks of the Trade.
    s.observe(riki).ethereal.assert_false();
}

/// The strikes of Tricks of the Trade are not swings of his: Cloak and Dagger holds through them,
/// and he comes back out of it unseen.
#[test]
#[ignore = "pv3 RED: Tricks of the Trade's strikes leave Cloak and Dagger be (live Riki comes out unseen; dotaoss seen)"]
fn riki_is_still_cloaked_as_tricks_of_the_trade_ends() {
    let (mut s, [riki, sven]) = TestServer::arena([
        Seat::rad(HeroId::RIKI)
            .level(18)
            .learn(Ab::CLOAK_AND_DAGGER, 3)
            .learn(Ab::TRICKS_OF_THE_TRADE, 1),
        Seat::dire(HeroId::SVEN).east(300).item("item_heart"),
    ])
    .passive()
    .build();
    s.advance(6.s());
    s.observe(riki).invisible.assert_true();
    let mark = s.checkpoint();
    s.hero(riki)
        .cast_on(Ab::TRICKS_OF_THE_TRADE, arena_east(300))
        .until_cast();
    s.advance(2300.ms());
    s.observe_damage_since(mark, sven).assert_gt(0);
    s.observe(riki).invulnerable.assert_false();
    s.observe(riki).invisible.assert_true();
}
