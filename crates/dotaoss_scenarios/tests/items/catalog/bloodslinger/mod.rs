//! Comprehensive parity tests for Bloodslinger (`item_bloodslinger`) and its recipe
//! (`item_recipe_bloodslinger`).
//!
//! Verified against live Dota 7.42a (`build 7029`): recipe standalone & auto-combine (`+100` HP,
//! `+8` INT, `+1.25` mana regen), `1200` cast range, `0.2s` cast point, `30s` CD (`blood_grenade`
//! shared CD), reusable `100` HP cost (non-lethal floor at 1 HP), `1400` projectile speed,
//! `300u` AoE (`affected_by_aoe_increase = 1`, widened by Chasm Stone `+40`), `50` magic impact +
//! `15/s` DoT for `5s` (`tick_rate = 1`), decaying slow `-30% -> -15%`, ignores Linken's/Lotus,
//! `DONT_PROC_OTHER_ABILITIES` (no Magic Stick charge), BKB/basic dispel, controls, and REDs for
//! the slow's continuous fade and the throw ordered mid-TP Scroll.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, fixed};

/// `item_recipe_bloodslinger` grants zero stats alone and auto-combines with `item_sobi_mask` +
/// 2× `item_mantle` + `item_blood_grenade` into `item_bloodslinger` (`+100` HP, `+8` INT = `+96`
/// mana & `+0.4/s` mana regen, `+1.25/s` flat mana regen -> `2.45/s` on Pudge L1).
#[test]
fn bloodslinger_recipe_standalone_auto_combine_and_stats() {
    let (mut s, [pudge, _foe]) = duel(
        Seat::rad(Hero::PUDGE).item("item_recipe_bloodslinger"),
        sven_at(500),
    );
    s.observe(pudge)
        .item("item_recipe_bloodslinger")
        .has
        .assert_true();
    s.observe(pudge)
        .item("item_bloodslinger")
        .has
        .assert_false();
    s.observe(pudge).max_hp.assert_eq(700);
    s.observe(pudge).max_mana.assert_eq(267);

    s.hero(pudge)
        .item("item_sobi_mask")
        .item("item_mantle")
        .item("item_mantle")
        .item("item_blood_grenade");
    s.advance(0.1.s());
    s.observe(pudge).item("item_bloodslinger").has.assert_true();
    s.observe(pudge)
        .item("item_recipe_bloodslinger")
        .has
        .assert_false();
    s.observe(pudge).max_hp.assert_eq(800);
    s.observe(pudge).max_mana.assert_eq(363);

    // Mana regen timeline: Pudge L1 0.8/s + 0.4/s (8 INT) + 1.25/s flat = 2.45/s -> +19.6 in 8s.
    s.hero(pudge).set_vitals(None, Some(50));
    s.advance(8.s());
    s.observe(pudge).mana.assert_in(Interval::data(
        "8s Bloodslinger Pudge mana regen (2.45/s)",
        68..=71,
    ));

    // Backpack & drop strip passive stats.
    s.hero(pudge).backpack("item_bloodslinger", 0);
    s.advance(0.1.s());
    s.observe(pudge).max_hp.assert_eq(700);
    s.observe(pudge).max_mana.assert_eq(267);

    s.hero(pudge).unbackpack("item_bloodslinger", 0);
    s.advance(6.2.s());
    s.observe(pudge).max_hp.assert_eq(800);
    s.hero(pudge).drop_item("item_bloodslinger", ARENA_WEST);
    s.advance(0.4.s());
    s.observe(pudge)
        .item("item_bloodslinger")
        .has
        .assert_false();
    s.observe(pudge).max_hp.assert_eq(700);
}

