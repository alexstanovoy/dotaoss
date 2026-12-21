//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Solar Crest
//! (`item_solar_crest`) and its paid recipe (`item_recipe_solar_crest`).

mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, DamageKind, EffectId as Ef, Fixed, HeroId, ItemSlot, Team, Vec2};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

/// Solar Crest (`item_solar_crest`, 2575g = Pavise 1250 + Chainmail 500 + Wind Lace 225 + Recipe 600):
/// +7 armor, +200 HP, +200 mana, +25 flat MS (`self_movement_speed`, stacks with Wind Lace!).
/// Active Shine (16s CD, 100 mana, 1000u range, `shared_cd = pavise`, 7.0s, basic dispellable):
/// - On ALLY (100% efficacy): +5 armor, +60 AS, +15% MS (`modifier_item_solar_crest_armor_addition`),
///   +350 Physical barrier (`modifier_item_pavise_shield`).
/// - On SELF (`self_efficacy = 50%`): +2.5 armor, +30 AS, +7.5% MS, and physical barrier (verify!).
#[test]
fn solar_crest_auto_combine_stats_ally_full_buff_self_halving_and_barrier() {
    let (mut s, [lion, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST),
        Seat::rad(HeroId::LION)
            .level(1)
            .at(arena_offset(0, 300))
            .item("item_heart"),
        Seat::dire(HeroId::AXE).level(1).at(arena_east(400)),
    ])
    .passive()
    .build();

    // Auto-combine from Pavise + Chainmail + Wind Lace + Recipe Solar Crest -> Solar Crest.
    // L1 Lion: HP 560 -> 760, Mana 303 -> 503, Armor 3.0 -> 10.0, MS 290 -> 315.
    s.hero(lion)
        .item("item_pavise")
        .item("item_chainmail")
        .item("item_wind_lace")
        .item("item_recipe_solar_crest");
    s.advance(100.ms());
    s.observe(lion).item("item_solar_crest").has.assert_true();
    s.observe(lion)
        .item("item_recipe_solar_crest")
        .has
        .assert_false();
    s.observe(lion).max_hp.assert_eq(760);
    s.observe(lion).max_mana.assert_eq(503);
    s.observe(lion).armor.assert_eq(Fixed::from_int(10));
    s.observe(lion).move_speed.assert_eq(Fixed::from_int(315));

    // Passive +25 MS stacks with Wind Lace (+15 -> 330)!
    s.hero(lion).item("item_wind_lace");
    s.advance(100.ms());
    s.observe(lion).move_speed.assert_eq(Fixed::from_int(330));
    s.hero(lion)
        .drop_item("item_wind_lace", arena_offset(40, 0));
    s.advance(400.ms());
    s.observe(lion).move_speed.assert_eq(Fixed::from_int(315));

    // 1. Cast Shine on ALLY Lion (base armor 3.0, MS 290):
    // Full efficacy: armor 3.0 + 5.0 = 8.0, MS 290 * 1.15 = 333.5, 350 Physical barrier!
    s.hero(lion)
        .use_item_on("item_solar_crest", ally)
        .until_cast();
    s.advance(100.ms());
    s.observe(ally)
        .has_effect(Ef::SOLAR_CREST_ARMOR_ADDITION)
        .assert_true();
    s.observe(ally).has_effect(Ef::PAVISE_SHIELD).assert_true();
    s.observe(ally).armor.assert_eq(Fixed::from_int(8));
    s.observe(ally)
        .move_speed
        .assert_eq(Fixed::from_ratio(290 * 115, 100));
    s.observe(lion)
        .item("item_solar_crest")
        .cooldown
        .assert_in(Interval::data(
            "Solar Crest 16.0s CD on cast",
            15.6.s()..=16.0.s(),
        ));

    // Physical barrier absorbs 350 post-armor Physical dmg (does NOT absorb Magical dmg!).
    // 8.0 armor -> phys mult 1 - 0.48/1.48 = 0.67568.
    // Hit for 600 Physical -> 600 * 0.67568 = 405.4 post-armor -> 350 absorbed -> ~55 HP lost!
    let hp_a0 = s.observe(ally).hp;
    s.hero(foe).hit(ally, 600, DamageKind::Physical);
    s.advance(100.ms());
    (hp_a0 - s.observe(ally).hp).assert_in(Interval::data(
        "Ally 350 Physical barrier soaks 350 of 405.4 post-armor dmg (~55 lost)",
        50..=60,
    ));
    s.observe(ally).has_effect(Ef::PAVISE_SHIELD).assert_false();

    // Basic dispel removes Solar Crest buff; wait 7s expiry check on self-cast below.
    s.dispel(ally, false, true);
    s.advance(100.ms());
    s.observe(ally)
        .has_effect(Ef::SOLAR_CREST_ARMOR_ADDITION)
        .assert_false();

    // 2. Self-cast Shine (`self_efficacy = 50%`):
    // Armor 10.0 + 2.5 = 12.5, MS 315 * 1.075 = 338.625, AND 350 physical barrier!
    // (12.5 armor -> phys mult 1 - 0.75/1.75 = 0.57143; 700 Physical = 400.0 post-armor ->
    // 350 absorbed -> ~50 lost; if barrier were 175 -> ~225 lost!)
    s.hero(lion).refresh_hero(true, true);
    s.hero(lion)
        .use_item_on("item_solar_crest", lion)
        .until_cast();
    s.advance(100.ms());
    s.observe(lion)
        .has_effect(Ef::SOLAR_CREST_ARMOR_ADDITION)
        .assert_true();
    s.observe(lion).has_effect(Ef::PAVISE_SHIELD).assert_true();
    s.observe(lion).armor.assert_eq(Fixed::from_ratio(25, 2)); // 12.5
    s.observe(lion).move_speed.assert_in(Interval::data(
        "Self-cast Solar Crest MS = 315 * 1.075 = 338.625",
        Fixed::from_ratio(3385, 10)..=Fixed::from_ratio(3388, 10),
    ));
    let hp_l0 = s.observe(lion).hp;
    s.hero(foe).hit(lion, 700, DamageKind::Physical);
    s.advance(100.ms());
    (hp_l0 - s.observe(lion).hp).assert_in(Interval::data(
        "Self-cast Solar Crest barrier (400 post-armor - 350 barrier = ~50 lost)",
        46..=54,
    ));

    // Duration timeline: still active at +3.5s, expired past 7.0s.
    s.advance(3.5.s());
    s.observe(lion)
        .has_effect(Ef::SOLAR_CREST_ARMOR_ADDITION)
        .assert_true();
    s.advance(3.7.s());
    s.observe(lion)
        .has_effect(Ef::SOLAR_CREST_ARMOR_ADDITION)
        .assert_false();
}

