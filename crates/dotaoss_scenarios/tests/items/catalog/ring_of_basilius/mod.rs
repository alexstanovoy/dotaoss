//! Comprehensive parity tests for Ring of Basilius (`item_ring_of_basilius` + `item_recipe_ring_of_basilius`).
//!
//! Verified against live Dota 7.42a (`build 7029`):
//! - Cost 425g = Sage's Mask (175g) + Recipe (250g).
//! - Passive `+0.25` personal mana regen + `1.0` allied aura mana regen within `1200u`
//!   (`affected_by_aoe_increase = 1`, `0.5s` linger). Purely passive (non-activatable).
//! - Note: `dotaoss_core::effect` uses key `"modifier_item_ring_of_basilius_aura"` while live
//!   Dota 7029 uses `"modifier_item_ring_of_basilius_effect"`; tests verify gameplay mana regen.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::Interval;

/// Auto-combining Sage's Mask + Recipe produces Ring of Basilius; holder gains `+1.25` mana/s
/// (`+0.25` self + `+1.0` aura), ally within `1200u` gains `+1.0` mana/s, ally outside `1200u`
/// and enemies gain `0`; Gleipnir AoE bonus expands the aura past `1200u`.
#[test]
fn ring_of_basilius_combine_self_and_aura_regen_radius_and_aoe_expansion() {
    // Anti-Mage L1: INT 12 -> max_mana 219, base mana_regen 0.6/s.
    // Holder (with Basilius): 0.6 + 0.25 + 1.0 = 1.85/s -> over 10s = 18.5 mana.
    // Ally near (1100u): 0.6 + 1.0 = 1.6/s -> over 10s = 16.0 mana.
    // Ally far (1240u, outside 1200u): 0.6/s -> over 10s = 6.0 mana.
    // Enemy near (200u): 0.6/s -> over 10s = 6.0 mana.
    let (mut s, [carrier, ally_near, ally_far, foe]) = arena_passive([
        Seat::rad(Hero::ANTIMAGE).pools(100, 0),
        Seat::rad(Hero::ANTIMAGE).east(1100).pools(100, 0),
        Seat::rad(Hero::ANTIMAGE).east(1240).pools(100, 0),
        Seat::dire(Hero::ANTIMAGE).east(200).pools(100, 0),
    ]);

    // Auto-combine Sage's Mask + Recipe -> Ring of Basilius.
    s.hero(carrier)
        .item("item_sobi_mask")
        .item("item_recipe_ring_of_basilius");
    s.advance(100.ms());
    s.observe(carrier)
        .item("item_ring_of_basilius")
        .has
        .assert_true();
    s.observe(carrier).item("item_sobi_mask").has.assert_false();
    s.observe(carrier)
        .item("item_recipe_ring_of_basilius")
        .has
        .assert_false();

    // Reset mana to 0 and measure 10s of mana regen.
    for u in [carrier, ally_near, ally_far, foe] {
        s.hero(u).set_vitals(None, Some(0));
    }
    s.advance(10.s());
    s.observe(carrier).mana.assert_in(Interval::data(
        "Carrier mana after 10s (0.6 base + 0.25 self + 1.0 aura = 18.5)",
        17..=20,
    ));
    s.observe(ally_near).mana.assert_in(Interval::data(
        "Ally at 1100u after 10s (0.6 base + 1.0 aura = 16.0)",
        15..=17,
    ));
    s.observe(ally_far).mana.assert_in(Interval::data(
        "Ally at 1240u outside 1200u aura (0.6 base = 6.0)",
        5..=7,
    ));
    s.observe(foe).mana.assert_in(Interval::data(
        "Enemy at 200u gets no Basilius aura (0.6 base = 6.0)",
        5..=7,
    ));

    // Gleipnir (+75 AoE bonus -> 1275u aura radius) reaches ally_far at 1240u!
    // Equip Gleipnir before equipping a fresh Basilius so the aura attaches with the AoE bonus.
    s.hero(carrier)
        .drop_item("item_ring_of_basilius", arena_east(-40));
    s.advance(300.ms());
    s.hero(carrier)
        .item("item_gungir")
        .item("item_ring_of_basilius");
    s.advance(200.ms());
    s.hero(ally_far).set_vitals(None, Some(0));
    s.advance(10.s());
    s.observe(ally_far).mana.assert_in(Interval::data(
        "Ally at 1240u inside Gleipnir-widened 1275u aura (16.0 mana)",
        15..=17,
    ));
}

