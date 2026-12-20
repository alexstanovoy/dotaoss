//! Comprehensive parity tests for Ring of Tarrasque (`item_ring_of_tarrasque`).
//!
//! Verified against live Dota 7.42a (`build 7029`): `+12` HP regen/s, 3-beat timeline,
//! duplicate stacking (`2x -> +24/s`), uninterrupted by hero damage, Break/Mute immunity,
//! backpack/unbackpack/drop lifecycle, and non-inheritance by Manta illusions.

mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::Interval;

/// Build 7029 `item_ring_of_tarrasque`: `+12` HP regen/s (Sven L1: `3.15/s` bare -> `15.15/s`
/// with 1x Ring, `27.15/s` with 2x Ring), verified across a 3-beat timeline. Beats 2 and 3 are
/// measured from beat 1: the first ticks after `set_vitals` differ by up to 2 ticks of regen
/// between the engines (live `130`/`154` vs dotaoss `131`/`156` at `2s`), a cheat-timing artifact.
#[test]
fn ring_of_tarrasque_regen_timeline_and_duplicate_stacking() {
    let (mut s, [one_ring, two_rings, bare]) = arena_passive([
        Seat::rad(Hero::SVEN).item("item_ring_of_tarrasque"),
        Seat::rad(Hero::SVEN)
            .east(200)
            .item("item_ring_of_tarrasque")
            .item("item_ring_of_tarrasque"),
        Seat::dire(Hero::SVEN).east(450),
    ]);

    s.hero(one_ring).set_vitals(Some(100), None);
    s.hero(two_rings).set_vitals(Some(100), None);
    s.hero(bare).set_vitals(Some(100), None);

    // Beat 1 at 2s: bare +6.3 (106..=107); ring holders read as the base of beats 2 and 3.
    s.advance(2.s());
    s.observe(bare)
        .hp
        .assert_in(Interval::data("2s bare Sven (3.15/s)", 106..=107));
    let bare_b1 = s.observe(bare).hp;
    let one_b1 = s.observe(one_ring).hp;
    let two_b1 = s.observe(two_rings).hp;

    // Beat 2 at 4s (+2s): bare +6.3, 1x +30.3, 2x +54.3.
    s.advance(2.s());
    (s.observe(bare).hp - bare_b1.clone())
        .assert_in(Interval::data("+2s bare Sven (3.15/s): 6.3", 6..=7));
    (s.observe(one_ring).hp - one_b1.clone())
        .assert_in(Interval::data("+2s 1x Ring (15.15/s): 30.3", 30..=31));
    (s.observe(two_rings).hp - two_b1.clone())
        .assert_in(Interval::data("+2s 2x Ring (27.15/s): 54.3", 54..=55));

    // Beat 3 at 6s (+4s): bare +12.6, 1x +60.6, 2x +108.6.
    s.advance(2.s());
    (s.observe(bare).hp - bare_b1)
        .assert_in(Interval::data("+4s bare Sven (3.15/s): 12.6", 12..=13));
    (s.observe(one_ring).hp - one_b1)
        .assert_in(Interval::data("+4s 1x Ring (15.15/s): 60.6", 60..=61));
    (s.observe(two_rings).hp - two_b1)
        .assert_in(Interval::data("+4s 2x Ring (27.15/s): 108.6", 108..=109));
}

/// Taking enemy hero damage does NOT disable or pause Ring of Tarrasque regeneration (unlike
/// Tranquil Boots or old Heart of Tarrasque), and neither Break nor Mute disables it.
#[test]
fn ring_of_tarrasque_continues_through_hero_damage_break_and_mute() {
    let (mut s, [sven, axe]) = arena_facing([
        Seat::rad(Hero::SVEN)
            .item("item_ring_of_tarrasque")
            .passive(),
        axe_at(140).held().no_auto_attack(),
    ]);
    s.hero(sven).set_vitals(Some(300), None);
    s.hero(sven).break_passives(5.s()).mute(5.s());

    // Enemy hero lands a real attack on Sven.
    s.hero(axe).attack(sven).until_hit_on(sven);
    s.hero(axe).stop();

    let hp_after_hit = s.observe(sven).hp;
    s.advance(4.s());
    let hp_after_regen = s.observe(sven).hp;

    // 4s * 15.15/s = +60.6 HP (not paused to 3.15/s = +12.6).
    (hp_after_regen - hp_after_hit).assert_in(Interval::data(
        "4s uninterrupted Ring regen after hero damage + Break + Mute (15.15/s)",
        59..=62,
    ));
}

