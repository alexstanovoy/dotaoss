//! X Marks the Spot (`kunkka_x_marks_the_spot`), Return (`kunkka_return`),
//! Tidal Wave (`kunkka_tidal_wave`, Shard), and Ghostship (`kunkka_ghostship`) tests (7.42a build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, Team, Vec2};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::{manta_image_at, spirit_bear_at};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset};

use super::{fx, kk_passive_vs};

#[test]
fn x_marks_the_spot_enemy_and_ally_durations_return_channel_interrupt_bkb_linkens_and_lotus() {
    // Enemy X Mark: 3.0s duration, Return pulls back early & interrupts channels (CM Freezing Field),
    // undispellable (strong dispel does not remove), blocked by Linken's, reflected by Lotus,
    // BKB blocks Return on enemy! Ally X Mark lasts 6.0s.
    let (mut s, [kunkka, ally, cm, foe_link]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA)
            .level(10)
            .learn(Ab::X_MARKS_THE_SPOT, 4),
        Seat::rad(HeroId::LION).offset(0, 180),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .east(350)
            .level(6)
            .learn(Ab::FREEZING_FIELD, 1)
            .item("item_black_king_bar")
            .item(ItemId::LOTUS_ORB),
        Seat::dire(HeroId::LION)
            .offset(350, 200)
            .item(ItemId::LINKENS_SPHERE),
    ])
    .passive()
    .build();

    // 1. Linken's blocks X Marks the Spot.
    s.hero(kunkka)
        .cast_on(Ab::X_MARKS_THE_SPOT, foe_link)
        .until_cast();
    s.advance(150.ms());
    s.observe(foe_link)
        .has_effect(Ef::X_MARKS_THE_SPOT)
        .assert_false();
    s.observe(foe_link)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Linken's consumed by X Marks",
            10.s()..=14.s(),
        ));

    // 2. X Mark CM at east(350), move CM to east(750), channel Freezing Field -> Return pulls CM back & interrupts channel!
    s.hero(kunkka).refresh();
    s.hero(kunkka)
        .cast_on(Ab::X_MARKS_THE_SPOT, cm)
        .until_effect(cm, Ef::X_MARKS_THE_SPOT);
    s.observe(kunkka)
        .ability(Ab::X_MARKS_THE_SPOT)
        .cooldown
        .assert_in(Interval::data("R4 X Marks 12s CD", 10.s()..=12.s()));
    // Strong dispel does NOT remove X Mark!
    s.strong_dispel_debuffs(cm);
    s.advance(100.ms());
    s.observe(cm).has_effect(Ef::X_MARKS_THE_SPOT).assert_true();

    s.hero(cm)
        .at(arena_east(750))
        .hold()
        .cast(Ab::FREEZING_FIELD)
        .until_cast();
    s.hero(kunkka).cast(Ab::KUNKKA_RETURN).until_cast();
    s.advance(200.ms());
    s.observe(cm)
        .has_effect(Ef::X_MARKS_THE_SPOT)
        .assert_false();
    s.observe(cm).pos.assert_within(
        arena_east(350),
        Interval::data("Return snaps CM back to mark", fx(0)..=fx(20)),
    );

    // 3. BKB blocks enemy Return!
    s.hero(kunkka).refresh();
    s.hero(kunkka)
        .cast_on(Ab::X_MARKS_THE_SPOT, cm)
        .until_effect(cm, Ef::X_MARKS_THE_SPOT);
    s.hero(cm).at(arena_east(750)).hold();
    s.hero(cm).use_item("item_black_king_bar").until_cast();
    s.hero(kunkka).cast(Ab::KUNKKA_RETURN).until_cast();
    s.advance(200.ms());
    s.observe(cm).pos.assert_within(
        arena_east(750),
        Interval::data("BKB prevents enemy Return pull-back", fx(0)..=fx(20)),
    );

    // 4. Ally X Mark lasts 6.0s (still active at 5.2s, snaps ally back by 6.3s)!
    s.hero(kunkka).refresh();
    s.hero(kunkka)
        .cast_on(Ab::X_MARKS_THE_SPOT, ally)
        .until_effect(ally, Ef::X_MARKS_THE_SPOT);
    s.hero(ally).at(arena_east(500)).hold();
    s.advance(5.2.s());
    s.observe(ally)
        .has_effect(Ef::X_MARKS_THE_SPOT)
        .assert_true();
    s.advance(1.1.s());
    s.observe(ally)
        .has_effect(Ef::X_MARKS_THE_SPOT)
        .assert_false();
    s.observe(ally).pos.assert_within(
        dotaoss_testkit::arena_offset(0, 180),
        Interval::data(
            "Ally X Mark expires at 6.0s and snaps ally back",
            fx(0)..=fx(20),
        ),
    );
}

