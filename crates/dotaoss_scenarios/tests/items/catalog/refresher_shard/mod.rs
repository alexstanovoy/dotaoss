//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Refresher Shard
//! (`item_refresher_shard`).

mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, ControlKind, Fixed, HeroId, Team, Vec2};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

/// Refresher Shard (`item_refresher_shard`, 1000g unpurchasable, `ITEM_FULLY_SHAREABLE`, 1 charge,
/// 180s shared CD with Refresher Orb, 200 mana, `refresh_items = 0`):
/// - Consumes 1 charge (item deleted), costs 200 mana, resets ability cooldowns, skips item cooldowns (`item_dagon`),
///   and puts carried `item_refresher` on shared 180s CD!
/// - Fully shareable: handing Refresher Shard to an ally lets the ally use it!
/// - Blocked by Mute, allowed by Silence.
#[test]
fn refresher_shard_consumes_charge_resets_abilities_skips_items_shared_cd_shareable_and_mute() {
    let (mut s, [lina, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(6)
            .at(ARENA_WEST)
            .skills(&[(Ab::LAGUNA_BLADE, 1)])
            .item("item_refresher_shard")
            .item("item_refresher")
            .item("item_dagon"),
        Seat::rad(HeroId::LINA)
            .level(6)
            .at(arena_east(120))
            .skills(&[(Ab::LAGUNA_BLADE, 1)]),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(400))
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();

    // 1. Cast Laguna Blade + Dagon -> set mana to 500 -> use Refresher Shard:
    //    costs 200 mana (500 -> 300), consumes shard, resets Laguna Blade CD to 0, leaves Dagon on CD,
    //    and puts Refresher Orb on shared 180s CD!
    s.hero(lina).refresh_hero(true, true);
    s.advance(100.ms());
    s.observe(lina)
        .item("item_refresher_shard")
        .charges
        .assert_eq(1);
    s.observe(lina)
        .item("item_refresher_shard")
        .cooldown
        .assert_eq(0.s());
    s.hero(lina).cast_on(Ab::LAGUNA_BLADE, foe).until_cast();
    s.hero(lina).use_item_on("item_dagon", foe).until_cast();
    s.set_mana(lina, 500);
    s.advance(100.ms());
    s.hero(lina).use_item("item_refresher_shard");
    s.advance(200.ms());
    s.observe(lina)
        .item("item_refresher_shard")
        .has
        .assert_false();
    s.observe(lina).mana.assert_in(Interval::data(
        "Refresher Shard costs 200 mana (500 - 200 = 300 + regen)",
        299..=305,
    ));
    s.observe(lina)
        .ability(Ab::LAGUNA_BLADE)
        .cooldown
        .assert_eq(0.s());
    s.observe(lina)
        .item("item_dagon")
        .cooldown
        .assert_in(Interval::data(
            "refresh_items=0: Dagon stays on CD after Refresher Shard",
            25.0.s()..=27.0.s(),
        ));
    s.observe(lina)
        .item("item_refresher")
        .cooldown
        .assert_in(Interval::data(
            "Shared 180s CD on Refresher Orb",
            179.4.s()..=180.0.s(),
        ));

    // 2. `ITEM_FULLY_SHAREABLE`: hand a fresh Refresher Shard to ally -> ally uses it to reset Laguna Blade!
    s.hero(lina).item("item_refresher_shard");
    s.advance(100.ms());
    s.hero(lina).refresh_hero(true, true);
    s.hero(lina).put_item("item_refresher_shard", ally);
    s.advance(300.ms());
    s.hero(ally).refresh_hero(true, true);
    s.observe(ally)
        .item("item_refresher_shard")
        .has
        .assert_true();
    s.hero(ally).cast_on(Ab::LAGUNA_BLADE, foe).until_cast();
    s.advance(100.ms());
    s.hero(ally).use_item("item_refresher_shard");
    s.advance(200.ms());
    s.observe(ally)
        .item("item_refresher_shard")
        .has
        .assert_false();
    s.observe(ally)
        .ability(Ab::LAGUNA_BLADE)
        .cooldown
        .assert_eq(0.s());

    // 3. Mute blocks Refresher Shard; Silence allows Refresher Shard.
    s.hero(lina).item("item_refresher_shard");
    s.advance(100.ms());
    s.hero(lina).refresh_hero(true, true);
    s.hero(lina).cast_on(Ab::LAGUNA_BLADE, foe).until_cast();
    s.hero(foe).control(lina, ControlKind::Mute, 1.2.s());
    s.advance(100.ms());
    s.hero(lina)
        .try_use_item("item_refresher_shard")
        .allow_rejected();
    s.advance(100.ms());
    s.observe(lina)
        .item("item_refresher_shard")
        .has
        .assert_true();
    s.advance(1.2.s());

    s.hero(foe).control(lina, ControlKind::Silence, 1.2.s());
    s.advance(100.ms());
    s.hero(lina).use_item("item_refresher_shard");
    s.advance(200.ms());
    s.observe(lina)
        .item("item_refresher_shard")
        .has
        .assert_false();
    s.observe(lina)
        .ability(Ab::LAGUNA_BLADE)
        .cooldown
        .assert_eq(0.s());
}

/// Live Dota 7.42a (`7029`): Refresher Shard is `IMMEDIATE | NO_TARGET` (without `IGNORE_CHANNEL`).
/// Ordered mid-TP Scroll, live DEFERS it: the channel keeps running (the Shard is still held 100 ms
/// after the order), the hero lands beside the fountain at `(1952, 2336)` (`pos_dist = 8.944u` from
/// `(1960, 2332)`) and the Shard is consumed as the channel ends.
#[test]
fn refresher_shard_ordered_mid_tp_scroll_does_not_cancel_teleport() {
    let (mut s, [lina, _]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(6)
            .at(ARENA_WEST)
            .item("item_refresher_shard")
            .item("item_tpscroll"),
        Seat::dire(HeroId::LION).level(1).at(arena_east(600)),
    ])
    .passive()
    .build();

    let fountain = s.fountain_pos(Team::Radiant);
    s.hero(lina).refresh_hero(true, true);

    // Positive control (equal in both engines): ordered out of channel, the Shard is consumed.
    s.hero(lina)
        .try_use_item("item_refresher_shard")
        .allow_rejected();
    s.advance(100.ms());
    s.observe(lina)
        .item("item_refresher_shard")
        .has
        .assert_false();
    s.hero(lina)
        .item("item_refresher_shard")
        .refresh_hero(true, true);
    s.advance(100.ms());

    // Control: uninterrupted TP Scroll completes to Radiant fountain.
    s.hero(lina).use_item_on("item_tpscroll", fountain);
    s.advance(3.6.s());
    s.observe(lina).pos.assert_within(
        Vec2::from_ints(1960, 2332),
        Interval::data(
            "Control TP Scroll completes to fountain: TP lands live (1952, 2336) / dotaoss (1968.2, 2327.3), both within 10u of (1960, 2332), pinned by RED invis_sword::tp_scroll_to_radiant_fountain_lands_at_live_spot",
            Fixed::ZERO..=Fixed::from_int(10),
        ),
    );

    // Bug probe: return to ARENA_WEST, start TP Scroll, order Refresher Shard mid-channel (+600ms).
    s.hero(lina)
        .at(ARENA_WEST)
        .stop()
        .item("item_tpscroll")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(lina).use_item_on("item_tpscroll", fountain);
    s.advance(600.ms());
    s.hero(lina)
        .try_use_item("item_refresher_shard")
        .allow_rejected();
    s.advance(3.2.s());
    s.observe(lina).pos.assert_within(
        Vec2::from_ints(1960, 2332),
        Interval::data(
            "TP Scroll completes when Refresher Shard ordered mid-channel: TP lands live (1952, 2336) / dotaoss (1968.2, 2327.3), both within 10u of (1960, 2332), pinned by RED invis_sword::tp_scroll_to_radiant_fountain_lands_at_live_spot",
            Fixed::ZERO..=Fixed::from_int(10),
        ),
    );
    // The order still went off in both engines (live at the end of the channel): the last charge is gone.
    s.observe(lina)
        .item("item_refresher_shard")
        .has
        .assert_false();
}

