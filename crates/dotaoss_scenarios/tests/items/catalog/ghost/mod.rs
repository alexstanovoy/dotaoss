//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Ghost Scepter (`item_ghost`).
//!
//! Covers: passive +5 all stats, Ghost Form active (4.0 s duration, 22.0 s CD shared `"ethereal"`
//! with Ethereal Blade & Crella's Crozier), physical attack immunity (including in-flight ranged
//! projectiles!), disarmed state, +30% extra magical damage taken (`extra_spell_damage_percent = -30`),
//! Pure damage unchanged, BKB suppressing ethereal while modifier stays dormant, basic dispel &
//! dropping Ghost mid-buff, 0.5x backpack CD tick rate, Silence allowed vs Mute blocked, and
//! non-VScript 1500 g shop/sellback rules.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, DamageKind, EffectId as Ef, HeroId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, offset};

#[test]
fn ghost_scepter_stats_ethereal_physical_immunity_30pct_magic_amp_and_duration() {
    let (mut s, [lina, sniper]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .item("item_ghost")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SNIPER).east(500).held().no_auto_attack(),
    ])
    .build();

    s.observe(lina).max_hp.assert_eq(720);
    s.observe(lina).max_mana.assert_eq(471);

    // Control magic hit before Ghost Form: 200 * 0.70875 = 141.75.
    let m0 = s.checkpoint();
    s.hero(sniper).hit(lina, 200, DamageKind::Magical);
    s.advance(100.ms());
    s.observe_damage_since(m0, lina).assert_in(Interval::data(
        "200 magic before Ghost (29.125% MR) = 141.75",
        141..=142,
    ));

    // Sniper launches a projectile; pop Ghost Scepter immediately while projectile is in flight!
    let m_atk = s.checkpoint();
    s.hero(sniper).attack(lina).until_launched();
    s.hero(sniper).stop();
    s.hero(lina).use_item("item_ghost").until_cast();
    s.advance(400.ms());

    // In-flight physical projectile dealt 0 damage; Lina is ethereal + disarmed + has GHOST_FORM!
    s.observe_damage_since(m_atk, lina).by_attack().assert_eq(0);
    s.observe(lina).ethereal.assert_true();
    s.observe(lina).disarmed.assert_true();
    s.observe(lina).has_effect(Ef::GHOST_FORM).assert_true();

    // +30% extra magic damage taken (200 * 0.70875 * 1.30 = 184.275) and Pure unchanged (100)!
    let m_mag = s.checkpoint();
    s.hero(sniper).hit(lina, 200, DamageKind::Magical);
    s.advance(100.ms());
    s.observe_damage_since(m_mag, lina)
        .assert_in(Interval::data(
            "200 magic during Ghost (+30% vuln) = 184.275",
            184..=185,
        ));

    let m_pure = s.checkpoint();
    s.hero(sniper).hit(lina, 100, DamageKind::Pure);
    s.advance(100.ms());
    s.observe_damage_since(m_pure, lina).assert_eq(100);

    // Ghost Form still active at t=3.2s, expired at t=4.2s!
    s.advance(2.6.s());
    s.observe(lina).ethereal.assert_true();
    s.advance(1.2.s());
    s.observe(lina).ethereal.assert_false();
    s.observe(lina).has_effect(Ef::GHOST_FORM).assert_false();
}