#[test]
fn x_marks_the_spot_return_cancels_enemy_tp_scroll() {
    let (mut s, [kunkka, foe]) = kk_passive_vs(HeroId::LION, 350, 10, &[(Ab::X_MARKS_THE_SPOT, 4)]);
    s.hero(foe).item(ItemId::TOWN_PORTAL_SCROLL);
    let dire_fountain = s.fountain_pos(Team::Dire);

    s.hero(kunkka)
        .cast_on(Ab::X_MARKS_THE_SPOT, foe)
        .until_effect(foe, Ef::X_MARKS_THE_SPOT);
    s.hero(foe).at(arena_east(650)).hold();
    s.hero(foe)
        .refresh_hero(true, false)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, dire_fountain);
    s.advance(1.s());
    s.hero(kunkka).cast(Ab::KUNKKA_RETURN).until_cast();
    s.advance(2.5.s());
    s.observe(foe).pos.assert_within(
        arena_east(350),
        Interval::data(
            "X Mark Return interrupts enemy TP and snaps foe back to mark",
            fx(0)..=fx(40),
        ),
    );
}

#[test]
fn tidal_wave_shard_pushes_600u_disarms_phases_allows_bkb_and_hits_bkb_without_push() {
    let (mut s, [kunkka, foe]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA).offset(-300, 0).level(7).shard(),
        Seat::dire(HeroId::LION)
            .east(0)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    let m1 = s.checkpoint();
    s.hero(kunkka)
        .cast_on(Ab::TIDAL_WAVE, arena_east(0))
        .until_damage_on(foe);
    s.advance(100.ms());
    s.observe(foe).disarmed.assert_true();
    s.observe(foe).phased.assert_true();
    s.observe(foe).stunned.assert_false();
    s.advance(2.s());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::TIDAL_WAVE)
        .assert_in(Interval::data(
            "Shard Tidal Wave damage (180 raw vs Lion MR)",
            128..=135,
        ));
    s.observe(foe).pos.assert_within(
        arena_east(600),
        Interval::data("Tidal Wave pushes victim 600u east", fx(0)..=fx(40)),
    );

    s.hero(kunkka).refresh();
    s.hero(foe).at(arena_east(0)).hold();
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m2 = s.checkpoint();
    s.hero(kunkka)
        .cast_on(Ab::TIDAL_WAVE, arena_east(0))
        .until_damage_on(foe);
    s.advance(1.5.s());
    s.observe_damage_since(m2, foe)
        .by_ability(Ab::TIDAL_WAVE)
        .assert_in(Interval::data(
            "Tidal Wave Magical damage hits BKB Lion (180 * 0.2905 = 52)",
            49..=56,
        ));
    s.observe(foe).pos.assert_within(
        arena_east(0),
        Interval::data("BKB suppresses Tidal Wave knockback", fx(0)..=fx(15)),
    );
}

#[test]
fn tidal_wave_kaya_backpack_mid_flight_spell_amp() {
    // Grant .shard() at Seat setup so Kaya occupies slot 0 cleanly in both engines!
    let (mut s, [kunkka, foe]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA)
            .level(7)
            .shard()
            .item(ItemId::KAYA),
        Seat::dire(HeroId::LION).east(300).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: Kaya carried (180 * 1.06 * 0.72625 = 139).
    let m_ctrl = s.checkpoint();
    s.hero(kunkka)
        .cast_on(Ab::TIDAL_WAVE, arena_east(300))
        .until_cast();
    s.advance(2.5.s());
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::TIDAL_WAVE)
        .assert_in(Interval::data(
            "Control: Tidal Wave with Kaya carried (+6%)",
            136..=143,
        ));

    // Backpack Kaya immediately after cast (while wave is travelling behind Kunkka):
    s.hero(foe).at(arena_east(300)).hold();
    s.hero(kunkka).refresh();
    let m_bp = s.checkpoint();
    s.hero(kunkka)
        .cast_on(Ab::TIDAL_WAVE, arena_east(300))
        .until_cast();
    s.hero(kunkka).backpack(ItemId::KAYA, 0);
    s.advance(2.5.s());
    s.observe_damage_since(m_bp, foe)
        .by_ability(Ab::TIDAL_WAVE)
        .assert_in(Interval::data(
            "Tidal Wave reads Kaya dynamically at impact (131 unamped vs 139 snapshotted)",
            127..=134,
        ));
}

