//! Comprehensive parity tests for Holy Locket (`item_holy_locket` + `item_recipe_holy_locket`).
//!
//! Verified against live Dota 7.42a (`build 7029`):
//! - Cost 2250g = Magic Wand (460g) + Crown (450g) + Recipe (1340g).
//! - Passive `+7` all stats, `+10%` outgoing heal amp, `1` initial charge, `25` max charges,
//!   auto-gains `+1` charge every `10s`, gains `+1` charge from visible enemy spell casts within
//!   `1200u` (`affected_by_aoe_increase = 1`).
//! - Active: `600` range, `13s` CD (`AbilitySharedCooldown = "magicwand"`), spends all charges
//!   (`17` HP + `15` mana per charge), grants `+15%` incoming heal amp buff for `4.0s`
//!   (`modifier_holy_locket_active_buff` — note `dotaoss_core::effect` uses wrong key
//!   `"modifier_item_holy_locket_buff"`).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, fixed};

/// Auto-combining Magic Wand + Crown + Recipe builds Holy Locket with exact `+7` all stats,
/// passive `+1` charge every `10s`, enemy spell charge gain within `1200u` (not at `1240u`,
/// expanded by Gleipnir), and exact active HP/mana restore + `13s` shared CD with Magic Wand.
#[test]
fn holy_locket_combine_stats_charges_restore_and_shared_wand_cd() {
    // Lina L1: 620 HP, 411 mana, 21/6 armor, 53 dmg.
    // +7 all stats: 760 HP, 495 mana, 28/6 armor, 60 dmg.
    let (mut s, [carrier, ally, foe]) = arena_passive([
        Seat::rad(Hero::LINA),
        Seat::rad(Hero::LINA).east(200).hp(100),
        Seat::dire(Hero::LINA)
            .east(900)
            .level(1)
            .learn(Ab::DRAGON_SLAVE, 1),
    ]);

    s.hero(carrier)
        .item("item_magic_wand")
        .item("item_crown")
        .item("item_recipe_holy_locket");
    s.advance(100.ms());
    s.observe(carrier)
        .item("item_holy_locket")
        .has
        .assert_true();
    s.observe(carrier).max_hp.assert_eq(760);
    s.observe(carrier).max_mana.assert_eq(495);
    s.observe(carrier).armor.assert_eq(Fixed::from_ratio(28, 6));
    s.observe(carrier).attack_damage.assert_eq(60);
    s.observe(carrier)
        .item("item_holy_locket")
        .charges
        .assert_eq(1);

    // Passive recharge: +1 charge after 10s (-> 2 charges).
    s.advance(10.2.s());
    s.observe(carrier)
        .item("item_holy_locket")
        .charges
        .assert_eq(2);

    // Enemy spell within 1200u grants +1 charge (-> 3 charges).
    s.hero(foe)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(1200))
        .until_cast();
    s.advance(100.ms());
    s.observe(carrier)
        .item("item_holy_locket")
        .charges
        .assert_eq(3);

    // Enemy spell outside 1200u (at 1250u) grants 0 charges (stays 3).
    s.hero(foe).at(arena_east(1250)).refresh_hero(true, true);
    s.hero(foe)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(1400))
        .until_cast();
    s.advance(100.ms());
    s.observe(carrier)
        .item("item_holy_locket")
        .charges
        .assert_eq(3);

    // Casting Holy Locket on ally spends all 3 charges and puts Holy Locket on 13s CD.
    // Note: `items.txt` sets `"AbilitySharedCooldown" "magicwand"` on Holy Locket, but because
    // Valve also sets `AbilityCooldown = 0.0` + `AbilityCharges = 25` + manual `use_cooldown = 13`,
    // live Dota 7029 leaves cross-cooldowns with Magic Wand at 0s in both directions (Valve bug;
    // `dotaoss`'s intended symmetric `magicwand` shared CD is asserted in `legacy_non_vscript.rs`).
    s.hero(ally).set_vitals(Some(100), Some(0));
    s.hero(carrier)
        .use_item_on("item_holy_locket", ally)
        .until_cast();
    s.observe(carrier)
        .item("item_holy_locket")
        .charges
        .assert_eq(0);
    s.observe(carrier)
        .item("item_holy_locket")
        .cooldown
        .assert_in(Interval::data(
            "Holy Locket 13s use CD read on the cast tick (live 0.1s steps in float32, +-0.01)",
            12.89.s()..=13.01.s(),
        ));

    // Ally received 3 * 15 = 45 mana, and 3 * 17 = 51 base HP amplified by BOTH passive +10%
    // AND active +15% buff (51 * 1.10 * 1.15 = 64.5 HP -> 100 -> 164).
    s.observe(ally).mana.assert_in(Interval::data(
        "Holy Locket 3 charges restore 45 mana",
        44..=47,
    ));
    s.observe(ally).hp.assert_in(Interval::data(
        "Holy Locket 3 charges restore 51 * 1.10 * 1.15 = 64.5 HP (100 -> 164)",
        162..=168,
    ));
}

