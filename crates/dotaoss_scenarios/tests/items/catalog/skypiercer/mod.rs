//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Skypiercer (`item_skypiercer`) and
//! `item_recipe_skypiercer`.
//!
//! Covers: auto-combine from Heaven's Halberd + Sange + Talisman of Evasion + Recipe, passive stats
//! (+35 STR, +5 armor, +5 HP regen, +25% slow resistance, +20% HP regen amp, +25% evasion —
//! Sange lineage non-stacking, evasion multiplicative & bypassed by MKB True Strike), active
//! Disarm (15 s CD shared `"halberd"` both ways, 50 mana, 500 range, 3.0 s `modifier_skypiercer_debuff`
//! disarm — NOT basic-dispellable, YES strong-dispellable, blocked by Linken's & BKB), Riposte
//! proximity cooldown acceleration (`close_radius = 500`, `+125%` = `2.25x` rate when an enemy hero
//! or enemy hero illusion is inside 500 u vs `1.0x` outside 500 u or near an ally; it never speeds
//! up the shared Heaven's Halberd cooldown), Silence vs Mute, standalone
//! recipe, and non-VScript 6000 g cost / invisible-enemy fog Riposte / lock / disassemble /
//! sellback checks.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, HeroId, ItemId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, effect};

use dotaoss_scenarios::helpers::fx;

#[test]
fn skypiercer_passive_stats_auto_combine_sange_lineage_and_evasion_vs_mkb() {
    // L1 Earthshaker (STR 22 -> 640 HP, armor 4.0, dmg 56, MS 315, base hp_regen 1.0 -> 3.2/s):
    // Auto-combine Heaven's Halberd + Sange + Talisman of Evasion + Recipe Skypiercer:
    //   +35 STR (+700 HP -> 1340, +35 dmg -> 91), +5 armor (-> 9.0), +5 HP regen, +20% HP regen amp:
    //   hp_regen = (1.0 + 57*0.1 + 5.0) * 1.20 = 14.04/s -> 4.0 s = 56.16 HP!
    //   +25% slow resist vs Shiva's -30% blast: 315 * 0.775 = 244.125 MS (vs control 315 * 0.70 = 220.5 MS),
    //   and adding extra Sange adds +16 STR (+320 HP -> 1660) without stacking slow resist!
    let (mut s, [es, ctrl, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .item("item_heavens_halberd")
            .item("item_sange")
            .item("item_talisman_of_evasion"),
        Seat::rad(HeroId::EARTHSHAKER).offset(0, 150),
        Seat::dire(HeroId::LINA).east(300).item("item_shivas_guard"),
    ])
    .passive()
    .build();

    s.observe(es).item("item_skypiercer").has.assert_false();
    s.hero(es).item("item_recipe_skypiercer");
    s.advance(100.ms());
    s.observe(es).item("item_skypiercer").has.assert_true();

    s.observe(es).max_hp.assert_eq(1340);
    s.observe(es).armor.assert_eq(fx(9));
    s.observe(es).attack_damage.assert_eq(91);

    // Sustained HP regen over 4.0 s: 14.04/s * 4 = 56.16 HP.
    s.hero(es).set_vitals(Some(400), None);
    s.advance(100.ms());
    let hp0 = s.observe(es).hp;
    s.advance(4.0.s());
    (s.observe(es).hp - hp0).assert_in(Interval::data("4.0s HP regen at 14.04/s = 56.16", 55..=58));

    // +25% slow resist vs Shiva's -30% blast, non-stacking with an extra Sange (+320 HP -> 1660)!
    s.hero(es).item("item_sange");
    s.advance(100.ms());
    s.observe(es).max_hp.assert_eq(1660);
    s.hero(foe).use_item("item_shivas_guard").until_cast();
    s.advance(1.0.s());
    s.observe(ctrl).move_speed.assert_in(Interval::data(
        "control ES -30% slow = 220.5",
        fx(220)..=fx(221),
    ));
    s.observe(es).move_speed.assert_in(Interval::data(
        "Skypiercer + Sange single 25% slow resist = 244.125",
        fx(244)..=fx(245),
    ));
}

