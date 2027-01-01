//! Section C: Q — Sticky Napalm (`batrider_sticky_napalm`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, EffectId as Ef, HeroId, ItemId, TalentSlot, Team,
};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{axe_l1_cloak_magic, axe_l1_magic, bat_passive_vs_axe, bat_vs_axe, land_one_hit};
use dotaoss_proto::DamageKind;
use dotaoss_scenarios::helpers::fx;
use dotaoss_testkit::SeatHandle;

#[test]
fn sticky_napalm_rank_sweep_mana_cd_damage_and_slow() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 25, CD = 4.0s, cast_point = 0.0s, duration = 7.0s.
    // application_damage = 7 / 14 / 21 / 28, damage per stack = 6 / 12 / 18 / 24.
    // movement_speed_pct = 2 / 4 / 6 / 8% per stack (on L1 Axe 315 MS).
    for (rank, app_raw, bonus_raw, slow_pct) in [
        (1u8, 7, 6, 2),
        (2, 14, 12, 4),
        (3, 21, 18, 6),
        (4, 28, 24, 8),
    ] {
        let (mut s, [bat, axe]) = bat_passive_vs_axe(7, &[(Ab::STICKY_NAPALM, rank)], 250);
        s.hero(bat).set_vitals(None, Some(300));
        s.hero(axe).item(ItemId::HEART);
        s.advance(100.ms());

        let m1 = s.checkpoint();
        s.hero(bat)
            .cast_on(Ab::STICKY_NAPALM, arena_east(250))
            .until_cast();
        s.advance(100.ms());

        // Mana spent = 25 (300 -> 275), CD ~3.9s (4.0s base - 0.1s).
        s.observe(bat).mana.assert_eq(275);
        s.observe(bat)
            .ability(Ab::STICKY_NAPALM)
            .cooldown
            .assert_in(Interval::data("4.0s CD after 0.1s", 3.7.s()..=4.0.s()));
        s.observe(axe).has_effect(Ef::STICKY_NAPALM).assert_true();

        // 1st cast: deals application_damage ONLY, zero Napalm bonus damage!
        s.observe_damage_since(m1, axe)
            .by_ability(Ab::STICKY_NAPALM_APPLICATION_DAMAGE)
            .assert_eq(axe_l1_magic(app_raw));
        s.observe_damage_since(m1, axe)
            .by_ability(Ab::STICKY_NAPALM)
            .assert_eq(0);

        // 1-stack MS slow on 315 MS Axe: 315 * (100 - slow_pct) / 100.
        s.observe(axe).move_speed.assert_ratio(
            315 * (100 - slow_pct),
            100,
            "1-stack Sticky Napalm MS slow",
        );

        // 2nd cast: deals application_damage + 1 stack of Napalm bonus damage!
        s.hero(bat).refresh_hero(true, true);
        let m2 = s.checkpoint();
        s.hero(bat)
            .cast_on(Ab::STICKY_NAPALM, arena_east(250))
            .until_cast();
        s.advance(100.ms());
        s.observe_damage_since(m2, axe)
            .by_ability(Ab::STICKY_NAPALM_APPLICATION_DAMAGE)
            .assert_eq(axe_l1_magic(app_raw));
        s.observe_damage_since(m2, axe)
            .by_ability(Ab::STICKY_NAPALM)
            .assert_eq(axe_l1_magic(bonus_raw));

        // 2-stack MS slow: 315 * (100 - 2*slow_pct) / 100.
        s.observe(axe).move_speed.assert_ratio(
            315 * (100 - 2 * slow_pct),
            100,
            "2-stack Sticky Napalm MS slow",
        );
    }
}