#[test]
fn tidal_wave_strikes_hero_460_to_the_side() {
    let (mut s, [kunkka, near, aside]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA).level(7).shard(),
        Seat::dire(HeroId::LION).offset(500, 300),
        Seat::dire(HeroId::LION).offset(500, 460),
    ])
    .passive()
    .build();

    let m = s.checkpoint();
    s.hero(kunkka)
        .cast_on(Ab::TIDAL_WAVE, arena_east(500))
        .until_cast();
    s.advance(3.s());
    s.observe_damage_since(m, near)
        .by_ability(Ab::TIDAL_WAVE)
        .assert_in(Interval::data(
            "Control: Tidal Wave hits hero at y=300",
            127..=135,
        ));
    s.observe_damage_since(m, aside)
        .by_ability(Ab::TIDAL_WAVE)
        .assert_in(Interval::data(
            "Tidal Wave hits hero at y=460 (live 131)",
            127..=135,
        ));
}

#[test]
fn ghostship_all_three_ranks_crash_stun_rum_and_bkb() {
    // Ranks 1..=3: crash damage [350, 450, 550], stun 1.2s, CD [90, 80, 70]s, delay 3.1s.
    // BKB takes Magical crash damage without stun; grants Rum along ship's path!
    let (mut s, [kunkka, foe, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA).level(18).learn(Ab::GHOSTSHIP, 1),
        Seat::dire(HeroId::LION)
            .east(600)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .offset(600, 120)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    let m1 = s.checkpoint();
    s.hero(kunkka)
        .cast_on(Ab::GHOSTSHIP, arena_east(600))
        .until_cast();
    s.observe(kunkka)
        .ability(Ab::GHOSTSHIP)
        .cooldown
        .assert_in(Interval::data("R1 Ghostship 90s CD", 88.s()..=90.s()));
    s.advance(3.3.s());
    s.observe(kunkka)
        .has_effect(Ef::GHOSTSHIP_RUM_ABSORB)
        .assert_true();
    s.observe(foe).stunned.assert_true();
    s.observe(bkb_foe).stunned.assert_false();
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::GHOSTSHIP)
        .assert_in(Interval::data(
            "R1 Ghostship crash (350 raw vs Lion MR)",
            248..=260,
        ));
    s.observe_damage_since(m1, bkb_foe)
        .by_ability(Ab::GHOSTSHIP)
        .assert_in(Interval::data(
            "R1 Ghostship crash through BKB (350 * 0.2905 = 102)",
            96..=108,
        ));

    // R3 bare Ghostship: 70s CD, 550 raw (~400 on Lion)!
    s.advance(2.s());
    s.hero(kunkka).learn(Ab::GHOSTSHIP, 2).refresh();
    let m3 = s.checkpoint();
    s.hero(kunkka)
        .cast_on(Ab::GHOSTSHIP, arena_east(600))
        .until_cast();
    s.observe(kunkka)
        .ability(Ab::GHOSTSHIP)
        .cooldown
        .assert_in(Interval::data("R3 Ghostship 70s CD", 68.s()..=70.s()));
    s.advance(3.3.s());
    s.observe_damage_since(m3, foe)
        .by_ability(Ab::GHOSTSHIP)
        .assert_in(Interval::data(
            "R3 Ghostship crash (550 raw vs Lion MR)",
            394..=406,
        ));
}

#[test]
fn ghostship_scepter_fleet_total_damage_on_crash_target() {
    // Control: bare R3 Ghostship crash deals 400 (550 * 0.72625) in both engines.
    // With Scepter: 2 fleet ships (2 * 400 = 800) + 4 forward cannonballs (4 * 160 = 640) = 1440 on live Dota 7029.
    let (mut s, [kunkka, foe]) = kk_passive_vs(HeroId::LION, 600, 18, &[(Ab::GHOSTSHIP, 3)]);
    s.hero(foe)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item(ItemId::HEART);

    let m0 = s.checkpoint();
    s.hero(kunkka)
        .cast_on(Ab::GHOSTSHIP, arena_east(600))
        .until_cast();
    s.advance(3.5.s());
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::GHOSTSHIP)
        .assert_in(Interval::data(
            "Control: bare R3 Ghostship crash (550 raw -> 400)",
            394..=406,
        ));

    s.hero(kunkka).scepter().refresh();
    let m1 = s.checkpoint();
    s.hero(kunkka)
        .cast_on(Ab::GHOSTSHIP, arena_east(600))
        .until_cast();
    s.advance(6.5.s());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::GHOSTSHIP)
        .assert_in(Interval::data(
            "Scepter R3 Ghostship 2 ships (800) + 4 forward cannonballs (640) = 1440",
            1400..=1480,
        ));
}