/// Solar Crest interactions:
/// - Shared `pavise` 16s CD with Pavise.
/// - Backpack 0.5x CD tick rate.
/// - Cannot cast on enemies; Mute blocks active, Silence allows active.
#[test]
fn solar_crest_shared_cd_backpack_mute_silence_and_enemy_refuse() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_solar_crest")
            .item("item_pavise"),
        Seat::dire(HeroId::AXE).level(1).at(arena_east(400)),
    ])
    .passive()
    .build();

    // 1. Cannot target enemies!
    s.hero(lion)
        .try_use_item_on("item_solar_crest", foe)
        .allow_rejected();
    s.advance(100.ms());
    s.observe(lion)
        .item("item_solar_crest")
        .cooldown
        .assert_eq(0.s());

    // 2. Shared `pavise` CD: using Solar Crest puts Pavise on 16.0s CD too!
    // Read at +200ms (6 ticks): past live's 4-tick shared-CD propagation and on its 0.1s grid.
    s.hero(lion)
        .use_item_on("item_solar_crest", lion)
        .until_cast();
    s.advance(200.ms());
    s.observe(lion)
        .item("item_pavise")
        .cooldown
        .assert_eq_10hz(15_800.ms());

    // 3. Backpack 0.5x CD tick rate (~15.8s -> 4.0s in backpack -> ~13.8s left).
    s.hero(lion)
        .move_item(ItemSlot::of::<0>(), ItemSlot::of::<6>());
    s.advance(4.s());
    s.observe(lion)
        .item("item_solar_crest")
        .cooldown
        .assert_in(Interval::data(
            "Solar Crest backpack 0.5x CD (~13.8s)",
            13.3.s()..=14.3.s(),
        ));
    s.hero(lion)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
    s.advance(6.2.s());

    // 4. Mute blocks Solar Crest; Silence allows Solar Crest.
    s.hero(lion).refresh_hero(true, true);
    s.hero(foe).control(lion, ControlKind::Mute, 1.2.s());
    s.advance(100.ms());
    s.hero(lion)
        .try_use_item_on("item_solar_crest", lion)
        .allow_rejected();
    s.advance(100.ms());
    s.observe(lion)
        .has_effect(Ef::SOLAR_CREST_ARMOR_ADDITION)
        .assert_false();
    s.advance(1.2.s());

    s.hero(foe).control(lion, ControlKind::Silence, 1.2.s());
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_solar_crest", lion)
        .until_cast();
    s.observe(lion)
        .has_effect(Ef::SOLAR_CREST_ARMOR_ADDITION)
        .assert_true();
}

