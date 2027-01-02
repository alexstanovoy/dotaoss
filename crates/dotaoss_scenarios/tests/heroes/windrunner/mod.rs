//! Live-verified (Dota 7.42a build 7029) causal E2E scenario suite for Windranger
//! (`npc_dota_hero_windrunner`).
//!
//! Covers base stats & Universal growth across levels 1–30, Tailwind innate (level-1 exposure,
//! `600` + L15R `640` MS cap without stack, `+35%` MS with 2nd-half linear decay, Powershot grant
//! on release not channel start, Basic dispellable, Scepter attack trigger & `+1s` undispellable,
//! Break, independent per-stack expiry), Shackleshot (ranks 1–4, unit & planted tree latch, `23°`
//! angle & `575u` distance boundaries, `0.6s` fail ministun, L20R `+0.75s`, BKB dormant primary &
//! secondary, Blink disjoint, carried & transferred Linken's, Lotus reflection, AM Counterspell,
//! Strong dispel, TP cancel), Powershot (ranks 1–4, partial channel dmg & slow, `-15%` pierce
//! decay on dmg & slow, L15L removal, width `125` + Chasm Stone `+40` boundary, tree cutting,
//! L10R `+1s` slow, BKB dormant slow, Kaya backpack mid-flight, L25R execute with pierce decay,
//! Shallow Grave, Battle Trance, Mana Shield, and Spectre Dispersion), Windrun (ranks 1–4, `+50%`
//! MS, `100%` evasion vs MKB True Strike, `phased == false`, L10L `+0.75s`, Basic dispel), Shard
//! Gale Force (push speed, linger probe, BKB block), and Focus Fire + Cancel (ranks 1–3, `-18%` &
//! L20L `-10%` dmg, firing while moving, `75%` Desolator corruption, BKB pierce, undispellable,
//! Linken's/Lotus, `FOCUSFIRE_CANCEL` staying hidden and uncastable, L25L `-16s` CD on kill &
//! Aegis), an `IMMEDIATE` Windrun order dropped mid-TP Scroll, and the multi-TP channel penalty
//! counting the hero's own repeat TP.

use core::time::Duration;
use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, Fixed, HeroId as Hero, ItemId as Item, RejectReason,
    StatusFlags, TalentSlot, Team, UnitTemplateId, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, arena_offset,
};

fn me() -> Seat {
    Seat::rad(Hero::WINDRUNNER).at(ARENA_WEST)
}

fn lina_at(dx: i32) -> Seat {
    Seat::dire(Hero::LINA).east(dx)
}

const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

fn duel(rad: Seat, dire: Seat) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([rad.passive(), dire.passive()]).build()
}

fn arena_passive<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats.map(Seat::passive)).build()
}

fn land_one_attack(s: &mut TestServer, attacker: SeatHandle, target: SeatHandle) {
    s.hero(attacker).attack(target);
    s.wait_for_damage_on(attacker, target, 3.s());
    s.hero(attacker).stop().hold();
    s.advance(0.1.s());
}

// =============================================================================
// 0. Base stats (levels 1–30), Universal growth, attack range & Tailwind innate
// =============================================================================

/// Base stats & Universal hero growth at every level 1–30:
/// STR `18 + 2.6/lvl`, AGI `20 + 2.1/lvl`, INT `18 + 3.2/lvl`,
/// base armor `0 + AGI/6`, base avg dmg `30 + floor(0.45 * (STR + AGI + INT))`,
/// attack range `600` (`600 + 48 = 648` with hulls), MS `285`.
#[test]
fn windrunner_base_stats_every_level_1_to_30_and_attack_range() {
    let (mut s, [wr, foe]) = duel(me(), lina_at(700).items([Item::HEART; 2]));

    // L1 exact baseline: STR=18 (560 HP), AGI=20 (armor 20/6=10/3), INT=18 (291 mana),
    // Universal sum=56 -> floor(56*0.45)=25 -> avg dmg = 30+25 = 55, MS=285.
    s.observe(wr).max_hp.assert_eq(560);
    s.observe(wr).max_mana.assert_eq(291);
    s.observe(wr)
        .armor
        .assert_ratio(10, 3, "L1 Windranger armor 0 + 20/6");
    s.observe(wr).attack_damage.assert_eq(55);
    s.observe(wr).move_speed.assert_eq(fx(285));
    s.observe(wr).ability(Ab::SHACKLESHOT).level.assert_eq(0);

    // Attack range 600 (+48 hulls = 648): walks at 700u, stationary at 620u.
    land_one_attack(&mut s, wr, foe);
    s.observe(wr).pos.assert_outside(ARENA_WEST, fx(10));
    s.hero(wr).at(ARENA_WEST).hold();
    s.hero(foe).at(arena_east(620)).hold();
    land_one_attack(&mut s, wr, foe);
    s.observe(wr).pos.assert_eq(ARENA_WEST);

    for lvl in 2..=30u8 {
        let d = i32::from(lvl - 1);
        let str_i = 18 + (26 * d) / 10;
        let int_i = 18 + (32 * d) / 10;
        let agi_tenths = 200 + 21 * d;
        let total_tenths = 560 + 79 * d;
        s.hero(wr).level(lvl);
        if (26 * d) % 10 != 0 {
            s.observe(wr).max_hp.assert_eq(200 + 20 * str_i);
        }
        if (32 * d) % 10 != 0 {
            s.observe(wr).max_mana.assert_eq(75 + 12 * int_i);
        }
        if (79 * d) % 20 != 0 && ((total_tenths / 10) * 9) / 20 == (total_tenths * 9) / 200 {
            s.observe(wr)
                .attack_damage
                .assert_eq(30 + (total_tenths * 9) / 200);
        }
        let lo = Fixed::from_ratio(agi_tenths, 60) - Fixed { raw: 8 };
        let hi = Fixed::from_ratio(agi_tenths, 60) + Fixed { raw: 8 };
        s.observe(wr).armor.assert_in(Interval::data(
            "Windranger 0 + AGI/6 armor Q16.16 rounding",
            lo..=hi,
        ));
    }
}

/// Hidden innate `windrunner_tailwind` (`B::HIDDEN`) is level 1 at L1 on live Dota 7029;
/// `dotaoss` omits `B::HIDDEN` innates (`0`).
/// Control: unlearned active `windrunner_shackleshot` is level `0` in both engines.
#[test]
fn windrunner_tailwind_innate_exposed_at_level_one() {
    let (s, [wr, _foe]) = duel(me(), lina_at(600));
    s.observe(wr).ability(Ab::SHACKLESHOT).level.assert_eq(0);
    s.observe(wr).ability(Ab::TAILWIND).level.assert_eq(1);
}

// =============================================================================
// 1. Innate — Tailwind (`windrunner_tailwind`)
// =============================================================================

/// Tailwind raises Windranger's movement speed cap from `550` to `600` (and `640` with L15R)
/// even with ZERO Tailwind stacks active, and the raised cap persists while Broken (Nyx Vendetta).
#[test]
fn windrunner_tailwind_cap_600_and_l15r_640_without_stack() {
    let (mut s, [wr, ally, nyx]) = arena_passive([
        me().level(15).items([
            "item_travel_boots_2",
            "item_wind_waker",
            "item_sange_and_yasha",
            "item_phase_boots",
            "item_mask_of_madness",
        ]),
        Seat::rad(Hero::SVEN)
            .offset(0, 150)
            .level(10)
            .learn(Ab::WARCRY, 4)
            .item("item_boots_of_bearing"),
        Seat::dire(Hero::NYX_ASSASSIN)
            .east(150)
            .level(6)
            .learn(Ab::VENDETTA, 1),
    ]);

    s.hero(ally).cast(Ab::WARCRY).until_cast();
    s.hero(ally).use_item("item_boots_of_bearing").until_cast();
    s.hero(wr).use_item("item_mask_of_madness");
    s.hero(wr).use_item("item_phase_boots");
    s.advance(0.2.s());
    s.observe(wr).has_effect(Ef::TAILWIND).assert_false();
    s.observe(wr).move_speed.assert_eq(fx(600));
    s.hero(wr).talent(TalentSlot::of::<3>()); // L15R +40 max MS -> 640!
    s.advance(0.1.s());
    s.observe(wr).move_speed.assert_eq(fx(640));

    // Break (Nyx Vendetta, zero slow) does NOT drop Tailwind's raised 640 MS cap!
    s.hero(nyx).cast(Ab::VENDETTA).until_cast();
    s.advance(0.1.s());
    land_one_attack(&mut s, nyx, wr);
    s.observe(wr).broken.assert_true();
    s.observe(wr).move_speed.assert_eq(fx(640));
}

/// Naked base-285 Tailwind lifecycle: Powershot grants Tailwind on RELEASE (not channel start),
/// `+35%` MS (`285 -> 384.75`) stays full in 1st half and decays linearly in 2nd half (`~364.8`
/// at `1.5s`), Basic dispellable without Scepter; with Scepter triggers on attack, lasts `3.5s`,
/// and is undispellable; Break blocks new Tailwind stacks.
#[test]
fn windrunner_tailwind_decay_powershot_timing_scepter_and_break() {
    let (mut s, [wr, foe]) = duel(
        me().level(12).learn(Ab::POWERSHOT, 4),
        Seat::dire(Hero::SVEN)
            .east(450)
            .item("item_silver_edge")
            .items([Item::HEART; 4]),
    );

    s.observe(wr).move_speed.assert_eq(fx(285));

    // Powershot grants Tailwind on RELEASE, NOT channel start!
    s.hero(wr).cast_on(Ab::POWERSHOT, arena_east(600));
    s.advance(0.3.s());
    s.observe(wr).has_effect(Ef::TAILWIND).assert_false();
    s.observe(wr).move_speed.assert_eq(fx(285));
    // After 1.0s channel finishes & arrow fires: Tailwind active (+35% -> 384.75 MS)!
    s.advance(0.85.s());
    s.observe(wr).has_effect(Ef::TAILWIND).assert_true();
    s.observe(wr)
        .move_speed
        .assert_ratio(38475, 100, "Tailwind +35% on 285 = 384.75");
    // At ~1.5s into 2.5s duration (2nd half): decays linearly to ~28% (285 * 1.28 = 364.8)!
    s.advance(1.35.s());
    s.observe(wr).has_effect(Ef::TAILWIND).assert_true();
    s.observe(wr).move_speed.assert_in(Interval::data(
        "Tailwind linear decay at ~1.5s (~364.8 MS)",
        fx(355)..=fx(375),
    ));
    // Basic dispellable without Scepter!
    s.dispel(wr, false, true);
    s.observe(wr).has_effect(Ef::TAILWIND).assert_false();
    s.observe(wr).move_speed.assert_eq(fx(285));

    // Scepter: triggers on attack, lasts 3.5s (still active at +2.9s), undispellable!
    s.hero(wr).scepter();
    land_one_attack(&mut s, wr, foe);
    s.observe(wr).has_effect(Ef::TAILWIND).assert_true();
    s.dispel(wr, true, true);
    s.observe(wr).has_effect(Ef::TAILWIND).assert_true();
    s.advance(2.7.s());
    s.observe(wr).has_effect(Ef::TAILWIND).assert_true();
    s.advance(1.1.s());
    s.observe(wr).has_effect(Ef::TAILWIND).assert_false();

    // Break via Silver Edge blocks Tailwind from granting new stacks on attack!
    s.hero(foe).at(arena_east(150)).hold();
    s.hero(foe).use_item("item_silver_edge").until_cast();
    s.advance(0.4.s());
    land_one_attack(&mut s, foe, wr);
    s.observe(wr).broken.assert_true();
    land_one_attack(&mut s, wr, foe);
    s.observe(wr).has_effect(Ef::TAILWIND).assert_false();
}

