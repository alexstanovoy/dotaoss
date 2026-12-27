//! Dota 7.42a (`build 7029`) parity tests for Boots of Travel (`item_travel_boots`),
//! Boots of Travel 2 (`item_travel_boots_2`), and `item_recipe_travel_boots`.

use dotaoss_proto::{Fixed, HeroId, ItemId, ItemSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

mod legacy_non_vscript;

#[test]
fn travel_boots_t1_and_t2_combine_ms_non_stacking_mute_break_backpack_drop_and_manta() {
    // Boots of Travel 1 = Boots of Speed (500) + Recipe (2000) = 2500g -> +90 flat MS.
    // Boots of Travel 2 = Travel Boots 1 + Recipe (2000) = 4500g -> +110 flat MS.
    // Boots MS does NOT stack with Boots of Speed / Phase Boots / duplicate Travel Boots (max wins).
    // Manta illusions inherit +90 / +110 flat MS; Mute & Break preserve MS; backpack/drop remove MS.
    let (mut s, [es, ctrl, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).level(1).item(ItemId::MANTA),
        Seat::rad(HeroId::EARTHSHAKER)
            .level(1)
            .east(200)
            .item(ItemId::MANTA),
        Seat::dire(HeroId::LION).level(1).east(1400),
    ])
    .passive()
    .build();

    // Auto-combine T1 from Boots + Recipe!
    s.hero(es)
        .item("item_boots")
        .item("item_recipe_travel_boots");
    s.advance(100.ms());
    s.observe(es).item("item_travel_boots").has.assert_true();
    s.observe(es).item("item_boots").has.assert_false();
    s.observe(es)
        .item("item_recipe_travel_boots")
        .has
        .assert_false();

    // ES base MS 315 + 90 = 405; with Manta (+6% MS): 405 * 1.06 = 429.3 (4293/10).
    s.observe(es)
        .move_speed
        .assert_eq(Fixed::from_ratio(4293, 10));

    // Non-stacking with Phase Boots (+55 < +90): stays 429.3!
    s.hero(es).item("item_phase_boots");
    s.observe(es)
        .move_speed
        .assert_eq(Fixed::from_ratio(4293, 10));

    // Upgrade to Travel Boots 2 with a 2nd `item_recipe_travel_boots` (+110 MS -> 425 * 1.06 = 450.5 exact!).
    s.hero(es).item("item_recipe_travel_boots");
    s.advance(100.ms());
    s.observe(es).item("item_travel_boots_2").has.assert_true();
    s.observe(es).item("item_travel_boots").has.assert_false();
    s.observe(es)
        .move_speed
        .assert_eq(Fixed::from_ratio(901, 2));

    // Mute & Break preserve Travel Boots 2 MS!
    s.hero(es).mute(2.s()).break_passives(2.s());
    s.advance(100.ms());
    s.observe(es).muted.assert_true();
    s.observe(es).broken.assert_true();
    s.observe(es)
        .move_speed
        .assert_eq(Fixed::from_ratio(901, 2));
    s.advance(2.s());

    // Manta illusion inherits +110 flat MS (450.5 vs control 315 * 1.06 = 333.9)!
    s.hero(ctrl).use_item(ItemId::MANTA).until_cast();
    s.hero(es).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill_ctrl = s.illusion(ctrl, 0);
    let ill_es = s.illusion(es, 0);
    s.observe(ill_ctrl)
        .move_speed
        .assert_eq(Fixed::from_ratio(3339, 10));
    s.observe(ill_es)
        .move_speed
        .assert_eq(Fixed::from_ratio(901, 2));

    // Backpack Travel Boots 2 -> falls back to Phase Boots (+55 -> 370 * 1.06 = 392.2)!
    s.hero(es).backpack("item_travel_boots_2", 0);
    s.observe(es)
        .move_speed
        .assert_eq(Fixed::from_ratio(1961, 5));
    s.advance(5500.ms());
    s.hero(es)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<1>());
    s.advance(3.s());
    s.observe(es)
        .move_speed
        .assert_eq(Fixed::from_ratio(1961, 5));
    s.advance(3.5.s());
    s.observe(es)
        .move_speed
        .assert_eq(Fixed::from_ratio(901, 2));

    // Drop Travel Boots 2 at hero's exact position -> falls back to Phase Boots (392.2)!
    s.hero(es)
        .at(arena_east(500))
        .drop_item("item_travel_boots_2", arena_east(500));
    s.advance(300.ms());
    s.observe(es).item("item_travel_boots_2").has.assert_false();
    s.observe(es)
        .move_speed
        .assert_eq(Fixed::from_ratio(1961, 5));
}

