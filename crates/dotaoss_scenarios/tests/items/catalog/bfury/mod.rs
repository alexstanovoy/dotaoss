//! Comprehensive parity tests for Battle Fury (`item_bfury` + `item_recipe_bfury`).
//!
//! Verified against live Dota 7.42a (`build 7029`):
//! - Cost 3900g = Perseverance (1400) + 2x Broadsword (2000) + Quelling Blade (100) + Recipe (400).
//! - Passive `+50` damage, `+7.5` HP regen, `+2.75` mana regen.
//! - Melee-only cleave: `60%` when primary attack target is a hero (`cleave_damage_percent = 60`),
//!   `40%` when primary attack target is a creep (`cleave_damage_percent_creep = 40`); starting
//!   width `150`, ending width `360`, distance `650`; stacks additively across copies (`2x` = 120%);
//!   excluded for ranged carriers and illusions. Both widths are `affected_by_aoe_increase`, but
//!   live 7029 snapshots them when Battle Fury is equipped: Gleipnir equipped BEFORE Battle Fury
//!   widens the cone, Gleipnir added AFTER it does not.
//! - Quelling bonus vs non-hero creeps: `+10` melee / `+5` ranged (not on illusions).
//! - Active Chop Tree (`350` range, `3.0s` CD, `0` mana): fells trees (not enemy wards); allowed
//!   under Silence, blocked by Mute (in `legacy_non_vscript.rs` because `dotaoss_testkit` exports
//!   `UseItemPoint` as `DOTA_UNIT_ORDER_CAST_POSITION` instead of `DOTA_UNIT_ORDER_CAST_TARGET_TREE`).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::CreepTier;
use dotaoss_proto::HeroId;
use dotaoss_proto::Team;
use dotaoss_proto::UnitKind;
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::DurationExt;
use dotaoss_testkit::Seat;
use dotaoss_testkit::TestServer;
use dotaoss_testkit::arena_east;
use dotaoss_testkit::arena_offset;
use dotaoss_testkit::{Interval, offset};

