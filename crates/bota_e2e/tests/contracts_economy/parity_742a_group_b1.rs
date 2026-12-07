//! Dota 7.42a (build 6997) protocol-only causal E2E parity suite (Group B1: 40 tests).

#![allow(clippy::too_many_lines)]

use std::time::Duration;

use bota_proto::{
    AbilityId, DamageKind, EffectId, Fixed, HeroId, Inflictor, ItemId, Order, RulePreset, RuneSet,
    StatusFlags, Team, Vec2,
};
use bota_testkit::{
    Seat, TestServer, arena_east, arena_offset, assert_fixed_near, dist, dist_units, item, secs,
};

const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

/// H2-056: Leshrac Lightning Storm must NOT bounce to invisible enemies (live Dota 7.42a confirmed).
#[test]
fn leshrac_lightning_storm_does_not_bounce_to_invisible_enemies() {
    let (mut s, [lesh, axe, bh]) = TestServer::arena([
        Seat::rad(HeroId::LESHRAC)
            .level(15)
            .learn(AbilityId::LIGHTNING_STORM, 4),
        Seat::dire(HeroId::AXE).east(250).level(15),
        Seat::dire(HeroId::BOUNTY_HUNTER)
            .east(420)
            .level(15)
            .learn(AbilityId::SHADOW_WALK, 4),
    ])
    .preset(RulePreset::SoloMid)
    .immortal_heroes(true)
    .with_fog()
    .build();

    s.hero(bh).cast(AbilityId::SHADOW_WALK).until_cast();
    s.wait_status(bh, StatusFlags::INVISIBLE);

    let invis_hp_before = s.view(bh).hp;
    s.hero(lesh)
        .cast_on(AbilityId::LIGHTNING_STORM, axe)
        .until_cast();
    s.advance(secs(1.5));
    assert_eq!(
        s.view(bh).hp,
        invis_hp_before,
        "Lightning Storm bounced to invisible Bounty Hunter without true sight (H2-056)"
    );
}

/// H2-176: Necrophos Death Pulse must NOT launch projectiles at invisible enemies.
#[test]
fn necrophos_death_pulse_ignores_invisible_enemies() {
    let (mut s, [necro, bh]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS)
            .level(15)
            .learn(AbilityId::DEATH_PULSE, 4),
        Seat::dire(HeroId::BOUNTY_HUNTER)
            .east(220)
            .level(15)
            .learn(AbilityId::SHADOW_WALK, 4),
    ])
    .preset(RulePreset::SoloMid)
    .immortal_heroes(true)
    .with_fog()
    .build();

    s.hero(bh).cast(AbilityId::SHADOW_WALK).until_cast();
    s.wait_status(bh, StatusFlags::INVISIBLE);

    let hp_before = s.view(bh).hp;
    s.hero(necro).cast(AbilityId::DEATH_PULSE).until_cast();
    s.advance(secs(1.5));
    assert_eq!(
        s.view(bh).hp,
        hp_before,
        "Death Pulse hit an invisible enemy without true sight (H2-176)"
    );
}

/// items-05 B4 & B5: Mjollnir Static Charge must ignore invisible enemies AND strike
/// primary attacker + up to 4 additional visible enemies (5 total).
#[test]
fn mjollnir_static_charge_ignores_invis_and_strikes_five_total() {
    let (mut s, [axe, sniper, bh, s3, s4, s5, s6]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .at(RIVER)
            .level(15)
            .item(ItemId::MJOLLNIR),
        Seat::dire(HeroId::SNIPER)
            .at(RIVER + Vec2::from_ints(250, 0))
            .level(15),
        Seat::dire(HeroId::BOUNTY_HUNTER)
            .at(RIVER + Vec2::from_ints(180, 0))
            .level(15)
            .learn(AbilityId::SHADOW_WALK, 4),
        Seat::dire(HeroId::SVEN)
            .at(RIVER + Vec2::from_ints(0, 260))
            .level(15),
        Seat::dire(HeroId::SVEN)
            .at(RIVER + Vec2::from_ints(0, -260))
            .level(15),
        Seat::dire(HeroId::SVEN)
            .at(RIVER + Vec2::from_ints(-260, 0))
            .level(15),
        Seat::dire(HeroId::SVEN)
            .at(RIVER + Vec2::from_ints(200, 200))
            .level(15),
    ])
    .preset(RulePreset::SoloMid)
    .immortal_heroes(true)
    .with_fog()
    .build();

    // Shadow Walk (20s) stays active across all attack windows.
    s.hero(bh).cast(AbilityId::SHADOW_WALK).until_cast();
    s.wait_status(bh, StatusFlags::INVISIBLE);
    for vis in [sniper, s3, s4, s5, s6] {
        assert!(s.can_see(axe, vis), "setup: Axe must see visible enemy");
    }
    assert!(!s.can_see(axe, bh), "setup: Axe must NOT see invisible BH");

    s.hero(axe).use_item_on(ItemId::MJOLLNIR, axe).until_cast();
    let enemies = [sniper, bh, s3, s4, s5, s6];
    let hp_before: Vec<i32> = enemies.iter().map(|&e| s.view(e).hp).collect();

    s.hero(sniper).attack(axe);
    s.wait_until(secs(15.0), "Static Charge procs on attack", |s| {
        enemies
            .iter()
            .enumerate()
            .any(|(i, &e)| s.view(e).hp < hp_before[i] - 40)
    });
    let damaged: Vec<usize> = enemies
        .iter()
        .enumerate()
        .filter(|&(i, &e)| s.view(e).hp < hp_before[i] - 40)
        .map(|(i, _)| i)
        .collect();
    assert!(
        !damaged.contains(&1),
        "Static Charge hit invisible Bounty Hunter: damaged={damaged:?} (items-05 B4)"
    );
    assert_eq!(
        damaged.len(),
        5,
        "Static Charge should hit primary + 4 others = 5 visible enemies, got {damaged:?} (items-05 B5)"
    );
}

/// items-04 B-37: Kobold Cup `buff_radius` (1000) is NOT widened by AoE bonuses (live Dota 7.42a confirmed).
#[test]
fn kobold_cup_buff_radius_is_not_widened_by_aoe_bonus() {
    let (mut s, [sven, axe, _lion]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .items(["item_gungir", "item_shivas_guard"])
            .neutral(1, "item_kobold_cup", None),
        // 1040u away (> 1000u base Kobold Cup radius, < 1075u+ widened by Gleipnir/Shiva's).
        Seat::rad(HeroId::AXE).east(1040),
        Seat::dire(HeroId::LION).east(250),
    ])
    .immortal_heroes(true)
    .build();

    s.hero(sven).use_neutral().until_effect(sven, EffectId(134));
    s.expect_no_effect(axe, EffectId(134));
}

