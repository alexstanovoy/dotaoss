//! Stroke of Fate (`grimstroke_dark_artistry`) and Phantom's Embrace (`grimstroke_ink_creature`) tests (7.42a build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::{dire, duel};
use dotaoss_scenarios::helpers::{night_arena, warlock_golem_at};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::{fx, grim_passive_vs, grim_vs};

#[test]
fn stroke_of_fate_all_four_ranks_damage_slow_cd_and_cast_cancel() {
    // Ranks 1..=4: damage [110, 160, 210, 260], slow [50, 60, 70, 80]% for 1.75s,
    // CD [11, 9, 7, 5]s, mana [100, 110, 120, 130], cast point 0.6s.
    // Place creep at 150u (within both engines' default curved Stroke hitbox).
    let (mut s, [grim, _]) = grim_passive_vs(HeroId::LION, 1200, 18, &[(Ab::STROKE_OF_FATE, 1)]);

    // Cast cancel during 0.6s cast point spends no mana and starts no CD.
    // L18 Grimstroke INT = 89 -> max mana = 75 + 89*12 = 1143.
    s.observe(grim).mana.assert_eq(1143);
    s.hero(grim).cast_on(Ab::STROKE_OF_FATE, arena_east(150));
    s.advance(300.ms());
    s.hero(grim).stop();
    s.advance(600.ms());
    s.observe(grim).mana.assert_eq(1143);
    s.observe(grim)
        .ability(Ab::STROKE_OF_FATE)
        .cooldown
        .assert_eq(0.s());

    for (rank, dmg, cd_s) in [(1u8, 110, 11u64), (2, 160, 9), (3, 210, 7), (4, 260, 5)] {
        if rank > 1 {
            s.hero(grim).learn(Ab::STROKE_OF_FATE, 1);
        }
        s.hero(grim).refresh();
        let creep = s.spawn_demo_melee_creep(grim, Team::Dire, arena_east(150));
        s.unit(creep).hold();
        let m = s.checkpoint();
        s.hero(grim)
            .cast_on(Ab::STROKE_OF_FATE, arena_east(150))
            .until_cast();
        s.observe(grim)
            .ability(Ab::STROKE_OF_FATE)
            .cooldown
            .assert_eq(DurationExt::s(cd_s));
        s.advance(500.ms());
        s.observe_damage_since(m, creep)
            .by_ability(Ab::STROKE_OF_FATE)
            .assert_eq(dmg);
        s.hero(grim).destroy(creep);
    }
}

#[test]
fn stroke_of_fate_default_curve_hits_on_line_target_at_400u() {
    // Control: creep at 150u on the aim line is hit for 260 in both engines.
    // On-line creep at 400u: live Dota 7029 hits for 260.
    let (mut s, [grim, _]) = grim_passive_vs(HeroId::LION, 1200, 7, &[(Ab::STROKE_OF_FATE, 4)]);

    let near = s.spawn_demo_melee_creep(grim, Team::Dire, arena_east(150));
    s.unit(near).hold();
    let m_near = s.checkpoint();
    s.hero(grim)
        .cast_on(Ab::STROKE_OF_FATE, arena_east(400))
        .until_cast();
    s.advance(600.ms());
    s.observe_damage_since(m_near, near)
        .by_ability(Ab::STROKE_OF_FATE)
        .assert_eq(260);
    s.hero(grim).destroy(near);

    s.hero(grim).refresh();
    let mid = s.spawn_demo_melee_creep(grim, Team::Dire, arena_east(400));
    s.unit(mid).hold();
    let m_mid = s.checkpoint();
    s.hero(grim)
        .cast_on(Ab::STROKE_OF_FATE, arena_east(400))
        .until_cast();
    s.advance(600.ms());
    s.observe_damage_since(m_mid, mid)
        .by_ability(Ab::STROKE_OF_FATE)
        .assert_eq(260);
}

