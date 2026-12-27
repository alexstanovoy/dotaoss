//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Vanguard
//! (`item_vanguard`).

mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, ControlKind, HeroId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

/// Vanguard (`item_vanguard`, 1700g = Vitality Booster 1000 + Ring of Health 700, 0 recipe):
/// +250 max HP, +4.5 HP/s regen, 60% chance to block 50 (melee) / 25 (ranged) physical attack dmg.
/// Tests auto-combine via `AddItemByName`, exact HP & 3-beat HP regen timeline, 2x stacking for
/// stats, Break/Mute persistence, backpack loss + 6s mute, drop, and foreign-owner mute.
#[test]
fn vanguard_auto_combine_hp_regen_timeline_stacking_backpack_and_drop() {
    let (mut s, [lion, ally, axe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST),
        Seat::rad(HeroId::LION).level(1).at(arena_offset(0, 110)),
        Seat::dire(HeroId::AXE).level(1).at(arena_east(500)),
    ])
    .passive()
    .build();

    // L1 Lion: base HP 560, base HP regen = 2.3/s.
    s.observe(lion).max_hp.assert_eq(560);

    // Auto-combine from Vitality Booster + Ring of Health -> Vanguard!
    s.hero(lion)
        .item("item_vitality_booster")
        .item("item_ring_of_health");
    s.advance(100.ms());
    s.observe(lion).item("item_vanguard").has.assert_true();
    s.observe(lion)
        .item("item_vitality_booster")
        .has
        .assert_false();
    s.observe(lion)
        .item("item_ring_of_health")
        .has
        .assert_false();
    s.observe(lion).max_hp.assert_eq(810); // 560 + 250

    // 3-beat HP regen timeline: 2.3 + 4.5 = 6.8 HP/s -> +34 at 5s, +68 at 10s, +102 at 15s.
    s.set_hp(lion, 200);
    s.advance(5.s());
    s.observe(lion).hp.assert_in(Interval::data(
        "1x Vanguard HP: 200 + 5s*6.8 = 234",
        233..=235,
    ));
    s.advance(5.s());
    s.observe(lion).hp.assert_in(Interval::data(
        "1x Vanguard HP: 200 + 10s*6.8 = 268",
        267..=269,
    ));
    s.advance(5.s());
    s.observe(lion).hp.assert_in(Interval::data(
        "1x Vanguard HP: 200 + 15s*6.8 = 302",
        301..=303,
    ));

    // 2x Vanguard stacks HP (+500 -> 1060) and HP regen (+9.0 -> 11.3/s); survives Break & Mute.
    s.hero(lion).item("item_vanguard");
    s.advance(100.ms());
    s.observe(lion).max_hp.assert_eq(1060);
    s.hero(axe).control(lion, ControlKind::Break, 1.s());
    s.hero(axe).control(lion, ControlKind::Mute, 1.s());
    s.advance(100.ms());
    s.observe(lion).max_hp.assert_eq(1060);
    s.advance(1.1.s());

    // Backpack slot 0 -> slot 6: loses +250 HP immediately (810); wait 5.5s -> return -> 6s mute.
    s.hero(lion)
        .move_item(ItemSlot::of::<0>(), ItemSlot::of::<6>());
    s.advance(5.5.s());
    s.observe(lion).max_hp.assert_eq(810);
    s.hero(lion)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
    s.advance(3.s());
    s.observe(lion).max_hp.assert_eq(810);
    s.advance(3.2.s());
    s.observe(lion).max_hp.assert_eq(1060);

    // Give 1 copy to ally Lion (base 560 HP): foreign-owned -> muted -> stays 560.
    s.observe(ally).max_hp.assert_eq(560);
    s.hero(lion).put_item("item_vanguard", ally);
    s.advance(500.ms());
    s.observe(ally).item("item_vanguard").has.assert_true();
    s.observe(ally).max_hp.assert_eq(560);

    // Drop remaining copy adjacent -> back to 560.
    s.hero(lion).drop_item("item_vanguard", arena_offset(40, 0));
    s.advance(400.ms());
    s.observe(lion).item("item_vanguard").has.assert_false();
    s.observe(lion).max_hp.assert_eq(560);
}