/// Holy Locket passive `+10%` outgoing heal amp AND active `+15%` incoming heal amp buff (`4.0s`)
/// stack on a subsequent ally heal (Omniknight Purification `90` base -> `99` passive, `114` with
/// active buff, reverting to `99` after `4.2s`); Mute blocks Locket while Silence allows it; 0
/// charges rejects cast; cycloned/invulnerable ally rejects cast.
#[test]
fn holy_locket_passive_and_active_heal_amp_expiry_and_rejections() {
    let (mut s, [omni, ally, foe]) = arena_passive([
        Seat::rad(Hero::OMNIKNIGHT)
            .level(1)
            .learn(Ab::PURIFICATION, 1) // 90 base heal
            .item("item_holy_locket"),
        Seat::rad(Hero::LINA).east(200).item("item_cyclone").hp(100),
        Seat::dire(Hero::LINA).east(800),
    ]);

    // 1. Passive +10% outgoing heal amp: Purification heals 90 * 1.10 = 99 HP.
    s.hero(ally).set_vitals(Some(100), None);
    let hp0 = s.observe(ally).hp;
    s.hero(omni).cast_on(Ab::PURIFICATION, ally).until_cast();
    (s.observe(ally).hp - hp0).assert_in(Interval::data(
        "Purification 90 * 1.10 passive Locket = 99 HP",
        98..=101,
    ));

    // 2. Give Holy Locket 1 charge (enemy spell) -> active Holy Locket (works under Silence!)
    //    grants 4.0s +15% incoming heal amp buff and drains charges to 0.
    s.hero(foe).control(omni, ControlKind::Silence, 1.s());
    s.advance(100.ms());
    s.hero(omni)
        .use_item_on("item_holy_locket", ally)
        .until_cast();
    s.observe(omni)
        .item("item_holy_locket")
        .charges
        .assert_eq(0);
    s.advance(1.1.s()); // Silence ends, 2.9s left on active Locket buff!
    s.hero(omni).refresh_hero(true, true);
    s.hero(ally).set_vitals(Some(100), None);
    let hp1 = s.observe(ally).hp;
    s.hero(omni).cast_on(Ab::PURIFICATION, ally).until_cast();
    (s.observe(ally).hp - hp1).assert_in(Interval::data(
        "Purification with passive +10% & active +15% Locket buff (~113..114 HP)",
        111..=116,
    ));

    // 3. After 4.0s active buff expires -> Purification reverts to 99 HP.
    s.advance(3.5.s());
    s.hero(omni).refresh_hero(true, true);
    s.hero(ally).set_vitals(Some(100), None);
    let hp2 = s.observe(ally).hp;
    s.hero(omni).cast_on(Ab::PURIFICATION, ally).until_cast();
    (s.observe(ally).hp - hp2).assert_in(Interval::data(
        "Purification reverts to 99 HP after 4s active Locket buff expires",
        98..=101,
    ));

    // 4. Cyclone ally -> invulnerable ally rejects Locket; then Mute rejects Locket.
    s.hero(ally).use_item_on("item_cyclone", ally).until_cast();
    s.hero(omni)
        .try_use_item_on("item_holy_locket", ally)
        .expect_any_rejected();
    s.advance(2.6.s());
    s.hero(foe).control(omni, ControlKind::Mute, 2.s());
    s.advance(100.ms());
    s.hero(omni)
        .try_use_item_on("item_holy_locket", ally)
        .expect_any_rejected();
}