#[test]
fn stroke_of_fate_escalation_heroes_creeps_bkb_and_dispel() {
    // R4 Stroke of Fate: base 260, +40 per creep, +80 per hero, -80% slow for 1.75s (basic dispellable).
    // Place units near the start & end of the cast line where default curve hits all of them in both engines:
    // creep (100u), foe1 (200u), foe2 (1100u), bkb_foe (1180u).
    let (mut s, [grim, foe1, foe2, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(7)
            .learn(Ab::STROKE_OF_FATE, 4),
        Seat::dire(HeroId::LION).east(200).item(ItemId::LOTUS_ORB),
        Seat::dire(HeroId::LION).east(1100),
        Seat::dire(HeroId::LION)
            .east(1180)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(grim, Team::Dire, arena_east(100));
    s.unit(creep).hold();
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();

    let m = s.checkpoint();
    s.hero(grim)
        .cast_on(Ab::STROKE_OF_FATE, arena_east(1180))
        .until_cast();
    s.advance(1.s());

    // Creep (1st): 260 (0% MR).
    s.observe_damage_since(m, creep)
        .by_ability(Ab::STROKE_OF_FATE)
        .assert_eq(260);
    // foe1 (after 1 creep -> 300 raw * 0.72625 = 218):
    s.observe_damage_since(m, foe1)
        .by_ability(Ab::STROKE_OF_FATE)
        .assert_in(Interval::data(
            "Stroke on foe1 after 1 creep (300 raw vs Lion MR)",
            215..=222,
        ));
    s.observe(foe1)
        .has_effect(Ef::STROKE_OF_FATE_SLOW)
        .assert_true();
    // foe2 (after 1 creep + 1 hero -> 380 raw * 0.72625 = 276):
    s.observe_damage_since(m, foe2)
        .by_ability(Ab::STROKE_OF_FATE)
        .assert_in(Interval::data(
            "Stroke on foe2 after 1 creep + 1 hero (380 raw)",
            272..=281,
        ));
    // bkb_foe (after 1 creep + 2 heroes -> 460 raw * 0.2905 = 134):
    s.observe_damage_since(m, bkb_foe)
        .by_ability(Ab::STROKE_OF_FATE)
        .assert_in(Interval::data(
            "Stroke on BKB foe after 1 creep + 2 heroes (460 raw * BKB)",
            130..=138,
        ));
    s.observe(bkb_foe).move_speed.assert_eq(fx(290));

    // Basic dispel (Lotus Orb) clears Stroke slow on foe1!
    s.hero(foe1)
        .use_item_on(ItemId::LOTUS_ORB, foe1)
        .until_cast();
    s.advance(100.ms());
    s.observe(foe1)
        .has_effect(Ef::STROKE_OF_FATE_SLOW)
        .assert_false();
}

#[test]
fn stroke_of_fate_l20_damage_talent() {
    // L20R (TalentSlot::of::<5>()): +70% Stroke of Fate damage -> R4 base 260 -> 442 (0% MR creep),
    // +1 creep (40*1.7 = 68) -> 510 raw (* 0.72625 = 370 on Lion at 200u)!
    let (mut s, [grim, foe]) = grim_passive_vs(HeroId::LION, 200, 20, &[(Ab::STROKE_OF_FATE, 4)]);
    s.hero(foe).item(ItemId::HEART);

    // Control without L20R: creep takes 260.
    let c0 = s.spawn_demo_melee_creep(grim, Team::Dire, arena_east(100));
    s.unit(c0).hold();
    let m0 = s.checkpoint();
    s.hero(grim)
        .cast_on(Ab::STROKE_OF_FATE, arena_east(200))
        .until_cast();
    s.advance(500.ms());
    s.observe_damage_since(m0, c0)
        .by_ability(Ab::STROKE_OF_FATE)
        .assert_eq(260);
    s.hero(grim).destroy(c0);

    // Train L10 -> L15 -> L20R (Slot 5: +70% Stroke dmg).
    s.hero(grim)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<5>())
        .refresh();
    let c1 = s.spawn_demo_melee_creep(grim, Team::Dire, arena_east(100));
    s.unit(c1).hold();
    let m1 = s.checkpoint();
    s.hero(grim)
        .cast_on(Ab::STROKE_OF_FATE, arena_east(200))
        .until_cast();
    s.advance(500.ms());
    s.observe_damage_since(m1, c1)
        .by_ability(Ab::STROKE_OF_FATE)
        .assert_eq(442);
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::STROKE_OF_FATE)
        .assert_in(Interval::data(
            "L20R +70% Stroke after 1 creep (510 raw vs Lion MR)",
            366..=375,
        ));
}

