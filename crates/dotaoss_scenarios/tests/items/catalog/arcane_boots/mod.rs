//! Comprehensive parity scenarios for Arcane Boots (`item_arcane_boots` +
//! `item_recipe_arcane_boots`, Dota 7.42a build 7029).
//!
//! KV (`items.txt`): cost 1500 (`item_boots` 500 + `item_ring_of_basilius` 425 +
//! `item_wizard_hat` 250 + `item_recipe_arcane_boots` 325).
//! Carried: `+50` MS (boots non-stacking), `+150` max mana, `+0.25` self mana regen.
//! Allied aura (`1200` radius, `affected_by_aoe_increase = 1`): `+1.0` mana regen.
//! Active Replenish Mana: `0` mana, `50 s` CD, `IMMEDIATE | NO_TARGET` (NO `IGNORE_CHANNEL`),
//! `1200` radius (`affected_by_aoe_increase = 1`), restores `150` mana to self & allied heroes.

mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, HeroId, Target, Team};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::fx;

#[test]
fn arcane_boots_recipe_combine_passive_stats_aura_backpack_and_drop() {
    // L1 Lion: max_mana 303, MS 290, mana_regen 0.95/s.
    // With Arcane Boots: max_mana 453 (+150), MS 340 (+50),
    // mana_regen 0.95 + 0.25 (self) + 1.0 (aura) = 2.20/s -> +22 mana over 10 s.
    let (mut s, [lion, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION),
        Seat::rad(HeroId::TIDEHUNTER).east(300),
        Seat::dire(HeroId::SVEN).east(500),
    ])
    .passive()
    .build();

    s.observe(lion).max_mana.assert_eq(303);
    s.observe(lion).move_speed.assert_eq(fx(290));

    // Standalone recipe grants no stats and cannot be activated.
    s.hero(lion).item("item_recipe_arcane_boots");
    s.advance(100.ms());
    s.observe(lion)
        .item("item_recipe_arcane_boots")
        .has
        .assert_true();
    s.observe(lion).max_mana.assert_eq(303);
    s.observe(lion).move_speed.assert_eq(fx(290));

    // Adding Boots + Ring of Basilius + Wizard Hat auto-combines into Arcane Boots.
    s.hero(lion)
        .item("item_boots")
        .item("item_ring_of_basilius")
        .item("item_wizard_hat");
    s.advance(0.7.s());
    s.observe(lion).item("item_arcane_boots").has.assert_true();
    s.observe(lion)
        .item("item_recipe_arcane_boots")
        .has
        .assert_false();
    s.observe(lion).max_mana.assert_eq(453);
    s.observe(lion).move_speed.assert_eq(fx(340));

    // Self mana regen: 0.95 + 0.25 + 1.0 = 2.20/s -> from 50 to ~72 in 10 s.
    // Ally Tidehunter mana regen: 1.0 + 1.0 = 2.00/s -> from 50 to ~70 in 10 s.
    // Enemy Sven gets no aura: 0.80/s -> from 50 to ~58 in 10 s.
    s.hero(lion).set_vitals(None, Some(50));
    s.hero(ally).set_vitals(None, Some(50));
    s.hero(foe).set_vitals(None, Some(50));
    s.advance(10.s());
    s.observe(lion)
        .mana
        .assert_in(Interval::data("Lion 50 + 2.20 * 10 = 72", 71..=74));
    s.observe(ally).mana.assert_in(Interval::data(
        "ally Tidehunter 50 + 2.00 * 10 = 70",
        69..=72,
    ));
    s.observe(foe)
        .mana
        .assert_in(Interval::data("enemy Sven 50 + 0.80 * 10 = 58", 57..=60));

    // Backpack removes all passive stats & aura; unbackpack mutes 6 s then restores.
    s.hero(lion).backpack("item_arcane_boots", 0);
    s.advance(0.7.s());
    s.observe(lion).max_mana.assert_eq(303);
    s.observe(lion).move_speed.assert_eq(fx(290));
    s.hero(lion).set_vitals(None, Some(50));
    s.hero(ally).set_vitals(None, Some(50));
    s.advance(10.s());
    s.observe(lion).mana.assert_in(Interval::data(
        "Lion backpacked: 50 + 0.95 * 10 = 59.5",
        58..=61,
    ));
    s.observe(ally).mana.assert_in(Interval::data(
        "ally Tidehunter aura gone: 50 + 1.00 * 10 = 60",
        59..=62,
    ));

    // Unbackpack restores after 6 s mute cooldown.
    s.hero(lion).unbackpack("item_arcane_boots", 0);
    s.advance(6.5.s());
    s.observe(lion).max_mana.assert_eq(453);
    s.observe(lion).move_speed.assert_eq(fx(340));

    // Dropping removes stats and aura cleanly.
    s.hero(lion).drop_item("item_arcane_boots", arena_east(80));
    s.advance(0.7.s());
    s.observe(lion).item("item_arcane_boots").has.assert_false();
    s.observe(lion).max_mana.assert_eq(303);
    s.observe(lion).move_speed.assert_eq(fx(290));
}

