//! Fire Spirits (W) + Launch Fire Spirit tests for Phoenix:
//! - Ranks 1..=4 CD (50/40/30/20s), 100 mana, 20% current HP cost & 2 HP non-lethal floor,
//!   5 spirit charges, Launch sub-ability (0 mana, 0 CD), burn timeline (20/40/60/80 DPS + L15R +20),
//!   refresh without stacking DPS, attack speed slow (-140 via cadence), basic dispel, BKB,
//!   Gleipnir radius check, Kaya drop mid-flight, IMMEDIATE mid-TP Scroll, and silence.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Vec2};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

use dotaoss_scenarios::helpers::fx;

#[test]
fn fire_spirits_ranks_1_to_4_hp_cost_charges_burn_timeline_refresh_as_slow_l15r_dispel_bkb_and_kaya()
 {
    let (mut s, [phoenix, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX).level(15).passive(),
        Seat::dire(HeroId::SVEN)
            .east(500)
            .level(15)
            .items([ItemId::HEART; 2])
            .item("item_black_king_bar")
            .held()
            .no_auto_attack(),
    ])
    .build();

    // L15 Phoenix: max_hp=1580 (20% cost = 316 -> ~1264 HP), max_mana=567 (cost 100 -> 467).
    // L15 Sven: ~28.3% MR (0.717 mult).
    // Ranks 1..=4: CD 50/40/30/20s, DPS 20/40/60/80 -> 3/6/9/12 per 0.2s tick vs Sven; live 7029
    // lands 19 or 20 of the 4.0s burn's ticks (float timer accumulation), dotaoss 20.
    for (cd_secs, dmg_lo, dmg_hi) in [
        (50u64, 57, 60),
        (40, 114, 120),
        (30, 171, 180),
        (20, 228, 240),
    ] {
        s.hero(phoenix)
            .learn(Ab::FIRE_SPIRITS, 1)
            .refresh_hero(true, true);
        s.hero(phoenix)
            .cast(Ab::FIRE_SPIRITS)
            .until_effect(phoenix, Ef::FIRE_SPIRIT_COUNT);
        s.advance(100.ms());
        s.observe(phoenix).hp.assert_in(Interval::data(
            "Fire Spirits pays 20% current HP (1580 -> ~1264)",
            1256..=1274,
        ));
        s.observe(phoenix).mana.assert_in(Interval::data(
            "Fire Spirits pays 100 mana (567 -> 467)",
            466..=470,
        ));
        let m = s.checkpoint();
        s.hero(phoenix)
            .cast_on(Ab::LAUNCH_FIRE_SPIRIT, arena_east(500))
            .until_effect(foe, Ef::FIRE_SPIRIT_BURN);
        // Launch remaining 3 spirits away (0-CD sub-ability -> short advance between casts) so FIRE_SPIRITS returns.
        for _ in 0..3 {
            s.hero(phoenix)
                .cast_on(Ab::LAUNCH_FIRE_SPIRIT, arena_east(-400));
            s.advance(100.ms());
        }
        s.observe(phoenix)
            .has_effect(Ef::FIRE_SPIRIT_COUNT)
            .assert_false();
        s.observe(phoenix)
            .ability(Ab::FIRE_SPIRITS)
            .cooldown
            .assert_in(Interval::data(
                "Fire Spirits CD started on initial cast",
                (cd_secs * 1000 - 1800).ms()..=(cd_secs * 1000 - 400).ms(),
            ));
        s.advance(4.2.s());
        s.observe(foe)
            .has_effect(Ef::FIRE_SPIRIT_BURN)
            .assert_false();
        s.observe_damage_since(m, foe)
            .total()
            .assert_in(Interval::data(
                "Fire Spirits 4s total burn (inflictor pinned by fire_spirits_burn_attributed_to_launch_fire_spirit)",
                dmg_lo..=dmg_hi,
            ));
    }

    // L15R (+20 DPS -> 100 DPS = 400 raw -> ~287 on L15 Sven): timeline + refresh without stacking.
    s.hero(phoenix)
        .talent(TalentSlot::of::<3>())
        .refresh_hero(true, true);
    s.hero(phoenix)
        .cast(Ab::FIRE_SPIRITS)
        .until_effect(phoenix, Ef::FIRE_SPIRIT_COUNT);
    s.advance(100.ms());
    let m_tl = s.checkpoint();
    s.hero(phoenix)
        .cast_on(Ab::LAUNCH_FIRE_SPIRIT, arena_east(500))
        .until_effect(foe, Ef::FIRE_SPIRIT_BURN);
    s.advance(1.05.s());
    s.observe_damage_since(m_tl, foe)
        .total()
        .assert_in(Interval::data("L15R Fire Spirit at 1.05s (~72)", 62..=84));
    // Launch 2nd spirit at ~1.05s: refreshes duration without doubling DPS!
    s.hero(phoenix)
        .cast_on(Ab::LAUNCH_FIRE_SPIRIT, arena_east(500));
    s.advance(1.5.s());
    s.observe_damage_since(m_tl, foe)
        .total()
        .assert_in(Interval::data(
            "Refreshed Fire Spirit at ~2.55s single-stack DPS (~183)",
            165..=205,
        ));
    s.advance(4.2.s());
    s.observe(foe)
        .has_effect(Ef::FIRE_SPIRIT_BURN)
        .assert_false();
    // Spend remaining 2 charges from the L15R timeline block so FIRE_SPIRITS returns to its slot.
    for _ in 0..2 {
        s.hero(phoenix)
            .cast_on(Ab::LAUNCH_FIRE_SPIRIT, arena_east(-400));
        s.advance(100.ms());
    }

    // Attack speed slow (-140 AS at R4) proven via Sven attack cadence vs Phoenix over 1.5s
    // (kept strictly inside the 4.0s Fire Spirit burn after Sven's slowed ~2.0s windup):
    // Unburned L15 Sven (1.19s/hit) lands 2 hits (~430); burned Sven (-140 AS -> 9.5s/hit) lands only 1 hit (~215)!
    s.hero(foe).at(arena_east(120)).hold();
    let m_fast = s.checkpoint();
    s.hero(foe).attack(phoenix).until_hit_on(phoenix);
    s.advance(1.5.s());
    s.hero(foe).stop();
    s.observe_damage_since(m_fast, phoenix)
        .total()
        .assert_in(Interval::data(
            "Unburned L15 Sven lands 2 hits in 1.5s (~430)",
            370..=490,
        ));

    s.hero(phoenix).refresh_hero(true, true);
    s.hero(phoenix)
        .cast(Ab::FIRE_SPIRITS)
        .until_effect(phoenix, Ef::FIRE_SPIRIT_COUNT);
    s.advance(100.ms());
    s.hero(phoenix)
        .cast_on(Ab::LAUNCH_FIRE_SPIRIT, arena_east(120))
        .until_effect(foe, Ef::FIRE_SPIRIT_BURN);
    let m_slow = s.checkpoint();
    s.hero(foe).attack(phoenix).until_hit_on(phoenix);
    s.advance(1.5.s());
    s.hero(foe).stop();
    s.observe_damage_since(m_slow, phoenix)
        .total()
        .assert_in(Interval::data(
            "Burned Sven (-140 AS) lands only 1 hit in 1.5s (~215)",
            175..=255,
        ));

    // Basic dispel removes Fire Spirit burn. Move Sven back to 500u (>400u Dying Light radius).
    s.dispel(foe, false, false);
    s.observe(foe)
        .has_effect(Ef::FIRE_SPIRIT_BURN)
        .assert_false();
    s.hero(foe).at(arena_east(500)).hold();

    // BKB reduces Magical burn by 60% (L15R 400 raw * 0.717 * 0.40 = ~115 over 4s).
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(phoenix)
        .cast_on(Ab::LAUNCH_FIRE_SPIRIT, arena_east(500));
    s.advance(4.8.s());
    s.observe_damage_since(m_bkb, foe)
        .total()
        .assert_in(Interval::data(
            "Fire Spirit burn vs BKB: 19-20 beats of 6",
            114..=120,
        ));
    s.wait_status_end(foe, dotaoss_proto::StatusFlags::DEBUFF_IMMUNE);
    // Spend remaining 2 Fire Spirit charges so FIRE_SPIRITS returns to its slot.
    for _ in 0..2 {
        s.hero(phoenix)
            .cast_on(Ab::LAUNCH_FIRE_SPIRIT, arena_east(-400));
        s.advance(100.ms());
    }

    // Self-HP cost at 2 HP floor is non-lethal (5 charges ready for Kaya drop test next).
    s.hero(phoenix)
        .refresh_hero(true, true)
        .set_vitals(Some(2), None);
    s.hero(phoenix)
        .cast(Ab::FIRE_SPIRITS)
        .until_effect(phoenix, Ef::FIRE_SPIRIT_COUNT);
    s.advance(100.ms());
    s.observe(phoenix).alive.assert_true();

    // Kaya drop mid-flight: launch spirit at 1000u (1.0s flight), drop Kaya immediately, check burn!
    s.hero(foe).at(arena_east(1000)).hold();
    s.hero(phoenix).item(ItemId::KAYA).refresh_hero(true, true);
    let m_kaya = s.checkpoint();
    s.hero(phoenix)
        .cast_on(Ab::LAUNCH_FIRE_SPIRIT, arena_east(1000));
    s.advance(100.ms());
    s.hero(phoenix).drop_item(ItemId::KAYA, arena_offset(0, 60));
    s.advance(5.4.s());
    // Unamped L15R ~287 vs 8% Kaya amped ~310.
    s.observe_damage_since(m_kaya, foe)
        .total()
        .assert_in(Interval::data(
            "Fire Spirit landing after the Kaya drop is unamped: 19-20 beats of 15",
            285..=300,
        ));
}

