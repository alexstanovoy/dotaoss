//! Icarus Dive (Q) + Stop sub-ability tests for Phoenix:
//! - Ranks 1..=4 CD (40/35/30/25s), 15% current HP cost & 2 HP non-lethal floor,
//!   burn timeline (`t=1.05s`, `2.55s`, `4.55s`, 20/40/60/80 DPS), MS slow (10/15/20/25% + L10R +25%),
//!   L25L (+1000 dash length), Stop preserves remaining CD, Kaya drop check,
//!   basic dispel, BKB blocks slow & reduces burn, Root disables cast, Stun cancels mid-dive, silence.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

use dotaoss_scenarios::helpers::fx;

#[test]
fn icarus_dive_ranks_1_to_4_hp_cost_1hp_floor_burn_timeline_slow_l10r_l25l_stop_and_kaya() {
    let (mut s, [phoenix, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX).level(25).passive(),
        Seat::dire(HeroId::PUDGE)
            .east(180)
            .level(15)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .build();

    // L25 Phoenix max_hp=2240; 15% current HP cost = 336 -> ~1904 HP after cast.
    // L15 Pudge base MS = 280, MR ~29.2% (0.708 mult).
    // Ranks 1..=4: CD 40/35/30/25s, slow 10/15/20/25% (252/238/224/210), DPS 20/40/60/80
    // (4s total raw 80/160/240/320 -> ~57/113/170/227).
    // Live 7029 lands 19 or 20 of the 0.2s burn ticks in the 4.0s burn (float timer
    // accumulation, seen with and without the Stop): totals are 19 or 20 ticks of 3/6/9/12.
    for (cd_secs, exp_ms, total_lo, total_hi) in [
        (40u64, 252, 57, 60),
        (35, 238, 114, 120),
        (30, 224, 171, 180),
        (25, 210, 228, 240),
    ] {
        s.hero(phoenix)
            .learn(Ab::ICARUS_DIVE, 1)
            .at(ARENA_WEST)
            .hold()
            .refresh_hero(true, true);
        let m = s.checkpoint();
        s.hero(phoenix)
            .cast_on(Ab::ICARUS_DIVE, arena_east(600))
            .until_cast();
        s.advance(450.ms());
        s.observe(phoenix).hp.assert_in(Interval::data(
            "Icarus Dive pays 15% current HP (2240 -> ~1904)",
            1895..=1925,
        ));
        // Stop early (0-CD sub-ability -> use advance + effect check) -> Dive retains remaining CD.
        s.hero(phoenix).cast(Ab::ICARUS_DIVE_STOP);
        s.advance(100.ms());
        s.observe(phoenix)
            .has_effect(Ef::ICARUS_DIVE)
            .assert_false();
        s.observe(phoenix)
            .ability(Ab::ICARUS_DIVE)
            .cooldown
            .assert_in(Interval::data(
                "Icarus Dive CD preserved after Stop",
                (cd_secs * 1000 - 900).ms()..=(cd_secs * 1000 - 200).ms(),
            ));
        s.observe(foe)
            .has_effect(Ef::ICARUS_DIVE_BURN)
            .assert_true();
        s.observe(foe).move_speed.assert_eq(fx(exp_ms));
        s.advance(4.2.s());
        s.observe(foe)
            .has_effect(Ef::ICARUS_DIVE_BURN)
            .assert_false();
        s.observe_damage_since(m, foe)
            .by_ability(Ab::ICARUS_DIVE)
            .assert_in(Interval::data(
                "Icarus Dive 4s total burn",
                total_lo..=total_hi,
            ));
    }

    // Timeline mid-beat reads at R4 (80 raw DPS -> ~56.6/s) + L10R (+25% slow -> 50% -> 140 MS).
    s.hero(phoenix)
        .talent(TalentSlot::of::<1>())
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true);
    let m_tl = s.checkpoint();
    s.hero(phoenix)
        .cast_on(Ab::ICARUS_DIVE, arena_east(600))
        .until_effect(foe, Ef::ICARUS_DIVE_BURN);
    s.advance(100.ms());
    s.hero(phoenix).cast(Ab::ICARUS_DIVE_STOP);
    s.advance(100.ms());
    s.observe(foe).move_speed.assert_eq(fx(140));
    s.advance(1.0.s());
    s.observe_damage_since(m_tl, foe)
        .by_ability(Ab::ICARUS_DIVE)
        .assert_in(Interval::data(
            "R4 Icarus Dive burn at ~1.2s: 5-6 ticks of 12 (live 60 and 72)",
            60..=72,
        ));
    s.advance(1.4.s());
    s.observe_damage_since(m_tl, foe)
        .by_ability(Ab::ICARUS_DIVE)
        .assert_in(Interval::data(
            "R4 Icarus Dive burn at ~2.6s: 12-13 ticks of 12 (live 144 and 156)",
            144..=156,
        ));
    s.advance(2.0.s());
    s.observe(foe)
        .has_effect(Ef::ICARUS_DIVE_BURN)
        .assert_false();
    s.observe_damage_since(m_tl, foe)
        .by_ability(Ab::ICARUS_DIVE)
        .assert_in(Interval::data(
            "R4 Icarus Dive full burn: 19 or 20 ticks of 12 (live 228 and 240)",
            228..=240,
        ));

    // Self-HP cost at 2 HP floor is non-lethal (Phoenix stays alive >= 1 HP).
    s.hero(phoenix)
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true)
        .set_vitals(Some(2), None);
    s.hero(phoenix)
        .cast_on(Ab::ICARUS_DIVE, arena_east(600))
        .until_cast();
    s.advance(200.ms());
    s.hero(phoenix).cast(Ab::ICARUS_DIVE_STOP);
    s.advance(100.ms());
    s.observe(phoenix).alive.assert_true();

    // L25L (+1000 dash length: 1400 -> 2400): aim east at 600u (directional); bare 1400 misses 1850u, L25L hits!
    // (Casting past 1400u without walking is pinned by `icarus_dive_far_point_casts_immediately_without_walking`.)
    s.dispel(foe, false, false);
    s.hero(foe).at(arena_east(1850)).hold();
    s.hero(phoenix)
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true);
    s.hero(phoenix)
        .cast_on(Ab::ICARUS_DIVE, arena_east(600))
        .until_cast();
    s.advance(2.2.s());
    s.observe(foe)
        .has_effect(Ef::ICARUS_DIVE_BURN)
        .assert_false();

    s.hero(phoenix)
        .talent(TalentSlot::of::<6>())
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true);
    s.hero(phoenix)
        .cast_on(Ab::ICARUS_DIVE, arena_east(600))
        .until_effect(foe, Ef::ICARUS_DIVE_BURN);
    s.observe(foe)
        .has_effect(Ef::ICARUS_DIVE_BURN)
        .assert_true();
    s.advance(100.ms());
    s.hero(phoenix).cast(Ab::ICARUS_DIVE_STOP);
    s.advance(100.ms());

    // Kaya (+8% spell amp) dropped right after burn applies -> dynamic spell amp on remaining ticks!
    s.dispel(foe, false, false);
    s.hero(foe).at(arena_east(180)).hold();
    s.hero(phoenix)
        .at(ARENA_WEST)
        .hold()
        .item(ItemId::KAYA)
        .refresh_hero(true, true);
    let m_kaya = s.checkpoint();
    s.hero(phoenix)
        .cast_on(Ab::ICARUS_DIVE, arena_east(600))
        .until_effect(foe, Ef::ICARUS_DIVE_BURN);
    s.advance(100.ms());
    s.hero(phoenix).cast(Ab::ICARUS_DIVE_STOP);
    s.advance(100.ms());
    s.hero(phoenix)
        .at(ARENA_WEST)
        .hold()
        .drop_item(ItemId::KAYA, arena_offset(0, 60));
    s.advance(4.5.s());
    s.observe_damage_since(m_kaya, foe)
        .by_ability(Ab::ICARUS_DIVE)
        .assert_in(Interval::data("Icarus Dive Kaya drop check", 212..=248));
}