#[test]
fn arcane_boots_replenish_mana_radius_aoe_bonus_cd_and_backpack_tick_rate() {
    // Active Replenish Mana: +150 mana to self & allied heroes within 1200 u, 50 s CD, 0 mana.
    // Shiva's Guard (+60 AoE) widens replenish radius to 1260 u.
    let (mut s, [lion, near_ally, far_ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_arcane_boots"),
        Seat::rad(HeroId::TIDEHUNTER).east(1150),
        Seat::rad(HeroId::SVEN).east(1250),
        Seat::dire(HeroId::LINA).east(300),
    ])
    .passive()
    .build();

    s.hero(lion).set_vitals(None, Some(0));
    s.hero(near_ally).set_vitals(None, Some(50));
    s.hero(far_ally).set_vitals(None, Some(50));
    s.hero(foe).set_vitals(None, Some(50));

    // Cast at 0 mana (cost is 0): self and ally at 1150 u gain +150; ally at 1250 u and enemy get 0.
    s.hero(lion).use_item("item_arcane_boots").until_cast();
    s.advance(100.ms());
    s.observe(lion)
        .item("item_arcane_boots")
        .cooldown
        .assert_in(Interval::data("50 s CD after 100 ms", 49.5.s()..=50.1.s()));
    s.observe(lion)
        .mana
        .assert_in(Interval::data("self 0 + 150 mana", 149..=153));
    s.observe(near_ally)
        .mana
        .assert_in(Interval::data("near ally 50 + 150 mana", 199..=203));
    s.observe(far_ally)
        .mana
        .assert_in(Interval::data("far ally outside 1200 u: 50", 49..=52));
    s.observe(foe)
        .mana
        .assert_in(Interval::data("enemy hero gets 0 mana", 49..=52));

    // Active cooldown ticks at 1x in active slot, 0.5x in backpack, 0x when dropped.
    s.advance(10.s());
    s.observe(lion)
        .item("item_arcane_boots")
        .cooldown
        .assert_in(Interval::data(
            "active slot ~39.9 s left",
            39.4.s()..=40.3.s(),
        ));
    s.hero(lion).backpack("item_arcane_boots", 0);
    s.advance(20.s());
    // 20 s in backpack advances CD by 10 s -> ~29.9 s remaining.
    s.observe(lion)
        .item("item_arcane_boots")
        .cooldown
        .assert_in(Interval::data(
            "backpack 0.5x ~29.9 s left",
            29.2.s()..=30.6.s(),
        ));

    // Shiva's Guard (+60 AoE) widens replenish radius to 1260 u: ally at 1250 u now receives +150 mana.
    s.hero(lion).unbackpack("item_arcane_boots", 0);
    s.advance(6.5.s());
    s.hero(lion)
        .item("item_shivas_guard")
        .refresh_hero(true, true);
    s.advance(200.ms());
    s.hero(far_ally).set_vitals(None, Some(50));
    s.hero(lion).use_item("item_arcane_boots").until_cast();
    s.advance(100.ms());
    s.observe(far_ally).mana.assert_in(Interval::data(
        "ally at 1250 u receives +150 mana with Shiva's +60 AoE",
        199..=203,
    ));
}

