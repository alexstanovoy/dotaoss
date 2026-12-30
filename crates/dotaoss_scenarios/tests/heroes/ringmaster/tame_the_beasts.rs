//! Section B: Q — Tame the Beasts (`ringmaster_tame_the_beasts` & early crack).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::{fx, rm_passive_vs_pudge};

#[test]
fn tame_the_beasts_rank_sweep_full_channel_damage_phased_fear_l10l_l15l_l20l_bkb_and_early_crack() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 90 / 105 / 120 / 135, CD = 16 / 14 / 12 / 10s, channel = 1.0s, crack = 0.2s, range = 700,
    // start_width = 450 -> end_width = 200 (+75 L10L TalentSlot::of::<0>()),
    // damage_min = 50 / 75 / 100 / 125 (+75 L20L TalentSlot::of::<4>()), max_multiplier = 4x -> full channel 200 / 300 / 400 / 500!
    // (Wait: probe exact full-channel R1..R4 damage: 4x damage_min = 200/300/400/500 vs KV damage_max 180/280/380/480!)
    // fear_duration_max = 0.6 / 0.8 / 1.0 / 1.2s, sets phased = true!
    for (rank, mana_cost, cd_s, raw_full) in [
        (1u8, 90, 16u64, 200),
        (2, 105, 14, 300),
        (3, 120, 12, 400),
        (4, 135, 10, 500),
    ] {
        let (mut s, [rm, pudge]) = rm_passive_vs_pudge(7, &[(Ab::TAME_THE_BEASTS, rank)], 350);
        s.hero(rm).set_vitals(None, Some(300));
        s.hero(pudge).item(ItemId::HEART);
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(rm)
            .cast_on(Ab::TAME_THE_BEASTS, arena_east(350))
            .until_cast();
        s.observe(rm).mana.assert_in(Interval::data(
            "300 - mana_cost + regen",
            (300 - mana_cost)..=(300 - mana_cost + 3),
        ));
        // Full 1.0s channel + 0.2s crack -> lands at t=1.2s; check at 1.3s!
        s.advance(1.3.s());
        s.observe(rm)
            .ability(Ab::TAME_THE_BEASTS)
            .cooldown
            .assert_in(Interval::data(
                "Tame the Beasts CD",
                Duration::from_secs(cd_s - 2)..=Duration::from_secs(cd_s),
            ));
        s.observe(pudge)
            .has_effect(Ef::RINGMASTER_WHIP_FEAR)
            .assert_true();
        s.observe(pudge).phased.assert_true();
        let exp = (raw_full * 73 + 50) / 100;
        s.observe_damage_since(m, pudge)
            .by_ability(Ab::TAME_THE_BEASTS)
            .assert_in(Interval::data(
                "Full channel Tame the Beasts post-27% MR",
                (exp - 2)..=(exp + 2),
            ));
    }

    // Early crack at 0.5s (`whip_damage` curve probe!), L10L (+75 radius), L15L (Debuff Immunity while channeling),
    // L20L (+75 min / +300 max -> 800 full!), basic dispel removes fear, BKB blocks fear & reduces Magical dmg!
    let (mut s2, [rm2, p2]) = rm_passive_vs_pudge(20, &[(Ab::TAME_THE_BEASTS, 4)], 350);
    s2.hero(rm2)
        .talent(TalentSlot::of::<0>()) // L10L +75 radius
        .talent(TalentSlot::of::<2>()) // L15L Debuff Immunity + 50% MR while channeling
        .talent(TalentSlot::of::<4>()); // L20L +75 min -> 200 * 4 = 800 full!
    s2.hero(p2).item(ItemId::HEART).item("item_black_king_bar");
    s2.advance(100.ms());

    // Early crack at 0.5s: while channeling, Ringmaster has Debuff Immunity from L15L!
    let m_early = s2.checkpoint();
    s2.hero(rm2)
        .cast_on(Ab::TAME_THE_BEASTS, arena_east(350))
        .until_cast();
    s2.advance(500.ms());
    s2.observe(rm2).debuff_immune.assert_true();
    s2.hero(rm2).cast(Ab::TAME_THE_BEASTS_CRACK).until_cast();
    s2.advance(300.ms());
    s2.observe(rm2).debuff_immune.assert_false();
    // Crack ordered 0.5s into the channel charges 15 or 16 ticks of channel time depending on frame
    // alignment: 200 * 4^(15/30) * 0.73 = 292 .. 200 * 4^(16/30) * 0.73 = 306 (live 306 in 5 runs here;
    // the same crack later in game time logged 306 and 293; dotaoss 292).
    s2.observe_damage_since(m_early, p2)
        .by_ability(Ab::TAME_THE_BEASTS)
        .assert_in(Interval::data(
            "Half-channel early crack L20L R4: 15..=16 channel ticks (+-1 frame)",
            292..=306,
        ));
    // Basic dispel removes Whip Fear cleanly!
    s2.hero(p2).dispel(false, false);
    s2.advance(100.ms());
    s2.observe(p2)
        .has_effect(Ef::RINGMASTER_WHIP_FEAR)
        .assert_false();

    // Full channel L20L (800 raw) vs BKB Pudge (0.73 * 0.40 = 0.292 -> 234 Magical; fear
    // control & movement are blocked while BKB is active!):
    s2.hero(p2).at(arena_east(350)).hold();
    s2.hero(rm2).refresh_hero(true, true);
    s2.hero(p2).use_item("item_black_king_bar").until_cast();
    s2.advance(100.ms());
    let m_bkb = s2.checkpoint();
    s2.hero(rm2)
        .cast_on(Ab::TAME_THE_BEASTS, arena_east(350))
        .until_cast();
    s2.advance(1.3.s());
    s2.observe_damage_since(m_bkb, p2)
        .by_ability(Ab::TAME_THE_BEASTS)
        .assert_in(Interval::data(
            "L20L R4 full channel through BKB = 234",
            228..=240,
        ));
    s2.observe(p2).silenced.assert_false();
    s2.observe(p2).muted.assert_false();
    s2.observe(p2).disarmed.assert_false();
    s2.observe(p2).pos.assert_eq(arena_east(350));
}

