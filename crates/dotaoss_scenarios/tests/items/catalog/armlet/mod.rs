//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Armlet of Mordiggian (`item_armlet` + `item_recipe_armlet`).
//!
//! Build 7029 KV: cost `2500` (`item_helm_of_iron_will` 975 + `item_gloves` 450 +
//! `item_blades_of_attack` 450 + `item_recipe_armlet` 625), passive `+15` dmg / `+25` AS /
//! `+6` armor / `+5` HP regen, active Unholy Strength (`NO_TARGET | TOGGLE | IGNORE_CHANNEL |
//! IGNORE_INVISIBLE`, `0` mana): `+25` STR (`+500` HP), `+35` bonus dmg, `+4` armor,
//! `-45` HP/s non-lethal drain (floor 1 HP), `0.6s` strength ramp.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, EffectId as Ef, HeroId, ItemId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, fixed};

/// Passive Armlet bonuses (`+15` dmg, `+25` AS, `+6` armor, `+5` HP regen), Unholy Strength
/// toggle ramp (`0.6s` to `+25` STR = `+500` HP, `+35` bonus dmg + `+25` STR dmg = `+60` dmg on
/// Mars, `+4` armor), `-45` HP/s non-lethal drain (floors at `>= 1` HP), toggle off (non-lethal
/// HP drop), Mute blocking toggle while Silence/Break do not, and backpack/drop cleanup.
#[test]
fn armlet_passives_toggle_ramp_drain_non_lethal_mute_silence_break_and_drop() {
    // L1 Mars: STR 23 (HP 660), AGI 18 (armor 3.0), avg dmg 30 + 23 = 53, AS 118.
    // Passive Armlet: armor 3 + 6 = 9.0, avg dmg 53 + 15 = 68, AS 118 + 25 = 143.
    // Toggled Armlet (after 0.6s ramp): STR 23 + 25 = 48 (HP 1160), armor 9 + 4 = 13.0,
    // avg dmg 68 + 25 + 35 = 128.
    let (mut s, [mars, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_armlet"),
        Seat::dire(HeroId::LINA).east(1000),
    ])
    .passive()
    .build();

    // 1. Passive Armlet bonuses on L1 Mars.
    s.observe(mars).max_hp.assert_eq(660);
    s.observe(mars).armor.assert_eq(fixed!(9));
    s.observe(mars).attack_damage.assert_eq(68);

    // 2. Toggle ON: mid-ramp at 0.3s max_hp is partially ramped (+8..16 STR -> 820..=980);
    // after 0.75s fully ramped to 1160!
    // (Armlet toggle_cooldown is 0.036s < 0.05s ItemUsed wait threshold, so use explicit advance.)
    s.hero(mars).use_item("item_armlet");
    s.advance(300.ms());
    s.observe(mars)
        .has_effect(Ef::UNHOLY_STRENGTH)
        .assert_true();
    s.observe(mars).max_hp.assert_in(Interval::data(
        "Mid-ramp Armlet at 0.3s (+8..16 STR = +160..320 HP -> 820..=980)",
        820..=980,
    ));
    s.advance(450.ms());
    s.observe(mars).max_hp.assert_eq(1160);
    s.observe(mars).armor.assert_eq(fixed!(13));
    s.observe(mars).attack_damage.assert_eq(128);

    // 3. Health drain (-45 HP/s) minus Mars regen (~2.55 + 5.0 + 2.5 STR = ~10 HP/s -> ~-35 HP/s)
    // is NON-LETHAL: from 20 HP after 1.5s stays alive at 1 HP!
    s.hero(mars).set_vitals(Some(20), None);
    s.advance(1.5.s());
    s.observe(mars).alive.assert_true();
    s.observe(mars).hp.assert_in(Interval::data(
        "Unholy Strength -45 HP/s drain is non-lethal (floors at 1 HP)",
        1..=3,
    ));

    // 4. Mute blocks toggling OFF; Silence & Break do NOT block toggle or passive armor/dmg!
    s.hero(mars).mute(2.s());
    s.advance(100.ms());
    s.hero(mars).try_use_item("item_armlet").allow_rejected();
    s.advance(100.ms());
    s.observe(mars)
        .has_effect(Ef::UNHOLY_STRENGTH)
        .assert_true();

    s.advance(2.1.s());
    s.hero(mars)
        .control(mars, ControlKind::Silence, 2.s())
        .control(mars, ControlKind::Break, 2.s());
    s.advance(100.ms());
    s.observe(mars).silenced.assert_true();
    s.observe(mars).broken.assert_true();
    s.observe(mars).armor.assert_eq(fixed!(13));
    // Toggle OFF while Silenced + Broken -> succeeds, non-lethal from low HP, back to 660 HP / 9 armor!
    s.hero(mars).use_item("item_armlet");
    s.advance(200.ms());
    s.observe(mars)
        .has_effect(Ef::UNHOLY_STRENGTH)
        .assert_false();
    s.observe(mars).alive.assert_true();
    s.observe(mars).max_hp.assert_eq(660);
    s.observe(mars).armor.assert_eq(fixed!(9));

    // 5. Toggled Armlet moved to backpack drops Unholy Strength and passive stats immediately.
    s.advance(2.1.s());
    s.hero(mars).set_pools(100, 100).use_item("item_armlet");
    s.advance(750.ms());
    s.observe(mars).max_hp.assert_eq(1160);
    s.hero(mars).backpack("item_armlet", 0);
    s.advance(200.ms());
    s.observe(mars)
        .has_effect(Ef::UNHOLY_STRENGTH)
        .assert_false();
    s.observe(mars).max_hp.assert_eq(660);
    s.observe(mars).armor.assert_eq(fixed!(3));
    s.observe(mars).attack_damage.assert_eq(53);

    // 6. Drop removes Armlet cleanly.
    s.hero(mars).unbackpack("item_armlet", 0);
    s.advance(6.2.s());
    s.observe(mars).armor.assert_eq(fixed!(9));
    s.hero(mars).drop_item("item_armlet", ARENA_WEST);
    s.advance(200.ms());
    s.observe(mars).item("item_armlet").has.assert_false();
    s.observe(mars).armor.assert_eq(fixed!(3));
}