/// Auto-combining Perseverance + 2x Broadsword + Quelling Blade + Recipe creates Battle Fury;
/// passive `+50` damage, `+7.5` HP/s, `+2.75` mana/s; melee cleave deals `60%` to heroes behind a
/// primary hero, hits within bare cleave width (`y=240` at `d=300`) and misses outside (`y=280`
/// and `x=820` past `650u` distance); `2x` Battle Fury stacks cleave additively to `120%`.
#[test]
fn bfury_combine_stats_cleave_hero_duplicate_and_width_boundary() {
    // Pudge L1 (melee, dmg 70..76 -> +50 BF = 120..126; base HP regen 4.75 + 7.5 = 12.25/s -> +61.25 in 5s;
    //   base mana regen 0.8 + 2.75 = 3.55/s -> +17.75 in 5s).
    // Lina L1 (ranged, 0 damage block, armor 3.5 -> phys factor 1/1.21 = 0.82645).
    let (mut s, [pudge, front, back_hero, probe_hero]) = arena_facing([
        Seat::rad(Hero::PUDGE).held().no_auto_attack(),
        Seat::dire(Hero::LINA).east(120).held().no_auto_attack(),
        Seat::dire(Hero::LINA).east(300).held().no_auto_attack(),
        // At d=300 along 650u cone: width = 150 + (360-150)*(300/650) = 246.9u -> y=220 hits, y=280 misses.
        Seat::dire(Hero::LINA)
            .offset(300, 220)
            .held()
            .no_auto_attack(),
    ]);

    // 1. Auto-combine recipe components -> item_bfury.
    s.hero(pudge)
        .item("item_pers")
        .item("item_broadsword")
        .item("item_broadsword")
        .item("item_quelling_blade")
        .item("item_recipe_bfury");
    s.advance(100.ms());
    s.observe(pudge).item("item_bfury").has.assert_true();
    s.observe(pudge)
        .item("item_recipe_bfury")
        .has
        .assert_false();
    // Pudge L1 average (45..51 + 25 STR = 73) + Battle Fury 50 = 123 (attack_damage is the average swing).
    s.observe(pudge).attack_damage.assert_eq(123);

    // Verify +7.5 HP/s and +2.75 mana/s regen over 5s.
    s.hero(pudge).set_vitals(Some(200), Some(0));
    s.advance(5.s());
    s.observe(pudge).hp.assert_in(Interval::data(
        "Pudge HP after 5s with Battle Fury (200 + 5*12.25 = 261.25)",
        260..=265,
    ));
    s.observe(pudge).mana.assert_in(Interval::data(
        "Pudge mana after 5s with Battle Fury (5 * 3.55 = 17.75)",
        16..=20,
    ));

    // 2. Single melee hit on `front` (east(120)):
    //    `back_hero` and `probe_hero` at y=220 (inside width 246.9u) take 60% cleave.
    let m1 = s.checkpoint();
    s.hero(pudge).attack(front).until_hit_on(front);
    s.hero(pudge).stop();
    s.advance(100.ms());
    s.observe_damage_since(m1, back_hero)
        .by_item("item_bfury")
        .assert_in(Interval::data(
            "Battle Fury 60% hero cleave (120..126 * 0.60 * 0.82645 = 59..63)",
            58..=65,
        ));
    s.observe_damage_since(m1, probe_hero)
        .by_item("item_bfury")
        .assert_in(Interval::data(
            "Battle Fury cleave hits inside width boundary y=220",
            58..=65,
        ));

    // Move `probe_hero` outside width (y=280) and `back_hero` outside 650u distance (x=820) -> 0 cleave.
    s.hero(probe_hero).at(offset(ARENA_WEST, 300, 280));
    s.hero(back_hero).at(arena_east(820));
    s.advance(100.ms());
    let m_out = s.checkpoint();
    s.hero(pudge).attack(front).until_hit_on(front);
    s.hero(pudge).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_out, probe_hero)
        .by_item("item_bfury")
        .assert_eq(0);
    s.observe_damage_since(m_out, back_hero)
        .by_item("item_bfury")
        .assert_eq(0);

    // 3. Second Battle Fury stacks cleave additively (120% hero cleave on 170..176 dmg ->
    //    170..176 * 1.20 * 0.82645 = 168.6..174.5 -> 166..=178).
    s.hero(back_hero).at(arena_east(300));
    s.hero(pudge).item("item_bfury");
    s.advance(100.ms());
    let m2 = s.checkpoint();
    s.hero(pudge).attack(front).until_hit_on(front);
    s.hero(pudge).stop();
    s.advance(100.ms());
    s.observe_damage_since(m2, back_hero)
        .by_item("item_bfury")
        .assert_in(Interval::data(
            "2x Battle Fury stacks hero cleave to 120% (170..176 * 1.20 * 0.82645)",
            166..=178,
        ));
}

