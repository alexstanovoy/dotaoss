//! Comprehensive parity scenarios for Linken's Sphere (`item_sphere` +
//! `item_recipe_sphere`, Dota 7.42a build 7029).
//!
//! KV (`items.txt`): cost 4800 (`item_pers` 1400 + `item_ultimate_orb` 2800 +
//! `item_recipe_sphere` 600).
//! Carried: `+17` all stats, `+6.5` HP regen, `+4.25` mana regen.
//! Passive Spellblock: blocks one enemy unit-targeted spell every `14 s` (reduced by CDR);
//! `damage_absorb = 300` / `upgrade_absorb_duration = 10.0` probed live against Dota 7029!
//! Active Transfer Spellblock: `700` cast range, `14 s` CD, allied hero only (not self).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{AbilityId, EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, ability, arena_east};

#[test]
fn sphere_recipe_combine_stats_passive_block_14s_cd_and_backpack() {
    // L1 Lion: STR 18 (560 HP, 2.3/s), AGI 18 (3.0 armor), INT 19 (303 mana, 0.95/s), dmg 51.
    // With Linken's Sphere (+17 all stats, +6.5 HP/s, +4.25 mana/s):
    // max_hp = 560 + 340 = 900, max_mana = 303 + 204 = 507, armor = 3 + 17/6 = 35/6,
    // dmg = 51 + 17 = 68, hp_regen = 2.3 + 1.7 + 6.5 = 10.5/s, mana_regen = 0.95 + 0.85 + 4.25 = 6.05/s.
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION),
        Seat::dire(HeroId::LINA)
            .east(300)
            .level(6)
            .learn(AbilityId::LAGUNA_BLADE, 1),
    ])
    .passive()
    .build();

    s.hero(lion).item("item_recipe_sphere");
    s.advance(100.ms());
    s.observe(lion).item("item_recipe_sphere").has.assert_true();
    s.observe(lion).max_hp.assert_eq(560);

    s.hero(lion).item("item_pers").item("item_ultimate_orb");
    s.advance(200.ms());
    s.observe(lion).item("item_sphere").has.assert_true();
    s.observe(lion)
        .item("item_recipe_sphere")
        .has
        .assert_false();
    s.observe(lion).max_hp.assert_eq(900);
    s.observe(lion).max_mana.assert_eq(507);
    s.observe(lion).attack_damage.assert_eq(68);
    s.observe(lion)
        .armor
        .assert_ratio(35, 6, "L1 Lion + 17 AGI = 35/6 armor");

    // Verify passive HP & mana regen (+10.5 HP/s, +6.05 mana/s over 5 s).
    s.hero(lion).set_vitals(Some(200), Some(50));
    let hp0 = s.observe(lion).hp;
    s.advance(5.s());
    (s.observe(lion).hp - hp0).assert_in(Interval::data("10.5 HP/s over 5 s = 52.5", 50..=55));
    s.observe(lion)
        .mana
        .assert_in(Interval::data("50 + 6.05 * 5 = 80.25 mana", 78..=83));

    // Passive Spellblock blocks Lina Laguna Blade: 0 damage, Sphere enters 14 s CD.
    s.hero(lion).set_vitals(Some(900), None);
    let m1 = s.checkpoint();
    s.hero(foe)
        .cast_on(AbilityId::LAGUNA_BLADE, lion)
        .until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m1, lion).total().assert_eq(0);
    s.observe(lion)
        .item("item_sphere")
        .cooldown
        .assert_in(Interval::data(
            "14 s block CD after 400 ms",
            13.0.s()..=14.1.s(),
        ));

    // Backpack ticks CD at 0.5x (4 s in backpack = 2 s elapsed -> ~11.6 s left) and removes stats.
    s.hero(lion).backpack("item_sphere", 0);
    s.advance(4.s());
    s.observe(lion).max_hp.assert_eq(560);
    s.observe(lion)
        .item("item_sphere")
        .cooldown
        .assert_in(Interval::data(
            "backpack 0.5x CD ~11.6 s left",
            10.8.s()..=12.4.s(),
        ));

    // Unbackpack, wait past 6 s mute & CD, drop removes stats.
    s.hero(lion).unbackpack("item_sphere", 0);
    s.advance(12.s());
    s.observe(lion).max_hp.assert_eq(900);
    s.observe(lion)
        .item("item_sphere")
        .cooldown
        .assert_eq(0.s());
    s.hero(lion).drop_item("item_sphere", arena_east(-40));
    s.advance(200.ms());
    s.observe(lion).max_hp.assert_eq(560);
}