#[test]
fn skypiercer_disarm_strong_dispel_only_shared_halberd_cd_linkens_and_bkb() {
    let debuff = effect("modifier_skypiercer_debuff");
    let (mut s, [es, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .item("item_skypiercer")
            .item("item_heavens_halberd"),
        Seat::dire(HeroId::LINA)
            .east(350)
            .item("item_sphere")
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    // 1. Linken's Sphere blocks Skypiercer disarm (foe not disarmed, Linken's on CD). The shared
    //    Halberd cooldown is covered without Riposte by
    //    `skypiercer_and_heavens_halberd_share_the_halberd_cooldown_both_ways`: here live 7029
    //    reads it as 0 on the frame Linken's pops (batch-1, 2 runs) yet 14.7 s a tick later.
    s.hero(es).use_item_on("item_skypiercer", foe).until_cast();
    s.advance(100.ms());
    s.observe(foe).disarmed.assert_false();
    s.observe(foe).has_effect(debuff).assert_false();
    s.observe(foe)
        .item("item_sphere")
        .cooldown
        .assert_in(Interval::data("Linken's 14s CD popped", 13.s()..=14.s()));

    // 2. Refresh ES (single-actor so Linken's stays on CD) and cast while Silenced -> applies 3.0 s disarm!
    s.hero(es)
        .refresh_hero(true, true)
        .control(es, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.hero(es).use_item_on("item_skypiercer", foe).until_cast();
    s.advance(100.ms());
    s.observe(foe).disarmed.assert_true();
    s.observe(foe).has_effect(debuff).assert_true();
    s.observe(es)
        .mana
        .assert_in(Interval::data("291 - 50 = 241 + regen", 239..=244));

    // 3. Basic dispel does NOT remove Skypiercer disarm (`SPELL_DISPELLABLE_YES_STRONG`),
    //    whereas Strong dispel DOES remove it!
    s.hero(foe).dispel(false, false);
    s.advance(100.ms());
    s.observe(foe).disarmed.assert_true();
    s.observe(foe).has_effect(debuff).assert_true();

    s.hero(foe).dispel(true, false);
    s.advance(100.ms());
    s.observe(foe).disarmed.assert_false();
    s.observe(foe).has_effect(debuff).assert_false();

    // 4. Duration check: refresh, re-cast -> still disarmed at 2.6 s, expired at 3.3 s!
    s.hero(es).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(es).use_item_on("item_skypiercer", foe).until_cast();
    s.advance(2.6.s());
    s.observe(foe).disarmed.assert_true();
    s.advance(700.ms());
    s.observe(foe).disarmed.assert_false();

    // 5. BKB enemy blocks Skypiercer disarm; Mute blocks Skypiercer active (keep reject last).
    s.hero(es).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    s.hero(es)
        .try_use_item_on("item_skypiercer", foe)
        .allow_rejected();
    s.advance(200.ms());
    s.observe(foe).disarmed.assert_false();

    s.hero(es).refresh_hero(true, true).mute(2.s());
    s.advance(100.ms());
    s.hero(es)
        .try_use_item_on("item_skypiercer", foe)
        .expect_any_rejected();
}

#[test]
fn skypiercer_riposte_225pct_cd_rate_inside_500_radius_vs_100pct_outside_and_ally() {
    // Riposte (`close_radius = 500`, `buff_cooldown_acceleration_pct = 125` -> 2.25x CD rate!):
    // - Enemy hero at 350 u (< 500 u): after 4.0 s, 15.0 s CD drops by 9.0 s -> ~6.0 s remaining,
    //   and finishes completely by +3.0 s (total 7.0 s > 15/2.25 = 6.67 s)!
    // - Move enemy hero to 650 u (> 500 u) while an ALLIED hero stands at 200 u (< 500 u):
    //   allied hero does NOT trigger Riposte; after 4.0 s, 15.0 s CD drops by only 4.0 s -> ~11.0 s!
    let (mut s, [es, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).item("item_skypiercer"),
        Seat::rad(HeroId::LINA).offset(0, 200),
        Seat::dire(HeroId::LINA).east(350),
    ])
    .passive()
    .build();

    // 1. Enemy inside 500 u: 2.25x cooldown speed!
    s.hero(es).use_item_on("item_skypiercer", foe).until_cast();
    s.advance(4.0.s());
    s.observe(es)
        .item("item_skypiercer")
        .cooldown
        .assert_in(Interval::data(
            "15 - 4.0*2.25 = 6.0 s near enemy",
            5.5.s()..=6.5.s(),
        ));
    s.advance(3.0.s());
    s.observe(es)
        .item("item_skypiercer")
        .cooldown
        .assert_eq(0.s());

    // 2. Cast, immediately move enemy outside 500 u (650 u) while ally remains at 200 u: 1.0x speed!
    s.hero(es).use_item_on("item_skypiercer", foe).until_cast();
    s.hero(foe).at(arena_east(650));
    s.hero(ally).at(arena_east(200));
    s.advance(4.0.s());
    s.observe(es)
        .item("item_skypiercer")
        .cooldown
        .assert_in(Interval::data(
            "15 - 4.0*1.0 = 11.0 s without enemy in 500 u",
            10.4.s()..=11.4.s(),
        ));
}

#[test]
fn skypiercer_standalone_recipe_is_non_activatable() {
    let (mut s, [es, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).item("item_recipe_skypiercer"),
        Seat::dire(HeroId::LINA).east(500),
    ])
    .passive()
    .build();

    s.observe(es).max_hp.assert_eq(640);
    s.hero(es)
        .try_use_item("item_recipe_skypiercer")
        .expect_any_rejected();
}

#[test]
fn skypiercer_and_heavens_halberd_share_the_halberd_cooldown_both_ways() {
    // No enemy hero within 500 u (Lina at 1500 u), so Riposte stays idle and both cooldowns tick
    // at 1.0x. Live 7029 reads the item put on the shared cooldown 0.09 s lower than the cast
    // one (14.81 vs 14.90 at +0.1 s), inside the 0.1 s cooldown read step.
    let (mut s, [es, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .item("item_skypiercer")
            .item("item_heavens_halberd"),
        Seat::dire(HeroId::LINA).east(1500),
    ])
    .passive()
    .build();
    let creep1 = s.spawn_demo_melee_creep(foe, Team::Dire, arena_east(300));
    let creep2 = s.spawn_demo_melee_creep(foe, Team::Dire, arena_east(400));
    s.advance(100.ms());

    s.hero(es)
        .use_item_on("item_skypiercer", creep1)
        .until_cast();
    s.advance(100.ms());
    s.observe(es)
        .item("item_skypiercer")
        .cooldown
        .assert_in(Interval::data("15 s - 0.1 s", 14.8.s()..=14.9.s()));
    s.observe(es)
        .item("item_heavens_halberd")
        .cooldown
        .assert_in(Interval::data(
            "shared halberd 15 s - 0.1 s (live 14.81)",
            14.75.s()..=14.9.s(),
        ));
    s.advance(3.0.s());
    s.observe(es)
        .item("item_heavens_halberd")
        .cooldown
        .assert_in(Interval::data(
            "shared halberd 15 s - 3.1 s at 1.0x (live 11.81)",
            11.75.s()..=11.9.s(),
        ));

    // Halberd cast puts Skypiercer on the shared cooldown too.
    s.hero(es).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(es)
        .use_item_on("item_heavens_halberd", creep2)
        .until_cast();
    s.advance(100.ms());
    s.observe(es)
        .item("item_skypiercer")
        .cooldown
        .assert_in(Interval::data(
            "shared halberd 15 s - 0.1 s on Skypiercer",
            14.75.s()..=14.9.s(),
        ));
}

#[test]
fn skypiercer_riposte_does_not_accelerate_the_shared_heavens_halberd_cooldown() {
    let (mut s, [es, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .item("item_skypiercer")
            .item("item_heavens_halberd"),
        Seat::dire(HeroId::LINA).east(350),
    ])
    .passive()
    .build();

    s.hero(es).use_item_on("item_skypiercer", foe).until_cast();
    s.advance(100.ms());
    s.observe(foe).disarmed.assert_true();

    // Control: Skypiercer itself runs at 2.25x in both engines (15 - 1.1 * 2.25 = 12.525; live
    // runs Riposte in 0.1 s steps and reads 12.40).
    s.advance(1.0.s());
    s.observe(es)
        .item("item_skypiercer")
        .cooldown
        .assert_in(Interval::data(
            "Riposte 2.25x: 15 - 1.1 * 2.25 = 12.525 (live 12.40)",
            12.3.s()..=12.6.s(),
        ));
    // The Halberd took the shared cooldown 0.25..0.4 s below 15 s (Riposte steps before the
    // shared cooldown landed) and then ticks at 1.0x: 15 - 1.1 - 0.25..0.4 (live 13.56 / 13.69).
    s.observe(es)
        .item("item_heavens_halberd")
        .cooldown
        .assert_in(Interval::data(
            "shared Halberd at 1.0x after 1.1 s (live 13.56..13.69)",
            13.5.s()..=13.75.s(),
        ));

    s.advance(3.0.s());
    s.observe(es)
        .item("item_skypiercer")
        .cooldown
        .assert_in(Interval::data(
            "Riposte 2.25x: 15 - 4.1 * 2.25 = 5.775 (live 5.65)",
            5.6.s()..=5.85.s(),
        ));
    s.observe(es)
        .item("item_heavens_halberd")
        .cooldown
        .assert_in(Interval::data(
            "shared Halberd at 1.0x after 4.1 s (live 10.56..10.69)",
            10.5.s()..=10.75.s(),
        ));
}

#[test]
fn skypiercer_riposte_counts_an_enemy_hero_illusion() {
    // The real enemy hero stands 1500 u away; only its Manta illusion is within 500 u, and
    // Riposte still runs at 2.25x: 15 - 2.0 * 2.25 = 10.5 (live 10.47).
    let (mut s, [es, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).item("item_skypiercer"),
        Seat::dire(HeroId::LINA).east(350).item(ItemId::MANTA),
    ])
    .passive()
    .build();

    s.hero(foe).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill0 = s.illusion(foe, 0);
    let ill1 = s.illusion(foe, 1);
    s.hero(foe).at(arena_east(1500));
    s.unit(ill1).at(dotaoss_testkit::arena_offset(1500, 300));
    s.unit(ill1).hold();
    s.unit(ill0).at(arena_east(350));
    s.unit(ill0).hold();
    s.advance(200.ms());

    s.hero(es).use_item_on("item_skypiercer", ill0).until_cast();
    s.advance(2.0.s());
    s.observe(es)
        .item("item_skypiercer")
        .cooldown
        .assert_in(Interval::data(
            "Riposte 2.25x near an illusion: 15 - 2.0 * 2.25 = 10.5",
            10.35.s()..=10.6.s(),
        ));
}