#[test]
fn sticky_napalm_mana_cost_no_mana_silenced_and_cast_range() {
    // Exact mana cost 25 at L1, refused with <25 mana, refused while silenced.
    let (mut s, [bat, axe]) = bat_passive_vs_axe(1, &[(Ab::STICKY_NAPALM, 1)], 550);
    s.hero(bat).set_vitals(None, Some(40));
    s.advance(100.ms());
    s.hero(bat)
        .cast_on(Ab::STICKY_NAPALM, arena_east(550))
        .until_cast();
    s.observe(bat).mana.assert_eq(15);
    s.observe(axe).has_effect(Ef::STICKY_NAPALM).assert_true();

    // Insufficient mana (15 < 25) after cooldown reset: cast refused.
    s.hero(bat).refresh_hero(true, false);
    s.hero(bat).set_vitals(None, Some(15));
    s.hero(axe).dispel(false, false);
    s.hero(bat)
        .try_cast_on(Ab::STICKY_NAPALM, arena_east(550))
        .allow_rejected();
    s.advance(200.ms());
    s.observe(axe).has_effect(Ef::STICKY_NAPALM).assert_false();

    // Silenced: cast refused.
    s.hero(bat).set_vitals(None, Some(200));
    s.hero(bat).control(bat, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.hero(bat)
        .try_cast_on(Ab::STICKY_NAPALM, arena_east(550))
        .allow_rejected();
    s.advance(200.ms());
    s.observe(axe).has_effect(Ef::STICKY_NAPALM).assert_false();
    s.observe(bat)
        .ability(Ab::STICKY_NAPALM)
        .cooldown
        .assert_eq(Duration::ZERO);
}

#[test]
fn sticky_napalm_aoe_radius_boundary_and_gleipnir_aoe_increase() {
    // radius = 375 (`affected_by_aoe_increase = 1`).
    // Cast centered at east(500). Axe at east(860) is 360u away (<375u -> hit);
    // Pudge at east(920) is 420u away (>375u + 24u hull = 399u -> miss without Gleipnir).
    // With Gleipnir (`item_gungir`, +60 AoE -> 435u), Pudge at 420u IS hit!
    let (mut s, [bat, axe, pudge]) = TestServer::arena([
        Seat::rad(HeroId::BATRIDER)
            .level(7)
            .learn(Ab::STICKY_NAPALM, 4),
        Seat::dire(HeroId::AXE).east(860),
        Seat::dire(HeroId::PUDGE).east(920),
    ])
    .passive()
    .build();

    s.hero(bat)
        .cast_on(Ab::STICKY_NAPALM, arena_east(500))
        .until_cast();
    s.advance(100.ms());
    s.observe(axe).has_effect(Ef::STICKY_NAPALM).assert_true();
    s.observe(pudge)
        .has_effect(Ef::STICKY_NAPALM)
        .assert_false();

    // Equip Gleipnir (+60 AoE -> radius 435u) and recast at east(500): Pudge at 420u now hit!
    s.hero(bat).item("item_gungir").refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(bat)
        .cast_on(Ab::STICKY_NAPALM, arena_east(500))
        .until_cast();
    s.advance(100.ms());
    s.observe(pudge).has_effect(Ef::STICKY_NAPALM).assert_true();
}

#[test]
fn sticky_napalm_duration_refresh_and_expiry_timeline() {
    // Duration = 7.0s. Recasting at 5.0s refreshes all stacks to a new 7.0s duration (expires at 12.0s).
    let (mut s, [bat, axe]) = bat_passive_vs_axe(7, &[(Ab::STICKY_NAPALM, 4)], 250);
    s.hero(axe).item(ItemId::HEART);
    s.hero(bat)
        .cast_on(Ab::STICKY_NAPALM, arena_east(250))
        .until_cast();
    s.advance(5.s());
    s.observe(axe).has_effect(Ef::STICKY_NAPALM).assert_true();
    s.observe(axe)
        .move_speed
        .assert_ratio(315 * 92, 100, "1 stack at 5.0s");

    // Recast at 5.0s -> 2 stacks refreshed to 7.0s (until t=12.0s).
    s.hero(bat)
        .cast_on(Ab::STICKY_NAPALM, arena_east(250))
        .until_cast();
    s.advance(4.s()); // t = 9.0s (past original 7.0s expiry!)
    s.observe(axe).has_effect(Ef::STICKY_NAPALM).assert_true();
    s.observe(axe)
        .move_speed
        .assert_ratio(315 * 84, 100, "2 refreshed stacks at 9.0s");

    // Advance 3.5s more (t = 12.5s > 12.0s): expired, MS back to 315.
    s.advance(3.5.s());
    s.observe(axe).has_effect(Ef::STICKY_NAPALM).assert_false();
    s.observe(axe).move_speed.assert_eq(fx(315));
}

#[test]
fn sticky_napalm_max_10_stacks_cap_vs_shard_unlimited() {
    // Probe R1 slow + Dagon bonus at 9, 10, 11 casts without Shard:
    // R1 slow = 2%/stack (9 stacks -> 315*0.82 = 258.3; 10 stacks -> 315*0.80 = 252.0).
    // R1 damage = 6/stack (9 stacks -> 54 raw = 40; 10 stacks -> 60 raw = 44).
    let (mut s, [bat, axe]) = bat_passive_vs_axe(7, &[(Ab::STICKY_NAPALM, 1)], 250);
    s.hero(bat).item(ItemId::DAGON);
    s.hero(axe).item(ItemId::HEART).item(ItemId::HEART);

    for _ in 0..9 {
        s.hero(bat)
            .refresh_hero(true, true)
            .cast_on(Ab::STICKY_NAPALM, arena_east(250))
            .until_cast();
    }
    s.advance(100.ms());
    s.observe(axe)
        .move_speed
        .assert_ratio(315 * 82, 100, "9 stacks R1 slow (-18%)");

    // 10th cast: reaches max_stacks = 10 -> -20% slow = 252.0 MS, Dagon triggers 10*6 = 60 raw (44)!
    s.hero(bat)
        .refresh_hero(true, true)
        .cast_on(Ab::STICKY_NAPALM, arena_east(250))
        .until_cast();
    s.advance(100.ms());
    s.observe(axe).move_speed.assert_eq(fx(252));
    let m10 = s.checkpoint();
    s.hero(bat).use_item_on(ItemId::DAGON, axe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m10, axe)
        .by_ability(Ab::STICKY_NAPALM)
        .assert_eq(axe_l1_magic(60));

    // 11th cast stays capped at 10 stacks (MS still 252.0, Dagon still 44)!
    s.hero(bat)
        .refresh_hero(true, true)
        .cast_on(Ab::STICKY_NAPALM, arena_east(250))
        .until_cast();
    s.advance(100.ms());
    s.observe(axe).move_speed.assert_eq(fx(252));
    let m11 = s.checkpoint();
    s.hero(bat).use_item_on(ItemId::DAGON, axe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m11, axe)
        .by_ability(Ab::STICKY_NAPALM)
        .assert_eq(axe_l1_magic(60));

    // With Aghanim's Shard (`unlimited_stacks = 1`): 11th cast adds stack #11,
    // so 12th cast deals 11 * 24 = 264 raw, and 13th cast deals 12 * 24 = 288 raw!
    let (mut s2, [bat2, axe2]) = bat_passive_vs_axe(7, &[(Ab::STICKY_NAPALM, 4)], 250);
    s2.hero(bat2).shard();
    s2.hero(axe2).item(ItemId::HEART).item(ItemId::HEART);

    for _ in 0..11 {
        s2.hero(bat2)
            .refresh_hero(true, true)
            .cast_on(Ab::STICKY_NAPALM, arena_east(250))
            .until_cast();
    }
    s2.hero(bat2).refresh_hero(true, true);
    let m_s12 = s2.checkpoint();
    s2.hero(bat2)
        .cast_on(Ab::STICKY_NAPALM, arena_east(250))
        .until_cast();
    s2.advance(100.ms());
    s2.observe_damage_since(m_s12, axe2)
        .by_ability(Ab::STICKY_NAPALM)
        .assert_eq(axe_l1_magic(264));

    s2.hero(bat2).refresh_hero(true, true);
    let m_s13 = s2.checkpoint();
    s2.hero(bat2)
        .cast_on(Ab::STICKY_NAPALM, arena_east(250))
        .until_cast();
    s2.advance(100.ms());
    s2.observe_damage_since(m_s13, axe2)
        .by_ability(Ab::STICKY_NAPALM)
        .assert_eq(axe_l1_magic(288));
}

#[test]
fn sticky_napalm_l15l_slow_talent_and_l20r_attack_stacks() {
    // 1. L15L TalentSlot::of::<2>() (`special_bonus_unique_batrider_7`, +2% MS slow/stack):
    //    R4 goes from 8% to 10% per stack -> 2 stacks = -20% on 315 MS Axe = 252.0!
    let (mut s, [bat, axe]) = bat_passive_vs_axe(15, &[(Ab::STICKY_NAPALM, 4)], 250);
    s.hero(bat).talent(TalentSlot::of::<2>());
    s.hero(axe).item(ItemId::HEART);
    s.hero(bat)
        .cast_on(Ab::STICKY_NAPALM, arena_east(250))
        .until_cast();
    s.hero(bat)
        .refresh_hero(true, true)
        .cast_on(Ab::STICKY_NAPALM, arena_east(250))
        .until_cast();
    s.advance(100.ms());
    s.observe(axe).move_speed.assert_eq(fx(252));

    // 2. L20R TalentSlot::of::<5>() (`special_bonus_unique_batrider_6`, +1 Napalm stack on attack):
    //    1st attack applies 1 stack (-8% slow -> 289.8 MS) and triggers 1 stack of Napalm (24 raw -> 18)!
    let (mut s2, [bat2, axe2]) = bat_vs_axe(20, &[(Ab::STICKY_NAPALM, 4)], 250);
    s2.hero(bat2)
        .talent(TalentSlot::of::<5>())
        .item("item_moon_shard");
    s2.hero(axe2).item(ItemId::HEART);
    s2.hero(bat2).break_passives(5.s());
    s2.advance(100.ms());

    let m1 = s2.checkpoint();
    land_one_hit(&mut s2, bat2, axe2);
    s2.observe(axe2).has_effect(Ef::STICKY_NAPALM).assert_true();
    s2.observe(axe2)
        .move_speed
        .assert_ratio(315 * 92, 100, "1 stack applied by L20R attack");
    s2.observe_damage_since(m1, axe2)
        .by_ability(Ab::STICKY_NAPALM)
        .assert_eq(axe_l1_magic(24));
}

#[test]
fn sticky_napalm_l20r_second_attack_triggers_application_and_attack_napalm() {
    // Live Dota 7029: L20R attack applies Sticky Napalm WITH application_damage BEFORE attack
    // damage, so 2nd attack (with 1 existing stack) triggers 1 stack on application_damage (18) + 2
    // stacks on attack (35) = 53!
    let (mut s, [bat, axe]) = bat_vs_axe(20, &[(Ab::STICKY_NAPALM, 4)], 250);
    s.hero(bat)
        .talent(TalentSlot::of::<5>())
        .item("item_moon_shard");
    s.hero(axe).item(ItemId::HEART);
    s.hero(bat).break_passives(5.s());
    s.advance(100.ms());

    // Control: 1st attack applies 1 stack and triggers 18 Napalm damage.
    let m1 = s.checkpoint();
    land_one_hit(&mut s, bat, axe);
    s.observe_damage_since(m1, axe)
        .by_ability(Ab::STICKY_NAPALM)
        .assert_eq(axe_l1_magic(24));

    // 2nd attack: live Dota 7029 deals 18 (application trigger on 1 stack) + 35 (attack trigger on 2 stacks) = 53!
    let m2 = s.checkpoint();
    land_one_hit(&mut s, bat, axe);
    s.observe(axe)
        .move_speed
        .assert_ratio(315 * 84, 100, "2 stacks after 2nd L20R attack");
    s.observe_damage_since(m2, axe)
        .by_ability(Ab::STICKY_NAPALM)
        .assert_eq(axe_l1_magic(24) + axe_l1_magic(48));
}

#[test]
fn sticky_napalm_creep_25pct_penalty_and_spell_amp_mr_algebra() {
    // 1. Lane creep takes 25% of Sticky Napalm application (28 * 25% = 7) and bonus (24 * 25% = 6) damage!
    let (mut s, [bat, _axe]) = bat_passive_vs_axe(7, &[(Ab::STICKY_NAPALM, 4)], 600);
    let creep = s.spawn_demo_melee_creep(bat, Team::Dire, offset(ARENA_WEST, 250, 0));
    s.advance(100.ms());

    let m1 = s.checkpoint();
    s.hero(bat)
        .cast_on(Ab::STICKY_NAPALM, offset(ARENA_WEST, 250, 0))
        .until_cast();
    s.advance(100.ms());
    s.observe(creep).has_effect(Ef::STICKY_NAPALM).assert_true();
    s.observe_damage_since(m1, creep)
        .by_ability(Ab::STICKY_NAPALM_APPLICATION_DAMAGE)
        .assert_eq(7);
    s.observe_damage_since(m1, creep)
        .by_ability(Ab::STICKY_NAPALM)
        .assert_eq(0);

    s.hero(bat).refresh_hero(true, true);
    let m2 = s.checkpoint();
    s.hero(bat)
        .cast_on(Ab::STICKY_NAPALM, offset(ARENA_WEST, 250, 0))
        .until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m2, creep)
        .by_ability(Ab::STICKY_NAPALM_APPLICATION_DAMAGE)
        .assert_eq(7);
    s.observe_damage_since(m2, creep)
        .by_ability(Ab::STICKY_NAPALM)
        .assert_eq(6);

    // 2. Spell Amp (Kaya +10%) & multiplicative Magic Resist (Cloak +20% -> 41.80% MR, keep = 0.582):
    //    2 stacks of R4 Napalm (48 raw) * 1.10 = 52.8 * 0.582 = 30.73 -> 31.
    let (mut s2, [bat2, axe2]) = bat_passive_vs_axe(7, &[(Ab::STICKY_NAPALM, 4)], 250);
    s2.hero(bat2).item("item_kaya").item(ItemId::DAGON);
    s2.hero(axe2).item(ItemId::HEART).item("item_cloak");
    s2.hero(bat2)
        .cast_on(Ab::STICKY_NAPALM, arena_east(250))
        .until_cast();
    s2.hero(bat2)
        .refresh_hero(true, true)
        .cast_on(Ab::STICKY_NAPALM, arena_east(250))
        .until_cast();
    s2.advance(100.ms());

    let m_dag = s2.checkpoint();
    s2.hero(bat2).use_item_on(ItemId::DAGON, axe2).until_cast();
    s2.advance(100.ms());
    s2.observe_damage_since(m_dag, axe2)
        .by_ability(Ab::STICKY_NAPALM)
        .assert_eq(axe_l1_cloak_magic(48 * 11 / 10));
}

