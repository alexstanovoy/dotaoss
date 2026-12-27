//! Comprehensive parity scenarios for Crimson Guard (`item_crimson_guard` +
//! `item_recipe_crimson_guard`, Dota 7.42a build 7029).
//!
//! KV (`items.txt`): cost 3725 (`item_vanguard` 1700 + `item_buckler` 425 +
//! `item_helm_of_iron_will` 975 + `item_recipe_crimson_guard` 625).
//! Carried: `+250` HP, `+9` HP regen, `+5` self armor, passive block `75` melee / `50` ranged
//! at `60%` chance.
//! Allied hero aura (`1200` radius, `affected_by_aoe_increase = 1`): `+2` armor (stacks with AC,
//! skips lane creeps).
//! Active Guard (`IMMEDIATE | NO_TARGET`, `SPELL_DISPELLABLE_YES`, `75` mana, `40 s` CD, `7 s`
//! duration, `1200` radius, `affected_by_aoe_increase = 1`): `100%` block of `70 + 2.0%` caster
//! max HP (tracks live max HP, `-25` vs ranged heroes, skips creeps, `add_nostack_debuff = 1`).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, EffectId as Ef, Fixed, HeroId, Target, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::fx;

#[test]
fn crimson_guard_recipe_combine_passive_stats_aura_stacks_with_ac_and_backpack() {
    // L1 Lion: max_hp 560, armor 3.0, hp_regen 2.3/s.
    // With Crimson Guard: max_hp 810 (+250), armor 3 + 5 (self) + 2 (aura) = 10.0,
    // hp_regen 2.3 + 9.0 = 11.3/s -> +113 HP over 10 s.
    // Ally L1 Tidehunter (armor 2.5) gets +2 aura -> 4.5, and +5 AC aura stacks -> 9.5!
    let (mut s, [lion, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION),
        Seat::rad(HeroId::TIDEHUNTER).east(300),
        Seat::dire(HeroId::SVEN).east(600),
    ])
    .passive()
    .build();

    s.hero(lion).item("item_recipe_crimson_guard");
    s.advance(100.ms());
    s.observe(lion)
        .item("item_recipe_crimson_guard")
        .has
        .assert_true();
    s.observe(lion).max_hp.assert_eq(560);
    s.observe(lion).armor.assert_eq(fx(3));

    s.hero(lion)
        .item("item_vanguard")
        .item("item_buckler")
        .item("item_helm_of_iron_will");
    s.advance(0.7.s());
    s.observe(lion).item("item_crimson_guard").has.assert_true();
    s.observe(lion)
        .item("item_recipe_crimson_guard")
        .has
        .assert_false();
    s.observe(lion).max_hp.assert_eq(810);
    s.observe(lion).armor.assert_eq(fx(10));
    s.observe(ally).armor.assert_eq(Fixed::from_ratio(9, 2));
    s.observe(foe).armor.assert_eq(fx(3));

    // +9 HP/s regen: 2.3 + 9.0 = 11.3/s -> ~113 HP over 10 s.
    s.hero(lion).set_vitals(Some(200), None);
    let hp0 = s.observe(lion).hp;
    s.advance(10.s());
    (s.observe(lion).hp - hp0).assert_in(Interval::data("11.3 HP/s over 10 s = 113", 111..=115));

    // Crimson Guard +2 armor aura stacks with Assault Cuirass +5 armor aura (+7 total on ally -> 9.5).
    s.hero(lion).item("item_assault");
    s.advance(0.7.s());
    s.observe(ally).armor.assert_eq(Fixed::from_ratio(19, 2));

    // Drop AC, then backpack Crimson Guard -> loses +250 HP, +5 self armor, +2 aura; unbackpack restores after 6 s.
    s.hero(lion).drop_item("item_assault", arena_east(-40));
    s.advance(0.7.s());
    s.hero(lion).backpack("item_crimson_guard", 0);
    s.advance(0.7.s());
    s.observe(lion).max_hp.assert_eq(560);
    s.observe(lion).armor.assert_eq(fx(3));
    s.observe(ally).armor.assert_eq(Fixed::from_ratio(5, 2));

    s.hero(lion).unbackpack("item_crimson_guard", 0);
    s.advance(6.5.s());
    s.observe(lion).max_hp.assert_eq(810);
    s.observe(lion).armor.assert_eq(fx(10));
    s.observe(ally).armor.assert_eq(Fixed::from_ratio(9, 2));
}