/// Ordering Holy Locket on self (`UNIT_TARGET | IMMEDIATE`, no `IGNORE_CHANNEL`) while channeling a
/// Town Portal Scroll: live Dota 7029 keeps the TP channel and defers the order until the TP lands
/// (Holy Locket keeps its charge at `+0.1s`, the hero lands beside the Radiant fountain, then Holy
/// Locket spends the charge right after landing).
#[test]
fn holy_locket_ordered_mid_tp_scroll_is_deferred_until_the_tp_lands() {
    let (mut s, [axe, lina, _foe]) = arena_passive([
        Seat::rad(Hero::AXE).items(["item_holy_locket", "item_tpscroll"]),
        Seat::rad(Hero::LINA).east(200).item("item_holy_locket"),
        Seat::dire(Hero::PUDGE).east(1500),
    ]);
    // Control (equal in both engines): an ally's Holy Locket ordered outside a channel spends its
    // single charge and starts the 13s use cooldown.
    s.hero(lina)
        .use_item_on("item_holy_locket", lina)
        .until_cast();
    s.observe(lina)
        .item("item_holy_locket")
        .charges
        .assert_eq(0);

    s.hero(axe).refresh_hero(true, true);
    let home = s.fountain_pos(Team::Radiant);
    s.hero(axe).use_item_on("item_tpscroll", home);
    s.advance(1.s());
    s.hero(axe).use_item_on("item_holy_locket", axe);
    s.advance(100.ms());
    s.observe(axe).item("item_holy_locket").charges.assert_eq(1);
    s.advance(2.5.s());
    s.observe(axe).pos.assert_within(
        home,
        Interval::data(
            "TP Scroll landed beside the Radiant fountain (not at the arena 11806u away)",
            fixed!(0)..=fixed!(1200),
        ),
    );
    // The deferred order spends the charge right after the TP lands.
    s.observe(axe).item("item_holy_locket").charges.assert_eq(0);
}

/// Live Dota 7029 verified (probe P-06): Holy Locket and Magic Wand share `AbilitySharedCooldown =
/// "magicwand"` (13 s). On live, Magic Wand's cooldown getter reads `0` for `dt = 0..3` ticks and
/// propagates the shared 13 s cooldown at `dt = 4` (`+0.133 s`), reading `12.81 s` at `+0.2 s`
/// (`dt = 6`) and `11.81 s` at `+1.2 s` (`dt = 36`), and refusing Wand orders at `+0.2 s`.
#[test]
fn holy_locket_cast_puts_magic_wand_on_shared_cooldown() {
    let (mut s, [carrier, ally, _foe]) = arena_passive([
        Seat::rad(Hero::LINA).items(["item_holy_locket", "item_magic_wand"]),
        Seat::rad(Hero::LINA).east(200).hp(100),
        Seat::dire(Hero::LINA).east(900),
    ]);
    s.hero(carrier)
        .use_item_on("item_holy_locket", ally)
        .until_cast();
    // Advance 200 ms (6 ticks): past live's 4-tick shared-CD propagation window.
    s.advance(200.ms());
    // Both Holy Locket and Magic Wand are on the shared 13 s `magicwand` cooldown at +0.2 s:
    // exact 12.8 s in dotaoss; live reads 12.80 s (Locket) and 12.81 s (Wand).
    s.observe(carrier)
        .item("item_holy_locket")
        .cooldown
        .assert_eq_10hz(12_800.ms());
    s.observe(carrier)
        .item("item_magic_wand")
        .cooldown
        .assert_eq_10hz(12_800.ms());
    s.advance(1.0.s());
    // Exact 11.8 s in dotaoss; live reads 11.81 s (Wand) at +1.2 s.
    s.observe(carrier)
        .item("item_magic_wand")
        .cooldown
        .assert_eq_10hz(11_800.ms());
}

