//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Hydra's Breath (`item_hydras_breath` + `item_recipe_hydras_breath`).
//!
//! Build 7029 KV: cost `5900` (`item_specialists_array` 2550 + `item_dragon_lance` 2000 +
//! `item_orb_of_venom` 350 + `item_recipe_hydras_breath` 1000), `AbilityBehavior = PASSIVE`,
//! `strength = 15`, `agility = 30`, `damage = 25`, `base_attack_range = 150` (ranged only),
//! `count = 3`, `secondary_target_range_bonus = 150`, `secondary_target_angle = 120`,
//! `proc_chance = 30`, `proc_dmg_pct = 75`, `base_proc_dmg = 20`, `poison_duration = 3`,
//! `poison_damage_per_second = 2.5` (% max HP magical DoT, lethal, Basic dispellable, blocked by
//! BKB, not applied by illusions).

mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, EffectId as Ef, Fixed, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

/// Passive stats (`+15` STR = `+300` HP, `+30` AGI = `+5.0` armor & `+30` AS, `+25` dmg, `+150`
/// ranged attack range on ranged Lina vs `+0` range on melee Mars), on-attack Miasma poison DoT
/// (`2.5%` max HP/s magical over `3s` = 3 ticks, lethal at 1 HP, credited to `item_hydras_breath`),
/// Basic dispel, BKB block, Break/Mute immunity, Manta illusion exclusion (illusions inherit stats
/// but do NOT apply Miasma poison), and drop.
#[test]
fn hydras_breath_stats_ranged_range_miasma_dot_lethality_dispel_bkb_illusions_and_drop() {
    // Ranged attacker: L1 Lina (STR 21 -> 620 HP, AGI 21 -> 3.5 armor, avg dmg 53, range 670).
    // With Hydra's Breath (+15 STR, +30 AGI, +25 dmg, +150 ranged range):
    //   max_hp = 620 + 300 = 920, armor = 3.5 + 5.0 = 8.5, avg dmg = 53 + 25 = 78, range = 670 + 150 = 820!
    // Target: L1 Sven (680 HP + 2x Vitality Booster +500 + BKB +10 STR (+200) = 1380 HP,
    // 16 INT -> 27.0% MR -> 0.73 mult).
    // Miasma DoT per 1s tick on 1380 HP Sven: 1380 * 0.025 = 34.5 magical -> 34.5 * 0.73 = 25.185
    // (25..=26 per tick; 3 ticks = 75.55 -> 75..=78)!
    let (mut s, [lina, sven]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .item("item_hydras_breath")
            .item("item_manta"),
        Seat::dire(HeroId::SVEN)
            .east(750)
            .item("item_vitality_booster")
            .item("item_vitality_booster")
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    // 1. Passive stats on Lina (+15 STR + Manta +10 STR = +500 HP -> 1120; +30 AGI + Manta +26 AGI
    // = 77 AGI -> armor 77/6 = 12.8333; ranged range 670 + 150 = 820, so Lina hits Sven at 750u
    // WITHOUT moving!).
    s.observe(lina).max_hp.assert_eq(1120);
    s.observe(lina).armor.assert_eq(Fixed::from_ratio(77, 6));
    s.observe(lina).attack_damage.assert_eq(88);

    // 2. Single attack from 750u (> 670 base range, <= 820 Hydra range) hits Sven and applies Miasma!
    let m_dot = s.checkpoint();
    s.hero(lina).attack(sven).until_hit();
    s.hero(lina).hold();
    s.observe(sven)
        .has_effect(Ef::HYDRAS_BREATH_POISON)
        .assert_true();

    // Mid-beat at +1.5s (1 tick of 1380 * 0.025 * 0.73 = 25.185 -> 25..=26).
    s.advance(1.5.s());
    s.observe(sven)
        .has_effect(Ef::HYDRAS_BREATH_POISON)
        .assert_true();
    s.observe_damage_since(m_dot, sven)
        .by_item("item_hydras_breath")
        .assert_in(Interval::data(
            "Mid-beat Miasma 1 tick: 1380 * 0.025 * 0.73 = 25.185, 25 in dotaoss vs 26 on live (hydras_breath_miasma_rounds_each_tick_up)",
            25..=26,
        ));

    // Past 3.0s expiry (+2.0s -> 3.5s): debuff expired, 3 ticks = 3 * 25.185 = 75.55 (75..=78)!
    s.advance(2.s());
    s.observe(sven)
        .has_effect(Ef::HYDRAS_BREATH_POISON)
        .assert_false();
    s.observe_damage_since(m_dot, sven)
        .by_item("item_hydras_breath")
        .assert_in(Interval::data(
            "Full 3s Miasma: 3 ticks of 25.185, 75 in dotaoss vs 78 on live (hydras_breath_miasma_rounds_each_tick_up)",
            75..=78,
        ));

    // 3. Basic dispel removes Miasma poison immediately; Break & Mute do NOT disable Miasma!
    s.hero(lina)
        .control(lina, ControlKind::Break, 2.s())
        .mute(2.s());
    s.advance(100.ms());
    s.observe(lina).broken.assert_true();
    s.hero(lina).attack(sven).until_hit();
    s.hero(lina).hold();
    s.observe(sven)
        .has_effect(Ef::HYDRAS_BREATH_POISON)
        .assert_true();
    s.hero(sven).dispel(false, false);
    s.advance(100.ms());
    s.observe(sven)
        .has_effect(Ef::HYDRAS_BREATH_POISON)
        .assert_false();

    // 4. Manta illusions do NOT apply Miasma poison!
    s.advance(2.1.s());
    s.hero(sven).at(arena_east(1000));
    s.advance(100.ms());
    s.hero(lina).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill0 = s.illusion(lina, 0);
    let ill1 = s.illusion(lina, 1);
    s.hero(lina).destroy(ill1).hold();
    s.unit(ill0).hold();
    s.advance(100.ms());
    s.hero(sven).at(arena_east(400));
    s.unit(ill0).attack(sven).until_hit();
    s.unit(ill0).hold();
    s.observe(sven)
        .has_effect(Ef::HYDRAS_BREATH_POISON)
        .assert_false();
    s.hero(lina).destroy(ill0).at(ARENA_WEST).hold();
    s.advance(100.ms());

    // 5. Miasma poison is LETHAL (kills 1 HP Sven!).
    s.hero(lina).attack(sven).until_hit();
    s.hero(lina).hold();
    s.hero(sven).set_vitals(Some(1), None);
    s.advance(1.5.s());
    s.observe(sven).alive.assert_false();

    // 6. Drop Hydra's Breath loses +15 STR (+300 HP), +30 AGI (+5.0 armor), and +25 dmg immediately!
    s.hero(lina).drop_item("item_hydras_breath", ARENA_WEST);
    s.advance(200.ms());
    s.observe(lina).max_hp.assert_eq(820);
    s.observe(lina).armor.assert_eq(Fixed::from_ratio(47, 6));
    s.observe(lina).attack_damage.assert_eq(63);
}

/// Tempest Double copies Hydra's Breath, as it copies the Ogre Axe beside it.
#[test]
fn hydras_breath_is_copied_by_tempest_double() {
    super::assert_tempest_double_copies("item_hydras_breath", true);
}

/// Hydra's Breath Miasma deals `2.5%` of the target's max HP per second as magical damage and live
/// 7029 rounds every tick up: on `1380`-HP Sven (`27%` magic resistance) each tick is
/// `ceil(1380 * 0.025 * 0.73 = 25.185) = 26`, so `26` after one tick and `78` after all three.
#[test]
fn hydras_breath_miasma_rounds_each_tick_up() {
    let (mut s, [lina, sven]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item("item_hydras_breath"),
        Seat::dire(HeroId::SVEN)
            .east(750)
            .item("item_vitality_booster")
            .item("item_vitality_booster")
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();
    s.observe(sven).max_hp.assert_eq(1380);

    let m_dot = s.checkpoint();
    s.hero(lina).attack(sven).until_hit();
    s.hero(lina).hold();
    s.observe(sven)
        .has_effect(Ef::HYDRAS_BREATH_POISON)
        .assert_true();

    s.advance(1.5.s());
    s.observe_damage_since(m_dot, sven)
        .by_item("item_hydras_breath")
        .assert_in(Interval::data("One Miasma tick: ceil(25.185)", 26..=26));
    s.advance(2.s());
    s.observe_damage_since(m_dot, sven)
        .by_item("item_hydras_breath")
        .assert_in(Interval::data(
            "Three Miasma ticks: 3 * ceil(25.185)",
            78..=78,
        ));
}

/// On live Dota 7029, a ranged hero's Manta illusion carrying Hydra's Breath does NOT proc split
/// shot or apply Miasma poison to either the primary or secondary enemy targets.
#[test]
fn hydras_breath_manta_illusion_does_not_proc_split_shot_or_miasma() {
    let (mut s, [lina, primary, secondary]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(10)
            .items([
                "item_hydras_breath",
                "item_manta",
                "item_moon_shard",
                "item_moon_shard",
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(250)
            .level(15)
            .items([ItemId::HEART; 3])
            .passive(),
        Seat::dire(HeroId::LINA)
            .east(350)
            .level(15)
            .items([ItemId::HEART; 3])
            .passive(),
    ])
    .facing_each_other()
    .build();

    s.hero(lina).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill0 = s.illusion(lina, 0);
    let ill1 = s.illusion(lina, 1);
    s.hero(lina).destroy(ill1).at(arena_east(-300)).hold();
    s.unit(ill0).at(ARENA_WEST).hold();
    s.advance(100.ms());

    // Over 10s (~24 attacks at 30% split chance), Manta illusion never triggers split shot or Miasma.
    let m = s.checkpoint();
    s.unit(ill0).attack(primary).until_hit_on(primary);
    s.advance(10.s());
    s.unit(ill0).stop();
    // Control: Manta illusion deals sustained primary attack damage.
    s.observe_damage_since(m, primary)
        .by_attack()
        .assert_in(Interval::data(
            "Control: Manta illusion attacks primary over 10s",
            200..=1500,
        ));
    s.observe(primary)
        .has_effect(Ef::HYDRAS_BREATH_POISON)
        .assert_false();
    s.observe_damage_since(m, secondary).total().assert_eq(0);
    s.observe(secondary)
        .has_effect(Ef::HYDRAS_BREATH_POISON)
        .assert_false();
}

/// Hydra's Breath split shot hits secondary targets within the 120-degree cone and
/// `attack_range + 150` bonus range (670 + 150 + 150 = 970u on Lina), deals `20 + 75%` damage
/// attributed to `item_hydras_breath` + applies Miasma, and skips enemies behind or out of range.
#[test]
fn hydras_breath_split_shot_hits_in_cone_and_bonus_range_and_skips_behind_or_far() {
    let (mut s, [lina, primary, sec_in, sec_bonus, behind, too_far]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(10)
            .items(["item_hydras_breath", "item_moon_shard", "item_moon_shard"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .level(20)
            .items([ItemId::HEART; 4])
            .passive(),
        Seat::dire(HeroId::LINA)
            .offset(400, 120)
            .level(15)
            .items([ItemId::HEART; 3])
            .passive(),
        Seat::dire(HeroId::LINA)
            .east(930) // > 820 attack range, inside 820 + 150 = 970 secondary range!
            .level(15)
            .items([ItemId::HEART; 3])
            .passive(),
        Seat::dire(HeroId::LINA)
            .east(-200) // 180 degrees behind Lina (outside 120-degree cone)
            .level(15)
            .items([ItemId::HEART; 2])
            .passive(),
        Seat::dire(HeroId::LINA)
            .east(1060) // outside 970 secondary range
            .level(15)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .facing_each_other()
    .build();

    let m = s.checkpoint();
    s.hero(lina).attack(primary).until_hit_on(primary);
    s.advance(10.s());
    s.hero(lina).stop();

    // Control: primary was hit repeatedly.
    s.observe_damage_since(m, primary)
        .by_attack()
        .assert_in(Interval::data("Control: Lina attacks primary", 1000..=6000));
    // Secondary targets inside cone & 970u bonus range take split shot + Miasma.
    s.observe_damage_since(m, sec_in)
        .by_item("item_hydras_breath")
        .assert_in(Interval::data("Split shot hits sec_in in cone", 150..=4000));
    s.observe_damage_since(m, sec_bonus)
        .by_item("item_hydras_breath")
        .assert_in(Interval::data(
            "Split shot reaches sec_bonus at 930u",
            150..=4000,
        ));
    // Enemy behind (outside 120-degree cone) and enemy beyond 970u take 0 damage.
    s.observe_damage_since(m, behind).total().assert_eq(0);
    s.observe_damage_since(m, too_far).total().assert_eq(0);
}

/// Hydra's Breath `+150` ranged attack range does NOT stack with Dragon Lance (`+150`), and melee
/// carriers (Mars) apply Miasma on attack without gaining `+150` range or split shot.
#[test]
fn hydras_breath_range_does_not_stack_with_dragon_lance_and_melee_gets_miasma_only() {
    let (mut s, [lina, mars, foe_near, foe_far, foe_melee1, foe_melee2]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .items(["item_hydras_breath", "item_dragon_lance"])
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::MARS)
            .offset(0, -600)
            .items(["item_hydras_breath", "item_moon_shard", "item_moon_shard"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA).east(780).passive(),
        Seat::dire(HeroId::LINA).offset(0, 900).passive(),
        Seat::dire(HeroId::PUDGE)
            .offset(140, -600)
            .level(15)
            .items([ItemId::HEART; 3])
            .passive(),
        Seat::dire(HeroId::LINA)
            .offset(220, -600)
            .level(15)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .build();

    // 1. Rooted Lina (670 + 150 = 820u, non-stacking with Dragon Lance): hits 780u, cannot hit 900u.
    s.hero(lina).root_self(4.s());
    let m_near = s.checkpoint();
    s.hero(lina).attack(foe_near).until_hit_on(foe_near);
    s.hero(lina).stop();
    s.observe_damage_since(m_near, foe_near)
        .by_attack()
        .assert_in(Interval::data(
            "Control: Lina hits 780u inside 820u range",
            30..=120,
        ));

    let m_far = s.checkpoint();
    s.hero(lina).attack(foe_far);
    s.advance(1.5.s());
    s.hero(lina).stop();
    s.observe_damage_since(m_far, foe_far).total().assert_eq(0);

    // 2. Melee Mars with Hydra's Breath applies Miasma to primary but never procs split shot on adjacent foe.
    let m_melee = s.checkpoint();
    s.hero(mars).attack(foe_melee1).until_hit_on(foe_melee1);
    s.advance(8.s());
    s.hero(mars).stop();
    s.observe(foe_melee1)
        .has_effect(Ef::HYDRAS_BREATH_POISON)
        .assert_true();
    s.observe_damage_since(m_melee, foe_melee2)
        .total()
        .assert_eq(0);
}