/// Live Dota 7.42a (`7029`): Solar Crest is `UNIT_TARGET | IMMEDIATE` (without `IGNORE_CHANNEL`).
/// Ordered on self mid-TP Scroll, live DEFERS it: the channel keeps running (Solar Crest CD still
/// `0` 100 ms after the order), the hero lands beside the fountain at `(1952, 2336)`
/// (`pos_dist = 8.944u` from `(1960, 2332)`) and the self-buff goes off as the channel ends (CD
/// `15.4s` 3.8 s after the TP began). `dotaoss` breaks the channel and casts at once (CD `15.9s`
/// mid-channel), stranding the hero at `ARENA_WEST` (`distance = 11599u` from `(1960, 2332)`).
#[test]
#[ignore = "pv3 RED: Solar Crest ordered mid-TP Scroll cancels TP in dotaoss (live defers the cast and completes TP pos_dist=8.944 from (1960, 2332); dotaoss stays at ARENA_WEST, got Vec2 { x: 13248.00000, y: 5000.00000 } (distance 11599))"]
fn solar_crest_ordered_mid_tp_scroll_does_not_cancel_teleport() {
    let (mut s, [lion, _]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_solar_crest")
            .item("item_tpscroll"),
        Seat::dire(HeroId::AXE).level(1).at(arena_east(600)),
    ])
    .passive()
    .build();

    let fountain = s.fountain_pos(Team::Radiant);
    s.hero(lion).refresh_hero(true, true);

    // Positive control (equal in both engines): ordered out of channel, the 7 s self-buff goes off.
    s.hero(lion)
        .try_use_item_on("item_solar_crest", lion)
        .allow_rejected();
    s.advance(100.ms());
    s.observe(lion)
        .has_effect(Ef::SOLAR_CREST_ARMOR_ADDITION)
        .assert_true();
    s.advance(7.1.s());
    s.observe(lion)
        .has_effect(Ef::SOLAR_CREST_ARMOR_ADDITION)
        .assert_false();
    s.hero(lion).refresh_hero(true, true);

    // Control (passes identically in both engines): uninterrupted TP Scroll completes to Radiant fountain.
    s.hero(lion).use_item_on("item_tpscroll", fountain);
    s.advance(3.6.s());
    s.observe(lion).pos.assert_within(
        Vec2::from_ints(1960, 2332),
        Interval::data(
            "Control TP Scroll completes to fountain: TP lands live (1952, 2336) / dotaoss (1968.2, 2327.3), both within 10u of (1960, 2332), pinned by RED invis_sword::tp_scroll_to_radiant_fountain_lands_at_live_spot",
            Fixed::ZERO..=Fixed::from_int(10),
        ),
    );

    // Bug probe: teleport back to ARENA_WEST, grant fresh TP Scroll + refresh CDs, start TP to fountain,
    // and order Solar Crest on self mid-channel (+600ms). Live Dota 7029 completes TP to fountain!
    s.hero(lion)
        .at(ARENA_WEST)
        .stop()
        .item("item_tpscroll")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(lion).use_item_on("item_tpscroll", fountain);
    s.advance(600.ms());
    s.hero(lion)
        .try_use_item_on("item_solar_crest", lion)
        .allow_rejected();
    s.advance(3.2.s());
    s.observe(lion).pos.assert_within(
        Vec2::from_ints(1960, 2332),
        Interval::data(
            "TP Scroll completes when Solar Crest ordered mid-channel: TP lands live (1952, 2336) / dotaoss (1968.2, 2327.3), both within 10u of (1960, 2332), pinned by RED invis_sword::tp_scroll_to_radiant_fountain_lands_at_live_spot",
            Fixed::ZERO..=Fixed::from_int(10),
        ),
    );
    // The order still went off in both engines: live at the end of the channel, dotaoss at once.
    s.observe(lion)
        .has_effect(Ef::SOLAR_CREST_ARMOR_ADDITION)
        .assert_true();
}
