//! Comprehensive parity tests for Healing Salve (`item_flask`).
//!
//! Verified against live Dota 7.42a (`build 7029`):
//! - Cost 100g (Home Shop), stock 5/5, restock 120s, stackable consumable.
//! - Self: `+30` HP/s for `13s` (`+390` HP), cast range `250`, Basic dispellable.
//! - Ally: half rate (`+15` HP/s) over full `13s` (`+195` HP).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, fixed};

/// Self-cast multi-beat HP timeline (`t = 3s, 7s, 11s, 13.5s, 16.5s`), charge stacking, and
/// recast refreshing duration without doubling regen rate.
#[test]
fn flask_self_heal_timeline_charges_and_recast_refresh() {
    // Lina L1: max_hp 620, base hp_regen 2.35/s (0.25 + 21 * 0.1).
    // Salve: +30 HP/s for 13s -> 32.35 HP/s while active.
    let (mut s, [lina, _foe]) = duel(
        Seat::rad(Hero::LINA).item("item_flask").hp(100),
        Seat::dire(Hero::AXE).east(800),
    );
    s.hero(lina).item("item_flask");
    s.advance(100.ms());
    s.observe(lina).item("item_flask").charges.assert_eq(2);

    s.hero(lina).use_item_on("item_flask", lina).until_cast();
    s.observe(lina).item("item_flask").charges.assert_eq(1);
    s.observe(lina).has_effect(Ef::MENDING).assert_true();

    // Mid-beat 1: t = 3s -> 100 + 3 * 32.35 = 197.05.
    s.advance(3.s());
    s.observe(lina).hp.assert_in(Interval::data(
        "Salve t=3s (100 + 3 * 32.35 = 197.1)",
        194..=200,
    ));

    // Mid-beat 2: t = 7s -> 100 + 7 * 32.35 = 326.45.
    s.advance(4.s());
    s.observe(lina).hp.assert_in(Interval::data(
        "Salve t=7s (100 + 7 * 32.35 = 326.5)",
        322..=331,
    ));

    // Mid-beat 3: t = 11s -> 100 + 11 * 32.35 = 455.85.
    s.advance(4.s());
    s.observe(lina).hp.assert_in(Interval::data(
        "Salve t=11s (100 + 11 * 32.35 = 455.9)",
        451..=461,
    ));

    // Recast at t = 11s after lowering HP to 100: refreshes 13s duration without doubling rate.
    s.hero(lina).set_vitals(Some(100), None);
    s.hero(lina).use_item_on("item_flask", lina).until_cast();
    s.observe(lina).item("item_flask").has.assert_false();
    s.observe(lina).has_effect(Ef::MENDING).assert_true();

    // 5s after recast (past original 13s expiry): still active at single 32.35 HP/s (~261.8 HP).
    s.advance(5.s());
    s.observe(lina).has_effect(Ef::MENDING).assert_true();
    s.observe(lina).hp.assert_in(Interval::data(
        "Refreshed Salve 5s after recast (single 32.35/s rate)",
        258..=266,
    ));

    // Wait past 13s from recast -> expires cleanly (+390 + 13.5 * 2.35 = 521.7).
    s.advance(8.5.s());
    s.observe(lina).has_effect(Ef::MENDING).assert_false();
    s.observe(lina).hp.assert_in(Interval::data(
        "Refreshed Salve expired at 13.5s (100 + 390 + 31.7 = 521.7)",
        517..=527,
    ));
    s.advance(3.s());
    s.observe(lina).hp.assert_in(Interval::data(
        "3s post-expiry only base 2.35/s regen (+7.05 HP)",
        524..=535,
    ));
}

/// Casting Healing Salve on an allied hero heals at half rate (`+15` HP/s) over full `13s`
/// (`t = 3s, 8s`) and is removed by Basic dispel.
#[test]
fn flask_ally_cast_timeline_and_basic_dispel() {
    let (mut s, [axe, lina, _foe]) = arena_passive([
        Seat::rad(Hero::AXE).item("item_flask"),
        Seat::rad(Hero::LINA).east(200).hp(100),
        Seat::dire(Hero::LION).east(900),
    ]);

    s.hero(axe).use_item_on("item_flask", lina).until_cast();
    s.observe(axe).item("item_flask").has.assert_false();
    s.observe(lina).has_effect(Ef::MENDING).assert_true();

    s.advance(3.s());
    s.observe(lina).hp.assert_in(Interval::data(
        "Ally Salve t=3s (100 + 3 * 17.35 = 152.1)",
        149..=156,
    ));

    s.advance(5.s());
    s.observe(lina).has_effect(Ef::MENDING).assert_true();
    s.observe(lina).hp.assert_in(Interval::data(
        "Ally Salve t=8s (100 + 8 * 17.35 = 238.8)",
        235..=243,
    ));

    // Basic dispel removes Salve on ally.
    s.dispel(lina, false, true);
    s.advance(100.ms());
    s.observe(lina).has_effect(Ef::MENDING).assert_false();
}

