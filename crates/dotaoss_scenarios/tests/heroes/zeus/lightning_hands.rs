//! Lightning Hands (F, Shard) toggle, 50% Arc proc, Static Field interaction, silence/break/evasion.

use super::*;
use dotaoss_testkit::Interval;

#[test]
fn lightning_hands_auto_enables_toggles_survives_death_and_costs_zero_mana_cd() {
    // L12 Zeus: INT = 23 + floor(11*3.3 = 36.3) = 59 -> max_mana = 75 + 59*12 = 783.
    let (mut s, [z, _foe]) = duel(
        me().level(12).learn(Ab::ARC_LIGHTNING, 4).shard(),
        target_pudge(1500),
    );
    let creep = s.spawn_demo_melee_creep(z, Team::Dire, arena_east(300));
    s.advance(33.ms());

    // Auto-enabled on Shard; toggling OFF disables proc, toggling ON re-enables.
    // Note: 0-CD toggle has no cast phase/CD/mana change, so advance 100ms instead of until_cast().
    s.observe(z).ability(Ab::LIGHTNING_HANDS).on.assert_true();
    let _ = s.hero(z).cast(Ab::LIGHTNING_HANDS);
    s.advance(100.ms());
    s.observe(z).ability(Ab::LIGHTNING_HANDS).on.assert_false();

    let mark_off = s.checkpoint();
    s.hero(z).attack(creep).until_hit().stop();
    s.observe_damage_since(mark_off, creep)
        .by_ability(Ab::ARC_LIGHTNING)
        .assert_eq(0);

    // Toggle back ON; survives death and respawn.
    let _ = s.hero(z).cast(Ab::LIGHTNING_HANDS);
    s.advance(100.ms());
    s.observe(z).ability(Ab::LIGHTNING_HANDS).on.assert_true();
    s.hero(z).suicide();
    s.wait_death(z);
    s.hero(z).respawn();
    s.hero(z).at(ARENA_WEST);
    s.observe(z).ability(Ab::LIGHTNING_HANDS).on.assert_true();

    // Attack procs 50% of R4 Arc Lightning (90 raw on 0% MR creep), costs 0 mana and 0 Arc CD.
    s.hero(z).refresh();
    s.set_hp(creep, 550);
    let mark_on = s.checkpoint();
    s.hero(z).attack(creep).until_hit().stop();
    s.observe(z).mana.assert_eq(783);
    s.observe(z)
        .ability(Ab::ARC_LIGHTNING)
        .cooldown
        .assert_eq(0.s());
    s.observe_damage_since(mark_on, creep)
        .by_ability(Ab::ARC_LIGHTNING)
        .assert_eq(90);
}

#[test]
fn lightning_hands_unlearned_arc_and_l20_arc_damage_talent_scaling() {
    // With Arc Lightning unlearned (L0), Lightning Hands procs nothing.
    let (mut s, [z, _foe]) = duel(me().level(20).shard(), target_pudge(1500));
    let c1 = s.spawn_demo_melee_creep(z, Team::Dire, arena_east(300));
    let c2 = s.spawn_demo_melee_creep(z, Team::Dire, arena_east(500));
    s.advance(33.ms());

    let mark0 = s.checkpoint();
    s.hero(z).attack(c1).until_hit().stop();
    s.advance(400.ms());
    s.observe_damage_since(mark0, c1)
        .by_ability(Ab::ARC_LIGHTNING)
        .assert_eq(0);

    // Learn R4 Arc (180) + L20R (+60 -> 240): 50% = 120 raw on both c1 and bounce target c2.
    s.hero(z)
        .learn(Ab::ARC_LIGHTNING, 4)
        .talent("special_bonus_unique_zeus_2");
    s.set_hp(c1, 550);
    s.set_hp(c2, 550);
    let mark1 = s.checkpoint();
    s.hero(z).attack(c1).until_hit().stop();
    s.advance(400.ms());
    s.observe_damage_since(mark1, c1)
        .by_ability(Ab::ARC_LIGHTNING)
        .assert_eq(120);
    s.observe_damage_since(mark1, c2)
        .by_ability(Ab::ARC_LIGHTNING)
        .assert_eq(120);
}

