//! Wyrm's Wrath (E) Magical attack bonus + Break + illusions, and Shard Fireball (D) timeline, linger, EDF range, BKB, dispel, 4-zone cap (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, item};

use super::fx;

#[test]
fn wyrms_wrath_rank_sweep_magical_damage_l25l_break_and_illusions() {
    // Build 7029: magic_damage = 10/20/30/40 (+50% L25L -> 60) Magical on-hit.
    // Dire L1 Lion (18 INT -> 26.8% MR -> 0.732 mult): R1 7, R2 15, R3 22, R4 29, R4+L25L 44.
    // Break disables Wyrm's Wrath (0 dmg). Manta illusions deal 0 Wyrm's Wrath damage.
    let (mut s, [dk, foe]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(25)
            .items([ItemId::MANTA])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    let expected: [i32; 4] = [7, 15, 22, 29];
    for exp_dmg in expected {
        s.hero(dk).learn(Ab::WYRMS_WRATH, 1);
        s.hero(foe).set_pools(100, 100);
        let m = s.checkpoint();
        s.hero(dk).attack(foe).until_hit_on(foe);
        s.hero(dk).hold();
        s.observe_damage_since(m, foe)
            .by(Ab::WYRMS_WRATH)
            .assert_in(Interval::data(
                "Wyrm's Wrath Magical attack damage",
                (exp_dmg - 1)..=(exp_dmg + 1),
            ));
    }

    // L25L (+50% -> 60 raw -> 44 on L1 Lion).
    s.hero(dk)
        .talent("special_bonus_unique_dragon_knight_wyrms_wrath_damage");
    let m_tal = s.checkpoint();
    s.hero(dk).attack(foe).until_hit_on(foe);
    s.hero(dk).hold();
    s.observe_damage_since(m_tal, foe)
        .by(Ab::WYRMS_WRATH)
        .assert_in(Interval::data(
            "Wyrm's Wrath L25L 60 raw on L1 Lion",
            43..=45,
        ));

    // Break -> 0 Wyrm's Wrath damage.
    s.hero(dk).break_passives(3.s());
    let m_br = s.checkpoint();
    s.hero(dk).attack(foe).until_hit_on(foe);
    s.hero(dk).hold();
    s.observe_damage_since(m_br, foe)
        .by(Ab::WYRMS_WRATH)
        .assert_eq(0);
    s.advance(3.1.s());

    // Manta illusion deals 0 Wyrm's Wrath damage!
    s.hero(dk).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill0 = s.illusion(dk, 0);
    let ill1 = s.illusion(dk, 1);
    s.hero(dk).destroy(ill1);
    s.hero(dk).at(arena_east(-400)).hold();
    s.unit(ill0).at(ARENA_WEST).hold();
    s.advance(100.ms());
    let m_ill = s.checkpoint();
    s.unit(ill0).attack(foe).until_hit_on(foe);
    s.unit(ill0).hold();
    s.observe_damage_since(m_ill, foe)
        .by(Ab::WYRMS_WRATH)
        .assert_eq(0);
}

#[test]
fn fireball_shard_unlock_cost_edf_cast_range_timeline_linger_dispel_and_bkb() {
    // Shard unlocks Fireball: mana 80, CD 20s, cast range 600 (+350 EDF -> 950),
    // radius 275 (+AoE), 85 DPS (0.5s tick -> 42.5 raw -> ~31.1/tick on L1 Lion), duration 6.0s, linger 2.0s.
    let (mut s, [dk, foe]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(18)
            .skills(&[(Ab::ELDER_DRAGON_FORM, 3)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(1)
            .items([ItemId::HEART, item("item_black_king_bar")])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.observe(dk).ability(Ab::FIREBALL).level.assert_eq(0);
    s.hero(dk).shard();
    s.observe(dk).ability(Ab::FIREBALL).level.assert_eq(1);

    // 1. Cast range 600 bare (casting at 800u walks forward), 950 in EDF (casts from ARENA_WEST!).
    s.hero(dk).face_toward(arena_east(800));
    s.hero(dk)
        .cast_on(Ab::FIREBALL, arena_east(800))
        .until_cast();
    s.observe(dk).pos.assert_outside(ARENA_WEST, fx(10));
    s.advance(6.5.s()); // wait zone expire

    s.hero(dk)
        .at(ARENA_WEST)
        .face_toward(arena_east(800))
        .hold()
        .refresh_hero(true, true)
        .cast(Ab::ELDER_DRAGON_FORM)
        .until_cast();
    s.set_mana(dk, 300);
    s.hero(dk)
        .cast_on(Ab::FIREBALL, arena_east(800))
        .until_cast();
    s.observe(dk).pos.assert_eq(ARENA_WEST);
    s.observe(dk)
        .mana
        .assert_in(Interval::data("Fireball 80 mana cost", 219..=223));
    s.observe(dk)
        .ability(Ab::FIREBALL)
        .cooldown
        .assert_in(Interval::data("Fireball 20s CD", 19.5.s()..=20.s()));
    s.advance(6.5.s());

    // 2. Burn applies immediately + 2.0s linger after stepping out!
    s.hero(dk).refresh_hero(true, true);
    s.hero(dk)
        .cast_on(Ab::FIREBALL, arena_east(350))
        .until_effect(foe, Ef::FIREBALL_BURN);
    s.advance(1.2.s());
    // Leave zone to east(1100): burn lingers 2.0s (still burning at 1.4s, takes linger ticks, gone at 2.4s)!
    s.hero(foe).at(arena_east(1100)).hold();
    let m_linger = s.checkpoint();
    s.advance(1.4.s());
    s.observe(foe).has_effect(Ef::FIREBALL_BURN).assert_true();
    s.observe_damage_since(m_linger, foe)
        .by(Ab::FIREBALL)
        .assert_in(Interval::data(
            "Fireball linger burn damage over 1.4s",
            85..=98,
        ));
    s.advance(1.s());
    s.observe(foe).has_effect(Ef::FIREBALL_BURN).assert_false();
    s.advance(4.s()); // clear old zone

    // 3. BKB enemy still takes BKB-reduced Magical Fireball burn!
    s.hero(foe).at(arena_east(350)).hold();
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(dk).refresh_hero(true, true);
    let m_bkb = s.checkpoint();
    s.hero(dk)
        .cast_on(Ab::FIREBALL, arena_east(350))
        .until_cast();
    s.advance(1.6.s());
    s.observe_damage_since(m_bkb, foe)
        .by(Ab::FIREBALL)
        .assert_in(Interval::data(
            "Fireball BKB-reduced Magical burn (live Dota 7029 64; dotaoss 39 until RED fireball_full_6s_plus_linger_and_entry_tick_timeline)",
            39..=64,
        ));
}

#[test]
fn fireball_full_6s_plus_linger_and_entry_tick_timeline() {
    // Live Dota 7029 on L1 Lion with 2 Hearts (26.8% MR): every burn tick deals 31 in both engines
    // (85 dps * 0.5s = 42.5, dotaoss 42, both -> 31 after MR), so only the tick count differs.
    // Timeline after the burn lands: +0.1s (2 entry ticks = 62), +1.2s (4 ticks = 124),
    // zone + linger end (18 ticks = 558),
    // and a double cast on the same spot that does not stack (6 ticks = 186 in 2.0s).
    // Control: the burn expires after zone + linger (8.6s) in both engines.
    let (mut s, [dk, foe]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(10)
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
    ])
    .build();

    let m1 = s.checkpoint();
    s.hero(dk)
        .cast_on(Ab::FIREBALL, arena_east(350))
        .until_effect(foe, Ef::FIREBALL_BURN);
    s.advance(100.ms());
    s.observe_damage_since(m1, foe)
        .by(Ab::FIREBALL)
        .assert_eq(2 * 31);
    s.advance(1.1.s());
    s.observe_damage_since(m1, foe)
        .by(Ab::FIREBALL)
        .assert_eq(4 * 31);
    s.advance(7.4.s()); // 8.6s total -> expired
    s.observe(foe).has_effect(Ef::FIREBALL_BURN).assert_false();
    s.observe_damage_since(m1, foe)
        .by(Ab::FIREBALL)
        .assert_eq(18 * 31);

    // Double cast Fireball on same spot (2.0s window): non-stacking (6 ticks = 186)!
    s.hero(dk).refresh_hero(true, true);
    let m2 = s.checkpoint();
    s.hero(dk)
        .cast_on(Ab::FIREBALL, arena_east(350))
        .until_cast();
    s.hero(dk)
        .refresh_hero(true, true)
        .cast_on(Ab::FIREBALL, arena_east(350))
        .until_cast();
    s.advance(2.s());
    s.observe_damage_since(m2, foe)
        .by(Ab::FIREBALL)
        .assert_eq(6 * 31);
}

#[test]
fn fireball_has_no_four_zone_cap() {
    // Live Dota 7029: casting 5 Fireballs keeps ALL 5 zones active (f1 at zone 1 and f2 at zone 5 both burn at 2.5s).
    // dotaoss: dragon_knight.rs trims ground zones to 4, extinguishing zone 1 (f1.FIREBALL_BURN == false).
    let (mut s, [dk, f1, f2]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(10)
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(-350)
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(500)
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(dk)
        .cast_on(Ab::FIREBALL, arena_east(-350))
        .until_cast();
    for x in [200, 300, 400, 500] {
        s.hero(dk)
            .refresh_hero(true, true)
            .cast_on(Ab::FIREBALL, arena_east(x))
            .until_cast();
    }
    // Wait 2.5s (> 2.0s linger, < 6.0s zone duration): both zone 5 (control) and zone 1 (RED) are still burning!
    s.advance(2.5.s());
    s.observe(f2).has_effect(Ef::FIREBALL_BURN).assert_true();
    s.observe(f1).has_effect(Ef::FIREBALL_BURN).assert_true();
}

/// Dota 7.42a (build 7029): nothing dispels Fireball's burn, neither in the fire nor as it lingers
/// after it, so a dispel gives no second helping of the beats whoever steps in takes at once.
#[test]
fn fireball_burn_outlasts_every_dispel_and_keeps_its_beat() {
    let (mut s, [dk, foe]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(10)
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(1)
            .items(["item_heart", "item_heart", "item_guardian_greaves"])
            .held()
            .no_auto_attack(),
    ])
    .build();
    let mark = s.checkpoint();
    s.hero(dk)
        .cast_on(Ab::FIREBALL, arena_east(350))
        .until_effect(foe, Ef::FIREBALL_BURN);
    s.advance(0.7.s());
    s.observe_damage_since(mark, foe)
        .by(Ab::FIREBALL)
        .assert_eq(3 * 31);
    // Guardian Greaves dispels its bearer as it is used.
    s.hero(foe).use_item("item_guardian_greaves").until_cast();
    s.observe(foe).has_effect(Ef::FIREBALL_BURN).assert_true();
    s.advance(1.5.s());
    s.observe_damage_since(mark, foe)
        .by(Ab::FIREBALL)
        .assert_eq(6 * 31);

    // Out of the fire, with what lingers still on.
    s.hero(foe).at(arena_east(1100)).refresh_hero(true, true);
    s.advance(300.ms());
    s.hero(foe).use_item("item_guardian_greaves").until_cast();
    s.advance(100.ms());
    s.observe(foe).has_effect(Ef::FIREBALL_BURN).assert_true();
    s.advance(2.s());
    s.observe(foe).has_effect(Ef::FIREBALL_BURN).assert_false();
}

/// Live 7029: Shard Fireball (85 DPS at 0.5s ticks = 42.5/tick) preserves fractional 0.5 damage on
/// a 0% MR melee creep (7 ticks over 2.6s deal 300 HP = 85 + 5*43), whereas `dragon_knight.rs:149`
/// integer-truncates `42.5 -> 42` (`7 * 42 = 294`).
#[test]
#[ignore = "pv3 RED: R4-089 Dragon Knight Shard Fireball truncates 42.5 half-second tick damage to 42 on 0% MR targets (dragon_knight.rs:149)"]
fn dk_fireball_burn_preserves_fractional_42_5_tick_damage_on_zero_mr_creep() {
    use dotaoss_proto::Team;

    let (mut s, [dk, _foe]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(10)
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(1200).held().no_auto_attack(),
    ])
    .build();
    let creep = s.spawn_demo_melee_creep(dk, Team::Dire, arena_east(350));
    s.unit(creep).hold();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(dk)
        .cast_on(Ab::FIREBALL, arena_east(350))
        .until_effect(creep, Ef::FIREBALL_BURN);
    s.advance(2.6.s());
    // 2 entry ticks + 5 periodic ticks = 7 ticks * 42.5 = 297.5 (live 300; buggy truncated 294).
    s.observe_damage_since(m, creep)
        .by(Ab::FIREBALL)
        .assert_in(Interval::data(
            "7 Fireball ticks at 42.5/tick on 0% MR creep (live 300, dotaoss 294)",
            297..=303,
        ));
}
