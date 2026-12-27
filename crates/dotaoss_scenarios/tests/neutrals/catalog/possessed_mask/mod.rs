//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Possessed Mask
//! (`item_possessed_mask`, Tier 1 neutral artifact).
//!
//! Covers: flat 7 HP heal per landed attack (independent of damage dealt — even when absorbed by
//! Pavise physical barrier!), heals on enemy heroes and lane creeps, Break invariance, and
//! non-VScript Tier 1 Madstone crafting / recraft-away / tower & ward zero-heal checks.

mod legacy_non_vscript;

use dotaoss_proto::{HeroId, ItemId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_offset, item};

#[test]
fn possessed_mask_flat_7_hp_heal_on_heroes_creeps_barrier_and_break_invariance() {
    // L1 Earthshaker (melee, hp_regen 3.2/s) with Possessed Mask (T1) + Alert (+8 AS only, 0 stats):
    // Each landed attack heals EXACTLY 7 flat HP (NOT 7% lifesteal — 56*0.8264 = 46 dmg, 7% would be 3.2 HP,
    // flat 7 HP * 4 hits = 28 HP!).
    let (mut s, [es, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .item("item_hyperstone")
            .neutral(
                1,
                "item_possessed_mask",
                Some(item("item_enhancement_alert")),
            ),
        Seat::dire(HeroId::LINA)
            .east(120)
            .item(ItemId::HEART)
            .item("item_pavise"),
    ])
    .passive()
    .build();

    // 1. 4 exact melee hits on ranged hero (4 hits * 7 = 28 flat HP + ~3.3s regen ~10.5 = ~38.5 HP)!
    s.hero(es).set_vitals(Some(200), None);
    s.advance(100.ms());
    let hp0 = s.observe(es).hp;
    for _ in 0..4 {
        s.hero(es).attack(foe).until_hit();
        s.hero(es).hold();
    }
    s.advance(100.ms());
    (s.observe(es).hp - hp0).assert_in(Interval::data(
        "4 * 7 flat HP (28) + ~3.3s regen (~10.5) = ~38.5",
        34..=44,
    ));

    // 2. Barrier-absorbed attack (Pavise 300 physical barrier on Lina) STILL heals flat 7 HP!
    // Wait 1.0 s first so ES's attack cooldown is ready, then use a fixed 600 ms swing window
    // (ES at 180 AS: attack point 0.259 s, period 0.944 s -> exactly 1 hit!) because barrier
    // absorption deals 0 HP damage and does not fire entity_hurt for until_hit().
    s.advance(1.0.s());
    s.hero(foe).use_item_on("item_pavise", foe).until_cast();
    s.hero(es).set_vitals(Some(200), None);
    s.advance(100.ms());
    let hp_bar0 = s.observe(es).hp;
    s.hero(es).attack(foe);
    s.advance(600.ms());
    s.hero(es).hold();
    s.advance(200.ms());
    // 1 barrier-absorbed hit = 7 flat HP + ~0.8 s regen (~2.6 HP) = ~9.6 HP!
    (s.observe(es).hp - hp_bar0).assert_in(Interval::data(
        "1 barrier-absorbed hit still heals flat 7 HP + ~2.6 regen",
        7..=13,
    ));

    // 3. Break invariance: Broken carrier still heals flat 7 HP on enemy lane creep!
    let creep = s.spawn_demo_melee_creep(foe, Team::Dire, arena_offset(0, 120));
    s.hero(es).set_vitals(Some(200), None).break_passives(4.s());
    s.advance(100.ms());
    let hp_cr0 = s.observe(es).hp;
    for _ in 0..2 {
        s.hero(es).attack(creep).until_hit();
        s.hero(es).hold();
    }
    s.advance(100.ms());
    (s.observe(es).hp - hp_cr0).assert_in(Interval::data(
        "2 Broken hits on creep heal 14 flat HP + ~4.8 regen = ~18.8",
        16..=22,
    ));
}

#[test]
#[ignore = "pv3 RED: Manta illusions do not inherit Possessed Mask flat +7 HP heal: live 4-hit hp_delta=36, Rust 9"]
fn possessed_mask_heals_manta_illusions() {
    // Live Dota 7029: Manta illusions inherit Possessed Mask's flat 7 HP lifesteal per attack
    // (4 hits = +28 HP + ~2s regen).
    let (mut s, [sven, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .items(["item_manta", "item_hyperstone", "item_hyperstone"])
            .neutral(1, "item_possessed_mask", None),
        Seat::dire(HeroId::AXE)
            .east(120)
            .level(10)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .passive()
    .build();

    // Control: real hero heals flat 7 HP per hit (4 * 7 = 28 + ~2.6s regen ~7.5 = ~35.5 HP).
    s.hero(sven).set_vitals(Some(200), None);
    s.advance(100.ms());
    let hp_h0 = s.observe(sven).hp;
    for _ in 0..4 {
        s.hero(sven).attack(foe).until_hit_on(foe);
        s.hero(sven).hold();
    }
    s.advance(100.ms());
    (s.observe(sven).hp - hp_h0).assert_in(Interval::data(
        "Control: real Sven heals 4 * 7 = 28 + regen (~35)",
        31..=41,
    ));

    // Spawn Manta illusions, wound ill0 to 200 HP, and let it land 4 attacks on Axe:
    // 4 * 7 = 28 flat HP + ~2.6s regen (~7.5) = ~35 HP (0 flat heal -> only ~8 HP regen)!
    s.hero(sven).use_item("item_manta").until_completed();
    s.advance(250.ms());
    let ill0 = s.illusion(sven, 0);
    let ill1 = s.illusion(sven, 1);
    s.unit(ill0).hold();
    s.unit(ill1).hold();
    s.unit(ill0).set_vitals(Some(200), None);
    s.advance(100.ms());
    let hp_i0 = s.observe(ill0).hp;
    for _ in 0..4 {
        s.unit(ill0).attack(foe).until_hit_on(foe);
        s.unit(ill0).hold();
    }
    s.advance(100.ms());
    (s.observe(ill0).hp - hp_i0).assert_in(Interval::data(
        "Manta illusion heals 4 * 7 = 28 flat HP + regen (~35)",
        30..=42,
    ));
}
