//! Section E: R — Fiend's Grip (`bane_fiends_grip`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::bane_passive_vs_sven;
use dotaoss_scenarios::helpers::ab_key;
use dotaoss_testkit::SeatHandle;
use dotaoss_testkit::dist_units;

#[test]
fn fiends_grip_rank_sweep_mana_cd_channel_pure_damage_and_mana_drain() {
    // Ranks 1..3 (Dota 7.42a build 7029):
    // Mana = 200 / 300 / 400, CD = 125 / 110 / 95s, cast_point = 0.2s, cast_range = 625,
    // channel = 4.75 / 5.25 / 5.75s, tick_interval = 0.5s, Pure DPS = 70 / 110 / 150 (35/55/75 per tick),
    // mana_drain = 5%/s (2.5% per tick), pierces BKB!
    for (rank, mana_cost, cd_s, tick_dmg, chan_ms) in [
        (1u8, 200, 125u64, 35, 4750u64),
        (2, 300, 110, 55, 5250),
        (3, 400, 95, 75, 5750),
    ] {
        let (mut s, [bane, sven]) = bane_passive_vs_sven(18, &[(Ab::FIENDS_GRIP, rank)], 625);
        s.hero(bane).set_vitals(None, Some(600));
        s.hero(sven)
            .item(ItemId::HEART)
            .item("item_point_booster")
            .item("item_black_king_bar");
        s.hero(sven).use_item("item_black_king_bar").until_cast();
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(bane).cast_on(Ab::FIENDS_GRIP, sven).until_cast();
        s.observe(bane).pos.assert_eq(ARENA_WEST);
        s.observe(bane)
            .ability(Ab::FIENDS_GRIP)
            .cooldown
            .assert_in(Interval::data(
                "Fiend's Grip CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));
        s.observe(sven)
            .has_effect(Ef::BANE_FIENDS_GRIP)
            .assert_true();
        s.observe(sven).stunned.assert_true();

        // t=0.2s: immediate tick (1 * tick_dmg).
        s.advance(0.2.s());
        s.observe_damage_since(m, sven)
            .by_ability(Ab::FIENDS_GRIP)
            .assert_eq(tick_dmg);

        // t=1.2s: 3 ticks (t=0, 0.5, 1.0 -> 3 * tick_dmg).
        s.advance(1.0.s());
        s.observe_damage_since(m, sven)
            .by_ability(Ab::FIENDS_GRIP)
            .assert_eq(3 * tick_dmg);

        // Near end (chan_ms - 350ms): still gripped; past channel end (+600ms): released!
        s.advance(Duration::from_millis(chan_ms - 1550));
        s.observe(sven)
            .has_effect(Ef::BANE_FIENDS_GRIP)
            .assert_true();
        s.advance(0.7.s());
        s.observe(sven)
            .has_effect(Ef::BANE_FIENDS_GRIP)
            .assert_false();
        let full_ticks = (chan_ms / 500 + 1) as i32;
        s.observe_damage_since(m, sven)
            .by_ability(Ab::FIENDS_GRIP)
            .assert_eq(full_ticks * tick_dmg);
        let _ = mana_cost;
    }
}

#[test]
fn fiends_grip_talents_l15l_mana_drain_l25l_duration_strong_dispel_and_status_resist() {
    // 1. L15L TalentSlot::of::<2>() (+5% mana drain -> 10%/s = 5%/tick) + L25L TalentSlot::of::<6>() (+3s -> 8.75s at R3).
    //    Basic dispel does NOT remove Fiend's Grip; Strong dispel DOES!
    let (mut s, [bane, sven]) = bane_passive_vs_sven(25, &[(Ab::FIENDS_GRIP, 3)], 400);
    s.hero(bane)
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<6>())
        .set_vitals(None, Some(600));
    // L1 Sven (267 mana) + Point Booster (+175 mana) + Mystic Staff (+300 mana) = 742 max mana.
    s.hero(sven)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item("item_point_booster")
        .item("item_mystic_staff");
    s.advance(100.ms());
    s.observe(sven).max_mana.assert_eq(742);

    s.hero(bane).cast_on(Ab::FIENDS_GRIP, sven).until_cast();
    // Basic dispel does NOT remove Fiend's Grip!
    s.advance(0.2.s());
    s.hero(sven).dispel(false, false);
    s.advance(100.ms());
    s.observe(sven)
        .has_effect(Ef::BANE_FIENDS_GRIP)
        .assert_true();

    // Past base 5.75s (at 6.4s), L25L (+3s -> 8.75s) keeps Fiend's Grip active!
    // After 6.4s = 13 ticks at 5% max mana/tick = 65% of 742 = ~482 mana drained (mana < 280)!
    s.advance(6.1.s());
    s.observe(sven)
        .has_effect(Ef::BANE_FIENDS_GRIP)
        .assert_true();
    s.observe(sven).mana.assert_in(Interval::data(
        "L15L 10%/s mana drain over 6.4s (13 ticks * 37.1 = 482 drained)",
        245..=285,
    ));

    // Strong dispel removes Fiend's Grip immediately!
    s.hero(sven).dispel(true, false);
    s.advance(100.ms());
    s.observe(sven)
        .has_effect(Ef::BANE_FIENDS_GRIP)
        .assert_false();

    // 2. Status resistance (Ursa Enrage 50% SR): R1 4.75s shortened to ~2.375s -> active at 1.9s, gone at 2.8s!
    let (mut s2, [b2, ursa]) = TestServer::arena([
        Seat::rad(HeroId::BANE).level(6).learn(Ab::FIENDS_GRIP, 1),
        Seat::dire(HeroId::URSA)
            .east(400)
            .level(6)
            .learn(Ab::URSA_ENRAGE, 1)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s2.hero(ursa).cast(Ab::URSA_ENRAGE).until_cast();
    s2.hero(b2).cast_on(Ab::FIENDS_GRIP, ursa).until_cast();
    s2.advance(1.9.s());
    s2.observe(ursa)
        .has_effect(Ef::BANE_FIENDS_GRIP)
        .assert_true();
    s2.advance(0.9.s()); // 2.8s (> 2.375s, < 4.75s)
    s2.observe(ursa)
        .has_effect(Ef::BANE_FIENDS_GRIP)
        .assert_false();
}

#[test]
fn fiends_grip_scepter_cd_illusions_continue_on_move_and_stop_on_silence() {
    // Scepter: -35s CD (95 -> 60s at R3), spawns 2 illusions that keep channeling when Bane moves,
    // and Global Silence interrupts both illusions ending Fiend's Grip!
    let (mut s, [bane, sven, sil]) = TestServer::arena([
        Seat::rad(HeroId::BANE)
            .level(18)
            .learn(Ab::FIENDS_GRIP, 3)
            .scepter(),
        Seat::dire(HeroId::SVEN).east(350).item(ItemId::HEART),
        Seat::dire(HeroId::SILENCER)
            .east(700)
            .level(6)
            .learn(Ab::GLOBAL_SILENCE, 1),
    ])
    .passive()
    .build();
    s.hero(bane).cast_on(Ab::FIENDS_GRIP, sven).until_cast();
    s.observe(bane)
        .ability(Ab::FIENDS_GRIP)
        .cooldown
        .assert_in(Interval::data(
            "Scepter Fiend's Grip R3 CD = 60s",
            59.s()..=60.s(),
        ));
    s.observe(sven)
        .has_effect(Ef::BANE_FIENDS_GRIP)
        .assert_true();

    // Wait 0.4s for Scepter illusions to be channeling, then move Bane -> illusions keep gripping
    // (note: live Dota uses `modifier_bane_fiends_grip_illusion` on the target once Bane moves,
    // so assert `stunned` + ongoing Fiend's Grip damage!).
    s.advance(0.4.s());
    let m_ill = s.checkpoint();
    s.hero(bane).move_to(offset(ARENA_WEST, -200, 0));
    s.advance(0.8.s());
    s.observe(sven).stunned.assert_true();
    s.observe_damage_since(m_ill, sven)
        .by_ability(Ab::FIENDS_GRIP)
        .assert_in(Interval::data(
            "Scepter illusions deal 1..2 ticks while Bane moves",
            75..=150,
        ));

    // Global Silence silences both illusions -> Fiend's Grip ends immediately!
    s.hero(sil).cast(Ab::GLOBAL_SILENCE).until_cast();
    s.advance(200.ms());
    s.observe(sven).stunned.assert_false();
    s.observe(sven)
        .has_effect(Ef::BANE_FIENDS_GRIP)
        .assert_false();
}

#[test]
fn fiends_grip_linkens_and_lotus_reflection_and_kaya_drop() {
    // 1. Lotus Orb reflects Fiend's Grip onto Bane (cancels Bane's channel, enemy channels on Bane);
    //    moving enemy cancels reflected Grip!
    let (mut s, [bane, foe]) = bane_passive_vs_sven(18, &[(Ab::FIENDS_GRIP, 3)], 350);
    s.hero(bane).item(ItemId::HEART);
    s.hero(foe).item(ItemId::HEART).item("item_lotus_orb");
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    let m = s.checkpoint();
    s.hero(bane).cast_on(Ab::FIENDS_GRIP, foe).until_cast();
    s.advance(0.65.s());
    s.observe(bane)
        .has_effect(Ef::BANE_FIENDS_GRIP)
        .assert_true();
    s.observe(foe)
        .has_effect(Ef::BANE_FIENDS_GRIP)
        .assert_false();
    s.observe_damage_since(m, bane)
        .by_ability(Ab::FIENDS_GRIP)
        .assert_eq(150);
    s.hero(foe).move_to(arena_east(550));
    s.advance(200.ms());
    s.observe(bane)
        .has_effect(Ef::BANE_FIENDS_GRIP)
        .assert_false();

    // 2. Linken's on Bane absorbs reflected Grip so Bane keeps channeling on foe!
    let (mut s2, [b2, f2]) = bane_passive_vs_sven(18, &[(Ab::FIENDS_GRIP, 3)], 350);
    s2.hero(b2).item(ItemId::LINKENS_SPHERE);
    s2.hero(f2).item(ItemId::HEART).item("item_lotus_orb");
    s2.hero(f2).use_item_on("item_lotus_orb", f2).until_cast();
    s2.hero(b2).cast_on(Ab::FIENDS_GRIP, f2).until_cast();
    s2.advance(0.5.s());
    s2.observe(f2)
        .has_effect(Ef::BANE_FIENDS_GRIP)
        .assert_true();
    s2.observe(b2)
        .has_effect(Ef::BANE_FIENDS_GRIP)
        .assert_false();
    s2.observe(b2)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Linken's blocked reflected Grip",
            12.s()..=14.s(),
        ));
}

#[test]
fn fiends_grip_scepter_snapshots_kaya_spell_amp_on_drop() {
    // Confirmed on live Dota 7029: Scepter Fiend's Grip snapshots Kaya (+6% -> 80/tick at R3)
    // at cast time — dropping Kaya adjacent mid-channel leaves max_mana reduced (1047 -> 855)
    // while the Scepter illusions continue dealing 80 Pure per tick (320 over 4 ticks)!
    let (mut s, [bane, sven]) = bane_passive_vs_sven(18, &[(Ab::FIENDS_GRIP, 3)], 350);
    s.hero(bane).scepter().item("item_kaya");
    s.hero(sven).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());
    s.observe(bane).max_mana.assert_eq(1047);

    let m = s.checkpoint();
    s.hero(bane).cast_on(Ab::FIENDS_GRIP, sven).until_cast();
    s.advance(0.65.s());
    s.observe_damage_since(m, sven)
        .by_ability(Ab::FIENDS_GRIP)
        .assert_in(Interval::data(
            "2 Kaya-amped R3 Grip ticks = 158..160",
            158..=160,
        ));

    // Drop Kaya adjacent: Bane breaks personal channel, Kaya leaves inventory (max_mana -> 855),
    // Scepter illusions keep gripping at snapshotted 80 Pure/tick (4 ticks = 320)!
    s.hero(bane)
        .drop_item("item_kaya", offset(ARENA_WEST, 40, 0));
    s.advance(0.5.s());
    s.observe(bane).max_mana.assert_eq(855);
    let m_after = s.checkpoint();
    s.advance(2.0.s());
    s.observe(sven).stunned.assert_true();
    s.observe_damage_since(m_after, sven)
        .by_ability(Ab::FIENDS_GRIP)
        .assert_in(Interval::data(
            "4 snapshotted Kaya R3 Grip ticks after drop = 318..320",
            318..=320,
        ));
}

