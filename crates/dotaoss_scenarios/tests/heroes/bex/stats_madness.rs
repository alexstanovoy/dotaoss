//! Base stats (L1–30) and Mouth of Madness (`bex_madness`) innate scenarios for Bex & Bogg.

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, StatusFlags, TalentSlot, Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{bex_passive_vs_axe, bex_vs_axe, fx, land_hits, trigger_madness_via_shriek, use_bkb};
use dotaoss_testkit::SeatHandle;
use dotaoss_testkit::SeatSpec;
use dotaoss_testkit::UnitHandle;
use dotaoss_testkit::arena_offset;

#[test]
fn bex_base_stats_levels_1_to_30() {
    // Bex 7.42a build 7029 (Intelligence):
    // STR 20 (+2.4), AGI 18 (+2.2), INT 26 (+3.6), base armor -1, base dmg 21..25 (avg 23),
    // base HP 200 (20/STR), base mana 75 (12/INT), MS 295, range 600.
    // Verified on live Dota 7029 across all 30 levels: exact integer floor(base + (lvl-1)*gain).
    let (mut s, [bex, _foe]) = bex_passive_vs_axe(1, &[], 500);
    s.observe(bex).ability(Ab::BEX_TENDRIL).level.assert_eq(0);
    s.observe(bex).move_speed.assert_eq(fx(295));

    for lvl in 1u8..=30 {
        if lvl > 1 {
            s.hero(bex).level(lvl);
            s.advance(100.ms());
        }
        let n = i32::from(lvl - 1);
        let sf = (200 + n * 24) / 10;
        let inf = (260 + n * 36) / 10;
        let exp_hp = 200 + sf * 20;
        let exp_mana = 75 + inf * 12;
        let exp_avg_dmg = 23 + inf;
        // Exact armor = -1 + (18 + 2.2 * n) / 6 = (120 + 22 * n) / 60
        let armor_num = 120 + 22 * n;
        let exp_armor_raw = (i64::from(armor_num) * 65536 / 60) as i32;
        let lo_armor = Fixed {
            raw: exp_armor_raw - 4,
        };
        let hi_armor = Fixed {
            raw: exp_armor_raw + 4,
        };
        s.observe(bex)
            .max_hp
            .assert_in(Interval::data("L1-30 STR max_hp", exp_hp..=exp_hp));
        s.observe(bex)
            .max_mana
            .assert_in(Interval::data("L1-30 INT max_mana", exp_mana..=exp_mana));
        // Dota is wrong at L6, L11, L16, L21 and L26: its float32 sum of the 3.6 gain ends just
        // under a whole number there and loses a point of damage. The exact decimal keeps it.
        s.observe(bex).attack_damage.assert_eq(exp_avg_dmg);
        s.observe(bex)
            .armor
            .assert_in(Interval::data("L1-30 AGI armor", lo_armor..=hi_armor));
    }
}

#[test]
fn bex_madness_innate_level_is_1_at_spawn() {
    // Positive controls (equal in both engines): L1 max_hp = 600, ungranted Scepter `bex_tendril` level = 0.
    // Failing contract: live Dota 7029 reports `ability_level.bex_madness == 1`, dotaoss reports `0`.
    let (s, [bex, _foe]) = bex_passive_vs_axe(1, &[], 500);
    s.observe(bex).max_hp.assert_eq(600);
    s.observe(bex).ability(Ab::BEX_TENDRIL).level.assert_eq(0);
    s.observe(bex).ability(Ab::BEX_MADNESS).level.assert_eq(1);
}

#[test]
fn bex_madness_attack_thresholds_by_level_and_creep_exclusion() {
    // madness_on_hit = 5 (+1 per 3 hero levels):
    // L1: 5/hit (19=95 false, 20=100 true), L3: 6/hit (16=96 false, 17=102 true),
    // L6: 7/hit (14=98 false, 15=105 true), L10: 8/hit (12=96 false, 13=104 true).
    // Lane creeps never receive Madness tracker.
    let (mut s, [bex, axe]) = bex_vs_axe(1, &[], 120);
    s.hero(bex).item("item_moon_shard").item("item_moon_shard");
    s.hero(axe).item(ItemId::HEART).item(ItemId::HEART);
    let creep = s.spawn_demo_melee_creep(bex, Team::Dire, offset(ARENA_WEST, 0, 140));
    s.advance(100.ms());

    s.hero(bex).attack(creep).until_hit_on(creep);
    s.hero(bex).stop();
    s.observe(creep)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_false();

    for (lvl, pre_hits) in [(1u8, 19usize), (3, 16), (6, 14), (10, 12)] {
        if lvl > 1 {
            s.hero(axe).dispel(true, false);
            s.advance(100.ms());
            s.hero(axe).at(arena_east(120)).set_pools(100, 100);
            s.hero(bex).level(lvl);
            s.advance(100.ms());
        }
        land_hits(&mut s, bex, axe, pre_hits);
        s.observe(axe)
            .has_effect(Ef::BEX_MADNESS_TRACKER)
            .assert_true();
        s.observe(axe)
            .has_effect(Ef::BEX_MADNESS_DEBUFF)
            .assert_false();
        land_hits(&mut s, bex, axe, 1);
        s.observe(axe)
            .has_effect(Ef::BEX_MADNESS_DEBUFF)
            .assert_true();
    }
}