#[test]
fn sticky_napalm_excludes_radiance_and_triggers_on_dagon() {
    let (mut s, [bat, axe]) = bat_passive_vs_axe(18, &[(Ab::STICKY_NAPALM, 4)], 250);
    s.hero(axe).item(ItemId::HEART).item(ItemId::HEART);
    s.hero(bat)
        .cast_on(Ab::STICKY_NAPALM, arena_east(250))
        .until_cast();
    s.advance(100.ms());

    // 1. Radiance burn must NOT trigger Sticky Napalm bonus damage.
    s.hero(bat).item("item_radiance");
    let m_rad = s.checkpoint();
    s.advance(1.5.s());
    s.observe_damage_since(m_rad, axe)
        .by_item("item_radiance")
        .assert_in(Interval::data("Radiance burn >= 1 tick", 40..=120));
    s.observe_damage_since(m_rad, axe)
        .by_ability(Ab::STICKY_NAPALM)
        .assert_eq(0);

    // 2. Dagon DOES trigger Sticky Napalm bonus damage (24 raw -> 18).
    s.hero(bat).item(ItemId::DAGON);
    let m_dag = s.checkpoint();
    s.hero(bat).use_item_on(ItemId::DAGON, axe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_dag, axe)
        .by_ability(Ab::STICKY_NAPALM)
        .assert_eq(axe_l1_magic(24));
}