#[test]
fn arcane_boots_duplicate_boots_ms_basilius_aura_stacking_and_shared_cd() {
    // Boots MS does not stack (Arcane +50 vs Power Treads +45 -> max 50 -> 340 MS).
    // Two Arcane Boots: +300 max_mana (603), self +0.25 stacks (+0.50), aura +1.0 does not double-stack.
    // Casting one Arcane Boots puts both copies on 50 s cooldown.
    let (mut s, [lion, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .item("item_arcane_boots")
            .item("item_power_treads"),
        Seat::rad(HeroId::TIDEHUNTER).east(300),
        Seat::dire(HeroId::SVEN).east(800),
    ])
    .passive()
    .build();

    s.observe(lion).move_speed.assert_eq(fx(340));
    s.hero(lion).drop_item("item_power_treads", arena_east(-40));
    s.advance(200.ms());
    s.hero(lion).item("item_arcane_boots");
    s.advance(200.ms());

    // Two Arcane Boots: +300 max_mana (303 + 300 = 603), MS still 340.
    s.observe(lion).max_mana.assert_eq(603);
    s.observe(lion).move_speed.assert_eq(fx(340));

    // Lion mana regen: 0.95 + 0.50 (2x self) + 1.00 (single aura) = 2.45/s -> +24.5 in 10 s.
    // Ally Tidehunter: 1.00 + 1.00 (single aura, even if ally also holds Basilius!) = 2.00/s.
    s.hero(ally).item("item_ring_of_basilius");
    s.advance(200.ms());
    s.hero(lion).set_vitals(None, Some(50));
    s.hero(ally).set_vitals(None, Some(50));
    s.advance(10.s());
    s.observe(lion).mana.assert_in(Interval::data(
        "Lion 2x Arcane: 50 + 2.45 * 10 = 74.5",
        73..=76,
    ));
    s.observe(ally).mana.assert_in(Interval::data(
        "ally with Basilius + Arcane aura (non-stacking): 50 + (1.0 + 0.25 + 1.0) * 10 = 72.5",
        71..=74,
    ));

    // Shared cooldown across duplicate Arcane Boots: using slot 0 cools slot 1 as well.
    s.hero(lion).set_vitals(None, Some(100));
    s.hero(lion).use_item("item_arcane_boots").until_cast();
    s.advance(100.ms());
    s.observe(lion)
        .mana
        .assert_in(Interval::data("first cast restores +150", 249..=253));
    // Attempting to cast again immediately is rejected (both copies on 50 s CD; keep rejected last).
    s.hero(lion)
        .try_use_item("item_arcane_boots")
        .expect_any_rejected();
}