#[test]
fn fire_spirits_burn_attributed_to_launch_fire_spirit() {
    let (mut s, [phoenix, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(15)
            .learn(Ab::FIRE_SPIRITS, 4)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .east(500)
            .level(15)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .build();

    s.hero(phoenix)
        .cast(Ab::FIRE_SPIRITS)
        .until_effect(phoenix, Ef::FIRE_SPIRIT_COUNT);
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(phoenix)
        .cast_on(Ab::LAUNCH_FIRE_SPIRIT, arena_east(500))
        .until_effect(foe, Ef::FIRE_SPIRIT_BURN);
    s.advance(4.2.s());
    // Control: 19-20 burn ticks of 12 in total (live lands 19 or 20 by float timing).
    s.observe_damage_since(m, foe)
        .total()
        .assert_in(Interval::data(
            "R4 Fire Spirit 4s total: 19-20 ticks of 12",
            228..=240,
        ));
    // The burn belongs to `phoenix_launch_fire_spirit`, not to `phoenix_fire_spirits`.
    s.observe_damage_since(m, foe)
        .by_ability(Ab::LAUNCH_FIRE_SPIRIT)
        .assert_in(Interval::data(
            "R4 Fire Spirit burn attributed to phoenix_launch_fire_spirit: 19-20 ticks of 12",
            228..=240,
        ));
}

#[test]
fn fire_spirits_gleipnir_radius_check() {
    let (mut s, [phoenix, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(7)
            .learn(Ab::FIRE_SPIRITS, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE).east(500).level(10).passive(),
    ])
    .build();

    // Control without Gleipnir: launch at (500, 245) — 245u > 200 radius + 24 hull -> misses!
    s.hero(phoenix)
        .cast(Ab::FIRE_SPIRITS)
        .until_effect(phoenix, Ef::FIRE_SPIRIT_COUNT);
    s.advance(100.ms());
    s.hero(phoenix)
        .cast_on(Ab::LAUNCH_FIRE_SPIRIT, arena_offset(500, 245));
    s.advance(900.ms());
    s.observe(foe)
        .has_effect(Ef::FIRE_SPIRIT_BURN)
        .assert_false();

    // With Gleipnir (+75 AoE -> 275 radius): launch at (500, 245) -> hits!
    s.hero(phoenix).item("item_gungir");
    s.hero(phoenix)
        .cast_on(Ab::LAUNCH_FIRE_SPIRIT, arena_offset(500, 245));
    s.advance(900.ms());
    s.observe(foe)
        .has_effect(Ef::FIRE_SPIRIT_BURN)
        .assert_true();
}

#[test]
fn fire_spirits_immediate_during_tp_scroll() {
    let (mut s, [phoenix, _]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(7)
            .learn(Ab::FIRE_SPIRITS, 4)
            .item("item_tpscroll")
            .passive(),
        Seat::dire(HeroId::PUDGE).east(1500).passive(),
    ])
    .build();
    let landing = Vec2::from_ints(2200, 2600);
    s.hero(phoenix).refresh_hero(true, true);
    s.hero(phoenix)
        .use_item_on("item_tpscroll", landing)
        .until_cast();
    s.advance(300.ms());
    s.hero(phoenix).try_cast(Ab::FIRE_SPIRITS).allow_rejected();
    s.advance(700.ms());
    // Control: 1.0s into the 3.0s channel the hero has not moved in either engine.
    s.observe(phoenix).pos.assert_within(
        ARENA_WEST,
        Interval::data("Mid-TP Phoenix still at ARENA_WEST", fx(0)..=fx(1)),
    );
    // Live defers Fire Spirits behind the channel: no cooldown and no spirits yet.
    s.observe(phoenix)
        .ability(Ab::FIRE_SPIRITS)
        .cooldown
        .assert_eq(0.s());
    s.observe(phoenix)
        .has_effect(Ef::FIRE_SPIRIT_COUNT)
        .assert_false();
    s.advance(2.7.s());
    s.observe(phoenix).pos.assert_within(
        landing,
        Interval::data("TP Scroll lands exactly at (2200,2600)", fx(0)..=fx(1)),
    );
    s.observe(phoenix)
        .has_effect(Ef::FIRE_SPIRIT_COUNT)
        .assert_true();
    s.observe(phoenix)
        .ability(Ab::FIRE_SPIRITS)
        .cooldown
        .assert_in(Interval::data(
            "Fire Spirits cast on landing at t=3.0s (20s CD -> 19.3s at t=3.7s)",
            19.2.s()..=19.4.s(),
        ));
}

#[test]
fn fire_spirits_silenced_cast_rejected() {
    let (mut s, [phoenix, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(7)
            .learn(Ab::FIRE_SPIRITS, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .item("item_orchid")
            .passive(),
    ])
    .build();

    // Control: unsilenced, the same order is taken in both engines.
    s.hero(phoenix)
        .cast(Ab::FIRE_SPIRITS)
        .until_effect(phoenix, Ef::FIRE_SPIRIT_COUNT);
    s.advance(100.ms());
    // Launch all four spirits away so Fire Spirits itself is back on the bar.
    for _ in 0..4 {
        s.hero(phoenix)
            .cast_on(Ab::LAUNCH_FIRE_SPIRIT, arena_east(-400));
        s.advance(100.ms());
    }
    s.observe(phoenix)
        .has_effect(Ef::FIRE_SPIRIT_COUNT)
        .assert_false();
    s.hero(phoenix).refresh_hero(true, true);
    s.observe(phoenix)
        .ability(Ab::FIRE_SPIRITS)
        .cooldown
        .assert_eq(0.s());
    s.hero(foe).use_item_on("item_orchid", phoenix).until_cast();
    s.observe(phoenix).silenced.assert_true();
    s.hero(phoenix)
        .try_cast(Ab::FIRE_SPIRITS)
        .expect_any_rejected();
}

/// The KV counts 5 spirits. Live 7029 lets Phoenix launch 4: the fourth launch ends the spirits and
/// brings Fire Spirits back.
#[test]
fn fire_spirits_are_spent_after_four_launches() {
    let (mut s, [phoenix]) = TestServer::arena([Seat::rad(HeroId::PHOENIX)
        .level(15)
        .learn(Ab::FIRE_SPIRITS, 4)
        .passive()])
    .build();
    s.hero(phoenix)
        .cast(Ab::FIRE_SPIRITS)
        .until_effect(phoenix, Ef::FIRE_SPIRIT_COUNT);
    let circling = |s: &TestServer| s.observe(phoenix).has_effect(Ef::FIRE_SPIRIT_COUNT);
    // A launch waits for nothing the replay could: it has no cooldown and costs health alone.
    let launch = |s: &mut TestServer| {
        s.hero(phoenix)
            .cast_on(Ab::LAUNCH_FIRE_SPIRIT, arena_east(600));
        s.advance(700.ms());
    };
    s.advance(500.ms());
    for _ in 1..=3 {
        launch(&mut s);
        circling(&s).assert_true();
    }
    launch(&mut s);
    circling(&s).assert_false();
}

/// Fire Spirits launched onto a BKB enemy still applies `modifier_phoenix_fire_spirit_burn` and
/// deals MR-mitigated burn damage, while launching an active spirit while Silenced is rejected.
#[test]
fn fire_spirits_bkb_burn_and_silenced_launch_rejected() {
    let (mut s, [phoenix, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(10)
            .learn(Ab::FIRE_SPIRITS, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .level(10)
            .item("item_black_king_bar")
            .item("item_orchid")
            .passive(),
    ])
    .build();

    // 1. BKB enemy receives dormant Fire Spirit burn and 60% MR-mitigated damage (15 over ~0.6s).
    s.hero(phoenix)
        .cast(Ab::FIRE_SPIRITS)
        .until_effect(phoenix, Ef::FIRE_SPIRIT_COUNT);
    s.advance(100.ms());
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(phoenix)
        .cast_on(Ab::LAUNCH_FIRE_SPIRIT, arena_east(350));
    s.advance(1.0.s());
    s.observe(foe)
        .has_effect(Ef::FIRE_SPIRIT_BURN)
        .assert_true();
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::LAUNCH_FIRE_SPIRIT)
        .assert_eq(15);

    // 2. While Fire Spirits is active, Silence (Orchid) rejects Launch Fire Spirit.
    s.hero(foe).use_item_on("item_orchid", phoenix).until_cast();
    s.observe(phoenix).silenced.assert_true();
    s.hero(phoenix)
        .try_cast_on(Ab::LAUNCH_FIRE_SPIRIT, arena_east(350))
        .expect_any_rejected();
}

/// Casting Supernova clears active `modifier_phoenix_fire_spirit_count` on live Dota 7029
/// (`false`), whereas `dotaoss` leaves the circling spirits active through and after Supernova (`true`).
#[test]
fn fire_spirits_cleared_when_casting_supernova() {
    let (mut s, [phoenix, _foe]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(10)
            .skills(&[(Ab::FIRE_SPIRITS, 4), (Ab::SUPERNOVA, 1)])
            .passive(),
        Seat::dire(HeroId::PUDGE).east(1200).passive(),
    ])
    .build();

    // Control: Fire Spirits buff is active before Supernova in both engines.
    s.hero(phoenix)
        .cast(Ab::FIRE_SPIRITS)
        .until_effect(phoenix, Ef::FIRE_SPIRIT_COUNT);
    s.advance(100.ms());
    s.observe(phoenix)
        .has_effect(Ef::FIRE_SPIRIT_COUNT)
        .assert_true();

    // Subject: casting Supernova clears Fire Spirits on live Dota 7029 (dotaoss leaves it true).
    s.hero(phoenix).cast(Ab::SUPERNOVA).until_cast();
    s.advance(6.4.s());
    s.observe(phoenix)
        .has_effect(Ef::FIRE_SPIRIT_COUNT)
        .assert_false();
}

/// Fire Spirits and Icarus Dive R4 (80 DPS, 0.2s interval, 4.0s duration) deal 0 before the first
/// 0.2s beat, 12 after the first beat, and 20 full beats (240 damage) by expiry on L15 Sven.
#[test]
fn phoenix_fire_spirits_and_icarus_dive_burn_twenty_beats() {
    let (mut s, [phoenix, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(15)
            .skills(&[(Ab::ICARUS_DIVE, 4), (Ab::FIRE_SPIRITS, 4)])
            .passive(),
        Seat::dire(HeroId::SVEN)
            .east(500)
            .level(15)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .build();

    // 1. Fire Spirits R4: 0 at +0.1s, 12 at +0.3s, 20 beats = 240 at expiry.
    s.hero(phoenix)
        .cast(Ab::FIRE_SPIRITS)
        .until_effect(phoenix, Ef::FIRE_SPIRIT_COUNT);
    s.advance(100.ms());
    let m_fs = s.checkpoint();
    s.hero(phoenix)
        .cast_on(Ab::LAUNCH_FIRE_SPIRIT, arena_east(500))
        .until_effect(foe, Ef::FIRE_SPIRIT_BURN);
    s.advance(100.ms());
    s.observe_damage_since(m_fs, foe)
        .by_ability(Ab::LAUNCH_FIRE_SPIRIT)
        .assert_eq(0);
    s.advance(200.ms());
    s.observe_damage_since(m_fs, foe)
        .by_ability(Ab::LAUNCH_FIRE_SPIRIT)
        .assert_eq(12);
    s.advance(4.2.s());
    s.observe_damage_since(m_fs, foe)
        .by_ability(Ab::LAUNCH_FIRE_SPIRIT)
        .assert_eq(240);

    // 2. Icarus Dive R4: 0 at +0.1s, 12 at +0.3s, 20 beats = 240 at expiry.
    s.hero(phoenix).at(ARENA_WEST).refresh_hero(true, true);
    s.hero(foe)
        .at(dotaoss_testkit::arena_offset(500, 150))
        .hold();
    s.advance(100.ms());
    let m_id = s.checkpoint();
    s.hero(phoenix)
        .cast_on(Ab::ICARUS_DIVE, arena_east(1000))
        .until_effect(foe, Ef::ICARUS_DIVE_BURN);
    s.advance(100.ms());
    s.observe_damage_since(m_id, foe)
        .by_ability(Ab::ICARUS_DIVE)
        .assert_eq(0);
    s.advance(200.ms());
    s.observe_damage_since(m_id, foe)
        .by_ability(Ab::ICARUS_DIVE)
        .assert_eq(12);
    s.advance(4.2.s());
    // Live Dota 7029 shows ±1-beat (19..=20 beats = 228..=240) jitter across runs on Icarus Dive burn.
    s.observe_damage_since(m_id, foe)
        .by_ability(Ab::ICARUS_DIVE)
        .assert_in(Interval::data(
            "Icarus Dive R4 19..=20 beats (±1-beat live jitter across runs)",
            228..=240,
        ));
}

/// A spirit on its way burns where it lands, whatever became of Phoenix.
#[test]
#[ignore = "pv3 RED: the Fire Spirits in flight vanish with a dying Phoenix"]
fn fire_spirit_in_flight_burns_after_phoenix_died() {
    let (mut s, [phoenix, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(20)
            .learn(Ab::FIRE_SPIRITS, 4),
        Seat::dire(HeroId::PUDGE).east(1100).level(20),
    ])
    .passive()
    .build();
    s.hero(phoenix).cast(Ab::FIRE_SPIRITS).until_cast();
    s.advance(200.ms());
    s.hero(phoenix)
        .cast_on(Ab::LAUNCH_FIRE_SPIRIT, arena_east(1100))
        .until_cast();
    s.advance(200.ms());
    s.hero(phoenix).suicide();
    s.advance(1500.ms());
    s.observe(foe)
        .has_effect(Ef::FIRE_SPIRIT_BURN)
        .assert_true();
}