/// Ranged carrier and Manta illusions deal 0 Battle Fury cleave; Quelling bonus adds `+10` melee
/// and `+5` ranged damage vs creeps; Break and Mute do not disable Battle Fury stats or cleave.
#[test]
fn bfury_ranged_and_illusion_no_cleave_quelling_bonus_and_break_mute() {
    let (mut s, [melee, ranged, front, back]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .item("item_bfury")
            .held()
            .no_auto_attack(),
        Seat::rad(Hero::LINA)
            .offset(0, 300)
            .item("item_bfury")
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA).east(120).held().no_auto_attack(),
        Seat::dire(Hero::LINA).east(300).held().no_auto_attack(),
    ]);

    // 1. Ranged hero with Battle Fury deals 0 cleave on `back` when hitting `front`.
    s.hero(ranged).at(offset(ARENA_WEST, -150, 0));
    s.advance(100.ms());
    let m_r = s.checkpoint();
    s.hero(ranged).attack(front).until_hit_on(front);
    s.hero(ranged).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_r, back)
        .by_item("item_bfury")
        .assert_eq(0);

    // 2. Break & Mute do not disable Battle Fury cleave.
    s.hero(front).control(melee, ControlKind::Break, 3.s());
    s.hero(front).control(melee, ControlKind::Mute, 3.s());
    s.advance(100.ms());
    let m_bm = s.checkpoint();
    s.hero(melee).attack(front).until_hit_on(front);
    s.hero(melee).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_bm, back)
        .by_item("item_bfury")
        .assert_in(Interval::data(
            "Battle Fury cleave still deals 60% under Break+Mute",
            58..=65,
        ));
    s.advance(3.1.s());

    // 3. Quelling bonus vs enemy lane creep (2 armor -> phys factor 0.89286):
    //    - Melee Pudge (70..76 + 50 BF + 10 Quell = 130..136 -> 116..121).
    //    - Ranged Lina (49..57 + 50 BF + 5 Quell = 104..112 -> 93..100).
    let creep = s.spawn_demo_melee_creep(melee, Team::Dire, offset(ARENA_WEST, 120, -140));
    s.hero(melee).at(offset(ARENA_WEST, 0, -140));
    s.hero(ranged).at(offset(ARENA_WEST, -200, -140));
    s.advance(100.ms());

    let m_qm = s.checkpoint();
    s.hero(melee).attack(creep).until_hit_on(creep);
    s.hero(melee).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_qm, creep)
        .by_attack()
        .assert_in(Interval::data(
            "Melee BF Quelling +10 vs 2-armor creep ((70..76 + 50 + 10) * 0.89286)",
            116..=122,
        ));

    let m_qr = s.checkpoint();
    s.hero(ranged).attack(creep).until_hit_on(creep);
    s.hero(ranged).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_qr, creep)
        .by_attack()
        .assert_in(Interval::data(
            "Ranged BF Quelling +5 vs 2-armor creep ((49..57 + 50 + 5) * 0.89286)",
            92..=100,
        ));

    // 4. Manta illusion does NOT cleave and does NOT get +50 raw damage.
    s.hero(melee).at(ARENA_WEST).item("item_manta");
    s.hero(melee).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let ill = s.illusion(melee, 0);
    let ill1 = s.illusion(melee, 1);
    s.hero(melee).at(offset(ARENA_WEST, -200, 0));
    s.unit(ill1).at(offset(ARENA_WEST, 0, -300)).stop();
    s.advance(100.ms());
    s.unit(ill).at(ARENA_WEST).stop();
    s.advance(100.ms());
    let m_ill = s.checkpoint();
    s.unit(ill).attack(front).until_hit_on(front);
    s.unit(ill).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_ill, back)
        .by_item("item_bfury")
        .assert_eq(0);
}