#[test]
fn icarus_dive_dispel_bkb_root_and_stun_cancel() {
    let (mut s, [phoenix, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(10)
            .learn(Ab::ICARUS_DIVE, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(180)
            .level(10)
            .item("item_black_king_bar")
            .passive(),
    ])
    .build();

    // 1. Basic dispel removes Icarus Dive burn.
    s.hero(phoenix)
        .cast_on(Ab::ICARUS_DIVE, arena_east(600))
        .until_effect(foe, Ef::ICARUS_DIVE_BURN);
    s.advance(100.ms());
    s.hero(phoenix).cast(Ab::ICARUS_DIVE_STOP);
    s.advance(100.ms());
    s.dispel(foe, false, false);
    s.observe(foe)
        .has_effect(Ef::ICARUS_DIVE_BURN)
        .assert_false();

    // 2. BKB blocks Icarus Dive slow and reduces Magical burn by 60%.
    s.hero(phoenix)
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(phoenix)
        .cast_on(Ab::ICARUS_DIVE, arena_east(600))
        .until_cast();
    s.advance(450.ms());
    s.hero(phoenix).cast(Ab::ICARUS_DIVE_STOP);
    s.advance(100.ms());
    s.observe(foe).move_speed.assert_eq(fx(280));
    s.advance(4.2.s());
    // 320 * 0.72 * 0.40 = ~92.
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::ICARUS_DIVE)
        .assert_in(Interval::data("Icarus Dive burn vs BKB (~92)", 82..=106));

    // 3. Stun cancels Icarus Dive mid-flight (clears ICARUS_DIVE).
    s.hero(phoenix)
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true);
    s.hero(phoenix)
        .cast_on(Ab::ICARUS_DIVE, arena_east(600))
        .until_effect(phoenix, Ef::ICARUS_DIVE);
    s.advance(250.ms());
    s.hero(phoenix).stun_self(1.s());
    s.advance(100.ms());
    s.observe(phoenix)
        .has_effect(Ef::ICARUS_DIVE)
        .assert_false();
    s.advance(1.1.s());

    // 4. Root prevents casting Icarus Dive (`ROOT_DISABLES`; put hard check last!).
    s.hero(phoenix)
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true)
        .root_self(3.s());
    s.hero(phoenix)
        .try_cast_on(Ab::ICARUS_DIVE, arena_east(600))
        .expect_any_rejected();
}