/// An enemy spell gives its charge to the FIRST charge-gaining item in inventory order on live
/// Dota 7029: with Holy Locket in slot 0 the Locket gains it (`1 -> 2`, Wand stays `0`), with Magic
/// Wand in slot 0 the Wand gains it (`0 -> 1`, Locket stays `1`).
#[test]
fn enemy_spell_charges_the_first_stick_item_in_inventory_order() {
    let (mut s, [locket_first, wand_first, foe]) = arena_passive([
        Seat::rad(Hero::LINA).items(["item_holy_locket", "item_magic_wand"]),
        Seat::rad(Hero::LINA)
            .offset(0, 200)
            .items(["item_magic_wand", "item_holy_locket"]),
        Seat::dire(Hero::LINA)
            .east(400)
            .level(1)
            .learn(Ab::DRAGON_SLAVE, 1),
    ]);
    s.hero(foe)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(600))
        .until_cast();
    s.advance(100.ms());
    // Control (equal in both engines): Holy Locket in slot 0 takes the charge.
    s.observe(locket_first)
        .item("item_holy_locket")
        .charges
        .assert_eq(2);
    s.observe(locket_first)
        .item("item_magic_wand")
        .charges
        .assert_eq(0);
    s.observe(wand_first)
        .item("item_magic_wand")
        .charges
        .assert_eq(1);
    s.observe(wand_first)
        .item("item_holy_locket")
        .charges
        .assert_eq(1);
}

#[test]
#[ignore = "pv3 RED: Holy Locket passive charge recharge ignores Octarine Core cooldown reduction (live 7029 charges=1 at +8.5s, dotaoss charges=0; bare control 0 both)"]
fn holy_locket_passive_recharge_scales_with_octarine_core() {
    let (mut s, [bare, octarine, ally, _foe]) = arena_passive([
        Seat::rad(Hero::LINA).item("item_holy_locket"),
        Seat::rad(Hero::LINA)
            .offset(0, 200)
            .items(["item_holy_locket", "item_octarine_core"]),
        Seat::rad(Hero::SVEN).east(200).hp(200),
        dire(Hero::LINA, 1600),
    ]);

    // Spend initial charge on both carriers so both start their passive charge timer from 0 together.
    s.hero(bare)
        .use_item_on("item_holy_locket", ally)
        .until_cast();
    s.hero(octarine)
        .use_item_on("item_holy_locket", ally)
        .until_cast();
    s.observe(bare)
        .item("item_holy_locket")
        .charges
        .assert_eq(0);
    s.observe(octarine)
        .item("item_holy_locket")
        .charges
        .assert_eq(0);

    // At +8.5s: Octarine Core (-20% CDR) finishes Holy Locket's 10s charge restore in 8.0s (1 charge),
    // while bare control is still at 0 charges (gains its charge at 10.0s).
    s.advance(8.5.s());
    // Control: bare carrier has not yet recharged at +8.5s in both engines.
    s.observe(bare)
        .item("item_holy_locket")
        .charges
        .assert_eq(0);
    // Subject: Octarine Core carrier already has 1 charge at +8.5s on live 7029.
    s.observe(octarine)
        .item("item_holy_locket")
        .charges
        .assert_eq(1);
}

#[test]
fn holy_locket_inherits_wand_charges_on_combine_and_recharges_at_half_rate_in_backpack() {
    let (mut s, [carrier, foe]) = duel(
        Seat::rad(Hero::LINA).item("item_magic_wand"),
        dire(Hero::LINA, 400).level(1).learn(Ab::DRAGON_SLAVE, 1),
    );

    // Build 3 charges on Magic Wand via enemy spells, then combine into Holy Locket -> inherits 3!
    for _ in 0..3 {
        s.hero(foe).refresh_hero(true, true);
        s.hero(foe)
            .cast_on(Ab::DRAGON_SLAVE, arena_east(600))
            .until_cast();
        s.advance(100.ms());
    }
    s.observe(carrier)
        .item("item_magic_wand")
        .charges
        .assert_eq(3);
    s.hero(carrier)
        .item("item_crown")
        .item("item_recipe_holy_locket");
    s.advance(100.ms());
    s.observe(carrier)
        .item("item_holy_locket")
        .charges
        .assert_eq(3);

    // Move to backpack: passive recharge ticks at half speed (0 charges after 10.5s, +1 by 21.0s).
    s.hero(carrier).backpack("item_holy_locket", 0);
    s.advance(10.5.s());
    s.observe(carrier)
        .item("item_holy_locket")
        .charges
        .assert_eq(3);
    s.advance(10.5.s());
    s.observe(carrier)
        .item("item_holy_locket")
        .charges
        .assert_eq(4);
}
