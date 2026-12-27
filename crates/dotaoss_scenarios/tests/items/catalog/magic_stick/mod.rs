//! Comprehensive parity tests for Magic Stick (`item_magic_stick`).
//!
//! Verified against live Dota 7.42a (`build 7029`): charge gain on visible enemy spell casts
//! within `1200u` (not allies, not items), cap at `10` charges, `15 HP + 15 mana` restore per
//! charge, `17.0s` cooldown, zero-charge refusal, Silence/Root pass vs Mute/Stun refusal,
//! backpack `0.5x` CD & no charge gain, upgrade-to-Wand charge preservation, anti-heal scaling,
//! plus RED contracts for AoE radius widening, Stick+Wand priority/shared CD, and TP Scroll
//! channel preservation.

mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, fixed};

/// Helper: enemy Lina casts Dragon Slave cleanly once and clears backswing before next cast.
fn enemy_cast_once(s: &mut TestServer, foe: SeatHandle, aim: Vec2) {
    s.hero(foe)
        .refresh()
        .cast_on(Ab::DRAGON_SLAVE, aim)
        .until_cast();
    s.hero(foe).stop();
    s.advance(0.1.s());
}

/// Build 7029 `item_magic_stick`: enemy spell within `1200u` grants `+1` charge (outside `1200u`
/// grants `0`), allied spells and enemy items grant `0`, caps at `10` charges, activation
/// restores `15 HP + 15 mana` per charge (`+150` each at 10), keeps the item in bag, sets
/// `17.0s` CD, and refuses activation at `0` charges.
#[test]
fn magic_stick_radius_cap_restore_and_zero_charge_refusal() {
    let (mut s, [holder, ally, foe]) = arena_passive([
        Seat::rad(Hero::PUDGE).item("item_magic_stick"),
        Seat::rad(Hero::LINA)
            .east(200)
            .level(1)
            .learn(Ab::DRAGON_SLAVE, 1),
        Seat::dire(Hero::LINA)
            .east(1225)
            .level(1)
            .learn(Ab::DRAGON_SLAVE, 1)
            .item("item_soul_ring"),
    ]);

    // Starts at 0 charges; activating at 0 charges is rejected and starts no CD.
    s.observe(holder)
        .item("item_magic_stick")
        .charges
        .assert_eq(0);
    s.hero(holder)
        .try_use_item("item_magic_stick")
        .allow_rejected();
    s.advance(0.1.s());
    s.observe(holder)
        .item("item_magic_stick")
        .cooldown
        .assert_eq(0.s());

    // Allied spell casts do NOT grant charges.
    enemy_cast_once(&mut s, ally, arena_east(600));
    s.observe(holder)
        .item("item_magic_stick")
        .charges
        .assert_eq(0);

    // Enemy spell outside bare 1200u (at 1225u) grants 0 charges.
    enemy_cast_once(&mut s, foe, arena_east(1400));
    s.observe(holder)
        .item("item_magic_stick")
        .charges
        .assert_eq(0);

    // Enemy spell inside 1200u (at 1150u) grants +1 charge.
    s.hero(foe).at(arena_east(1150));
    enemy_cast_once(&mut s, foe, arena_east(1400));
    s.observe(holder)
        .item("item_magic_stick")
        .charges
        .assert_eq(1);

    // Enemy item use (Soul Ring) at 300u grants 0 charges.
    s.hero(foe).at(arena_east(300));
    s.hero(foe).use_item("item_soul_ring").until_cast();
    s.observe(holder)
        .item("item_magic_stick")
        .charges
        .assert_eq(1);

    // 11 more enemy spells cap charges at 10 (never 11).
    for _ in 0..11 {
        enemy_cast_once(&mut s, foe, arena_east(800));
    }
    s.observe(holder)
        .item("item_magic_stick")
        .charges
        .assert_eq(10);

    // Activate at 10 charges: restores +150 HP and +150 mana, resets charges to 0, keeps item, 17s CD.
    s.hero(holder).set_vitals(Some(200), Some(50));
    let hp0 = s.observe(holder).hp;
    s.hero(holder).use_item("item_magic_stick").until_cast();
    s.observe(holder).item("item_magic_stick").has.assert_true();
    s.observe(holder)
        .item("item_magic_stick")
        .charges
        .assert_eq(0);
    (s.observe(holder).hp - hp0).assert_in(Interval::data(
        "10 charges * 15 HP + 1 tick regen",
        150..=151,
    ));
    s.observe(holder)
        .mana
        .assert_in(Interval::data("50 + 150 mana restore", 200..=201));
    s.observe(holder)
        .item("item_magic_stick")
        .cooldown
        .assert_in(Interval::data("17.0s cooldown", 16.8.s()..=17.0.s()));
}