#[test]
fn ghost_scepter_shared_cd_bkb_suppresses_ethereal_dispel_drop_and_backpack_half_cd() {
    let (mut s, [lina, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .item("item_ghost")
            .item("item_ethereal_blade")
            .item("item_black_king_bar"),
        Seat::dire(HeroId::EARTHSHAKER).east(600),
    ])
    .passive()
    .build();

    // 1. Popping Ghost Scepter puts BOTH Ghost Scepter AND Ethereal Blade on 22s shared CD!
    // Read at +200ms (6 ticks): past live's 4-tick shared-CD propagation and on its 0.1s grid.
    s.hero(lina).use_item("item_ghost").until_cast();
    s.advance(200.ms());
    s.observe(lina)
        .item("item_ghost")
        .cooldown
        .assert_eq_10hz(21_800.ms());
    s.observe(lina)
        .item("item_ethereal_blade")
        .cooldown
        .assert_eq_10hz(21_800.ms());

    // 2. Activating BKB suppresses ethereal status while modifier_ghost_state remains dormant.
    s.hero(lina).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    s.observe(lina).ethereal.assert_false();
    s.observe(lina).has_effect(Ef::GHOST_FORM).assert_true();

    // 3. Move Ghost Scepter to backpack (slot 0 -> slot 6): CD ticks at 0.5x!
    // Wait 6.0s -> CD drops by only ~3.0s (from ~21.8s to ~18.8s, NOT ~15.8s!).
    s.hero(lina)
        .move_item(ItemSlot::of::<0>(), ItemSlot::of::<6>());
    s.advance(6.0.s());
    s.observe(lina)
        .item("item_ghost")
        .cooldown
        .assert_in(Interval::data(
            "backpack 0.5x CD: ~21.8 - 3.0 = ~18.8s",
            18.2.s()..=19.4.s(),
        ));

    // 4. Move back to active slot, wait past 6s backpack mute, cast while Silenced, drop mid-buff,
    //    then basic dispel removes Ghost Form; finally verify Mute blocks cast (keep reject last).
    s.hero(lina)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
    s.advance(6.5.s());
    s.hero(lina)
        .refresh()
        .control(lina, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.hero(lina).use_item("item_ghost").until_cast();
    s.advance(100.ms());
    s.observe(lina).ethereal.assert_true();

    // Dropping Ghost Scepter does NOT prematurely cancel active Ghost Form!
    s.hero(lina)
        .drop_item("item_ghost", offset(ARENA_WEST, 30, 0));
    s.advance(300.ms());
    s.observe(lina).item("item_ghost").has.assert_false();
    s.observe(lina).ethereal.assert_true();

    // Basic dispel clears Ghost Form cleanly.
    s.hero(lina).dispel(false, true);
    s.advance(100.ms());
    s.observe(lina).ethereal.assert_false();

    // Grant new Ghost Scepter and verify Mute blocks active use (keep reject last).
    s.hero(lina).item("item_ghost").mute(2.s());
    s.advance(100.ms());
    s.hero(lina)
        .try_use_item("item_ghost")
        .expect_any_rejected();
}

#[test]
fn ghost_scepter_under_active_bkb_and_physical_spell_immunity_and_mid_tp() {
    let (mut s, [lina, bb]) = TestServer::arena([
        Seat::rad(HeroId::LINA).items([
            "item_ghost",
            "item_black_king_bar",
            "item_tpscroll",
            "item_phase_boots",
        ]),
        Seat::dire(HeroId::BRISTLEBACK)
            .east(300)
            .level(7)
            .learn(dotaoss_proto::AbilityId::QUILL_SPRAY, 4),
    ])
    .passive()
    .build();

    // 1. Physical SPELL damage (Quill Spray) deals 0 damage to Ghost Form Lina!
    s.hero(lina).use_item("item_ghost").until_cast();
    let m_q = s.checkpoint();
    s.hero(bb)
        .cast(dotaoss_proto::AbilityId::QUILL_SPRAY)
        .until_cast();
    s.advance(200.ms());
    s.observe_damage_since(m_q, lina)
        .by_ability(dotaoss_proto::AbilityId::QUILL_SPRAY)
        .assert_eq(0);

    // 2. Activating Ghost Scepter WHILE BKB is already active: check whether Ghost goes on CD
    //    and whether modifier_ghost_state is applied or skipped!
    s.hero(lina).dispel(false, true).refresh_hero(true, true);
    s.hero(lina).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    s.observe(lina).debuff_immune.assert_true();
    s.hero(lina).try_use_item("item_ghost").allow_rejected();
    s.advance(200.ms());
    s.observe(lina).ethereal.assert_false();
    s.observe(lina).has_effect(Ef::GHOST_FORM).assert_true();
    s.observe(lina)
        .item("item_ghost")
        .cooldown
        .assert_in(Interval::data(
            "Ghost Scepter CD when pressed during BKB",
            21.4.s()..=22.0.s(),
        ));

    // 3. Ghost Scepter ordered mid-TP Scroll channel: TP completes cleanly!
    s.advance(6.5.s());
    s.hero(lina).refresh_hero(true, true);
    let home = s.fountain_pos(dotaoss_proto::Team::Radiant);
    s.hero(lina).use_item_on("item_tpscroll", home);
    s.advance(500.ms());
    s.hero(lina).try_use_item("item_ghost").allow_rejected();
    s.advance(200.ms());
    s.observe(lina).ethereal.assert_false();
    s.advance(3.2.s());
    s.observe(lina)
        .pos
        .assert_outside(ARENA_WEST, dotaoss_proto::Fixed::from_int(1000));
}