/// Multiple Tailwind stacks expire independently on live Dota 7029 (spell #1 at `t=0` expires at
/// `t=2.5s`, leaving only spell #2's decaying stack + Windrun = `~513 MS` at `t=2.7s`); `dotaoss`
/// (`systems/windrunner.rs:581`) stores stacks in one `Mk::Stacks` modifier whose duration resets
/// for ALL stacks (`600 MS` at `t=2.7s`).
#[test]
fn windrunner_tailwind_multiple_stacks_expire_independently() {
    let (mut s, [wr, foe]) = duel(
        me().level(10)
            .skills(&[(Ab::SHACKLESHOT, 1), (Ab::WINDRUN, 4)]),
        lina_at(500).items([Item::HEART; 2]),
    );
    // Control 1: spell #1 (Shackleshot) at t=0 -> 1 stack (+35% -> 384.75 MS).
    s.hero(wr)
        .cast_on(Ab::SHACKLESHOT, foe)
        .until_effect(wr, Ef::TAILWIND);
    s.observe(wr)
        .move_speed
        .assert_ratio(38475, 100, "1 Tailwind stack: 285 * 1.35 = 384.75");

    // At t=1.3s, cast spell #2 (Windrun: +50% MS + 2nd Tailwind stack!).
    s.advance(1.3.s());
    s.hero(wr).cast(Ab::WINDRUN).until_effect(wr, Ef::WINDRUN);
    // Control 2: at t=1.4s (both stacks active + Windrun +50%): capped at 600 MS in both engines!
    s.advance(0.1.s());
    s.observe(wr).move_speed.assert_eq(fx(600));

    // At t=2.7s: stack #1 (t=0) expired past 2.5s; stack #2 is 1.40..1.47 s old (+-1 tick), in the
    // linear second half of its 2.5 s life: 285 * (1.5 + 0.35 * (1 - (age - 1.25) / 1.25))
    // = 509.9..515.3 MS (live 512.62; dotaoss refreshes both stacks: 600).
    s.advance(1.3.s());
    s.observe(wr).move_speed.assert_in(Interval::data(
        "Windrun + 1 Tailwind stack aged 1.40..1.47 s: 509.9..515.3 MS",
        Fixed::from_ratio(5099, 10)..=Fixed::from_ratio(5153, 10),
    ));
}

// =============================================================================
// 2. Q — Shackleshot (`windrunner_shackleshot`)
// =============================================================================

/// Shackleshot rank sweep 1–4 (`CD 16/14/12/10s`, latched stun `1.75/2.25/2.75/3.25s`, isolated
/// fail ministun `0.6s`, L20R `+0.75s` -> `4.0s`), unit & planted tree latch, `23°` angle boundary
/// (`15°` latches, `31°` misses), `575u` latch distance boundary (`520u` latches, `650u` misses),
/// Strong dispellable (Basic does NOT), and TP Scroll cancel.
#[test]
fn windrunner_shackleshot_ranks_tree_angle_distance_dispel_and_tp() {
    let (mut s, [wr, pri, sec]) = arena_passive([
        me().level(20),
        Seat::dire(Hero::SVEN)
            .east(400)
            .item("item_tpscroll")
            .items([Item::HEART; 4]),
        Seat::dire(Hero::SVEN).east(650).items([Item::HEART; 4]),
    ]);

    // Rank 1..=4 sweep with secondary unit directly behind (250u behind, 0 deg):
    let stuns: [f64; 4] = [1.75, 2.25, 2.75, 3.25];
    let cds: [f64; 4] = [16.0, 14.0, 12.0, 10.0];
    for i in 0..4 {
        s.hero(wr).learn(Ab::SHACKLESHOT, 1);
        s.hero(wr).refresh_hero(true, true);
        s.dispel(pri, true, false);
        s.dispel(sec, true, false);
        s.hero(wr)
            .cast_on(Ab::SHACKLESHOT, pri)
            .until_effect(pri, Ef::SHACKLESHOT);
        s.observe(wr)
            .ability(Ab::SHACKLESHOT)
            .cooldown
            .assert_in(Interval::data(
                "Shackleshot rank CD",
                ((cds[i] - 0.6).s())..=(cds[i].s()),
            ));
        s.observe(pri).stunned.assert_true();
        s.observe(sec).has_effect(Ef::SHACKLESHOT).assert_true();
        s.observe(sec).stunned.assert_true();
        s.advance((stuns[i] - 0.35).s());
        s.observe(pri).stunned.assert_true();
        s.advance(0.55.s());
        s.observe(pri).stunned.assert_false();
    }

    // Distance boundary (`shackle_distance = 575`): 520u behind (east(920)) latches, 650u (east(1050)) misses!
    s.hero(wr).refresh_hero(true, true);
    s.hero(sec).at(arena_east(920)).hold();
    s.hero(wr)
        .cast_on(Ab::SHACKLESHOT, pri)
        .until_effect(pri, Ef::SHACKLESHOT);
    s.observe(sec).has_effect(Ef::SHACKLESHOT).assert_true();
    s.dispel(pri, true, false);
    s.dispel(sec, true, false);

    s.hero(wr).refresh_hero(true, true);
    s.hero(sec).at(arena_east(1050)).hold();
    s.hero(wr).cast_on(Ab::SHACKLESHOT, pri).until_cast();
    s.wait_for_status(pri, StatusFlags::STUNNED, 1.s());
    s.observe(pri).has_effect(Ef::SHACKLESHOT).assert_false();
    s.observe(sec).stunned.assert_false();
    s.advance(0.8.s());
    s.observe(pri).stunned.assert_false();

    // Angle boundary (23 deg): sec at (700, 80) is atan(80/300) = 14.9 deg -> LATCHES!
    // sec at (700, 180) is atan(180/300) = 31.0 deg -> FAILS (only 0.6s fail ministun)!
    s.hero(wr).refresh_hero(true, true);
    s.hero(sec).at(arena_offset(700, 80)).hold();
    s.hero(wr)
        .cast_on(Ab::SHACKLESHOT, pri)
        .until_effect(pri, Ef::SHACKLESHOT);
    s.observe(sec).has_effect(Ef::SHACKLESHOT).assert_true();
    s.dispel(pri, true, false);
    s.dispel(sec, true, false);

    s.hero(wr).refresh_hero(true, true);
    s.hero(sec).at(arena_offset(700, 180)).hold();
    s.hero(wr).cast_on(Ab::SHACKLESHOT, pri).until_cast();
    s.wait_for_status(pri, StatusFlags::STUNNED, 1.s());
    s.observe(pri).has_effect(Ef::SHACKLESHOT).assert_false();
    s.observe(sec).stunned.assert_false();
    s.advance(0.8.s());
    s.observe(pri).stunned.assert_false();

    // Planted tree latch behind primary + L20R (+0.75s -> 4.0s stun) + Strong dispel (not Basic) + TP cancel!
    s.hero(sec).at(arena_east(1400)).hold();
    s.plant_tree(wr, arena_east(650));
    s.hero(wr)
        .talent(TalentSlot::of::<5>())
        .refresh_hero(true, true);
    s.hero(pri).refresh_hero(true, true);
    s.hero(pri).use_item_on("item_tpscroll", arena_east(1500));
    s.advance(0.3.s());
    s.hero(wr)
        .cast_on(Ab::SHACKLESHOT, pri)
        .until_effect(pri, Ef::SHACKLESHOT);
    s.observe(pri).stunned.assert_true();
    s.dispel(pri, false, false);
    s.observe(pri).stunned.assert_true();
    s.advance(3.55.s());
    s.observe(pri).stunned.assert_true();
    s.dispel(pri, true, false);
    s.observe(pri).stunned.assert_false();
    s.observe(pri).pos.assert_eq(arena_east(400));
}

/// Shackleshot defensive interactions: Blink Dagger disjoint (pre-faced), carried & transferred
/// Linken's Sphere block, Lotus Orb reflection, Anti-Mage Counterspell reflection, and BKB
/// dormant stun on both primary AND secondary (resuming when 9s BKB expires).
#[test]
fn windrunner_shackleshot_bkb_blink_linkens_lotus_and_counterspell() {
    let (mut s, [wr, foe, sec, am]) = arena_passive([
        me().level(10).learn(Ab::SHACKLESHOT, 4),
        Seat::dire(Hero::SVEN)
            .east(750)
            .item(Item::BLINK_DAGGER)
            .item(Item::LINKENS_SPHERE)
            .item(Item::LOTUS_ORB)
            .item("item_black_king_bar"),
        Seat::dire(Hero::SVEN)
            .east(1000)
            .item(Item::LINKENS_SPHERE)
            .item("item_black_king_bar"),
        Seat::dire(Hero::ANTIMAGE)
            .offset(350, -275)
            .level(10)
            .learn(Ab::COUNTERSPELL, 4),
    ]);

    // 1. Blink Dagger disjoint (pre-face Blink direction first!).
    s.hero(foe).face_toward(arena_east(1350));
    s.advance(0.25.s());
    s.hero(wr).cast_on(Ab::SHACKLESHOT, foe).until_cast();
    s.hero(foe)
        .use_item_on(Item::BLINK_DAGGER, arena_east(1350))
        .until_cast();
    s.advance(1.0.s());
    s.observe(foe).stunned.assert_false();
    s.observe(foe).has_effect(Ef::SHACKLESHOT).assert_false();

    // 2. Carried Linken's Sphere blocks Shackleshot!
    s.hero(foe).at(arena_east(450)).hold();
    s.hero(sec).at(arena_east(700)).hold();
    s.hero(wr).refresh_hero(true, true);
    s.hero(wr).cast_on(Ab::SHACKLESHOT, foe).until_cast();
    s.advance(0.6.s());
    s.observe(foe).stunned.assert_false();
    s.observe(foe).has_effect(Ef::SHACKLESHOT).assert_false();

    // 3. Transferred Linken's Sphere (cast by sec onto foe while foe's own is on CD) blocks too!
    s.hero(wr).refresh_hero(true, true);
    s.hero(sec)
        .use_item_on(Item::LINKENS_SPHERE, foe)
        .until_cast();
    s.hero(wr).cast_on(Ab::SHACKLESHOT, foe).until_cast();
    s.advance(0.6.s());
    s.observe(foe).stunned.assert_false();
    s.observe(foe).has_effect(Ef::SHACKLESHOT).assert_false();

    // 4. Lotus Orb reflection (both Linken's on CD): foe gets shackled AND WR gets reflected Shackleshot!
    s.hero(wr).refresh_hero(true, true);
    s.hero(foe).use_item_on(Item::LOTUS_ORB, foe).until_cast();
    s.hero(wr).cast_on(Ab::SHACKLESHOT, foe).until_cast();
    s.wait_for_status(wr, StatusFlags::STUNNED, 1.2.s());
    s.observe(foe).has_effect(Ef::SHACKLESHOT).assert_true();

    // 5. Anti-Mage Counterspell blocks & reflects Shackleshot onto WR!
    s.dispel(wr, true, false);
    s.dispel(foe, true, false);
    s.dispel(sec, true, false);
    s.hero(wr).refresh_hero(true, true);
    s.hero(am).cast(Ab::COUNTERSPELL).until_cast();
    s.hero(wr).cast_on(Ab::SHACKLESHOT, am).until_cast();
    s.wait_for_status(wr, StatusFlags::STUNNED, 1.2.s());
    s.observe(am).stunned.assert_false();

    // 6. BKB dormant stun on primary (9s BKB: cast Shackleshot at +7.8s so 3.25s stun outlasts BKB!).
    s.dispel(wr, true, false);
    s.hero(wr).refresh_hero(true, true);
    s.hero(foe).backpack(Item::LINKENS_SPHERE, 0);
    s.hero(sec).backpack(Item::LINKENS_SPHERE, 0);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(7.8.s());
    s.hero(wr)
        .cast_on(Ab::SHACKLESHOT, foe)
        .until_effect(sec, Ef::SHACKLESHOT);
    s.observe(foe).has_effect(Ef::SHACKLESHOT).assert_true();
    s.observe(foe).stunned.assert_false();
    s.observe(sec).stunned.assert_true();
    s.advance(1.6.s());
    s.observe(foe).stunned.assert_true();

    // 7. BKB dormant stun on secondary (primary stunned immediately, secondary stunned after 9s BKB ends!).
    s.dispel(foe, true, false);
    s.dispel(sec, true, false);
    s.hero(wr).refresh_hero(true, true);
    s.hero(sec).use_item("item_black_king_bar").until_cast();
    s.advance(7.8.s());
    s.hero(wr)
        .cast_on(Ab::SHACKLESHOT, foe)
        .until_effect(foe, Ef::SHACKLESHOT);
    s.observe(foe).stunned.assert_true();
    s.observe(sec).has_effect(Ef::SHACKLESHOT).assert_true();
    s.observe(sec).stunned.assert_false();
    s.advance(1.6.s());
    s.observe(sec).stunned.assert_true();
}

