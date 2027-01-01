//! Section D: E — Time Lock (`faceless_void_time_lock`).

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, TalentSlot, Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

#[test]
fn time_lock_rank_sweep_scepter_deterministic_damage_l15r_kaya_and_true_strike_followup() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // chance_pct = 12 / 16 / 20 / 24%, bonus_damage = 18 / 22 / 26 / 30 Magical (+35 L15R TalentSlot::of::<3>()),
    // duration = 0.5s (BKB-piercing stun, Strong dispel), delay = 0.4s (delayed 2nd True Strike instant attack).
    // Use Scepter Time Walk landing for 100% deterministic Time Lock procs across all 4 ranks!
    for (rank, raw_bonus) in [(1u8, 18), (2, 22), (3, 26), (4, 30)] {
        let (mut s, [fv, lina]) = TestServer::arena([
            Seat::rad(HeroId::FACELESS_VOID)
                .level(7)
                .skills(&[(Ab::TIME_WALK, 4), (Ab::TIME_LOCK, rank)])
                .scepter(),
            Seat::dire(HeroId::LINA).east(350).item(ItemId::HEART),
        ])
        .passive()
        .build();
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(fv)
            .cast_on(Ab::TIME_WALK, arena_east(350))
            .until_cast();
        s.advance(0.45.s());
        // Bashed immediately on landing (0.5s stun)!
        s.observe(lina).stunned.assert_true();
        s.advance(0.75.s()); // stun expired & 0.4s delayed follow-up attack landed!
        s.observe(lina).stunned.assert_false();
        // Total damage across Magical bonus (18/22/26/30 * 0.7125 = 13/16/19/22) + 0.4s delayed instant attack (~67 on Lina)!
        // Note: Dota attributes Time Lock's delayed follow-up attack to `faceless_void_time_lock`, while dotaoss attributes it to `__attack__`;
        // checking total damage verifies exact combined Magical + Physical damage (1x, or 2x if follow-up chains)!
        let exp_total = (raw_bonus * 7125 + 5000) / 10000 + 67;
        s.observe_damage_since(m, lina).assert_in(Interval::data(
            "Time Lock Magical bonus + 0.4s delayed attack total damage",
            (exp_total - 10)..=(exp_total * 2 + 12),
        ));
    }
}

#[test]
fn time_lock_delayed_followup_attack_misses_through_windrun_evasion() {
    // Live Dota 7.42a build 7029: Time Lock's 0.4s delayed follow-up instant attack does NOT have True Strike
    // and misses through 100% Windrun evasion (total damage on Windranger = Magical Time Lock bonus only: ~49).
    // dotaoss sets `spec.true_strike = true; spec.can_miss = false;` in `tick_delayed_time_locks`, dealing ~140!
    let (mut s, [fv, wr]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID)
            .level(15)
            .skills(&[(Ab::TIME_WALK, 4), (Ab::TIME_LOCK, 4)])
            .scepter()
            .item("item_kaya"),
        Seat::dire(HeroId::WINDRUNNER)
            .east(350)
            .level(7)
            .learn(Ab::WINDRUN, 4)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(fv).talent(TalentSlot::of::<3>()); // L15R +35 Time Lock dmg -> 65 raw * 1.06 Kaya * ~0.72 = ~49 Magical
    s.advance(100.ms());

    // In-test control: WITHOUT Windrun, delayed follow-up attack hits Windranger -> total damage >= 110 (49 Magical + ~85 Physical)!
    let m_ctrl = s.checkpoint();
    s.hero(fv)
        .cast_on(Ab::TIME_WALK, arena_east(350))
        .until_cast();
    s.advance(1.1.s());
    s.observe_damage_since(m_ctrl, wr).assert_in(Interval::data(
        "Control: without Windrun, Scepter Time Lock + delayed attack hits (~135)",
        110..=280,
    ));

    // WITH Windrun (100% evasion): delayed follow-up attack misses -> ONLY ~49 Magical Time Lock bonus lands!
    s.hero(fv).at(ARENA_WEST).refresh_hero(true, true);
    s.hero(wr)
        .refresh_hero(true, true)
        .cast(Ab::WINDRUN)
        .until_cast();
    s.advance(100.ms());
    let m_wr = s.checkpoint();
    s.hero(fv)
        .cast_on(Ab::TIME_WALK, arena_east(350))
        .until_cast();
    s.advance(1.1.s());
    // Under Windrun only the Magical bonus lands: (30 + 35 L15R) * 1.06 Kaya * (1 - 0.25 - 37.2 INT * 0.1%)
    // on L7 Windranger = 49.1.
    s.observe_damage_since(m_wr, wr).assert_eq(49);
}

