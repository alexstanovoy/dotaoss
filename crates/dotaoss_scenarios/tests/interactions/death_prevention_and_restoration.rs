//! Cross-entity death-prevention vs execute priority and heal/barrier/shield ordering.

use dotaoss_proto::AbilityId as Ab;
use dotaoss_proto::AbilityId;
use dotaoss_proto::EffectId as Ef;
use dotaoss_proto::EffectId;
use dotaoss_proto::HeroId;
use dotaoss_scenarios::helpers::ab_key as ab;
use dotaoss_scenarios::helpers::arena_all;
use dotaoss_scenarios::helpers::hero_key as hero;
use dotaoss_testkit::ARENA_EAST;
use dotaoss_testkit::ARENA_WEST;
use dotaoss_testkit::DurationExt;
use dotaoss_testkit::Seat;
use dotaoss_testkit::TestServer;
use dotaoss_testkit::arena_east as east;
use dotaoss_testkit::arena_east;
use dotaoss_testkit::item;

/// [Track 1 / Hunter #6] Shallow Grave + Ice Blast shatter spams Bone Chill stacks at 30 Hz.
///
/// - Dota `7.42a`: graved hero below shatter threshold only receives normal Bone Chill stacks.
/// - `DotaOSS`: emits a 100,000-damage shatter hit every tick while graved, triggering Bone Chill
///   30x/sec and draining ~22 Strength.
/// - Root cause: `crates/dotaoss_server/src/game/systems/ancient_apparition.rs:881-891,907-969`.
#[test]
fn dotaoss_bug_shallow_grave_ice_blast_shatter_bone_chill_stack_spam() {
    let (mut s, [dazzle, sven, aa]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_dazzle"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("dazzle_shallow_grave"), 4)
            .disarmed(),
        Seat::rad(hero("npc_dota_hero_sven"))
            .east(200)
            .level(10)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_ancient_apparition"))
            .east(800)
            .level(18)
            .learn(ab("ancient_apparition_ice_blast"), 3)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    // Level ten: 38 average + floor(24 + 9 × 3.5) STR + floor(55 × 25%) Wrath.
    let initial = 38 + 55 + 13;
    s.observe(sven).attack_damage.assert_eq(initial);

    s.hero(sven).set_pools(10, 100);
    s.hero(dazzle).cast_on(ab("dazzle_shallow_grave"), sven);
    s.advance(0.5.s());
    s.hero(aa)
        .cast_on(ab("ancient_apparition_ice_blast"), arena_east(200));
    s.advance(0.45.s());
    s.hero(aa).cast(ab("ancient_apparition_ice_blast_release"));
    s.advance(1.2.s());

    s.observe(sven).alive.assert_true();
    s.observe(sven).hp.assert_eq(1);
    s.observe(sven).attack_damage.assert_eq(initial - 1);
}

/// Bane's Brain Sap heals after Abaddon's Aphotic Shield breaks and bursts.
///
/// - Dota `7.42a`: When full-HP Bane casts Brain Sap on an Aphotic-Shielded Abaddon, the shield
///   breaks and immediately explodes on Bane (~149 dmg), after which Brain Sap heals Bane for
///   the post-barrier health lost (Bane ends at ~1431/1500 HP).
/// - `DotaOSS`: `on_damage_bane` runs before the queued Aphotic Shield explosion resolves, wasting
///   Brain Sap's heal as overheal at 1500/1500 HP before the burst drops Bane to ~1354/1500.
/// - Root cause: `crates/dotaoss_server/src/game/world.rs:2486` and
///   `crates/dotaoss_server/src/game/systems/bane.rs:743-759`.
/// - Bug class: Damage/heal event resolution ordering.
#[test]
fn dotaoss_bug_bane_brain_sap_heals_before_aphotic_shield_burst() {
    let (mut s, [abaddon, bane]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_abaddon"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("abaddon_aphotic_shield"), 4)
            .item("item_kaya")
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_bane"))
            .east(450)
            .level(18)
            .learn(ab("bane_brain_sap"), 4)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(abaddon)
        .cast_on(ab("abaddon_aphotic_shield"), abaddon);
    s.advance(0.4.s());
    s.hero(abaddon).hold();
    s.hero(bane).cast_on(ab("bane_brain_sap"), abaddon);
    s.advance(0.8.s());

    s.observe(bane).hp.assert_ge(1400);
}

/// Io's Equilibrium innate must amplify Io's own self-heals, not only heals on allies.
///
/// - Dota `7.42a`: At 400/1600 HP, Io using Mekansm receives Equilibrium's outgoing heal amp on
///   self as well as incoming restoration amp (Io heals to ~692/1600 HP).
/// - `DotaOSS`: `stats.rs:1795` routes Equilibrium into `outgoing_ally_heal_amp_bp`, which
///   `restoration.rs:115` skips when `source == Some(target)` (Io only heals to ~674/1600 HP).
/// - Root cause: `crates/dotaoss_server/src/game/systems/stats.rs:1795` and
///   `crates/dotaoss_server/src/game/systems/restoration.rs:114-118`.
/// - Bug class: Healing / restoration amplification scope.
#[test]
fn dotaoss_bug_io_equilibrium_does_not_amplify_self_heals() {
    let (mut s, [io, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_wisp"))
            .at(ARENA_WEST)
            .level(18)
            .item("item_mekansm")
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(900)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.hero(io).set_vitals(Some(400), None);
    s.advance(0.2.s());
    s.hero(io).use_item(item("item_mekansm"));
    s.advance(0.4.s());

    s.observe(io).hp.assert_ge(684);
}

/// Oracle's False Promise settlement heal must be amplified by Oracle's Holy Locket.
///
/// - Dota `7.42a`: When Oracle (holding Holy Locket) settles False Promise with positive net
///   healing (e.g. Omniknight Purification during False Promise), Oracle's +10% outgoing heal
///   amp amplifies the settled heal (Sven ends at ~1310/1860 HP).
/// - `DotaOSS`: `heal_false_promise` calls `restoration::settle_promise_healing` directly without
///   applying `outgoing_heal(caster, target, ...)`, dropping +72 HP (Sven ends at ~1238/1860 HP).
/// - Root cause: `crates/dotaoss_server/src/game/systems/oracle.rs:677-688`.
/// - Bug class: Healing / outgoing heal amplification pipeline.
#[test]
fn dotaoss_bug_oracle_false_promise_settlement_ignores_holy_locket() {
    let (mut s, [oracle, omni, sven, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_oracle"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("oracle_false_promise"), 1)
            .item("item_holy_locket")
            .disarmed(),
        Seat::rad(hero("npc_dota_hero_omniknight"))
            .east(150)
            .level(18)
            .learn(ab("omniknight_purification"), 4)
            .disarmed(),
        Seat::rad(hero("npc_dota_hero_sven"))
            .east(250)
            .level(18)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(900)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.hero(sven).set_vitals(Some(500), None);
    s.advance(0.2.s());
    s.hero(oracle).cast_on(ab("oracle_false_promise"), sven);
    s.advance(0.5.s());
    s.hero(omni).cast_on(ab("omniknight_purification"), sven);
    s.advance(7.5.s());

    s.observe(sven).hp.assert_ge(1280);
}

#[test]
fn abaddon_aphotic_shield_shard_does_not_return_blade_mail_reflection() {
    let (mut s, [abaddon, lina]) = arena_all([
        Seat::rad(HeroId::ABADDON)
            .at(east(150))
            .learn(AbilityId::APHOTIC_SHIELD, 1)
            .shard(),
        Seat::dire(HeroId::LINA)
            .at(ARENA_EAST)
            .item("item_blade_mail"),
    ]);
    s.hero(abaddon)
        .cast_on(AbilityId::APHOTIC_SHIELD, abaddon)
        .until_effect(abaddon, EffectId::APHOTIC_SHIELD);
    let ev = s.measure(lina, |s| {
        s.hero(abaddon).attack(lina).until_hit_within(2.s());
        s.hero(abaddon).stop();
        s.advance(150.ms());
    });
    ev.damaged(lina)
        .by_ability(AbilityId::APHOTIC_SHIELD)
        .assert_none();
    s.expect_effect(abaddon, EffectId::APHOTIC_SHIELD);
}

#[test]
fn skills_culling_blade_executes_through_borrowed_time() {
    let (mut s, [axe, abaddon]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(6)
            .learn(Ab::CULLING_BLADE, 1)
            .passive(),
        Seat::dire(HeroId::ABADDON)
            .level(6)
            .learn(Ab::BORROWED_TIME, 1)
            .east(100)
            .passive(),
    ])
    .build();
    s.hero(abaddon).cast(Ab::BORROWED_TIME).until_cast();
    s.set_hp(abaddon, 100);
    s.hero(axe).cast_on(Ab::CULLING_BLADE, abaddon).until_cast();
    s.advance(166.ms());
    s.observe(abaddon).alive.assert_false();
    s.observe(axe)
        .ability(Ab::CULLING_BLADE)
        .cooldown
        .assert_eq(0.ms());
}

#[test]
fn skills_extra_culling_blade_executes_through_battle_trance() {
    let (mut s, [axe, troll]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(6)
            .learn(Ab::CULLING_BLADE, 1)
            .passive(),
        Seat::dire(HeroId::TROLL_WARLORD)
            .level(6)
            .learn(Ab::BATTLE_TRANCE, 1)
            .east(100)
            .passive(),
    ])
    .build();
    s.hero(troll).cast(Ab::BATTLE_TRANCE).until_cast();
    s.set_hp(troll, 100);
    s.hero(axe).cast_on(Ab::CULLING_BLADE, troll).until_cast();
    s.advance(166.ms());
    s.observe(troll).alive.assert_false();
}

#[test]
fn skills_edges_culling_blade_executes_through_false_promise() {
    let (mut s, [axe, oracle, sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(6)
            .learn(Ab::CULLING_BLADE, 1)
            .passive(),
        Seat::dire(HeroId::ORACLE)
            .level(6)
            .learn(Ab::FALSE_PROMISE, 1)
            .east(500)
            .passive(),
        Seat::dire(HeroId::SVEN).east(100).passive(),
    ])
    .build();
    s.set_hp(sven, 100);
    s.hero(oracle).cast_on(Ab::FALSE_PROMISE, sven).until_cast();
    s.observe(sven)
        .has_effect(Ef::ORACLE_FALSE_PROMISE)
        .assert_true();
    s.hero(axe).cast_on(Ab::CULLING_BLADE, sven).until_cast();
    s.observe(sven).alive.assert_false();
    s.observe(axe)
        .ability(Ab::CULLING_BLADE)
        .cooldown
        .assert_eq(0.ms());
}