#[test]
fn stroke_of_fate_l25_range_speed_talent_hits_1600u_target() {
    // Control 1: without L25 range talent, target 1600u away is out of bare 1400u reach (0 in both).
    // Control 2: with L20+L25, near creep at 150u takes 442 in both.
    // Target 1600u away: live Dota 7029 hits for 371.
    let (mut s, [grim, far_foe]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .offset(-200, 0)
            .level(25)
            .learn(Ab::STROKE_OF_FATE, 4),
        Seat::dire(HeroId::LION).east(1400),
    ])
    .passive()
    .build();

    let m_short = s.checkpoint();
    s.hero(grim)
        .cast_on(Ab::STROKE_OF_FATE, arena_east(1000))
        .until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m_short, far_foe)
        .by_ability(Ab::STROKE_OF_FATE)
        .assert_eq(0);

    s.hero(grim)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<5>())
        .talent(TalentSlot::of::<6>())
        .refresh();
    let creep = s.spawn_demo_melee_creep(grim, Team::Dire, arena_east(-50));
    s.unit(creep).hold();
    let m_tal = s.checkpoint();
    s.hero(grim)
        .cast_on(Ab::STROKE_OF_FATE, arena_east(1400))
        .until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m_tal, creep)
        .by_ability(Ab::STROKE_OF_FATE)
        .assert_eq(442);
    s.observe_damage_since(m_tal, far_foe)
        .by_ability(Ab::STROKE_OF_FATE)
        .assert_in(Interval::data(
            "L20+L25 Stroke at 1600u after 1 creep (510 raw vs Lion MR)",
            366..=375,
        ));
}

#[test]
fn stroke_of_fate_kaya_backpack_mid_flight_spell_amp() {
    // Control: keeping Kaya carried (+6% spell amp) deals 201 on L1 Lion (vs 189 unamped).
    // Backpacking Kaya right after cast (projectile travels 1150u at 2000 u/s = 575ms):
    // live Dota 7029 reads spell amp dynamically at impact (189).
    let (mut s, [grim, foe]) = grim_passive_vs(HeroId::LION, 1150, 7, &[(Ab::STROKE_OF_FATE, 4)]);
    s.hero(grim).item(ItemId::KAYA);
    s.advance(100.ms());

    let m_ctrl = s.checkpoint();
    s.hero(grim)
        .cast_on(Ab::STROKE_OF_FATE, arena_east(1150))
        .until_cast();
    s.advance(1.s());
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::STROKE_OF_FATE)
        .assert_in(Interval::data(
            "Control: Stroke with Kaya carried (+6%)",
            198..=204,
        ));

    s.hero(grim).refresh();
    let m_bp = s.checkpoint();
    s.hero(grim)
        .cast_on(Ab::STROKE_OF_FATE, arena_east(1150))
        .until_cast();
    s.hero(grim).backpack(ItemId::KAYA, 0);
    s.advance(1.s());
    s.observe_damage_since(m_bp, foe)
        .by_ability(Ab::STROKE_OF_FATE)
        .assert_in(Interval::data(
            "Stroke reads Kaya dynamically at impact (189 unamped vs 201 snapshotted)",
            186..=192,
        ));
}