// =============================================================================
// 3. W — Powershot (`windrunner_powershot`)
// =============================================================================

/// Powershot rank sweep 1–4 (`CD 12/11/10/9s`, full damage `170/270/370/470`, slow `22/28/34/40%`
/// for `3s` Basic dispellable), `-15%` pierce decay on BOTH damage AND slow on 2nd hero (removed
/// by L15L), partial `0.5s` channel scaling on BOTH damage AND slow, arrow width `125` + Chasm
/// Stone `+40` boundary, tree cutting, L10R `+1s` slow (`4s`), and BKB takes reduced Magical dmg
/// with dormant slow resuming after 9s BKB expires.
#[test]
fn windrunner_powershot_ranks_partial_pierce_width_trees_talents_and_bkb() {
    let (mut s, [wr, f1, f2]) = arena_passive([
        me().level(20),
        Seat::dire(Hero::SVEN)
            .east(350)
            .item("item_black_king_bar")
            .items([Item::HEART; 4]),
        Seat::dire(Hero::SVEN).east(600).items([Item::HEART; 4]),
    ]);

    let raw_dmgs: [i32; 4] = [170, 270, 370, 470];
    let slows: [i32; 4] = [22, 28, 34, 40];
    let cds: [f64; 4] = [12.0, 11.0, 10.0, 9.0];
    for i in 0..4 {
        s.hero(wr).learn(Ab::POWERSHOT, 1);
        s.hero(wr).refresh_hero(true, true);
        s.dispel(f1, false, false);
        s.dispel(f2, false, false);
        let m = s.checkpoint();
        s.hero(wr).cast_on(Ab::POWERSHOT, arena_east(600));
        s.advance(0.1.s());
        s.observe(wr)
            .ability(Ab::POWERSHOT)
            .cooldown
            .assert_in(Interval::data(
                "Powershot rank CD",
                ((cds[i] - 0.5).s())..=(cds[i].s()),
            ));
        s.wait_for_effect(f2, Ef::POWERSHOT_SLOW, 2.0.s());
        let exp1 = (raw_dmgs[i] * 73 + 50) / 100;
        let exp2 = (raw_dmgs[i] * 85 * 73 + 5000) / 10_000;
        s.observe_damage_since(m, f1).assert_in(Interval::data(
            "Powershot 1st target full damage (27% MR)",
            (exp1 - 4)..=(exp1 + 4),
        ));
        s.observe_damage_since(m, f2).assert_in(Interval::data(
            "Powershot 2nd target -15% pierce decay (27% MR)",
            (exp2 - 4)..=(exp2 + 4),
        ));
        s.observe(f1).move_speed.assert_ratio(
            325 * (100 - slows[i]),
            100,
            "Powershot rank slow on 1st target",
        );
        // The 2nd target's -15% decayed slow is a whole percent only at R4 (34%); the fractional
        // R1..R3 decays are pinned in `windrunner_powershot_pierce_slow_preserves_fraction`.
        if slows[i] * 85 % 100 == 0 {
            s.observe(f2).move_speed.assert_ratio(
                325 * (10_000 - slows[i] * 85),
                10_000,
                "Powershot 2nd target slow decays by -15% (R4: 40% * 0.85 = 34%)",
            );
        }
        // Basic dispellable slow!
        s.dispel(f1, false, false);
        s.observe(f1).has_effect(Ef::POWERSHOT_SLOW).assert_false();
    }

    // Partial channel (~0.5s early stop): deals ~50% damage AND weaker slow (~20% instead of 40%)!
    s.hero(wr).refresh_hero(true, true);
    s.dispel(f1, false, false);
    let m_part = s.checkpoint();
    s.hero(wr).cast_on(Ab::POWERSHOT, arena_east(600));
    s.advance(0.5.s());
    s.hero(wr).stop().hold();
    s.wait_for_damage_on(wr, f1, 1.0.s());
    // The stop lands 15..16 ticks into the 1.0 s channel (+-1 frame): 343 * 15/30..16/30.
    s.observe_damage_since(m_part, f1).assert_in(Interval::data(
        "Half-charged Powershot: 470 * 0.73 * (15..16)/30 = 171.5..183 (+-1 rounding)",
        170..=184,
    ));
    s.observe(f1).move_speed.assert_in(Interval::data(
        "Half-charged Powershot slow: 325 * (1 - 0.40 * (15..16)/30) = 255.67..260",
        Fixed::from_ratio(2556, 10)..=Fixed::from_ratio(2601, 10),
    ));

    // Arrow width boundary (`arrow_width = 125` + 24 hull = 149u): misses at dy=170, hits with Chasm Stone (+40 -> 189u)!
    s.hero(f2).at(arena_offset(600, 170)).hold();
    s.hero(wr).refresh_hero(true, true);
    let m_w0 = s.checkpoint();
    s.hero(wr).cast_on(Ab::POWERSHOT, arena_east(600));
    s.wait_for_damage_on(wr, f1, 2.0.s());
    s.advance(0.3.s());
    s.observe_damage_since(m_w0, f2).assert_eq(0);

    s.hero(wr).item("item_chasm_stone").refresh_hero(true, true);
    let m_w1 = s.checkpoint();
    s.hero(wr).cast_on(Ab::POWERSHOT, arena_east(600));
    s.wait_for_damage_on(wr, f2, 2.0.s());
    s.observe_damage_since(m_w1, f2).assert_in(Interval::data(
        "Chasm Stone +40 AoE widens Powershot arrow to hit dy=170",
        285..=300,
    ));
    s.hero(f2).at(arena_east(600)).hold();

    // L15L (removes -15% pierce decay -> f2 takes full 343 & full 40% slow!) + L10R (+1s slow -> 4.0s!).
    s.hero(wr)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<2>())
        .refresh_hero(true, true);
    s.dispel(f1, false, false);
    s.dispel(f2, false, false);
    let m_tal = s.checkpoint();
    s.hero(wr).cast_on(Ab::POWERSHOT, arena_east(600));
    s.wait_for_effect(f2, Ef::POWERSHOT_SLOW, 2.0.s());
    s.observe_damage_since(m_tal, f2).assert_in(Interval::data(
        "L15L removes Powershot pierce decay (f2 takes full 470 * 0.73 ~ 343)",
        338..=348,
    ));
    s.observe(f2)
        .move_speed
        .assert_ratio(325 * 60, 100, "L15L gives f2 full -40% slow (195 MS)");
    s.advance(3.4.s());
    s.observe(f1).has_effect(Ef::POWERSHOT_SLOW).assert_true();
    s.advance(0.9.s());
    s.observe(f1).has_effect(Ef::POWERSHOT_SLOW).assert_false();

    // Tree cutting: plant a tree behind f1 at east(550), fell it with Powershot, then verify Shackleshot does NOT latch!
    s.hero(f2).at(arena_east(1400)).hold();
    s.hero(wr)
        .learn(Ab::SHACKLESHOT, 4)
        .refresh_hero(true, true);
    s.plant_tree(wr, arena_east(550));
    s.hero(wr).cast_on(Ab::POWERSHOT, arena_east(800));
    s.wait_for_damage_on(wr, f1, 2.0.s());
    s.advance(0.2.s());
    s.hero(wr).cast_on(Ab::SHACKLESHOT, f1).until_cast();
    s.wait_for_status(f1, StatusFlags::STUNNED, 1.s());
    s.observe(f1).has_effect(Ef::SHACKLESHOT).assert_false();
    s.dispel(f1, true, false);

    // BKB (9s): takes 60%-reduced Magical dmg (470 * 0.292 = 137), slow dormant during BKB and resumes after!
    s.hero(wr).refresh_hero(true, true);
    s.hero(f1).use_item("item_black_king_bar").until_cast();
    s.advance(6.8.s()); // 2.2s BKB left -> 1s channel + 0.1s flight leaves 1.1s BKB; 4.0s L10R slow outlasts BKB!
    let m_bkb = s.checkpoint();
    s.hero(wr).cast_on(Ab::POWERSHOT, arena_east(600));
    s.wait_for_effect(f1, Ef::POWERSHOT_SLOW, 2.0.s());
    s.observe(f1).move_speed.assert_eq(fx(325));
    s.observe_damage_since(m_bkb, f1).assert_in(Interval::data(
        "R4 Powershot through BKB: 470 * 0.292 ~ 137",
        133..=142,
    ));
    s.advance(1.6.s());
    s.observe(f1).move_speed.assert_ratio(
        325 * 60,
        100,
        "Dormant Powershot -40% slow resumes after 9s BKB expires",
    );
}