/// Duplicate Ring of Basilius stacks personal `+0.25` mana/s without double-stacking the `+1.0`
/// aura; backpacking removes aura after 0.5s linger; Manta illusions project the aura; Break and
/// Mute do not disable it; purely passive (non-activatable).
#[test]
fn ring_of_basilius_dedup_backpack_linger_illusion_break_mute_and_passive() {
    let (mut s, [carrier, ally, foe]) = arena_passive([
        Seat::rad(Hero::ANTIMAGE).items(["item_ring_of_basilius", "item_manta"]),
        Seat::rad(Hero::ANTIMAGE).east(200).pools(100, 0),
        Seat::dire(Hero::LINA).east(800),
    ]);

    // Second Basilius on carrier: aura does NOT double-stack on ally (still 0.6 + 1.0 = 1.6/s -> 16 in 10s).
    s.hero(carrier).item("item_ring_of_basilius");
    s.advance(100.ms());
    s.hero(ally).set_vitals(None, Some(0));
    s.advance(10.s());
    s.observe(ally).mana.assert_in(Interval::data(
        "2x Basilius aura does not double-stack on ally (16.0 mana, not 26.0)",
        15..=17,
    ));

    // Drop one copy and test Break + Mute do not disable Basilius aura.
    s.hero(carrier)
        .drop_item("item_ring_of_basilius", arena_east(-40));
    s.advance(300.ms());
    s.hero(foe).control(carrier, ControlKind::Break, 6.s());
    s.hero(foe).control(carrier, ControlKind::Mute, 6.s());
    s.hero(ally).set_vitals(None, Some(0));
    s.advance(5.s());
    s.observe(ally).mana.assert_in(Interval::data(
        "Basilius aura persists under carrier Break+Mute (5 * 1.6 = 8.0)",
        7..=9,
    ));
    s.advance(1.2.s());

    // Manta illusion projects Basilius aura even when real hero moves >1200u away (ally at east(200),
    // carrier moves to west(1100) -> 1300u away, or ally at east(200), carrier at east(1450) -> wait:
    // keep carrier at ARENA_WEST, move ally to east(200) and carrier to arena_east(-1100)? Even
    // simpler: move carrier to arena_east(1440) is 1240u from east(200), wait east(1440) = 14688!
    // Check safe coords: ARENA_WEST is 13248; east(1240) = 14488 is proven clear, and west(200) = 13048
    // is clear! Put carrier at west(200) & ally at east(1050) -> 1250u apart!
    s.hero(carrier).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let ill = s.illusion(carrier, 0);
    let ill1 = s.illusion(carrier, 1);
    s.unit(ill).stop();
    s.unit(ill1).stop();
    s.hero(carrier).at(arena_east(1440));
    s.advance(700.ms());
    s.hero(ally).set_vitals(None, Some(0));
    s.advance(10.s());
    s.observe(ally).mana.assert_in(Interval::data(
        "Manta illusion projects Ring of Basilius aura (10 * 1.6 = 16.0)",
        15..=17,
    ));

    // Wait for 20s Manta illusions to expire naturally, return carrier, backpack Basilius, wait 0.7s
    // past 0.5s linger -> aura gone (0.6/s = 6.0).
    s.advance(10.s());
    s.hero(carrier).at(ARENA_WEST);
    s.hero(carrier).backpack("item_ring_of_basilius", 0);
    s.advance(700.ms());
    s.hero(ally).set_vitals(None, Some(0));
    s.advance(10.s());
    s.observe(ally).mana.assert_in(Interval::data(
        "Backpacked Basilius stops aura after 0.5s linger (10 * 0.6 = 6.0)",
        5..=7,
    ));

    // Move back after >5s, wait 6.2s mute, verify purely passive (non-activatable).
    s.hero(carrier).unbackpack("item_ring_of_basilius", 0);
    s.advance(6.2.s());
    s.hero(carrier)
        .try_use_item("item_ring_of_basilius")
        .expect_any_rejected();
}

/// Intentional DotaOSS clean rule (live Dota 7029 caches Basilius's aura radius on attach):
/// Ring of Basilius aura radius should update live when Gleipnir or Chasm Stone is equipped AFTER
/// Ring of Basilius (`core/src/aoe.rs:29`).
#[test]
fn ring_of_basilius_aura_updates_radius_live_when_aoe_bonus_equipped() {
    let (mut s, [carrier, ally_far, _foe]) = TestServer::arena([
        Seat::rad(Hero::ANTIMAGE).item("item_ring_of_basilius"),
        Seat::rad(Hero::ANTIMAGE).east(1240),
        Seat::dire(Hero::LINA).east(1100),
    ])
    .passive()
    .expect_dota_bug(
        "dota-742a-7029-basilius-aura-on-attach-aoe-cache",
        "Live Dota 7029 caches Ring of Basilius aura radius on attach instead of updating live when Gleipnir is equipped afterward",
    )
    .build();
    s.advance(100.ms());
    // Control: outside bare 1200u radius.
    s.hero(ally_far).set_vitals(None, Some(0));
    s.advance(5.s());
    s.observe(ally_far).mana.assert_in(Interval::data(
        "Control: outside bare 1200u aura (5 * 0.6 = 3.0)",
        2..=4,
    ));

    // Equip Gleipnir (+75 AoE -> 1275u) WITHOUT dropping Ring of Basilius.
    s.hero(carrier).item("item_gungir");
    s.advance(200.ms());
    s.hero(ally_far).set_vitals(None, Some(0));
    s.advance(5.s());
    s.observe(ally_far).mana.assert_in(Interval::data(
        "Basilius updates live to 1275u without re-equip (5 * 1.6 = 8.0)",
        7..=9,
    ));
}