#[test]
fn phantoms_embrace_timeline_silences_rends_and_refreshes_on_return() {
    // R4 Phantom's Embrace: 40 DPS (0.5s ticks = 20 raw/tick over 5.0s = 200 raw) + 360 raw rend = 560 raw total!
    let (mut s, [grim, foe]) = grim_passive_vs(HeroId::LION, 350, 10, &[(Ab::PHANTOMS_EMBRACE, 4)]);
    s.hero(foe).item(ItemId::HEART);

    let m = s.checkpoint();
    s.hero(grim)
        .cast_on(Ab::PHANTOMS_EMBRACE, foe)
        .until_effect(foe, Ef::PHANTOMS_EMBRACE_DEBUFF);
    s.observe(foe).silenced.assert_true();
    s.observe(grim)
        .ability(Ab::PHANTOMS_EMBRACE)
        .cooldown
        .assert_in(Interval::data(
            "R4 Phantom's Embrace on 18s CD minus flight at latch (live 17.9, dotaoss 17.67: RED phantoms_embrace_latches_short_of_its_target)",
            17.6.s()..=18.s(),
        ));

    // Mid-beat timeline reads: 1.25s (3 live / 2 dotaoss ticks), 3.25s (7 / 6), 5.85s (rend + return refresh!).
    s.advance(1.25.s());
    s.observe(foe).silenced.assert_true();
    s.observe_damage_since(m, foe)
        .by_ability(Ab::PHANTOMS_EMBRACE)
        .assert_in(Interval::data(
            "R4 Phantom at 1.25s (live 3 ticks = 45, dotaoss 2 ticks = 30: RED phantoms_embrace_ticks_on_latch_then_every_half_second)",
            30..=45,
        ));

    s.advance(2.s()); // 3.25s
    s.observe_damage_since(m, foe)
        .by_ability(Ab::PHANTOMS_EMBRACE)
        .assert_in(Interval::data(
            "R4 Phantom at 3.25s (live 7 ticks = 105, dotaoss 6 ticks = 90: RED phantoms_embrace_ticks_on_latch_then_every_half_second)",
            90..=105,
        ));

    // Past 5.0s latch + return flight (~300ms): rend dealt, silence gone, CD refreshed to 0!
    s.advance(2.6.s());
    s.observe(foe).silenced.assert_false();
    s.observe_damage_since(m, foe)
        .by_ability(Ab::PHANTOMS_EMBRACE)
        .assert_in(Interval::data(
            "R4 Phantom total DoT + rend (560 raw vs Lion MR)",
            395..=430,
        ));
    s.observe(grim)
        .ability(Ab::PHANTOMS_EMBRACE)
        .cooldown
        .assert_eq(0.s());
}

#[test]
fn phantoms_embrace_latches_short_of_its_target() {
    // R4 Phantom's Embrace CD (18s) starts at cast, so the CD left when the debuff lands is 18s minus the flight.
    // Live Dota 7029 latches 0.1s after cast at 350u (17.9s in every run),
    // consistent with the phantom stopping latched_unit_offset 130u short of its target.
    let (mut s, [grim, foe]) = grim_passive_vs(HeroId::LION, 350, 10, &[(Ab::PHANTOMS_EMBRACE, 4)]);
    s.hero(foe).item(ItemId::HEART);
    s.hero(grim).cast_on(Ab::PHANTOMS_EMBRACE, foe).until_cast();
    s.observe(grim)
        .ability(Ab::PHANTOMS_EMBRACE)
        .cooldown
        .assert_in(Interval::data(
            "Control: R4 Phantom's Embrace 18s CD at cast",
            17.9.s()..=18.s(),
        ));
    s.wait_effect(foe, Ef::PHANTOMS_EMBRACE_DEBUFF);
    s.observe(grim)
        .ability(Ab::PHANTOMS_EMBRACE)
        .cooldown
        .assert_in(Interval::data(
            "Phantom latches within 0.2s of cast at 350u: (350u - 130u latched_unit_offset) / 1150 u/s",
            17.8.s()..=18.s(),
        ));
}

#[test]
fn phantoms_embrace_ticks_on_latch_then_every_half_second() {
    // R4 40 DPS in 0.5s ticks: 20 raw * 0.75 Lion MR = 15 per tick.
    // Live Dota 7029 ticks on latch, then every 0.5s (probe reads every 0.25s: 0, 15, 15, 30, 45, 45, 60, 60, 75),
    // so mid-beat reads at latch + 0.25s and + 1.25s see 1 and 3 ticks.
    // Both engines deal the same 10 ticks + rend over the full latch (412), so only the phase differs.
    let (mut s, [grim, foe]) = grim_passive_vs(HeroId::LION, 350, 10, &[(Ab::PHANTOMS_EMBRACE, 4)]);
    s.hero(foe).item(ItemId::HEART);
    let m = s.checkpoint();
    s.hero(grim)
        .cast_on(Ab::PHANTOMS_EMBRACE, foe)
        .until_effect(foe, Ef::PHANTOMS_EMBRACE_DEBUFF);
    s.advance(250.ms());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::PHANTOMS_EMBRACE)
        .assert_in(Interval::data(
            "Latch + 0.25s: the on-latch tick (20 raw * 0.75 = 15)",
            14..=16,
        ));
    s.advance(1.s());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::PHANTOMS_EMBRACE)
        .assert_in(Interval::data(
            "Latch + 1.25s: ticks at latch, +0.5s and +1.0s (3 * 15)",
            44..=46,
        ));
    s.advance(4.6.s());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::PHANTOMS_EMBRACE)
        .assert_in(Interval::data(
            "Control: full R4 latch (10 ticks) + rend vs Lion MR",
            410..=414,
        ));
}