#[test]
fn ghostship_kaya_backpack_mid_flight_spell_amp() {
    // Control: Kaya carried through 3.1s flight (424 in both engines).
    // Backpacking Kaya right after cast: live Dota 7029 reads dynamically (400).
    let (mut s, [kunkka, foe]) = kk_passive_vs(HeroId::LION, 600, 18, &[(Ab::GHOSTSHIP, 3)]);
    s.hero(kunkka).item(ItemId::KAYA);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());

    let m_ctrl = s.checkpoint();
    s.hero(kunkka)
        .cast_on(Ab::GHOSTSHIP, arena_east(600))
        .until_cast();
    s.advance(3.5.s());
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::GHOSTSHIP)
        .assert_in(Interval::data(
            "Control: R3 Ghostship with Kaya carried (+6%)",
            418..=430,
        ));

    s.hero(kunkka).refresh();
    let m_bp = s.checkpoint();
    s.hero(kunkka)
        .cast_on(Ab::GHOSTSHIP, arena_east(600))
        .until_cast();
    s.hero(kunkka).backpack(ItemId::KAYA, 0);
    s.advance(3.5.s());
    s.observe_damage_since(m_bp, foe)
        .by_ability(Ab::GHOSTSHIP)
        .assert_in(Interval::data(
            "Ghostship reads Kaya dynamically at crash (400 unamped vs 424 snapshotted)",
            394..=406,
        ));
}

#[test]
fn x_marks_the_spot_enemy_duration_scales_with_status_resistance_and_lotus_reflects() {
    // Live Dota 7029: Sange and Yasha (16% status resistance) shortens enemy X Marks the Spot
    // from 3.00 s to 2.52 s, and Lotus Orb reflects X Marks onto Kunkka for 3.00 s!
    let (mut s, [kunkka, foe]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA)
            .level(12)
            .learn(Ab::X_MARKS_THE_SPOT, 4),
        Seat::dire(HeroId::LION)
            .east(400)
            .item("item_sange_and_yasha")
            .item("item_lotus_orb"),
    ])
    .passive()
    .build();

    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    s.hero(kunkka)
        .cast_on(Ab::X_MARKS_THE_SPOT, foe)
        .until_cast();
    s.advance(200.ms());
    // Control: both enemy and Lotus-reflected Kunkka carry X Marks the Spot at +0.2 s.
    s.observe(foe)
        .has_effect(Ef::X_MARKS_THE_SPOT)
        .assert_true();
    s.observe(kunkka)
        .has_effect(Ef::X_MARKS_THE_SPOT)
        .assert_true();

    // At +2.75 s total (past 2.52 s SR-shortened enemy duration, before 3.00 s reflected duration):
    // foe's mark has already expired while Kunkka's reflected mark is still active!
    s.advance(2.55.s());
    s.observe(foe)
        .has_effect(Ef::X_MARKS_THE_SPOT)
        .assert_false();
    s.observe(kunkka)
        .has_effect(Ef::X_MARKS_THE_SPOT)
        .assert_true();

    // Control 2: by +3.3 s total, Kunkka's reflected mark has expired too.
    s.advance(600.ms());
    s.observe(kunkka)
        .has_effect(Ef::X_MARKS_THE_SPOT)
        .assert_false();
}

/// Live 7029: Gleipnir (+60 AoE on radius=750) widens Tidal Wave half-width by +30u (reaching
/// ~505u with depth), NOT +60u (~535u in `kunkka.rs:910` which widens `w.radius / 2`).
#[test]
fn kunkka_tidal_wave_half_width_does_not_double_add_aoe_bonus() {
    let (mut s, [kunkka, ctrl, off_foe]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA)
            .offset(-300, -150)
            .level(10)
            .shard()
            .item("item_gungir"),
        Seat::dire(HeroId::LION)
            .offset(100, -150)
            .item(ItemId::HEART),
        // Off-axis dy=+520u from wave centerline y=-150: outside live Gleipnir reach (~505u),
        // inside buggy double-added reach (~535u).
        Seat::dire(HeroId::LION)
            .offset(100, 370)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(kunkka)
        .cast_on(Ab::TIDAL_WAVE, dotaoss_testkit::arena_offset(0, -150))
        .until_damage_on(ctrl);
    s.advance(1.5.s());
    s.observe_damage_since(m, ctrl)
        .by_ability(Ab::TIDAL_WAVE)
        .assert_gt(0);
    s.observe_damage_since(m, off_foe)
        .by_ability(Ab::TIDAL_WAVE)
        .assert_eq(0);
}