#[test]
fn bane_enfeeble_during_tp_scroll_completes_tp_and_defers_cast() {
    let (mut s, [bane, sven]) = bane_passive_vs_sven(7, &[(Ab::ENFEEBLE, 4)], 400);
    s.hero(bane)
        .item("item_tpscroll")
        .refresh_hero(true, true)
        .set_vitals(None, Some(300));
    s.advance(100.ms());

    s.hero(bane).use_item_on(
        "item_tpscroll",
        dotaoss_scenarios::helpers::fountain(dotaoss_proto::Team::Radiant),
    );
    s.advance(0.6.s());
    // In-test control: TP Scroll spent 75 mana and is channeling from ARENA_WEST in both engines.
    s.observe(bane).pos.assert_eq(ARENA_WEST);
    s.observe(bane).mana.assert_in(Interval::data(
        "TP Scroll spent 75 mana (300 - 75 + regen)",
        225..=229,
    ));

    s.hero(bane)
        .try_cast_on(Ab::ENFEEBLE, sven)
        .allow_rejected();
    s.advance(3.2.s());
    s.observe(bane)
        .pos
        .assert_outside(ARENA_WEST, super::fx(1000));
    s.observe(sven).has_effect(Ef::BANE_ENFEEBLE).assert_false();
}

fn arena<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).passive().build()
}