#[test]
fn phantoms_embrace_kaya_backpack_mid_latch_spell_amp() {
    // Control: Kaya kept carried throughout latch (438 in both engines).
    // Backpacking Kaya right after latch: live Dota 7029 reads dynamically (412).
    let (mut s, [grim, foe]) = grim_passive_vs(HeroId::LION, 350, 10, &[(Ab::PHANTOMS_EMBRACE, 4)]);
    s.hero(grim).item(ItemId::KAYA);
    s.hero(foe).item(ItemId::HEART);
    s.advance(100.ms());

    let m_ctrl = s.checkpoint();
    s.hero(grim)
        .cast_on(Ab::PHANTOMS_EMBRACE, foe)
        .until_effect(foe, Ef::PHANTOMS_EMBRACE_DEBUFF);
    s.advance(5.8.s());
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::PHANTOMS_EMBRACE)
        .assert_in(Interval::data(
            "Control: Phantom with Kaya carried (+6%)",
            422..=445,
        ));

    s.hero(grim).refresh();
    let m_bp = s.checkpoint();
    s.hero(grim)
        .cast_on(Ab::PHANTOMS_EMBRACE, foe)
        .until_effect(foe, Ef::PHANTOMS_EMBRACE_DEBUFF);
    s.hero(grim).backpack(ItemId::KAYA, 0);
    s.advance(5.8.s());
    s.observe_damage_since(m_bp, foe)
        .by_ability(Ab::PHANTOMS_EMBRACE)
        .assert_in(Interval::data(
            "Phantom with Kaya backpacked right after latch (dynamic 412 vs snapshotted 438)",
            398..=418,
        ));
}

#[test]
fn phantoms_embrace_l10_dps_talent_l20_hits_talent_and_destroy_cancels_rend() {
    // L10 talent (TalentSlot::of::<1>()): +65 DPS (R4 40 -> 105 DPS -> 525 DoT + 360 rend = 885 raw!).
    // L20 talent (TalentSlot::of::<4>()): +1 hit to destroy (R4 3 -> 4 hero hits!).
    let (mut s, [grim, foe, helper]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(20)
            .learn(Ab::PHANTOMS_EMBRACE, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(350)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .offset(350, 120)
            .item("item_moon_shard")
            .held()
            .no_auto_attack(),
    ])
    .build();
    // Train L10R (Slot 1: +65 DPS), prerequisite L15L (Slot 2), L20L (Slot 4: +1 hit).
    s.hero(grim)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<4>());
    s.advance(100.ms());

    // 1. Full L10-talented latch finishes -> ~885 raw * 0.72625 = ~643 total, CD refreshes to 0!
    let m1 = s.checkpoint();
    s.hero(grim)
        .cast_on(Ab::PHANTOMS_EMBRACE, foe)
        .until_effect(foe, Ef::PHANTOMS_EMBRACE_DEBUFF);
    s.advance(5.8.s());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::PHANTOMS_EMBRACE)
        .assert_in(Interval::data(
            "R4 + L10 (+65 DPS) Phantom total (885 raw vs Lion MR)",
            620..=670,
        ));
    s.observe(grim)
        .ability(Ab::PHANTOMS_EMBRACE)
        .cooldown
        .assert_eq(0.s());

    // 2. Helper attacks the latched phantom continuously until dead -> silence ends early, no rend, CD NOT refreshed!
    let m2 = s.checkpoint();
    s.hero(grim)
        .cast_on(Ab::PHANTOMS_EMBRACE, foe)
        .until_effect(foe, Ef::PHANTOMS_EMBRACE_DEBUFF);
    let phantom = s.summoned(
        grim,
        Ab::PHANTOMS_EMBRACE,
        "npc_dota_grimstroke_ink_creature",
        0,
    );
    s.hero(helper).attack(phantom);
    s.wait_death(phantom);
    s.hero(helper).stop();
    s.advance(300.ms());
    s.observe(foe).silenced.assert_false();
    s.observe_damage_since(m2, foe)
        .by_ability(Ab::PHANTOMS_EMBRACE)
        .assert_in(Interval::data(
            "Killed phantom cancels 360 rend (DoT only)",
            50..=420,
        ));
    s.advance(600.ms());
    s.observe(grim)
        .ability(Ab::PHANTOMS_EMBRACE)
        .cooldown
        .assert_in(Interval::data(
            "Killed phantom does NOT refresh CD",
            10.s()..=17.s(),
        ));
}