/// Reusable `100` HP cost (non-lethal at 1 HP), `30s` CD shared with `item_blood_grenade`,
/// `DONT_PROC_OTHER_ABILITIES` (grants 0 Magic Stick charges), `50` magic impact + `15/s` DoT
/// across 3+ beats over `5s`, and the `-30%` slow from impact to expiry (its fade is pinned by
/// `bloodslinger_decaying_slow_fades_continuously`).
#[test]
fn bloodslinger_hp_cost_shared_cd_dot_and_decaying_slow_timeline() {
    let (mut s, [caster, foe]) = arena_passive([
        Seat::rad(Hero::PUDGE).items(["item_bloodslinger", "item_blood_grenade"]),
        Seat::dire(Hero::PUDGE).east(400).item("item_magic_stick"),
    ]);

    // Cast at 50 HP -> non-lethal floor at 1 HP (plus ~1 HP regen over 0.2s cast point = 1..=3 HP).
    s.hero(caster).set_vitals(Some(50), None);
    let m0 = s.checkpoint();
    s.hero(caster)
        .use_item_on("item_bloodslinger", arena_east(400))
        .until_effect(foe, Ef::BLOODSLINGER_DEBUFF);

    // Item stays in inventory (reusable), 30s CD, shared CD with Blood Grenade, 0 Stick charges.
    s.observe(caster).alive.assert_true();
    s.observe(caster).hp.assert_in(Interval::data(
        "non-lethal 100 HP cost at 50 HP -> 1 HP floor",
        1..=4,
    ));
    s.observe(caster)
        .item("item_bloodslinger")
        .has
        .assert_true();
    s.observe(caster)
        .item("item_bloodslinger")
        .cooldown
        .assert_in(Interval::data(
            "30s CD minus ~0.3s flight",
            29.4.s()..=30.0.s(),
        ));
    s.observe(caster)
        .item("item_blood_grenade")
        .cooldown
        .assert_in(Interval::data(
            "shared blood_grenade CD",
            29.4.s()..=30.0.s(),
        ));
    s.observe(foe).item("item_magic_stick").charges.assert_eq(0);

    // Impact: 50 * 0.73 = 36.5 (36..=37), initial slow -30% (280 * 0.70 = 196).
    s.observe_damage_since(m0, foe)
        .by_item("item_bloodslinger")
        .assert_in(Interval::data("impact 50 * 0.73 = 36.5", 36..=37));
    s.observe(foe).move_speed.assert_eq(fixed!(196));

    // Beat 1 at +1.5s: 1 DoT tick (15 * 0.73 = 10.95 -> ~47..=48 total).
    s.advance(1.5.s());
    s.observe_damage_since(m0, foe)
        .by_item("item_bloodslinger")
        .assert_in(Interval::data(
            "impact + 1 tick: 65 * 0.73 = 47.45",
            46..=49,
        ));

    // Beat 2 at +3.5s: 3 DoT ticks (50 + 45 = 95 * 0.73 = 69.35).
    s.advance(2.0.s());
    s.observe_damage_since(m0, foe)
        .by_item("item_bloodslinger")
        .assert_in(Interval::data(
            "impact + 3 ticks: 95 * 0.73 = 69.35",
            67..=72,
        ));

    // Post-expiry at +5.5s: 5 DoT ticks total (50 + 75 = 125 * 0.73 = 91.25), debuff gone, MS 280.
    s.advance(2.0.s());
    s.observe(foe)
        .has_effect(Ef::BLOODSLINGER_DEBUFF)
        .assert_false();
    s.observe(foe).move_speed.assert_eq(fixed!(280));
    s.observe_damage_since(m0, foe)
        .by_item("item_bloodslinger")
        .assert_in(Interval::data(
            "impact + 5 ticks: 125 * 0.73 = 91.25",
            89..=93,
        ));
}