/// Healing Salve breaks on enemy hero damage, but survives enemy lane creep damage, self
/// HP-removal (Soul Ring), and enemy hero magic damage absorbed by a Pipe barrier.
#[test]
fn flask_breaks_on_hero_damage_survives_creep_self_and_barrier() {
    let (mut s, [am, lina]) = arena_facing([
        Seat::rad(Hero::ANTIMAGE)
            .items(["item_flask", "item_soul_ring", "item_pipe"])
            .hp(350)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(350)
            .level(1)
            .learn(Ab::DRAGON_SLAVE, 1)
            .held()
            .no_auto_attack(),
    ]);

    // 1. Self HP-removal (Soul Ring) does NOT break Salve.
    s.hero(am).use_item_on("item_flask", am).until_cast();
    s.observe(am).has_effect(Ef::MENDING).assert_true();
    s.hero(am).use_item("item_soul_ring").until_cast();
    s.advance(200.ms());
    s.observe(am).has_effect(Ef::MENDING).assert_true();

    // 2. Enemy lane creep attack does NOT break Salve.
    let creep = s.spawn_demo_melee_creep(lina, Team::Dire, arena_east(80));
    s.advance(100.ms());
    s.unit(creep).attack(am).until_hit_on(am);
    s.unit(creep).stop();
    s.advance(100.ms());
    s.observe(am).has_effect(Ef::MENDING).assert_true();
    s.hero(lina).destroy(creep);

    // 3. Enemy hero magic damage fully absorbed by Pipe barrier does NOT break Salve.
    s.hero(am).use_item("item_pipe").until_cast();
    s.advance(100.ms());
    s.hero(lina).cast_on(Ab::DRAGON_SLAVE, am).until_cast();
    s.advance(600.ms());
    s.observe(am).has_effect(Ef::MENDING).assert_true();

    // 4. Unblocked enemy hero attack breaks Salve immediately.
    s.hero(lina).attack(am).until_hit_on(am);
    s.hero(lina).stop();
    s.advance(100.ms());
    s.observe(am).has_effect(Ef::MENDING).assert_false();
}

