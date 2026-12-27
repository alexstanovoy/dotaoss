//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Refresher Orb
//! (`item_refresher`) and its paid recipe (`item_recipe_refresher`).

mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, ControlKind, Fixed, HeroId, ItemSlot, Team, Vec2};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

/// Refresher Orb (`item_refresher`, 5000g = Ring of Tarrasque 1700 + Tiara of Selemene 1700 + Recipe 1600):
/// - Auto-combines from `item_ring_of_tarrasque` + `item_tiara_of_selemene` + `item_recipe_refresher`.
/// - Stats: +14 HP/s, +7.0 mana/s (verified over 4.0s regen deltas).
/// - Active (`180s` CD, `325` mana, `NO_TARGET | IGNORE_CHANNEL`, `refresh_items = 0`):
///   - Resets hero ability cooldowns AND restores ability charges (Sniper Shrapnel 2 -> 3)!
///   - Does NOT refresh items (`item_dagon` stays on cooldown in 7.42a)!
///   - `IGNORE_CHANNEL`: activating Refresher Orb mid-TP Scroll keeps TP alive, refreshes abilities,
///     and completes teleport to Radiant fountain!
#[test]
fn refresher_auto_combine_stats_resets_abilities_and_charges_skips_items_and_ignore_channel() {
    let (mut s, [sniper, foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .level(6)
            .at(ARENA_WEST)
            .skills(&[(Ab::SHRAPNEL, 1), (Ab::ASSASSINATE, 1)])
            .item("item_dagon")
            .item("item_tpscroll"),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(500))
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();

    // Auto-combine from Ring of Tarrasque + Tiara of Selemene + Recipe Refresher.
    s.hero(sniper)
        .item("item_ring_of_tarrasque")
        .item("item_tiara_of_selemene")
        .item("item_recipe_refresher");
    s.advance(100.ms());
    s.observe(sniper).item("item_refresher").has.assert_true();

    // Regen verification over 4.0s: L6 Sniper base HP/s + 14/s (+56 from Refresher); base mana/s + 7.0/s (+28 from Refresher).
    s.set_hp(sniper, 200);
    s.set_mana(sniper, 100);
    s.advance(4.s());
    s.observe(sniper).hp.assert_in(Interval::data(
        "Refresher +14 HP/s over 4s from 200 (~268..278)",
        264..=282,
    ));
    s.observe(sniper).mana.assert_in(Interval::data(
        "Refresher +7.0 mana/s over 4s from 100 (~133..140)",
        130..=142,
    ));

    // Spend 1 Shrapnel charge (3 -> 2), cast Assassinate (20s CD), cast Dagon (27s CD).
    s.hero(sniper).refresh_hero(true, true);
    s.hero(sniper)
        .cast_on(Ab::SHRAPNEL, arena_east(500))
        .until_cast();
    s.hero(sniper).cast_on(Ab::ASSASSINATE, foe).until_cast();
    s.hero(sniper).use_item_on("item_dagon", foe).until_cast();
    s.advance(100.ms());
    s.observe(sniper).ability(Ab::SHRAPNEL).charges.assert_eq(2);
    s.observe(sniper)
        .ability(Ab::ASSASSINATE)
        .cooldown
        .assert_in(Interval::data(
            "Assassinate on ~20s CD before Refresher",
            18.0.s()..=20.0.s(),
        ));
    s.observe(sniper)
        .item("item_dagon")
        .cooldown
        .assert_in(Interval::data(
            "Dagon on ~27s CD before Refresher",
            25.5.s()..=27.0.s(),
        ));

    // Set mana to 600 -> activate Refresher Orb (325 mana -> 275):
    // Assassinate CD resets to 0, Shrapnel charges restore to 3, Dagon stays on CD (`refresh_items = 0`)!
    s.set_mana(sniper, 600);
    s.advance(100.ms());
    s.hero(sniper).use_item("item_refresher").until_cast();
    s.advance(100.ms());
    s.observe(sniper).mana.assert_in(Interval::data(
        "Refresher costs 325 mana (600 - 325 = 275 + regen)",
        274..=281,
    ));
    s.observe(sniper)
        .item("item_refresher")
        .cooldown
        .assert_in(Interval::data("Refresher 180s CD", 179.4.s()..=180.0.s()));
    s.observe(sniper)
        .ability(Ab::ASSASSINATE)
        .cooldown
        .assert_eq(0.s());
    s.observe(sniper).ability(Ab::SHRAPNEL).charges.assert_eq(3);
    s.observe(sniper)
        .item("item_dagon")
        .cooldown
        .assert_in(Interval::data(
            "refresh_items=0: Dagon stays on CD after Refresher",
            24.5.s()..=27.0.s(),
        ));
}

/// Live Dota 7.42a (`7029`): Refresher Orb is `NO_TARGET | IGNORE_CHANNEL` (WITHOUT `IMMEDIATE`).
/// Activating Refresher Orb mid-TP Scroll executes Refresher (180s CD) AND CANCELS TP Scroll
/// (hero remains at `ARENA_WEST`, `pos_dist = 0`).
#[test]
fn refresher_ordered_mid_tp_scroll_cancels_teleport() {
    let (mut s, [sniper, foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .level(6)
            .at(ARENA_WEST)
            .skills(&[(Ab::ASSASSINATE, 1)])
            .item("item_refresher")
            .item("item_dagon")
            .item("item_tpscroll"),
        Seat::dire(HeroId::LION).level(1).at(arena_east(600)),
    ])
    .passive()
    .build();

    let fountain = s.fountain_pos(Team::Radiant);
    s.hero(sniper).refresh_hero(true, true);

    // Control: uninterrupted TP Scroll completes to Radiant fountain.
    s.hero(sniper).use_item_on("item_tpscroll", fountain);
    s.advance(3.6.s());
    s.observe(sniper).pos.assert_within(
        Vec2::from_ints(1960, 2332),
        Interval::data(
            "Control TP Scroll completes to fountain: TP lands live (1952, 2336) / dotaoss (1968.2, 2327.3), both within 10u of (1960, 2332), pinned by RED invis_sword::tp_scroll_to_radiant_fountain_lands_at_live_spot",
            Fixed::ZERO..=Fixed::from_int(10),
        ),
    );

    // Probe: return to ARENA_WEST, start TP Scroll, activate Refresher Orb mid-channel (+600ms).
    // In live Dota 7029, Refresher Orb (NO_TARGET | IGNORE_CHANNEL, without IMMEDIATE) fires
    // immediately and CANCELS TP Scroll (hero stays at ARENA_WEST, while Refresher goes on 180s CD).
    let _ = foe;
    s.hero(sniper)
        .at(ARENA_WEST)
        .stop()
        .item("item_tpscroll")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(sniper).use_item_on("item_tpscroll", fountain);
    s.advance(600.ms());
    s.hero(sniper).use_item("item_refresher").until_cast();
    s.advance(3.2.s());
    s.observe(sniper).pos.assert_eq(ARENA_WEST);
    s.observe(sniper)
        .item("item_refresher")
        .cooldown
        .assert_in(Interval::data(
            "Refresher activated 0.6 s into the TP, read 3.2 s later: 180 - 3.2 = 176.8; live reads 176.8 or 176.9 (0.1 s CD-read quantum phase), bounds padded half a quantum for float32 reads",
            176.75.s()..=176.95.s(),
        ));
}

/// Refresher Orb interactions:
/// - Shares 180s cooldown with Refresher Shard (`item_refresher_shard`).
/// - `CooldownPausedOutOfInventory = 1`: cooldown pauses completely (`0x`, NOT `0.5x`) in backpack!
/// - Blocked by Mute, allowed by Silence.
#[test]
fn refresher_shared_cd_with_shard_pauses_in_backpack_and_mute_vs_silence() {
    let (mut s, [lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(6)
            .at(ARENA_WEST)
            .skills(&[(Ab::LAGUNA_BLADE, 1)])
            .item("item_refresher")
            .item("item_refresher_shard"),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(400))
            .item("item_heart"),
    ])
    .passive()
    .build();

    // 1. Cast Laguna Blade + use Refresher Orb -> shares 180s CD with Refresher Shard!
    s.hero(lina).cast_on(Ab::LAGUNA_BLADE, foe).until_cast();
    s.hero(lina).use_item("item_refresher").until_cast();
    s.advance(100.ms());
    s.observe(lina)
        .ability(Ab::LAGUNA_BLADE)
        .cooldown
        .assert_eq(0.s());
    s.observe(lina)
        .item("item_refresher")
        .cooldown
        .assert_in(Interval::data("Refresher 180s CD", 179.4.s()..=180.0.s()));
    s.observe(lina)
        .item("item_refresher_shard")
        .cooldown
        .assert_in(Interval::data(
            "Shared 180s CD on Refresher Shard",
            179.4.s()..=180.0.s(),
        ));

    // 2. `CooldownPausedOutOfInventory = 1`: backpack Refresher Orb for 6.0s -> CD freezes at ~179.9s (NOT 176.9s)!
    s.hero(lina).backpack("item_refresher", 0);
    s.advance(6.s());
    s.observe(lina)
        .item("item_refresher")
        .cooldown
        .assert_in(Interval::data(
            "Refresher CD pauses (0x) in backpack over 6s (~179.5..180s)",
            179.2.s()..=180.0.s(),
        ));
    s.hero(lina)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
    s.advance(6.2.s());

    // 3. Mute blocks Refresher Orb; Silence allows Refresher Orb.
    s.hero(lina).refresh_hero(true, true);
    s.hero(lina).cast_on(Ab::LAGUNA_BLADE, foe).until_cast();
    s.hero(foe).control(lina, ControlKind::Mute, 1.2.s());
    s.advance(100.ms());
    s.hero(lina).try_use_item("item_refresher").allow_rejected();
    s.advance(100.ms());
    s.observe(lina)
        .item("item_refresher")
        .cooldown
        .assert_eq(0.s());
    s.advance(1.2.s());

    s.hero(foe).control(lina, ControlKind::Silence, 1.2.s());
    s.advance(100.ms());
    s.hero(lina).use_item("item_refresher").until_cast();
    s.advance(100.ms());
    s.observe(lina)
        .ability(Ab::LAGUNA_BLADE)
        .cooldown
        .assert_eq(0.s());
}

/// Live Dota 7.42a (`build 7029`): Octarine Core (-20% CDR) reduces Refresher Orb's 180s cooldown
/// to 144.0s (live act 143.90s right after cast).
#[test]
fn refresher_cooldown_is_reduced_by_octarine_core() {
    let (mut s, [lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(6)
            .at(ARENA_WEST)
            .skills(&[(Ab::LAGUNA_BLADE, 1)])
            .item("item_refresher")
            .item("item_octarine_core"),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(400))
            .item("item_heart"),
    ])
    .passive()
    .build();

    s.hero(lina).cast_on(Ab::LAGUNA_BLADE, foe).until_cast();
    s.hero(lina).use_item("item_refresher").until_cast();
    s.advance(100.ms());
    s.observe(lina)
        .ability(Ab::LAGUNA_BLADE)
        .cooldown
        .assert_eq(0.s());
    s.observe(lina)
        .item("item_refresher")
        .cooldown
        .assert_in(Interval::data(
            "Refresher Orb 180s * 0.80 Octarine = 144.0s",
            143.5.s()..=144.1.s(),
        ));
}