/// Bloodslinger's slow fades from `-30%` to `-15%` over its `5s` debuff, `30 - 3t` percent `t`
/// seconds after impact: Dota 7.42a (build 7029) reads that continuously (`25.5%` -> `208.6` MS
/// at `+1.5s`, `19.5%` -> `225.4` MS at `+3.5s`). Impact (`-30%`, `196` MS), the debuff at each
/// beat, and expiry (`280` MS) agree in both engines.
#[test]
fn bloodslinger_decaying_slow_fades_continuously() {
    let (mut s, [caster, foe]) = arena_passive([
        Seat::rad(Hero::PUDGE).item("item_bloodslinger"),
        Seat::dire(Hero::PUDGE).east(400),
    ]);
    s.hero(caster)
        .use_item_on("item_bloodslinger", arena_east(400))
        .until_effect(foe, Ef::BLOODSLINGER_DEBUFF);
    s.observe(foe).move_speed.assert_eq(fixed!(196));

    s.advance(1.5.s());
    s.observe(foe)
        .has_effect(Ef::BLOODSLINGER_DEBUFF)
        .assert_true();
    s.observe(foe).move_speed.assert_in(Interval::data(
        "280 * (1 - (30 - 3 * 1.5)%) = 208.6 +/- 1 tick of fade (0.28)",
        fixed!(208.3)..=fixed!(208.9),
    ));

    s.advance(2.0.s());
    s.observe(foe)
        .has_effect(Ef::BLOODSLINGER_DEBUFF)
        .assert_true();
    s.observe(foe).move_speed.assert_in(Interval::data(
        "280 * (1 - (30 - 3 * 3.5)%) = 225.4 +/- 1 tick of fade (0.28)",
        fixed!(225.1)..=fixed!(225.7),
    ));

    s.advance(2.0.s());
    s.observe(foe)
        .has_effect(Ef::BLOODSLINGER_DEBUFF)
        .assert_false();
    s.observe(foe).move_speed.assert_eq(fixed!(280));
}

/// `300u` AoE boundary (`275u` hit vs `325u` miss bare; `325u` hit with Chasm Stone `+40` AoE ->
/// `340u`), ignores Linken's Sphere and Lotus Orb, clears on basic dispel, and blocked by Mute.
#[test]
fn bloodslinger_aoe_widening_linkens_lotus_dispel_and_controls() {
    let (mut s, [caster, near_foe, far_foe]) = arena_passive([
        Seat::rad(Hero::PUDGE).item("item_bloodslinger"),
        Seat::dire(Hero::PUDGE)
            .east(125) // 275u west of aim point 400 (inside 300u)
            .items(["item_sphere", "item_lotus_orb"]),
        Seat::dire(Hero::PUDGE).east(725), // 325u east of aim point 400 (outside 300u, inside 340u)
    ]);

    // Activate Lotus Orb on near_foe (also carries Linken's Sphere): point-AoE Bloodslinger ignores both!
    s.hero(near_foe)
        .use_item_on("item_lotus_orb", near_foe)
        .until_cast();
    s.hero(caster)
        .use_item_on("item_bloodslinger", arena_east(400))
        .until_effect(near_foe, Ef::BLOODSLINGER_DEBUFF);

    s.observe(near_foe)
        .has_effect(Ef::BLOODSLINGER_DEBUFF)
        .assert_true();
    s.observe(far_foe)
        .has_effect(Ef::BLOODSLINGER_DEBUFF)
        .assert_false();
    s.observe(near_foe)
        .item("item_sphere")
        .cooldown
        .assert_eq(0.s());
    s.observe(caster)
        .has_effect(Ef::BLOODSLINGER_DEBUFF)
        .assert_false();

    // Basic dispel removes Bloodslinger debuff.
    s.hero(near_foe).dispel(false, false);
    s.advance(0.1.s());
    s.observe(near_foe)
        .has_effect(Ef::BLOODSLINGER_DEBUFF)
        .assert_false();

    // Equip Chasm Stone (+40 AoE -> 340u): aiming at 400 now hits far_foe at 725 (325u away)!
    s.hero(caster)
        .refresh_hero(true, true)
        .item("item_chasm_stone");
    s.hero(caster)
        .use_item_on("item_bloodslinger", arena_east(400))
        .until_effect(far_foe, Ef::BLOODSLINGER_DEBUFF);
    s.observe(far_foe)
        .has_effect(Ef::BLOODSLINGER_DEBUFF)
        .assert_true();

    // Mute blocks Bloodslinger; Silence allows Bloodslinger.
    s.hero(caster).refresh_hero(true, true).mute(2.s());
    s.advance(0.1.s());
    s.hero(caster)
        .try_use_item_on("item_bloodslinger", arena_east(400))
        .allow_rejected();
    s.advance(0.1.s());
    s.observe(caster)
        .item("item_bloodslinger")
        .cooldown
        .assert_eq(0.s());
    s.advance(2.0.s());
    s.hero(caster)
        .control(caster, dotaoss_proto::ControlKind::Silence, 2.s());
    s.advance(0.1.s());
    s.hero(caster)
        .use_item_on("item_bloodslinger", arena_east(400))
        .until_cast();
    s.observe(caster)
        .item("item_bloodslinger")
        .cooldown
        .assert_in(Interval::data(
            "Bloodslinger cast while Silenced",
            29.5.s()..=30.0.s(),
        ));
}