/// Toggling Armlet mid-TP Scroll channel preserves TP (`IGNORE_CHANNEL`), and Manta illusions
/// spawned while Armlet is active inherit the `+25` STR (`+500` max HP) without taking drain.
#[test]
fn armlet_toggle_mid_tp_scroll_and_manta_illusion_inheritance() {
    // L1 Mars + Manta (+10 STR, +26 AGI, +10 INT) + active Armlet (+25 STR):
    // STR = 23 + 10 + 25 = 58 -> HP = 200 + 58*20 = 1360!
    let (mut s, [mars, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item("item_armlet")
            .item("item_manta")
            .item("item_tpscroll"),
        Seat::dire(HeroId::LINA).east(1200),
    ])
    .passive()
    .build();
    let fountain = s.fountain_pos(Team::Radiant);
    s.hero(mars).refresh_hero(true, true);

    // 1. Toggle Armlet ON mid-TP Scroll channel -> Unholy Strength activates AND TP completes!
    s.hero(mars).use_item_on("item_tpscroll", fountain);
    s.advance(500.ms());
    s.hero(mars).use_item("item_armlet");
    s.advance(3.2.s());
    s.observe(mars)
        .has_effect(Ef::UNHOLY_STRENGTH)
        .assert_true();
    s.observe(mars).pos.assert_within(
        fountain,
        Interval::data(
            "Armlet toggle (IGNORE_CHANNEL) preserves TP Scroll",
            fixed!(0)..=fixed!(900),
        ),
    );

    // 2. Spawn Manta illusions while Armlet is fully ramped (max_hp 1360): after 0.9s past ramp,
    // illusion has full +25 STR (1360 max HP)!
    s.hero(mars).at(ARENA_WEST).set_pools(100, 100);
    s.advance(200.ms());
    s.observe(mars).max_hp.assert_eq(1360);
    s.hero(mars).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill0 = s.illusion(mars, 0);
    let ill1 = s.illusion(mars, 1);
    s.hero(mars).destroy(ill1);
    s.unit(ill0).hold();
    s.advance(800.ms());
    s.observe(ill0).max_hp.assert_eq(1360);
}