#[test]
fn sticky_napalm_two_batriders_share_first_casters_debuff() {
    // Live Dota 7029: modifier_batrider_sticky_napalm is NOT per-source; b2 casting Napalm adds a
    // stack to b1's debuff (giving b1 2x R4 bonus = 35 and b2 0).
    let (mut s, [b1, axe, b2]) = TestServer::arena([
        Seat::rad(HeroId::BATRIDER)
            .level(18)
            .learn(Ab::STICKY_NAPALM, 4)
            .item(ItemId::DAGON)
            .passive(),
        Seat::dire(HeroId::AXE)
            .east(300)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held(),
        Seat::rad(HeroId::BATRIDER)
            .offset(0, 100)
            .level(18)
            .learn(Ab::STICKY_NAPALM, 1)
            .item(ItemId::DAGON)
            .passive(),
    ])
    .build();

    // Control: both Batriders successfully cast Sticky Napalm on Axe.
    s.hero(b1)
        .cast_on(Ab::STICKY_NAPALM, arena_east(300))
        .until_cast();
    s.observe(axe).has_effect(Ef::STICKY_NAPALM).assert_true();
    s.hero(b2)
        .cast_on(Ab::STICKY_NAPALM, arena_east(300))
        .until_cast();
    s.advance(100.ms());

    // Live Dota 7029: b1 owns the single 2-stack R4 debuff -> 2*24 = 48 raw (35); b2 gets 0!
    let m1 = s.checkpoint();
    s.hero(b1).use_item_on(ItemId::DAGON, axe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m1, axe)
        .by_ability(Ab::STICKY_NAPALM)
        .assert_eq(axe_l1_magic(48));

    let m2 = s.checkpoint();
    s.hero(b2).use_item_on(ItemId::DAGON, axe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m2, axe)
        .by_ability(Ab::STICKY_NAPALM)
        .assert_eq(0);
}