/// H2-230: Primal Beast Colossal grants +% AoE (1107u at ~4660 HP), NOT flat +23u (923u).
#[test]
fn primal_beast_colossal_grants_percentage_aoe_not_flat() {
    let (mut s, [pb, axe]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .level(25)
            .learn(AbilityId::UPROAR, 4)
            .items([ItemId::HEART; 2]),
        Seat::dire(HeroId::AXE)
            .east(500)
            .level(15)
            .item(ItemId::DAGON_5),
    ])
    .immortal_heroes(true)
    .build();

    // Accumulate 1 Uproar stack from real enemy hero damage (>= 50 post-mitigation).
    s.hero(axe)
        .use_item_on(ItemId::DAGON_5, pb)
        .until_effect(pb, EffectId::UPROAR_STACKS);
    // Move 1040u away: inside 1107u (+23%), outside 923u (+23 flat).
    s.hero(axe).at(arena_east(1040)).stop();
    s.hero(pb).cast(AbilityId::UPROAR).until_cast();

    let slowed = s.view(axe).has_status(StatusFlags::SLOWED)
        || s.view(axe)
            .has_effect_from(Inflictor::Ability(AbilityId::UPROAR));
    assert!(
        slowed,
        "Primal Beast Colossal should scale Uproar 900u radius by +% (~1107u) to hit enemy at 1040u (H2-230)"
    );
}

/// H2-007: Invoker Cold Snap must NOT proc damage or stun while victim is Debuff Immune (BKB).
#[test]
fn invoker_cold_snap_does_not_proc_through_debuff_immunity() {
    let (mut s, [inv, axe]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(15)
            .learn(AbilityId::QUAS, 7),
        Seat::dire(HeroId::AXE).east(250).level(15),
    ])
    .immortal_heroes(true)
    .build();

    // Invoke Cold Snap (Q-Q-Q + Invoke).
    for _ in 0..3 {
        s.hero(inv).cast(AbilityId::QUAS).until_cast();
    }
    s.hero(inv).cast(AbilityId::INVOKE).until_cast();
    s.hero(inv)
        .cast_on(AbilityId::COLD_SNAP, axe)
        .until_effect(axe, EffectId::COLD_SNAP);
    s.wait_status_end(axe, StatusFlags::STUNNED);

    // Apply non-dispelling Debuff Immunity so Cold Snap remains on Axe while Debuff Immune.
    s.hero(axe).spell_immune(secs(10.0));
    s.expect_effect(axe, EffectId::COLD_SNAP);

    let mark = s.checkpoint();
    s.hero(inv).attack(axe);
    let stop_at = s.game_time() + secs(1.2);
    let cold_snap_stunned = s.observe_until(
        "Invoker attacks Debuff Immune Axe with Cold Snap",
        |s| s.view(axe).is_stunned(),
        |s| s.game_time() >= stop_at,
    );
    assert!(
        !cold_snap_stunned,
        "Cold Snap triggered freeze through Debuff Immunity (H2-007)"
    );
    s.events_for(axe)
        .since(mark)
        .damaged(axe)
        .by_ability(AbilityId::COLD_SNAP)
        .assert_none();
}

/// H2-179: Shadow Fiend Shadowraze stack bonus must be suppressed by Debuff Immunity (BKB)
/// (live Dota 7.42a confirmed: 3-stack BKB = 79 dmg == 0-stack BKB = 79 dmg).
#[test]
fn shadow_fiend_shadowraze_stacks_suppressed_by_debuff_immunity() {
    let (mut s, [sf, axe1, axe2]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(15)
            .learn(AbilityId::RAZE_NEAR, 4)
            .facing(arena_east(500)),
        Seat::dire(HeroId::AXE)
            .east(200)
            .level(15)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .east(1500)
            .level(15)
            .item(ItemId::HEART),
    ])
    .immortal_heroes(true)
    .passive()
    .build();

    for _ in 0..3 {
        s.hero(sf)
            .refresh()
            .cast(AbilityId::RAZE_NEAR)
            .until_damage_on(axe1);
    }

    // Bring fresh Axe 2 right beside stacked Axe 1, apply non-dispelling Debuff Immunity to both.
    s.hero(axe2)
        .at(arena_offset(200, 20))
        .spell_immune(secs(10.0))
        .set_pools(100, 100);
    s.hero(axe1).spell_immune(secs(10.0)).set_pools(100, 100);
    s.hero(sf).refresh();

    let hp1_before = s.view(axe1).hp;
    let hp2_before = s.view(axe2).hp;
    s.hero(sf)
        .cast(AbilityId::RAZE_NEAR)
        .until_damage_on(axe2);

    let dmg_stacked = hp1_before - s.view(axe1).hp;
    let dmg_fresh = hp2_before - s.view(axe2).hp;
    assert!(
        dmg_fresh > 20,
        "Shadowraze should hit BKB Axe 2 for base magical damage through BKB (got {dmg_fresh})"
    );
    assert_eq!(
        dmg_stacked, dmg_fresh,
        "3-stack Shadowraze on BKB dealt {dmg_stacked} vs 0-stack BKB {dmg_fresh} (H2-179)"
    );
}

/// H2-103: Lycan Pack Hunter bonus damage & heal must NOT proc through Debuff Immunity (BKB).
#[test]
fn lycan_pack_hunter_does_not_proc_through_debuff_immunity() {
    let (mut s, [lycan, axe]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN).level(15),
        Seat::dire(HeroId::AXE)
            .east(120)
            .level(15)
            .item("item_black_king_bar"),
    ])
    .immortal_heroes(true)
    .build();

    // Apply initial Pack Hunter mark while enemy is not BKB'd.
    s.hero(lycan).attack(axe).until_hit_on(axe);
    s.hero(lycan).stop();

    // Enemy pops BKB, Lycan drops to 40% HP and attacks once.
    s.hero(axe).use_item("item_black_king_bar").until_cast();
    s.hero(lycan).set_pools(40, 100);

    let log = s.measure(lycan, |s| {
        s.hero(lycan).attack(axe).until_hit_on(axe);
    });
    assert_eq!(
        log.heals().by(AbilityId::PACK_HUNTER).total(),
        0,
        "Lycan Pack Hunter healed/procced while attacking a Debuff Immune (BKB) target (H2-103)"
    );
}