#[test]
fn skypiercer_lotus_orb_reflects_disarm_onto_caster() {
    // Live Dota 7029: casting Skypiercer onto a Lotus Orb Echo Shell target disarms BOTH the target
    // and the reflected caster with `modifier_skypiercer_debuff`.
    let (mut s, [es, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).item("item_skypiercer"),
        Seat::dire(HeroId::AXE).east(300).item(ItemId::LOTUS_ORB),
    ])
    .passive()
    .build();

    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.hero(es).use_item_on("item_skypiercer", foe).until_cast();
    s.advance(150.ms());
    s.observe(foe)
        .has_effect(effect("modifier_skypiercer_debuff"))
        .assert_true();
    s.observe(es)
        .has_effect(effect("modifier_skypiercer_debuff"))
        .assert_true();
}

#[test]
#[ignore = "pv3 RED: Skypiercer Riposte cooldown acceleration stops while the holder is dead because death removes Transform and pos() returns None (live act item_cd=0.0000s at respawn; dotaoss 1.9000s)"]
fn skypiercer_riposte_does_not_accelerate_in_backpack_and_accelerates_while_dead() {
    // Live Dota 7029:
    // - Backpacked Skypiercer near an enemy hero cools at 0.5x backpack rate only (NO 2.25x Riposte):
    //   after 4.0s -> 15 - 4.0 * 0.5 = 13.0s!
    // - Alive control moved outside 500u cools at 1.0x -> after 12.5s leaves ~2.5s CD!
    // - Dead holder near an enemy hero still gets 2.25x Riposte acceleration on active Skypiercer:
    //   by respawn at +12.5s, its 15s CD has completely finished (0.0s remaining vs ~2.5s at 1.0x)!
    let (mut s, [es_bp, es_far, es_dead, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).item("item_skypiercer"),
        Seat::rad(HeroId::EARTHSHAKER)
            .offset(0, -150)
            .item("item_skypiercer"),
        Seat::rad(HeroId::EARTHSHAKER)
            .offset(0, 150)
            .item("item_skypiercer"),
        Seat::dire(HeroId::AXE)
            .east(250)
            .item("item_dagon_5")
            .item("item_heart"),
    ])
    .passive()
    .build();

    s.hero(es_bp)
        .use_item_on("item_skypiercer", foe)
        .until_cast();
    s.hero(es_far)
        .use_item_on("item_skypiercer", foe)
        .until_cast();
    s.hero(es_dead)
        .use_item_on("item_skypiercer", foe)
        .until_cast();
    s.hero(es_bp).backpack("item_skypiercer", 0);
    s.hero(es_far).at(arena_east(850)).stop();
    s.set_hp(es_dead, 100);
    s.hero(foe)
        .use_item_on("item_dagon_5", es_dead)
        .until_cast();
    s.wait_death(es_dead);
    s.advance(4.0.s());

    s.observe(es_bp)
        .item("item_skypiercer")
        .cooldown
        .assert_in(Interval::data(
            "Backpacked Skypiercer cools at 0.5x only (~12.6..13.2s after 4s)",
            12.4.s()..=13.3.s(),
        ));

    // Wait past L1 respawn (12.5s total after death): es_dead is alive again with 0.0s CD,
    // while non-accelerated es_far still has ~2.5s CD left!
    s.advance(8.5.s());
    s.observe(es_dead).alive.assert_true();
    s.observe(es_far)
        .item("item_skypiercer")
        .cooldown
        .assert_in(Interval::data(
            "Control: active Skypiercer outside 500u cools at 1.0x (~2.0..2.7s left at 12.5s)",
            1.8.s()..=2.8.s(),
        ));
    s.observe(es_dead)
        .item("item_skypiercer")
        .cooldown
        .assert_eq(0.s());
}