#[test]
fn sticky_napalm_basic_dispel_and_bkb_dormant() {
    // 1. Basic dispel removes Sticky Napalm and restores move speed.
    let (mut s, [bat, axe]) = bat_passive_vs_axe(7, &[(Ab::STICKY_NAPALM, 4)], 250);
    s.hero(bat)
        .cast_on(Ab::STICKY_NAPALM, arena_east(250))
        .until_cast();
    s.advance(100.ms());
    s.observe(axe).has_effect(Ef::STICKY_NAPALM).assert_true();
    s.hero(axe).dispel(false, false);
    s.advance(100.ms());
    s.observe(axe).has_effect(Ef::STICKY_NAPALM).assert_false();
    s.observe(axe).move_speed.assert_eq(fx(315));

    // 2. BKB (Debuff Immunity): Sticky Napalm slow is blocked while BKB is active.
    s.hero(axe).item("item_black_king_bar");
    s.hero(bat).refresh_hero(true, true);
    s.hero(axe).use_item("item_black_king_bar").until_cast();
    s.hero(bat)
        .cast_on(Ab::STICKY_NAPALM, arena_east(250))
        .until_cast();
    s.advance(100.ms());
    s.observe(axe).move_speed.assert_eq(fx(315));
}

#[test]
fn sticky_napalm_snapshots_rank_on_existing_stacks_when_leveled_up() {
    // Live Dota 7029: 1 stack applied at R1 (6 raw -> 5) keeps R1 damage after Batrider levels Q to
    // R4!
    let (mut s, [bat, axe]) = bat_passive_vs_axe(7, &[(Ab::STICKY_NAPALM, 1)], 250);
    s.hero(bat).item(ItemId::DAGON);
    s.hero(axe).item(ItemId::HEART).item(ItemId::HEART);
    s.hero(bat)
        .cast_on(Ab::STICKY_NAPALM, arena_east(250))
        .until_cast();
    s.advance(100.ms());

    // Control: R1 stack before level-up triggers 6 raw (5).
    let m_before = s.checkpoint();
    s.hero(bat).use_item_on(ItemId::DAGON, axe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_before, axe)
        .by_ability(Ab::STICKY_NAPALM)
        .assert_eq(axe_l1_magic(6));

    // Level Q from R1 -> R4: existing stack still triggers R1 (5) in live Dota 7029!
    s.hero(bat)
        .learn(Ab::STICKY_NAPALM, 3)
        .refresh_hero(true, true);
    let m_after = s.checkpoint();
    s.hero(bat).use_item_on(ItemId::DAGON, axe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_after, axe)
        .by_ability(Ab::STICKY_NAPALM)
        .assert_eq(axe_l1_magic(6));
}