/// items-04 B-01: Gleipnir (`item_gungir`) root must reveal invisible enemies (live Dota 7.42a confirmed).
#[test]
fn gleipnir_root_reveals_invisible_target() {
    let (mut s, [lion, bh]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_gungir"),
        Seat::dire(HeroId::BOUNTY_HUNTER)
            .east(300)
            .item(ItemId::GLIMMER_CAPE),
    ])
    .immortal_heroes(true)
    .with_fog()
    .build();

    s.hero(bh)
        .use_item_on(ItemId::GLIMMER_CAPE, bh)
        .until_cast();
    s.wait_status(bh, StatusFlags::INVISIBLE);

    s.hero(lion)
        .use_item_on("item_gungir", arena_east(300))
        .until_cast();
    s.wait_status(bh, StatusFlags::ROOTED);
    assert!(
        s.can_see(lion, bh),
        "Gleipnir root must reveal invisible Bounty Hunter to Radiant (items-04 B-01)"
    );
}

/// H2-140: Meepo Earthbind root must reveal invisible targets (live Dota 7.42a confirmed).
#[test]
fn meepo_earthbind_reveals_invisible_target() {
    let (mut s, [meepo, bh]) = TestServer::arena([
        Seat::rad(HeroId::MEEPO)
            .level(10)
            .learn(AbilityId::EARTHBIND, 4),
        Seat::dire(HeroId::BOUNTY_HUNTER)
            .east(300)
            .item(ItemId::GLIMMER_CAPE),
    ])
    .immortal_heroes(true)
    .with_fog()
    .build();

    s.hero(bh)
        .use_item_on(ItemId::GLIMMER_CAPE, bh)
        .until_cast();
    s.wait_status(bh, StatusFlags::INVISIBLE);

    s.hero(meepo)
        .cast_on(AbilityId::EARTHBIND, arena_east(300))
        .until_cast();
    s.wait_status(bh, StatusFlags::ROOTED);
    assert!(
        s.can_see(meepo, bh),
        "Meepo Earthbind root must reveal invisible enemy to Radiant (H2-140)"
    );
}

/// items-04 B-23: Idol of Scree'Auk active must grant phased movement (`NoUnitCollision`, live Dota 7.42a confirmed).
#[test]
fn idol_of_screeauk_grants_phased_movement() {
    let (mut s, [sven, _axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).neutral(3, "item_idol_of_screeauk", None),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    s.hero(sven).use_neutral().until_cast();
    s.expect_status(sven, StatusFlags::PHASED);
}

/// items-05 B24: Quelling Blade must NOT add +8 bonus damage when denying an allied creep
/// (live Dota 7.42a confirmed: allied creep 121.5 vs enemy creep 128.8).
#[test]
fn quelling_blade_does_not_add_bonus_damage_on_allied_creep_deny() {
    let measure_deny = |with_qb: bool| -> i32 {
        let mut axe_spec = Seat::rad(HeroId::AXE);
        if with_qb {
            axe_spec = axe_spec.item(ItemId::QUELLING_BLADE);
        }
        let (mut s, [axe, _sven]) = TestServer::arena([
            axe_spec,
            Seat::dire(HeroId::SVEN).east(250),
        ])
        .immortal_heroes(true)
        .build();

        let creep = s.spawn_demo_melee_creep(axe, Team::Radiant, arena_east(120));
        s.deal_damage(axe, creep, 320, DamageKind::Pure);
        let res = s.hero(axe).attack(creep).until_hit_on(creep);
        res.events().damaged(creep).by_attack().amounts()[0]
    };
    let dmg_plain = measure_deny(false);
    let dmg_qb = measure_deny(true);
    assert_eq!(
        dmg_qb, dmg_plain,
        "Quelling Blade must NOT add +8 bonus damage on allied creep deny (plain={dmg_plain}, qb={dmg_qb})"
    );
}

/// items-05 B20: Pipe of Insight Barrier must still apply to invulnerable (Cycloned) allies
/// (live Dota 7.42a confirmed).
#[test]
fn pipe_barrier_applies_to_invulnerable_allies() {
    let (mut s, [sven, axe, _lion]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_pipe"),
        Seat::rad(HeroId::AXE).east(200).item(ItemId::CYCLONE),
        Seat::dire(HeroId::LION).east(500),
    ])
    .immortal_heroes(true)
    .build();

    s.hero(axe).use_item_on(ItemId::CYCLONE, axe).until_cast();
    s.wait_status(axe, StatusFlags::INVULNERABLE);

    s.hero(sven).use_item("item_pipe").until_cast();
    let pipe_id = item("item_pipe");
    let has_barrier = s
        .view(axe)
        .effects
        .iter()
        .any(|e| e.inflictor == Some(Inflictor::Item(pipe_id)) && e.stacks.is_some());
    assert!(
        has_barrier,
        "Pipe Barrier failed to apply to invulnerable (Cycloned) ally (items-05 B20)"
    );
}

/// items-04 B-26: Imp Claw must NOT spend its 7s cooldown when a higher crit (PA Coup de Grace) procs
/// (live Dota 7.42a confirmed: `ic_cd_after_cdg = 0`).
#[test]
fn imp_claw_does_not_spend_cooldown_when_higher_crit_procs() {
    let (mut s, [pa, axe]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_ASSASSIN)
            .level(18)
            .learn(AbilityId::COUP_DE_GRACE, 3),
        Seat::dire(HeroId::AXE)
            .east(120)
            .level(20)
            .item(ItemId::HEART),
    ])
    .immortal_heroes(true)
    .build();

    // Attack until PA gains Deadly Focus (MARK_OF_DEATH) guaranteeing a 450% Coup de Grace crit.
    s.hero(pa).attack(axe);
    s.wait_for_effect(pa, EffectId::MARK_OF_DEATH, secs(20.0));
    s.hero(pa).stop();

    // Equip Imp Claw right before landing the guaranteed 450% Coup de Grace hit.
    s.hero(pa)
        .equip_neutral(2, item("item_imp_claw"), None, false);
    s.hero(pa).attack(axe);
    s.wait_effect_end(pa, EffectId::MARK_OF_DEATH);

    assert_eq!(
        s.view(pa).neutral_cooldown_remaining(),
        Duration::ZERO,
        "Imp Claw spent cooldown even though PA 450% crit won (items-04 B-26)"
    );
}

