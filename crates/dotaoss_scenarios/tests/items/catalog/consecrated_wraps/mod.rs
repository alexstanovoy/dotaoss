//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Consecrated Wraps
//! (`item_consecrated_wraps`) and `item_recipe_consecrated_wraps`.
//!
//! Covers: passive stats (+12% multiplicative MR, +5 all stats, +250 flat HP = +350 HP total),
//! 3 initial/max charges, player/Roshan damage (including an enemy illusion's attack, excluding
//! lane creeps and the bearer's own Dezun HP removal) consuming every charge into a 120/stack
//! barrier for 5 s (the triggering hit is not absorbed; magic damage is reduced by MR first; the
//! barrier is basic-dispellable) while resetting the 4 s recharge timer, one charge per 4 s
//! granting +15% MS (`modifier_item_consecrated_wraps_speed_buff`, basic-dispellable), a
//! backpacked Wraps ignoring damage and recharging at 0.5x, auto-combine + standalone recipe
//! checks, and non-VScript `DisassembleRule::Never` + shop cost (2600 g = 1000 + 450 + 450 + 700).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, ItemSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::fx;

#[test]
fn consecrated_wraps_passive_stats_mr_and_auto_combine_from_recipe() {
    // L1 Lina (STR 21, AGI 21, INT 28 -> max_hp 620, max_mana 411, base MR = 25% + 28*0.125% = 28.5%).
    // + Consecrated Wraps (+5 all stats, +250 HP, +12% multiplicative MR):
    //   - max_hp = 620 + 100 + 250 = 970
    //   - max_mana = 411 + 60 = 471
    //   - INT = 33 -> base MR = 25% + 33*0.125% = 29.125%
    //   - total MR = 1 - (1 - 0.29125) * (1 - 0.12) = 1 - 0.70875 * 0.88 = 37.63% (asserted through
    //     the barrier in `consecrated_wraps_barrier_takes_magic_damage_after_magic_resistance`).
    let (mut s, [lina, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA),
        Seat::dire(HeroId::EARTHSHAKER).east(500),
    ])
    .passive()
    .build();

    s.hero(lina)
        .item("item_vitality_booster")
        .item("item_shawl")
        .item("item_crown");
    s.advance(100.ms());
    s.observe(lina)
        .item("item_consecrated_wraps")
        .has
        .assert_false();

    // Adding recipe auto-combines into Consecrated Wraps with 3 initial charges!
    s.hero(lina).item("item_recipe_consecrated_wraps");
    s.advance(100.ms());
    s.observe(lina)
        .item("item_consecrated_wraps")
        .has
        .assert_true();
    s.observe(lina)
        .item("item_consecrated_wraps")
        .charges
        .assert_eq(3);
    s.observe(lina).max_hp.assert_eq(970);
    s.observe(lina).max_mana.assert_eq(471);
}