/// Backpacking Kaya & Sange (`+10%` spell amp) mid-flight of Powershot (`1500u` = `0.5s` flight):
/// live Dota 7029 evaluates dynamically on impact (`378` -> `343`).
/// Control: K&S-kept Powershot (`378`) passes in both engines.
#[test]
fn windrunner_powershot_kaya_backpack_mid_flight() {
    let (mut s, [wr, foe]) = duel(
        me().level(18)
            .learn(Ab::POWERSHOT, 4)
            .item("item_kaya_and_sange"),
        Seat::dire(Hero::SVEN).east(1500).items([Item::HEART; 4]),
    );

    // Control with K&S kept: 470 * 1.10 * 0.73 = 377.4 -> 378!
    let m_ctrl = s.checkpoint();
    s.hero(wr).cast_on(Ab::POWERSHOT, arena_east(1500));
    s.wait_for_damage_on(wr, foe, 2.0.s());
    s.observe_damage_since(m_ctrl, foe)
        .assert_in(Interval::data(
            "Powershot with K&S kept: 470 * 1.10 * 0.73 ~ 378",
            373..=382,
        ));

    // Fire full-channel Powershot, backpack K&S at +1.05s (mid-flight to east(1500)):
    // dynamic = 470 * 0.73 = 343, where a snapshot would give 378.
    s.hero(wr).refresh_hero(true, true);
    let m_bp = s.checkpoint();
    s.hero(wr).cast_on(Ab::POWERSHOT, arena_east(1500));
    s.advance(1.05.s());
    s.hero(wr).backpack("item_kaya_and_sange", 0);
    s.wait_for_damage_on(wr, foe, 1.5.s());
    s.observe_damage_since(m_bp, foe).assert_in(Interval::data(
        "Powershot with K&S backpacked mid-flight: 470 * 0.73 ~ 343 (snapshot = 378)",
        338..=348,
    ));
}

/// L25R Powershot execute (`10..16%` HP): kills low-HP hero outright, decays per pierced creep
/// (hero survives at `15%` HP after 3 creeps pierced!), respects Shallow Grave, Battle Trance,
/// Medusa Mana Shield, and does not inflate Spectre Dispersion!
#[test]
fn windrunner_powershot_l25r_execute_pierce_grave_trance_mana_shield_and_dispersion() {
    let (mut s, [wr, troll, dazzle, medusa, spec]) = arena_passive([
        me().level(30)
            .learn(Ab::POWERSHOT, 4)
            .talent(TalentSlot::of::<7>()),
        Seat::dire(Hero::TROLL_WARLORD)
            .east(500)
            .level(20)
            .learn(Ab::BATTLE_TRANCE, 1)
            .items([Item::HEART; 4]),
        Seat::dire(Hero::DAZZLE)
            .offset(400, -250)
            .level(7)
            .learn(Ab::SHALLOW_GRAVE, 4),
        Seat::dire(Hero::MEDUSA).offset(0, 400).level(10),
        Seat::dire(Hero::SPECTRE)
            .offset(350, -275)
            .level(10)
            .learn(Ab::DISPERSION, 4),
    ]);

    // 1. Shallow Grave prevents L25R execute!
    s.hero(troll).set_pools(14, 100);
    s.hero(dazzle)
        .cast_on(Ab::SHALLOW_GRAVE, troll)
        .until_effect(troll, Ef::SHALLOW_GRAVE);
    s.hero(wr).cast_on(Ab::POWERSHOT, arena_east(500));
    s.advance(1.6.s());
    s.observe(troll).alive.assert_true();

    // 2. Battle Trance prevents L25R execute!
    s.wait_for_effect_end(troll, Ef::SHALLOW_GRAVE, 6.s());
    s.hero(wr).refresh_hero(true, true);
    s.hero(troll).set_pools(14, 100);
    s.hero(troll).cast(Ab::BATTLE_TRANCE).until_cast();
    s.hero(wr).cast_on(Ab::POWERSHOT, arena_east(500));
    s.advance(1.6.s());
    s.observe(troll).alive.assert_true();

    // 3. Pierce decay reduces 16% execute threshold (3 creeps in front -> 16% * 0.85^3 = 9.8% -> survives at 15% HP!).
    s.wait_for_effect_end(troll, Ef::BATTLE_TRANCE, 7.s());
    s.hero(wr).refresh_hero(true, true);
    let c1 = s.spawn_demo_melee_creep(wr, Team::Dire, arena_east(140));
    let c2 = s.spawn_demo_melee_creep(wr, Team::Dire, arena_east(240));
    let c3 = s.spawn_demo_melee_creep(wr, Team::Dire, arena_east(340));
    s.unit(c1).stop().hold();
    s.unit(c2).stop().hold();
    s.unit(c3).stop().hold();
    s.hero(troll).set_pools(15, 100);
    s.hero(wr).cast_on(Ab::POWERSHOT, arena_east(500));
    s.advance(1.6.s());
    s.observe(troll).alive.assert_true();

    // 4. Unpierced L25R Powershot executes Troll at 15% HP cleanly!
    s.hero(wr).refresh_hero(true, true);
    s.unit(c1).at(arena_east(1300)).hold();
    s.unit(c2).at(arena_east(1400)).hold();
    s.unit(c3).at(arena_east(1500)).hold();
    s.hero(troll).set_pools(15, 100);
    s.hero(wr).cast_on(Ab::POWERSHOT, arena_east(500));
    s.wait_for_death(troll, 2.0.s());
    s.observe(troll).alive.assert_false();

    // 5. Medusa Mana Shield absorbs damage so Medusa stays above 16% HP and is NOT executed!
    s.hero(wr).refresh_hero(true, true);
    s.hero(medusa).set_pools(35, 100);
    s.hero(wr).cast_on(Ab::POWERSHOT, arena_offset(0, 400));
    s.advance(1.6.s());
    s.observe(medusa).alive.assert_true();

    // 6. Spectre Dispersion (HP-loss reflection): control hit at 100% HP drops L30 WR (2060 HP) by
    // ~35..65 HP; L25R execute at 30% HP (normal hit drops Spectre from 312 HP to ~35 HP, then L25R
    // executes her) reflects the SAME normal share (~35..65 HP), NOT inflated execute damage!
    s.hero(wr).refresh_hero(true, true).set_pools(100, 100);
    s.hero(wr).cast_on(Ab::POWERSHOT, arena_offset(350, -275));
    s.wait_for_damage_on(wr, spec, 2.0.s());
    s.advance(0.1.s());
    s.observe(spec).alive.assert_true();
    s.observe(wr).hp.assert_in(Interval::data(
        "Control: Spectre Dispersion reflects non-lethal Powershot share (2060 - ~40 HP)",
        1950..=2045,
    ));

    s.hero(wr).refresh_hero(true, true).set_pools(100, 100);
    s.hero(spec).set_pools(30, 100);
    s.hero(wr).cast_on(Ab::POWERSHOT, arena_offset(350, -275));
    s.wait_for_death(spec, 2.0.s());
    s.advance(0.1.s());
    s.observe(spec).alive.assert_false();
    s.observe(wr).hp.assert_in(Interval::data(
        "Spectre Dispersion reflects normal Powershot share on L25R execute, not inflated execute damage",
        1950..=2045,
    ));
}

// =============================================================================
// 4. E — Windrun (`windrunner_windrun`) & D — Shard Gale Force (`windrunner_gale_force`)
// =============================================================================

/// Windrun rank sweep 1–4 (`CD 14/13/12/11s`, `+50%` MS, `100%` evasion beaten by MKB True
/// Strike, `phased == false`, duration `3/4/5/6s` + L10L `+0.75s` = `6.75s`, Basic dispellable),
/// plus Shard Gale Force (`CD 25s`, pushes non-BKB enemy `~240u/s`, blocked by BKB!).
#[test]
fn windrunner_windrun_ranks_evasion_mkb_l10l_dispel_and_shard_gale_force() {
    let (mut s, [wr, foe]) = duel(
        me().level(12).shard(),
        Seat::dire(Hero::SVEN)
            .east(150)
            .item("item_monkey_king_bar")
            .item("item_black_king_bar")
            .items([Item::HEART; 4]),
    );
    s.hero(foe).backpack("item_monkey_king_bar", 0);
    s.advance(0.1.s());

    // Rank 1..=4 CD (14/13/12/11s), phased == false, +50% MS (+35% Tailwind = 185%), Basic dispellable!
    let cds: [f64; 4] = [14.0, 13.0, 12.0, 11.0];
    for (i, &cd) in cds.iter().enumerate() {
        s.hero(wr).learn(Ab::WINDRUN, 1);
        s.hero(wr).refresh_hero(true, true);
        s.dispel(wr, false, true);
        s.hero(wr).cast(Ab::WINDRUN).until_effect(wr, Ef::WINDRUN);
        s.observe(wr)
            .ability(Ab::WINDRUN)
            .cooldown
            .assert_in(Interval::data(
                "Windrun rank CD",
                ((cd - 0.5).s())..=(cd.s()),
            ));
        s.observe(wr).phased.assert_false();
        s.observe(wr).move_speed.assert_ratio(
            285 * 185,
            100,
            "Windrun (+50%) + Tailwind (+35%) = 185%",
        );
        if i == 0 {
            s.dispel(wr, false, true);
            s.observe(wr).has_effect(Ef::WINDRUN).assert_false();
        }
    }

    // 100% evasion: Sven without MKB deals 0 damage across 2.5s of attacks!
    s.hero(wr).refresh_hero(true, true);
    s.hero(wr).cast(Ab::WINDRUN).until_effect(wr, Ef::WINDRUN);
    let m_ev = s.checkpoint();
    s.hero(foe).attack(wr);
    s.advance(2.5.s());
    s.hero(foe).stop().hold();
    s.observe_damage_since(m_ev, wr).assert_eq(0);

    // MKB True Strike pierces Windrun evasion!
    s.hero(foe).unbackpack("item_monkey_king_bar", 0);
    s.advance(6.2.s());
    s.hero(wr).refresh_hero(true, true);
    s.hero(wr).cast(Ab::WINDRUN).until_effect(wr, Ef::WINDRUN);
    let m_mkb = s.checkpoint();
    s.hero(foe).attack(wr);
    s.wait_for_damage_on(foe, wr, 3.s());
    s.hero(foe).stop().hold();
    s.observe_damage_since(m_mkb, wr).assert_in(Interval::data(
        "MKB True Strike pierces Windrun 100% evasion",
        30..=300,
    ));

    // L10L (+0.75s -> 6.75s Windrun): still active at +6.3s, gone by +7.0s!
    s.dispel(wr, false, true);
    s.hero(wr)
        .talent(TalentSlot::of::<0>())
        .refresh_hero(true, true);
    s.hero(wr).cast(Ab::WINDRUN).until_effect(wr, Ef::WINDRUN);
    s.advance(6.3.s());
    s.observe(wr).has_effect(Ef::WINDRUN).assert_true();
    s.advance(0.75.s());
    s.observe(wr).has_effect(Ef::WINDRUN).assert_false();

    // Shard Gale Force (25s CD): pushes non-BKB enemy ~240u in 1.0s (direction checked by radius
    // because VScript vector-target end position is ignored on Gale Force in Source 2).
    s.hero(foe).at(arena_east(400)).hold();
    s.hero(wr)
        .cast_vector(Ab::GALE_FORCE, arena_east(400), arena_east(600))
        .until_cast();
    s.observe(wr)
        .ability(Ab::GALE_FORCE)
        .cooldown
        .assert_in(Interval::data(
            "Shard Gale Force 25s CD",
            24.0.s()..=25.0.s(),
        ));
    s.advance(1.0.s());
    s.observe(foe).pos.assert_outside(arena_east(400), fx(200));
    s.observe(foe).pos.assert_within(
        arena_east(400),
        Interval::data("Shard Gale Force 1.0s push <= 270u", fx(0)..=fx(270)),
    );
    // Wait past 3.0s zone + 0.5s aura linger before BKB test!
    s.advance(3.2.s());

    s.hero(wr).refresh_hero(true, true);
    s.hero(foe).at(arena_east(400)).hold();
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(wr)
        .cast_vector(Ab::GALE_FORCE, arena_east(400), arena_east(600))
        .until_cast();
    s.advance(1.0.s());
    s.observe(foe).pos.assert_eq(arena_east(400));
}