/// Battle Fury `cleave_damage_percent` (`60%`) vs `cleave_damage_percent_creep` (`40%`) keys off
/// the PRIMARY attack target (hero -> `60%` to all cleaved targets including creeps; creep -> `40%`
/// to all cleaved targets including heroes) on live Dota 7029.
#[test]
fn bfury_cleave_percent_keys_off_primary_target_hero_vs_creep() {
    let (mut s, [pudge, front_hero, back_hero, bm]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .item("item_bfury")
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA).east(120).held().no_auto_attack(),
        Seat::dire(Hero::LINA).east(300).held().no_auto_attack(),
        Seat::dire(Hero::BEASTMASTER)
            .offset(300, 180)
            .level(1)
            .learn(Ab::SUMMON_RAZORBACK, 1)
            .held()
            .no_auto_attack(),
    ]);

    // Single Beastmaster Boar (creep, 1 armor -> phys factor 1/1.06 = 0.9434, unambiguous single summon).
    s.hero(bm).cast(Ab::SUMMON_RAZORBACK).until_cast();
    let boar = s.summoned(bm, Ab::SUMMON_RAZORBACK, "npc_dota_beastmaster_boar", 0);
    s.unit(boar).at(offset(ARENA_WEST, 300, -60)).stop();
    s.advance(100.ms());

    // 1. Primary = HERO (`front_hero`), cleaved = CREEP (`boar`, 1 armor -> 0.9434):
    //    60% of 120..126 * 0.9434 = 67.9..71.3 (40% would be 47).
    let m1 = s.checkpoint();
    s.hero(pudge).attack(front_hero).until_hit_on(front_hero);
    s.hero(pudge).stop();
    s.advance(100.ms());
    s.observe_damage_since(m1, boar)
        .by_item("item_bfury")
        .assert_in(Interval::data(
            "Primary=hero cleaves 60% onto 1-armor boar (120..126 * 0.60 * 0.9434 = 68..71)",
            67..=73,
        ));

    // 2. Primary = CREEP (`boar` with Quelling +10 -> 130..136 raw), cleaved = HERO (`back_hero`,
    //    armor 3.5 -> 0.82645):
    //    40% of 130..136 * 0.82645 = 43..45 (60% would be 64..67).
    s.hero(front_hero).at(offset(ARENA_WEST, -300, 0));
    s.advance(100.ms());
    s.unit(boar).at(arena_east(120)).stop();
    s.advance(100.ms());
    let m2 = s.checkpoint();
    s.hero(pudge).attack(boar).until_hit_on(boar);
    s.hero(pudge).stop();
    s.advance(100.ms());
    s.observe_damage_since(m2, back_hero)
        .by_item("item_bfury")
        .assert_in(Interval::data(
            "Primary=creep cleaves 40% onto hero ((130..136) * 0.40 * 0.82645 = 43..45)",
            42..=47,
        ));
}

/// Battle Fury's cleave widths are `affected_by_aoe_increase`, and live Dota 7029 snapshots them
/// when Battle Fury is equipped: a carrier that already holds Gleipnir (`+75` AoE) when Battle Fury
/// arrives cleaves a hero at `y = 280` (`d = 300`, outside the bare `246.9u` half-width), while a
/// carrier that adds Gleipnir AFTER Battle Fury keeps the bare cone (`0` cleave there).
#[test]
fn bfury_gleipnir_added_after_battle_fury_does_not_widen_cleave() {
    let (mut s, [first, second, front, wide]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .item("item_gungir")
            .held()
            .no_auto_attack(),
        Seat::rad(Hero::PUDGE)
            .offset(0, -300)
            .item("item_bfury")
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA).east(120).held().no_auto_attack(),
        Seat::dire(Hero::LINA)
            .offset(300, 280)
            .held()
            .no_auto_attack(),
    ]);
    s.hero(first).item("item_bfury");
    s.hero(second).item("item_gungir");
    s.advance(100.ms());

    // Control: Gleipnir held before Battle Fury widens the cone to y = 280
    // (60% of 120..126 vs 3.5 armor = 59.5..62.5).
    let m_first = s.checkpoint();
    s.hero(first).attack(front).until_hit_on(front);
    s.hero(first).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_first, wide)
        .by_item("item_bfury")
        .assert_in(Interval::data(
            "Gleipnir-first 60% hero cleave at y=280 (120..126 * 0.60 * 0.82645 = 59.5..62.5)",
            59..=63,
        ));

    // The Battle-Fury-first carrier takes the same spot and swing.
    s.hero(first).at(offset(ARENA_WEST, -300, 0));
    s.hero(second).at(ARENA_WEST).face_toward(front);
    s.advance(100.ms());
    let m_second = s.checkpoint();
    s.hero(second).attack(front).until_hit_on(front);
    s.hero(second).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_second, wide)
        .by_item("item_bfury")
        .assert_eq(0);
}