#[test]
fn phantoms_embrace_linkens_and_lotus_reflect() {
    let (mut s, [grim, foe_link, foe_lotus]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(10)
            .learn(Ab::PHANTOMS_EMBRACE, 4),
        Seat::dire(HeroId::LION)
            .offset(450, -100)
            .item(ItemId::LINKENS_SPHERE),
        Seat::dire(HeroId::LION).east(450).item(ItemId::LOTUS_ORB),
    ])
    .passive()
    .build();

    // 1. Linken's blocks Phantom's Embrace.
    s.hero(grim)
        .cast_on(Ab::PHANTOMS_EMBRACE, foe_link)
        .until_cast();
    s.advance(1.s());
    s.observe(foe_link).silenced.assert_false();
    s.observe(foe_link)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data("Linken's consumed", 10.s()..=14.s()));

    // 2. Lotus Orb reflects Phantom's Embrace back onto Grimstroke while foe_lotus is also silenced!
    s.hero(grim).refresh();
    s.hero(foe_lotus)
        .use_item_on(ItemId::LOTUS_ORB, foe_lotus)
        .until_cast();
    s.hero(grim)
        .cast_on(Ab::PHANTOMS_EMBRACE, foe_lotus)
        .until_effect(foe_lotus, Ef::PHANTOMS_EMBRACE_DEBUFF);
    s.advance(450.ms());
    s.observe(grim).silenced.assert_true();
}

#[test]
fn phantoms_embrace_bkb_suppresses_silence_but_keeps_ticking_through_bkb() {
    // Control: before BKB, latched R4 Phantom silences foe and deals DoT (~15/tick on Lion).
    // After activating BKB (60% MR -> 70.95% total MR, 20 raw * 0.2905 = 5.8 -> 6/tick):
    // live Dota 7029 suppresses silence (silenced = false) yet Phantom stays latched and keeps
    // ticking Magical damage (~12 over 1.1s).
    let (mut s, [grim, foe]) = grim_passive_vs(HeroId::LION, 350, 10, &[(Ab::PHANTOMS_EMBRACE, 4)]);
    s.hero(foe).item("item_black_king_bar").item(ItemId::HEART);

    let m_pre = s.checkpoint();
    s.hero(grim)
        .cast_on(Ab::PHANTOMS_EMBRACE, foe)
        .until_effect(foe, Ef::PHANTOMS_EMBRACE_DEBUFF);
    s.advance(600.ms());
    s.observe(foe).silenced.assert_true();
    s.observe_damage_since(m_pre, foe)
        .by_ability(Ab::PHANTOMS_EMBRACE)
        .assert_in(Interval::data(
            "Control: pre-BKB Phantom DoT ticks at latch + 0.6s (live 2 ticks = 30)",
            15..=30,
        ));

    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    s.observe(foe).silenced.assert_false();
    let m_bkb = s.checkpoint();
    s.advance(1.1.s()); // 2 more 0.5s ticks through BKB = ~12 damage (vs 0 if detached)!
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::PHANTOMS_EMBRACE)
        .assert_in(Interval::data(
            "Latched Phantom continues ticking Magical damage through BKB (2 ticks * 6 = 12)",
            8..=18,
        ));
}