#[test]
fn sticky_napalm_status_resistance_does_not_shorten_duration() {
    // Live Dota 7029: Sange & Yasha (16% SR) does NOT shorten Sticky Napalm's 7.0s duration (active at 6.3s, gone at 7.3s).
    let (mut s, [bat, axe]) = bat_passive_vs_axe(7, &[(Ab::STICKY_NAPALM, 4)], 250);
    s.hero(axe).item("item_sange_and_yasha");
    // Control: Napalm applied and active at 5.0s in both engines.
    s.hero(bat)
        .cast_on(Ab::STICKY_NAPALM, arena_east(250))
        .until_cast();
    s.advance(5.0.s());
    s.observe(axe).has_effect(Ef::STICKY_NAPALM).assert_true();

    // At 6.3s: still active in live Dota 7029 (full 7.0s duration), expires after 7.3s!
    s.advance(1.3.s());
    s.observe(axe).has_effect(Ef::STICKY_NAPALM).assert_true();
    s.advance(1.0.s());
    s.observe(axe).has_effect(Ef::STICKY_NAPALM).assert_false();
}

fn arena<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).passive().build()
}

/// How far from due east a hero faces, in whole degrees.
fn degrees_from_east(s: &TestServer, seat: SeatHandle) -> u32 {
    let brads = u32::from(s.view(seat).facing.brads);
    (brads.min(65_536 - brads) * 360 + 32_768) / 65_536
}