/// Powershot's `-15%` pierce decay keeps the fractional slow percent on live Dota 7029.
/// - 2nd target (BoT2 Sven, `435` MS) at R1..R3: `22/28/34% * 0.85 = 18.7/23.8/28.9%` ->
///   `353.655 / 331.47 / 309.285` MS live.
/// - Control: at R4 the decay is whole (`40% * 0.85 = 34%`) -> `287.1` MS in both engines.
/// - 5th target at R4 (after 3 creeps): `40% * 0.85^4 = 20.88025%` -> `344.17` MS live.
#[test]
fn windrunner_powershot_pierce_slow_preserves_fraction() {
    let (mut s, [wr, f1, f2]) = arena_passive([
        me().level(10),
        Seat::dire(Hero::SVEN)
            .east(200)
            .item("item_travel_boots_2")
            .items([Item::HEART; 4]),
        Seat::dire(Hero::SVEN)
            .east(600)
            .item("item_travel_boots_2")
            .items([Item::HEART; 4]),
    ]);
    // 2nd-target MS = 435 * (1 - slow * 0.85) as an exact ratio over 2000 per rank.
    let second_target: [(i32, &str); 4] = [
        (707_310, "R1 2nd target: 435 * (1 - 0.187) = 353.655"),
        (662_940, "R2 2nd target: 435 * (1 - 0.238) = 331.47"),
        (618_570, "R3 2nd target: 435 * (1 - 0.289) = 309.285"),
        (574_200, "Control R4 2nd target: 435 * (1 - 0.34) = 287.1"),
    ];
    for &(ms_x2000, source) in &second_target {
        s.hero(wr).learn(Ab::POWERSHOT, 1).refresh_hero(true, true);
        s.dispel(f1, false, false);
        s.dispel(f2, false, false);
        s.hero(wr).cast_on(Ab::POWERSHOT, arena_east(700));
        s.wait_for_effect(f2, Ef::POWERSHOT_SLOW, 2.0.s());
        s.observe(f2)
            .move_speed
            .assert_ratio(ms_x2000, 2000, source);
    }

    // 5th target at R4 after f1 + 3 creeps: 40% * 0.85^4 = 20.88025% -> 344.17 MS.
    s.hero(wr).refresh_hero(true, true);
    s.dispel(f1, false, false);
    s.dispel(f2, false, false);
    let c1 = s.spawn_demo_melee_creep(wr, Team::Dire, arena_east(300));
    let c2 = s.spawn_demo_melee_creep(wr, Team::Dire, arena_east(380));
    let c3 = s.spawn_demo_melee_creep(wr, Team::Dire, arena_east(460));
    s.unit(c1).stop().hold();
    s.unit(c2).stop().hold();
    s.unit(c3).stop().hold();
    s.hero(wr).cast_on(Ab::POWERSHOT, arena_east(700));
    s.wait_for_effect(f2, Ef::POWERSHOT_SLOW, 2.0.s());
    s.observe(f1).move_speed.assert_eq(fx(261));
    s.observe(f2).move_speed.assert_in(Interval::data(
        "5th target: 435 * (1 - 0.40 * 0.85^4) = 344.17 (whole-percent truncation gives 348.0)",
        Fixed::from_ratio(34_400, 100)..=Fixed::from_ratio(34_434, 100),
    ));
}

// =============================================================================
// 5. R — Focus Fire (`windrunner_focusfire`) & Cancel (`windrunner_focusfire_cancel`)
// =============================================================================

/// Focus Fire (`CD 50/40/30s`, `+350/425/500` AS, `-18%` / L20L `-10%` single-hit dmg, `75%`
/// Desolator corruption `-4.5` armor, fires while moving, pierces BKB, undispellable, Linken's
/// block, Lotus Orb reflection, and L25L `-16s` CD on real kill).
#[test]
fn windrunner_focusfire_ranks_damage_l20l_move_desolator_bkb_linkens_lotus_and_l25l() {
    let (mut s, [wr, lina, sven]) = arena_passive([
        me().level(25),
        lina_at(450).items([Item::HEART; 6]),
        Seat::dire(Hero::SVEN)
            .offset(350, -275)
            .item(Item::LINKENS_SPHERE)
            .item(Item::LOTUS_ORB)
            .item("item_black_king_bar")
            .items([Item::HEART; 4]),
    ]);

    // 1. Linken's Sphere blocks Focus Fire on clean WR (no active Focus Fire yet!).
    s.hero(wr).learn(Ab::FOCUSFIRE, 1);
    s.hero(wr).cast_on(Ab::FOCUSFIRE, sven).until_cast();
    s.advance(0.2.s());
    s.observe(wr).has_effect(Ef::FOCUSFIRE).assert_false();

    // 2. Lotus Orb reflects Focus Fire onto Sven (Linken's on CD)!
    s.hero(wr).refresh_hero(true, true);
    s.hero(sven).use_item_on(Item::LOTUS_ORB, sven).until_cast();
    s.hero(wr)
        .cast_on(Ab::FOCUSFIRE, sven)
        .until_effect(wr, Ef::FOCUSFIRE);
    s.observe(sven).has_effect(Ef::FOCUSFIRE).assert_true();

    // 3. Rank 1..=3 CD sweep (50/40/30s) + exact single-hit dmg before (-18%) vs after L20L (-10%)!
    // Move sven out of range so reflected Focus Fire cannot hit WR during remaining tests.
    s.hero(sven).at(arena_east(1550)).hold();
    s.hero(wr)
        .item("item_rapier")
        .item("item_rapier")
        .refresh_hero(true, true);
    let cds: [f64; 3] = [50.0, 40.0, 30.0];
    for (i, &cd) in cds.iter().enumerate() {
        if i > 0 {
            s.hero(wr).learn(Ab::FOCUSFIRE, 1);
        }
        s.hero(wr).refresh_hero(true, true);
        s.hero(wr).cast_on(Ab::FOCUSFIRE, lina).until_cast();
        s.observe(wr)
            .ability(Ab::FOCUSFIRE)
            .cooldown
            .assert_in(Interval::data(
                "Focus Fire rank CD",
                ((cd - 0.6).s())..=(cd.s()),
            ));
    }

    // Exact 1st-hit damage on ranged Lina (3.5 armor -> 0.8264) before vs after L20L (+8% -> -10%):
    // L25 WR (~140 avg) + 2 Rapiers (+700) = ~840 raw ->
    // Base (-18%): 840 * 0.82 * 0.8264 = 569; L20L (-10%): 840 * 0.90 * 0.8264 = 625!
    s.hero(wr).at(ARENA_WEST).hold();
    s.hero(lina).at(arena_east(1350)).hold();
    s.advance(1.4.s());
    s.hero(wr).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(lina).at(arena_east(450)).hold().set_pools(100, 100);
    let m_base = s.checkpoint();
    s.hero(wr).cast_on(Ab::FOCUSFIRE, lina).until_cast();
    s.wait_for_damage_on(wr, lina, 1.5.s());
    s.observe_damage_since(m_base, lina)
        .assert_in(Interval::data(
            "R3 Focus Fire 1st hit (-18%): ~840 * 0.82 * 0.8264 ~ 569",
            550..=590,
        ));

    s.hero(wr).at(ARENA_WEST).hold();
    s.hero(lina).at(arena_east(1350)).hold();
    s.advance(1.4.s());
    s.hero(wr)
        .at(ARENA_WEST)
        .hold()
        .talent(TalentSlot::of::<4>())
        .refresh_hero(true, true);
    s.hero(lina).at(arena_east(450)).hold().set_pools(100, 100);
    let m_l20 = s.checkpoint();
    s.hero(wr).cast_on(Ab::FOCUSFIRE, lina).until_cast();
    s.wait_for_damage_on(wr, lina, 1.5.s());
    s.observe_damage_since(m_l20, lina)
        .assert_in(Interval::data(
            "L20L Focus Fire 1st hit (-10%): ~840 * 0.90 * 0.8264 ~ 625",
            605..=645,
        ));

    // 4. Desolator corruption scaled to 75% (-4.5 armor on Sven -> 11.333), pierces BKB,
    // undispellable, and continues firing while WR walks North!
    s.hero(wr).at(ARENA_WEST).hold();
    s.hero(lina).at(arena_east(1350)).hold();
    s.advance(1.4.s());
    s.hero(wr)
        .at(ARENA_WEST)
        .hold()
        .item("item_desolator")
        .refresh_hero(true, true);
    s.hero(sven)
        .at(arena_east(450))
        .hold()
        .use_item("item_black_king_bar")
        .until_cast();
    s.hero(wr)
        .cast_on(Ab::FOCUSFIRE, sven)
        .until_effect(wr, Ef::FOCUSFIRE);
    s.wait_for_effect(sven, Ef::DESOLATOR_CORRUPTION, 1.5.s());
    // Sven base 3.0 + Lotus 10.0 + Linken's (17 AGI -> 17/6) - 4.5 (75% Desolator) = 34/3 = 11.3333!
    s.observe(sven).armor.assert_ratio(
        34,
        3,
        "Focus Fire scales Desolator -6 armor to 75% (-4.5 -> 15.833 - 4.5 = 11.333)",
    );
    s.dispel(wr, true, true);
    s.observe(wr).has_effect(Ef::FOCUSFIRE).assert_true();

    let m_move = s.checkpoint();
    s.hero(wr).move_to(arena_offset(0, 300));
    s.advance(1.0.s());
    s.hero(wr).hold();
    s.observe(wr).pos.assert_outside(ARENA_WEST, fx(150));
    s.observe_damage_since(m_move, sven)
        .assert_in(Interval::data(
            "Focus Fire continues rapid attacks while Windranger moves",
            500..=7000,
        ));

    // 5. L25L (-16s CD on kill): killing Lina cuts R3 30s CD down to <= 14s!
    s.hero(wr)
        .at(ARENA_WEST)
        .hold()
        .talent(TalentSlot::of::<6>())
        .refresh_hero(true, true);
    s.hero(sven).at(arena_east(1500)).hold();
    s.hero(lina).at(arena_east(450)).hold().set_pools(2, 100);
    s.hero(wr).cast_on(Ab::FOCUSFIRE, lina).until_cast();
    s.wait_for_death(lina, 1.5.s());
    s.observe(wr)
        .ability(Ab::FOCUSFIRE)
        .cooldown
        .assert_in(Interval::data(
            "L25L reduces Focus Fire 30s CD by 16s on kill (<= 14s)",
            12.0.s()..=14.5.s(),
        ));
}