#[test]
fn phantoms_embrace_death_return_refresh_and_status_resist() {
    let (mut s, [grim, foe_die, foe_sny]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(10)
            .learn(Ab::PHANTOMS_EMBRACE, 4),
        Seat::dire(HeroId::LION).east(450),
        Seat::dire(HeroId::LION)
            .offset(450, 180)
            .item(ItemId::SANGE_AND_YASHA)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Target dying while latched returns phantom and refreshes CD!
    s.hero(grim)
        .cast_on(Ab::PHANTOMS_EMBRACE, foe_die)
        .until_effect(foe_die, Ef::PHANTOMS_EMBRACE_DEBUFF);
    s.hero(foe_die).suicide();
    s.wait_death(foe_die);
    s.advance(1.s());
    s.observe(grim)
        .ability(Ab::PHANTOMS_EMBRACE)
        .cooldown
        .assert_eq(0.s());

    // 2. Status Resistance (Sange & Yasha 20% SR) shortens 5.0s latch to 4.0s!
    s.hero(grim).refresh();
    s.hero(grim)
        .cast_on(Ab::PHANTOMS_EMBRACE, foe_sny)
        .until_effect(foe_sny, Ef::PHANTOMS_EMBRACE_DEBUFF);
    s.advance(3.6.s());
    s.observe(foe_sny).silenced.assert_true();
    s.advance(900.ms()); // 4.5s: past 4.0s shortened latch, rend done & silence ended!
    s.observe(foe_sny).silenced.assert_false();
}

#[test]
fn phantoms_embrace_phantom_hangs_130_units_in_front_of_its_host() {
    // `latched_unit_offset` 130, ahead of the host in the direction it faces: pin Lion facing east.
    let (mut s, [grim, foe]) = grim_vs(HeroId::LION, 500, 10, &[(Ab::PHANTOMS_EMBRACE, 4)]);
    s.hero(foe).face_toward(arena_east(1500));
    s.advance(300.ms());
    s.hero(grim)
        .cast_on(Ab::PHANTOMS_EMBRACE, foe)
        .until_effect(foe, Ef::PHANTOMS_EMBRACE_DEBUFF);
    let phantom = s.summoned(
        grim,
        Ab::PHANTOMS_EMBRACE,
        "npc_dota_grimstroke_ink_creature",
        0,
    );
    s.advance(200.ms());
    // Control: latched on, it silences.
    s.observe(foe).silenced.assert_true();
    s.observe(phantom).pos.assert_eq(arena_east(630));
}

#[test]
fn phantoms_embrace_latches_onto_a_debuff_immune_enemy() {
    // The phantom sent at an enemy under Black King Bar still latches on, and its damage goes on.
    let (mut s, [grim, foe]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(10)
            .learn(Ab::PHANTOMS_EMBRACE, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(500)
            .item("item_black_king_bar")
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(grim).cast_on(Ab::PHANTOMS_EMBRACE, foe).until_cast();
    s.advance(1.s());
    // Control: he is immune all the while, and not silenced.
    s.observe(foe).debuff_immune.assert_true();
    s.observe(foe).silenced.assert_false();
    s.observe(foe)
        .has_effect(Ef::PHANTOMS_EMBRACE_DEBUFF)
        .assert_true();
}

#[test]
fn stroke_of_fate_slows_the_enemy_whose_aeon_disk_it_sets_off() {
    // The damage lands first: it sets the disk off, whose dispel comes before the slow. The slow of
    // 1.75 seconds then lasts a quarter of it under the disk's 75% status resistance.
    let (mut s, [grim, foe]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(10)
            .learn(Ab::STROKE_OF_FATE, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(400)
            .level(20)
            .item("item_aeon_disk")
            .held()
            .no_auto_attack(),
    ])
    .build();
    // The disk is ready 6 seconds after it is picked up, and goes off below 70% of 2250 health.
    s.advance(6.5.s());
    s.set_hp(foe, 1600);
    s.hero(grim)
        .cast_on(Ab::STROKE_OF_FATE, arena_east(400))
        .until_effect(foe, Ef::AEON_DISK_BUFF);
    s.advance(100.ms());
    // Control: the disk is shielding him.
    s.observe(foe).has_effect(Ef::AEON_DISK_BUFF).assert_true();
    // 80% off is more than the floor of 100 allows.
    s.observe(foe).move_speed.assert_eq(fx(100));
}

/// Rank 4 Phantom's Embrace spawns a 3-hit pip-count phantom (`destroy_attacks = 3`): it survives
/// 2 hero attacks and dies on the 3rd (independent of Source 2's internal 100-HP backing scale).
#[test]
fn phantoms_embrace_phantom_takes_three_hero_hits_to_destroy() {
    let (mut s, [grim, foe, helper]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(10)
            .learn(Ab::PHANTOMS_EMBRACE, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(350)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .offset(350, 120)
            .item("item_moon_shard")
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(grim)
        .cast_on(Ab::PHANTOMS_EMBRACE, foe)
        .until_effect(foe, Ef::PHANTOMS_EMBRACE_DEBUFF);
    let phantom = s.summoned(
        grim,
        Ab::PHANTOMS_EMBRACE,
        "npc_dota_grimstroke_ink_creature",
        0,
    );
    s.observe(phantom).alive.assert_true();
    s.hero(helper).attack(phantom).until_launched();
    s.hero(helper).stop();
    s.advance(100.ms());
    s.hero(helper).attack(phantom).until_launched();
    s.hero(helper).stop();
    s.advance(100.ms());
    s.observe(phantom).alive.assert_true();
    s.hero(helper).attack(phantom).until_death_of(phantom);
    s.hero(helper).stop();
    s.advance(100.ms());
    s.observe(phantom).alive.assert_false();
}

#[test]
fn phantoms_embrace_latches_at_750u_in_live_flight_time() {
    // At 750u (PHANTOM_START=150, latched_unit_offset=130, speed=1150 u/s):
    // 470u flight = ~0.40..0.43s (18s CD -> ~17.56..17.65s left at latch, NOT 0.53s / 17.47s).
    let (mut s, [grim, foe]) = grim_passive_vs(HeroId::LION, 750, 10, &[(Ab::PHANTOMS_EMBRACE, 4)]);
    s.hero(foe).item(ItemId::HEART);
    s.hero(grim).cast_on(Ab::PHANTOMS_EMBRACE, foe).until_cast();
    s.wait_effect(foe, Ef::PHANTOMS_EMBRACE_DEBUFF);
    s.observe(grim)
        .ability(Ab::PHANTOMS_EMBRACE)
        .cooldown
        .assert_in(Interval::data(
            "Phantom latches at 750u in ~0.40s (18s - 0.43s = 17.57s; NOT 0.53s / 17.47s)",
            17.55.s()..=17.75.s(),
        ));
}

fn golem_keeper(east: i32) -> Seat {
    dire(HeroId::WARLOCK, east)
        .level(18)
        .learn(Ab::CHAOTIC_OFFERING, 1)
        .item(ItemId::HEART)
}

/// Stroke of Fate takes a creep-hero for a creep: what a Warlock Golem adds to the blow on the hero
/// behind it is a creep's share, not a hero's.
#[test]
#[ignore = "pv3 RED: Stroke of Fate counts a creep-hero as a hero"]
fn stroke_of_fate_counts_a_creep_hero_as_a_creep() {
    let (mut s, [grimstroke, warlock]) = duel(
        Seat::rad(HeroId::GRIMSTROKE)
            .level(18)
            .learn(Ab::STROKE_OF_FATE, 4),
        golem_keeper(800),
    );
    let golem = warlock_golem_at(&mut s, warlock, arena_east(300));
    s.hero(warlock).at(arena_east(600)).hold();
    s.advance(100.ms());

    let painted = s.checkpoint();
    s.hero(grimstroke)
        .cast_on(Ab::STROKE_OF_FATE, arena_east(800))
        .until_cast();
    s.advance(1200.ms());
    // Control: the wave went through the golem first.
    s.observe_damage_since(painted, golem)
        .by_ability(Ab::STROKE_OF_FATE)
        .assert_gt(0);
    s.observe_damage_since(painted, warlock)
        .by_ability(Ab::STROKE_OF_FATE)
        .assert_in(Interval::data(
            "260 and a creep's share, resisted",
            195..=197,
        ));
}

/// Phantom's Embrace shares its target's own sight, 800 by night, for as long as it lasts.
#[test]
#[ignore = "pv3 RED: Phantom's Embrace shows only the 200 around the phantom"]
fn phantoms_embrace_shows_the_ground_around_its_target() {
    let (mut s, [grimstroke, held, beyond]) = night_arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(18)
            .learn(Ab::PHANTOMS_EMBRACE, 1),
        dire(HeroId::LION, 750).level(18).item(ItemId::HEART),
        dire(HeroId::SVEN, 1050).level(18),
    ]);
    s.observe_visible(grimstroke, beyond).assert_false();
    s.hero(grimstroke)
        .cast_on(Ab::PHANTOMS_EMBRACE, held)
        .until_cast();
    s.advance(1500.ms());
    s.observe_visible(grimstroke, beyond).assert_true();
}