/// Vanguard Damage Block:
/// - Ranged carrier blocks 25 physical attack damage at 60% chance (n=20 hits, 3.5-sigma window).
/// - Melee carrier blocks 50 physical attack damage at 60% chance (supersedes innate 16 block).
/// - Does NOT block physical spell damage (Slardar Slithereen Crush L1 = 75 physical).
/// - Manta illusions inherit +250 max HP from Vanguard.
#[test]
fn vanguard_damage_block_ranged_melee_ignores_physical_spells_and_illusion_hp() {
    let (mut s, [attacker, ranged_v, melee_v, slardar]) = TestServer::arena([
        Seat::dire(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_relic")
            .item("item_relic")
            .item("item_moon_shard")
            .item("item_moon_shard"),
        Seat::rad(HeroId::LION)
            .level(1)
            .at(arena_east(260))
            .item("item_vanguard")
            .item("item_heart")
            .item("item_heart")
            .item("item_manta"),
        Seat::rad(HeroId::AXE)
            .level(1)
            .at(arena_offset(0, 260))
            .item("item_vanguard")
            .item("item_heart")
            .item("item_heart"),
        Seat::dire(HeroId::SLARDAR)
            .level(1)
            .at(arena_east(360))
            .skills(&[(Ab::SLITHEREEN_CRUSH, 1)]),
    ])
    .passive()
    .build();

    // 1. Physical spell negative control: Slardar L1 Slithereen Crush = 60 Physical dmg in 7.42a.
    // On ranged_v (Lion 18 + Manta 26 = 44 AGI -> armor 44/6 = 7.3333 -> mult 1 - 0.44/1.44 = 0.6944):
    // 60 * 0.6944 = 41.67 -> 41..42 (if Vanguard blocked 25: 35 * 0.6944 = 24.3!).
    let m_spell = s.checkpoint();
    s.hero(slardar).cast(Ab::SLITHEREEN_CRUSH).until_cast();
    s.advance(200.ms());
    s.observe_damage_since(m_spell, ranged_v)
        .by_ability(Ab::SLITHEREEN_CRUSH)
        .assert_in(Interval::data(
            "Vanguard ignores physical spell Slithereen Crush (60 * 0.6944 = 41.7)",
            41..=42,
        ));
    // Wait for Slithereen Crush 1.0s stun to wear off.
    s.advance(1.2.s());

    // 2. Ranged Vanguard block over 20 attacks from attacker Lion (base 48..54 + 110 = 158..164, avg 161).
    // On ranged_v (armor 7.3333 -> mult 0.6944):
    // Unblocked hit = 158..164 * 0.6944 = 109.7..113.9 (avg 111.8 -> 20 hits = 2236).
    // Blocked hit (25 block) = 133..139 * 0.6944 = 92.4..96.5 (saves 17.36/proc).
    // n=20, p=0.60, sigma=2.19, 3.5*sigma=7.67 -> procs in 4..=20 -> total dmg in 1750..=2175.
    // Attacker AS = 115 + 18 + 280 = 413 -> interval 1.7 / 4.13 = 0.4116s -> 20 hits in ~8.25s.
    let m_r = s.checkpoint();
    s.hero(attacker).attack(ranged_v).until_hit_on(ranged_v);
    s.advance(7.85.s());
    s.hero(attacker).stop();
    s.advance(300.ms());
    s.observe_damage_since(m_r, ranged_v)
        .by_attack()
        .assert_in(Interval::data(
            "Ranged Vanguard blocks 25 at 60% over ~20 hits (unblocked ~2236, blocked ~1888..2170)",
            1750..=2175,
        ));

    // 3. Melee Vanguard block on melee_v (Axe: armor 3.0 -> mult 0.84746; blocks 50 at 60% + innate 16 at 50% on remainder).
    // Unblocked hit = 158..164 * 0.84746 = 133.9..139.0 (avg 136.4 -> 20 hits = 2729).
    // Vanguard 50 block saves 42.4/proc (12 procs = -509), innate 16 on remaining 8 hits saves ~54 -> expected ~2166.
    let m_m = s.checkpoint();
    s.hero(attacker).attack(melee_v).until_hit_on(melee_v);
    s.advance(7.85.s());
    s.hero(attacker).stop();
    s.advance(300.ms());
    s.observe_damage_since(m_m, melee_v)
        .by_attack()
        .assert_in(Interval::data(
            "Melee Vanguard blocks 50 at 60% over ~20 hits (unblocked ~2729, expected ~2166)",
            1800..=2520,
        ));

    // 4. Manta illusion inherits Vanguard +250 HP (Lion 560 + Vanguard 250 + Manta 200 + 2x Heart 1600 = 2610).
    s.hero(ranged_v).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(ranged_v, 0);
    s.observe(ranged_v).max_hp.assert_eq(2610);
    s.observe(ill).max_hp.assert_eq(2610);
}
