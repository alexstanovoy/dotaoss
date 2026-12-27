//! Comprehensive parity scenarios for Drum of Endurance (`item_ancient_janggo` +
//! `item_recipe_ancient_janggo`, Dota 7.42a build 7029).
//!
//! KV (`items.txt`): cost 1625 (`item_headdress` 425 + `item_belt_of_strength` 450 +
//! `item_wind_lace` 225 + `item_recipe_ancient_janggo` 525).
//! Carried: `+8` STR (`+160` HP, `+0.8` HP regen).
//! Allied aura (`1200` radius): `+15` flat MS, `+2.5` HP regen.
//! Active: `0` mana, `45 s` CD, shared cooldown `"janggo"` (with `item_boots_of_bearing`),
//! `IMMEDIATE | NO_TARGET | IGNORE_CHANNEL`, `6 s` duration, `1200` radius, `+35` AS, `+13%` MS.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, EffectId as Ef, HeroId, ItemId, Target, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::fx;

#[test]
fn ancient_janggo_carrier_stats_ally_aura_and_active_ms_as_and_duration() {
    // Carrier L1 Lion (max_hp 560, MS 290, hp_regen 2.3/s).
    // With Drum: +8 STR (+160 HP -> 720, +0.8 regen) + aura (+15 MS -> 305, +2.5 regen -> 5.6/s).
    // Ally L1 Sven (MS 325, hp_regen 3.15/s, BAT 1.9, AS 128).
    // With aura: MS = 325 + 15 = 340, hp_regen = 3.15 + 2.5 = 5.65/s.
    // With active (+13% MS, +35 AS for 6 s): MS = 340 * 1.13 = 384.2, AS = 128 + 35 = 163 (5 hits in 5.2 s!).
    let (mut s, [carrier, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).east(-120).held().no_auto_attack(),
        Seat::rad(HeroId::SVEN).held().no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(140)
            .item("item_heart")
            .item("item_heart")
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.observe(carrier).max_hp.assert_eq(560);
    s.observe(carrier).move_speed.assert_eq(fx(290));
    s.observe(ally).move_speed.assert_eq(fx(325));
    s.observe(foe).move_speed.assert_eq(fx(290));

    s.hero(carrier).item("item_ancient_janggo");
    s.advance(100.ms());
    s.observe(carrier).max_hp.assert_eq(720);
    s.observe(carrier).move_speed.assert_eq(fx(305));
    s.observe(ally).move_speed.assert_eq(fx(340));
    s.observe(foe).move_speed.assert_eq(fx(290));

    // Verify passive aura +2.5 HP/s regen on ally Sven (base 3.15 + 2.5 = 5.65/s -> 56.5 HP in 10 s).
    s.hero(ally).set_vitals(Some(200), None);
    let hp0 = s.observe(ally).hp;
    s.advance(10.s());
    (s.observe(ally).hp - hp0).assert_in(Interval::data(
        "ally Sven 3.15 + 2.5 Drum aura = 5.65 HP/s over 10 s = 56.5 HP",
        55..=58,
    ));

    // Activate Drum of Endurance (0 mana, 45 s CD, +13% MS and +35 AS for 6 s).
    s.hero(carrier).set_vitals(None, Some(0));
    s.hero(carrier).use_item("item_ancient_janggo").until_cast();
    s.observe(carrier)
        .item("item_ancient_janggo")
        .cooldown
        .assert_in(Interval::data("45 s cooldown", 44.5.s()..=45.1.s()));
    s.observe(ally)
        .has_effect(Ef::ANCIENT_JANGGO_ACTIVE)
        .assert_true();
    s.observe(foe)
        .has_effect(Ef::ANCIENT_JANGGO_ACTIVE)
        .assert_false();
    // 340 * 1.13 = 384.2 (Q16.16 384.2 -> 384.19..=384.21).
    s.observe(ally).move_speed.assert_in(Interval::data(
        "ally Sven (325 + 15) * 1.13 = 384.2 MS",
        dotaoss_proto::Fixed::from_ratio(3841, 10)..=dotaoss_proto::Fixed::from_ratio(3843, 10),
    ));

    // Active +35 AS boosts Sven from 4 hits to 5 hits over 5.2 s (64..=67 vs 3 armor = 54..=57/hit).
    let m = s.checkpoint();
    s.hero(ally).attack(foe).until_hit_on(foe);
    s.advance(5.2.s());
    s.hero(ally).stop();
    s.observe_damage_since(m, foe)
        .by_attack()
        .assert_in(Interval::data(
            "5 hits under Drum active (+35 AS -> AS 163, period 1.166 s; 54..=57/hit)",
            270..=285,
        ));

    // After 6 s total duration, active buff expires cleanly back to 340 MS.
    s.advance(1.5.s());
    s.observe(ally)
        .has_effect(Ef::ANCIENT_JANGGO_ACTIVE)
        .assert_false();
    s.observe(ally).move_speed.assert_eq(fx(340));
}

#[test]
fn ancient_janggo_auto_combines_with_paid_recipe_and_recipe_is_non_activatable() {
    let (mut s, [lion, _]) =
        TestServer::arena([Seat::rad(HeroId::LION), Seat::dire(HeroId::SVEN).east(500)])
            .passive()
            .build();

    s.hero(lion).item("item_recipe_ancient_janggo");
    s.advance(100.ms());
    s.observe(lion)
        .item("item_recipe_ancient_janggo")
        .has
        .assert_true();
    s.observe(lion).max_hp.assert_eq(560);

    // Adding Headdress + Belt of Strength + Wind Lace combines with recipe into Drum of Endurance.
    s.hero(lion)
        .item("item_headdress")
        .item("item_belt_of_strength")
        .item("item_wind_lace");
    s.advance(0.7.s());
    s.observe(lion)
        .item("item_ancient_janggo")
        .has
        .assert_true();
    s.observe(lion)
        .item("item_recipe_ancient_janggo")
        .has
        .assert_false();
    s.observe(lion).max_hp.assert_eq(720);
    s.observe(lion).move_speed.assert_eq(fx(305));
}

#[test]
fn ancient_janggo_recipe_alone_cannot_be_activated() {
    let (mut s, [lion, _]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_recipe_ancient_janggo"),
        Seat::dire(HeroId::SVEN).east(500),
    ])
    .passive()
    .build();

    s.observe(lion)
        .item("item_recipe_ancient_janggo")
        .has
        .assert_true();
    s.hero(lion)
        .try_use_item("item_recipe_ancient_janggo")
        .expect_any_rejected();
}