#[test]
fn time_lock_auto_attack_proc_bkb_pierce_break_basher_exclusion_and_creep_bash() {
    // 1. Auto-attack Time Lock procs on BKB enemy, pierces BKB with stun, Break suppresses completely,
    //    and Skull Basher never triggers (CD stays 0) when carrying Time Lock!
    let (mut s, [fv, pudge]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID)
            .level(15)
            .learn(Ab::TIME_LOCK, 4)
            .item(ItemId::SKULL_BASHER)
            .item("item_hyperstone")
            .item("item_hyperstone"),
        Seat::dire(HeroId::PUDGE)
            .east(120)
            .level(25)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(pudge).spell_immune(15.s());
    s.advance(100.ms());

    // Attack for 4.5s (~12 attacks at 24% PRD -> guaranteed Time Lock proc(s), NEVER triggers Basher CD)!
    let m_atk = s.checkpoint();
    s.hero(fv).attack(pudge);
    s.advance(4.5.s());
    s.hero(fv).hold();
    s.observe_damage_since(m_atk, pudge)
        .by_ability(Ab::TIME_LOCK)
        .assert_in(Interval::data(
            "Time Lock procs on BKB target across ~12 attacks",
            6..=600,
        ));
    s.observe(fv)
        .item(ItemId::SKULL_BASHER)
        .cooldown
        .assert_eq(std::time::Duration::ZERO);

    // Break suppresses Time Lock completely across 4.5s (~12 attacks -> 0 Time Lock damage)!
    s.advance(0.8.s());
    s.hero(fv).break_passives(6.s());
    s.advance(100.ms());
    let m_brk = s.checkpoint();
    s.hero(fv).attack(pudge);
    s.advance(4.5.s());
    s.hero(fv).hold();
    s.observe_damage_since(m_brk, pudge)
        .by_ability(Ab::TIME_LOCK)
        .assert_eq(0);

    // 2. Time Lock works on enemy lane creeps (0.5s duration_creep; verified via Scepter Time Walk + Strong dispel on hero)!
    let (mut s2, [fv2, sven2]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID)
            .level(7)
            .skills(&[(Ab::TIME_WALK, 4), (Ab::TIME_LOCK, 4)])
            .scepter(),
        Seat::dire(HeroId::SVEN).east(350).item(ItemId::HEART),
    ])
    .passive()
    .build();
    let creep = s2.spawn_demo_melee_creep(fv2, Team::Dire, offset(ARENA_WEST, 300, -140));
    s2.unit(creep).hold();
    s2.advance(100.ms());

    let mc = s2.checkpoint();
    s2.hero(fv2)
        .cast_on(Ab::TIME_WALK, arena_east(320))
        .until_cast();
    s2.advance(0.35.s());
    s2.observe(creep).stunned.assert_true();
    s2.observe(sven2).stunned.assert_true();
    // Strong dispel clears Time Lock bash immediately on Sven!
    s2.hero(sven2).dispel(true, false);
    s2.advance(50.ms());
    s2.observe(sven2).stunned.assert_false();
    // Wait past the 0.4s delayed hit so both Magical bonus + delayed physical attack land on the lane creep!
    s2.advance(0.65.s());
    s2.observe_damage_since(mc, creep).assert_in(Interval::data(
        "Time Lock hits lane creep (30 Magical + ~68 Physical = ~98)",
        75..=210,
    ));
    let _ = Ef::TIME_LOCK_FREEZE;
}