/// Silence allows Healing Salve while Mute blocks it.
#[test]
fn flask_silence_allows_and_mute_blocks() {
    let (mut s, [lina, foe]) = duel(
        Seat::rad(Hero::LINA).item("item_flask").hp(200),
        Seat::dire(Hero::AXE).east(600),
    );
    s.hero(lina).item("item_flask");
    s.advance(100.ms());

    s.hero(foe).control(lina, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.observe(lina).silenced.assert_true();
    s.hero(lina).use_item_on("item_flask", lina).until_cast();
    s.observe(lina).has_effect(Ef::MENDING).assert_true();
    s.advance(2.1.s());

    s.hero(foe).control(lina, ControlKind::Mute, 2.s());
    s.advance(100.ms());
    s.observe(lina).muted.assert_true();
    s.hero(lina)
        .try_use_item_on("item_flask", lina)
        .expect_any_rejected();
}

/// Ordering Healing Salve on self (`UNIT_TARGET | IMMEDIATE`, no `IGNORE_CHANNEL`) while channeling
/// a Town Portal Scroll: live Dota 7029 keeps the TP channel and defers the order until the TP
/// lands (Healing Salve keeps its charge at `+0.1s`, the hero lands beside the Radiant fountain,
/// then Healing Salve consumes the charge right after landing).
#[test]
fn flask_ordered_mid_tp_scroll_is_deferred_until_the_tp_lands() {
    let (mut s, [axe, _foe]) = duel(
        Seat::rad(Hero::AXE).items(["item_flask", "item_tpscroll"]),
        Seat::dire(Hero::LINA).east(800),
    );
    s.hero(axe).item("item_flask");
    s.advance(100.ms());
    // Control (equal in both engines): ordered outside a channel it consumes one of two charges.
    s.hero(axe).use_item_on("item_flask", axe).until_cast();
    s.observe(axe).item("item_flask").charges.assert_eq(1);

    s.hero(axe).refresh_hero(true, true);
    let home = s.fountain_pos(Team::Radiant);
    s.hero(axe).use_item_on("item_tpscroll", home);
    s.advance(1.s());
    s.hero(axe).use_item_on("item_flask", axe);
    s.advance(100.ms());
    s.observe(axe).item("item_flask").charges.assert_eq(1);
    s.advance(2.5.s());
    s.observe(axe).pos.assert_within(
        home,
        Interval::data(
            "TP Scroll landed beside the Radiant fountain (not at the arena 11806u away)",
            fixed!(0)..=fixed!(1200),
        ),
    );
    // The deferred order spends the last charge right after the TP lands.
    s.observe(axe).item("item_flask").has.assert_false();
}

/// Stronger Healing Salve rate (+30/s self) wins when Self Salve is cast over an active Ally Salve
/// (+15/s -> +30/s = 161.75 over 5s); live Dota 7029 locks the first caster's rate on refresh and
/// stays stuck at +15/s (86 over 5s). Paired with `flask_ally_cast_does_not_downgrade_active_self_salve_rate`
/// so both orders enforce "stronger heal wins".
#[test]
fn flask_self_cast_upgrades_active_ally_salve_rate() {
    let (mut s, [ally_then_self, ally_only, helper1, helper2, _foe]) = arena_passive([
        Seat::rad(Hero::LINA).item("item_flask").hp(100),
        Seat::rad(Hero::LINA).offset(0, 300).hp(100),
        Seat::rad(Hero::AXE).east(150).item("item_flask"),
        Seat::rad(Hero::AXE).offset(150, 300).item("item_flask"),
        Seat::dire(Hero::LION).east(1000),
    ]);

    // Control: Ally Salve alone heals at +15/s (+ 2.35 = 17.35/s -> 86.75 over 5s).
    s.hero(helper2)
        .use_item_on("item_flask", ally_only)
        .until_cast();
    s.observe(helper2).item("item_flask").has.assert_false();

    // Ally Salve first (+15/s), then Self Salve (+30/s) -> upgrades to +30/s.
    s.hero(helper1)
        .use_item_on("item_flask", ally_then_self)
        .until_cast();
    s.advance(200.ms());
    s.hero(ally_then_self)
        .use_item_on("item_flask", ally_then_self)
        .until_cast();
    s.observe(ally_then_self)
        .item("item_flask")
        .has
        .assert_false();

    s.hero(ally_only).set_vitals(Some(100), None);
    s.hero(ally_then_self).set_vitals(Some(100), None);
    s.advance(100.ms());
    let hp_ctrl0 = s.observe(ally_only).hp;
    let hp_ats0 = s.observe(ally_then_self).hp;
    s.advance(5.s());
    (s.observe(ally_only).hp - hp_ctrl0).assert_in(Interval::data(
        "control: Ally Salve alone heals 5 * 17.35 = 86.75",
        83..=90,
    ));
    (s.observe(ally_then_self).hp - hp_ats0)
        .expect_dota_bug(
            "dota-742a-7029-salve-ally-first-blocks-self-rate",
            "Stronger heal wins in both orders: Self Salve upgrades active Ally Salve to +30/s (live 7029 stays stuck at +15/s)",
        )
        .assert_in(Interval::data(
            "Ally-then-Self Salve upgrades to 5 * 32.35 = 161.75",
            158..=166,
        ));
}

#[test]
#[ignore = "pv3 RED: Ally Healing Salve overwrites active Self Salve (+30/s) down to +15/s instead of stronger heal winning (5s hp_delta: expected 158..=166, dotaoss SOFT 87); keep flask_self_cast_upgrades_active_ally_salve_rate green too"]
fn flask_ally_cast_does_not_downgrade_active_self_salve_rate() {
    // Stronger heal wins in both orders (do not copy live 7029's "first cast sticks" bug —
    // `flask_self_cast_upgrades_active_ally_salve_rate` guards the reverse order).
    let (mut s, [self_then_ally, ally_only, helper1, helper2, _foe]) = arena_passive([
        Seat::rad(Hero::LINA).item("item_flask").hp(100),
        Seat::rad(Hero::LINA).offset(0, 300).hp(100),
        Seat::rad(Hero::AXE).east(150).item("item_flask"),
        Seat::rad(Hero::AXE).offset(150, 300).item("item_flask"),
        Seat::dire(Hero::LION).east(1000),
    ]);

    // Control: helper2 casts Ally Salve on ally_only -> half rate (+15/s).
    s.hero(helper2)
        .use_item_on("item_flask", ally_only)
        .until_cast();
    s.observe(helper2).item("item_flask").has.assert_false();

    // Self Salve (+30/s) first, then Ally Salve -> keeps +30/s.
    s.hero(self_then_ally)
        .use_item_on("item_flask", self_then_ally)
        .until_cast();
    s.advance(200.ms());
    s.hero(helper1)
        .use_item_on("item_flask", self_then_ally)
        .until_cast();
    s.observe(helper1).item("item_flask").has.assert_false();

    s.hero(ally_only).set_vitals(Some(100), None);
    s.hero(self_then_ally).set_vitals(Some(100), None);
    s.advance(100.ms());
    let hp_ctrl0 = s.observe(ally_only).hp;
    let hp_sta0 = s.observe(self_then_ally).hp;
    s.advance(5.s());
    (s.observe(ally_only).hp - hp_ctrl0).assert_in(Interval::data(
        "control: Ally Salve alone heals 5 * 17.35 = 86.75",
        83..=90,
    ));
    (s.observe(self_then_ally).hp - hp_sta0).assert_in(Interval::data(
        "Self-then-Ally Salve keeps 5 * 32.35 = 161.75",
        158..=166,
    ));
}