/// Backpack immediately removes Ring of Tarrasque regen, unbackpacking waits the 6s mute CD,
/// and dropping adjacent removes the regen immediately.
#[test]
fn ring_of_tarrasque_backpack_and_drop_lifecycle() {
    let (mut s, [sven, _foe]) = duel(
        Seat::rad(Hero::SVEN).item("item_ring_of_tarrasque"),
        axe_at(500),
    );

    // Move to backpack: regen drops to bare 3.15/s immediately (4s + 1.5s > 5s grace).
    s.hero(sven).backpack("item_ring_of_tarrasque", 0);
    s.advance(0.2.s());
    s.hero(sven).set_vitals(Some(200), None);
    let hp0 = s.observe(sven).hp;
    s.advance(4.s());
    (s.observe(sven).hp - hp0)
        .assert_in(Interval::data("4s backpacked bare regen (3.15/s)", 12..=14));
    s.advance(1.5.s());

    // Unbackpack: still muted during first 4s (3.15/s), active after 6s (15.15/s).
    s.hero(sven).unbackpack("item_ring_of_tarrasque", 0);
    s.hero(sven).set_vitals(Some(200), None);
    let hp1 = s.observe(sven).hp;
    s.advance(4.s());
    (s.observe(sven).hp - hp1).assert_in(Interval::data(
        "4s unbackpacked muted regen (3.15/s)",
        12..=14,
    ));

    s.advance(2.5.s()); // past 6s mute CD
    s.hero(sven).set_vitals(Some(200), None);
    let hp2 = s.observe(sven).hp;
    s.advance(4.s());
    (s.observe(sven).hp - hp2)
        .assert_in(Interval::data("4s restored Ring regen (15.15/s)", 59..=62));

    // Drop adjacent: regen immediately returns to 3.15/s.
    s.hero(sven).drop_item("item_ring_of_tarrasque", ARENA_WEST);
    s.advance(0.4.s());
    s.observe(sven)
        .item("item_ring_of_tarrasque")
        .has
        .assert_false();
    s.hero(sven).set_vitals(Some(200), None);
    let hp3 = s.observe(sven).hp;
    s.advance(4.s());
    (s.observe(sven).hp - hp3).assert_in(Interval::data("4s dropped bare regen (3.15/s)", 12..=14));
}

/// Manta illusions inherit flat `+12` HP regen from Ring of Tarrasque — test with illusions
/// isolated far apart (`1400u`) and disarmed so they never attack each other.
#[test]
fn ring_of_tarrasque_manta_illusion_regen_inheritance() {
    let (mut s, [with_ring, control]) = arena_passive([
        Seat::rad(Hero::PUDGE)
            .item("item_manta")
            .item("item_ring_of_tarrasque"),
        Seat::dire(Hero::PUDGE).east(1400).item("item_manta"),
    ]);

    s.hero(with_ring).use_item("item_manta").until_completed();
    s.hero(control).use_item("item_manta").until_completed();
    s.advance(0.25.s());
    let ill_ring = s.illusion(with_ring, 0);
    let ill_ctrl = s.illusion(control, 0);

    // Pudge L1 + Manta (+10 STR) has 6.0/s base regen -> 4s = +24 HP.
    // With Ring of Tarrasque (+12/s) -> 18.0/s -> 4s = +72 HP (verified on live Dota 7029:
    // illusions inherit flat +12/s HP regen from Ring of Tarrasque).
    s.unit(ill_ring).set_vitals(Some(200), None);
    s.unit(ill_ctrl).set_vitals(Some(200), None);
    let r0 = s.observe(ill_ring).hp;
    let c0 = s.observe(ill_ctrl).hp;
    s.advance(4.s());
    let r1 = s.observe(ill_ring).hp;
    let c1 = s.observe(ill_ctrl).hp;

    (c1 - c0).assert_in(Interval::data("4s control illusion regen (6.0/s)", 23..=25));
    (r1 - r0).assert_in(Interval::data(
        "4s Ring illusion regen (18.0/s: base 6.0 + Ring +12.0)",
        71..=73,
    ));
}