/// Live: under Sticky Napalm of rank 4 Axe turned 11.5 degrees a tick, 21.6 without it. The 55%
/// slow takes his turn rate from 0.6 to 0.27, and a rate of 0.27 turns 53% as far as 0.6 does.
#[test]
#[ignore = "pv3 RED: a turn rate slow cuts the degrees a unit turns, not its turn rate"]
fn sticky_napalm_slows_the_turn_rate_before_the_turn_speed_curve() {
    let (mut s, [bat, foe]) = arena([
        Seat::rad(HeroId::BATRIDER)
            .level(7)
            .learn(Ab::STICKY_NAPALM, 4),
        Seat::dire(HeroId::AXE).east(300).item("item_heart"),
    ]);
    // What he turns in three ticks, once he is under way.
    let turned = |s: &mut TestServer| {
        s.hero(foe).at(arena_east(300)).face_toward(arena_east(900));
        s.advance(700.ms());
        s.hero(foe).move_to(ARENA_WEST);
        s.advance(67.ms());
        let start = degrees_from_east(s, foe);
        s.advance(100.ms());
        degrees_from_east(s, foe) - start
    };
    // Control: three ticks at 21.6 degrees.
    let bare = turned(&mut s);
    assert!((64..=66).contains(&bare), "bare turn of {bare} degrees");
    s.hero(bat)
        .cast_on(Ab::STICKY_NAPALM, arena_east(300))
        .until_effect(foe, Ef::STICKY_NAPALM);
    let slowed = turned(&mut s);
    assert!(
        (33..=35).contains(&slowed),
        "three ticks at 11.2 to 11.5 degrees, got {slowed}"
    );
}

/// Live: Urn of Shadows, Spirit Vessel and the Essence Distiller made of it burn a coated Axe
/// without waking Sticky Napalm; the tooltip names the first two.
#[test]
#[ignore = "pv3 RED: Sticky Napalm answers the damage of Essence Distiller"]
fn sticky_napalm_ignores_essence_distiller() {
    let (mut s, [batrider, foe, victim]) = arena([
        Seat::rad(HeroId::BATRIDER)
            .level(25)
            .learn(Ab::STICKY_NAPALM, 4)
            .item("item_essence_distiller"),
        Seat::dire(HeroId::AXE)
            .east(300)
            .level(25)
            .item("item_heart"),
        Seat::dire(HeroId::SVEN).offset(-400, 400),
    ]);
    s.hero(victim).set_vitals(Some(10), None);
    s.hero(batrider).hit(victim, 200, DamageKind::Pure);
    s.wait_death(victim);
    s.advance(100.ms());
    s.hero(batrider)
        .cast_on(Ab::STICKY_NAPALM, arena_east(300))
        .until_cast();
    s.advance(200.ms());
    let mark = s.checkpoint();
    s.hero(batrider)
        .use_item_on("item_essence_distiller", foe)
        .until_cast();
    s.advance(2.5.s());
    s.observe_damage_since(mark, foe)
        .by_item("item_essence_distiller")
        .assert_gt(0);
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::STICKY_NAPALM)
        .assert_eq(0);
}