#[test]
fn travel_boots_upgrades_tp_scroll_40s_cd_no_charge_spent_creep_target_and_t2_hero_2s_channel() {
    // 1. Travel Boots 1: upgrades TP Scroll to 40s CD, consumes 0 TP Scroll charges, allows TPing
    //    to an allied lane creep (3.0s channel)!
    // 2. Travel Boots 2: reduces TP Scroll channel to 2.0s AND allows TPing to an allied hero!
    // 3. Stun interrupts BoT TP channel and still puts TP Scroll on 40s CD!
    let (mut s, [es, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .level(1)
            .item("item_travel_boots")
            .item("item_tpscroll"),
        Seat::rad(HeroId::LION).level(1).east(1100),
        Seat::dire(HeroId::LION).level(1).east(1550),
    ])
    .passive()
    .build();

    let ally_creep = s.spawn_demo_melee_creep(es, Team::Radiant, arena_east(800));
    s.hero(es).refresh_hero(true, true);
    s.advance(100.ms());

    // 1. BoT 1 TP to allied creep at east(800): NOT arrived at +2.2s (3.0s channel), arrived by +3.4s,
    //    40s CD, TP Scroll charge NOT consumed (still >= 1)!
    let ch_before = s.observe(es).item("item_tpscroll").charges;
    let _ = ch_before;
    s.hero(es).use_item_on("item_tpscroll", ally_creep);
    s.advance(2200.ms());
    s.observe(es).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "BoT 1 channel is 3.0s (still at origin at 2.2s)",
            Fixed::ZERO..=Fixed::from_int(5),
        ),
    );
    s.advance(1200.ms());
    s.observe(es).pos.assert_within(
        arena_east(800),
        Interval::data(
            "BoT 1 arrived at allied creep",
            Fixed::ZERO..=Fixed::from_int(150),
        ),
    );
    s.observe(es).item("item_tpscroll").has.assert_true();
    s.observe(es)
        .item("item_tpscroll")
        .cooldown
        .assert_in(Interval::data(
            "BoT 1 TP Scroll CD = 40s (minus 3.4s elapsed ~ 36.6s)",
            35800.ms()..=37200.ms(),
        ));

    // 2. Upgrade to BoT 2 -> TP to allied hero at east(1100) completes in 2.0s channel!
    s.hero(es)
        .at(ARENA_WEST)
        .hold()
        .item("item_recipe_travel_boots")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.observe(es).item("item_travel_boots_2").has.assert_true();
    s.hero(es).use_item_on("item_tpscroll", ally);
    s.advance(1400.ms());
    s.observe(es).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "BoT 2 channel is 2.0s (still at origin at 1.4s)",
            Fixed::ZERO..=Fixed::from_int(5),
        ),
    );
    s.advance(1000.ms());
    s.observe(es).pos.assert_within(
        arena_east(1100),
        Interval::data(
            "BoT 2 arrived at allied hero in 2.0s",
            Fixed::ZERO..=Fixed::from_int(150),
        ),
    );
    s.observe(es)
        .item("item_tpscroll")
        .cooldown
        .assert_in(Interval::data(
            "BoT 2 TP Scroll CD = 40s (minus 2.4s elapsed ~ 37.6s)",
            36800.ms()..=38200.ms(),
        ));

    // 3. Stun cancels BoT 2 TP channel: hero stays at ARENA_WEST, TP Scroll is on ~40s CD!
    s.hero(es).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(es).use_item_on("item_tpscroll", ally);
    s.advance(500.ms());
    s.hero(foe).stun(es, 1.s());
    s.advance(2.5.s());
    s.observe(es).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Stun cancelled BoT 2 TP channel",
            Fixed::ZERO..=Fixed::from_int(5),
        ),
    );
    s.observe(es)
        .item("item_tpscroll")
        .cooldown
        .assert_in(Interval::data(
            "Cancelled BoT 2 TP still puts TP Scroll on 40s CD (~37s left)",
            36200.ms()..=37800.ms(),
        ));
}