#[test]
#[ignore = "pv3 RED: Skypiercer can target an untargetable enemy hero in Shadow Realm because item targeting does not check is_untargetable (live act modifier_skypiercer_debuff=false; dotaoss true)"]
fn skypiercer_cannot_target_untargetable_shadow_realm_dark_willow() {
    // Live Dota 7029: Skypiercer cannot target an untargetable enemy hero (Dark Willow after
    // Shadow Realm's 0.3s fade): disarm is not applied and Skypiercer stays off cooldown.
    // Control: before Shadow Realm, Skypiercer disarms Dark Willow cleanly!
    let (mut s, [es, dw]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).item("item_skypiercer"),
        Seat::dire(HeroId::DARK_WILLOW)
            .level(10)
            .learn(dotaoss_proto::AbilityId::SHADOW_REALM, 4)
            .east(350),
    ])
    .passive()
    .build();

    // Control: Skypiercer disarms Dark Willow before Shadow Realm.
    s.hero(es).use_item_on("item_skypiercer", dw).until_cast();
    s.advance(100.ms());
    s.observe(dw)
        .has_effect(effect("modifier_skypiercer_debuff"))
        .assert_true();

    // Wait for disarm to expire, refresh Skypiercer, Dark Willow enters Shadow Realm (+500ms).
    s.advance(3.3.s());
    s.hero(es).refresh_hero(true, true);
    s.hero(dw)
        .cast(dotaoss_proto::AbilityId::SHADOW_REALM)
        .until_cast();
    s.advance(500.ms());
    s.hero(es)
        .try_use_item_on("item_skypiercer", dw)
        .allow_rejected();
    s.advance(200.ms());
    s.observe(dw)
        .has_effect(effect("modifier_skypiercer_debuff"))
        .assert_false();
}