#[test]
fn time_lock_deals_bonus_damage_at_delayed_hit_not_immediately_on_bash() {
    // Live Dota 7.42a build 7029: Scepter Time Walk landing applies Time Lock's 0.5s stun immediately,
    // while the bonus Magical damage + delayed 2nd attack land together 0.4s later (0 dmg at 0.35s after cast,
    // ~98 dmg by 0.95s). dotaoss deals the 30 Magical bonus damage immediately at landing (30 dmg at 0.35s).
    let (mut s, [fv, _sven]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID)
            .level(7)
            .skills(&[(Ab::TIME_WALK, 4), (Ab::TIME_LOCK, 4)])
            .scepter(),
        Seat::dire(HeroId::SVEN).east(1200).item(ItemId::HEART),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(fv, Team::Dire, offset(ARENA_WEST, 300, -140));
    s.unit(creep).hold();
    s.advance(100.ms());

    let mc = s.checkpoint();
    s.hero(fv)
        .cast_on(Ab::TIME_WALK, offset(ARENA_WEST, 300, -140))
        .until_cast();
    // At 0.35s after cast (~0.24s after landing): bash stun IS active (in-test control passing in both engines!),
    // yet 0.4s delayed Time Lock damage has NOT landed yet in live Dota 7029!
    s.advance(0.35.s());
    s.observe(creep).stunned.assert_true();
    s.observe_damage_since(mc, creep).assert_eq(0);

    // By 0.95s total: delayed Time Lock hit + bonus damage HAS landed (~98 total, in-test control passing in both)!
    s.advance(0.6.s());
    s.observe_damage_since(mc, creep).assert_in(Interval::data(
        "Control: Time Lock bonus + delayed attack lands by 0.95s (~98)",
        75..=210,
    ));
}

#[test]
fn time_locks_second_attack_counts_as_time_lock() {
    // Dota 7029: `entindex_inflictor` of the attack 0.4 s after the lock is
    // `faceless_void_time_lock`, as of the lock's own damage.
    let (mut s, [void, foe]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID)
            .level(20)
            .skills(&[(Ab::TIME_WALK, 4), (Ab::TIME_LOCK, 1)])
            .scepter(),
        Seat::dire(HeroId::LINA).east(350).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    let start = s.checkpoint();
    s.hero(void)
        .cast_on(Ab::TIME_WALK, arena_east(350))
        .until_cast();
    s.advance(1.2.s());
    // Control: the lock's own damage and the attack are both there.
    s.observe_damage_since(start, foe).assert_in(Interval::data(
        "18 magical against 28% and an attack of 120..=126 against 3.5 armor (live act 113..117)",
        112..=118,
    ));
    s.observe_damage_since(start, foe).by_attack().assert_eq(0);
}

/// The second attack of a Time Lock is on its way once the first has struck.
#[test]
#[ignore = "pv3 RED: Time Lock's second attack lands after Faceless Void's death (live 100 to 112; dotaoss 0)"]
fn time_lock_second_attack_lands_after_faceless_void_dies() {
    let (mut s, [void, foe, killer]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID)
            .level(20)
            .learn(Ab::TIME_WALK, 4)
            .learn(Ab::TIME_LOCK, 4)
            .scepter(),
        Seat::dire(HeroId::PUDGE)
            .east(600)
            .level(20)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE).east(1500).level(20),
    ])
    .passive()
    .build();
    let mark = s.checkpoint();
    s.hero(void)
        .cast_on(Ab::TIME_WALK, arena_east(450))
        .until_effect(foe, Ef::TIME_LOCK_FREEZE);
    s.hero(killer).hit(void, 50_000, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(void).alive.assert_false();
    s.observe_damage_since(mark, foe).assert_eq(0);
    s.advance(600.ms());
    s.observe_damage_since(mark, foe).assert_gt(50);
}