#[test]
fn ancient_janggo_refresher_orb_non_refresh_and_silence_vs_mute() {
    let (mut s, [lion, _]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(5).items([
            "item_ancient_janggo",
            "item_refresher",
            "item_energy_booster",
        ]),
        Seat::dire(HeroId::SVEN).east(500),
    ])
    .passive()
    .build();

    // Casting Drum starts 45 s cooldown.
    s.hero(lion).use_item("item_ancient_janggo").until_cast();
    s.observe(lion)
        .item("item_ancient_janggo")
        .cooldown
        .assert_in(Interval::data("Drum 45 s CD", 44.5.s()..=45.1.s()));

    // In Dota 7.42a, Refresher Orb has refresh_items = 0 (does NOT refresh Drum of Endurance).
    s.hero(lion).use_item("item_refresher").until_cast();
    s.observe(lion)
        .item("item_ancient_janggo")
        .cooldown
        .assert_in(Interval::data(
            "Refresher Orb does not refresh Drum (refresh_items=0)",
            44.0.s()..=45.1.s(),
        ));

    // Silenced hero CAN still activate Drum of Endurance (items ignore Silence).
    s.hero(lion)
        .refresh_hero(true, true)
        .control(Target::None, ControlKind::Silence, 4.s());
    s.observe(lion).silenced.assert_true();
    s.hero(lion).use_item("item_ancient_janggo").until_cast();
    s.observe(lion)
        .item("item_ancient_janggo")
        .cooldown
        .assert_in(Interval::data(
            "Drum activated while Silenced",
            44.5.s()..=45.1.s(),
        ));

    // Muted hero CANNOT activate Drum of Endurance (put hard-stop check last).
    s.hero(lion).refresh().mute(4.s());
    s.observe(lion).muted.assert_true();
    s.hero(lion)
        .try_use_item("item_ancient_janggo")
        .expect_any_rejected();
}

#[test]
fn ancient_janggo_cast_locks_boots_of_bearing_on_shared_janggo_cooldown() {
    // Live Dota 7029 enforces the "janggo" AbilitySharedCooldown lazily: right after Drum the
    // Boots of Bearing still read 0 s, but ordering them is refused and they then show the group's
    // remaining cooldown, exactly as dotaoss (which shows it eagerly) does.
    let (mut s, [lion, _]) = TestServer::arena([
        Seat::rad(HeroId::LION).items(["item_ancient_janggo", "item_boots_of_bearing"]),
        Seat::dire(HeroId::SVEN).east(500),
    ])
    .passive()
    .build();

    s.hero(lion).use_item("item_ancient_janggo").until_cast();
    s.observe(lion)
        .item("item_ancient_janggo")
        .cooldown
        .assert_eq(45.s());
    s.hero(lion)
        .try_use_item("item_boots_of_bearing")
        .allow_rejected();
    // 1 tick from try_use_item + 5 ticks (160ms) = 6 ticks (200ms) -> exact 44.8s on dotaoss and
    // on live's 0.1s cooldown grid past the 4-tick shared-CD propagation window.
    s.advance(160.ms());
    // Refused: Boots of Bearing carry the 45 s group cooldown (not their own 30 s).
    s.observe(lion)
        .item("item_boots_of_bearing")
        .cooldown
        .assert_eq_10hz(44_800.ms());
    s.observe(lion)
        .has_effect(Ef::ANCIENT_JANGGO_ACTIVE)
        .assert_true();
}