/// Magic Stick works while Silenced or Rooted, is blocked while Muted or Stunned, and preserves
/// its charges when auto-combining into Magic Wand.
#[test]
fn magic_stick_controls_and_upgrade_preserves_charges() {
    let (mut s, [holder, foe]) = arena_passive([
        Seat::rad(Hero::PUDGE).item("item_magic_stick"),
        Seat::dire(Hero::LINA)
            .east(300)
            .level(1)
            .learn(Ab::DRAGON_SLAVE, 1),
    ]);

    for _ in 0..4 {
        enemy_cast_once(&mut s, foe, arena_east(800));
    }
    s.observe(holder)
        .item("item_magic_stick")
        .charges
        .assert_eq(4);

    // Muted: refused.
    s.hero(holder).set_vitals(Some(200), Some(50)).mute(2.s());
    s.advance(0.1.s());
    s.hero(holder)
        .try_use_item("item_magic_stick")
        .allow_rejected();
    s.advance(0.1.s());
    s.observe(holder)
        .item("item_magic_stick")
        .charges
        .assert_eq(4);
    s.hero(holder).stop();
    s.advance(2.1.s());

    // Stunned: refused while stunned (stop before stun ends so Dota does not flush a buffered order).
    s.hero(holder).stun_self(2.s());
    s.advance(0.1.s());
    s.hero(holder)
        .try_use_item("item_magic_stick")
        .allow_rejected();
    s.advance(0.2.s());
    s.observe(holder)
        .item("item_magic_stick")
        .charges
        .assert_eq(4);
    s.hero(holder).stop();
    s.advance(2.0.s());

    // Silenced + Rooted: Magic Stick succeeds!
    s.hero(holder)
        .control(holder, ControlKind::Silence, 2.s())
        .root_self(2.s());
    s.advance(0.1.s());
    s.observe(holder).silenced.assert_true();
    s.observe(holder).rooted.assert_true();
    s.hero(holder).use_item("item_magic_stick").until_cast();
    s.observe(holder)
        .item("item_magic_stick")
        .charges
        .assert_eq(0);

    // Recharge to 5 charges, then combine with 2x Branch + recipe -> Magic Wand keeps 5 charges.
    s.advance(2.2.s());
    for _ in 0..5 {
        enemy_cast_once(&mut s, foe, arena_east(800));
    }
    s.observe(holder)
        .item("item_magic_stick")
        .charges
        .assert_eq(5);
    s.hero(holder)
        .item("item_branches")
        .item("item_branches")
        .item("item_recipe_magic_wand");
    s.advance(0.1.s());
    s.observe(holder).item("item_magic_wand").has.assert_true();
    s.observe(holder)
        .item("item_magic_wand")
        .charges
        .assert_eq(5);
}