/// `windrunner_focusfire_cancel` stays hidden (`IsHidden() == true`) and uncastable during Focus
/// Fire in Dota 7.42a build 7029: attempting to cast/toggle it leaves `Ef::FOCUSFIRE` active and
/// Focus Fire keeps firing (`~300..400` damage over `1.0s`); `dotaoss` (`config/ability.rs:1225`,
/// `systems/windrunner.rs:543`) accepts `FOCUSFIRE_CANCEL`, strips `Ef::FOCUSFIRE` (`false`), and
/// stops all Focus Fire damage (`0`).
/// Control: Focus Fire deals damage over `0.7s` and applies `Ef::FOCUSFIRE` in both engines.
#[test]
fn windrunner_focusfire_cancel_stays_hidden_and_does_not_stop_focusfire() {
    let (mut s, [wr, foe]) = duel(
        me().level(18).learn(Ab::FOCUSFIRE, 3),
        lina_at(450).items([Item::HEART; 4]),
    );

    // Control: Focus Fire applies Ef::FOCUSFIRE and deals damage over 0.7s in both engines.
    let m_on = s.checkpoint();
    s.hero(wr)
        .cast_on(Ab::FOCUSFIRE, foe)
        .until_effect(wr, Ef::FOCUSFIRE);
    s.advance(0.7.s());
    s.observe(wr).has_effect(Ef::FOCUSFIRE).assert_true();
    s.observe_damage_since(m_on, foe).assert_in(Interval::data(
        "one Focus Fire hit in 0.7 s live and two in dotaoss (`windrunner_focusfire_draws_its_first_arrow`), 74..84 each",
        74..=168,
    ));

    // Attempting FOCUSFIRE_CANCEL at +0.7s does nothing on live Dota 7029. It is held off the bar
    // there and here, so no order can even name it (its bar: `legacy_non_vscript`), and Focus Fire
    // keeps firing over [1.2s..2.2s].
    s.observe(wr)
        .ability(Ab::FOCUSFIRE_CANCEL)
        .on
        .assert_false();
    s.advance(0.5.s());
    let m_after = s.checkpoint();
    s.advance(1.0.s());
    s.observe(wr).has_effect(Ef::FOCUSFIRE).assert_true();
    s.observe_damage_since(m_after, foe)
        .assert_in(Interval::data(
            "Focus Fire keeps firing: 4..5 hits in 1.0 s (0.2..0.25 s cadence), 74..84 per hit",
            296..=420,
        ));
}

/// Focus Fire L25L `-16s` cooldown reduction triggers on Aegis death, too (`30s - 16s - 6.5s = 7.5s`
/// remaining after 5s reincarnation).
/// Controls: target reincarnates alive (`alive == true`) and L25L reduces CD on real kill.
#[test]
fn windrunner_focusfire_l25l_triggers_on_aegis_death() {
    let (mut s, [wr, real_foe, foe]) = arena_passive([
        me().level(25)
            .learn(Ab::FOCUSFIRE, 3)
            .talent(TalentSlot::of::<6>())
            .item("item_rapier"),
        lina_at(450),
        // Hearts keep the reincarnated Lina alive through the remaining ~1 s of Focus Fire, so a
        // second kill cannot cut the cooldown again.
        lina_at(1400).item("item_aegis").items([Item::HEART; 4]),
    ]);

    // Control: L25L talent IS active and reduces R3 30s CD by 16s on a real kill.
    s.hero(real_foe).set_pools(2, 100);
    s.hero(wr).cast_on(Ab::FOCUSFIRE, real_foe).until_cast();
    s.wait_for_death(real_foe, 1.5.s());
    s.observe(wr)
        .ability(Ab::FOCUSFIRE)
        .cooldown
        .assert_in(Interval::data(
            "Control: 30 s - 16 s L25L - 0.2..0.8 s from cast to the killing hit",
            13.2.s()..=13.8.s(),
        ));

    // Kill the Aegis holder with Focus Fire: -16s CD again (~7.5s left after 6.5s elapsed).
    s.hero(wr).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(foe).at(arena_east(450)).hold().set_pools(5, 100);
    s.hero(wr).cast_on(Ab::FOCUSFIRE, foe).until_cast();
    s.advance(1.5.s());
    s.advance(5.0.s());
    s.observe(foe).alive.assert_true();
    s.observe(wr)
        .ability(Ab::FOCUSFIRE)
        .cooldown
        .assert_in(Interval::data(
            "30 s - 16 s L25L - 6.5 s observed after cast (+-3 ticks): 7.4..7.6 s (no cut: 23.5 s)",
            7.3.s()..=7.6.s(),
        ));
}

// =============================================================================
// 6. Cross-mechanics — TP Scroll channel
// =============================================================================

/// TP Scroll destination far from `arena_east(1500)`, so its landing never counts toward the
/// multi-TP channel penalty (`1600u`) of a teleport aimed east.
const FAR_TP: Vec2 = arena_offset(-6000, -4000);

/// Live Dota 7029: casting the `IMMEDIATE` (no `IGNORE_CHANNEL`) Windrun while channeling a TP
/// Scroll is dropped on live — Windrun stays ready (`0s` CD, no buff) and the teleport completes
/// (`1741u` from `ARENA_WEST`). Control: a bare TP Scroll channel to another destination completes
/// in both engines.
#[test]
fn windrunner_windrun_mid_tp_scroll_is_dropped_and_tp_completes() {
    let (mut s, [wr, _foe]) = duel(
        me().level(10).learn(Ab::WINDRUN, 4).item("item_tpscroll"),
        lina_at(1600),
    );
    // Control: a bare TP Scroll channel completes in both engines.
    s.hero(wr).refresh_hero(true, true);
    s.advance(0.1.s());
    s.hero(wr).use_item_on("item_tpscroll", FAR_TP);
    s.advance(3.8.s());
    s.observe(wr).pos.assert_outside(ARENA_WEST, fx(500));

    // The first TP Scroll is consumed on live Dota 7029; grant a fresh one.
    s.hero(wr)
        .at(ARENA_WEST)
        .hold()
        .item("item_tpscroll")
        .refresh_hero(true, true);
    s.advance(0.1.s());
    s.hero(wr).use_item_on("item_tpscroll", arena_east(1500));
    s.advance(0.5.s());
    s.hero(wr).try_cast(Ab::WINDRUN).allow_rejected();
    s.advance(0.3.s());
    s.observe(wr).ability(Ab::WINDRUN).cooldown.assert_eq(0.s());
    s.observe(wr).has_effect(Ef::WINDRUN).assert_false();
    s.advance(3.0.s());
    s.observe(wr).pos.assert_outside(ARENA_WEST, fx(500));
}

/// Live Dota 7029: the multi-TP channel penalty (`+2s` for a teleport landing within `1600u`
/// of an allied teleport started in the last `25s`) also counts the hero's own earlier teleport:
/// a second TP Scroll to the same destination channels `5s` (landed between `+4.95s` and
/// `+5.1s`).
/// Controls: a first TP lands in `3s`, and an ally's recent TP to the same destination adds the
/// `+2s` penalty, in both engines.
#[test]
fn windrunner_repeat_tp_scroll_to_same_destination_takes_multi_tp_penalty() {
    let (mut s, [wr, ally, _foe]) = arena_passive([
        me().level(10).item("item_tpscroll"),
        Seat::rad(Hero::LINA)
            .at(arena_offset(0, 300))
            .item("item_tpscroll"),
        lina_at(1600),
    ]);
    s.hero(ally).refresh_hero(true, true);
    s.hero(wr).refresh_hero(true, true);
    s.advance(0.1.s());

    // Control: the ally's bare TP lands in 3 s; WR's TP to the same spot then channels 3 + 2 s.
    s.hero(ally).use_item_on("item_tpscroll", FAR_TP);
    s.advance(3.8.s());
    s.observe(ally).pos.assert_outside(ARENA_WEST, fx(500));
    s.hero(wr).use_item_on("item_tpscroll", FAR_TP);
    s.advance(4.5.s());
    s.observe(wr).pos.assert_eq(ARENA_WEST);
    s.advance(1.0.s());
    s.observe(wr).pos.assert_outside(ARENA_WEST, fx(500));

    // Control: WR's first TP to a new destination lands in 3 s (no recent teleport nearby).
    s.hero(wr)
        .at(ARENA_WEST)
        .hold()
        .item("item_tpscroll")
        .refresh_hero(true, true);
    s.advance(0.1.s());
    s.hero(wr).use_item_on("item_tpscroll", arena_east(1500));
    s.advance(3.8.s());
    s.observe(wr).pos.assert_outside(ARENA_WEST, fx(500));

    // WR's own second TP to that destination also channels 3 + 2 s.
    s.hero(wr)
        .at(ARENA_WEST)
        .hold()
        .item("item_tpscroll")
        .refresh_hero(true, true);
    s.advance(0.1.s());
    s.hero(wr).use_item_on("item_tpscroll", arena_east(1500));
    s.advance(4.5.s());
    s.observe(wr).pos.assert_eq(ARENA_WEST);
    s.advance(1.0.s());
    s.observe(wr).pos.assert_outside(ARENA_WEST, fx(500));
}

/// Live Dota 7029 RED: Focus Fire R3 fires at the exact attack rate of `100 + 55 AGI + 500` AS
/// (`1.5 s / 6.557 = 0.2288 s`): 10 hits land in the `2.4 s` after the first hit (11th at
/// `2.52 s`). `dotaoss` (`systems/windrunner.rs:942`) floors the interval to whole ticks
/// (`6.87 -> 6` ticks = `0.2 s`) and lands 12. One Divine Rapier keeps each hit within
/// `310..340` (live `328..335`), so 9 or 11 hits fall outside the 10-hit range.
/// Control: the first Focus Fire hit lands for the same damage range in both engines.
#[test]
fn windrunner_focusfire_attack_interval_keeps_fractional_ticks() {
    let (mut s, [wr, foe]) = duel(
        me().level(18).learn(Ab::FOCUSFIRE, 3).item("item_rapier"),
        Seat::dire(Hero::PUDGE).east(450).items([Item::HEART; 6]),
    );
    s.hero(wr).face_toward(foe);
    s.advance(0.3.s());
    let m_first = s.checkpoint();
    s.hero(wr)
        .cast_on(Ab::FOCUSFIRE, foe)
        .until_effect(wr, Ef::FOCUSFIRE);
    s.wait_for_damage_on(wr, foe, 2.s());
    s.observe_damage_since(m_first, foe)
        .assert_in(Interval::data(
            "Control: one Focus Fire hit, 310..340 (live 328..335, dotaoss 333)",
            310..=340,
        ));
    let m = s.checkpoint();
    s.advance(2.4.s());
    s.observe_damage_since(m, foe).assert_in(Interval::data(
        "10 Focus Fire hits in 2.4 s at 0.2288 s, 310..340 each (12 at a floored 0.2 s)",
        3100..=3400,
    ));
}

mod dotaoss_only;
mod legacy_non_vscript;

#[test]
fn windrunner_powershot_slows_for_its_whole_time_however_short_the_draw() {
    // KV: `slow_duration` 3; the draw scales the damage and the slow, not its time.
    let (mut s, [wr, sven]) = arena_passive([
        me().level(12).learn(Ab::POWERSHOT, 4),
        Seat::dire(Hero::SVEN).east(600).item(Item::HEART),
    ]);
    s.advance(100.ms());
    s.hero(wr)
        .cast_on(Ab::POWERSHOT, arena_east(600))
        .until_cast();
    s.advance(0.5.s());
    s.hero(wr).stop().hold();
    s.wait_for_damage_on(wr, sven, 1.s());
    s.advance(0.1.s());
    // Control: it slows.
    s.observe(sven).has_effect(Ef::POWERSHOT_SLOW).assert_true();
    s.advance(2.3.s());
    s.observe(sven).has_effect(Ef::POWERSHOT_SLOW).assert_true();
    s.advance(1.s());
    // Control: and ends.
    s.observe(sven)
        .has_effect(Ef::POWERSHOT_SLOW)
        .assert_false();
}