#[test]
fn refresher_shard_restores_ability_charges_respects_octarine_and_rejects_low_mana() {
    // Live Dota 7029: Refresher Shard requires 200 mana (rejected below 200 mana), restores
    // ability charges (Sniper Shrapnel 1 -> 3), and puts Refresher Orb on shared cooldown.
    let (mut s, [sniper, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .level(7)
            .learn(Ab::SHRAPNEL, 4)
            .item("item_refresher_shard")
            .item("item_refresher")
            .item("item_octarine_core"),
        Seat::dire(HeroId::LION).east(1200),
    ])
    .passive()
    .build();
    s.hero(sniper).refresh_hero(true, true);
    s.advance(100.ms());

    // 1. Spend 2 Shrapnel charges (3 -> 1), then use Refresher Shard -> restores Shrapnel charges!
    s.hero(sniper)
        .cast_on(Ab::SHRAPNEL, arena_east(400))
        .until_cast();
    s.advance(200.ms());
    s.hero(sniper)
        .cast_on(Ab::SHRAPNEL, arena_east(600))
        .until_cast();
    s.advance(200.ms());
    s.set_mana(sniper, 500);
    s.hero(sniper).use_item("item_refresher_shard");
    s.advance(200.ms());
    s.observe(sniper)
        .item("item_refresher_shard")
        .has
        .assert_false();
    s.observe(sniper)
        .item("item_refresher")
        .cooldown
        .assert_in(Interval::data(
            "Shared Refresher CD with Octarine Core (180 * 0.80 = 144 s minus 0.2 s)",
            143.2.s()..=144.1.s(),
        ));
    // Verify Sniper can cast 2 more Shrapnels back-to-back after refresh!
    s.hero(sniper)
        .cast_on(Ab::SHRAPNEL, arena_east(400))
        .until_cast();
    s.advance(200.ms());
    s.hero(sniper)
        .cast_on(Ab::SHRAPNEL, arena_east(600))
        .until_cast();

    // 2. Below 200 mana -> Refresher Shard is rejected and not consumed (keep reject last!).
    s.hero(sniper)
        .item("item_refresher_shard")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.set_mana(sniper, 100);
    s.hero(sniper)
        .try_use_item("item_refresher_shard")
        .expect_any_rejected();
}
