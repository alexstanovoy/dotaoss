//! Comprehensive parity tests for Headdress (`item_headdress`) and its recipe
//! (`item_recipe_headdress`).
//!
//! Verified against live Dota 7.42a (`build 7029`): recipe auto-combine (`item_ring_of_regen` +
//! `item_recipe_headdress`), standalone recipe non-activatable & zero stats, `+0.5` personal +
//! `+2.0` aura HP regen across a 3-beat timeline, exact `1200u` radius + `0.5s` linger + AoE
//! widening (Chasm Stone `+40`), duplicate/multi-holder aura deduplication,
//! backpack/drop/death/Break/Mute lifecycle, Manta illusion aura emission, and a RED for the
//! `+24u` target hull the live aura radius includes.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::Interval;

/// `item_recipe_headdress` grants zero stats on its own, cannot be activated, and auto-combines
/// with `item_ring_of_regen` into `item_headdress`.
#[test]
fn headdress_recipe_standalone_and_auto_combine() {
    let (mut s, [carrier, _foe]) = duel(
        Seat::rad(Hero::PUDGE).item("item_recipe_headdress"),
        sven_at(500),
    );
    s.observe(carrier)
        .item("item_recipe_headdress")
        .has
        .assert_true();
    s.observe(carrier).item("item_headdress").has.assert_false();
    s.observe(carrier)
        .has_effect(Ef::HEADDRESS_AURA)
        .assert_false();

    // Standalone recipe gives 0 extra regen (bare Pudge = 5.0/s -> +20 HP in 4s).
    s.hero(carrier).set_vitals(Some(200), None);
    let h0 = s.observe(carrier).hp;
    s.advance(4.s());
    (s.observe(carrier).hp - h0)
        .assert_in(Interval::data("4s bare Pudge with recipe only", 19..=21));

    // Grant Ring of Regen: auto-combines immediately into Headdress, consuming recipe + ring.
    s.hero(carrier).item("item_ring_of_regen");
    s.advance(0.1.s());
    s.observe(carrier).item("item_headdress").has.assert_true();
    s.observe(carrier)
        .item("item_recipe_headdress")
        .has
        .assert_false();
    s.observe(carrier)
        .item("item_ring_of_regen")
        .has
        .assert_false();
    s.observe(carrier)
        .has_effect(Ef::HEADDRESS_AURA)
        .assert_true();
}

/// Build 7029 `item_headdress`: carrier gets `+0.5` personal + `+2.0` aura (`7.5/s` on Pudge L1),
/// nearby ally gets `+2.0` aura (`7.0/s`), and nearby enemy gets `0` (`5.0/s`), verified across
/// a 3-beat timeline.
#[test]
fn headdress_personal_and_aura_regen_timeline_allies_only() {
    let (mut s, [carrier, ally, enemy]) = arena_passive([
        Seat::rad(Hero::PUDGE).item("item_headdress"),
        Seat::rad(Hero::PUDGE).east(300),
        Seat::dire(Hero::PUDGE).east(-300),
    ]);
    s.advance(0.2.s());
    s.observe(carrier)
        .has_effect(Ef::HEADDRESS_AURA)
        .assert_true();
    s.observe(ally).has_effect(Ef::HEADDRESS_AURA).assert_true();
    s.observe(enemy)
        .has_effect(Ef::HEADDRESS_AURA)
        .assert_false();

    s.hero(carrier).set_vitals(Some(150), None);
    s.hero(ally).set_vitals(Some(150), None);
    s.hero(enemy).set_vitals(Some(150), None);

    // Beat 1 at 4s: carrier +30 (180), ally +28 (178), enemy +20 (170).
    s.advance(4.s());
    s.observe(carrier)
        .hp
        .assert_in(Interval::data("4s carrier 7.5/s", 179..=181));
    s.observe(ally)
        .hp
        .assert_in(Interval::data("4s ally 7.0/s", 177..=179));
    s.observe(enemy)
        .hp
        .assert_in(Interval::data("4s enemy 5.0/s", 169..=171));

    // Beat 2 at 8s: carrier +60 (210), ally +56 (206), enemy +40 (190).
    s.advance(4.s());
    s.observe(carrier)
        .hp
        .assert_in(Interval::data("8s carrier 7.5/s", 209..=211));
    s.observe(ally)
        .hp
        .assert_in(Interval::data("8s ally 7.0/s", 205..=207));
    s.observe(enemy)
        .hp
        .assert_in(Interval::data("8s enemy 5.0/s", 189..=191));

    // Beat 3 at 12s: carrier +90 (240), ally +84 (234), enemy +60 (210).
    s.advance(4.s());
    s.observe(carrier)
        .hp
        .assert_in(Interval::data("12s carrier 7.5/s", 239..=241));
    s.observe(ally)
        .hp
        .assert_in(Interval::data("12s ally 7.0/s", 233..=235));
    s.observe(enemy)
        .hp
        .assert_in(Interval::data("12s enemy 5.0/s", 209..=211));
}

