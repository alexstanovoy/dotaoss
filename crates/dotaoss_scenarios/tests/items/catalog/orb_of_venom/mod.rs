//! Comprehensive parity scenarios for Orb of Venom (`item_orb_of_venom`, Dota 7.42a build 7029).
//!
//! KV (`items.txt`): cost 350, `PASSIVE | DONT_PROC_OTHER_ABILITIES`, `DOTA_UNIT_TARGET_HERO`,
//! `SPELL_DISPELLABLE_YES`, `AbilityCooldown = 9.0`.
//! Poison Attack: `12` magic DPS on `1.0 s` tick interval for `3.0 s` (`0%` slow, hero-only,
//! basic dispellable, `9.0 s` cooldown).

mod legacy_non_vscript;

use dotaoss_proto::{EffectId as Ef, HeroId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use dotaoss_proto::AbilityId as Ab;
use dotaoss_scenarios::helpers::{ab_key, fx};

#[test]
fn orb_of_venom_poison_timeline_9s_cd_zero_slow_hero_only_and_dispel() {
    // Enemy L1 Lion: MS 290, max_hp 560, hp_regen 2.3/s, MR 26.4% -> 12 * 0.736 = 8.83/tick.
    // Note: Orb of Venom deals HP-removal magic ticks (verified via HP timeline on low-regen Lion).
    let (mut s, [tide, foe]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .item("item_orb_of_venom")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(120).held().no_auto_attack(),
    ])
    .build();

    // 1) Hero-only: attacking an enemy lane melee creep does NOT apply Poison Attack or start 9 s CD!
    let creep = s.spawn_demo_melee_creep(tide, Team::Dire, arena_east(-120));
    s.advance(100.ms());
    s.hero(tide).attack(creep).until_hit_on(creep);
    s.hero(tide).stop();
    s.advance(100.ms());
    s.observe(creep)
        .has_effect(Ef::POISON_ATTACK)
        .assert_false();
    s.observe(tide)
        .item("item_orb_of_venom")
        .cooldown
        .assert_eq(0.s());

    // 2) Attacking an enemy hero applies POISON_ATTACK for 3.0 s, 0% slow (MS stays 290),
    //    and puts Orb of Venom on 9.0 s cooldown!
    s.hero(tide).attack(foe).until_hit_on(foe);
    s.hero(tide).stop();
    s.advance(100.ms());
    s.observe(foe).has_effect(Ef::POISON_ATTACK).assert_true();
    s.observe(foe).move_speed.assert_eq(fx(290));
    s.observe(tide)
        .item("item_orb_of_venom")
        .cooldown
        .assert_in(Interval::data("9.0 s Orb of Venom CD", 8.4.s()..=9.1.s()));

    // 3 mid-beat HP timeline reads over 3.0 s (net = 8.83/tick loss - 2.3/s regen = ~6.5/s HP drop).
    let hp_hit = s.observe(foe).hp;
    s.advance(1.2.s());
    (hp_hit.clone() - s.observe(foe).hp).assert_in(Interval::data(
        "1 poison tick minus 1.2 s regen (~6 HP drop)",
        4..=16,
    ));
    s.advance(1.0.s());
    (hp_hit.clone() - s.observe(foe).hp).assert_in(Interval::data(
        "2 poison ticks minus 2.2 s regen (~12 HP drop)",
        10..=23,
    ));
    s.advance(1.2.s());
    s.observe(foe).has_effect(Ef::POISON_ATTACK).assert_false();
    (hp_hit - s.observe(foe).hp).assert_in(Interval::data(
        "3 poison ticks minus 3.4 s regen (~19 HP drop)",
        15..=24,
    ));

    // 3) Attacking again while on 9 s CD does NOT reapply POISON_ATTACK!
    s.hero(tide).attack(foe).until_hit_on(foe);
    s.hero(tide).stop();
    s.advance(100.ms());
    s.observe(foe).has_effect(Ef::POISON_ATTACK).assert_false();

    // 4) Wait past 9 s CD -> reapplies cleanly, and basic dispel removes POISON_ATTACK immediately!
    s.advance(6.0.s());
    s.observe(tide)
        .item("item_orb_of_venom")
        .cooldown
        .assert_eq(0.s());
    s.hero(tide).attack(foe).until_hit_on(foe);
    s.hero(tide).stop();
    s.advance(100.ms());
    s.observe(foe).has_effect(Ef::POISON_ATTACK).assert_true();
    s.hero(foe).dispel(false, false);
    s.advance(100.ms());
    s.observe(foe).has_effect(Ef::POISON_ATTACK).assert_false();
}