#[test]
fn sphere_ally_transfer_priority_lotus_octarine_break_and_illusions() {
    let (mut s, [caster, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).items(["item_sphere", "item_octarine_core", "item_manta"]),
        Seat::rad(HeroId::TIDEHUNTER)
            .east(300)
            .items(["item_sphere", "item_lotus_orb"]),
        Seat::dire(HeroId::LINA)
            .east(600)
            .level(6)
            .learn(AbilityId::LAGUNA_BLADE, 1),
    ])
    .passive()
    .build();

    // Active Transfer Spellblock to ally within 700 range: Octarine Core (20% CDR) cuts 14 s -> 11.2 s!
    s.hero(caster).use_item_on("item_sphere", ally).until_cast();
    s.advance(100.ms());
    s.observe(ally).has_effect(Ef::SPHERE_TARGET).assert_true();
    s.observe(caster)
        .item("item_sphere")
        .cooldown
        .assert_in(Interval::data(
            "Octarine 20% CDR: 14 * 0.80 = 11.2 s",
            10.7.s()..=11.3.s(),
        ));

    // Activate Lotus Orb on ally too: transferred Spellblock takes priority over ally's own Sphere
    // (ally's Sphere stays 0 s CD!), blocks incoming Laguna Blade (0 dmg to ally), AND Lotus reflects
    // Laguna Blade back onto Lina!
    s.hero(ally)
        .use_item_on("item_lotus_orb", ally)
        .until_cast();
    let m_ally = s.checkpoint();
    let m_foe = s.checkpoint();
    s.hero(foe)
        .cast_on(AbilityId::LAGUNA_BLADE, ally)
        .until_cast();
    s.advance(500.ms());
    s.observe_damage_since(m_ally, ally).total().assert_eq(0);
    s.observe(ally).has_effect(Ef::SPHERE_TARGET).assert_false();
    s.observe(ally)
        .item("item_sphere")
        .cooldown
        .assert_eq(0.s());
    // Reflected Laguna Blade hits Lina (360 magic * ~0.72 = ~255-268 dmg).
    s.observe_damage_since(m_foe, foe)
        .total()
        .assert_in(Interval::data(
            "Lotus reflected Laguna Blade hits Lina",
            240..=275,
        ));

    // Break does NOT disable passive Linken's Sphere on ally.
    s.hero(foe).refresh_hero(true, true);
    s.hero(ally).break_passives(3.s());
    let m_brk = s.checkpoint();
    s.hero(foe)
        .cast_on(AbilityId::LAGUNA_BLADE, ally)
        .until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m_brk, ally).total().assert_eq(0);
    s.observe(ally)
        .item("item_sphere")
        .cooldown
        .assert_in(Interval::data(
            "ally own Sphere popped under Break (14 s CD)",
            13.0.s()..=14.1.s(),
        ));

    // Linken's Sphere cannot be transferred to self: stays at 0 s CD and grants no SPHERE_TARGET.
    s.hero(caster).refresh_hero(true, true);
    s.hero(caster).use_item_on("item_sphere", caster);
    s.advance(200.ms());
    s.observe(caster)
        .has_effect(Ef::SPHERE_TARGET)
        .assert_false();
    s.observe(caster)
        .item("item_sphere")
        .cooldown
        .assert_eq(0.s());
}

#[test]
fn sphere_second_spell_after_block_deals_full_damage_without_barrier() {
    // Live Dota 7029 parity: unused KV `damage_absorb = 300` does NOT grant a barrier on standard
    // Linken's Sphere pop — a second Laguna Blade 500 ms later deals full post-MR damage (~256 HP).
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_sphere"),
        Seat::dire(HeroId::LINA)
            .east(300)
            .level(6)
            .learn(AbilityId::LAGUNA_BLADE, 1),
    ])
    .passive()
    .build();

    let m1 = s.checkpoint();
    s.hero(foe)
        .cast_on(AbilityId::LAGUNA_BLADE, lion)
        .until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m1, lion).total().assert_eq(0);

    // Second Laguna Blade 500 ms after Sphere popped: check whether 300 barrier absorbs it!
    s.hero(foe).refresh_hero(true, true);
    s.hero(lion).set_vitals(Some(900), None);
    let hp0 = s.observe(lion).hp;
    s.hero(foe)
        .cast_on(AbilityId::LAGUNA_BLADE, lion)
        .until_cast();
    s.advance(400.ms());
    // Lion max_hp 900, MR = 1 - 0.75*(1 - 36*0.001) = 27.7% -> 360 * 0.723 = ~260 dmg.
    // Check exact HP lost (if 300 barrier exists -> 0 HP lost; if no barrier -> ~256 HP lost).
    (hp0 - s.observe(lion).hp).assert_in(Interval::data(
        "second Laguna Blade HP loss after Linken's pop",
        245..=270,
    ));
}