/// Exact `1200u` aura radius boundary, `0.5s` aura linger after leaving range, and AoE widening
/// (`+40` from Chasm Stone -> `1240u` reaches an ally at `1225u`).
#[test]
fn headdress_aura_radius_linger_and_aoe_widening() {
    let (mut s, [carrier, ally, _foe]) = arena_passive([
        Seat::rad(Hero::PUDGE).item("item_headdress"),
        Seat::rad(Hero::PUDGE).east(1180),
        sven_at(1500),
    ]);
    s.advance(0.2.s());
    s.observe(ally).has_effect(Ef::HEADDRESS_AURA).assert_true();

    // Teleport ally just outside bare 1200u (to 1225u): aura lingers at 0.2s, drops by 0.7s.
    s.hero(ally).at(arena_east(1225));
    s.advance(0.2.s());
    s.observe(ally).has_effect(Ef::HEADDRESS_AURA).assert_true();
    s.advance(0.55.s());
    s.observe(ally)
        .has_effect(Ef::HEADDRESS_AURA)
        .assert_false();

    // Equip Chasm Stone (+40 AoE -> 1240u): ally at 1225u regains Headdress aura.
    s.hero(carrier).item("item_chasm_stone");
    s.advance(0.25.s());
    s.observe(ally).has_effect(Ef::HEADDRESS_AURA).assert_true();
}

/// Duplicate Headdress on one carrier stacks `+0.5` personal regen (`+1.0` personal) while
/// deduplicating the `+2.0` aura (`8.0/s` carrier, `7.0/s` ally); two allied holders also
/// deduplicate the aura to a single `+2.0`.
#[test]
fn headdress_duplicate_and_multi_holder_aura_dedup() {
    let (mut s, [carrier1, carrier2, ally, _foe]) = arena_passive([
        Seat::rad(Hero::PUDGE)
            .item("item_headdress")
            .item("item_headdress"),
        Seat::rad(Hero::PUDGE).east(200).item("item_headdress"),
        Seat::rad(Hero::PUDGE).east(400),
        sven_at(1400),
    ]);
    s.advance(0.2.s());
    s.hero(carrier1).set_vitals(Some(150), None);
    s.hero(carrier2).set_vitals(Some(150), None);
    s.hero(ally).set_vitals(Some(150), None);

    // Over 6s: carrier1 (5 + 0.5 + 0.5 + 2.0 = 8.0/s -> +48), carrier2 (7.5/s -> +45),
    // ally (5 + 2.0 = 7.0/s -> +42, NOT +6.0 aura = +66!).
    s.advance(6.s());
    s.observe(carrier1)
        .hp
        .assert_in(Interval::data("6s 2x Headdress carrier (8.0/s)", 197..=199));
    s.observe(carrier2)
        .hp
        .assert_in(Interval::data("6s 1x Headdress carrier (7.5/s)", 194..=196));
    s.observe(ally)
        .hp
        .assert_in(Interval::data("6s ally single aura (7.0/s)", 191..=193));
}