#[test]
fn windrunner_focusfire_draws_its_first_arrow() {
    let (mut s, [wr, foe]) = duel(
        me().level(18).learn(Ab::FOCUSFIRE, 3),
        lina_at(450).items([Item::HEART; 4]),
    );
    let mark = s.checkpoint();
    s.hero(wr)
        .cast_on(Ab::FOCUSFIRE, foe)
        .until_effect(wr, Ef::FOCUSFIRE);
    s.advance(400.ms());
    s.observe(wr).has_effect(Ef::FOCUSFIRE).assert_true();
    s.observe_damage_since(mark, foe).assert_eq(0);
    // Control: from the second arrow on both keep the same pace.
    s.advance(600.ms());
    let steady = s.checkpoint();
    s.advance(1.s());
    s.observe_damage_since(steady, foe)
        .assert_in(Interval::data(
            "4 or 5 arrows of 74..84 in a second",
            296..=420,
        ));
}

#[test]
fn windrunner_focusfire_l25l_does_not_reduce_cooldown_on_creep_kill() {
    // Live Dota 7029: L25L (`special_bonus_unique_windranger_2`, -18s Focus Fire CD on kill)
    // triggers ONLY on hero kills, NOT on lane creep kills.
    let (mut s, [wr, foe]) = duel(
        me().level(25).learn(Ab::FOCUSFIRE, 3).item("item_rapier"),
        Seat::dire(Hero::LINA).east(450).hp(80),
    );
    s.hero(wr).talent(TalentSlot::of::<6>());
    s.advance(100.ms());

    // Control: killing an enemy hero under Focus Fire reduces R3 CD (30s) by 16s (~13..14s).
    s.hero(wr).cast_on(Ab::FOCUSFIRE, foe).until_cast();
    s.wait_for_death(foe, 3.s());
    s.observe(wr)
        .ability(Ab::FOCUSFIRE)
        .cooldown
        .assert_in(Interval::data(
            "Control: L25L cuts R3 Focus Fire CD by 16s on hero kill",
            12.0.s()..=14.2.s(),
        ));

    // Killing an enemy lane creep under Focus Fire keeps full ~29s cooldown (no -18s cut).
    s.hero(wr).refresh_hero(true, true);
    let creep = s.spawn_demo_melee_creep(foe, Team::Dire, arena_east(350));
    s.set_hp(creep, 50);
    s.advance(100.ms());
    s.hero(wr).cast_on(Ab::FOCUSFIRE, creep).until_cast();
    s.advance(1.5.s());
    s.observe(wr)
        .ability(Ab::FOCUSFIRE)
        .cooldown
        .assert_in(Interval::data(
            "Creep kill does not trigger L25L Focus Fire CD reduction (~28.5s left)",
            27.5.s()..=29.5.s(),
        ));
}

#[test]
fn windrunner_focusfire_pauses_on_stop_order() {
    // Live Dota 7029: issuing a Stop order while Focus Fire is active pauses auto-firing.
    let (mut s, [wr, foe]) = duel(
        me().level(18).learn(Ab::FOCUSFIRE, 3),
        Seat::dire(Hero::PUDGE).east(450).items([Item::HEART; 4]),
    );
    s.advance(100.ms());

    // Control: Focus Fire fires and deals damage before Stop.
    let m_pre = s.checkpoint();
    s.hero(wr)
        .cast_on(Ab::FOCUSFIRE, foe)
        .until_effect(wr, Ef::FOCUSFIRE);
    s.wait_for_damage_on(wr, foe, 2.s());
    s.observe_damage_since(m_pre, foe).assert_in(Interval::data(
        "Control: Focus Fire deals attack damage",
        30..=300,
    ));

    // After Stop, Focus Fire pauses (0 attack damage over the next 1.0s).
    s.hero(wr).stop();
    s.advance(0.4.s()); // let any already-in-flight arrow land
    let m_post = s.checkpoint();
    s.advance(1.0.s());
    s.observe(wr).has_effect(Ef::FOCUSFIRE).assert_true();
    s.observe_damage_since(m_post, foe).assert_eq(0);
}

#[test]
fn windrunner_focusfire_pauses_on_hold_and_resumes_on_move() {
    let (mut s, [wr, foe]) = duel(
        me().level(18).learn(Ab::FOCUSFIRE, 3),
        Seat::dire(Hero::PUDGE).east(450).items([Item::HEART; 4]),
    );
    s.advance(100.ms());

    s.hero(wr)
        .cast_on(Ab::FOCUSFIRE, foe)
        .until_effect(wr, Ef::FOCUSFIRE);
    s.wait_for_damage_on(wr, foe, 2.s());

    // Hold pauses Focus Fire just like Stop.
    s.hero(wr).hold();
    s.advance(0.4.s());
    let m_hold = s.checkpoint();
    s.advance(1.0.s());
    s.observe(wr).has_effect(Ef::FOCUSFIRE).assert_true();
    s.observe_damage_since(m_hold, foe).assert_eq(0);

    // Issuing a Move order unpauses Focus Fire.
    let m_resume = s.checkpoint();
    s.hero(wr).move_to(arena_east(50));
    s.advance(1.2.s());
    s.observe(wr).has_effect(Ef::FOCUSFIRE).assert_true();
    s.observe_damage_since(m_resume, foe)
        .assert_in(Interval::data("Focus Fire resumes after Move", 100..=2000));
}

#[test]
fn windrunner_focusfire_keeps_firing_after_manta_glimpse_and_item_drop() {
    let (mut s, [wr, foe, disruptor]) = arena_passive([
        me().level(18)
            .learn(Ab::FOCUSFIRE, 3)
            .items(["item_manta", "item_branches"]),
        Seat::dire(Hero::PUDGE).east(450).items([Item::HEART; 4]),
        Seat::dire(Hero::DISRUPTOR)
            .east(550)
            .level(18)
            .learn(Ab::GLIMPSE, 4),
    ]);
    s.advance(100.ms());

    s.hero(wr)
        .cast_on(Ab::FOCUSFIRE, foe)
        .until_effect(wr, Ef::FOCUSFIRE);
    s.wait_for_damage_on(wr, foe, 2.s());

    // 1. Dropping an item sets UnitOrder::Stand internally, but must NOT pause Focus Fire.
    s.hero(wr).drop_item("item_branches", ARENA_WEST);
    s.advance(0.5.s());
    let m_drop = s.checkpoint();
    s.advance(1.5.s());
    s.observe(wr).has_effect(Ef::FOCUSFIRE).assert_true();
    s.observe_damage_since(m_drop, foe)
        .assert_in(Interval::data(
            "Focus Fire keeps firing after dropping an item",
            100..=3000,
        ));

    // 2. Disruptor Glimpse sets UnitOrder::Stand on arrival, but must NOT pause Focus Fire.
    s.hero(wr).move_to(arena_east(120));
    s.advance(0.6.s());
    s.hero(disruptor).cast_on(Ab::GLIMPSE, wr).until_cast();
    s.advance(2.2.s());
    let m_glimpse = s.checkpoint();
    s.advance(1.5.s());
    s.observe(wr).has_effect(Ef::FOCUSFIRE).assert_true();
    s.observe_damage_since(m_glimpse, foe)
        .assert_in(Interval::data(
            "Focus Fire keeps firing after Disruptor Glimpse",
            100..=3000,
        ));

    // 3. Manta Style sets UnitOrder::Stand internally, but must NOT pause Focus Fire.
    s.hero(wr).refresh_hero(true, true);
    s.hero(wr)
        .cast_on(Ab::FOCUSFIRE, foe)
        .until_effect(wr, Ef::FOCUSFIRE);
    s.hero(wr).use_item("item_manta").until_cast();
    s.advance(0.7.s());
    let m_manta = s.checkpoint();
    s.advance(1.5.s());
    s.observe(wr).has_effect(Ef::FOCUSFIRE).assert_true();
    s.observe_damage_since(m_manta, foe)
        .assert_in(Interval::data(
            "Focus Fire keeps firing after Manta Style",
            100..=3000,
        ));
}

#[test]
fn windrunner_focusfire_pauses_while_invisible() {
    // Live Dota 7029: becoming invisible (Shadow Blade) pauses Focus Fire auto-attacks so
    // Windranger remains invisible rather than immediately breaking stealth.
    let (mut s, [wr, foe]) = duel(
        me().level(18)
            .learn(Ab::FOCUSFIRE, 3)
            .item("item_invis_sword"),
        Seat::dire(Hero::PUDGE).east(450).items([Item::HEART; 4]),
    );
    s.advance(100.ms());

    // Control: Focus Fire lands attacks before Shadow Blade.
    let m_pre = s.checkpoint();
    s.hero(wr)
        .cast_on(Ab::FOCUSFIRE, foe)
        .until_effect(wr, Ef::FOCUSFIRE);
    s.wait_for_damage_on(wr, foe, 2.s());
    s.observe_damage_since(m_pre, foe).assert_in(Interval::data(
        "Control: Focus Fire deals damage before invis",
        30..=300,
    ));

    // Activate Shadow Blade (0.3s fade time): once invisible, Focus Fire pauses and stealth holds.
    s.hero(wr).use_item("item_invis_sword").until_cast();
    s.advance(0.8.s()); // fade time 0.3s + let in-flight arrows land
    let m_invis = s.checkpoint();
    s.advance(1.0.s());
    s.observe(wr).invisible.assert_true();
    s.observe_damage_since(m_invis, foe).assert_eq(0);
}

#[test]
fn windrunner_focusfire_cast_range_does_not_scale_with_aether_lens() {
    // Live Dota 7029: Aether Lens (+200) extends Shackleshot (800 -> 1000) so it casts immediately
    // at 900u, whereas Focus Fire stays at Windranger's attack range (600u) and must walk from
    // 750u before casting.
    let (mut s, [wr, foe]) = duel(
        me().level(18)
            .learn(Ab::SHACKLESHOT, 1)
            .learn(Ab::FOCUSFIRE, 3)
            .item("item_aether_lens"),
        Seat::dire(Hero::PUDGE).east(900).items([Item::HEART; 4]),
    );
    s.advance(100.ms());

    // Control: Shackleshot casts immediately at 900u (800 + 200 Aether Lens) without moving.
    s.hero(wr).cast_on(Ab::SHACKLESHOT, foe).until_cast();
    s.observe(wr).pos.assert_eq(ARENA_WEST);

    // Move Pudge to 750u (> 600u base Focus Fire range, < 800u if Aether Lens applied):
    // ordering Focus Fire walks Windranger east instead of casting immediately from ARENA_WEST.
    s.hero(foe).at(arena_east(750)).hold();
    s.advance(100.ms());
    s.hero(wr).cast_on(Ab::FOCUSFIRE, foe);
    s.advance(200.ms());
    s.observe(wr).has_effect(Ef::FOCUSFIRE).assert_false();
    s.observe(wr).pos.assert_outside(ARENA_WEST, fx(10));

    // Dragon Lance extends attack range (600 -> 730) without extending Focus Fire's 600u cast range.
    let (mut s_dl, [wr_dl, _foe_dl]) = duel(
        me().level(18)
            .learn(Ab::FOCUSFIRE, 3)
            .item("item_dragon_lance"),
        Seat::dire(Hero::PUDGE).east(900),
    );
    s_dl.advance(100.ms());
    let told = s_dl
        .view(wr_dl)
        .abilities
        .iter()
        .find(|ab| ab.id == Ab::FOCUSFIRE)
        .and_then(|ab| ab.own.as_ref().and_then(|own| own.range));
    assert_eq!(told, Some(600));
}