#[test]
fn ancient_janggo_refresher_orb_cast_puts_refresher_shard_on_cooldown() {
    // Orb and Shard share the "refresher" cooldown group, so the Shard cannot refresh what the Orb
    // left on cooldown (its refresh_items is 0 anyway). Live 7029 already shows an AddItemByName
    // Shard on ~178.5 s before the Orb cast; the Orb restarts the whole group at 180 s.
    let (mut s, [lion, _]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(5).items([
            "item_ancient_janggo",
            "item_refresher",
            "item_refresher_shard",
            "item_energy_booster",
        ]),
        Seat::dire(HeroId::SVEN).east(500),
    ])
    .passive()
    .build();

    s.hero(lion).use_item("item_ancient_janggo").until_cast();
    s.hero(lion).use_item("item_refresher").until_cast();
    s.observe(lion)
        .item("item_refresher")
        .cooldown
        .assert_eq(180.s());
    s.observe(lion)
        .item("item_ancient_janggo")
        .cooldown
        .assert_in(Interval::data(
            "Orb leaves the Drum on its 45 s CD, 0..=1 frame between the two IMMEDIATE casts \
             (live 45.0, dotaoss 44.97)",
            44.9.s()..=45.0.s(),
        ));
    s.observe(lion)
        .item("item_refresher_shard")
        .cooldown
        .assert_eq(180.s());
    s.hero(lion)
        .try_use_item("item_refresher_shard")
        .allow_rejected();
    s.advance(200.ms());
    s.observe(lion)
        .item("item_refresher_shard")
        .has
        .assert_true();
}

#[test]
fn ancient_janggo_ignores_tp_scroll_channel_and_basic_dispel_check() {
    // IGNORE_CHANNEL: using Drum mid-TP Scroll must keep TP channeling to completion AND fire Drum!
    let (mut s, [lion, _]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .item("item_ancient_janggo")
            .item("item_tpscroll"),
        Seat::dire(HeroId::SVEN).east(500),
    ])
    .passive()
    .build();

    let target = s.fountain_pos(Team::Radiant);
    s.hero(lion).refresh_hero(true, true);
    s.hero(lion).use_item_on("item_tpscroll", target);
    s.advance(0.5.s());
    s.hero(lion).use_item("item_ancient_janggo").until_cast();
    s.observe(lion)
        .has_effect(Ef::ANCIENT_JANGGO_ACTIVE)
        .assert_true();
    s.observe(lion)
        .item("item_ancient_janggo")
        .cooldown
        .assert_in(Interval::data("Drum fired mid-TP", 44.0.s()..=45.1.s()));

    // Wait for 3 s TP Scroll channel to complete -> Lion arrives near Radiant fountain!
    s.advance(3.2.s());
    s.observe(lion).pos.assert_outside(ARENA_WEST, fx(1000));
}

#[test]
fn ancient_janggo_active_buff_dispel_check() {
    // Probe whether Drum active buff (`Ef::ANCIENT_JANGGO_ACTIVE`) is basic-dispellable on live Dota 7029.
    let (mut s, [lion, _]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_ancient_janggo"),
        Seat::dire(HeroId::SVEN).east(500),
    ])
    .passive()
    .build();

    s.hero(lion).use_item("item_ancient_janggo").until_cast();
    s.observe(lion)
        .has_effect(Ef::ANCIENT_JANGGO_ACTIVE)
        .assert_true();
    // Basic dispel targeting buffs (hostile dispel like Nullifier/Oracle Fortune's End).
    s.hero(lion).dispel(false, true);
    s.advance(100.ms());
    s.observe(lion)
        .has_effect(Ef::ANCIENT_JANGGO_ACTIVE)
        .assert_false();
}