/// Live Dota 7.42a (build 7029): a Lightning Hands attack triggers Static Field ONCE on the
/// primary target (`4.0%` of `1950` HP * `0.73` = `56.94` -> `56..=57`). `dotaoss` calls
/// `apply_static_field` once in `on_attack_landed_lightning_hands` and a second time inside
/// `launch_arc_chain` (`systems/zeus.rs:437, 470`), dealing double Static Field (`~111`).
#[test]
fn lightning_hands_triggers_single_static_field_not_double() {
    let (mut s, [z, foe]) = duel(
        me().level(11).learn(Ab::ARC_LIGHTNING, 4).shard(),
        target_pudge(300).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
    );
    let mark = s.checkpoint();
    s.hero(z).attack(foe).until_hit().stop();
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::ARC_LIGHTNING)
        .assert_in(Interval::data("90 * 0.73 = 65.7", 65..=66));
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::STATIC_FIELD)
        .assert_in(Interval::data(
            "single Static Field: 4% of 1950 * 0.73 = 56.94",
            56..=57,
        ));
}

/// Live Dota 7.42a (build 7029): a Lightning Hands Arc that bounces onto a second hero deals its
/// 50% Arc damage (`90 * 0.73 = 65.7`) AND a halved Static Field there
/// (`50% * 4.0% * 1950 * 0.73 = 28.47`, Dota reports `29`); a cast Arc Lightning's bounce deals the
/// full `56.94` (`arc_lightning_bounce_applies_full_static_field_to_secondary_hero`). `dotaoss`
/// applies a full Static Field on every Arc leap (`systems/spell_tick.rs:90`): `57`.
#[test]
fn lightning_hands_arc_bounce_applies_half_static_field() {
    let (mut s, [z, foe, second]) = arena_passive([
        me().level(11).learn(Ab::ARC_LIGHTNING, 4).shard(),
        target_pudge(300).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
        Seat::dire(Hero::PUDGE).east(450).passive().items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
    ]);
    let mark = s.checkpoint();
    s.hero(z).attack(foe).until_hit().stop();
    s.advance(500.ms());
    s.observe_damage_since(mark, second)
        .by_ability(Ab::ARC_LIGHTNING)
        .assert_in(Interval::data("90 * 0.73 = 65.7", 65..=66));
    s.observe_damage_since(mark, second)
        .by_ability(Ab::STATIC_FIELD)
        .assert_in(Interval::data(
            "50% * 4.0% * 1950 * 0.73 = 28.47 (Dota 7029: 29)",
            28..=29,
        ));
}

#[test]
fn lightning_hands_ignores_silence_and_works_while_broken() {
    // DOTA_ABILITY_BEHAVIOR_IGNORE_SILENCE: can toggle AND proc while silenced.
    // Break disables Static Field, NOT Lightning Hands' 50% Arc Lightning proc.
    let (mut s, [z, foe]) = duel(
        me().level(15).learn(Ab::ARC_LIGHTNING, 4).shard(),
        target_pudge(300).items(["item_vitality_booster", "item_vitality_booster"]),
    );
    s.hero(z).control(z, ControlKind::Silence, 4.s());
    s.observe(z).silenced.assert_true();
    let _ = s.hero(z).cast(Ab::LIGHTNING_HANDS);
    s.advance(100.ms());
    s.observe(z).ability(Ab::LIGHTNING_HANDS).on.assert_false();
    let _ = s.hero(z).cast(Ab::LIGHTNING_HANDS);
    s.advance(100.ms());
    s.observe(z).ability(Ab::LIGHTNING_HANDS).on.assert_true();

    // Attack while silenced + broken: Arc Lightning procs (90 * 0.73 = 65.7), Static Field = 0.
    s.break_passives(z, 4.s());
    s.observe(z).broken.assert_true();
    let mark = s.checkpoint();
    s.hero(z).attack(foe).until_hit().stop();
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::ARC_LIGHTNING)
        .assert_in(Interval::data("90 * 0.73 = 65.7", 65..=66));
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::STATIC_FIELD)
        .assert_eq(0);
}