/// items-04 B-28: Shadow Blade backstab (+175) must be added POST-crit, NOT multiplied by crit
/// (live Dota 7.42a confirmed: plain 450% crit = 379 vs +Shadow Blade = 496, delta = +117 ~ 1x 175).
#[test]
fn shadow_blade_backstab_bonus_does_not_multiply_with_crit() {
    let (mut s, [pa, axe]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_ASSASSIN)
            .level(18)
            .learn(AbilityId::COUP_DE_GRACE, 3)
            .item("item_moon_shard")
            .item(ItemId::SHADOW_BLADE),
        Seat::dire(HeroId::AXE)
            .east(120)
            .level(20)
            .items([ItemId::HEART; 2]),
    ])
    .immortal_heroes(true)
    .build();

    // Step 1: Get Deadly Focus and measure plain Coup de Grace damage.
    s.hero(pa).attack(axe);
    s.wait_for_effect(pa, EffectId::MARK_OF_DEATH, secs(20.0));
    s.hero(pa).stop();
    s.hero(axe).set_pools(100, 100);
    let hp_plain0 = s.view(axe).hp;
    s.hero(pa).attack(axe);
    s.wait_effect_end(pa, EffectId::MARK_OF_DEATH);
    let plain_crit_dmg = hp_plain0 - s.view(axe).hp;

    // Step 2: Get Deadly Focus again, apply faded Shadow Blade invisibility, and strike.
    s.hero(pa).attack(axe);
    s.wait_for_effect(pa, EffectId::MARK_OF_DEATH, secs(20.0));
    s.hero(pa).stop();
    s.hero(pa).use_item(ItemId::SHADOW_BLADE).until_cast();
    s.wait_status(pa, StatusFlags::INVISIBLE);
    s.hero(axe).set_pools(100, 100);

    let hp_sb0 = s.view(axe).hp;
    s.hero(pa).attack(axe);
    s.wait_effect_end(pa, EffectId::MARK_OF_DEATH);
    let sb_crit_dmg = hp_sb0 - s.view(axe).hp;

    let delta = sb_crit_dmg - plain_crit_dmg;
    assert!(
        delta > 50,
        "Shadow Blade backstab should add bonus damage (plain={plain_crit_dmg}, sb={sb_crit_dmg})"
    );
    assert!(
        delta <= 200,
        "Shadow Blade backstab (+175) was multiplied by PA 450% crit: plain={plain_crit_dmg}, sb={sb_crit_dmg}, delta={delta} (items-04 B-28)"
    );
}

/// items-05 B23: Possessed Mask must heal +7 HP even when attack damage is fully absorbed by a barrier
/// (live Dota 7.42a confirmed: Pavise barrier -> 0 HP lost, attacker heals +7).
#[test]
fn possessed_mask_heals_when_attack_is_absorbed_by_barrier() {
    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .neutral(1, "item_possessed_mask", None)
            .pools(50, 100),
        Seat::dire(HeroId::AXE).east(120).item("item_pavise"),
    ])
    .immortal_heroes(true)
    .build();

    s.hero(axe).use_item_on("item_pavise", axe).until_cast();
    let mark = s.checkpoint();
    s.hero(sven).attack(axe);
    s.wait_until(secs(3.0), "Possessed Mask heals through Pavise barrier", |s| {
        s.events_for(sven)
            .since(mark)
            .heals()
            .by(item("item_possessed_mask"))
            .total()
            > 0
    });
}

/// items-03 B02: `item_enhancement_nimble` (-2 HP regen) must clamp hero HP regen at >= 0,
/// NEVER draining HP (live Dota 7.42a confirmed: Enchantress L1 1.95 -> 0.0).
#[test]
fn item_enhancement_nimble_cannot_reduce_hp_regen_below_zero() {
    // Medusa is Agility (can legitimately craft Tier 3 Nimble L2 = -2 HP regen) with 0.25 L1 HP regen.
    let (s, [medusa, _axe]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA).neutral(
            3,
            "item_safety_bubble",
            Some(item("item_enhancement_nimble")),
        ),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    assert!(
        s.view(medusa).hp_regen >= Fixed::ZERO,
        "Medusa L1 with Nimble L2 (-2 HP regen) had negative hp_regen={:?} (items-03 B02)",
        s.view(medusa).hp_regen
    );
}

/// H2-002: Huskar Cauterize (Shard Berserker's Blood active) health cost must be reduced by
/// Magic Resistance (live Dota 7.42a confirmed: 204 -> 121 with 2x Cloak).
#[test]
fn huskar_cauterize_health_cost_is_reduced_by_magic_resistance() {
    let (mut s, [huskar, _axe]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR)
            .level(15)
            .learn(AbilityId::BERSERKERS_BLOOD, 4)
            .shard()
            .items([ItemId::CLOAK; 2]),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    let hp_before = s.view(huskar).hp;
    s.hero(huskar)
        .cast(AbilityId::BERSERKERS_BLOOD)
        .until_cast();
    let spent = hp_before - s.view(huskar).hp;
    // Raw 30% of hp_before vs MR-reduced (~50% MR -> ~15% of hp_before).
    let raw_30pct = hp_before * 30 / 100;
    assert!(
        spent < raw_30pct * 80 / 100,
        "Huskar Cauterize spent raw ~30% HP ({spent} vs raw {raw_30pct}) ignoring Magic Resistance (H2-002)"
    );
}

/// H2-003: Huskar Inner Fire health cost must NOT be amplified by Spell Amplification.
#[test]
fn huskar_inner_fire_health_cost_not_amplified_by_spell_amp() {
    let (mut s, [huskar, _axe]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR)
            .level(15)
            .learn(AbilityId::INNER_FIRE, 4)
            .refresh(),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    let hp0 = s.view(huskar).hp;
    s.hero(huskar).cast(AbilityId::INNER_FIRE).until_cast();
    let spent_plain = hp0 - s.view(huskar).hp;

    // Give Kaya (pure +10% spell amp, no STR -> same max HP) and recast at same HP.
    s.hero(huskar).item(ItemId::KAYA).refresh();
    let hp1 = s.view(huskar).hp;
    s.hero(huskar).cast(AbilityId::INNER_FIRE).until_cast();
    let spent_with_kaya = hp1 - s.view(huskar).hp;

    assert!(
        spent_with_kaya <= spent_plain,
        "Spell Amp (Kaya) increased Huskar Inner Fire health cost: plain={spent_plain}, kaya={spent_with_kaya} (H2-003)"
    );
}

