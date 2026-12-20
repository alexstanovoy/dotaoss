//! Comprehensive parity tests for Forager's Health (`item_foragers_health`).
//!
//! Verified against live Dota 7.42a (`build 7029`):
//! - Unbuyable / unsellable consumable dropped by Forager's Kit (stackable up to 5).
//! - Passive `bonus_damage = 2` per charge (1 charge -> +2, 3 charges -> +6).
//! - Active heals `1%` max HP/s for `10s`, breaks on hero damage, Basic dispellable, ally-castable
//!   at 100% (`250` range), and stacks independently with Healing Salve (`modifier_foragers_health_buff`).

mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, fixed};

/// Passive `+2` damage on 1 charge, active `1%` max HP/s regen timeline across
/// `t = 3s, 6s, 9s, 10.5s, 13.5s`, and ally-cast at full 100% heal rate.
#[test]
fn foragers_health_passive_damage_active_regen_timeline_and_ally_cast() {
    // Lina L1 (620 HP) + 3x Soul Booster (+1275 HP) = 1895 max HP, base regen 2.35/s.
    // 1% of 1895 = 18.95 HP/s -> total 21.30 HP/s while active (10s = +189.5 HP).
    // Lina base avg dmg = 53.
    let (mut s, [lina, ally, _foe]) = arena_passive([
        Seat::rad(Hero::LINA)
            .items([
                "item_soul_booster",
                "item_soul_booster",
                "item_soul_booster",
            ])
            .hp(200),
        Seat::rad(Hero::LINA)
            .east(200)
            .items([
                "item_soul_booster",
                "item_soul_booster",
                "item_soul_booster",
            ])
            .hp(200),
        Seat::dire(Hero::AXE).east(800),
    ]);
    s.observe(lina).max_hp.assert_eq(1895);
    s.observe(lina).attack_damage.assert_eq(53);

    // 1x Forager's Health grants +2 damage (55).
    s.hero(lina).item("item_foragers_health");
    s.advance(100.ms());
    s.observe(lina)
        .item("item_foragers_health")
        .charges
        .assert_eq(1);
    s.observe(lina).attack_damage.assert_eq(55);

    // Eat Forager's Health -> item consumed, damage reverts to 53, heals 1% max HP/s for 10s.
    s.hero(lina).set_vitals(Some(200), None);
    s.hero(lina)
        .use_item_on("item_foragers_health", lina)
        .until_cast();
    s.observe(lina)
        .item("item_foragers_health")
        .has
        .assert_false();
    s.observe(lina).attack_damage.assert_eq(53);

    // t = 3s -> 200 + 3 * 21.30 = 263.9.
    s.advance(3.s());
    s.observe(lina).hp.assert_in(Interval::data(
        "Forager's Health t=3s (200 + 3 * 21.30 = 263.9)",
        260..=268,
    ));

    // t = 6s -> 200 + 6 * 21.30 = 327.8.
    s.advance(3.s());
    s.observe(lina).hp.assert_in(Interval::data(
        "Forager's Health t=6s (200 + 6 * 21.30 = 327.8)",
        323..=333,
    ));

    // t = 9s -> 200 + 9 * 21.30 = 391.7.
    s.advance(3.s());
    s.observe(lina).hp.assert_in(Interval::data(
        "Forager's Health t=9s (200 + 9 * 21.30 = 391.7)",
        386..=397,
    ));

    // t = 10.5s (expired): 200 + 189.5 + 10.5 * 2.35 = 414.2.
    s.advance(1.5.s());
    s.observe(lina).hp.assert_in(Interval::data(
        "Forager's Health expired at 10.5s (414.2)",
        408..=420,
    ));

    // +3s later: only base 2.35/s regen (+7.05 -> 421.2).
    s.advance(3.s());
    s.observe(lina).hp.assert_in(Interval::data(
        "Forager's Health 3s post-expiry (only +7.05 base regen)",
        415..=428,
    ));

    // Ally cast grants full 100% rate (1% max HP/s = 18.95 + 2.35 = 21.30/s -> +106.5 in 5s).
    s.hero(ally).set_vitals(Some(200), None);
    s.hero(lina).item("item_foragers_health");
    s.advance(100.ms());
    s.hero(lina)
        .use_item_on("item_foragers_health", ally)
        .until_cast();
    s.observe(lina)
        .item("item_foragers_health")
        .has
        .assert_false();
    s.advance(5.s());
    s.observe(ally).hp.assert_in(Interval::data(
        "Ally Forager's Health t=5s (200 + 5 * 21.30 = 306.5)",
        302..=311,
    ));
}