#[test]
fn lightning_hands_does_not_trigger_linkens_or_lotus() {
    // Linken's (+16 INT -> +2% MR -> 29% MR -> 90 * 0.71 = 63.9 -> 63..=64).
    let (mut s, [z, foe]) = duel(
        me().level(12).learn(Ab::ARC_LIGHTNING, 4).shard(),
        target_pudge(300).items([Item::LINKENS_SPHERE, Item::LOTUS_ORB]),
    );
    s.hero(foe).use_item_on(Item::LOTUS_ORB, foe).until_cast();
    let mark = s.checkpoint();
    s.hero(z).attack(foe).until_hit().stop();
    s.observe(foe)
        .item(Item::LINKENS_SPHERE)
        .cooldown
        .assert_eq(0.s());
    s.observe_damage_since(mark, z)
        .by_ability(Ab::ARC_LIGHTNING)
        .assert_eq(0);
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::ARC_LIGHTNING)
        .assert_in(Interval::data("90 * 0.71 = 63.9", 63..=64));
}

/// Live Dota 7.42a (build 7029): Lightning Hands triggers its 50% Arc Lightning proc even when
/// Zeus's right-click misses against Windranger's 100% Windrun evasion (`by_attack == 0`,
/// `by_ability(ARC_LIGHTNING) == 64`). `dotaoss` only fires Lightning Hands inside
/// `on_attack_landed` (`systems/strike.rs:1856`), dealing `0` Arc Lightning on a missed attack.
#[test]
fn lightning_hands_procs_arc_lightning_even_when_attack_misses_evasion() {
    let (mut s, [z, wr]) = duel(
        me().level(12).learn(Ab::ARC_LIGHTNING, 4).shard(),
        dire(Hero::WINDRUNNER, 300)
            .level(7)
            .learn(Ab::WINDRUN, 4)
            .passive(),
    );
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    let mark = s.checkpoint();
    let _ = s.hero(z).attack(wr);
    s.advance(1.2.s());
    s.hero(z).stop();
    // Physical attack missed (0 attack damage), yet 50% Arc Lightning still procced!
    s.observe_damage_since(mark, wr).by_attack().assert_eq(0);
    s.observe_damage_since(mark, wr)
        .by_ability(Ab::ARC_LIGHTNING)
        .assert_in(Interval::data(
            "Windranger L7 ~29% MR: 90 * 0.71 = 64",
            63..=65,
        ));
}

#[test]
fn lightning_hands_does_not_proc_on_manta_illusions() {
    // Live Dota 7.42a build 7029: Zeus Manta illusions carry the Lightning Hands modifier but
    // their attacks do NOT proc Arc Lightning (0 Arc Lightning damage on primary and bounce target).
    let (mut s, [z, foe1, foe2]) = arena_passive([
        me().level(15)
            .learn(Ab::ARC_LIGHTNING, 4)
            .shard()
            .item("item_manta"),
        target_pudge(350).item("item_heart"),
        target_pudge(580).item("item_heart"),
    ]);
    // Control: Zeus himself procs 50% Arc Lightning onto foe1 and bounces to foe2.
    let m_ctrl = s.checkpoint();
    s.hero(z).attack(foe1).until_hit_on(foe1);
    s.hero(z).hold();
    s.advance(400.ms());
    s.observe_damage_since(m_ctrl, foe2)
        .by_ability(Ab::ARC_LIGHTNING)
        .assert_in(Interval::data("90 * 0.73 = 65.7", 65..=66));

    // Spawn Manta illusions and let illusion 0 attack foe1 for 1.2s while Zeus stands idle.
    s.hero(z).use_item("item_manta").until_cast();
    s.advance(250.ms());
    let ill0 = s.illusion(z, 0);
    let ill1 = s.illusion(z, 1);
    s.unit(ill1).stop();
    s.unit(ill0).at(arena_east(180)).hold();
    s.advance(100.ms());

    let m_ill = s.checkpoint();
    s.unit(ill0).attack(foe1);
    s.advance(1.2.s());
    s.unit(ill0).stop();
    // Control: illusion landed physical attacks on foe1.
    s.observe_damage_since(m_ill, foe1)
        .by_attack()
        .assert_in(Interval::data(
            "Manta ranged illusion physical hits",
            12..=80,
        ));
    // Zero Arc Lightning proc on either foe1 or bounce target foe2.
    s.observe_damage_since(m_ill, foe1)
        .by_ability(Ab::ARC_LIGHTNING)
        .assert_eq(0);
    s.observe_damage_since(m_ill, foe2)
        .by_ability(Ab::ARC_LIGHTNING)
        .assert_eq(0);
}