#[test]
fn arcane_boots_mute_silence_break_bkb_tp_channel_and_illusions() {
    let (mut s, [lion, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::LION).items(["item_arcane_boots", "item_manta", "item_tpscroll"]),
        Seat::rad(HeroId::TIDEHUNTER)
            .east(300)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::SVEN).east(800),
    ])
    .passive()
    .build();

    // Silenced: CAN cast Arcane Boots.
    s.hero(lion)
        .set_vitals(None, Some(50))
        .control(Target::None, ControlKind::Silence, 3.s());
    s.hero(ally).set_vitals(None, Some(50));
    s.hero(lion).use_item("item_arcane_boots").until_cast();
    s.advance(100.ms());
    s.observe(lion)
        .mana
        .assert_in(Interval::data("silenced Lion casts +150", 199..=203));
    s.observe(ally)
        .mana
        .assert_in(Interval::data("ally gets +150", 199..=203));

    // Broken: passive aura & active still work; BKB ally still gets +150 (set mana AFTER 50-mana BKB cast).
    s.hero(lion).refresh_hero(true, true);
    s.advance(3.2.s());
    s.hero(ally).use_item("item_black_king_bar").until_cast();
    s.hero(ally).set_vitals(None, Some(50));
    s.hero(lion)
        .set_vitals(None, Some(50))
        .break_passives(3.s());
    s.hero(lion).use_item("item_arcane_boots").until_cast();
    s.advance(100.ms());
    s.observe(lion)
        .mana
        .assert_in(Interval::data("broken Lion still casts +150", 199..=203));
    s.observe(ally)
        .mana
        .assert_in(Interval::data("BKB ally still gets +150", 199..=203));

    // Manta illusions inherit +50 MS from Arcane Boots ((290 + 50) * 1.06 Manta MS = 360.4)
    // and carry the +1.0/s Basilius aura when main hero teleports away.
    s.advance(3.2.s());
    s.hero(lion)
        .refresh_hero(true, true)
        .use_item("item_manta")
        .until_cast();
    s.advance(300.ms());
    let illu0 = s.illusion(lion, 0);
    let illu1 = s.illusion(lion, 1);
    s.observe(illu0).move_speed.assert_in(Interval::data(
        "Manta illusion (290 + 50) * 1.06 = 360.4 MS",
        dotaoss_proto::Fixed::from_ratio(3603, 10)..=dotaoss_proto::Fixed::from_ratio(3605, 10),
    ));
    // Teleport main Lion >1500 u away so only illusions remain next to ally Tidehunter.
    s.hero(lion).at(arena_east(1550));
    s.advance(0.7.s());
    s.hero(ally).set_vitals(None, Some(50));
    s.advance(10.s());
    s.observe(ally).mana.assert_in(Interval::data(
        "ally near Manta illusions gets +1.0/s aura: 50 + 2.0 * 10 = 70",
        69..=72,
    ));
    s.hero(lion).destroy(illu0).destroy(illu1).at(ARENA_WEST);
    s.advance(200.ms());

    // Muted: CANNOT cast Arcane Boots (put hard-stop rejected check last).
    s.hero(lion)
        .refresh_hero(true, true)
        .set_vitals(None, Some(50))
        .mute(3.s());
    s.hero(lion)
        .try_use_item("item_arcane_boots")
        .expect_any_rejected();
}

#[test]
#[ignore = "pv3 RED: an item_arcane_boots order mid-TP Scroll is held until the TP lands in live Dota 7029 (cd 0 at +0.2 s, lands 201 u from the fountain target, then fires: cd 49.2 at +3.5 s), whereas dotaoss casts it at once and cancels the TP (cd 49.8 at +0.2 s, stays at 13248,5000, cd 46.5 at +3.5 s)"]
fn arcane_boots_ordered_mid_tp_scroll_does_not_cancel_tp() {
    let (mut s, [lion, _]) = TestServer::arena([
        Seat::rad(HeroId::LION).items([
            "item_arcane_boots",
            "item_tpscroll",
            "item_ancient_janggo",
        ]),
        Seat::dire(HeroId::SVEN).east(2200),
    ])
    .passive()
    .build();

    let fountain = s.fountain_pos(Team::Radiant);
    s.hero(lion).refresh_hero(true, true);
    s.hero(lion).use_item_on("item_tpscroll", fountain);
    s.advance(400.ms());
    // Control: an IGNORE_CHANNEL item ordered mid-channel goes off at once in both engines.
    s.hero(lion).use_item("item_ancient_janggo").until_cast();
    s.observe(lion)
        .item("item_ancient_janggo")
        .cooldown
        .assert_eq(45.s());
    s.hero(lion).use_item("item_arcane_boots");
    s.advance(200.ms());
    // Live 7029 holds the order behind the channel: nothing has gone off yet...
    s.observe(lion)
        .item("item_arcane_boots")
        .cooldown
        .assert_eq(0.s());
    s.advance(3.3.s());
    // ...the TP lands at the fountain...
    s.observe(lion).pos.assert_within(
        fountain,
        Interval::data("TP Scroll completes to Radiant Fountain", fx(0)..=fx(900)),
    );
    // ...and the held order goes off right after the landing.
    s.observe(lion)
        .item("item_arcane_boots")
        .cooldown
        .assert_in(Interval::data(
            "held order fires as the TP lands, 0.6..=1.0 s before this read (live 49.2)",
            49.0.s()..=49.4.s(),
        ));
}