/// Bloodslinger (`POINT | AOE`, not `IMMEDIATE`) ordered mid-TP Scroll channel: live Dota 7.42a
/// (`build 7029`) drops the order (`item_cd == 0` mid-TP and after landing, no HP spent) and the TP
/// lands. Control: Phase Boots (`IGNORE_CHANNEL`) ordered mid-TP keep the channel in both engines.
#[test]
fn bloodslinger_mid_tp_scroll_order_is_dropped_and_tp_completes() {
    let (mut s, [pudge, _foe]) = duel(
        Seat::rad(Hero::PUDGE).items(["item_bloodslinger", "item_tpscroll"]),
        sven_at(400),
    );
    super::phase_boots_keep_tp_channel(&mut s, pudge);

    let home = s.fountain_pos(Team::Radiant);
    s.hero(pudge).use_item_on("item_tpscroll", home);
    s.advance(0.6.s());
    s.hero(pudge)
        .try_use_item_on("item_bloodslinger", arena_east(400))
        .allow_rejected();
    s.advance(0.3.s());
    s.observe(pudge)
        .item("item_bloodslinger")
        .cooldown
        .assert_eq(0.s());
    s.advance(3.2.s());
    s.observe(pudge)
        .pos
        .assert_outside(ARENA_WEST, fixed!(1000));
    s.observe(pudge)
        .item("item_bloodslinger")
        .cooldown
        .assert_eq(0.s());
}

#[test]
#[ignore = "pv3 RED: Bloodslinger slow scales down on impact under Status Resistance because fold divides remaining ticks by unscaled 5s total (live Enrage 50% SR: ~222 MS; dotaoss: ~243 MS)"]
fn bloodslinger_slow_starts_at_full_30_pct_under_status_resistance() {
    let (mut s, [lion, ursa]) = duel(
        Seat::rad(Hero::LION).item("item_bloodslinger"),
        Seat::dire(Hero::URSA)
            .east(400)
            .level(18)
            .skills(&[(Ab::URSA_ENRAGE, 3)]),
    );
    s.advance(100.ms());

    // Control: Ursa without Enrage takes full 30% initial slow (~217..225 MS right after impact).
    s.observe(ursa).move_speed.assert_eq(fixed!(310));
    s.hero(lion)
        .use_item_on("item_bloodslinger", arena_east(400))
        .until_cast();
    s.advance(400.ms());
    s.observe(ursa).move_speed.assert_in(Interval::data(
        "unresisted Bloodslinger initial slow (~218..228 MS)",
        fixed!(215)..=fixed!(230),
    ));

    // Wait out debuff, cast Enrage (50% Status Resistance, 0% Slow Resistance -> 2.5s duration),
    // and throw Bloodslinger again: live starts at full -30% (~218..228 MS), dotaoss at -22% (~243 MS).
    s.advance(5.5.s());
    s.hero(lion).refresh_hero(true, true);
    s.hero(ursa).cast(Ab::URSA_ENRAGE).until_cast();
    s.hero(lion)
        .use_item_on("item_bloodslinger", arena_east(400))
        .until_cast();
    s.advance(400.ms());
    s.observe(ursa)
        .has_effect(Ef::BLOODSLINGER_DEBUFF)
        .assert_true();
    s.observe(ursa).move_speed.assert_in(Interval::data(
        "Bloodslinger under 50% SR Enrage still starts near -30% slow (~218..230 MS, not ~243 MS)",
        fixed!(215)..=fixed!(231),
    ));
}