#[test]
fn orb_of_venom_missed_attack_break_backpack_and_illusions() {
    // Check Break does not disable Orb of Venom, backpack/drop disables it, Manta illusions do NOT
    // apply Poison Attack, and missed attacks (Windrun 100% evasion) do not apply Poison Attack!
    // Use ranged Lion (600 attack range) so Manta illusions attack immediately without walking.
    let (mut s, [lion, wr]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .items(["item_orb_of_venom", "item_manta"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::WINDRUNNER)
            .east(250)
            .learn(ab_key("windrunner_windrun"), 1)
            .item("item_heart")
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1) Manta illusions do NOT apply Poison Attack or trigger caster's Orb of Venom CD.
    s.hero(lion).use_item("item_manta").until_cast();
    s.advance(250.ms());
    let illu0 = s.illusion(lion, 0);
    let illu1 = s.illusion(lion, 1);
    s.unit(illu0).stop();
    s.unit(illu1).stop();
    s.advance(100.ms());
    s.unit(illu0).attack(wr).until_hit_on(wr);
    s.unit(illu0).stop();
    s.advance(100.ms());
    s.observe(wr).has_effect(Ef::POISON_ATTACK).assert_false();
    s.observe(lion)
        .item("item_orb_of_venom")
        .cooldown
        .assert_eq(0.s());
    s.hero(lion).destroy(illu0).destroy(illu1);

    // 2) Missed attack under Windrun (100% evasion): Poison Attack is NOT applied on miss.
    s.hero(wr).cast(ab_key("windrunner_windrun")).until_cast();
    s.advance(100.ms());
    s.hero(lion).attack(wr);
    s.advance(1.2.s());
    s.hero(lion).stop();
    s.observe(wr).has_effect(Ef::POISON_ATTACK).assert_false();

    // Wait for Windrun to expire (3 s) and refresh CD to test Break + Backpack cleanly.
    s.advance(3.5.s());
    s.hero(lion).refresh_hero(true, true).break_passives(3.s());
    s.hero(lion).attack(wr).until_hit_on(wr);
    s.hero(lion).stop();
    s.advance(100.ms());
    s.observe(wr).has_effect(Ef::POISON_ATTACK).assert_true();

    // 3) Backpacked Orb of Venom does NOT proc Poison Attack.
    s.advance(3.5.s());
    s.hero(lion)
        .refresh_hero(true, true)
        .backpack("item_orb_of_venom", 0);
    s.advance(200.ms());
    s.hero(lion).attack(wr).until_hit_on(wr);
    s.hero(lion).stop();
    s.advance(100.ms());
    s.observe(wr).has_effect(Ef::POISON_ATTACK).assert_false();
}

#[test]
fn orb_of_venom_applies_debuff_and_starts_cd_on_debuff_immune_hero() {
    let (mut s, [tide, foe_bkb, foe_ctrl]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .item("item_orb_of_venom")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .item("item_black_king_bar")
            .item("item_heart")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(0, 120)
            .item("item_heart")
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Attacking a BKB debuff-immune hero still applies Poison Attack and starts the 9.0s cooldown.
    s.hero(foe_bkb).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    s.hero(tide).attack(foe_bkb).until_hit_on(foe_bkb);
    s.hero(tide).stop();
    s.advance(100.ms());
    s.observe(foe_bkb)
        .has_effect(Ef::POISON_ATTACK)
        .assert_true();
    s.observe(tide)
        .item("item_orb_of_venom")
        .cooldown
        .assert_in(Interval::data(
            "9.0s OOV CD triggered on BKB hero",
            8.4.s()..=9.1.s(),
        ));

    // Control: while on cooldown, attacking a non-BKB hero does not apply Poison Attack.
    s.hero(tide).attack(foe_ctrl).until_hit_on(foe_ctrl);
    s.hero(tide).stop();
    s.advance(100.ms());
    s.observe(foe_ctrl)
        .has_effect(Ef::POISON_ATTACK)
        .assert_false();
}

#[test]
#[ignore = "pv3 RED: Orb of Venom passes over a Spirit Bear"]
fn orb_of_venom_poisons_a_spirit_bear() {
    let (mut s, [sven, druid]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(20).item("item_orb_of_venom"),
        Seat::dire(HeroId::LONE_DRUID)
            .level(20)
            .east(300)
            .max_abilities(),
    ])
    .passive()
    .build();
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).hold().disarm_self(20.s());
    s.hero(sven).attack(bear).until_hit_on(bear);
    s.observe(bear).has_effect(Ef::POISON_ATTACK).assert_true();
}