/// H2-153: Strength shifted from Agility adds 20 points to both current and maximum HP.
#[test]
fn morphling_attribute_shift_adds_flat_hp_per_strength() {
    let (mut s, [morph, _axe]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING)
            .level(10)
            .learn(AbilityId::ATTRIBUTE_SHIFT_AGI, 4)
            .pools(20, 100),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    let hp0 = s.view(morph).hp;
    let max0 = s.view(morph).max_hp;
    let strength0 = s.view(morph).attributes.strength;
    s.hero(morph)
        .cast(AbilityId::ATTRIBUTE_SHIFT_STR)
        .until_cast();
    s.wait_until(secs(2.0), "Morphling shifts +15 STR", |s| {
        s.view(morph).attributes.strength - strength0 >= Fixed::from_int(15)
    });

    let d_str = (s.view(morph).attributes.strength - strength0).to_int();
    let d_max = s.view(morph).max_hp - max0;
    let d_hp = s.view(morph).hp - hp0;
    assert_eq!(d_str, 15);
    assert_eq!(d_max, 15 * 20);
    assert!(
        d_hp >= d_max,
        "Morphling STR shift preserved HP% instead of flat +HP/STR: d_max={d_max}, d_hp={d_hp} (H2-153)"
    );
}

/// H2-192: Outworld Destroyer Astral Imprisonment max-mana steal must preserve current mana
/// (live Dota 7.42a confirmed: OD 300->300, victim 200->200).
#[test]
fn outworld_destroyer_astral_mana_steal_preserves_current_mana() {
    let (mut s, [od, lion]) = TestServer::arena([
        Seat::rad(HeroId::OBSIDIAN_DESTROYER)
            .level(12)
            .learn(AbilityId::ASTRAL_IMPRISONMENT, 4),
        Seat::dire(HeroId::LION).east(250).level(12).pools(100, 50),
    ])
    .immortal_heroes(true)
    .build();

    let lion_mana_before = s.view(lion).mana;
    s.hero(od)
        .cast_on(AbilityId::ASTRAL_IMPRISONMENT, lion)
        .until_cast();
    let lion_mana_after = s.view(lion).mana;
    assert!(
        lion_mana_after >= lion_mana_before,
        "Astral Imprisonment drained victim's current mana: before={lion_mana_before}, after={lion_mana_after} (H2-192)"
    );
}

/// H2-204: Oracle `The Lovers` (innate) amplifies ONLY outgoing heals, NOT incoming heals from allies
/// or passive HP regen (live Dota 7.42a confirmed: from_ally=100, self=140, to_ally=140).
#[test]
fn oracle_the_lovers_amplifies_only_outgoing_healing() {
    // Find a deterministic seed where Scepter Oracle draws Diviner's Deck card "The Lovers".
    let (mut s, [oracle, sven, _axe]) = (1u64..=80)
        .find_map(|seed| {
            let (mut cand, seats) = TestServer::arena([
                Seat::rad(HeroId::ORACLE)
                    .level(10)
                    .scepter()
                    .pools(40, 100),
                Seat::rad(HeroId::SVEN)
                    .east(150)
                    .level(10)
                    .item("item_mekansm"),
                Seat::dire(HeroId::AXE).east(360),
            ])
            .preset(RulePreset::SoloMid)
            .seed(seed)
            .master_key([seed as u8; 32])
            .rule(|r| r.runes = RuneSet::NONE)
            .immortal_heroes(true)
            .build();
            cand.advance(secs(0.1));
            cand.view(seats[0])
                .has_effect(EffectId::ORACLE_DECK_THE_LOVERS)
                .then_some((cand, seats))
        })
        .expect("found seed where Scepter Oracle draws Diviner's Deck 'The Lovers'");

    let healed = s
        .measure(oracle, |s| {
            s.hero(sven).use_item("item_mekansm").until_cast();
        })
        .heals()
        .on(oracle)
        .by(item("item_mekansm"))
        .total();
    // If The Lovers wrongly amplified incoming heals by +40%, Mekansm would heal 350.
    // item_mekansm heal_amount 250.
    assert_eq!(
        healed, 250,
        "Oracle The Lovers wrongly amplified incoming ally Mekansm heal (H2-204)"
    );
}