/// The ship passes over Sven and an allied Spirit Bear alike. Live both are given the rum: a
/// creep-hero is a hero to it.
#[test]
#[ignore = "pv3 RED: Ghostship's rum passes an allied creep-hero by"]
fn ghostship_rum_reaches_an_allied_spirit_bear() {
    let (mut s, [kunkka, sven, druid, _]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA).level(18).learn(Ab::GHOSTSHIP, 1),
        Seat::rad(HeroId::SVEN).offset(200, 100),
        Seat::rad(HeroId::LONE_DRUID).offset(0, 300).level(4),
        Seat::dire(HeroId::LION).east(1200),
    ])
    .passive()
    .build();
    let bear = spirit_bear_at(&mut s, druid, arena_offset(200, -100));
    s.hero(kunkka)
        .cast_on(Ab::GHOSTSHIP, arena_east(500))
        .until_cast();
    s.advance(3.4.s());
    // Control: the hero beside it has the rum.
    s.observe(sven)
        .has_effect(Ef::GHOSTSHIP_RUM_ABSORB)
        .assert_true();
    s.observe(bear)
        .has_effect(Ef::GHOSTSHIP_RUM_ABSORB)
        .assert_true();
}

/// Live an illusion the ship sails over gets no rum, its hero does.
#[test]
#[ignore = "pv3 RED: Ghostship's rum is given to illusions"]
fn ghostship_rum_is_not_given_to_an_illusion() {
    let (mut s, [kunkka, sven, _]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA).level(18).learn(Ab::GHOSTSHIP, 1),
        Seat::rad(HeroId::SVEN).offset(200, 100).item(ItemId::MANTA),
        Seat::dire(HeroId::LION).east(1200),
    ])
    .passive()
    .build();
    let image = manta_image_at(&mut s, sven, (200, 100), (300, 0));
    s.hero(kunkka)
        .cast_on(Ab::GHOSTSHIP, arena_east(500))
        .until_cast();
    s.advance(3.4.s());
    // Control: Sven himself has it.
    s.observe(sven)
        .has_effect(Ef::GHOSTSHIP_RUM_ABSORB)
        .assert_true();
    s.observe(image)
        .has_effect(Ef::GHOSTSHIP_RUM_ABSORB)
        .assert_false();
}

/// The drag lasts 1 s and covers 600 units. Status resistance shortens it, and with it the way:
/// of two Axes the wave catches together, live leaves the one with Sange and Yasha 80 units short.
#[test]
#[ignore = "pv3 RED: Tidal Wave drags a status resistant enemy the whole way"]
fn tidal_wave_drags_a_status_resistant_enemy_less_far() {
    let (mut s, [kunkka, plain, resistant]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA).offset(-300, 0).level(7).shard(),
        Seat::dire(HeroId::AXE).offset(0, 100).item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .offset(0, -100)
            .item(ItemId::SANGE_AND_YASHA)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(kunkka)
        .cast_on(Ab::TIDAL_WAVE, arena_east(0))
        .until_damage_on(plain);
    s.advance(2.s());
    // Control: without status resistance the whole 600.
    s.observe(plain).pos.assert_within(
        arena_offset(600, 100),
        Interval::data("the whole drag", fx(0)..=fx(20)),
    );
    s.observe(resistant).pos.assert_within(
        arena_offset(520, -100),
        Interval::data("26 of the 30 ticks at 20 units each", fx(0)..=fx(20)),
    );
}

/// A Town Portal Scroll goes on through the drag of Tidal Wave in both, and live its landing ends
/// the drag: the traveller stands where the scroll set them down.
#[test]
#[ignore = "pv3 RED: Tidal Wave drags its victim on from where a Town Portal Scroll landed them"]
fn town_portal_landing_ends_the_drag_of_tidal_wave() {
    let (mut s, [kunkka, traveller]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA).offset(-300, 0).level(7).shard(),
        Seat::dire(HeroId::SVEN)
            .item(ItemId::TOWN_PORTAL_SCROLL)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    let landing = s.fountain_pos(Team::Dire) + Vec2::from_ints(-500, -500);
    s.hero(traveller).refresh_hero(true, true);
    s.hero(traveller)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, landing);
    s.advance(500.ms());
    s.hero(kunkka)
        .cast_on(Ab::TIDAL_WAVE, arena_east(0))
        .until_damage_on(traveller);
    // Control: the wave takes the traveller before the scroll does.
    s.observe(traveller).pos.assert_within(
        arena_east(250),
        Interval::data("not yet gone", fx(0)..=fx(100)),
    );
    s.advance(1.5.s());
    s.observe(traveller)
        .pos
        .assert_within(landing, Interval::data("where it landed", fx(0)..=fx(100)));
}
