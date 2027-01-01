//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Crella's Crozier (`item_crellas_crozier`)
//! and `item_recipe_crellas_crozier`.
//!
//! Covers: passive stats (+6 all stats, +450 HP, +450 mana), 900-radius passive aura
//! (`modifier_item_crellas_crozier_debuff`, 30% enemy hero heal reduction, creep excluded; NOT
//! widened by Chasm Stone), active (20 s CD shared `"ethereal"` with Ghost
//! Scepter, 4 s ethereal + -30% magic vuln, 90% active heal redirect to bearer, 1.0 s periodic 6% MS
//! steal timeline stacking for 2 s over a 900 u `active_radius` that Chasm Stone DOES widen,
//! surviving a backpack swap), basic dispel, auto-combine preserving Ghost Scepter starred
//! cooldown, standalone recipe, and non-VScript shop/lock/disassemble checks.

mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, DamageKind, EffectId as Ef, HeroId, ItemId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_offset, effect, item};

use dotaoss_scenarios::helpers::{fx, mark_at};

#[test]
fn crellas_crozier_passive_stats_and_30pct_heal_reduction_aura_radius() {
    // L1 Lina (STR 21, AGI 21, INT 28 -> max_hp 620, max_mana 411, armor 3.5):
    // + Crella's Crozier (+6 all, +450 HP, +450 mana):
    //   max_hp = 620 + 120 + 450 = 1190; max_mana = 411 + 72 + 450 = 933; armor = 4.5.
    // Passive aura 900 radius (AoE-affected): cuts enemy hero heal by 30% (Faerie Fire 85 -> 59..60).
    let (mut s, [lina, foe_in, foe_out]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item("item_crellas_crozier"),
        Seat::dire(HeroId::EARTHSHAKER)
            .east(800)
            .item("item_faerie_fire"),
        Seat::dire(HeroId::EARTHSHAKER)
            .east(1050)
            .item("item_faerie_fire"),
    ])
    .passive()
    .build();

    s.observe(lina).max_hp.assert_eq(1190);
    s.observe(lina).max_mana.assert_eq(933);
    s.observe(lina)
        .armor
        .assert_ratio(9, 2, "L1 Lina + Crella armor 27/6");

    s.observe(foe_in)
        .has_effect(Ef::CRELLAS_CROZIER_DEBUFF)
        .assert_true();
    s.observe(foe_out)
        .has_effect(Ef::CRELLAS_CROZIER_DEBUFF)
        .assert_false();

    // Both foes heal with Faerie Fire (85 base): foe_in heals 85*0.7 = 59.5; foe_out heals 85.
    s.hero(foe_in).set_vitals(Some(200), None);
    s.hero(foe_out).set_vitals(Some(200), None);
    s.advance(100.ms());
    let hp_in0 = s.observe(foe_in).hp;
    let hp_out0 = s.observe(foe_out).hp;
    s.hero(foe_in).use_item("item_faerie_fire").until_cast();
    s.hero(foe_out).use_item("item_faerie_fire").until_cast();
    s.advance(100.ms());

    (s.observe(foe_in).hp - hp_in0)
        .assert_in(Interval::data("85 * 0.70 = 59.5 + 0.1s regen", 59..=61));
    (s.observe(foe_out).hp - hp_out0)
        .assert_in(Interval::data("85 full heal + 0.1s regen", 85..=86));
}