/// Backpack, drop, and death stop Headdress aura (after `0.5s` linger); Break and Mute do NOT
/// disable Headdress aura; Manta illusions emit Headdress aura to nearby allies.
#[test]
fn headdress_backpack_drop_death_break_mute_and_illusion_aura() {
    let (mut s, [carrier, ally, _foe]) = arena_passive([
        Seat::rad(Hero::PUDGE)
            .item("item_headdress")
            .item("item_manta"),
        Seat::rad(Hero::PUDGE).east(-300),
        sven_at(1550),
    ]);
    s.advance(0.2.s());
    s.observe(ally).has_effect(Ef::HEADDRESS_AURA).assert_true();

    // Break + Mute keep Headdress aura active.
    s.hero(carrier).break_passives(3.s()).mute(3.s());
    s.advance(0.8.s());
    s.observe(carrier).broken.assert_true();
    s.observe(carrier).muted.assert_true();
    s.observe(ally).has_effect(Ef::HEADDRESS_AURA).assert_true();
    s.advance(2.5.s());

    // Manta illusion emits Headdress aura when main hero teleports out of range (1500u from ally).
    s.hero(carrier).use_item("item_manta").until_completed();
    s.advance(0.25.s());
    let ill = s.illusion(carrier, 0);
    let ill1 = s.illusion(carrier, 1);
    s.unit(ill1).at(arena_east(1400)).hold();
    s.hero(carrier).at(arena_east(1200));
    s.unit(ill).at(arena_east(-200)).hold();
    s.advance(0.8.s());
    s.observe(ally).has_effect(Ef::HEADDRESS_AURA).assert_true();

    // Move remaining illusion outside 1200u of ally (-300 -> +1300 = 1600u away), bring carrier back,
    // then backpack -> aura drops after 0.5s linger.
    s.unit(ill).at(arena_east(1300)).hold();
    s.hero(carrier).at(ARENA_WEST);
    s.advance(0.2.s());
    s.hero(carrier).backpack("item_headdress", 0);
    s.advance(0.75.s());
    s.observe(ally)
        .has_effect(Ef::HEADDRESS_AURA)
        .assert_false();

    // Unbackpack and wait past the 6s backpack mute: aura restores cleanly in both engines.
    s.hero(carrier).unbackpack("item_headdress", 0);
    s.advance(6.2.s());
    s.observe(ally).has_effect(Ef::HEADDRESS_AURA).assert_true();

    // Dropping Headdress stops aura after 0.5s linger.
    s.hero(carrier).drop_item("item_headdress", ARENA_WEST);
    s.advance(0.85.s());
    s.observe(carrier).item("item_headdress").has.assert_false();
    s.observe(ally)
        .has_effect(Ef::HEADDRESS_AURA)
        .assert_false();

    // Re-grant Headdress, verify aura restored, then suicide -> dead carrier stops aura.
    s.hero(carrier).item("item_headdress");
    s.advance(0.25.s());
    s.observe(ally).has_effect(Ef::HEADDRESS_AURA).assert_true();
    s.hero(carrier).suicide();
    s.advance(0.8.s());
    s.observe(ally)
        .has_effect(Ef::HEADDRESS_AURA)
        .assert_false();
}

/// Live Dota 7.42a (`build 7029`) measures Headdress's `1200u` aura to the target's hull: an
/// allied hero `1222u` away (`< 1200 + 24` hero hull) has the aura, as Assault Cuirass's aura
/// does. Controls: an ally at `1180u` has the aura and one at `1228u` (`> 1224u`) has none.
#[test]
fn headdress_aura_reaches_ally_within_target_hull() {
    let (mut s, [_carrier, ally, _foe]) = arena_passive([
        Seat::rad(Hero::PUDGE).item("item_headdress"),
        Seat::rad(Hero::PUDGE).east(1180),
        sven_at(-1500),
    ]);
    s.advance(0.3.s());
    s.observe(ally).has_effect(Ef::HEADDRESS_AURA).assert_true();

    // Control: 1228u is past 1200 + 24, so the aura drops after its 0.5s linger in both engines.
    s.hero(ally).at(arena_east(1228));
    s.advance(0.7.s());
    s.observe(ally)
        .has_effect(Ef::HEADDRESS_AURA)
        .assert_false();

    // 1222u: inside 1200 + 24 hull on live.
    s.hero(ally).at(arena_east(1222));
    s.advance(0.7.s());
    s.observe(ally).has_effect(Ef::HEADDRESS_AURA).assert_true();
}

#[test]
fn headdress_aura_stacks_with_mekansm_and_excludes_allied_lane_creeps() {
    // Confirmed on live Dota 7029:
    // - Headdress (+2.0 HP/s) stacks with Mekansm (+2.5 HP/s) on allied heroes: Lion L1 bare 2.30 ->
    //   +2.0 (4.30) with Headdress -> +4.5 (6.80) with Headdress + Mekansm (+68 HP over 10s).
    // - Headdress aura does NOT apply to allied lane creeps (remains at base 0.50 HP/s, no modifier).
    let (mut s, [holder, ally, _foe]) = TestServer::arena([
        Seat::rad(Hero::SVEN)
            .item("item_headdress")
            .item("item_mekansm")
            .held()
            .no_auto_attack(),
        Seat::rad(Hero::LION).east(200).held().no_auto_attack(),
        Seat::dire(Hero::SVEN).east(1500).held().no_auto_attack(),
    ])
    .build();
    let creep =
        s.spawn_demo_melee_creep(holder, Team::Radiant, dotaoss_testkit::arena_offset(0, 200));
    s.unit(creep).hold();
    s.advance(300.ms());

    s.observe(ally).has_effect(Ef::HEADDRESS_AURA).assert_true();
    s.observe(ally).has_effect(Ef::MEKANSM_AURA).assert_true();
    s.observe(creep)
        .has_effect(Ef::HEADDRESS_AURA)
        .assert_false();

    // Measure 10s regen on wounded ally: 6.80/s * 10s = +68 HP from 200 -> 268.
    s.set_hp(ally, 200);
    s.advance(10.s());
    s.observe(ally).hp.assert_in(Interval::data(
        "Lion L1 + Headdress (+2.0) + Mekansm (+2.5) = 6.80 HP/s * 10s from 200 = 268",
        266..=270,
    ));
}