/// A Manta illusion spawned while Armlet is active ramps Unholy Strength from base HP on live 7029:
/// `+4` STR (`+80` HP) per `0.1s` from `860` to `1360` (`860, 940, 1020, ...`, full after
/// `0.6s`). The ramp phase shifts by one `0.1s` step across live runs (`940` or `1020` at `+0.33s`).
#[test]
fn armlet_manta_illusion_ramps_unholy_strength_from_base_hp() {
    let (mut s, [mars, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item("item_armlet")
            .item("item_manta"),
        Seat::dire(HeroId::LINA).east(1200),
    ])
    .passive()
    .build();

    // Control: Mars ramps to 1360 max HP (23 base + 10 Manta + 25 Armlet = 58 STR).
    s.hero(mars).use_item("item_armlet");
    s.advance(800.ms());
    s.observe(mars).max_hp.assert_eq(1360);

    s.hero(mars).use_item(ItemId::MANTA).until_cast();
    s.advance(133.ms());
    let ill0 = s.illusion(mars, 0);
    s.observe(ill0).max_hp.assert_in(Interval::data(
        "Spawn step or the next one: 860 + 0..=1 * 80",
        860..=940,
    ));
    s.advance(200.ms());
    s.observe(ill0).max_hp.assert_in(Interval::data(
        "Still ramping 0.2s later: 860 + 1..=3 * 80",
        940..=1100,
    ));
    s.advance(600.ms());
    s.observe(ill0).max_hp.assert_eq(1360);
}