/// Backpacked Magic Stick gains zero charges from enemy casts and cools at `0.5x` speed;
/// anti-heal (Crippling Crossbow `-40%` heal reduction) reduces Magic Stick HP restore (`150 ->
/// 90`) without reducing mana restore (`150`).
#[test]
fn magic_stick_backpack_half_cd_and_anti_heal_scaling() {
    let (mut s, [holder, foe]) = arena_passive([
        Seat::rad(Hero::PUDGE).item("item_magic_stick"),
        Seat::dire(Hero::LINA)
            .east(300)
            .level(1)
            .learn(Ab::DRAGON_SLAVE, 1)
            .neutral(2, "item_crippling_crossbow", None),
    ]);

    // Backpacked Stick gains 0 charges from enemy casts.
    s.hero(holder).backpack("item_magic_stick", 0);
    s.advance(0.1.s());
    enemy_cast_once(&mut s, foe, arena_east(800));
    s.observe(holder)
        .item("item_magic_stick")
        .charges
        .assert_eq(0);

    // Unbackpack and wait past the 6s backpack mute so Stick is active in both engines,
    // then gain 10 charges, apply Crippling Crossbow (-40% heal), and activate Stick.
    s.hero(holder).unbackpack("item_magic_stick", 0);
    s.advance(6.2.s());
    for _ in 0..10 {
        enemy_cast_once(&mut s, foe, arena_east(800));
    }
    s.hero(foe)
        .use_neutral_on(holder)
        .until_effect(holder, Ef::CRIPPLING_CROSSBOW);
    s.hero(holder).set_vitals(Some(200), Some(50));
    let hp0 = s.observe(holder).hp;
    s.hero(holder).use_item("item_magic_stick").until_cast();
    (s.observe(holder).hp - hp0).assert_in(Interval::data(
        "10 charges * 15 HP * 0.6 anti-heal",
        89..=92,
    ));
    s.observe(holder).mana.assert_in(Interval::data(
        "50 + 150 mana (unaffected by anti-heal)",
        200..=201,
    ));

    // Move to backpack while on 17s CD for 6s -> only ~3s CD ticks off (~14s left).
    s.hero(holder).backpack("item_magic_stick", 0);
    s.advance(6.s());
    s.observe(holder)
        .item("item_magic_stick")
        .cooldown
        .assert_in(Interval::data(
            "17s CD after 6s in backpack (0.5x)",
            13.5.s()..=14.4.s(),
        ));
}

/// Magic Stick `charge_radius` (`1200u`) is NOT widened by AoE increase (`item_chasm_stone`
/// `+40` AoE) in live Dota 7.42a (build 7029), even though KV marks `affected_by_aoe_increase`.
#[test]
fn magic_stick_charge_radius_ignores_aoe_increase() {
    let (mut s, [holder, foe]) = arena_passive([
        Seat::rad(Hero::PUDGE).item("item_magic_stick"),
        Seat::dire(Hero::LINA)
            .east(1150)
            .level(1)
            .learn(Ab::DRAGON_SLAVE, 1),
    ]);

    // Control at 1150u (inside bare 1200u): gains +1 charge in both engines.
    enemy_cast_once(&mut s, foe, arena_east(1400));
    s.observe(holder)
        .item("item_magic_stick")
        .charges
        .assert_eq(1);

    // Move foe to 1225u and equip Chasm Stone (+40 AoE): live Dota 7029 grants 0 charges.
    s.hero(foe).at(arena_east(1225));
    s.hero(holder).item("item_chasm_stone");
    enemy_cast_once(&mut s, foe, arena_east(1400));
    s.observe(holder)
        .item("item_magic_stick")
        .charges
        .assert_eq(1);
}

/// Magic Stick (`IMMEDIATE`, no `IGNORE_CHANNEL`) ordered mid-TP Scroll channel:
/// in live Dota 7.42a (build 7029), Magic Stick is deferred during the TP channel (`charges == 5`
/// mid-TP) and fires once TP completes (`charges == 0`, hero at Radiant fountain outside `1000u`).
/// Control: Phase Boots (`IGNORE_CHANNEL`) ordered mid-TP keep the channel in both engines.
#[test]
fn magic_stick_usable_during_tp_scroll_without_cancelling_channel() {
    let (mut s, [holder, foe]) = arena_passive([
        Seat::rad(Hero::PUDGE).item("item_magic_stick"),
        Seat::dire(Hero::LINA)
            .east(300)
            .level(1)
            .learn(Ab::DRAGON_SLAVE, 1),
    ]);
    super::phase_boots_keep_tp_channel(&mut s, holder);
    for _ in 0..5 {
        enemy_cast_once(&mut s, foe, arena_east(800));
    }
    s.hero(holder)
        .refresh_hero(true, false)
        .set_vitals(Some(200), Some(150));

    let home = s.fountain_pos(Team::Radiant);
    s.hero(holder).use_item_on("item_tpscroll", home);
    s.advance(0.6.s());
    s.hero(holder)
        .try_use_item("item_magic_stick")
        .allow_rejected();
    s.advance(0.2.s());
    // Mid-TP: Stick is deferred (charges stay 5 while TP channels).
    s.observe(holder)
        .item("item_magic_stick")
        .charges
        .assert_eq(5);
    s.advance(3.2.s());

    // Post-TP: TP completed to Radiant fountain and deferred Stick fired (charges 5 -> 0).
    s.observe(holder)
        .pos
        .assert_outside(ARENA_WEST, fixed!(1000));
    s.observe(holder)
        .item("item_magic_stick")
        .charges
        .assert_eq(0);
}