#[test]
fn icarus_dive_far_point_casts_immediately_without_walking() {
    let (mut s, [phoenix, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(7)
            .learn(Ab::ICARUS_DIVE, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE).east(1850).level(15).passive(),
    ])
    .build();

    // Control: aiming east at 600u (within 1400u) dives from ARENA_WEST and misses foe at 1850u in both.
    s.hero(phoenix)
        .cast_on(Ab::ICARUS_DIVE, arena_east(600))
        .until_cast();
    s.advance(2.2.s());
    s.observe(foe)
        .has_effect(Ef::ICARUS_DIVE_BURN)
        .assert_false();

    // Aiming at 1850u casts immediately from ARENA_WEST and misses 1850u (false): Phoenix does not
    // walk ~450u east first.
    s.hero(phoenix)
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true);
    s.hero(phoenix)
        .cast_on(Ab::ICARUS_DIVE, arena_east(1850))
        .until_cast();
    s.advance(2.2.s());
    s.observe(foe)
        .has_effect(Ef::ICARUS_DIVE_BURN)
        .assert_false();
}

#[test]
fn icarus_dive_silenced_cast_rejected() {
    let (mut s, [phoenix, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(7)
            .learn(Ab::ICARUS_DIVE, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .item("item_orchid")
            .passive(),
    ])
    .build();

    // Control: unsilenced, the same order is taken in both engines.
    s.hero(phoenix)
        .cast_on(Ab::ICARUS_DIVE, arena_east(600))
        .until_effect(phoenix, Ef::ICARUS_DIVE);
    s.wait_effect_end(phoenix, Ef::ICARUS_DIVE);
    s.hero(phoenix)
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true);
    s.observe(phoenix)
        .ability(Ab::ICARUS_DIVE)
        .cooldown
        .assert_eq(0.s());
    s.hero(foe).use_item_on("item_orchid", phoenix).until_cast();
    s.observe(phoenix).silenced.assert_true();
    s.hero(phoenix)
        .try_cast_on(Ab::ICARUS_DIVE, arena_east(600))
        .expect_any_rejected();
}