#[test]
fn crimson_guard_active_guard_formula_tracks_live_max_hp_skips_creeps_and_nostack() {
    // L1 Lion + Crimson Guard: max_hp = 810 -> Guard block = 70 + 2% * 810 = 86.2 (melee),
    // ranged attacker penalty -25 -> 61.2!
    // Equipping 2x Heart (+1600 HP -> 2410 max_hp) AFTER activation dynamically increases block
    // to 70 + 2% * 2410 = 118.2 (melee) / 93.2 (ranged).
    let (mut s, [carrier, ally_cg, melee_foe, ranged_foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_crimson_guard"),
        Seat::rad(HeroId::TIDEHUNTER)
            .east(-150)
            .item("item_crimson_guard"),
        Seat::dire(HeroId::SVEN)
            .east(120)
            .items(["item_demon_edge", "item_demon_edge", "item_demon_edge"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(260)
            .items(["item_demon_edge", "item_demon_edge", "item_demon_edge"])
            .held()
            .no_auto_attack(),
    ])
    .build();

    let ally_creep = s.spawn_demo_melee_creep(carrier, Team::Radiant, arena_east(-260));
    s.advance(100.ms());

    // Activate Guard: costs 75 mana, 40 s CD, applies CRIMSON_GUARD_EXTRA & NOSTACK to allied heroes,
    // skips allied lane creep.
    s.hero(carrier).set_vitals(None, Some(200));
    s.hero(carrier).use_item("item_crimson_guard").until_cast();
    s.advance(100.ms());
    s.observe(carrier)
        .mana
        .assert_in(Interval::data("200 - 75 mana cost = 125", 124..=127));
    s.observe(carrier)
        .item("item_crimson_guard")
        .cooldown
        .assert_in(Interval::data("40 s CD", 39.5.s()..=40.1.s()));
    s.observe(carrier)
        .has_effect(Ef::CRIMSON_GUARD_EXTRA)
        .assert_true();
    s.observe(ally_cg)
        .has_effect(Ef::CRIMSON_GUARD_EXTRA)
        .assert_true();
    s.observe(ally_creep)
        .has_effect(Ef::CRIMSON_GUARD_EXTRA)
        .assert_false();

    // Ranged protected hero (Lion, 10 armor -> 0.625 mult) suffers -25 block_penalty_ranged:
    // Guard block = 70 + 2% * 810 - 25 = 61.2; Sven (184..=187 raw) -> (122.8..=125.8) * 0.625 = 76..=79.
    let m1 = s.checkpoint();
    s.hero(melee_foe).attack(carrier).until_hit_on(carrier);
    s.hero(melee_foe).stop();
    s.observe_damage_since(m1, carrier)
        .by_attack()
        .assert_in(Interval::data(
            "ranged carrier Guard block 61.2 (-25 ranged penalty) -> 76..=80",
            75..=80,
        ));

    // Equip 2x Heart (+1600 HP -> 2410 max_hp) AFTER Guard cast -> block dynamically rises by +32
    // to 70 + 2% * 2410 - 25 = 93.2! (184..=187 - 93.2) * 0.625 = 56..=59!
    s.hero(carrier).item("item_heart").item("item_heart");
    s.advance(100.ms());
    let m2 = s.checkpoint();
    s.hero(melee_foe).attack(carrier).until_hit_on(carrier);
    s.hero(melee_foe).stop();
    s.observe_damage_since(m2, carrier)
        .by_attack()
        .assert_in(Interval::data(
            "dynamic 93.2 Guard block after 2x Heart -> 56..=60",
            55..=61,
        ));

    // Ranged Lion attacker (48..=54 + 120 = 168..=174 raw) hitting ranged carrier (93.2 block):
    // (168..=174 - 93.2) * 0.625 = 46..=51.
    let m3 = s.checkpoint();
    s.hero(ranged_foe).attack(carrier).until_hit_on(carrier);
    s.hero(ranged_foe).stop();
    s.observe_damage_since(m3, carrier)
        .by_attack()
        .assert_in(Interval::data(
            "ranged attacker vs ranged carrier (93.2 block) -> 46..=51",
            45..=52,
        ));

    // Wait 7.2 s for Guard to expire while NOSTACK (40 s? or 7 s? Wait: NOSTACK lasts 35/40 s) persists:
    // second Crimson Guard from ally_cg is blocked by add_nostack_debuff!
    s.advance(7.5.s());
    s.observe(carrier)
        .has_effect(Ef::CRIMSON_GUARD_EXTRA)
        .assert_false();
    s.hero(ally_cg).use_item("item_crimson_guard").until_cast();
    s.advance(100.ms());
    s.observe(carrier)
        .has_effect(Ef::CRIMSON_GUARD_EXTRA)
        .assert_false();
}

#[test]
fn crimson_guard_aoe_bonus_dispel_silence_break_and_mute() {
    // Shiva's Guard (+60 AoE) widens Guard active radius from 1200 to 1260 u.
    // SPELL_DISPELLABLE_YES: basic dispel removes CRIMSON_GUARD_EXTRA.
    // Silence & Break allow casting; Mute blocks casting.
    let (mut s, [carrier, far_ally, _]) = TestServer::arena([
        Seat::rad(HeroId::LION).items(["item_shivas_guard", "item_crimson_guard"]),
        Seat::rad(HeroId::TIDEHUNTER).east(1240),
        Seat::dire(HeroId::SVEN).east(600),
    ])
    .passive()
    .build();

    s.hero(carrier)
        .control(Target::None, ControlKind::Silence, 3.s())
        .break_passives(3.s());
    s.hero(carrier).use_item("item_crimson_guard").until_cast();
    s.advance(100.ms());
    s.observe(carrier)
        .has_effect(Ef::CRIMSON_GUARD_EXTRA)
        .assert_true();
    s.observe(far_ally)
        .has_effect(Ef::CRIMSON_GUARD_EXTRA)
        .assert_true();

    // Basic dispel removes CRIMSON_GUARD_EXTRA (SPELL_DISPELLABLE_YES).
    s.hero(carrier).dispel(false, true);
    s.advance(100.ms());
    s.observe(carrier)
        .has_effect(Ef::CRIMSON_GUARD_EXTRA)
        .assert_false();

    // Mute blocks Guard cast (put rejected check last).
    s.advance(3.2.s());
    s.hero(carrier).refresh_hero(true, true).mute(3.s());
    s.hero(carrier)
        .try_use_item("item_crimson_guard")
        .expect_any_rejected();
}

#[test]
fn crimson_guard_ordered_mid_tp_scroll_does_not_cancel_tp() {
    let (mut s, [lion, _]) = TestServer::arena([
        Seat::rad(HeroId::LION).items([
            "item_crimson_guard",
            "item_tpscroll",
            "item_ancient_janggo",
        ]),
        Seat::dire(HeroId::SVEN).east(2200),
    ])
    .passive()
    .build();

    let fountain = s.fountain_pos(Team::Radiant);
    s.hero(lion).refresh_hero(true, true);
    s.hero(lion).use_item_on("item_tpscroll", fountain);
    s.advance(400.ms());
    // Control: an IGNORE_CHANNEL item ordered mid-channel goes off at once in both engines.
    s.hero(lion).use_item("item_ancient_janggo").until_cast();
    s.observe(lion)
        .item("item_ancient_janggo")
        .cooldown
        .assert_eq(45.s());
    s.hero(lion).use_item("item_crimson_guard");
    s.advance(200.ms());
    // Live 7029 holds the order behind the channel: nothing has gone off yet...
    s.observe(lion)
        .item("item_crimson_guard")
        .cooldown
        .assert_eq(0.s());
    s.advance(3.3.s());
    // ...the TP lands at the fountain...
    s.observe(lion).pos.assert_within(
        fountain,
        Interval::data("TP Scroll completes to Radiant Fountain", fx(0)..=fx(900)),
    );
    // ...and the held order goes off right after the landing.
    s.observe(lion)
        .item("item_crimson_guard")
        .cooldown
        .assert_in(Interval::data(
            "held order fires as the TP lands, 0.6..=1.0 s before this read (live 39.2)",
            39.0.s()..=39.4.s(),
        ));
    s.observe(lion)
        .has_effect(Ef::CRIMSON_GUARD_EXTRA)
        .assert_true();
}

#[test]
fn crimson_guard_nostack_lockout_ends_a_second_before_the_cooldown() {
    // The 40 s cooldown's nostack lockout lasts 39 s: present at 38.8 s, gone at 39.2 s for good.
    let (mut s, [lion, _]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_crimson_guard"),
        Seat::dire(HeroId::SVEN).east(600),
    ])
    .passive()
    .build();

    s.hero(lion).use_item("item_crimson_guard").until_cast();
    s.advance(100.ms());
    s.observe(lion)
        .has_effect(Ef::CRIMSON_GUARD_NOSTACK)
        .assert_true();
    s.advance(38.7.s());
    s.observe(lion)
        .has_effect(Ef::CRIMSON_GUARD_NOSTACK)
        .assert_true();
    s.advance(400.ms());
    s.observe(lion)
        .has_effect(Ef::CRIMSON_GUARD_NOSTACK)
        .assert_false();
    s.advance(7.0.s());
    s.observe(lion)
        .has_effect(Ef::CRIMSON_GUARD_NOSTACK)
        .assert_false();
}

/// Live Dota 7029: Crimson Guard's +2 armor aura (`modifier_item_buckler_effect`) is not
/// overwritten by a weaker Buckler (+1 armor aura) carried at the same time — allied L1 Lina
/// stays at 5.5 armor (3.5 + 2.0) rather than dropping to 4.5 (3.5 + 1.0).
#[test]
#[ignore = "pv3 RED: Crimson Guard +2 armor aura shares EffectId::BUCKLER_EFFECT with Buckler +1 without max-strength ordering (live Dota 7029 allied Lina armor with both equipped: 5.5; dotaoss: 4.5)"]
fn crimson_guard_aura_is_not_overwritten_by_weaker_buckler_aura() {
    let (mut s, [carrier, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_crimson_guard"),
        Seat::rad(HeroId::LINA).east(200),
        Seat::dire(HeroId::SVEN).east(1000),
    ])
    .passive()
    .build();
    s.advance(0.6.s());
    // Control: Crimson Guard alone gives allied L1 Lina 3.5 + 2.0 = 5.5 armor in both engines.
    s.observe(ally).armor.assert_eq(Fixed::from_ratio(11, 2));

    // Equipping Buckler (+1 armor aura) must NOT overwrite Crimson Guard's stronger +2 armor aura.
    s.hero(carrier).item("item_buckler");
    s.advance(0.6.s());
    s.observe(ally).armor.assert_eq(Fixed::from_ratio(11, 2));
}

/// Live Dota 7029: Crimson Guard aura (+2 armor) stacks with Vladmir's Offering (+1), active Guard
/// blocks lane creep attacks to 0 and breaks Shadow Blade invisibility, and Octarine Core shortens
/// `CRIMSON_GUARD_NOSTACK` to 31 s (32 s CD - 1 s).
#[test]
fn crimson_guard_aura_stacking_creep_block_octarine_nostack_and_shadow_blade() {
    let (mut s, [carrier, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).items([
            "item_crimson_guard",
            "item_octarine_core",
            "item_invis_sword",
        ]),
        Seat::rad(HeroId::LINA).east(200),
        Seat::dire(HeroId::SVEN).east(1000),
    ])
    .passive()
    .build();
    let dir_creep = s.spawn_demo_melee_creep(carrier, Team::Dire, arena_east(-110));
    s.unit(dir_creep).hold();
    s.advance(0.6.s());

    // L1 Lina base armor = 3.5 + 2.0 Crimson Guard aura = 5.5; adding Vladmir's (+1 in 7.42a) stacks -> 6.5!
    s.observe(ally).armor.assert_eq(Fixed::from_ratio(11, 2));
    s.hero(carrier).item("item_vladmir");
    s.advance(0.6.s());
    s.observe(ally).armor.assert_eq(Fixed::from_ratio(13, 2));

    // Using Crimson Guard breaks Shadow Blade invisibility, blocks lane creep attack to 0,
    // and with Octarine Core (20% CDR -> 32 s CD) NOSTACK lasts 31 s (on at 30.2 s, off at 31.6 s).
    s.hero(carrier).use_item("item_invis_sword").until_cast();
    s.advance(0.5.s());
    s.observe(carrier).invisible.assert_true();
    s.hero(carrier).use_item("item_crimson_guard").until_cast();
    s.advance(0.1.s());
    s.observe(carrier).invisible.assert_false();

    let mc = s.checkpoint();
    s.unit(dir_creep).attack(carrier);
    s.advance(2.0.s());
    s.unit(dir_creep).hold();
    s.observe_damage_since(mc, carrier).by_attack().assert_eq(0);

    s.advance(28.0.s());
    s.observe(carrier)
        .has_effect(Ef::CRIMSON_GUARD_NOSTACK)
        .assert_true();
    s.advance(1.8.s());
    s.observe(carrier)
        .has_effect(Ef::CRIMSON_GUARD_NOSTACK)
        .assert_false();
}