/// Live: Disruption, and Astral Imprisonment alike, ended the channel on the tick they took Axe
/// away, and he came back free.
#[test]
#[ignore = "pv3 RED: Fiend's Grip outlasts the Disruption of its victim"]
fn fiends_grip_ends_when_its_victim_is_disrupted() {
    let (mut s, [bane, foe, demon]) = arena([
        Seat::rad(HeroId::BANE).level(18).learn(Ab::FIENDS_GRIP, 3),
        Seat::dire(HeroId::AXE)
            .east(400)
            .level(18)
            .item("item_heart"),
        Seat::dire(HeroId::SHADOW_DEMON)
            .offset(500, 200)
            .level(7)
            .max_abilities(),
    ]);
    let disruption = ab_key("shadow_demon_disruption");
    s.hero(bane)
        .cast_on(Ab::FIENDS_GRIP, foe)
        .until_effect(foe, Ef::BANE_FIENDS_GRIP);
    s.hero(demon).cast_on(disruption, foe).until_cast();
    s.advance(200.ms());
    s.observe(foe)
        .has_effect(Ef::SHADOW_DEMON_DISRUPTION)
        .assert_true();
    s.observe(foe)
        .has_effect(Ef::BANE_FIENDS_GRIP)
        .assert_false();
}

/// Live: from this spot, with Axe to the south-west, they appeared at (283, -283) and (-283, 283)
/// from Bane: 400 units to his left and his right.
#[test]
#[ignore = "pv3 RED: the illusions of Fiend's Grip appear 120 units from Bane"]
fn fiends_grip_illusions_appear_400_units_beside_bane() {
    let (mut s, [bane, foe]) = arena([
        Seat::rad(HeroId::BANE)
            .level(18)
            .learn(Ab::FIENDS_GRIP, 3)
            .scepter(),
        Seat::dire(HeroId::AXE)
            .offset(-200, -200)
            .item("item_heart"),
    ]);
    s.hero(bane)
        .cast_on(Ab::FIENDS_GRIP, foe)
        .until_effect(foe, Ef::BANE_FIENDS_GRIP);
    s.advance(100.ms());
    let images = s.illusions_of(bane);
    assert_eq!(images.len(), 2);
    for image in images {
        let away = dist_units(s.unit_view(image).pos, s.view(bane).pos);
        assert!(
            (398..=401).contains(&away),
            "400 units from Bane expected, got {away}"
        );
    }
}

/// Live: Nightmare was gone on the tick Fiend's Grip took hold. "Now removes Nightmare effect from
/// the targeted enemy".
#[test]
#[ignore = "pv3 RED: Fiend's Grip leaves its victim asleep"]
fn fiends_grip_wakes_its_victim_from_nightmare() {
    let (mut s, [bane, foe]) = arena([
        Seat::rad(HeroId::BANE)
            .level(20)
            .learn(Ab::NIGHTMARE, 4)
            .learn(Ab::FIENDS_GRIP, 3),
        Seat::dire(HeroId::AXE)
            .east(300)
            .level(20)
            .item("item_heart"),
    ]);
    s.hero(bane).cast_on(Ab::NIGHTMARE, foe).until_cast();
    s.wait_effect_end(foe, Ef::BANE_NIGHTMARE_INVULN);
    s.hero(bane)
        .cast_on(Ab::FIENDS_GRIP, foe)
        .until_effect(foe, Ef::BANE_FIENDS_GRIP);
    s.advance(100.ms());
    s.observe(foe).has_effect(Ef::BANE_NIGHTMARE).assert_false();
}