#[test]
fn consecrated_wraps_barrier_absorption_recharge_ms_burst_and_dispel() {
    // 1. Taking enemy hero damage consumes all 3 charges into a 360 barrier for 5 s!
    // 2. Follow-up 400 Pure damage is absorbed by 360 -> only 40 HP lost!
    // 3. Waiting 4.2 s without player damage restores 1 charge (0 -> 1) and grants +15% MS
    //    (`modifier_item_consecrated_wraps_speed_buff`: L1 Lina 290 * 1.15 = 333.5 MS)!
    // 4. Basic dispel removes the MS speed buff!
    let (mut s, [lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item("item_consecrated_wraps"),
        Seat::dire(HeroId::EARTHSHAKER).east(500),
    ])
    .passive()
    .build();

    s.observe(lina)
        .item("item_consecrated_wraps")
        .charges
        .assert_eq(3);
    s.observe(lina).move_speed.assert_eq(fx(290));

    // Enemy hero deals 50 Pure damage -> consumes 3 charges, grants 360 barrier!
    s.hero(foe).hit(lina, 50, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(lina)
        .item("item_consecrated_wraps")
        .charges
        .assert_eq(0);

    // Follow-up 400 Pure damage: 360 absorbed by barrier, only 40 reaches HP!
    let hp_before = s.observe(lina).hp;
    let m2 = s.checkpoint();
    s.hero(foe).hit(lina, 400, DamageKind::Pure);
    s.advance(100.ms());
    s.observe_damage_since(m2, lina).assert_eq(40);
    (hp_before - s.observe(lina).hp)
        .assert_in(Interval::data("400 - 360 barrier = 40 HP loss", 39..=40));

    // Wait 3.0s -> still 0 charges (timer reset on the 400 hit); hit again to reset timer!
    s.advance(3.0.s());
    s.observe(lina)
        .item("item_consecrated_wraps")
        .charges
        .assert_eq(0);
    s.hero(foe).hit(lina, 10, DamageKind::Pure);
    s.advance(3.0.s());
    s.observe(lina)
        .item("item_consecrated_wraps")
        .charges
        .assert_eq(0);

    // Wait 1.5s more (4.5s since last hero damage) -> 1 charge restored + 15% MS burst!
    s.advance(1.5.s());
    s.observe(lina)
        .item("item_consecrated_wraps")
        .charges
        .assert_eq(1);
    s.observe(lina)
        .has_effect(Ef::CONSECRATED_WRAPS_SPEED_BUFF)
        .assert_true();
    s.observe(lina)
        .move_speed
        .assert_in(Interval::data("290 * 1.15 = 333.5 MS", fx(333)..=fx(334)));

    // Basic dispel removes speed buff!
    s.hero(lina).dispel(false, true);
    s.advance(100.ms());
    s.observe(lina)
        .has_effect(Ef::CONSECRATED_WRAPS_SPEED_BUFF)
        .assert_false();
    s.observe(lina).move_speed.assert_eq(fx(290));
}

#[test]
fn consecrated_wraps_ignores_enemy_lane_creep_damage() {
    // damage_must_be_player_owned_or_roshan = 1: enemy lane creep attacks do NOT consume charges!
    let (mut s, [lina, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .item("item_consecrated_wraps")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::EARTHSHAKER).east(800).passive(),
    ])
    .build();

    let creep = s.spawn_demo_melee_creep(lina, Team::Dire, arena_east(90));
    s.advance(100.ms());
    s.unit(creep).attack(lina).until_hit_on(lina);
    s.unit(creep).stop();
    s.advance(100.ms());

    // Charges stay at 3 after taking lane creep attack damage!
    s.observe(lina)
        .item("item_consecrated_wraps")
        .charges
        .assert_eq(3);
}