#[test]
fn crellas_crozier_active_ethereal_heal_redirect_90pct_and_ms_steal_timeline() {
    // Active (4.0s duration, 20.0s CD shared "ethereal" with Ghost Scepter):
    // - Bearer becomes ethereal + disarmed (+30% magic damage taken, 0 physical attack dmg taken)
    // - Enemy hero inside 900 radius heals only 10% (90% redirected to bearer!)
    // - Every 1.0s steals 6% MS for 2.0s (stacking up to 2 stacks = 12%!)
    let (mut s, [lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .item("item_crellas_crozier")
            .item("item_ghost"),
        Seat::dire(HeroId::EARTHSHAKER)
            .east(400)
            .item("item_cheese")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(lina).set_vitals(Some(300), None);
    s.hero(foe).set_vitals(Some(300), None);
    s.advance(100.ms());

    // Activate Crella's Crozier -> ethereal + active buff + shared 20s CD on Ghost Scepter!
    // Read at +200ms (6 ticks): past live's 4-tick shared-CD propagation and on its 0.1s grid.
    s.hero(lina).use_item("item_crellas_crozier").until_cast();
    s.advance(200.ms());
    s.observe(lina).ethereal.assert_true();
    s.observe(lina).disarmed.assert_true();
    s.observe(lina)
        .has_effect(Ef::CRELLAS_CROZIER_ACTIVE)
        .assert_true();
    s.observe(lina)
        .item("item_crellas_crozier")
        .cooldown
        .assert_eq_10hz(19_800.ms());
    s.observe(lina)
        .item("item_ghost")
        .cooldown
        .assert_eq_10hz(19_800.ms());

    // Verify 90% active heal redirect: foe uses Cheese (2500 HP -> foe keeps 10% = ~250 immediately;
    // redirected heal is banked and paid to bearer on the next 1.0s collection pulse!).
    let foe_hp0 = s.observe(foe).hp;
    let lina_hp0 = s.observe(lina).hp;
    s.hero(foe).use_item("item_cheese").until_cast();
    s.advance(200.ms());
    (s.observe(foe).hp - foe_hp0)
        .assert_in(Interval::data("Cheese 2500 * 10% kept by foe", 245..=260));
    // MS steal pulse #1 fired at t=0 -> 1 stack (+6% MS: 290*1.06 = 307.4, ES 315*0.94 = 296.1).
    s.observe(lina)
        .has_effect(Ef::CRELLAS_CROZIER_MOVESPEED_BUFF)
        .assert_true();
    s.observe(foe)
        .has_effect(Ef::CRELLAS_CROZIER_MOVESPEED_DEBUFF)
        .assert_true();
    s.observe(lina).move_speed.assert_in(Interval::data(
        "1 stack at t=0.3s: 290*1.06 = 307.4",
        fx(307)..=fx(308),
    ));
    s.observe(foe).move_speed.assert_in(Interval::data(
        "1 stack at t=0.3s: 315*0.94 = 296.1",
        fx(296)..=fx(297),
    ));

    // At t = 1.3s (1.0s collection & MS pulse #2 landed): banked redirected heal fills Lina to
    // max HP (1190 from Crella + 100 from Ghost Scepter +5 STR = 1290 -> delta ~989 from 301),
    // AND 2 MS stacks active (12%: 290*1.12 = 324.8, 315*0.88 = 277.2)!
    s.advance(1.0.s());
    (s.observe(lina).hp - lina_hp0).assert_in(Interval::data(
        "Redirected heal delivered on 1.0s pulse -> 1290 max HP",
        980..=995,
    ));
    s.observe(lina).move_speed.assert_in(Interval::data(
        "2 stacks at t=1.3s: 290*1.12 = 324.8",
        fx(324)..=fx(325),
    ));
    s.observe(foe).move_speed.assert_in(Interval::data(
        "2 stacks at t=1.3s: 315*0.88 = 277.2",
        fx(277)..=fx(278),
    ));

    // At t = 2.3s (MS pulse #3 landed while stacks #1 & #2 still live): 3 stacks = 18%!
    s.advance(1.0.s());
    s.observe(lina).move_speed.assert_in(Interval::data(
        "3 stacks at t=2.3s: 290*1.18 = 342.2",
        fx(342)..=fx(343),
    ));
    s.observe(foe).move_speed.assert_in(Interval::data(
        "3 stacks at t=2.3s: 315*0.82 = 258.3",
        fx(258)..=fx(259),
    ));

    // After 4.0s active ends + 2.0s stack duration expires (advance 4.5s -> t=6.8s): ethereal & MS stacks gone!
    s.advance(4.5.s());
    s.observe(lina).ethereal.assert_false();
    s.observe(lina)
        .has_effect(Ef::CRELLAS_CROZIER_ACTIVE)
        .assert_false();
    s.observe(lina).move_speed.assert_eq(fx(290));
    s.observe(foe).move_speed.assert_eq(fx(315));
}

#[test]
fn crellas_crozier_combine_preserves_ghost_cd_basic_dispel_and_mute_vs_silence() {
    // 1. Starred Ghost Scepter* preserves cooldown when combined into Crella's Crozier!
    let (mut s, [lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .item("item_ghost")
            .item("item_soul_booster"),
        Seat::dire(HeroId::EARTHSHAKER).east(500),
    ])
    .passive()
    .build();

    s.hero(lina).use_item("item_ghost").until_cast();
    s.advance(1.0.s());
    // Ghost Scepter is at ~21s CD; combining with recipe preserves the cooldown on Crella's Crozier!
    s.hero(lina).item("item_recipe_crellas_crozier");
    s.advance(100.ms());
    s.observe(lina)
        .item("item_crellas_crozier")
        .has
        .assert_true();
    s.observe(lina)
        .item("item_crellas_crozier")
        .cooldown
        .assert_in(Interval::data(
            "preserved Ghost Scepter CD (~20.9s)",
            19.s()..=21.5.s(),
        ));

    // 2. Refresh, cast while Silenced -> succeeds, and basic dispel removes ethereal & active buff!
    s.hero(lina)
        .refresh()
        .control(lina, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.hero(lina).use_item("item_crellas_crozier").until_cast();
    s.advance(100.ms());
    s.observe(lina).ethereal.assert_true();

    // Extra +30% spell damage taken while ethereal on 100 raw magic:
    // L1 Lina + Crella (34 INT -> 25% + 34*0.125% = 29.25% MR -> mult 0.7075 * 1.30 = 0.91975 -> 91..92!).
    let m = s.checkpoint();
    s.hero(foe).hit(lina, 100, DamageKind::Magical);
    s.advance(100.ms());
    s.observe_damage_since(m, lina).assert_in(Interval::data(
        "100 magic * 0.7075 * 1.30 = 91.975",
        91..=93,
    ));

    // Basic dispel clears Ethereal status while modifier_item_crellas_crozier_active persists!
    s.hero(lina).dispel(false, true);
    s.advance(100.ms());
    s.observe(lina).ethereal.assert_false();
    s.observe(lina)
        .has_effect(Ef::CRELLAS_CROZIER_ACTIVE)
        .assert_true();

    // 3. Mute blocks active + standalone recipe is non-activatable (keep reject last).
    s.hero(lina).refresh().mute(2.s());
    s.advance(100.ms());
    s.hero(lina)
        .try_use_item("item_crellas_crozier")
        .expect_any_rejected();
}

#[test]
fn crellas_crozier_standalone_recipe_is_non_activatable() {
    let (mut s, [lina, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item("item_recipe_crellas_crozier"),
        Seat::dire(HeroId::EARTHSHAKER).east(500),
    ])
    .passive()
    .build();

    s.observe(lina).max_hp.assert_eq(620);
    s.observe(lina).max_mana.assert_eq(411);
    s.hero(lina)
        .try_use_item("item_recipe_crellas_crozier")
        .expect_any_rejected();
}

#[test]
fn crellas_crozier_aura_is_not_widened_by_chasm_stone() {
    // 930 u is outside 900 under both centre and hull-edge distance (930 - 24 > 900) and inside
    // the 940 u a widened aura would reach.
    let (mut s, [_lina, foe_in, foe_edge]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .item("item_crellas_crozier")
            .item("item_chasm_stone"),
        Seat::dire(HeroId::EARTHSHAKER)
            .east(800)
            .item("item_faerie_fire"),
        Seat::dire(HeroId::EARTHSHAKER)
            .east(930)
            .item("item_faerie_fire"),
    ])
    .passive()
    .build();

    s.hero(foe_in).set_vitals(Some(200), None);
    s.hero(foe_edge).set_vitals(Some(200), None);
    s.advance(100.ms());
    let hp_in0 = s.observe(foe_in).hp;
    let hp_edge0 = s.observe(foe_edge).hp;
    s.hero(foe_in).use_item("item_faerie_fire").until_cast();
    s.hero(foe_edge).use_item("item_faerie_fire").until_cast();
    s.advance(100.ms());
    (s.observe(foe_in).hp - hp_in0).assert_in(Interval::data(
        "control: 85 * 0.70 = 59.5 + 0.1s regen at 800 u",
        59..=60,
    ));
    (s.observe(foe_edge).hp - hp_edge0).assert_in(Interval::data(
        "85 full heal + 0.1s regen at 930 u",
        85..=86,
    ));
}

#[test]
fn crellas_crozier_active_movespeed_steal_radius_is_widened_by_chasm_stone() {
    // The active's 900 u `active_radius` (unlike the aura) takes Chasm Stone's +40 AoE on live 7029:
    // an enemy 925 u away loses 6% MS on the first pulse (315 * 0.94 = 296.1).
    let (mut s, [lina, foe_edge]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .item("item_crellas_crozier")
            .item("item_chasm_stone"),
        Seat::dire(HeroId::EARTHSHAKER).east(925),
    ])
    .passive()
    .build();

    s.hero(lina).use_item("item_crellas_crozier").until_cast();
    s.advance(300.ms());
    s.observe(foe_edge)
        .has_effect(Ef::CRELLAS_CROZIER_MOVESPEED_DEBUFF)
        .assert_true();
    s.observe(foe_edge).move_speed.assert_in(Interval::data(
        "1 stack at t=0.3s: 315*0.94 = 296.1",
        fx(296)..=fx(297),
    ));
}

#[test]
fn crellas_crozier_active_survives_moving_the_crozier_to_the_backpack() {
    let (mut s, [lina, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item("item_crellas_crozier"),
        Seat::dire(HeroId::EARTHSHAKER).east(500),
    ])
    .passive()
    .build();

    s.hero(lina).use_item("item_crellas_crozier").until_cast();
    s.advance(100.ms());
    s.observe(lina).ethereal.assert_true();
    s.hero(lina)
        .move_item(ItemSlot::of::<0>(), ItemSlot::of::<6>());
    s.advance(500.ms());
    // Control: the backpacked Crozier no longer grants +450 HP / +6 STR (L1 Lina's own 620 HP).
    s.observe(lina).max_hp.assert_eq(620);
    s.observe(lina).ethereal.assert_true();
    s.observe(lina)
        .has_effect(Ef::CRELLAS_CROZIER_ACTIVE)
        .assert_true();
}

/// Each pulse of the movement steal gives its stacks a fresh clock of one length: status
/// resistance, debuff amplification and Encore change that length once, not once a pulse.
#[test]
fn crellas_crozier_steal_clocks_keep_one_length_over_every_pulse() {
    let (mut s, [largo, foe, resister]) = TestServer::arena([
        Seat::rad(HeroId::LARGO)
            .level(10)
            .item("item_crellas_crozier")
            .neutral(
                4,
                "item_safety_bubble",
                Some(item("item_enhancement_timeless")),
            ),
        Seat::dire(HeroId::EARTHSHAKER).east(400),
        Seat::dire(HeroId::EARTHSHAKER)
            .offset(400, 200)
            .item(ItemId::SANGE_AND_YASHA),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(largo).use_item("item_crellas_crozier").until_cast();
    s.advance(200.ms());
    let mut pulses = Vec::new();
    for _ in 0..4 {
        let worn = [
            (largo, Ef::CRELLAS_CROZIER_MOVESPEED_BUFF),
            (foe, Ef::CRELLAS_CROZIER_MOVESPEED_DEBUFF),
            (resister, Ef::CRELLAS_CROZIER_MOVESPEED_DEBUFF),
        ];
        pulses.push(worn.map(|(seat, effect)| {
            s.view(seat)
                .effect(effect)
                .and_then(|effect| effect.time)
                .expect("a hero under the steal")
        }));
        s.advance(1.0.s());
    }
    assert!(pulses.iter().all(|pulse| *pulse == pulses[0]), "{pulses:?}");
    let [buff, slow, resisted] = pulses[0].map(|clock| clock.total);
    assert!(resisted < slow && slow < buff, "{pulses:?}");
}

/// The steal of Crella's Crozier slows a foe for two seconds past its last pulse on him.
#[test]
#[ignore = "pv3 RED: status resistance leaves the slow of Crella's Crozier its time (live 2 s; dotaoss 1.7 at 16%)"]
fn crellas_crozier_slows_for_its_two_seconds_under_status_resistance() {
    let slow = effect("modifier_item_crellas_crozier_movespeed_debuff");
    let lina = Seat::rad(HeroId::LINA)
        .level(20)
        .item("item_crellas_crozier");
    let (mut s, [lina, foe]) =
        TestServer::arena([lina, mark_at((400, 0)).item("item_sange_and_yasha")])
            .passive()
            .build();
    s.advance(100.ms());
    s.hero(lina).use_item("item_crellas_crozier").until_cast();
    s.advance(200.ms());
    s.observe(foe).has_effect(slow).assert_true();
    s.hero(foe).at(arena_offset(-300, 1000));
    s.advance(1650.ms());
    s.observe(foe).has_effect(slow).assert_true();
}