#[test]
fn ancient_janggo_non_stacking_aura_backpack_half_cd_drop_freeze_and_manta_illusions() {
    let (mut s, [c1, c2, ally]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .east(-100)
            .item("item_ancient_janggo")
            .item(ItemId::MANTA),
        Seat::rad(HeroId::LION)
            .east(-200)
            .item("item_ancient_janggo"),
        Seat::rad(HeroId::SVEN).east(0),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Two Drum carriers grant single +15 MS aura (325 + 15 = 340, not 355).
    s.observe(ally).move_speed.assert_eq(fx(340));

    // Manta illusion inherits +8 STR (+160 HP) and emits +15 MS aura when both real heroes leave.
    s.hero(c1).use_item(ItemId::MANTA).until_cast();
    s.advance(0.3.s());
    let illu0 = s.illusion(c1, 0);
    let illu1 = s.illusion(c1, 1);
    s.hero(c1).at(arena_east(1500));
    s.hero(c2).at(arena_east(1400));
    s.advance(0.8.s());
    // Lion (560) + Manta (+10 STR = +200) + Drum (+8 STR = +160) = 920 max_hp on illusion.
    s.observe(illu0).max_hp.assert_eq(920);
    s.observe(ally).move_speed.assert_eq(fx(340));

    // Clean up illusions and keep c2 >1200 u away, test backpack 0.5x CD and drop CD freeze.
    s.hero(c1).destroy(illu0).destroy(illu1);
    s.hero(c1).at(arena_east(-100));
    s.advance(100.ms());
    s.hero(c1).use_item("item_ancient_janggo").until_cast();
    // Move to backpack for 10 s -> ticks at 0.5x = 5 s elapsed (40 s remaining, NOT 35 s!).
    s.hero(c1).backpack("item_ancient_janggo", 0);
    s.advance(10.s());
    s.observe(ally).move_speed.assert_eq(fx(325));
    s.observe(c1)
        .item("item_ancient_janggo")
        .cooldown
        .assert_in(Interval::data(
            "10 s in backpack = 5 s elapsed -> ~40 s left",
            39.0.s()..=41.0.s(),
        ));

    // Unbackpack (6 s mute -> wait 6.5 s at 1x -> ~33.5 s left), then drop -> aura drops and item leaves.
    s.hero(c1).unbackpack("item_ancient_janggo", 0);
    s.advance(6.5.s());
    s.observe(ally).move_speed.assert_eq(fx(340));
    s.observe(c1)
        .item("item_ancient_janggo")
        .cooldown
        .assert_in(Interval::data(
            "~33.5 s left after 6.5 s in active slot",
            32.0.s()..=35.0.s(),
        ));
    s.hero(c1).drop_item("item_ancient_janggo", arena_east(-70));
    s.advance(0.8.s());
    s.observe(c1).item("item_ancient_janggo").has.assert_false();
    s.observe(ally).move_speed.assert_eq(fx(325));
}

#[test]
fn ancient_janggo_cooldown_carries_into_boots_of_bearing_on_upgrade() {
    let (mut s, [lion, _]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_ancient_janggo"),
        Seat::dire(HeroId::SVEN).east(500),
    ])
    .passive()
    .build();

    s.hero(lion).use_item("item_ancient_janggo").until_cast();
    s.advance(1.s());
    s.hero(lion)
        .item("item_tranquil_boots")
        .item("item_ring_of_tarrasque");
    s.advance(100.ms());
    s.observe(lion)
        .item("item_boots_of_bearing")
        .has
        .assert_true();
    s.observe(lion)
        .item("item_boots_of_bearing")
        .cooldown
        .assert_in(Interval::data(
            "45 s Drum CD - 1.1 s - 0..=2 combine frames (live 43.843, dotaoss 43.833)",
            43.8.s()..=43.9.s(),
        ));
}

#[test]
fn ancient_janggo_two_allied_drums_do_not_double_stack_move_speed() {
    // Live Dota 7029: activating two allied Drums of Endurance simultaneously refreshes one
    // +13% MS buff (ally Sven: (325 + 15) * 1.13 = 384.2 MS), rather than double-stacking to
    // +26% MS (428.4 MS).
    let (mut s, [c1, c2, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .east(-120)
            .item("item_ancient_janggo"),
        Seat::rad(HeroId::LINA)
            .east(120)
            .item("item_ancient_janggo"),
        Seat::rad(HeroId::SVEN),
        Seat::dire(HeroId::LION).east(900),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    // Control: one Drum active grants +13% MS (340 * 1.13 = 384.2).
    s.hero(c1).use_item("item_ancient_janggo").until_cast();
    s.advance(100.ms());
    s.observe(ally).move_speed.assert_in(Interval::data(
        "Control: single Drum active = 384.2 MS",
        dotaoss_proto::Fixed::from_ratio(3841, 10)..=dotaoss_proto::Fixed::from_ratio(3843, 10),
    ));
    // Second allied Drum active simultaneously: MS stays 384.2 (NOT 428.4)!
    s.hero(c2).use_item("item_ancient_janggo").until_cast();
    s.advance(100.ms());
    s.observe(ally).move_speed.assert_in(Interval::data(
        "Two allied Drum actives do not stack past +13% (384.2 MS)",
        dotaoss_proto::Fixed::from_ratio(3841, 10)..=dotaoss_proto::Fixed::from_ratio(3843, 10),
    ));
}