#[test]
fn windrunner_focusfire_orb_of_frost_slow_keeps_fractional_potency() {
    // Live Dota 7029: Focus Fire R3 applies 75% attack effectiveness (`apply_effectiveness = 1`)
    // to Orb of Frost's -13% ranged slow: 13% * 0.75 = 9.75% -> Lina 290 * 0.9025 = 261.725 MS.
    let (mut s, [wr, foe]) = duel(
        me().level(18)
            .learn(Ab::FOCUSFIRE, 3)
            .item("item_orb_of_frost"),
        lina_at(450).items([Item::HEART; 4]),
    );
    s.advance(100.ms());

    // Control: a regular Windranger attack applies full -13% (290 * 0.87 = 252.3 MS).
    land_one_attack(&mut s, wr, foe);
    s.observe(foe).move_speed.assert_in(Interval::data(
        "Control: plain attack Orb of Frost -13% = 252.3 MS",
        Fixed::from_ratio(2522, 10)..=Fixed::from_ratio(2524, 10),
    ));
    s.advance(3.2.s());
    s.observe(foe).move_speed.assert_eq(fx(290));

    // Focus Fire attack applies 75% of -13% = -9.75% -> 290 * 0.9025 = 261.725 MS.
    s.hero(wr)
        .cast_on(Ab::FOCUSFIRE, foe)
        .until_effect(wr, Ef::FOCUSFIRE);
    s.wait_for_damage_on(wr, foe, 2.s());
    s.advance(100.ms());
    s.observe(foe).move_speed.assert_in(Interval::data(
        "Focus Fire 75% effectiveness on -13% Orb of Frost: 290 * 0.9025 = 261.725 MS",
        Fixed::from_ratio(26165, 100)..=Fixed::from_ratio(26180, 100),
    ));
}

#[test]
#[ignore = "pv3 RED: a Lotus Orb does not turn Focus Fire on its caster"]
fn focus_fire_sent_back_by_lotus_orb_makes_its_holder_shoot_back() {
    let (mut s, [runner, foe]) = TestServer::arena([
        Seat::rad(Hero::WINDRUNNER)
            .level(25)
            .learn(Ab::FOCUSFIRE, 3),
        Seat::dire(Hero::SVEN)
            .east(300)
            .level(20)
            .items(["item_lotus_orb", "item_heart"]),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(200.ms());
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    s.hero(runner).cast_on(Ab::FOCUSFIRE, foe).until_cast();
    s.advance(1.5.s());
    s.observe(foe).has_effect(Ef::FOCUSFIRE).assert_true();
    s.observe_damage(runner).by_attack().assert_gt(0);
}

#[test]
#[ignore = "pv3 RED: Windranger shoots a second enemy beside her focus"]
fn focus_fire_leaves_no_attacks_for_another_enemy_while_its_target_is_in_reach() {
    let (mut s, [windranger, focus, other]) = TestServer::arena([
        Seat::rad(Hero::WINDRUNNER)
            .level(18)
            .learn(Ab::FOCUSFIRE, 3),
        Seat::dire(Hero::SVEN)
            .east(400)
            .item(Item::HEART)
            .item(Item::HEART),
        Seat::dire(Hero::AXE)
            .offset(200, 300)
            .item(Item::HEART)
            .item(Item::HEART),
    ])
    .passive()
    .build();
    s.hero(windranger)
        .cast_on(Ab::FOCUSFIRE, focus)
        .until_cast();
    s.hero(windranger).attack(other);
    let ordered = s.checkpoint();
    s.advance(4.0.s());
    s.observe_damage_since(ordered, focus)
        .by_attack()
        .assert_gt(0);
    s.observe_damage_since(ordered, other)
        .by_attack()
        .assert_eq(0);
}

#[test]
fn an_illusions_death_leaves_the_focus_fire_cooldown_as_it_was() {
    let (mut s, [windranger, foe]) = TestServer::arena([
        Seat::rad(Hero::WINDRUNNER)
            .level(25)
            .learn(Ab::FOCUSFIRE, 3)
            .talent(TalentSlot::of::<6>()),
        Seat::dire(Hero::SVEN).level(10).item("item_manta"),
    ])
    .passive()
    .build();
    let illusion = s.spawn_manta_illusions(foe)[0];
    s.hero(foe).at(arena_offset(1500, 1500));
    s.unit(illusion).at(arena_east(450)).hold();
    s.advance(100.ms());
    s.hero(windranger)
        .cast_on(Ab::FOCUSFIRE, illusion)
        .until_cast();
    s.advance(300.ms());
    let before = s.view(windranger).ability_cooldown_remaining(Ab::FOCUSFIRE);
    s.kill_credited(windranger, illusion);
    s.advance(100.ms());
    let after = s.view(windranger).ability_cooldown_remaining(Ab::FOCUSFIRE);
    assert!(
        after + 1.0.s() > before,
        "only a hero's death cuts it: {before:?} to {after:?}"
    );
}

/// How long the first arrow of Focus Fire takes from the bow to a Pudge 590 units away.
fn focus_fire_flight(item: Option<&str>) -> Duration {
    let archer = Seat::rad(Hero::WINDRUNNER)
        .level(18)
        .learn(Ab::FOCUSFIRE, 3);
    let (mut s, [windranger, foe]) = TestServer::arena([
        match item {
            Some(item) => archer.item(item),
            None => archer,
        },
        Seat::dire(Hero::PUDGE)
            .level(30)
            .east(590)
            .items([Item::HEART; 2]),
    ])
    .passive()
    .build();
    s.hero(windranger).cast_on(Ab::FOCUSFIRE, foe).until_cast();
    let cast = s.checkpoint();
    s.wait_until(2.0.s(), "an arrow in the air", |s| {
        !s.view_of(windranger).projectiles.is_empty()
    });
    let loosed = s.game_time();
    s.wait_until(2.0.s(), "the arrow lands", |s| {
        s.events_for(windranger).damaged(foe).since(cast).any()
    });
    s.game_time() - loosed
}

#[test]
#[ignore = "pv3 RED: Witch Blade leaves the arrows as slow as they were"]
fn focus_fire_arrows_fly_faster_with_a_witch_blade() {
    let plain = focus_fire_flight(None);
    let bladed = focus_fire_flight(Some("item_witch_blade"));
    // 1250 and 1550 units a second over 590 units.
    assert!(
        bladed + 50.ms() < plain,
        "{bladed:?} with the blade and {plain:?} without"
    );
}

#[test]
#[ignore = "pv3 RED: Tailwind waits for the arrow to land"]
fn a_tailwind_stack_comes_as_the_arrow_leaves_the_bow() {
    let (mut s, [windranger, foe]) = TestServer::arena([
        Seat::rad(Hero::WINDRUNNER).level(18).scepter(),
        Seat::dire(Hero::SVEN).east(590).item(Item::HEART),
    ])
    .passive()
    .build();
    let ordered = s.checkpoint();
    s.hero(windranger).attack(foe).until_launched();
    s.advance(100.ms());
    // Control: the arrow is still in the air.
    s.observe_damage_since(ordered, foe).assert_eq(0);
    s.observe(windranger).has_effect(Ef::TAILWIND).assert_true();
}

#[test]
#[ignore = "pv3 RED: Focus Fire ignores the faster base attack time"]
fn focus_fire_shoots_faster_with_a_manic_enhancement() {
    let manic = Item::from_key("item_enhancement_manic").unwrap();
    let (mut s, [windranger, foe]) = TestServer::arena([
        Seat::rad(Hero::WINDRUNNER)
            .level(18)
            .learn(Ab::FOCUSFIRE, 3)
            .neutral(4, "item_safety_bubble", Some(manic)),
        Seat::dire(Hero::PUDGE)
            .level(30)
            .east(450)
            .items([Item::HEART; 6]),
    ])
    .passive()
    .build();
    s.hero(windranger)
        .cast_on(Ab::FOCUSFIRE, foe)
        .until_effect(windranger, Ef::FOCUSFIRE);
    s.advance(1.0.s());
    let steady = s.checkpoint();
    s.advance(6.0.s());
    let hits = s.events_for(windranger).damaged(foe).since(steady).count();
    // 26 without the enhancement and 32 with its 18% off the base attack time.
    assert!(hits >= 30, "{hits} arrows in six seconds");
}

#[test]
#[ignore = "pv3 RED: the sight along the arrow's way lingers"]
fn powershots_sight_goes_with_the_arrow_and_does_not_linger() {
    let (mut s, [windranger, foe]) = TestServer::arena([
        Seat::rad(Hero::WINDRUNNER)
            .level(18)
            .learn(Ab::POWERSHOT, 4),
        Seat::dire(Hero::SVEN).offset(1500, 300),
    ])
    .with_fog()
    .passive()
    .night()
    .build();
    s.advance(200.ms());
    assert!(!s.can_see_seat(windranger, foe));
    s.hero(windranger).cast_on(Ab::POWERSHOT, arena_east(2400));
    s.wait_until(3.0.s(), "the arrow shows him", |s| {
        s.can_see_seat(windranger, foe)
    });
    // 400 around an arrow that flies 3000 a second: past him in a third of a second.
    s.advance(1.0.s());
    assert!(
        !s.can_see_seat(windranger, foe),
        "still seen a second later"
    );
}

#[test]
fn focus_fire_cannot_be_cast_on_a_serpent_ward() {
    let (mut s, [windranger, shaman]) = TestServer::arena([
        Seat::rad(Hero::WINDRUNNER)
            .level(18)
            .learn(Ab::FOCUSFIRE, 3),
        Seat::dire(Hero::SHADOW_SHAMAN)
            .level(18)
            .learn(Ab::MASS_SERPENT_WARD, 3)
            .offset(500, 400),
    ])
    .passive()
    .build();
    s.hero(shaman)
        .cast_on(Ab::MASS_SERPENT_WARD, arena_east(450))
        .until_cast();
    s.advance(500.ms());
    let ward = s.find_units(windranger, |unit| {
        unit.template
            .and_then(UnitTemplateId::key)
            .is_some_and(|key| key.contains("shaman_ward"))
    })[0];
    s.hero(windranger)
        .try_cast_on(Ab::FOCUSFIRE, ward)
        .expect_rejected(RejectReason::WrongTargetKind);

    // Control: Focus Fire can be cast on a real enemy hero.
    s.hero(shaman).at(arena_east(450)).hold();
    s.advance(100.ms());
    s.hero(windranger)
        .cast_on(Ab::FOCUSFIRE, shaman)
        .until_cast();
    s.observe(windranger)
        .has_effect(Ef::FOCUSFIRE)
        .assert_true();
}
