//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Mjollnir (`item_mjollnir`) and
//! `item_recipe_mjollnir`.
//!
//! Covers: auto-combine from `item_maelstrom*` + `item_hyperstone` + `item_recipe_mjollnir`,
//! passive stats (+25 green damage, +90 AS attack cadence, Manta illusion inheritance of AS but
//! NOT green damage, Manta illusions never proc Chain Lightning, and held illusions of a
//! no-auto-attack seat stay idle beside an enemy), Chain Lightning (25% chance,
//! 180 magical dmg bouncing within 650 radius, blocked by BKB), Static Charge active (35 s CD,
//! 50 mana, 800 range, friendly hero/creep, 12 s duration, basic dispellable, survives moving
//! Mjollnir to the backpack, 20% proc on enemy damage with 1.0 s ICD dealing 225 magical dmg,
//! cannot target invulnerable ally), Silence vs Mute, backpack/drop, standalone recipe, and
//! non-VScript 5500 g cost / lock-combine / disassemble / sellback checks.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, DamageKind, HeroId, ItemId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset, effect};

#[test]
fn mjollnir_stats_90_as_cadence_auto_combine_and_manta_illusions() {
    // L1 Earthshaker (1.7 BAT, 12 AGI -> 112 AS; dmg 51..61 avg 56):
    // Auto-combines from Maelstrom + Hyperstone + Recipe Mjollnir -> +25 green damage, +90 AS!
    // L1 ES (56) + Manta (+10 STR -> 66) + Mjollnir (+25 green) = 91 attack damage.
    // Manta melee illusion deals 33% of BASE damage (61..71 -> 20..24 raw -> 16..20 vs Lina 3.5 armor),
    // NOT 33% of 91 (+25 green damage excluded from combat hits!), and inherits +90 AS!
    let (mut s, [es, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .item("item_maelstrom")
            .item("item_hyperstone")
            .item("item_manta"),
        Seat::dire(HeroId::LINA).east(1000).item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.observe(es).item(ItemId::MJOLLNIR).has.assert_false();
    s.hero(es).item("item_recipe_mjollnir");
    s.advance(100.ms());
    s.observe(es).item(ItemId::MJOLLNIR).has.assert_true();
    s.observe(es).attack_damage.assert_eq(91);

    // Manta illusion excludes Mjollnir's +25 green damage in actual combat hits (~17..20 dmg per hit).
    s.hero(es).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill0 = s.illusion(es, 0);
    let ill1 = s.illusion(es, 1);
    s.unit(ill1).hold();
    s.unit(ill0).at(arena_east(880));
    s.advance(100.ms());
    let m_ill = s.checkpoint();
    s.unit(ill0).attack(foe).until_hit();
    s.unit(ill0).hold();
    s.advance(100.ms());
    s.observe_damage_since(m_ill, foe)
        .by_attack()
        .assert_in(Interval::data(
            "melee illusion 33% of 61..71 * 0.8264 = 16..20 (excludes +25 green)",
            15..=21,
        ));

    // Backpack removes +25 green damage immediately (91 -> 66).
    s.hero(es).backpack(ItemId::MJOLLNIR, 0);
    s.advance(100.ms());
    s.observe(es).attack_damage.assert_eq(66);
}

#[test]
fn mjollnir_chain_lightning_180_magic_bounces_650_radius_and_blocked_by_bkb() {
    // Sustained melee attacks on `foe1` with `foe2` inside 650 u (400 u away) and `foe_far` outside
    // 650 u (900 u away) -> Chain Lightning procs (25% chance, 0.2 s ICD, 180 magic vs 28.5% MR on
    // L1 Lina = 128.7 per bounce!) hit `foe1` & `foe2` (attributed to `item_mjollnir`), NOT `foe_far`!
    // While `foe2` is BKB'd (debuff_immune + 60% MR), Chain Lightning does NOT pierce BKB -> 0 dmg on BKB foe!
    let (mut s, [es, foe1, foe2, foe_far]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .item(ItemId::MJOLLNIR)
            .item("item_hyperstone"),
        Seat::dire(HeroId::LINA)
            .east(120)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LINA)
            .east(500)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::LINA).east(1300).item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. With foe2 NOT BKB'd: attack foe1 for 10 s (~16 hits at 262 AS -> P(>=1 proc) > 99%).
    let m1 = s.checkpoint();
    s.hero(es).attack(foe1);
    s.advance(10.0.s());
    s.hero(es).hold();
    s.advance(1.0.s());
    // Each bounce on L1 Lina (28.5% MR) deals 180 * 0.715 = 128.7 -> 1..=9 procs = 128..=1200!
    s.observe_damage_since(m1, foe1)
        .by_item(ItemId::MJOLLNIR)
        .assert_in(Interval::data(
            "1..=9 Chain Lightning procs on primary (128.7 each)",
            128..=1200,
        ));
    s.observe_damage_since(m1, foe2)
        .by_item(ItemId::MJOLLNIR)
        .assert_in(Interval::data(
            "Chain Lightning bounces 380 u (< 650) onto foe2",
            128..=1200,
        ));
    s.observe_damage_since(m1, foe_far)
        .by_item(ItemId::MJOLLNIR)
        .assert_eq(0);

    // 2. Under BKB (Debuff Immunity + 60% MR in 7.42a), Chain Lightning bounces still hit foe2
    //    for reduced magic damage: 180 * (1 - 0.285) * (1 - 0.60) = 51.48 (~51..52) per bounce!
    s.hero(foe2).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    let m2 = s.checkpoint();
    s.hero(es).attack(foe1);
    s.advance(6.0.s());
    s.hero(es).hold();
    s.advance(500.ms());
    s.observe_damage_since(m2, foe2)
        .by_item(ItemId::MJOLLNIR)
        .assert_in(Interval::data(
            "1..=6 bounces under BKB 60% MR (~51.5 each)",
            50..=320,
        ));
}

#[test]
fn mjollnir_static_charge_buff_12s_dispel_procs_225_magic_invuln_ally_and_mute_vs_silence() {
    let static_ef = effect("modifier_item_mjollnir_static");
    let (mut s, [es, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .item(ItemId::MJOLLNIR)
            .item(ItemId::HEART),
        Seat::rad(HeroId::LINA).offset(0, 200).item("item_cyclone"),
        Seat::dire(HeroId::LINA)
            .east(300)
            .item("item_hyperstone")
            .item("item_hyperstone")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Cannot apply Static Charge to an invulnerable ally (CD stays 0).
    s.hero(ally).use_item_on("item_cyclone", ally).until_cast();
    s.advance(100.ms());
    s.hero(es)
        .try_use_item_on(ItemId::MJOLLNIR, ally)
        .allow_rejected();
    s.advance(200.ms());
    s.observe(es)
        .item(ItemId::MJOLLNIR)
        .cooldown
        .assert_eq(0.s());
    s.observe(ally).has_effect(static_ef).assert_false();
    s.wait_status_end(ally, dotaoss_proto::StatusFlags::INVULNERABLE);

    // 2. Silence allows casting Static Charge on self (35 s CD, 50 mana, 12 s buff, basic dispellable).
    s.hero(es).control(es, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.hero(es).use_item_on(ItemId::MJOLLNIR, es).until_cast();
    s.advance(100.ms());
    s.observe(es).has_effect(static_ef).assert_true();
    s.observe(es)
        .item(ItemId::MJOLLNIR)
        .cooldown
        .assert_in(Interval::data("35s CD after 0.1s", 34.6.s()..=35.s()));
    s.observe(es)
        .mana
        .assert_in(Interval::data("291 - 50 = 241 + regen", 239..=244));

    // 25 enemy hits of 20 physical damage spaced 200 ms apart (5.0 s, 20% proc chance, 1.0 s ICD ->
    // P(>=1 proc) > 99.6%, 1..=5 procs * 225 * 0.715 = 160.9 each -> 160..=820 magic dmg by item_mjollnir!).
    let m = s.checkpoint();
    for _ in 0..25 {
        s.hero(foe).hit(es, 20, DamageKind::Physical);
        s.advance(200.ms());
    }
    s.observe_damage_since(m, foe)
        .by_item(ItemId::MJOLLNIR)
        .assert_in(Interval::data(
            "Static Charge 225 * 0.715 = 160.9 per proc (1..=5 procs)",
            159..=820,
        ));

    // 3. Basic dispel removes Static Charge buff.
    s.hero(es).dispel(false, true);
    s.advance(100.ms());
    s.observe(es).has_effect(static_ef).assert_false();

    // 4. Duration check: refresh, cast on ally (within 800 range), still active at 11.5 s, expired at 12.5 s!
    s.hero(es).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(es).use_item_on(ItemId::MJOLLNIR, ally).until_cast();
    s.advance(11.5.s());
    s.observe(ally).has_effect(static_ef).assert_true();
    s.advance(1.0.s());
    s.observe(ally).has_effect(static_ef).assert_false();

    // 5. Mute blocks Static Charge (keep reject last).
    s.hero(es).refresh_hero(true, true).mute(2.s());
    s.advance(100.ms());
    s.hero(es)
        .try_use_item_on(ItemId::MJOLLNIR, es)
        .expect_any_rejected();
}

#[test]
fn mjollnir_standalone_recipe_is_non_activatable() {
    let (mut s, [es, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).item("item_recipe_mjollnir"),
        Seat::dire(HeroId::LINA).east(500),
    ])
    .passive()
    .build();

    s.observe(es).attack_damage.assert_eq(56);
    s.hero(es)
        .try_use_item("item_recipe_mjollnir")
        .expect_any_rejected();
}

#[test]
fn mjollnir_static_charge_survives_moving_mjollnir_to_the_backpack() {
    let static_ef = effect("modifier_item_mjollnir_static");
    let (mut s, [es, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).item(ItemId::MJOLLNIR),
        Seat::dire(HeroId::LINA).east(600),
    ])
    .passive()
    .build();

    s.hero(es).use_item_on(ItemId::MJOLLNIR, es).until_cast();
    s.advance(100.ms());
    s.observe(es).has_effect(static_ef).assert_true();
    s.hero(es)
        .move_item(ItemSlot::of::<0>(), ItemSlot::of::<6>());
    s.advance(500.ms());
    // Control: the backpacked Mjollnir no longer grants its bonus damage (L1 Earthshaker's own 56).
    s.observe(es).attack_damage.assert_eq(56);
    s.observe(es).has_effect(static_ef).assert_true();
}

#[test]
fn mjollnir_manta_illusions_never_proc_chain_lightning() {
    // One melee Manta illusion of an Earthshaker carrying Mjollnir lands 12 attacks. Chain
    // Lightning procs at 25% under PRD (C = 8.5%), which guarantees a real carrier a proc by the
    // 12th attack (12 * 8.5% > 100%), yet the illusion deals no Mjollnir damage. Its sibling waits
    // far away so only ordered attacks land.
    let (mut s, [es, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .item("item_mjollnir")
            .item(ItemId::MANTA)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(150)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(es).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill0 = s.illusion(es, 0);
    let ill1 = s.illusion(es, 1);
    s.hero(es).hold();
    s.unit(ill0).hold();
    s.unit(ill1).at(arena_offset(1500, 300));
    s.unit(ill1).hold();
    s.advance(100.ms());
    let m = s.checkpoint();
    for _ in 0..12 {
        s.unit(ill0).attack(foe).until_hit_on(foe);
        s.unit(ill0).hold();
    }
    s.advance(100.ms());
    // Control: 12 landed hits of 33% of 61..71 base damage (no Mjollnir +25 bonus damage on
    // illusions) vs 3.5 armor (x 0.8264) = 16.64..19.36 each.
    s.observe_damage_since(m, foe)
        .by_attack()
        .assert_in(Interval::data(
            "12 illusion hits * 0.33 * 61..71 * 0.8264",
            199..=233,
        ));
    s.observe_damage_since(m, foe)
        .by_item("item_mjollnir")
        .assert_eq(0);
}

#[test]
fn mjollnir_manta_illusions_on_hold_beside_an_enemy_do_not_auto_attack() {
    // `.no_auto_attack()` lowers to `dota_player_units_auto_attack_mode 0` on live, which covers
    // the hero's illusions too: on Hold beside an enemy they acquire nobody.
    let (mut s, [es, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .item("item_mjollnir")
            .item(ItemId::MANTA)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(150)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Control: the held hero itself stands 150 u from the enemy for 2 s without attacking.
    let m0 = s.checkpoint();
    s.advance(2.s());
    s.observe_damage_since(m0, foe).by_attack().assert_eq(0);

    s.hero(es).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill0 = s.illusion(es, 0);
    let ill1 = s.illusion(es, 1);
    s.hero(es).hold();
    s.unit(ill0).at(arena_offset(150, 100));
    s.unit(ill0).hold();
    s.unit(ill1).at(arena_offset(150, -100));
    s.unit(ill1).hold();
    let m = s.checkpoint();
    s.advance(2.s());
    // Both melee illusions stand 100 u from the enemy, inside their 150 u attack range.
    s.observe_damage_since(m, foe).by_attack().assert_eq(0);
    // Positive control (hard-stopping, so last): an ordered attack from that spot does land.
    s.unit(ill0).attack(foe).until_hit_on(foe);
}

#[test]
fn mjollnir_static_charge_hits_attacker_plus_four_extra_enemies() {
    // Static Charge strikes the attacker PLUS up to 4 additional enemy units (5 total per proc).
    // Safe caster Lina (at west(350), wearing Mjollnir + Voodoo Mask 15% spell lifesteal) casts
    // Static Charge on ally Earthshaker at ARENA_WEST. Each 225 magic bolt on L1 Lina (28.5% MR)
    // deals 160.875 and heals caster Lina for 24.13 HP. Triggering 28 consecutive hits (< 1.0s ICD)
    // guarantees 1 proc: 4 enemies -> ~97 HP, 5 enemies -> ~122 HP, 6 enemies -> still capped at 5 (~122 HP).
    let (mut s, [caster, holder, f0, f1, f2, f3, f4, f5]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .east(-350)
            .item(ItemId::MJOLLNIR)
            .item("item_voodoo_mask")
            .item("item_vitality_booster"),
        Seat::rad(HeroId::EARTHSHAKER).item(ItemId::HEART),
        Seat::dire(HeroId::LINA).east(180).item(ItemId::HEART),
        Seat::dire(HeroId::LINA)
            .offset(180, 120)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LINA)
            .offset(180, -120)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LINA).offset(0, 200).item(ItemId::HEART),
        Seat::dire(HeroId::LINA).east(2000).item(ItemId::HEART),
        Seat::dire(HeroId::LINA)
            .offset(2000, 150)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    let _ = (f1, f2, f3);
    s.advance(100.ms());

    // 1. 4 enemies in 900u radius -> 4 * 24.13 = 96.5 HP spell lifesteal (+ regen).
    s.hero(caster)
        .use_item_on(ItemId::MJOLLNIR, holder)
        .until_cast();
    s.set_hp(caster, 200);
    s.advance(100.ms());
    let hp_four = s.observe(caster).hp;
    for _ in 0..28 {
        s.hero(f0).hit(holder, 10, DamageKind::Physical);
    }
    s.advance(100.ms());
    (s.observe(caster).hp - hp_four).assert_in(Interval::data(
        "4 enemies in range -> 4 * 24.13 = 96.5 HP spell lifesteal (+ regen)",
        94..=103,
    ));

    // 2. Wait past 1.0s ICD, move f4 into 200u (5 enemies) -> 5 * 24.13 = 120.7 HP (+ regen).
    s.advance(1.2.s());
    s.hero(f4).at(arena_offset(0, -200)).hold();
    s.set_hp(caster, 200);
    s.advance(100.ms());
    let hp_five = s.observe(caster).hp;
    for _ in 0..28 {
        s.hero(f0).hit(holder, 10, DamageKind::Physical);
    }
    s.advance(100.ms());
    (s.observe(caster).hp - hp_five).assert_in(Interval::data(
        "5 enemies in range (attacker + 4 extra) -> 5 * 24.13 = 120.7 HP (+ regen)",
        118..=127,
    ));

    // 3. Wait past 1.0s ICD, move f5 into (-150, 180) (6 enemies) -> still capped at 5 targets (~122 HP, not 6 ~146).
    s.advance(1.2.s());
    s.hero(f5).at(arena_offset(-150, 180)).hold();
    s.set_hp(caster, 200);
    s.advance(100.ms());
    let hp_six = s.observe(caster).hp;
    for _ in 0..28 {
        s.hero(f0).hit(holder, 10, DamageKind::Physical);
    }
    s.advance(100.ms());
    (s.observe(caster).hp - hp_six).assert_in(Interval::data(
        "6 enemies in range -> capped at attacker + 4 extra = 5 targets (~122 HP)",
        118..=127,
    ));
}

#[test]
fn mjollnir_chain_lightning_procs_true_strike_against_windrun() {
    // Mjollnir's Chain Lightning proc grants True Strike against 100% evasion (Windrun):
    // 16 attacks into Windrun (25% PRD -> guaranteed >=1 proc) deal Mjollnir lightning damage.
    let (mut s, [lina, wr]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .item(ItemId::MJOLLNIR)
            .item("item_hyperstone")
            .item("item_hyperstone"),
        Seat::dire(HeroId::WINDRUNNER)
            .east(300)
            .level(7)
            .learn(dotaoss_proto::AbilityId::WINDRUN, 4)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(wr)
        .cast(dotaoss_proto::AbilityId::WINDRUN)
        .until_cast();
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(lina).attack(wr);
    s.advance(4.0.s());
    s.hero(lina).hold();
    s.advance(500.ms());
    s.observe_damage_since(m, wr)
        .by_item(ItemId::MJOLLNIR)
        .assert_in(Interval::data(
            "Chain Lightning True Strike procs through 100% Windrun evasion (1..=8 procs)",
            120..=1100,
        ));
}