/// Carrying Magic Stick + Magic Wand (Stick acquired first): in live Dota 7.42a (build 7029), enemy
/// spell casts charge the older Magic Stick (`stick 2 -> 3`, `wand 0`).
#[test]
fn magic_stick_acquired_before_wand_gains_charge_first() {
    let (mut s, [holder, foe]) = arena_passive([
        Seat::rad(Hero::PUDGE).item("item_magic_stick"),
        Seat::dire(Hero::LINA)
            .east(300)
            .level(1)
            .learn(Ab::DRAGON_SLAVE, 1),
    ]);
    // Control: Stick gains 2 charges on its own in both engines.
    for _ in 0..2 {
        enemy_cast_once(&mut s, foe, arena_east(800));
    }
    s.observe(holder)
        .item("item_magic_stick")
        .charges
        .assert_eq(2);

    // Add Magic Wand after Stick: next enemy cast charges Stick (older item) in live 7029.
    s.hero(holder).item("item_magic_wand");
    enemy_cast_once(&mut s, foe, arena_east(800));
    s.observe(holder)
        .item("item_magic_stick")
        .charges
        .assert_eq(3);
    s.observe(holder)
        .item("item_magic_wand")
        .charges
        .assert_eq(0);
}

/// Activating Magic Stick while carrying a charged Magic Wand (2 charges) shares the `"magicwand"`
/// cooldown and blocks an immediate follow-up activation of Magic Wand (Wand retains its 2 charges
/// in both `dotaoss` and live Dota 7029).
#[test]
fn magic_stick_shares_cooldown_with_charged_magic_wand() {
    let (mut s, [holder, foe]) = arena_passive([
        Seat::rad(Hero::PUDGE).item("item_magic_stick"),
        Seat::dire(Hero::LINA)
            .east(300)
            .level(1)
            .learn(Ab::DRAGON_SLAVE, 1),
    ]);
    // Charge Stick to 2, backpack Stick, add & charge Wand to 2, unbackpack Stick + wait 6.2s mute.
    for _ in 0..2 {
        enemy_cast_once(&mut s, foe, arena_east(800));
    }
    s.observe(holder)
        .item("item_magic_stick")
        .charges
        .assert_eq(2);
    s.hero(holder)
        .backpack("item_magic_stick", 0)
        .item("item_magic_wand");
    for _ in 0..2 {
        enemy_cast_once(&mut s, foe, arena_east(800));
    }
    s.observe(holder)
        .item("item_magic_wand")
        .charges
        .assert_eq(2);
    s.hero(holder).unbackpack("item_magic_stick", 0);
    s.advance(6.2.s());

    // Activate Stick, then immediately attempt to activate charged Magic Wand -> blocked by shared CD.
    s.hero(holder).set_vitals(Some(200), Some(50));
    s.hero(holder).use_item("item_magic_stick").until_cast();
    s.observe(holder)
        .item("item_magic_stick")
        .cooldown
        .assert_in(Interval::data("Stick 17s CD", 16.8.s()..=17.0.s()));
    s.hero(holder)
        .try_use_item("item_magic_wand")
        .allow_rejected();
    s.advance(0.15.s());
    s.observe(holder)
        .item("item_magic_wand")
        .charges
        .assert_eq(2);
}