/// items-03 B01: `item_enhancement_hulking` reduces Attack Speed by -30% (percentage), NOT flat -30
/// (live Dota 7.42a confirmed: AS 4.278 -> 2.9946 = 0.70x).
#[test]
fn item_enhancement_hulking_reduces_attack_speed_by_percentage() {
    let (mut s, [sven, _axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).items(["item_moon_shard"; 3]),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    let as_plain = s.view(sven).attack_speed;
    assert!(
        as_plain >= 400,
        "Sven with 3x Moon Shard should have AS >= 400, got {as_plain}"
    );
    s.hero(sven).equip_neutral(
        4,
        item("item_safety_bubble"),
        Some(item("item_enhancement_hulking")),
        false,
    );
    assert_eq!(
        s.view(sven).attack_speed,
        as_plain * 70 / 100,
        "Hulking must cut attack speed by 30% of the total, not a flat 30 (items-03 B01)"
    );
}

/// items-03 B05 & H2-182: `item_enhancement_manic` uses linear cast-time reduction `1.0 - speed/100`
/// (0.80x = 2.4s for 3.0s Furion Teleportation, NOT hyperbolic 0.833x = 2.5s).
#[test]
fn item_enhancement_manic_uses_linear_cast_time_reduction() {
    let (mut s, [furion, _axe]) = TestServer::arena([
        Seat::rad(HeroId::FURION)
            .level(18)
            .learn(AbilityId::TELEPORTATION, 4)
            .neutral(4, "item_safety_bubble", Some(item("item_enhancement_manic")))
            .facing(arena_east(500)),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    s.hero(furion)
        .cast_on(AbilityId::TELEPORTATION, arena_east(500));
    s.wait_status(furion, StatusFlags::CASTING);
    let t0 = s.game_time();
    s.wait_status_end(furion, StatusFlags::CASTING);
    let elapsed = s.game_time() - t0;
    // 3.0s * (1.0 - 0.20) = 2.4s linear (hyperbolic would be 2.5s).
    assert_eq!(
        elapsed,
        secs(2.4),
        "Teleportation (3.0s) with Manic (+20 cast speed) took {elapsed:?} instead of linear 2.4s (items-03 B05)"
    );
}

/// items-03 B06: `item_enhancement_manic` (-18% BAT) must compose with BAT overrides (Snapfire Lil' Shredder)
/// (live Dota 7.42a confirmed: BAT override 1.0 -> 0.82 with Manic).
#[test]
fn item_enhancement_manic_bat_percentage_stacks_with_bat_override() {
    let (mut s, [snap, _axe]) = TestServer::arena([
        Seat::rad(HeroId::SNAPFIRE)
            .level(18)
            .learn(AbilityId::LIL_SHREDDER, 4),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    s.hero(snap).cast(AbilityId::LIL_SHREDDER).until_cast();
    let at_shredder_plain = s.view(snap).attack_time;
    s.hero(snap).equip_neutral(
        4,
        item("item_safety_bubble"),
        Some(item("item_enhancement_manic")),
        false,
    );
    assert_eq!(
        s.view(snap).attack_time,
        at_shredder_plain * 82 / 100,
        "Manic (-18% BAT) must compose with Snapfire Lil' Shredder's 1.0s BAT override (items-03 B06)"
    );
}

/// items-03 B03: `item_enhancement_evolved` must NOT boost neutral artifacts (like Safety Bubble shield = 125)
/// (live Dota 7.42a confirmed: `sb_blocked_with_evolved = 125 == sb_kv`).
#[test]
fn item_enhancement_evolved_does_not_boost_neutral_artifacts() {
    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).neutral(
            4,
            "item_safety_bubble",
            Some(item("item_enhancement_evolved")),
        ),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    let hp0 = s.view(sven).hp;
    s.deal_damage(axe, sven, 200, DamageKind::Pure);
    let blocked = 200 - (hp0 - s.view(sven).hp);
    assert!(
        blocked <= 125,
        "Evolved boosted Safety Bubble shield above 125: blocked={blocked} (items-03 B03)"
    );
}

/// items-03 B04: `item_enhancement_evolved` must NOT be stripped from illusions
/// (live Dota 7.42a confirmed: illusion avg dmg 154.7 with Evolved vs 132.3 without).
#[test]
fn item_enhancement_evolved_works_on_illusions() {
    let spawn_manta_ill_stats = |ench: &str| -> (i32, i32) {
        let (mut s, [sven, _axe]) = TestServer::arena([
            Seat::rad(HeroId::SVEN)
                .level(15)
                .item("item_ultimate_orb")
                .item(ItemId::MANTA)
                .neutral(4, "item_safety_bubble", Some(item(ench))),
            Seat::dire(HeroId::AXE).east(250),
        ])
        .immortal_heroes(true)
        .build();

        let ills = s.spawn_manta_illusions(sven);
        let ill = s.unit_view(ills[0]);
        (ill.max_hp, ill.attack_damage_min)
    };
    let (hp_plain, dmg_plain) = spawn_manta_ill_stats("item_enhancement_fleetfooted");
    let (hp_evolved, dmg_evolved) = spawn_manta_ill_stats("item_enhancement_evolved");
    assert!(
        hp_evolved > hp_plain && dmg_evolved > dmg_plain,
        "Manta illusion lost Evolved item potency bonus: plain=({hp_plain} hp, {dmg_plain} dmg), evolved=({hp_evolved} hp, {dmg_evolved} dmg) (items-03 B04)"
    );
}

/// items-03 B10: Glimmer Cape grants +20 FLAT movement speed ONLY after fade completes (invis active),
/// NOT +20% and NOT during fade (live Dota 7.42a confirmed: 315 -> 315 during fade -> 335 once invis).
#[test]
fn glimmer_cape_grants_flat_movespeed_only_after_fade_completes() {
    let (mut s, [sven, _axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).items([ItemId::BOOTS, ItemId::GLIMMER_CAPE]),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    let ms_base = s.view(sven).move_speed.to_int();
    s.hero(sven)
        .use_item_on(ItemId::GLIMMER_CAPE, sven)
        .until_cast();
    // During fade (not yet invisible), move speed must stay at base.
    s.expect_no_status(sven, StatusFlags::INVISIBLE);
    assert_eq!(
        s.view(sven).move_speed.to_int(),
        ms_base,
        "Glimmer Cape granted speed during fade before invisibility (items-03 B10)"
    );

    s.wait_status(sven, StatusFlags::INVISIBLE);
    assert_eq!(
        s.view(sven).move_speed.to_int() - ms_base,
        20,
        "Glimmer Cape should grant flat +20 MS when invisible (items-03 B10)"
    );
}

/// items-05 B1: Metamorphic Mandible (`Pupate`) must reduce 30% of TOTAL armor (base + bonus),
/// NOT only 30% of base armor (live Dota 7.42a confirmed: 25.25 -> 17.675, drop 7.575).
#[test]
fn metamorphic_mandible_reduces_total_armor_not_only_base() {
    let (mut s, [sven, _axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .items(["item_platemail"; 2])
            .neutral(
                2,
                "item_metamorphic_mandible",
                Some(item("item_enhancement_brawny")),
            ),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    let armor_before = s.view(sven).armor;
    s.hero(sven).use_neutral().until_cast();
    let drop = armor_before - s.view(sven).armor;
    assert_fixed_near(
        drop,
        armor_before.scale_pct(30),
        Fixed::from_ratio(1, 1000),
        "Metamorphic Mandible must reduce armor by 30% of the total (items-05 B1)",
    );
}

/// items-05 B10: Moon Shard bonus night vision (+400) must NOT stack across multiple Moon Shards
/// (live Dota 7.42a confirmed: 0->800, 1->1200, 2->1200).
#[test]
fn moon_shard_night_vision_does_not_stack() {
    let (mut s, [sven, _axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_moon_shard"),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .night()
    .immortal_heroes(true)
    .build();

    let vis_one = s.view(sven).vision_radius.unwrap().to_int();
    s.hero(sven).item("item_moon_shard");
    let vis_two = s.view(sven).vision_radius.unwrap().to_int();
    assert_eq!(
        vis_two, vis_one,
        "Second Moon Shard stacked night vision: 1x={vis_one}, 2x={vis_two} (items-05 B10)"
    );
}

/// items-05 B11: Orb of Corrosion (-2 armor) must NOT stack with Desolator (-6 armor)
/// (live Dota 7.42a confirmed: total armor reduction = 6, NOT 8).
#[test]
fn orb_of_corrosion_armor_reduction_does_not_stack_with_desolator() {
    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .item(ItemId::DESOLATOR)
            .item("item_orb_of_corrosion"),
        Seat::dire(HeroId::AXE).east(120),
    ])
    .immortal_heroes(true)
    .build();

    let base_armor = s.view(axe).armor;
    s.hero(sven).attack(axe).until_hit_on(axe);
    // Desolator corruption_armor -6; Orb of Corrosion's armor reduction must not stack with it.
    assert_fixed_near(
        base_armor - s.view(axe).armor,
        Fixed::from_int(6),
        Fixed::from_ratio(1, 1000),
        "Orb of Corrosion must not stack with Desolator (items-05 B11)",
    );
}

/// items-04 B-19: Hurricane Pike +100 attack speed buff must apply ONLY when attacking the pushed target,
/// NOT while idle or attacking a different enemy (live Dota 7.42a confirmed: base=idle=other=1.938).
#[test]
fn hurricane_pike_attack_speed_applies_only_to_pushed_target() {
    let (mut s, [sniper, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .level(15)
            .item(ItemId::HURRICANE_PIKE),
        Seat::dire(HeroId::AXE).east(250),
        Seat::dire(HeroId::SVEN).offset(250, 200),
    ])
    .immortal_heroes(true)
    .build();

    let as_base = s.view(sniper).attack_speed;
    s.hero(sniper)
        .use_item_on(ItemId::HURRICANE_PIKE, axe)
        .until_cast();
    s.wait_forced_move_end(sniper);

    s.hero(sniper).attack(sven).until_launched();
    assert_eq!(
        s.view(sniper).attack_speed,
        as_base,
        "Hurricane Pike granted +100 AS while attacking unrelated enemy Sven (items-04 B-19)"
    );
}

/// items-03 B22 & items-04 B-43/B-45: Magic Stick & Magic Wand are `Behavior::IMMEDIATE`
/// and must NOT cancel an active cast point (e.g. Requiem of Souls) when activated
/// (live Dota 7.42a confirmed: `DOTA_ABILITY_BEHAVIOR_IMMEDIATE = true`).
#[test]
fn magic_stick_is_immediate_and_does_not_cancel_cast_point() {
    let (mut s, [sf, bb]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(6)
            .learn(AbilityId::REQUIEM, 1)
            .item(ItemId::MAGIC_STICK),
        Seat::dire(HeroId::BRISTLEBACK)
            .east(200)
            .learn(AbilityId::QUILL_SPRAY, 4),
    ])
    .immortal_heroes(true)
    .build();

    // Charge Magic Stick via enemy Quill Spray.
    s.hero(bb).cast(AbilityId::QUILL_SPRAY).until_cast();
    assert!(
        s.view(sf).item_charges(ItemId::MAGIC_STICK) >= 1,
        "Magic Stick should gain >= 1 charge from Quill Spray"
    );
    s.hero(sf).set_pools(60, 100);

    // Start casting Requiem of Souls (1.67s cast point), then pop Magic Stick mid-cast-point.
    s.hero(sf).cast(AbilityId::REQUIEM);
    s.wait_status(sf, StatusFlags::CASTING);

    s.hero(sf).use_item(ItemId::MAGIC_STICK);
    assert_eq!(
        s.view(sf).item_charges(ItemId::MAGIC_STICK),
        0,
        "Magic Stick did not fire immediately during Requiem cast point (items-04 B-43)"
    );
    s.expect_status(sf, StatusFlags::CASTING);
}

/// items-03 B07: `Behavior::ATTACK` orbs (like Silencer Glaives of Wisdom) must NOT receive
/// `cast_range_bonus` from Keen-Eyed or Aether Lens (live Dota 7.42a confirmed).
#[test]
fn keen_eyed_does_not_extend_attack_orb_cast_range() {
    // Silencer (Intelligence) legitimately crafts Tier 2 Keen-Eyed (+100 cast range) and has
    // Behavior::ATTACK orb Glaives of Wisdom (base attack range 600u + ~48u hulls = ~648u).
    let (mut s, [silencer, axe]) = TestServer::arena([
        Seat::rad(HeroId::SILENCER)
            .learn(AbilityId::GLAIVES_OF_WISDOM, 4)
            .neutral(
                2,
                "item_safety_bubble",
                Some(item("item_enhancement_keen_eyed")),
            ),
        // 710u away: beyond 600u orb range, inside 700u+ with Keen-Eyed.
        Seat::dire(HeroId::AXE).east(710),
    ])
    .immortal_heroes(true)
    .build();

    let pos0 = s.view(silencer).pos;
    s.hero(silencer)
        .cast_on(AbilityId::GLAIVES_OF_WISDOM, axe)
        .until_launched();
    let walked = dist_units(s.view(silencer).pos, pos0);
    assert!(
        walked >= 20,
        "Keen-Eyed extended Behavior::ATTACK orb Glaives of Wisdom reach (walked={walked}u) (items-03 B07)"
    );
}

/// H2-005: Invoker must gain +1 bonus ability point at levels 6, 12, and 18
/// (live Dota 7.42a confirmed: L6=7, L12=14, L18=21).
#[test]
fn invoker_gains_bonus_ability_points_at_levels_6_12_18() {
    let (mut s, [inv, _axe]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER).level(6),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    let q = s.view(inv).ability_slot(AbilityId::QUAS);
    let w = s.view(inv).ability_slot(AbilityId::WEX);
    // Spend 7 skill points at level 6 (4 Quas + 3 Wex).
    let mut spent = 0;
    for slot in [q, q, q, w, w, w, q] {
        if s.hero(inv).try_order(Order::Learn { slot }).is_accepted() {
            spent += 1;
        }
    }
    assert_eq!(
        spent, 7,
        "Invoker at level 6 should have 7 ability points (6 + bonus at L6), could only spend {spent} (H2-005)"
    );
}

/// H2-115: Marci Special Delivery cooldown scales with hero level (`200 - 5*lvl`: 100s at L20)
/// (live Dota 7.42a confirmed: L1=195s, L20=100s).
#[test]
fn marci_special_delivery_cooldown_scales_with_hero_level() {
    let (mut s, [marci, _axe]) = TestServer::arena([
        Seat::rad(HeroId::MARCI).level(20),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    let courier = s.courier(marci).expect("Marci courier");
    let courier_pos = s.unit_view(courier).pos;
    s.hero(marci).at(courier_pos);

    let cast_ok = s
        .hero(marci)
        .try_cast(AbilityId::MARCI_SPECIAL_DELIVERY)
        .is_accepted()
        || s.hero(marci)
            .try_cast_on(AbilityId::MARCI_SPECIAL_DELIVERY, courier)
            .is_accepted();
    assert!(cast_ok, "Marci Special Delivery should cast at L20");
    s.wait_until(secs(2.0), "Special Delivery enters cooldown", |s| {
        !s.view(marci)
            .ability_ready(AbilityId::MARCI_SPECIAL_DELIVERY)
    });
    assert_eq!(
        s.view(marci)
            .ability_cooldown_remaining(AbilityId::MARCI_SPECIAL_DELIVERY),
        secs(100.0),
        "Marci L20 Special Delivery cooldown must be 100s when it starts (`200 - 5*20`) (H2-115)"
    );
}

/// items-03 B17: Force Staff must NOT push a unit trapped inside Faceless Void's Chronosphere
/// (live Dota 7.42a confirmed: `moved_chrono_order = 0`, `fs_cd_after_chrono = 0`).
#[test]
fn force_staff_cannot_push_unit_inside_chronosphere() {
    // Chronosphere centered at RIVER + (350, 0) (radius 500 -> covers RIVER-150..RIVER+850).
    // Sven at RIVER + (100, 0) is inside Chrono; Lion at RIVER + (-250, 0) is OUTSIDE Chrono
    // and only 350u from Sven (< 550u enemy Force Staff range).
    let (mut s, [fv, lion, sven]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID)
            .at(RIVER + Vec2::from_ints(-100, 0))
            .level(6)
            .learn(AbilityId::CHRONOSPHERE, 1),
        Seat::rad(HeroId::LION)
            .at(RIVER + Vec2::from_ints(-250, 0))
            .item(ItemId::FORCE_STAFF),
        Seat::dire(HeroId::SVEN).at(RIVER + Vec2::from_ints(100, 0)),
    ])
    .immortal_heroes(true)
    .build();

    s.hero(fv)
        .cast_on(AbilityId::CHRONOSPHERE, RIVER + Vec2::from_ints(350, 0))
        .until_effect(sven, EffectId::CHRONOSPHERE_FREEZE);
    s.expect_no_effect(lion, EffectId::CHRONOSPHERE_FREEZE);

    let pos0 = s.view(sven).pos;
    let _ = s.hero(lion).try_use_item_on(ItemId::FORCE_STAFF, sven);
    s.advance(secs(0.7));
    assert_eq!(
        dist_units(s.view(sven).pos, pos0),
        0,
        "Force Staff pushed a victim inside Chronosphere (items-03 B17)"
    );
}

/// Dota 7.36a+/7.42a: Force Staff cannot push or break Slark's Pounce Leash on a non-Debuff-Immune
/// target, while activating BKB suppresses Pounce Leash and allows Force Staff to push 600u.
#[test]
#[allow(clippy::float_arithmetic)]
fn force_staff_breaks_slark_pounce_leash() {
    let (mut s, [axe, slark]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .east(180)
            .item(ItemId::FORCE_STAFF)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::SLARK)
            .east(0)
            .level(7)
            .learn(AbilityId::POUNCE, 4)
            .facing(arena_east(180)),
    ])
    .immortal_heroes(true)
    .build();

    s.hero(slark)
        .cast(AbilityId::POUNCE)
        .until_effect(axe, EffectId::POUNCE_LEASH);

    let pos0 = s.view(axe).pos;
    let _ = s.hero(axe).try_use_item_on(ItemId::FORCE_STAFF, axe);
    s.advance(secs(0.1));
    s.expect_effect(axe, EffectId::POUNCE_LEASH);
    assert!(
        dist(s.view(axe).pos, pos0) < 1e-3,
        "Force Staff must NOT displace a non-BKB leashed hero"
    );

    // Activate BKB to suppress non-piercing Pounce Leash, then Force Staff pushes full 600u.
    s.hero(axe).use_item("item_black_king_bar").until_cast();
    s.hero(axe)
        .use_item_on(ItemId::FORCE_STAFF, axe)
        .until_cast();
    s.wait_forced_move_end(axe);
    s.expect_no_effect(axe, EffectId::POUNCE_LEASH);
    let moved = dist(s.view(axe).pos, pos0);
    // item_force_staff push_length 600.
    assert!(
        (moved - 600.0).abs() < 1e-3,
        "Force Staff push under BKB must cover full 600u, got {moved}"
    );
}

/// H2-112: Magnus `Solid Core` (50% knockback resistance) must reduce enemy ability knockbacks
/// (such as Sniper's Concussive Grenade) by 50% vs a normal hero.
#[test]
#[allow(clippy::float_arithmetic)]
fn magnus_solid_core_reduces_enemy_concussive_grenade_knockback_by_half() {
    let (mut s, [magnus, sven, sniper]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR).east(350), // 100u east of impact (8250, 5000)
        Seat::rad(HeroId::SVEN).east(150),      // 100u west of impact (8250, 5000)
        Seat::dire(HeroId::SNIPER).east(0).level(10).shard(),
    ])
    .immortal_heroes(true)
    .build();

    let mag0 = s.view(magnus).pos;
    let sven0 = s.view(sven).pos;
    s.hero(sniper)
        .cast_on(AbilityId::CONCUSSIVE_GRENADE, arena_east(250))
        .until_cast();
    s.wait_forced_move(sven);
    s.wait_forced_move_end(sven);
    s.wait_forced_move_end(magnus);

    let sven_moved = dist(s.view(sven).pos, sven0);
    let mag_moved = dist(s.view(magnus).pos, mag0);
    // sniper_concussive_grenade knockback_distance 475; Solid Core halves it.
    assert!(
        (sven_moved - 475.0).abs() < 1e-3,
        "Sniper Concussive Grenade must knock Sven back 475u, got {sven_moved}"
    );
    assert!(
        (mag_moved - 237.5).abs() < 1e-3,
        "Magnus Solid Core must cut Concussive Grenade knockback by 50% (237.5u), got {mag_moved} (H2-112)"
    );
}

/// items-04 B-06: Harpoon melee pull must bring caster & target within melee attack range (<=175u)
/// (live Dota 7.42a confirmed: Sven+Axe at 700u -> final distance `82.0u`).
#[test]
fn harpoon_melee_pull_closes_within_melee_range() {
    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item(ItemId::HARPOON),
        Seat::dire(HeroId::AXE).east(650), // 650u apart (< 700u cast range)
    ])
    .immortal_heroes(true)
    .build();

    s.hero(sven).use_item_on(ItemId::HARPOON, axe).until_cast();
    s.wait_forced_move(sven);
    s.wait_forced_move_end(sven);
    s.wait_forced_move_end(axe);

    let final_dist = dist_units(s.view(sven).pos, s.view(axe).pos);
    assert!(
        final_dist <= 175,
        "Harpoon melee pull left Sven & Axe {final_dist}u apart (expected <=175u melee range) (items-04 B-06)"
    );
}