/// Live Dota 7029: Forager's Health passive `bonus_damage = 2` scales per stacked charge
/// (1 charge -> `53 + 2 = 55`, 3 charges -> `53 + 6 = 59`). `dotaoss` applies `bonus_damage`
/// flat once per slot regardless of charge count (`55`).
#[test]
#[ignore = "pv3 RED: item_foragers_health passive bonus_damage does not scale per charge (live 7029 attack_damage=59, dotaoss SOFT=55)"]
fn foragers_health_multi_charge_passive_damage_scales_per_charge() {
    let (mut s, [lina, _foe]) = duel(
        Seat::rad(Hero::LINA).item("item_foragers_health"),
        Seat::dire(Hero::AXE).east(900),
    );
    // Control (passes in both engines): 1 charge gives +2 dmg (53 -> 55).
    s.observe(lina)
        .item("item_foragers_health")
        .charges
        .assert_eq(1);
    s.observe(lina).attack_damage.assert_eq(55);

    // 3 stacked charges give +6 dmg (53 -> 59) in live Dota 7029.
    s.hero(lina)
        .item("item_foragers_health")
        .item("item_foragers_health");
    s.advance(100.ms());
    s.observe(lina)
        .item("item_foragers_health")
        .charges
        .assert_eq(3);
    s.observe(lina).attack_damage.assert_eq(59);
}

/// Live Dota 7029: Forager's Health uses its own modifier (`modifier_foragers_health_buff`) and
/// stacks simultaneously with Healing Salve (`modifier_flask_healing`): over 5s Lina heals from
/// 200 -> `461` (`+30/s + 18.95/s + 2.35/s`). `dotaoss` assigns `EffectId::MENDING` to
/// `item_foragers_health`, overwriting Healing Salve so Lina reaches only `308`.
#[test]
#[ignore = "pv3 RED: item_foragers_health reuses EffectId::MENDING and overwrites Healing Salve (live 7029 act hp=459..461 over 3 runs, dotaoss SOFT=308)"]
fn foragers_health_stacks_with_healing_salve() {
    let (mut s, [lina, _foe]) = duel(
        Seat::rad(Hero::LINA)
            .items([
                "item_soul_booster",
                "item_soul_booster",
                "item_soul_booster",
                "item_flask",
                "item_foragers_health",
            ])
            .hp(200),
        Seat::dire(Hero::AXE).east(800),
    );
    // Control (passes in both engines): max_hp = 1895.
    s.observe(lina).max_hp.assert_eq(1895);

    s.hero(lina).use_item_on("item_flask", lina).until_cast();
    s.hero(lina)
        .use_item_on("item_foragers_health", lina)
        .until_cast();
    // Over 5s: 200 + 5 * (30.0 + 18.95 + 2.35) = 456.5 (live 7029 act=461; dotaoss=308).
    s.advance(5.s());
    s.observe(lina).hp.assert_in(Interval::data(
        "Salve (+30/s) + Forager's Health (+18.95/s) + base (2.35/s) over 5s = 456.5",
        450..=464,
    ));
}