#[test]
fn consecrated_wraps_backpack_half_recharge_rate_and_standalone_recipe() {
    // Spend all 3 charges via enemy hero damage, immediately swap Wraps to backpack (slot 6):
    // In backpack, 4s recharge runs at 0.5x -> takes 8s!
    // At t = 5.0s: still 0 charges; at t = 9.0s: 1 charge restored!
    let (mut s, [lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .item("item_consecrated_wraps")
            .item("item_recipe_consecrated_wraps"),
        Seat::dire(HeroId::EARTHSHAKER).east(500),
    ])
    .passive()
    .build();

    s.hero(foe).hit(lina, 20, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(lina)
        .item("item_consecrated_wraps")
        .charges
        .assert_eq(0);

    s.hero(lina)
        .move_item(ItemSlot::of::<0>(), ItemSlot::of::<6>());
    s.advance(5.0.s());
    s.observe(lina)
        .item("item_consecrated_wraps")
        .charges
        .assert_eq(0);
    s.advance(4.0.s());
    s.observe(lina)
        .item("item_consecrated_wraps")
        .charges
        .assert_eq(1);

    // Standalone recipe is non-activatable (keep reject last).
    s.hero(lina)
        .try_use_item("item_recipe_consecrated_wraps")
        .expect_any_rejected();
}

#[test]
fn consecrated_wraps_barrier_expires_after_5s_and_one_charge_makes_a_120_barrier() {
    // Charges recharge one at a time every 4 s; the 360 barrier lasts 5 s. At 5.6 s a 400 Pure hit
    // lands in full (expired barrier, triggering hit not absorbed) and spends the 1 recharged
    // charge on a 120 barrier: a 100 hit is fully absorbed, the next one loses 80 HP.
    let (mut s, [lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item("item_consecrated_wraps"),
        Seat::dire(HeroId::EARTHSHAKER).east(500),
    ])
    .passive()
    .build();

    s.hero(foe).hit(lina, 20, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(lina)
        .item("item_consecrated_wraps")
        .charges
        .assert_eq(0);
    s.advance(4.4.s());
    s.observe(lina)
        .item("item_consecrated_wraps")
        .charges
        .assert_eq(1);
    s.advance(1.0.s());

    let m = s.checkpoint();
    s.hero(foe).hit(lina, 400, DamageKind::Pure);
    s.advance(100.ms());
    s.observe_damage_since(m, lina).assert_eq(400);
    s.observe(lina)
        .item("item_consecrated_wraps")
        .charges
        .assert_eq(0);

    let m2 = s.checkpoint();
    s.hero(foe).hit(lina, 100, DamageKind::Pure);
    s.advance(100.ms());
    s.observe_damage_since(m2, lina).assert_eq(0);
    let m3 = s.checkpoint();
    s.hero(foe).hit(lina, 100, DamageKind::Pure);
    s.advance(100.ms());
    s.observe_damage_since(m3, lina).assert_eq(80);
}

#[test]
fn consecrated_wraps_recharges_one_charge_every_4s_with_speed_buff() {
    let (mut s, [lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item("item_consecrated_wraps"),
        Seat::dire(HeroId::EARTHSHAKER).east(500),
    ])
    .passive()
    .build();

    s.hero(foe).hit(lina, 20, DamageKind::Pure);
    s.advance(4.2.s());
    s.observe(lina)
        .item("item_consecrated_wraps")
        .charges
        .assert_eq(1);
    s.observe(lina)
        .move_speed
        .assert_in(Interval::data("290 * 1.15 = 333.5 MS", fx(333)..=fx(334)));
    s.advance(4.0.s());
    s.observe(lina)
        .item("item_consecrated_wraps")
        .charges
        .assert_eq(2);
    s.observe(lina)
        .move_speed
        .assert_in(Interval::data("290 * 1.15 = 333.5 MS", fx(333)..=fx(334)));
    s.advance(4.0.s());
    s.observe(lina)
        .item("item_consecrated_wraps")
        .charges
        .assert_eq(3);
}

#[test]
fn consecrated_wraps_barrier_is_removed_by_basic_dispel() {
    let (mut s, [lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item("item_consecrated_wraps"),
        Seat::dire(HeroId::EARTHSHAKER).east(500),
    ])
    .passive()
    .build();

    s.hero(foe).hit(lina, 20, DamageKind::Pure);
    s.advance(100.ms());
    s.hero(lina).dispel(false, true);
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(foe).hit(lina, 400, DamageKind::Pure);
    s.advance(100.ms());
    s.observe_damage_since(m, lina).assert_eq(400);
}

#[test]
fn consecrated_wraps_barrier_takes_magic_damage_after_magic_resistance() {
    // 1000 magic vs 37.63% MR (Lina 33 INT base 29.125% x Wraps 12%) = 623.7, minus the 360
    // barrier = 263.7 HP lost.
    let (mut s, [lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item("item_consecrated_wraps"),
        Seat::dire(HeroId::EARTHSHAKER).east(500),
    ])
    .passive()
    .build();

    s.hero(foe).hit(lina, 20, DamageKind::Pure);
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(foe).hit(lina, 1000, DamageKind::Magical);
    s.advance(100.ms());
    s.observe_damage_since(m, lina).assert_in(Interval::data(
        "1000 * 0.70875 * 0.88 - 360 = 263.7",
        263..=264,
    ));
}

#[test]
fn consecrated_wraps_in_backpack_does_not_spend_charges() {
    let (mut s, [lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item("item_consecrated_wraps"),
        Seat::dire(HeroId::EARTHSHAKER).east(500),
    ])
    .passive()
    .build();

    s.hero(lina)
        .move_item(ItemSlot::of::<0>(), ItemSlot::of::<6>());
    s.advance(200.ms());
    // Control: the backpacked Wraps grants no stats (L1 Lina's own 620 HP).
    s.observe(lina).max_hp.assert_eq(620);
    let m = s.checkpoint();
    s.hero(foe).hit(lina, 100, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(lina)
        .item("item_consecrated_wraps")
        .charges
        .assert_eq(3);
    s.hero(foe).hit(lina, 100, DamageKind::Pure);
    s.advance(100.ms());
    s.observe_damage_since(m, lina).assert_eq(200);
}

#[test]
fn consecrated_wraps_spends_charges_on_enemy_illusion_attack() {
    let (mut s, [lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .item("item_consecrated_wraps")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::EARTHSHAKER)
            .east(600)
            .item(ItemId::MANTA)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(foe).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill0 = s.illusion(foe, 0);
    let ill1 = s.illusion(foe, 1);
    s.unit(ill1).hold();
    s.hero(foe).hold();
    s.unit(ill0).attack(lina).until_hit_on(lina);
    s.unit(ill0).hold();
    s.advance(100.ms());
    s.observe(lina)
        .item("item_consecrated_wraps")
        .charges
        .assert_eq(0);
}

#[test]
fn consecrated_wraps_ignores_own_dezun_bloodrite_hp_removal() {
    // Dezun Bloodrite turns 25% of Dragon Slave's 90 mana into 22.5 HP removal on the bearer;
    // that self-inflicted removal spends no Wraps charge.
    let (mut s, [lina, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(1)
            .learn(Ab::DRAGON_SLAVE, 1)
            .item("item_consecrated_wraps")
            .neutral(4, "item_dezun_bloodrite", None),
        Seat::dire(HeroId::EARTHSHAKER).east(1500),
    ])
    .passive()
    .build();

    let hp0 = s.observe(lina).hp;
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(600))
        .until_cast();
    s.advance(100.ms());
    (s.observe(lina).hp - hp0).assert_in(Interval::data("22.5 HP removal (live -22)", -23..=-22));
    s.observe(lina)
        .item("item_consecrated_wraps")
        .charges
        .assert_eq(3);
}

#[test]
#[ignore = "pv3 RED: enemy hero damage fully absorbed by Consecrated Wraps barrier does not reset the 4 s recharge countdown (live: 0 charges at +3.2 s; dotaoss: 1 charge)"]
fn consecrated_wraps_barrier_absorbed_hit_resets_recharge_timer() {
    // Live Dota 7029: a follow-up enemy hero hit that is 100% absorbed by the 360 Wraps barrier
    // (0 HP lost) STILL resets the 4 s recharge countdown!
    let (mut s, [lina, ctrl, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item("item_consecrated_wraps"),
        Seat::rad(HeroId::LINA)
            .offset(0, -300)
            .item("item_consecrated_wraps"),
        Seat::dire(HeroId::EARTHSHAKER).east(500),
    ])
    .passive()
    .build();

    // Both heroes lose their 3 charges and gain a 360 barrier at t = 0.
    s.hero(foe).hit(lina, 20, DamageKind::Pure);
    s.hero(foe).hit(ctrl, 20, DamageKind::Pure);
    s.advance(1.2.s());

    // Only `lina` takes a 50-Pure hit completely absorbed by her 360 barrier (0 HP lost).
    let m_abs = s.checkpoint();
    s.hero(foe).hit(lina, 50, DamageKind::Pure);
    s.advance(100.ms());
    s.observe_damage_since(m_abs, lina).assert_eq(0);

    // At t = 4.5 s (4.5 s after initial hit, 3.2 s after barrier-absorbed hit):
    // Control `ctrl` has recharged to 1 charge, while `lina` is STILL at 0 charges!
    s.advance(3.2.s());
    s.observe(ctrl)
        .item("item_consecrated_wraps")
        .charges
        .assert_eq(1);
    s.observe(lina)
        .item("item_consecrated_wraps")
        .charges
        .assert_eq(0);
}

#[test]
fn consecrated_wraps_charge_restore_ignores_octarine_core() {
    // Live Dota 7.42a (build 7029): Octarine Core's 20% CDR reduces active item cooldowns
    // (Phase Boots 8.0 s -> 6.4 s), but does NOT shorten Consecrated Wraps' 4.0 s charge
    // restoration timer (still 0 charges at +3.5 s, restored to 1 charge at +4.3 s).
    let (mut s, [lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .item("item_consecrated_wraps")
            .item("item_octarine_core")
            .item("item_phase_boots"),
        Seat::dire(HeroId::EARTHSHAKER).east(500),
    ])
    .passive()
    .build();

    // Positive control: Octarine Core cuts Phase Boots 8.0 s -> 6.4 s.
    s.hero(lina).use_item("item_phase_boots").until_cast();
    s.observe(lina)
        .item("item_phase_boots")
        .cooldown
        .assert_in(Interval::data(
            "Octarine cuts Phase Boots 8.0 s -> 6.4 s",
            6.1.s()..=6.5.s(),
        ));

    // Spend all 3 Consecrated Wraps charges.
    s.hero(foe).hit(lina, 50, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(lina)
        .item("item_consecrated_wraps")
        .charges
        .assert_eq(0);

    // At +3.5 s (> 4.0 * 0.80 = 3.2 s, < 4.0 s): STILL 0 charges!
    s.advance(3.4.s());
    s.observe(lina)
        .item("item_consecrated_wraps")
        .charges
        .assert_eq(0);

    // At +4.3 s (> 4.0 s): 1 charge restored.
    s.advance(800.ms());
    s.observe(lina)
        .item("item_consecrated_wraps")
        .charges
        .assert_eq(1);
}