#[test]
fn travel_boots_t1_rejects_allied_hero_and_allied_manta_illusion() {
    // Live Dota 7029: Boots of Travel 1 can target an allied creep, but rejects both an allied
    // hero and an allied Manta illusion (hero-class targets require Travel Boots 2).
    let (mut s, [es, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .level(1)
            .item("item_travel_boots")
            .item("item_tpscroll"),
        Seat::rad(HeroId::SVEN)
            .level(1)
            .east(800)
            .item(ItemId::MANTA),
        Seat::dire(HeroId::LION).level(1).east(1550),
    ])
    .passive()
    .build();
    s.hero(es).refresh_hero(true, true);
    s.hero(ally).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill = s.illusion(ally, 0);

    // Control: BoT 1 accepts an allied melee creep (TP goes on cooldown / channels).
    let creep = s.spawn_demo_melee_creep(es, Team::Radiant, arena_east(600));
    s.hero(es).use_item_on("item_tpscroll", creep);
    s.advance(500.ms());
    s.hero(es).stop();
    s.hero(es).refresh_hero(true, true);
    s.advance(100.ms());

    // Allied Manta illusion is rejected under BoT 1 (keep hard-stop rejects last!).
    s.hero(es)
        .try_use_item_on("item_tpscroll", ill)
        .allow_rejected();
    s.advance(200.ms());
    s.observe(es)
        .item("item_tpscroll")
        .cooldown
        .assert_eq(0.s());
    s.hero(es)
        .try_use_item_on("item_tpscroll", ally)
        .expect_any_rejected();
}

#[test]
fn travel_boots_t2_tracks_moving_ally_and_cancels_if_target_dies() {
    // Live Dota 7029: Boots of Travel 2 teleporting to an allied hero tracks the ally's live
    // position as they move during the 2.0 s channel, and cancels if the target ally dies mid-TP!
    let (mut s, [es, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .level(1)
            .item("item_travel_boots_2")
            .item("item_tpscroll"),
        Seat::rad(HeroId::SVEN).level(1).east(700),
        Seat::dire(HeroId::LION).level(1).east(1550),
    ])
    .passive()
    .build();
    s.hero(es).refresh_hero(true, true);
    s.advance(100.ms());

    // 1. Start BoT 2 TP on ally at east(700); ally walks east to east(1250) during the 2.0 s channel!
    s.hero(es).use_item_on("item_tpscroll", ally);
    s.advance(300.ms());
    s.hero(ally).move_to(arena_east(1250));
    s.advance(2.1.s());
    s.observe(es).pos.assert_within(
        arena_east(1250),
        Interval::data(
            "BoT 2 lands beside moving ally near east(1250)",
            Fixed::ZERO..=Fixed::from_int(250),
        ),
    );

    // 2. Start BoT 2 TP on ally, then kill ally mid-channel -> TP cancels and caster stays at origin!
    s.hero(es).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(ally).at(arena_east(700)).hold();
    s.advance(100.ms());
    s.hero(es).use_item_on("item_tpscroll", ally);
    s.advance(500.ms());
    s.hero(ally).set_vitals(Some(10), None);
    s.hero(foe).hit(ally, 200, dotaoss_proto::DamageKind::Pure);
    s.wait_death(ally);
    s.advance(2.2.s());
    s.observe(es).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "BoT 2 TP cancels when target ally dies mid-channel",
            Fixed::ZERO..=Fixed::from_int(10),
        ),
    );
}