/// Forager's Health breaks on enemy hero damage, is dispelled by basic dispel, works under Silence,
/// and is blocked by Mute.
#[test]
fn foragers_health_damage_break_dispel_silence_and_mute() {
    let (mut s, [lina, foe]) = arena_facing([
        Seat::rad(Hero::LINA)
            .items([
                "item_soul_booster",
                "item_soul_booster",
                "item_soul_booster",
                "item_foragers_health",
            ])
            .hp(200)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA).east(350).held().no_auto_attack(),
    ]);
    s.hero(lina)
        .item("item_foragers_health")
        .item("item_foragers_health");
    s.advance(100.ms());

    // 1. Silence allows eating; enemy hero hit breaks the regen buff immediately.
    s.hero(foe).control(lina, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.hero(lina)
        .use_item_on("item_foragers_health", lina)
        .until_cast();
    s.hero(foe).attack(lina).until_hit_on(lina);
    s.hero(foe).stop();
    let hp_after_hit = s.observe(lina).hp;
    s.advance(4.s());
    (s.observe(lina).hp - hp_after_hit).assert_in(Interval::data(
        "Hero hit broke Forager's Health (only +9.4 base regen in 4s)",
        7..=12,
    ));

    // 2. Basic dispel removes Forager's Health regen.
    s.hero(lina).set_vitals(Some(200), None);
    s.hero(lina)
        .use_item_on("item_foragers_health", lina)
        .until_cast();
    s.dispel(lina, false, true);
    s.advance(4.s());
    s.observe(lina).hp.assert_in(Interval::data(
        "Basic dispel removed Forager's Health (200 + 9.4 base regen)",
        207..=213,
    ));

    // 3. Mute blocks eating Forager's Health.
    s.hero(foe).control(lina, ControlKind::Mute, 2.s());
    s.advance(100.ms());
    s.hero(lina)
        .try_use_item_on("item_foragers_health", lina)
        .expect_any_rejected();
}

/// Ordering Forager's Health on self (`UNIT_TARGET | IMMEDIATE`, no `IGNORE_CHANNEL`) while
/// channeling a Town Portal Scroll: live Dota 7029 keeps the TP channel and defers the order until
/// the TP lands (Forager's Health keeps its charge at `+0.1s`, the hero lands beside the Radiant
/// fountain, then Forager's Health consumes the charge right after landing); `dotaoss` breaks the
/// channel and casts at once (`match_world.rs` immediate-cast path calls `cancel_action` for every
/// item without `IGNORE_CHANNEL`).
#[test]
#[ignore = "pv3 RED: Forager's Health ordered mid-TP Scroll breaks the TP in dotaoss and consumes a charge at once (SOFT charges=0 at +0.1s, dist=11806) while live 7029 keeps the TP and consumes it only after the TP lands (act charges=1 at +0.1s, dist=200.57, item gone at +2.6s in both); match_world.rs immediate-cast path cancels channels for every non-IGNORE_CHANNEL item"]
fn foragers_health_ordered_mid_tp_scroll_is_deferred_until_the_tp_lands() {
    let (mut s, [axe, _foe]) = duel(
        Seat::rad(Hero::AXE).items(["item_foragers_health", "item_tpscroll"]),
        Seat::dire(Hero::LINA).east(800),
    );
    s.hero(axe).item("item_foragers_health");
    s.advance(100.ms());
    // Control (equal in both engines): ordered outside a channel it consumes one of two charges.
    s.hero(axe)
        .use_item_on("item_foragers_health", axe)
        .until_cast();
    s.observe(axe)
        .item("item_foragers_health")
        .charges
        .assert_eq(1);

    s.hero(axe).refresh_hero(true, true);
    let home = s.fountain_pos(Team::Radiant);
    s.hero(axe).use_item_on("item_tpscroll", home);
    s.advance(1.s());
    s.hero(axe).use_item_on("item_foragers_health", axe);
    s.advance(100.ms());
    s.observe(axe)
        .item("item_foragers_health")
        .charges
        .assert_eq(1);
    s.advance(2.5.s());
    s.observe(axe).pos.assert_within(
        home,
        Interval::data(
            "TP Scroll landed beside the Radiant fountain (not at the arena 11806u away)",
            fixed!(0)..=fixed!(1200),
        ),
    );
    // The deferred order spends the last charge right after the TP lands.
    s.observe(axe)
        .item("item_foragers_health")
        .has
        .assert_false();
}