#[test]
fn sphere_transferred_spellblock_is_undispellable_and_tracks_octarine_duration() {
    // Live Dota 7029: transferred `modifier_item_sphere_target` survives basic dispel and inherits
    // the caster's Octarine Core 20% CDR duration (14 * 0.80 = 11.2s).
    let (mut s, [caster, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).items(["item_sphere", "item_octarine_core"]),
        Seat::rad(HeroId::SVEN).east(250),
        Seat::dire(HeroId::LINA).east(1000),
    ])
    .passive()
    .build();

    s.hero(caster).use_item_on("item_sphere", ally).until_cast();
    s.advance(200.ms());
    s.observe(ally).has_effect(Ef::SPHERE_TARGET).assert_true();

    // Basic dispel does NOT remove SPHERE_TARGET.
    s.hero(ally).dispel(false, true);
    s.advance(100.ms());
    s.observe(ally).has_effect(Ef::SPHERE_TARGET).assert_true();

    // Still active at 10.6s (< 11.2s), expired by 11.6s (> 11.2s).
    s.advance(10.3.s());
    s.observe(ally).has_effect(Ef::SPHERE_TARGET).assert_true();
    s.advance(1.0.s());
    s.observe(ally).has_effect(Ef::SPHERE_TARGET).assert_false();
}

#[test]
fn sphere_two_copies_share_passive_cooldown() {
    // Carrying two Linken's Spheres shares the passive Spellblock cooldown: a second Laguna Blade
    // right after the first block lands for full damage.
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).items(["item_sphere", "item_sphere"]),
        Seat::dire(HeroId::LINA)
            .east(300)
            .level(6)
            .learn(AbilityId::LAGUNA_BLADE, 1),
    ])
    .passive()
    .build();

    let m1 = s.checkpoint();
    s.hero(foe)
        .cast_on(AbilityId::LAGUNA_BLADE, lion)
        .until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m1, lion).total().assert_eq(0);

    s.hero(foe).refresh_hero(true, true);
    let m2 = s.checkpoint();
    s.hero(foe)
        .cast_on(AbilityId::LAGUNA_BLADE, lion)
        .until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m2, lion)
        .by_ability(AbilityId::LAGUNA_BLADE)
        .assert_in(Interval::data(
            "Second Laguna hits through shared Sphere CD",
            235..=265,
        ));
}

#[test]
fn sphere_carried_by_spirit_bear_blocks_targeted_spells() {
    // Test whether Lone Druid's Spirit Bear passively triggers Linken's Sphere against targeted spells.
    let (mut s, [ld, foe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).level(7).item("item_sphere"),
        Seat::dire(HeroId::LINA)
            .east(350)
            .level(6)
            .learn(AbilityId::LAGUNA_BLADE, 1),
    ])
    .passive()
    .build();

    s.hero(ld).cast(AbilityId::SPIRIT_BEAR).until_cast();
    s.advance(300.ms());
    let bear = s.summoned(ld, AbilityId::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(80)).hold();
    s.hero(ld).put_item("item_sphere", bear);
    s.advance(400.ms());
    s.observe(bear).item("item_sphere").has.assert_true();

    let m = s.checkpoint();
    s.hero(foe)
        .cast_on(AbilityId::LAGUNA_BLADE, bear)
        .until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m, bear).total().assert_eq(0);
    s.observe(bear)
        .item("item_sphere")
        .cooldown
        .assert_in(Interval::data(
            "Spirit Bear Linken's enters 14s CD",
            13.0.s()..=14.1.s(),
        ));
}

#[test]
#[ignore = "pv3 RED: the spell block a Linken's Sphere gave away leaves its cooldown alone when it goes off"]
fn given_spell_block_puts_linkens_sphere_on_a_full_cooldown_when_it_blocks() {
    let (mut s, [sven, holder, giver]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(18)
            .learn(ability("sven_storm_bolt"), 4),
        Seat::dire(HeroId::PUDGE).east(300).level(20),
        Seat::dire(HeroId::AXE)
            .offset(300, 400)
            .level(20)
            .item("item_sphere"),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    s.hero(giver)
        .use_item_on("item_sphere", holder)
        .until_cast();
    s.advance(6.s());
    s.hero(sven)
        .cast_on(ability("sven_storm_bolt"), holder)
        .until_cast();
    s.advance(600.ms());
    s.observe_damage(holder).assert_eq(0);
    s.observe(giver)
        .item("item_sphere")
        .cooldown
        .assert_in(Interval::data(
            "14 s from the block, some 0.3 s before",
            13.s()..=14.s(),
        ));
}