/// Probe duplicate Armlets passive stat stacking on live Dota 7029 vs `dotaoss`:
/// `dotaoss` sets `Carried { unique: true }` which suppresses ALL passive bonuses (`armor`, `dmg`,
/// `AS`, `HP regen`) on the 2nd Armlet; verify live Dota 7029 for both armor and damage.
#[test]
fn armlet_duplicate_passive_stacking_check() {
    // L1 Mars: base armor 3.0, base avg dmg 53.
    // 1 Armlet: armor 9.0, avg dmg 68.
    // 2 Armlets: check whether armor stays 9 (shared) and whether bonus_damage stacks (+30 -> 83) or stays 68!
    let (mut s, [mars, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item("item_armlet")
            .item("item_armlet"),
        Seat::dire(HeroId::LINA).east(1000),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    s.observe(mars).armor.assert_eq(fixed!(9));
    s.observe(mars).attack_damage.assert_eq(68);
}

/// Tempest Double copies Armlet of Mordiggian, as it copies the Ogre Axe beside it.
#[test]
fn armlet_is_copied_by_tempest_double() {
    super::assert_tempest_double_copies("item_armlet", true);
}

#[test]
fn armlet_put_away_takes_its_strength_along_past_an_idle_second_armlet() {
    let (mut s, [mars, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS).items(["item_armlet", "item_armlet"]),
        Seat::dire(HeroId::LINA).east(1000),
    ])
    .passive()
    .build();
    s.hero(mars).use_item("item_armlet");
    s.advance(750.ms());
    s.observe(mars).max_hp.assert_eq(1160);
    s.hero(mars).backpack("item_armlet", 0);
    s.advance(200.ms());
    s.observe(mars)
        .has_effect(Ef::UNHOLY_STRENGTH)
        .assert_false();
    s.observe(mars).max_hp.assert_eq(660);
}

#[test]
fn armlet_back_from_the_backpack_grows_its_strength_from_nothing() {
    let (mut s, [mars, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_armlet"),
        Seat::dire(HeroId::LINA).east(1000),
    ])
    .passive()
    .build();
    s.hero(mars).use_item("item_armlet");
    s.advance(750.ms());
    s.hero(mars).backpack("item_armlet", 0);
    s.advance(200.ms());
    s.observe(mars).max_hp.assert_eq(660);
    s.hero(mars).unbackpack("item_armlet", 0);
    s.wait_effect(mars, Ef::UNHOLY_STRENGTH);
    s.observe(mars).max_hp.assert_eq(660);
    s.advance(800.ms());
    s.observe(mars).max_hp.assert_eq(1160);
}

#[test]
#[ignore = "pv3 RED: Manta illusion spawned with Armlet active takes Unholy Strength -45 HP/s drain (live 7029 illusion stays at 1360 HP after 3s, dotaoss drains to 1257 HP)"]
fn armlet_manta_illusion_does_not_take_unholy_strength_drain() {
    // Live Dota 7029: a Manta illusion spawned while Armlet Unholy Strength is active inherits
    // +25 STR (1360 max HP) and does NOT suffer the -45 HP/s health drain (heals to full 1360 HP).
    let (mut s, [mars, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item("item_armlet")
            .item("item_manta"),
        Seat::dire(HeroId::LINA).east(1200),
    ])
    .passive()
    .build();

    s.hero(mars).use_item("item_armlet");
    s.advance(800.ms());
    s.observe(mars).max_hp.assert_eq(1360);

    // Spawn Manta illusions while Unholy Strength is active.
    s.hero(mars).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill0 = s.illusion(mars, 0);
    let ill1 = s.illusion(mars, 1);
    s.hero(mars).destroy(ill1);
    s.unit(ill0).hold();
    // Wait for illusion Unholy Strength ramp (0.7s), top up both to full HP, then advance 3.0s!
    s.advance(800.ms());
    s.observe(ill0).max_hp.assert_eq(1360);
    s.set_hp(mars, 1360);
    s.set_hp(ill0, 1360);
    s.advance(3.s());
    // Positive control: real Mars drains -35 HP/s net (~1255 HP after 3s) in both engines.
    s.observe(mars).hp.assert_in(Interval::data(
        "Control: real Mars drains ~105 net HP over 3s (1360 -> ~1255)",
        1225..=1290,
    ));
    // Probe: Manta illusion takes ZERO Unholy Strength drain -> stays at full 1360 HP!
    s.observe(ill0).hp.assert_in(Interval::data(
        "Manta illusion takes 0 Armlet drain -> stays at 1360 HP",
        1345..=1360,
    ));
}

#[test]
fn armlet_toggle_preserves_shadow_blade_invisibility_and_drain_keeps_blink_ready() {
    // Unholy Strength has IGNORE_INVISIBLE and its -45 HP/s drain is HP removal that never puts
    // Blink Dagger on 3s damage cooldown.
    let (mut s, [mars, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item("item_armlet")
            .item("item_invis_sword")
            .item("item_blink"),
        Seat::dire(HeroId::LINA).east(1200),
    ])
    .passive()
    .build();

    s.hero(mars).use_item("item_invis_sword").until_cast();
    s.advance(400.ms());
    s.observe(mars).invisible.assert_true();

    // Toggle Armlet ON while invisible -> stays invisible, ramps to 1160 HP, Blink stays off CD!
    s.hero(mars).use_item("item_armlet");
    s.advance(1.2.s());
    s.observe(mars).invisible.assert_true();
    s.observe(mars)
        .has_effect(Ef::UNHOLY_STRENGTH)
        .assert_true();
    s.observe(mars).max_hp.assert_eq(1160);
    s.observe(mars).item("item_blink").cooldown.assert_eq(0.s());
}