#[test]
fn ringmaster_impalement_during_tp_scroll_completes_tp() {
    let (mut s, [rm, _pudge]) = rm_passive_vs_pudge(7, &[(Ab::IMPALEMENT_ARTS, 4)], 450);
    s.hero(rm)
        .item("item_tpscroll")
        .refresh_hero(true, true)
        .set_vitals(None, Some(300));
    s.advance(100.ms());

    s.hero(rm).use_item_on(
        "item_tpscroll",
        dotaoss_scenarios::helpers::fountain(Team::Radiant),
    );
    s.advance(0.6.s());
    s.observe(rm).pos.assert_eq(ARENA_WEST);
    s.observe(rm)
        .mana
        .assert_in(Interval::data("TP Scroll spent 75 mana", 225..=229));

    s.hero(rm)
        .try_cast_on(Ab::IMPALEMENT_ARTS, arena_east(450))
        .allow_rejected();
    s.advance(3.2.s());
    s.observe(rm).pos.assert_outside(ARENA_WEST, fx(1000));
}

#[test]
fn tame_the_beasts_whip_lands_a_fifth_of_a_second_after_the_channel() {
    // KV: `AbilityChannelTime` 1, `crack_duration` 0.2.
    let (mut s, [rm, pudge]) = rm_passive_vs_pudge(12, &[(Ab::TAME_THE_BEASTS, 4)], 350);
    s.hero(pudge).item(ItemId::HEART);
    s.advance(100.ms());
    s.hero(rm)
        .cast_on(Ab::TAME_THE_BEASTS, arena_east(350))
        .until_cast();
    s.advance(1.1.s());
    s.observe(pudge)
        .has_effect(Ef::RINGMASTER_WHIP_FEAR)
        .assert_false();
    // Control: it lands.
    s.advance(200.ms());
    s.observe(pudge)
        .has_effect(Ef::RINGMASTER_WHIP_FEAR)
        .assert_true();
}