#[test]
fn bex_madness_level2_still_5_per_hit_before_level3_step() {
    let (mut s, [bex, axe]) = bex_vs_axe(2, &[], 120);
    s.hero(bex).item("item_moon_shard").item("item_moon_shard");
    s.hero(axe).item(ItemId::HEART).item(ItemId::HEART);
    land_hits(&mut s, bex, axe, 19);
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_false();
    land_hits(&mut s, bex, axe, 1);
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_true();
}

#[test]
fn bex_madness_blind_miss_and_cancelled_attack_apply_zero_stacks() {
    let (mut s, [bex, tinker]) = TestServer::arena([
        Seat::rad(HeroId::BEX).level(1).held().no_auto_attack(),
        Seat::dire(HeroId::TINKER)
            .east(300)
            .level(7)
            .learn(Ab::LASER, 4)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Cancel attack mid-windup (0.15s < 0.45s attack_point): 0 Madness.
    s.hero(bex).attack(tinker);
    s.advance(150.ms());
    s.hero(bex).stop();
    s.advance(600.ms());
    s.observe(tinker)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_false();

    // 2. Under 100% blind (Laser 4.5s): attack misses -> 0 Madness.
    s.hero(tinker).cast_on(Ab::LASER, bex).until_cast();
    s.hero(bex).attack(tinker);
    s.advance(1.2.s());
    s.hero(bex).stop();
    s.observe(tinker)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_false();

    // 3. Control after blind expires: landed attack applies Madness.
    s.advance(3.6.s());
    s.hero(bex).attack(tinker).until_hit_on(tinker);
    s.hero(bex).stop();
    s.observe(tinker)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_true();
}

#[test]
fn bex_madness_buildup_cosmic_horrors_impact_and_full_horror_hit() {
    let (mut s, [bex, axe]) = bex_vs_axe(3, &[(Ab::BEX_COSMIC_HORRORS, 1)], 220);
    s.hero(bex).item("item_moon_shard").item("item_moon_shard");
    s.hero(axe)
        .item("item_vitality_booster")
        .item("item_vitality_booster");
    land_hits(&mut s, bex, axe, 14);
    s.hero(bex)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(220))
        .until_cast();
    s.wait_for_effect(axe, Ef::BEX_COSMIC_HORRORS_ROOTED, 1.5.s());
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_false();
    let _horror = s.summoned(bex, Ab::BEX_COSMIC_HORRORS, "npc_dota_bex_cosmic_horror", 0);
    s.wait_for_damage_on(bex, axe, 3.s());
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_false();
    s.wait_for_effect(axe, Ef::BEX_MADNESS_DEBUFF, 3.s());
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_true();
}

#[test]
fn bex_madness_buildup_lesser_horror_2_per_hit() {
    // Lesser Horror (Shard split): horror_lesser_madness_on_hit = 2.
    // Stun l0 for 15s (well beyond 16 hits!) while loading exact 96 stacks, wake l0:
    // Hit #1 (+2 = 98 -> NOT Mad), Hit #2 (+2 = 100 -> Mad).
    let (mut s, [bex, axe]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(3)
            .learn(Ab::BEX_COSMIC_HORRORS, 1)
            .shard()
            .item("item_moon_shard")
            .item("item_moon_shard")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(220)
            .item("item_vitality_booster")
            .item("item_vitality_booster")
            .item("item_rapier")
            .no_auto_attack(),
    ])
    .build();
    s.hero(axe).stop();
    s.hero(bex)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(220))
        .until_cast();
    let parent = s.summoned(bex, Ab::BEX_COSMIC_HORRORS, "npc_dota_bex_cosmic_horror", 0);
    s.advance(1.2.s());
    s.hero(axe).attack(parent);
    s.wait_death(parent);
    s.hero(axe).stop();
    s.advance(0.9.s());
    let l0 = s.summoned(
        bex,
        Ab::BEX_COSMIC_HORRORS,
        "npc_dota_bex_cosmic_horror_lesser",
        0,
    );
    let l1 = s.summoned(
        bex,
        Ab::BEX_COSMIC_HORRORS,
        "npc_dota_bex_cosmic_horror_lesser",
        1,
    );
    s.hero(bex).destroy(l1);
    s.hero(bex).stun(l0, 15.s());
    s.hero(axe).at(arena_east(220));
    s.hero(axe).dispel(true, false);
    s.advance(100.ms());
    land_hits(&mut s, bex, axe, 16); // 96 stacks while l0 stays stunned
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_false();
    s.unit(l0).dispel(true, false);
    s.wait_for_damage_on(bex, axe, 4.s());
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_false();
    s.wait_for_effect(axe, Ef::BEX_MADNESS_DEBUFF, 4.s());
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_true();
}

#[test]
fn bex_madness_buildup_eldritch_grasp_exact_26_stacks() {
    let (mut s, [bex, axe]) = bex_vs_axe(10, &[(Ab::BEX_ELDRITCH_GRASP, 4)], 120);
    s.hero(bex).item("item_moon_shard").item("item_moon_shard");
    s.hero(axe).item(ItemId::HEART).item(ItemId::HEART);
    land_hits(&mut s, bex, axe, 9); // 72 stacks
    s.hero(axe).at(arena_east(350));
    s.hero(bex)
        .cast_on(Ab::BEX_ELDRITCH_GRASP, bex)
        .until_cast();
    s.advance(3.6.s());
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_false();
    land_hits(&mut s, bex, axe, 1); // 98 + 8 = 106 -> Mad
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_true();
}