#[test]
fn bfury_cleave_stacks_additively_with_sven_great_cleave() {
    // Sven L7 with R4 Great Cleave (95% cleave) + Battle Fury (60% hero cleave): both cleaves apply
    // to a hero behind the primary hero target.
    let (mut s, [sven, front, back]) = arena_facing([
        Seat::rad(Hero::SVEN)
            .level(7)
            .learn(Ab::GREAT_CLEAVE, 4)
            .item("item_bfury")
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::PUDGE)
            .east(120)
            .items([Item::HEART; 2])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(260)
            .items([Item::HEART; 2])
            .held()
            .no_auto_attack(),
    ]);
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(sven).attack(front).until_hit_on(front);
    s.hero(sven).stop();
    s.advance(100.ms());
    // L7 Sven + BFury (~134..136 raw) vs Lina (3.5 armor -> 0.82645):
    //   Great Cleave 95% (~106) + BFury 60% (~67) = ~173 total cleave damage.
    s.observe_damage_since(m, back)
        .by_item("item_bfury")
        .assert_in(Interval::data(
            "Battle Fury 60% hero cleave on back hero",
            60..=76,
        ));
    s.observe_damage_since(m, back)
        .by_ability(Ab::GREAT_CLEAVE)
        .assert_in(Interval::data(
            "Great Cleave 95% cleave on back hero",
            95..=118,
        ));
}

#[test]
#[ignore = "pv3 RED: Battle Fury cleaves a siege creep in full"]
fn battle_fury_cleaves_a_siege_creep_for_half() {
    let (mut s, [axe, foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE).level(20).item("item_bfury"),
        Seat::dire(HeroId::SVEN).level(20).east(120),
    ])
    .passive()
    .build();
    let siege = s.spawn_demo_lane_creep(
        axe,
        Team::Dire,
        UnitKind::CreepSiege,
        CreepTier::Normal,
        arena_east(300),
    );
    let melee = s.spawn_demo_melee_creep(axe, Team::Dire, arena_offset(300, 100));
    let mark = s.checkpoint();
    s.hero(axe).attack(foe).until_hit_on(foe);
    s.hero(axe).stop();
    s.advance(100.ms());
    s.observe_damage_since(mark, melee).assert_gt(80);
    // A melee creep's 2 armor leave it 0.89 of the share the siege creep, with none, is due.
    s.observe_damage_since(mark, siege).assert_lt(60);
}

/// Both widths of Battle Fury's cleave are marked as ones an AoE bonus widens: 360 at the far end,
/// 420 with a Gleipnir, whichever of the two was bought first.
#[test]
#[ignore = "pv3 RED: Battle Fury keeps the cleave widths it had as it was picked up"]
fn battle_fury_cleaves_wider_with_a_gleipnir_picked_up_later() {
    let (mut s, [pudge, front, wide]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).item("item_bfury").no_auto_attack(),
        Seat::dire(HeroId::LINA).east(120).no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .at(arena_offset(300, 280))
            .no_auto_attack(),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(200.ms());
    s.hero(pudge).attack(front).until_hit_on(front);
    s.hero(pudge).hold();
    s.advance(100.ms());
    s.observe_damage(wide).by_item("item_bfury").assert_eq(0);
    s.hero(pudge).item("item_gungir");
    s.hero(pudge).attack(front).until_hit_on(front);
    s.hero(pudge).hold();
    s.advance(100.ms());
    s.observe_damage(wide).by_item("item_bfury").assert_gt(0);
}

/// Tooltip: Cleave does not work with this ability.
#[test]
#[ignore = "pv3 RED: Starbreaker's blows cleave with a Battle Fury"]
fn starbreaker_does_not_cleave_with_a_battle_fury() {
    let (mut s, [dawn, foe, beside]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .level(10)
            .learn(Ab::STARBREAKER, 1)
            .item("item_bfury"),
        Seat::dire(HeroId::CENTAUR).east(200).level(30),
        Seat::dire(HeroId::SVEN).offset(330, 60).level(30),
    ])
    .passive()
    .build();
    let mark = s.checkpoint();
    s.hero(dawn)
        .cast_on(Ab::STARBREAKER, arena_east(200))
        .until_cast();
    s.advance(1500.ms());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::STARBREAKER)
        .assert_gt(0);
    for victim in [foe, beside] {
        s.observe_damage_since(mark, victim)
            .by_item("item_bfury")
            .assert_eq(0);
    }
}