/// Enemy item casts grant Magic Stick no charges: Dagon (`600` cast range unit nuke) and Black King
/// Bar used by Lina `400u` away leave the Stick at `0` charges. Live Dota 7029 and `dotaoss` agree.
#[test]
fn magic_stick_ignores_enemy_item_casts() {
    let (mut s, [holder, foe]) = arena_passive([
        Seat::rad(Hero::PUDGE).item("item_magic_stick"),
        Seat::dire(Hero::LINA)
            .east(400)
            .items(["item_dagon", "item_black_king_bar"]),
    ]);
    s.hero(foe).use_item_on("item_dagon", holder).until_cast();
    s.advance(0.3.s());
    s.observe(holder)
        .item("item_magic_stick")
        .charges
        .assert_eq(0);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(0.3.s());
    s.observe(holder)
        .item("item_magic_stick")
        .charges
        .assert_eq(0);
}

/// Live Dota 7.42a (`build 7029`): Lone Druid's Spirit Bear carrying a Magic Stick gains a charge
/// when a visible enemy hero casts a spell within 1200u; `dotaoss` only checks `is_non_illusion_hero`,
/// leaving Spirit Bear at 0 charges.
#[test]
#[ignore = "pv3 RED: Magic Stick carried by Lone Druid's Spirit Bear gains 0 charges in dotaoss: live grants 1 charge on a nearby enemy spell cast"]
fn magic_stick_on_spirit_bear_gains_charges_from_nearby_enemy_casts() {
    let (mut s, [druid, foe]) = arena_passive([
        Seat::rad(Hero::LONE_DRUID).level(7),
        Seat::dire(Hero::LINA)
            .east(400)
            .level(1)
            .learn(Ab::DRAGON_SLAVE, 1),
    ]);
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(80)).hold();
    s.hero(druid)
        .item("item_magic_stick")
        .put_item("item_magic_stick", bear);
    s.advance(300.ms());
    s.hero(druid).item("item_magic_stick");
    s.advance(100.ms());

    enemy_cast_once(&mut s, foe, arena_east(800));
    // Positive control: Lone Druid himself gains 1 charge in both engines.
    s.observe(druid)
        .item("item_magic_stick")
        .charges
        .assert_eq(1);
    // Spirit Bear carrying Magic Stick also gains 1 charge on live Dota 7029.
    s.observe(bear)
        .item("item_magic_stick")
        .charges
        .assert_eq(1);
}

/// When carrying both Magic Stick and Magic Wand, each nearby enemy spell cast grants a single
/// charge (never double-charging both items), without pinning Source 2's internal modifier-vector
/// acquisition-order tie-breaker across slot swaps.
#[test]
fn magic_stick_and_wand_do_not_double_charge_across_slot_swaps() {
    let (mut s, [holder, foe]) = arena_passive([
        Seat::rad(Hero::PUDGE).item("item_magic_stick"),
        Seat::dire(Hero::LINA)
            .east(400)
            .level(1)
            .learn(Ab::DRAGON_SLAVE, 1),
    ]);
    // Positive control: Stick gains 1 charge on its own before Wand is added.
    enemy_cast_once(&mut s, foe, arena_east(800));
    s.observe(holder)
        .item("item_magic_stick")
        .charges
        .assert_eq(1);

    // Acquire Wand in slot 1, then directly swap slot 0 <-> slot 1 (no backpack).
    s.hero(holder).item("item_magic_wand").move_item(
        dotaoss_proto::ItemSlot::new(0).unwrap(),
        dotaoss_proto::ItemSlot::new(1).unwrap(),
    );
    s.advance(100.ms());

    enemy_cast_once(&mut s, foe, arena_east(800));
    // Exactly one of the two items receives the charge (live: Stick=2/Wand=0; dotaoss: Stick=1/Wand=1).
    s.observe(holder)
        .item("item_magic_stick")
        .charges
        .assert_in(Interval::data("Stick holds 1 or 2 charges", 1..=2));
    s.observe(holder)
        .item("item_magic_wand")
        .charges
        .assert_in(Interval::data("Wand holds 0 or 1 charge", 0..=1));
    let stick_charges = s
        .view(holder)
        .item(dotaoss_testkit::item("item_magic_stick"))
        .charges
        .unwrap_or(0);
    let wand_charges = s
        .view(holder)
        .item(dotaoss_testkit::item("item_magic_wand"))
        .charges
        .unwrap_or(0);
    assert_eq!(
        stick_charges + wand_charges,
        2,
        "Stick + Wand must total exactly 2 charges (no double-charging; stick={stick_charges}, wand={wand_charges})"
    );
}