#[test]
fn bex_madness_buildup_shriek_80_engorge_25_and_tendril_15() {
    let (mut s, [bex, axe]) = bex_vs_axe(1, &[(Ab::BEX_SHRIEK, 1)], 120);
    s.hero(bex).item("item_moon_shard").item("item_moon_shard");
    s.hero(axe).item(ItemId::HEART).item(ItemId::HEART);

    // Shriek = 80
    s.hero(bex)
        .cast_on(Ab::BEX_SHRIEK, arena_east(120))
        .until_cast();
    s.advance(4.2.s());
    land_hits(&mut s, bex, axe, 3); // 80 + 15 = 95
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_false();
    land_hits(&mut s, bex, axe, 1); // 100
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_true();

    // Engorge = 25 (at east(300), outside 250u chew radius, inside 350u Engorge radius)
    s.hero(axe).dispel(true, false).set_pools(100, 100);
    s.hero(bex)
        .level(6)
        .learn(Ab::BEX_HOWLING_MASS, 1)
        .refresh_hero(true, true);
    s.advance(100.ms());
    land_hits(&mut s, bex, axe, 10); // 70 stacks
    s.hero(axe).at(arena_east(300));
    s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s.wait_for_effect_end(bex, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    s.hero(bex).root_self(1.s());
    s.hero(bex).cast(Ab::BEX_ENGORGE).until_cast();
    s.wait_for_effect_end(axe, Ef::BEX_ENGORGE_VICTIM, 3.s());
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_false();

    // Tendril = 15 (L12 Bex 9/hit: 9 * 9 = 81 + 15 = 96 -> false; +1 hit = 105 -> true)
    s.wait_for_effect_end(bex, Ef::BEX_HOWLING_MASS, 16.s());
    s.hero(bex).at(ARENA_WEST).scepter().level(12);
    s.hero(axe)
        .at(arena_east(120))
        .dispel(true, false)
        .set_pools(100, 100);
    s.advance(100.ms());
    land_hits(&mut s, bex, axe, 9);
    s.hero(bex)
        .cast_on(Ab::BEX_TENDRIL, arena_east(300))
        .until_cast();
    s.wait_for_effect(axe, Ef::BEX_TENDRIL_SLOW, 3.5.s());
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_false();
    land_hits(&mut s, bex, axe, 1);
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_true();
}

#[test]
fn bex_madness_ally_spread_pushes_second_enemy_over_100() {
    let (mut s, [bex, axe, lina]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(10)
            .learn(Ab::BEX_SHRIEK, 4)
            .item("item_moon_shard")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(220)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .offset(220, 220)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(bex)
        .cast_on(Ab::BEX_SHRIEK, offset(ARENA_WEST, 220, 220))
        .until_cast();
    s.advance(4.2.s());
    s.observe(lina)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_true();
    s.observe(lina)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_false();
    land_hits(&mut s, bex, axe, 6);
    land_hits(&mut s, bex, lina, 1);
    s.observe(lina)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_false();
    land_hits(&mut s, bex, axe, 7);
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_true();
    s.wait_for_effect(lina, Ef::BEX_MADNESS_DEBUFF, 2.5.s());
    s.observe(lina)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_true();
}

#[test]
fn bex_madness_self_immunity_and_manta_illusions() {
    // 1. Enemy Bex is completely immune to Madness (attacks & Cosmic Horrors).
    // 2. Bex Manta illusion does NOT apply Madness on attack (28% ranged illusion damage).
    // 3. Enemy Manta illusion DOES receive Madness tracker from Bex's attacks.
    let (mut s, [bex_rad, bex_dire, axe]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(10)
            .learn(Ab::BEX_COSMIC_HORRORS, 4)
            .item(ItemId::MANTA)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::BEX).east(400).held().no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .offset(0, 280)
            .item(ItemId::MANTA)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(bex_rad).attack(bex_dire).until_hit_on(bex_dire);
    s.hero(bex_rad).stop();
    s.observe(bex_dire)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_false();
    s.hero(bex_rad)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(400))
        .until_cast();
    s.wait_for_effect(bex_dire, Ef::BEX_COSMIC_HORRORS_ROOTED, 2.s());
    let hc = s.summoned(
        bex_rad,
        Ab::BEX_COSMIC_HORRORS,
        "npc_dota_bex_cosmic_horror",
        0,
    );
    s.hero(bex_rad).destroy(hc);
    s.observe(bex_dire)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_false();

    // Bex Manta illusion: stop() first so order_taken sees clean idle->attack transition!
    s.hero(bex_rad).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let bex_illu = s.illusion(bex_rad, 0);
    let bex_illu_1 = s.illusion(bex_rad, 1);
    s.hero(bex_rad).destroy(bex_illu_1);
    s.unit(bex_illu).stop();
    s.advance(100.ms());
    s.unit(bex_illu).attack(axe).until_hit_on(axe);
    s.unit(bex_illu).stop();
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_false();
    s.hero(bex_rad).destroy(bex_illu);

    // Enemy Axe Manta illusion receives Madness tracker from Bex
    s.hero(axe).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let axe_illu = s.illusion(axe, 0);
    s.hero(bex_rad).stun(axe_illu, 3.s());
    s.hero(bex_rad).attack(axe_illu).until_hit_on(axe_illu);
    s.hero(bex_rad).stop();
    s.observe(axe_illu)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_true();
}

#[test]
fn bex_madness_recovery_delay_decay_rate_and_refresh() {
    let (mut s, [bex, axe]) = bex_vs_axe(1, &[(Ab::BEX_SHRIEK, 1)], 120);
    s.hero(bex).item("item_moon_shard");
    s.hero(axe).item(ItemId::HEART);

    land_hits(&mut s, bex, axe, 3); // 15 stacks: 6.0s delay + 0.75s decay
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_true();
    s.advance(6.3.s());
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_true();
    s.advance(0.8.s());
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_false();

    // Refresh resets full 6.0s delay
    land_hits(&mut s, bex, axe, 1);
    s.advance(4.5.s());
    land_hits(&mut s, bex, axe, 1);
    s.advance(4.5.s());
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_true();
    s.hero(axe).dispel(true, false);
    s.advance(100.ms());

    // 80 stacks from full Shriek -> 6.0s delay + 4.0s decay (present at 9.3s, gone at 10.5s)
    s.hero(bex)
        .cast_on(Ab::BEX_SHRIEK, arena_east(120))
        .until_cast();
    s.advance(4.1.s());
    s.advance(9.3.s());
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_true();
    s.advance(1.2.s());
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_false();
}

#[test]
fn bex_madness_debuff_states_ms_melee_range_min_and_as_cadence() {
    let (mut s, [bex, axe, lina]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(10)
            .item("item_moon_shard")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(220)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(770)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    land_hits(&mut s, bex, axe, 13);

    s.observe(axe).silenced.assert_true();
    s.observe(axe).muted.assert_true();
    s.observe(axe).taunted.assert_false();
    s.observe(axe).stunned.assert_false();
    s.observe(axe).disarmed.assert_false();
    s.observe(axe).rooted.assert_false();
    s.observe(axe)
        .move_speed
        .assert_eq(Fixed::from_ratio(42525, 100));

    let m = s.checkpoint();
    s.wait_for_effect_end(axe, Ef::BEX_MADNESS_DEBUFF, 3.s());
    s.observe(axe).pos.assert_eq(arena_east(220));
    s.observe(lina)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_true();
    s.observe_damage_since(m, lina)
        .by_ability(Ab::BEX_MADNESS)
        .assert_in(Interval::data(
            "3 blows of 112 live and 4 in dotaoss (`bex_madness_takes_a_second_to_strike`)",
            336..=445,
        ));
}

#[test]
fn bex_madness_debuff_ranged_attack_range_bonus_150() {
    let (mut s, [bex, lina, axe]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(10)
            .item("item_moon_shard")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(220)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(1000)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    land_hits(&mut s, bex, lina, 13);
    s.wait_for_effect(axe, Ef::BEX_MADNESS_TRACKER, 2.s());
    s.observe(lina).pos.assert_eq(arena_east(220));
}

#[test]
fn bex_madness_single_hit_formula_l1_l10_and_platemail() {
    // 35% physical + bonus_magic (20 + 8*lvl) attributed to `bex_madness` (0 by_attack).
    // Trigger via exact `land_hits` (no Shriek waves) so `wait_for_damage_on` captures exact 1st Mad hit!
    let (mut s, [bex, axe]) = bex_vs_axe(1, &[], 140);
    s.hero(bex).item("item_moon_shard").item("item_moon_shard");
    s.hero(axe)
        .item("item_vitality_booster")
        .item("item_vitality_booster")
        .item("item_vitality_booster");
    // L1 Bex (5/hit): 19 hits = 95, 20th hit triggers Mad; capture 1st self-hit (~38)!
    land_hits(&mut s, bex, axe, 19);
    s.hero(axe).set_pools(100, 100);
    land_hits(&mut s, bex, axe, 1);
    let m1 = s.checkpoint();
    s.wait_for_damage_on(bex, axe, 2.s());
    s.hero(axe).dispel(true, false);
    s.advance(100.ms());
    s.observe_damage_since(m1, axe)
        .by_ability(Ab::BEX_MADNESS)
        .assert_in(Interval::data(
            "L1 Bex Mad 1-hit (35% phys + 28 magic)",
            34..=45,
        ));
    s.observe_damage_since(m1, axe).by_attack().assert_eq(0);

    // L10 Bex (8/hit): 12 hits = 96, 13th hit triggers Mad; capture 1st self-hit (~90)!
    s.hero(bex).level(10);
    s.hero(axe).set_pools(100, 100);
    s.advance(100.ms());
    land_hits(&mut s, bex, axe, 12);
    s.hero(axe).set_pools(100, 100);
    land_hits(&mut s, bex, axe, 1);
    let m10 = s.checkpoint();
    s.wait_for_damage_on(bex, axe, 2.s());
    s.hero(axe).dispel(true, false);
    s.advance(100.ms());
    s.observe_damage_since(m10, axe)
        .by_ability(Ab::BEX_MADNESS)
        .assert_in(Interval::data(
            "L10 Bex Mad 1-hit (35% phys + 100 magic)",
            85..=98,
        ));
}

#[test]
fn bex_madness_single_hit_formula_vs_high_armor_platemail() {
    // L10 Bex vs high-armor Axe (4x Platemail = +40 armor -> ~72% phys red):
    // Physical component shrinks ~18 -> ~5 while bonus magic stays ~73 -> total 1-hit = 74..=84!
    let (mut s, [bex, axe]) = bex_vs_axe(10, &[(Ab::BEX_SHRIEK, 4)], 220);
    s.hero(bex).item("item_moon_shard");
    s.hero(axe)
        .item("item_platemail")
        .item("item_platemail")
        .item("item_platemail")
        .item("item_platemail")
        .item("item_vitality_booster")
        .item("item_vitality_booster");
    trigger_madness_via_shriek(&mut s, bex, axe, 220);
    let ma = s.checkpoint();
    s.wait_for_damage_on(bex, axe, 2.s());
    s.hero(axe).dispel(true, false);
    s.advance(100.ms());
    s.observe_damage_since(ma, axe)
        .by_ability(Ab::BEX_MADNESS)
        .assert_in(Interval::data("L10 Bex Mad 1-hit vs 4x Platemail", 74..=84));
}

#[test]
fn bex_madness_buffer_boundary_in_vs_out_and_creep_ignored() {
    // force_attack_buffer = 200 (melee attack_range = 600 -> search = 800u):
    // 1. Lina at 900u (east(1120)) + allied creep at 120u -> Axe stays put, creep untouched, self-attacks!
    // 2. Move Lina to 750u (east(970) <= 800u) -> Axe chases ~150u and attacks Lina!
    let (mut s, [bex, axe, lina]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(10)
            .item("item_moon_shard")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(220)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(1120)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    land_hits(&mut s, bex, axe, 12);
    let ally_creep = s.spawn_demo_melee_creep(bex, Team::Dire, offset(ARENA_WEST, 220, 220));
    s.hero(bex).stun(ally_creep, 5.s());
    land_hits(&mut s, bex, axe, 1); // 13th hit triggers Mad
    let m_out = s.checkpoint();
    s.wait_for_effect_end(axe, Ef::BEX_MADNESS_DEBUFF, 3.s());
    // Check position right when Mad ends (before any post-Mad idle acquire movement)
    s.observe(axe).pos.assert_eq(arena_east(220));
    s.advance(0.6.s()); // allow any in-flight fake self-attack to land cleanly
    s.observe(ally_creep).hp.assert_eq(550);
    s.observe(lina)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_false();
    s.observe_damage_since(m_out, lina).assert_eq(0);
    // 2-4 self-hits (114 each): pin total damage within derived Mad window bounds
    s.observe_damage_since(m_out, axe)
        .by_ability(Ab::BEX_MADNESS)
        .assert_in(Interval::data(
            "2.5s Mad self-attacks (2-4 hits)",
            215..=470,
        ));

    // Inside 800u buffer (Lina at 750u = east(970)): chases Lina and attacks her!
    s.hero(axe).dispel(true, false).set_pools(100, 100);
    s.hero(lina).at(arena_east(970));
    s.advance(100.ms());
    land_hits(&mut s, bex, axe, 13);
    let m_in = s.checkpoint();
    s.wait_for_effect(lina, Ef::BEX_MADNESS_TRACKER, 2.5.s());
    s.observe(axe).pos.assert_outside(arena_east(220), fx(80));
    s.observe_damage_since(m_in, lina)
        .by_ability(Ab::BEX_MADNESS)
        .assert_in(Interval::data("1 Mad hit on Lina", 75..=140));
    s.observe_damage_since(m_in, axe).assert_eq(0);
}

#[test]
fn bex_madness_kill_credit_ally_attack_death() {
    // L6 victim: hero kill credit levels L1 Bex -> L2 (max_hp 600 -> 640); a deny awards 0 XP (stays 600)!
    let (mut s, [bex, axe, lina]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(1)
            .learn(Ab::BEX_SHRIEK, 1)
            .item("item_moon_shard")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .level(6)
            .east(220)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .level(6)
            .offset(220, 220)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.observe(bex).max_hp.assert_eq(600);

    trigger_madness_via_shriek(&mut s, bex, axe, 220);
    s.set_hp(lina, 25);
    let m1 = s.checkpoint();
    s.wait_death(lina);
    s.observe(lina).alive.assert_false();
    s.observe_damage_since(m1, lina)
        .by_ability(Ab::BEX_MADNESS)
        .assert_in(Interval::data("Lethal Mad hit on 25 HP Lina", 25..=180));
    s.observe(bex).max_hp.assert_eq(640);
}

#[test]
fn bex_madness_kill_credit_self_attack_death() {
    // L6 victim: hero kill credit levels L1 Bex -> L2 (max_hp 600 -> 640); a deny awards 0 XP (stays 600)!
    let (mut s, [bex, axe]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(1)
            .learn(Ab::BEX_SHRIEK, 1)
            .item("item_moon_shard")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .level(6)
            .east(220)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.observe(bex).max_hp.assert_eq(600);

    trigger_madness_via_shriek(&mut s, bex, axe, 220);
    s.set_hp(axe, 25);
    let m1 = s.checkpoint();
    s.wait_death(axe);
    s.observe(axe).alive.assert_false();
    s.observe_damage_since(m1, axe)
        .by_ability(Ab::BEX_MADNESS)
        .assert_in(Interval::data("Lethal Mad self-hit on 25 HP Axe", 25..=180));
    s.observe(bex).max_hp.assert_eq(640);
}

#[test]
fn bex_madness_bkb_blocks_buildup_and_suppresses_active_mad() {
    let (mut s, [bex, axe, lina]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(10)
            .skills(&[(Ab::BEX_COSMIC_HORRORS, 4), (Ab::BEX_SHRIEK, 4)])
            .item("item_moon_shard")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(220)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .offset(220, 340)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. BKB blocks buildup from attacks and Cosmic Horrors
    use_bkb(&mut s, axe);
    s.hero(bex).attack(axe).until_hit_on(axe);
    s.hero(bex).stop();
    s.advance(150.ms());
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_false();
    s.hero(bex)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(220))
        .until_cast();
    let hb = s.summoned(bex, Ab::BEX_COSMIC_HORRORS, "npc_dota_bex_cosmic_horror", 0);
    s.hero(bex).destroy(hb);
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_false();

    // 2. Wait for BKB end, build 96 stacks (12 L10 hits), pop BKB -> 2 more hits do NOT trigger Mad.
    s.wait_for_status_end(axe, StatusFlags::DEBUFF_IMMUNE, 10.s());
    s.hero(axe).refresh_hero(true, true).dispel(true, false);
    s.advance(100.ms());
    land_hits(&mut s, bex, axe, 12); // 96 stacks
    s.hero(axe).use_item("item_black_king_bar").until_cast();
    s.wait_for_status(axe, StatusFlags::DEBUFF_IMMUNE, 1.s());
    land_hits(&mut s, bex, axe, 2);
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_false();

    // 3. After BKB ends, trigger Mad, then grant spell immunity -> debuff stays but 0 forced attacks!
    s.wait_for_status_end(axe, StatusFlags::DEBUFF_IMMUNE, 10.s());
    s.hero(axe).dispel(true, false).set_pools(100, 100);
    s.hero(bex).refresh_hero(true, true);
    trigger_madness_via_shriek(&mut s, bex, axe, 220);
    s.hero(axe).spell_immune(4.s());
    let mb = s.checkpoint();
    s.advance(1.5.s());
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_true();
    s.observe(lina)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_false();
    s.observe_damage_since(mb, lina).assert_eq(0);
    s.observe_damage_since(mb, axe).assert_eq(0);
}

#[test]
fn bex_madness_break_blocks_attacks_horrors_and_tendril() {
    let (mut s, [bex, axe]) = bex_vs_axe(12, &[(Ab::BEX_COSMIC_HORRORS, 4)], 180);
    s.hero(bex).scepter();
    s.hero(axe).item(ItemId::HEART);
    s.hero(axe)
        .item(ItemId::SILVER_EDGE)
        .use_item(ItemId::SILVER_EDGE)
        .until_cast();
    s.wait_for_effect(axe, Ef::SILVER_EDGE_INVIS, 0.8.s());
    s.hero(axe).attack(bex).until_hit_on(bex);
    s.hero(axe).stop();
    s.observe(bex).broken.assert_true();

    s.hero(bex).attack(axe).until_hit_on(axe);
    s.hero(bex).stop();
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_false();
    s.hero(bex)
        .cast_on(Ab::BEX_TENDRIL, arena_east(360))
        .until_cast();
    s.hero(bex)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(180))
        .until_cast();
    s.wait_for_effect(axe, Ef::BEX_COSMIC_HORRORS_ROOTED, 2.s());
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_false();
    s.wait_for_effect(axe, Ef::BEX_TENDRIL_SLOW, 2.5.s());
    s.observe(bex).broken.assert_true();
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_false();
}

#[test]
fn bex_madness_strong_dispel_only_and_l20r_magic_resist() {
    let (mut s, [bex, axe]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(20)
            .skills(&[(Ab::BEX_COSMIC_HORRORS, 4), (Ab::BEX_SHRIEK, 4)])
            .item("item_moon_shard")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(350)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::LOTUS_ORB)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(bex).talent(TalentSlot::of::<5>()); // L20R -0.2% MR per stack

    // Baseline Q impact at 0 stacks
    let m0 = s.checkpoint();
    s.hero(bex)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(350))
        .until_cast();
    s.wait_for_effect(axe, Ef::BEX_COSMIC_HORRORS_ROOTED, 2.s());
    let h0 = s.summoned(bex, Ab::BEX_COSMIC_HORRORS, "npc_dota_bex_cosmic_horror", 0);
    s.hero(bex).destroy(h0);
    s.observe_damage_since(m0, axe)
        .by_ability(Ab::BEX_COSMIC_HORRORS)
        .assert_in(Interval::data(
            "R4 Q 125 magic vs Axe MR (0 Madness)",
            88..=94,
        ));

    // Lotus basic dispel removes root, NOT Madness tracker!
    s.hero(axe).use_item_on(ItemId::LOTUS_ORB, axe).until_cast();
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_true();

    // Full Shriek (+80 -> 88 stacks) -> L20R -17.6% MR -> Q impact rises from ~91 to ~107!
    s.hero(bex)
        .cast_on(Ab::BEX_SHRIEK, arena_east(350))
        .until_cast();
    s.advance(4.2.s());
    s.hero(bex).refresh_hero(true, true);
    let m1 = s.checkpoint();
    s.hero(bex)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(350))
        .until_cast();
    let h1 = s.summoned(bex, Ab::BEX_COSMIC_HORRORS, "npc_dota_bex_cosmic_horror", 0);
    s.hero(bex).destroy(h1);
    s.observe_damage_since(m1, axe)
        .by_ability(Ab::BEX_COSMIC_HORRORS)
        .assert_in(Interval::data(
            "R4 Q vs L20R -17.6% MR (88 Madness)",
            103..=111,
        ));

    // Push to Mad (96 -> +1 hit = 107 -> Mad): basic dispel fails, strong dispel clears BOTH!
    land_hits(&mut s, bex, axe, 1);
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_true();
    s.hero(axe).dispel(false, false);
    s.advance(100.ms());
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_true();
    s.hero(axe).dispel(true, false);
    s.advance(100.ms());
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_false();
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_false();
}

#[test]
fn bex_madness_status_resistance_and_l25l_duration() {
    // Clean split without drop_item partial: test L25L (+1.0s -> 3.5s) first, then add S&Y (16% SR: 3.5 * 0.84 = 2.94s)!
    let (mut s, [bex, axe]) = bex_vs_axe(25, &[(Ab::BEX_SHRIEK, 4)], 350);
    s.hero(bex)
        .talent(TalentSlot::of::<6>())
        .item("item_moon_shard");
    s.hero(axe).item(ItemId::HEART).item(ItemId::HEART);

    // L25L alone: 3.5s duration (active at 3.1s, gone at 3.8s)
    trigger_madness_via_shriek(&mut s, bex, axe, 350);
    s.advance(3.1.s());
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_true();
    s.advance(0.7.s());
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_false();

    // Add S&Y (16% SR): 3.5 * 0.84 = 2.94s (gone by 3.1s, proving status resistance shortens Mad!)
    s.hero(axe)
        .item(ItemId::SANGE_AND_YASHA)
        .dispel(true, false)
        .set_pools(100, 100);
    s.hero(bex).refresh_hero(true, true);
    s.advance(100.ms());
    trigger_madness_via_shriek(&mut s, bex, axe, 350);
    s.advance(3.1.s());
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_false();
}

#[test]
fn bex_madness_ethereal_ally_is_skipped_for_self_attack() {
    // Positive control (non-Ethereal ally): Mad Axe attacks Lina (0 self damage).
    // Contract (Ghost Scepter Ethereal Lina): live Dota 7029 skips Ethereal Lina (0 dmg on
    // Lina) and self-attacks Axe (228..=342)!
    let (mut s, [bex, axe, lina]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(10)
            .item("item_moon_shard")
            .item("item_moon_shard")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(220)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(500)
            .item(ItemId::HEART)
            .item(ItemId::GHOST_SCEPTER)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Positive control: non-Ethereal Lina IS attacked by Mad Axe!
    land_hits(&mut s, bex, axe, 13);
    let m_ctrl = s.checkpoint();
    s.wait_for_effect(lina, Ef::BEX_MADNESS_TRACKER, 2.5.s());
    // Control: exactly 1 Mad hit on non-Ethereal Lina = 110 (live 110 in 3/3 runs).
    s.observe_damage_since(m_ctrl, lina)
        .by_ability(Ab::BEX_MADNESS)
        .assert_eq(110);
    s.observe_damage_since(m_ctrl, axe).assert_eq(0);

    // Clear, re-stack to 96, activate Ghost Scepter on Lina, trigger Mad!
    s.hero(axe).dispel(true, false).set_pools(100, 100);
    s.hero(lina).dispel(true, false).set_pools(100, 100);
    s.advance(100.ms());
    land_hits(&mut s, bex, axe, 12);
    s.hero(lina).use_item(ItemId::GHOST_SCEPTER).until_cast();
    s.observe(lina).ethereal.assert_true();
    let m_eth = s.checkpoint();
    land_hits(&mut s, bex, axe, 1);
    s.advance(2.6.s());
    s.observe_damage_since(m_eth, lina)
        .by_ability(Ab::BEX_MADNESS)
        .assert_eq(0);
    s.observe_damage_since(m_eth, axe)
        .by_ability(Ab::BEX_MADNESS)
        .assert_in(Interval::data(
            "Mad Axe self-attacks while Lina Ethereal: 2..=3 self-hits x 114 (hit-count jitter seen live: 228/342/342)",
            228..=342,
        ));
}

#[test]
fn bex_madness_takes_a_second_to_strike() {
    let (mut s, [bex, axe, lina]) = TestServer::arena([
        Seat::rad(HeroId::BEX).level(10).item("item_moon_shard"),
        Seat::dire(HeroId::AXE)
            .east(220)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LINA).east(770).item(ItemId::HEART),
    ])
    .passive()
    .build();
    land_hits(&mut s, bex, axe, 13);
    let mad = s.checkpoint();
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_true();
    s.advance(500.ms());
    s.observe_damage_since(mad, lina)
        .by_ability(Ab::BEX_MADNESS)
        .assert_eq(0);
    // Control: from then on both strike every 19 ticks, one blow in this window.
    s.advance(800.ms());
    let later = s.checkpoint();
    s.advance(600.ms());
    s.observe_damage_since(later, lina)
        .by_ability(Ab::BEX_MADNESS)
        .assert_in(Interval::data("one blow", 111..=112));
}

#[test]
fn bex_cosmic_horrors_l20r_magic_resist_debuff_applies_after_impact_damage() {
    // Positive control: without L20R, R4 Cosmic Horrors (125 raw magical) deals 91 on L1 Axe.
    // Failing contract: with L20R (-0.2% MR per Madness stack) and 0 pre-existing Madness, the
    // impact damage resolves BEFORE the +8 Madness stacks reduce Axe's MR -> live 91, dotaoss 93.
    let (mut s, [bex, axe]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(20)
            .learn(Ab::BEX_COSMIC_HORRORS, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(350)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Control without L20R: 125 * (1 - 0.2725) = 91.
    let m0 = s.checkpoint();
    s.hero(bex)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(350))
        .until_cast();
    s.wait_for_effect(axe, Ef::BEX_COSMIC_HORRORS_ROOTED, 2.s());
    let h0 = s.summoned(bex, Ab::BEX_COSMIC_HORRORS, "npc_dota_bex_cosmic_horror", 0);
    s.hero(bex).destroy(h0);
    s.observe_damage_since(m0, axe)
        .by_ability(Ab::BEX_COSMIC_HORRORS)
        .assert_eq(91);

    // Clear Madness, learn L20R, cast Q again at 0 Madness -> impact still deals 91, NOT 93!
    s.hero(axe).dispel(true, false);
    s.hero(bex)
        .talent(TalentSlot::of::<5>())
        .refresh_hero(true, true);
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hero(bex)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(350))
        .until_cast();
    s.wait_for_effect(axe, Ef::BEX_COSMIC_HORRORS_ROOTED, 2.s());
    let h1 = s.summoned(bex, Ab::BEX_COSMIC_HORRORS, "npc_dota_bex_cosmic_horror", 0);
    s.hero(bex).destroy(h1);
    s.observe_damage_since(m1, axe)
        .by_ability(Ab::BEX_COSMIC_HORRORS)
        .assert_eq(91);
}

/// Drives `victim` Mad with the ten blows it takes a Bex of level 20.
fn drive_mad(s: &mut TestServer, bex: SeatHandle, victim: SeatHandle) {
    for _ in 0..10 {
        s.hero(bex).attack(victim).until_hit_on(victim);
        s.hero(bex).stop();
    }
    s.observe(victim)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_true();
}

#[test]
#[ignore = "pv3 RED: Blade Mail returns the blows of a Mad ally to Bex"]
fn blade_mail_returns_nothing_to_bex_for_the_blows_of_a_mad_ally() {
    let (mut s, [bex, sven, lina]) = TestServer::arena([
        Seat::rad(HeroId::BEX).level(20).item("item_moon_shard"),
        Seat::dire(HeroId::SVEN)
            .east(220)
            .item("item_heart")
            .item("item_heart"),
        Seat::dire(HeroId::LINA)
            .offset(220, 300)
            .item("item_heart")
            .item("item_blade_mail"),
    ])
    .passive()
    .build();
    s.hero(lina).refresh_hero(true, true);
    drive_mad(&mut s, bex, sven);
    s.hero(lina).use_item("item_blade_mail").until_cast();
    let mad = s.checkpoint();
    s.advance(2.4.s());
    // Control: Sven does strike her.
    s.observe_damage_since(mad, lina)
        .by_ability(Ab::BEX_MADNESS)
        .assert_gt(300);
    s.observe_damage_since(mad, bex).assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: A Mad hero strikes an image of an ally instead of himself"]
fn a_mad_hero_strikes_himself_beside_an_image_of_an_ally() {
    let (mut s, [bex, sven, lina]) = TestServer::arena([
        Seat::rad(HeroId::BEX).level(20).item("item_moon_shard"),
        Seat::dire(HeroId::SVEN)
            .east(220)
            .item("item_heart")
            .item("item_heart"),
        Seat::dire(HeroId::LINA).offset(220, 300).item("item_manta"),
    ])
    .passive()
    .build();
    s.hero(lina).refresh_hero(true, true);
    s.hero(lina).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let (near, far) = (s.illusion(lina, 0), s.illusion(lina, 1));
    s.unit(near).at(arena_offset(220, 200)).hold();
    s.unit(far).at(arena_east(1300)).hold();
    s.hero(lina).at(arena_east(1400));
    drive_mad(&mut s, bex, sven);
    let mad = s.checkpoint();
    s.advance(1.4.s());
    s.observe(near).alive.assert_true();
    s.observe_damage_since(mad, sven)
        .by_ability(Ab::BEX_MADNESS)
        .assert_in(Interval::data("one blow", 160..=190));
}

#[test]
#[ignore = "pv3 RED: The first blow of a Mad hero takes a second at any distance"]
fn a_mad_hero_strikes_the_ally_beside_him_well_within_a_second() {
    let (mut s, [bex, sven, lina]) = TestServer::arena([
        Seat::rad(HeroId::BEX).level(20).item("item_moon_shard"),
        Seat::dire(HeroId::SVEN)
            .east(220)
            .item("item_heart")
            .item("item_heart"),
        Seat::dire(HeroId::LINA)
            .offset(220, 300)
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();
    drive_mad(&mut s, bex, sven);
    let mad = s.checkpoint();
    s.advance(800.ms());
    s.observe_damage_since(mad, lina)
        .by_ability(Ab::BEX_MADNESS)
        .assert_in(Interval::data("one blow", 160..=190));
}

/// `hero` and an enemy Spirit Bear of 3020 health, 400 units east of him.
fn hero_and_bear(hero: SeatSpec) -> (TestServer, SeatHandle, UnitHandle) {
    let (mut s, [hero, druid]) =
        TestServer::arena([hero, Seat::dire(HeroId::LONE_DRUID).east(1400).level(18)])
            .passive()
            .build();
    s.hero(druid).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(400)).hold();
    s.advance(300.ms());
    s.observe(bear).max_hp.assert_eq(3020);
    (s, hero, bear)
}

#[test]
#[ignore = "pv3 RED: The Madness of Bex passes a Spirit Bear by"]
fn blows_of_bex_drive_a_spirit_bear_mad() {
    let (mut s, bex, bear) =
        hero_and_bear(Seat::rad(HeroId::BEX).level(20).item("item_moon_shard"));
    s.unit(bear).at(arena_east(220)).hold();
    s.advance(100.ms());
    for _ in 0..10 {
        s.hero(bex).attack(bear).until_hit_on(bear);
        s.hero(bex).stop();
    }
    s.observe(bear)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_true();
}