#[test]
fn tame_the_beasts_l15l_debuff_immunity_takes_magic_damage_at_50_pct_mr() {
    // Live Dota 7029: Ringmaster's L15L talent grants Debuff Immunity + 50% magic resistance
    // while channeling Tame the Beasts — NOT 100% magic immunity!
    // L25 Ringmaster (~38.9% base MR -> ~69.4% MR with +50% multiplicative MR):
    //   - Control (not channeling): Dagon 5 (800 Magical) deals ~489 damage.
    //   - Channeling with L15L: Dagon 5 deals ~245 damage (800 * 0.3056), NOT 0!
    let (mut s, [rm, lion]) = TestServer::arena([
        Seat::rad(HeroId::RINGMASTER)
            .level(25)
            .learn(Ab::TAME_THE_BEASTS, 4)
            .talent(TalentSlot::of::<2>())
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .east(400)
            .level(10)
            .item(ItemId::DAGON_5)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: idle Ringmaster takes ~489 Magical damage from Dagon 5.
    let m_ctrl = s.checkpoint();
    s.hero(lion).use_item_on(ItemId::DAGON_5, rm).until_cast();
    s.advance(200.ms());
    s.observe_damage_since(m_ctrl, rm)
        .by_item(ItemId::DAGON_5)
        .assert_in(Interval::data(
            "Control: idle L25 Ringmaster Dagon 5 damage (~489)",
            480..=505,
        ));

    // Channeling Tame the Beasts with L15L: debuff immune AND takes ~245 Magical damage (50% MR).
    s.hero(rm).refresh_hero(true, true);
    s.hero(lion).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(rm)
        .cast_on(Ab::TAME_THE_BEASTS, arena_east(400))
        .until_cast();
    s.advance(200.ms());
    s.observe(rm).debuff_immune.assert_true();
    let m_chan = s.checkpoint();
    s.hero(lion).use_item_on(ItemId::DAGON_5, rm).until_cast();
    s.advance(200.ms());
    s.observe_damage_since(m_chan, rm)
        .by_item(ItemId::DAGON_5)
        .assert_in(Interval::data(
            "L15L channeling Ringmaster takes Dagon 5 at +50% MR (~245, not 0)",
            235..=255,
        ));
}

#[test]
fn tame_the_beasts_lands_whip_when_ringmaster_dies_mid_channel() {
    let (mut s, [rm, lion]) = TestServer::arena([
        Seat::rad(HeroId::RINGMASTER)
            .level(12)
            .learn(Ab::TAME_THE_BEASTS, 4),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(10)
            .items([ItemId::DAGON_5, ItemId::HEART]),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    // 1. Dying during channel via Suicide still lands the queued whip crack after 0.2s.
    let m = s.checkpoint();
    s.hero(rm)
        .cast_on(Ab::TAME_THE_BEASTS, arena_east(350))
        .until_cast();
    s.advance(400.ms());
    s.hero(rm).suicide();
    s.advance(100.ms());
    s.observe(rm).alive.assert_false();
    s.advance(400.ms());
    s.observe(lion)
        .has_effect(Ef::RINGMASTER_WHIP_FEAR)
        .assert_true();
    s.observe_damage_since(m, lion)
        .by_ability(Ab::TAME_THE_BEASTS)
        .assert_in(Interval::data(
            "whip still lands after Ringmaster dies mid-channel",
            100..=500,
        ));

    // 2. Dying to enemy burst during the 0.2s crack delay still lands the whip.
    s.hero(rm).respawn().at(ARENA_WEST).refresh_hero(true, true);
    s.hero(lion)
        .dispel(true, false)
        .at(arena_east(350))
        .face_toward(ARENA_WEST)
        .hold()
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(rm).set_vitals(Some(10), None);
    let m2 = s.checkpoint();
    s.hero(rm)
        .cast_on(Ab::TAME_THE_BEASTS, arena_east(350))
        .until_cast();
    s.advance(400.ms());
    s.hero(rm).stop();
    s.advance(50.ms());
    s.hero(lion).use_item_on(ItemId::DAGON_5, rm).until_cast();
    s.observe(rm).alive.assert_false();
    s.observe(lion)
        .has_effect(Ef::RINGMASTER_WHIP_FEAR)
        .assert_false();
    s.advance(300.ms());
    s.observe(lion)
        .has_effect(Ef::RINGMASTER_WHIP_FEAR)
        .assert_true();
    s.observe_damage_since(m2, lion)
        .by_ability(Ab::TAME_THE_BEASTS)
        .assert_in(Interval::data(
            "whip still lands when Ringmaster dies during 0.2s crack delay",
            100..=500,
        ));
}