/// Mid-Icarus Dive disables: Root allows the dive to keep flying, while Cyclone cancels it.
#[test]
fn icarus_dive_mid_flight_root_keeps_flying_and_cyclone_cancels() {
    let (mut s, [phoenix, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(10)
            .learn(Ab::ICARUS_DIVE, 4)
            .passive(),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(7)
            .item(ItemId::CYCLONE)
            .passive(),
    ])
    .build();
    s.advance(100.ms());

    // 1. Root mid-dive does NOT cancel Icarus Dive.
    s.hero(phoenix)
        .cast_on(Ab::ICARUS_DIVE, arena_east(600))
        .until_effect(phoenix, Ef::ICARUS_DIVE);
    s.advance(250.ms());
    s.hero(phoenix).root_self(2.s());
    s.advance(150.ms());
    s.observe(phoenix).has_effect(Ef::ICARUS_DIVE).assert_true();
    s.advance(2.0.s());

    // 2. Cyclone (Eul's) mid-dive cancels Icarus Dive.
    s.hero(phoenix)
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true);
    s.hero(phoenix)
        .cast_on(Ab::ICARUS_DIVE, arena_east(600))
        .until_effect(phoenix, Ef::ICARUS_DIVE);
    s.advance(250.ms());
    s.hero(foe)
        .use_item_on(ItemId::CYCLONE, phoenix)
        .until_effect(phoenix, Ef::CYCLONE);
    s.advance(150.ms());
    s.observe(phoenix)
        .has_effect(Ef::ICARUS_DIVE)
        .assert_false();
}

/// Lion Hex mid-flight cancels Icarus Dive on live Dota 7029 (`modifier_phoenix_icarus_dive`
/// becomes `false`), whereas `dotaoss` only checks `Control::Stun` and keeps diving (`true`).
#[test]
#[ignore = "pv3 RED: Hex mid-flight fails to cancel Icarus Dive: live modifier_phoenix_icarus_dive false, dotaoss true"]
fn icarus_dive_mid_flight_cancelled_by_hex() {
    let (mut s, [phoenix, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(10)
            .learn(Ab::ICARUS_DIVE, 4)
            .passive(),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(7)
            .learn(Ab::HEX, 4)
            .passive(),
    ])
    .build();
    s.advance(100.ms());

    // Control: Icarus Dive is active and Lion Hex successfully hexes Phoenix in both engines.
    s.hero(phoenix)
        .cast_on(Ab::ICARUS_DIVE, arena_east(600))
        .until_effect(phoenix, Ef::ICARUS_DIVE);
    s.advance(250.ms());
    s.observe(phoenix).has_effect(Ef::ICARUS_DIVE).assert_true();
    s.hero(foe).cast_on(Ab::HEX, phoenix).until_cast();
    s.advance(150.ms());
    s.observe(phoenix).hexed.assert_true();

    // Subject: Hex cancels Icarus Dive on live Dota 7029.
    s.observe(phoenix)
        .has_effect(Ef::ICARUS_DIVE)
        .assert_false();
}