#[test]
fn bloodslinger_projectile_still_lands_when_caster_dies_in_flight() {
    let (mut s, [lion, ctrl, victim]) = arena_passive([
        Seat::rad(Hero::LION).item("item_bloodslinger"),
        Seat::dire(Hero::AXE).east(900).item("item_heart"),
        Seat::dire(Hero::AXE).offset(900, 600).item("item_heart"),
    ]);
    s.advance(100.ms());

    // Control: living caster's throw at 900u lands and applies debuff + impact damage.
    let m0 = s.checkpoint();
    s.hero(lion)
        .use_item_on("item_bloodslinger", arena_east(900))
        .until_cast();
    s.advance(1.0.s());
    s.observe(ctrl)
        .has_effect(Ef::BLOODSLINGER_DEBUFF)
        .assert_true();
    s.observe_damage_since(m0, ctrl)
        .by_item("item_bloodslinger")
        .assert_in(Interval::data("Bloodslinger impact at 900u", 34..=55));

    // Throw at (900, 600) (~1082u -> ~0.77s flight) and kill caster at +0.1s while projectile is mid-flight.
    s.hero(lion).refresh_hero(true, true);
    let m1 = s.checkpoint();
    s.hero(lion)
        .use_item_on("item_bloodslinger", dotaoss_testkit::arena_offset(900, 600))
        .until_cast();
    s.advance(100.ms());
    s.observe(victim)
        .has_effect(Ef::BLOODSLINGER_DEBUFF)
        .assert_false();
    s.hero(ctrl)
        .hit(lion, 5000, dotaoss_proto::DamageKind::Pure);
    s.advance(1.2.s());

    s.observe(lion).alive.assert_false();
    s.observe(victim)
        .has_effect(Ef::BLOODSLINGER_DEBUFF)
        .assert_true();
    s.observe_damage_since(m1, victim)
        .by_item("item_bloodslinger")
        .assert_in(Interval::data(
            "in-flight Bloodslinger still impacts after caster dies",
            34..=55,
        ));
}

#[test]
#[ignore = "pv3 RED: Bloodslinger reads AoE bonus at impact instead of snapshotting on cast (live: equipping Gleipnir mid-flight misses enemy at 330u; dotaoss: retroactively widens and hits)"]
fn bloodslinger_snapshots_aoe_radius_on_cast_not_impact() {
    let (mut s, [lion, near_foe, far_foe]) = arena_passive([
        Seat::rad(Hero::LION).item("item_bloodslinger"),
        Seat::dire(Hero::AXE).east(1000).item("item_heart"),
        Seat::dire(Hero::AXE).offset(1000, 330).item("item_heart"),
    ]);
    s.advance(100.ms());

    // Throw bare (300u radius) at (1000, 0) (~0.71s flight); equip Gleipnir (+60 AoE) mid-flight.
    s.hero(lion)
        .use_item_on("item_bloodslinger", arena_east(1000))
        .until_cast();
    s.advance(150.ms());
    s.hero(lion).item("item_gungir");
    s.advance(900.ms());

    // Control: near_foe at center IS hit.
    s.observe(near_foe)
        .has_effect(Ef::BLOODSLINGER_DEBUFF)
        .assert_true();
    // far_foe at 330u (outside 300u cast-time AoE) must NOT be hit by mid-flight Gleipnir.
    s.observe(far_foe)
        .has_effect(Ef::BLOODSLINGER_DEBUFF)
        .assert_false();
}

#[test]
fn bloodslinger_hp_cost_keeps_healing_salve_and_does_not_mute_blink() {
    let (mut s, [lion, _foe]) = duel(
        Seat::rad(Hero::LION)
            .items(["item_bloodslinger", "item_flask", "item_blink"])
            .hp(300),
        sven_at(600),
    );
    s.advance(100.ms());

    s.hero(lion).use_item_on("item_flask", lion).until_cast();
    s.advance(200.ms());
    s.observe(lion).has_effect(Ef::MENDING).assert_true();

    s.hero(lion)
        .use_item_on("item_bloodslinger", arena_east(600))
        .until_cast();
    s.advance(200.ms());
    // 100 HP self-cost is HP removal: keeps Healing Salve running and does not mute Blink Dagger.
    s.observe(lion).has_effect(Ef::MENDING).assert_true();
    s.observe(lion).item("item_blink").cooldown.assert_eq(0.s());
}
