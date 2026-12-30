use dotaoss_core::{ModifierKind, rules};
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, Target};

use super::support::{HeroTestFixture, grant_shard, grant_talent};
use crate::game::CastCx;
use crate::game::kit_ticks::{with_kit_gate_batch, with_kit_gate_checks};
use crate::game::{
    AstralManaSteal, DarkPortraitRecord, DevourPayout, Modifier, RemovalReason, UnitOrder, wire_id,
};

fn drafted_lina() -> HeroTestFixture {
    HeroTestFixture::draft(
        HeroId::LINA,
        [Ab::SLITHEREEN_CRUSH, Ab::BATTLE_HUNGER, Ab::WILD_AXES],
        Ab::OVERGROWTH,
    )
}

#[test]
fn ancient_apparition_frostbite_damages_and_shatters_after_hail_detonates() {
    let mut f = HeroTestFixture::new(HeroId::ANCIENT_APPARITION, 300);
    f.world.set_order(f.hero, UnitOrder::Stand);
    f.world.set_order(f.foe, UnitOrder::Stand);
    f.world.put_modifier(
        f.foe,
        Modifier::new(
            ModifierKind::IceBlast {
                dps: 40,
                kill_pct: 10,
                since: 0,
            },
            Some(f.hero),
            None,
            Some(120),
        ),
    );
    assert!(f.world.ancient_apparition.is_idle());
    assert!(!f.has_effect(f.foe, Ef::COLD_FEET));
    let before = f.hp(f.foe);
    f.world.tick = rules::TICKS_PER_SECOND - 1;
    f.step(1);
    assert!(f.hp(f.foe) < before, "frostbite must still deal damage");

    f.world.health.get_mut(f.foe).unwrap().hp = Fixed::ONE;
    f.step(1);
    assert!(!f.world.alive(f.foe), "frostbite must still shatter");
}

#[test]
fn doom_bringer_devour_pays_bonus_gold_without_shard_charges() {
    let mut f = HeroTestFixture::new(HeroId::DOOM_BRINGER, 300);
    let before = f.world.seats[0].gold;
    f.world.doom_bringer.devour_payouts.push(DevourPayout {
        unit: f.hero,
        bonus_gold: 73,
        ticks_left: 1,
    });
    assert!(f.world.doom_bringer.devour_charges.is_empty());
    f.world.step_kit_effects();
    assert_eq!(f.world.seats[0].gold, before + 73);
    assert!(f.world.doom_bringer.devour_payouts.is_empty());
}

#[test]
fn obsidian_destroyer_astral_mana_steal_expires_without_a_prison() {
    let mut f = HeroTestFixture::new(HeroId::OBSIDIAN_DESTROYER, 300);
    let max_mana = |f: &HeroTestFixture| {
        (
            f.world.stats.get(f.hero).unwrap().max_mana,
            f.world.stats.get(f.foe).unwrap().max_mana,
        )
    };
    let original = max_mana(&f);
    for (wearer, amount) in [(f.hero, 50), (f.foe, -50)] {
        f.world
            .obsidian_destroyer
            .mana_steals
            .push(AstralManaSteal {
                wearer,
                caster: f.hero,
                amount,
                expires_tick: 2,
            });
    }
    f.world.refresh_stats();
    let stolen = max_mana(&f);
    assert!(stolen.0 > original.0 && stolen.1 < original.1);

    f.world.tick = 2;
    assert!(f.world.obsidian_destroyer.prisons.is_empty());
    f.world.step_kit_effects();
    assert!(f.world.obsidian_destroyer.mana_steals.is_empty());
    assert_eq!(max_mana(&f), original);
}

#[test]
fn sniper_prunes_old_shrapnel_contacts() {
    let mut f = HeroTestFixture::new(HeroId::SNIPER, 300);
    f.world.sniper.shrapnel_last_hit.push((f.foe, 0));
    f.world.tick = rules::TICKS_PER_SECOND;
    f.world.step_kit_effects();
    assert!(f.world.sniper.shrapnel_last_hit.is_empty());
}

#[test]
fn slardar_puddle_expires_on_drafted_body_without_seaborn_sentinel() {
    let mut f = drafted_lina();
    assert!(!f.world.has_ability_or_innate(f.hero, Ab::SEABORN_SENTINEL));
    assert!(
        f.world
            .cast_slithereen_crush(CastCx::at_level(
                f.hero,
                Ab::SLITHEREEN_CRUSH,
                0,
                Target::None
            ))
            .is_some()
    );
    let puddle = f
        .world
        .owned_effects
        .records
        .ground_zones
        .iter_mut()
        .find_map(|zone| zone.water.as_mut())
        .expect("one puddle");
    puddle.expires_at = f.world.tick + 1;
    f.step(1);
    assert!(
        f.world
            .owned_effects
            .records
            .ground_zones
            .iter()
            .all(|zone| zone.water.is_none())
    );
}

#[test]
fn treant_eye_charges_restore_on_drafted_body_without_natures_guise() {
    let mut f = drafted_lina();
    grant_shard(&mut f.world, f.hero);
    assert!(f.world.has_ability_slot(f.hero, Ab::EYES_IN_THE_FOREST));
    assert!(!f.world.has_ability_or_innate(f.hero, Ab::NATURES_GUISE));
    let max_charges = f
        .world
        .remaining_charges(f.hero, Ab::EYES_IN_THE_FOREST)
        .expect("Eyes in the Forest charge pool");
    assert_eq!(
        max_charges, 2,
        "AbilityCharges of treant_eyes_in_the_forest"
    );
    for _ in 0..max_charges {
        assert!(
            f.world
                .consume_ability_charge(f.hero, Ab::EYES_IN_THE_FOREST)
                .is_some()
        );
    }
    let entry = f
        .world
        .death_prophet
        .charges
        .iter_mut()
        .find(|slot| slot.owner == f.hero && slot.ability == Ab::EYES_IN_THE_FOREST)
        .expect("Eyes in the Forest charge slot");
    assert_eq!(entry.charges, 0);
    entry.recharge_left = 1;
    f.world.step_ability_clocks();
    assert_eq!(
        f.world.remaining_charges(f.hero, Ab::EYES_IN_THE_FOREST),
        Some(1)
    );
    let slot = f
        .world
        .abilities
        .get(f.hero)
        .unwrap()
        .slots
        .iter()
        .copied()
        .find(|s| s.id == Ab::EYES_IN_THE_FOREST)
        .expect("Eyes in the Forest ability slot");
    let (charges, restore_ticks) = f.world.project_ability_charges(f.hero, &slot);
    assert_eq!(charges, 1);
    // AbilityChargeRestoreTime is 135 s; the clock is already running for the missing charge.
    assert!(restore_ticks > 0 && restore_ticks <= 135 * 30);
}

#[test]
fn broodmother_prunes_spiderling_marks_after_the_debuff_expires() {
    let mut f = HeroTestFixture::new(HeroId::BROODMOTHER, 150);
    assert!(
        f.world
            .cast_spawn_spiderlings(CastCx::at_level(
                f.hero,
                Ab::SPAWN_SPIDERLINGS,
                0,
                Target::Unit(wire_id(f.foe))
            ))
            .is_some()
    );
    f.step(15);
    assert_eq!(f.world.broodmother.spiderling_marks.len(), 1);
    f.world
        .remove_modifiers_where(f.foe, RemovalReason::Expired, |held| {
            held.kind.effect_id() == Ef::SPAWN_SPIDERLINGS
        });
    assert_eq!(f.world.broodmother.spiderling_marks.len(), 1);
    f.world.step_kit_effects();
    assert!(f.world.broodmother.spiderling_marks.is_empty());
}

#[test]
fn grimstroke_prunes_dead_portraits_without_other_runtime_spells() {
    let mut f = HeroTestFixture::new(HeroId::GRIMSTROKE, 300);
    f.world.grimstroke.portraits.push(DarkPortraitRecord {
        owner: f.hero,
        illusion: f.foe,
    });
    f.world.health.get_mut(f.foe).unwrap().hp = Fixed::ZERO;
    f.world.step_kit_effects();
    assert!(f.world.grimstroke.portraits.is_empty());
}

#[test]
fn beastmaster_retires_a_razorback_on_drafted_body_after_its_grant_ends() {
    let mut f = drafted_lina();
    assert!(!f.world.has_ability_or_innate(f.hero, Ab::INNER_BEAST));
    assert_eq!(f.world.carried_level(f.hero, Ab::SUMMON_RAZORBACK), 0);
    assert!(
        f.world
            .cast_summon_razorback(CastCx::at_level(
                f.hero,
                Ab::SUMMON_RAZORBACK,
                0,
                Target::None
            ))
            .is_some()
    );
    let beast = f
        .world
        .timed_summons
        .iter()
        .find(|summon| summon.ability == Ab::SUMMON_RAZORBACK)
        .expect("cast creates tracked Razorback")
        .entity;
    assert!(f.world.beastmaster.is_idle());

    f.world.step_kit_effects();
    assert!(!f.world.entities.contains(beast));
    assert!(
        !f.world
            .timed_summons
            .iter()
            .any(|summon| summon.entity == beast)
    );
}

#[test]
fn axe_talent_opens_kit_gate_without_battle_hunger() {
    use crate::game::carriers::Carrier;
    let mut f = HeroTestFixture::new(HeroId::AXE, 300);
    grant_talent(
        &mut f.world,
        f.hero,
        dotaoss_core::Talent::BattleHungerMoveSpeed,
    );
    f.world
        .abilities
        .get_mut(f.hero)
        .unwrap()
        .slots
        .retain(|slot| slot.id != Ab::BATTLE_HUNGER);
    assert!(!f.world.has_carriers(&[Carrier::Ability(Ab::BATTLE_HUNGER)]));
    assert!(
        f.world
            .has_carriers(&[Carrier::BattleHungerMoveSpeedTalent])
    );
    f.world.assert_carrier_index();
}

#[test]
fn undying_bite_passes_kit_gate_checks() {
    with_kit_gate_checks(|| {
        let mut f = HeroTestFixture::new(HeroId::UNDYING, 250);
        f.world.set_order(f.hero, UnitOrder::Stand);
        f.world.set_order(f.foe, UnitOrder::Stand);
        grant_shard(&mut f.world, f.hero);
        let hp_before = f.hp(f.foe);
        assert!(
            f.world
                .cast_undying_bite(CastCx::at_level(
                    f.hero,
                    Ab::UNDYING_BITE,
                    0,
                    Target::Unit(wire_id(f.foe)),
                ))
                .is_some()
        );
        f.step(12);
        assert!(
            f.hp(f.foe) < hp_before,
            "Undying Bite must deal damage under kit-gate verification"
        );
        assert!(
            f.has_effect(f.foe, Ef::UNDYING_BITE),
            "Undying Bite must apply its debuff under kit-gate verification"
        );
    });
}

#[test]
fn undying_tombstone_passes_kit_gate_checks() {
    with_kit_gate_checks(|| {
        let mut f = HeroTestFixture::new(HeroId::UNDYING, 250);
        f.world.set_order(f.hero, UnitOrder::Stand);
        f.world.set_order(f.foe, UnitOrder::Stand);
        let pos = f.world.pos(f.hero).expect("Undying pos");
        assert!(
            f.world
                .cast_tombstone(CastCx::at_level(f.hero, Ab::TOMBSTONE, 0, Target::Pos(pos),))
                .is_some()
        );
        f.step(130);
        assert!(
            f.world
                .timed_summons
                .iter()
                .any(|summon| summon.ability == Ab::UNDYING_BITE && summon.owner == f.hero),
            "Tombstone must spawn zombie waves under kit-gate verification"
        );
    });
}

#[test]
fn kit_gate_oracle_covers_review_regressions_and_cross_kit_ability_draft() {
    with_kit_gate_checks(|| {
        ancient_apparition_frostbite_damages_and_shatters_after_hail_detonates();
        doom_bringer_devour_pays_bonus_gold_without_shard_charges();
        obsidian_destroyer_astral_mana_steal_expires_without_a_prison();
        sniper_prunes_old_shrapnel_contacts();
        slardar_puddle_expires_on_drafted_body_without_seaborn_sentinel();
        treant_eye_charges_restore_on_drafted_body_without_natures_guise();
        broodmother_prunes_spiderling_marks_after_the_debuff_expires();
        grimstroke_prunes_dead_portraits_without_other_runtime_spells();
        beastmaster_retires_a_razorback_on_drafted_body_after_its_grant_ends();
        axe_talent_opens_kit_gate_without_battle_hunger();
        undying_bite_passes_kit_gate_checks();
        undying_tombstone_passes_kit_gate_checks();
        super::ability_draft::lina_ticks_drafted_battle_hunger_and_procs_counter_helix();
    });
}

#[test]
#[should_panic(expected = "skipped probe changed world state")]
fn kit_gate_oracle_rejects_a_state_change() {
    with_kit_gate_checks(|| {
        crate::game::World::new(&crate::KITS)
            .verify_skipped_kit_tick("probe", |world| world.tick += 1);
    });
}

#[test]
#[should_panic(expected = "skipped kit batch (2 kits: clean..=mutator) changed world state")]
fn kit_gate_batch_rejects_a_state_change_inside_a_multi_kit_run() {
    with_kit_gate_checks(|| {
        let mut world = crate::game::World::new(&crate::KITS);
        let _ = with_kit_gate_batch(|| {
            world.record_skipped_kit_tick("clean", |_| {});
            world.record_skipped_kit_tick("mutator", |world| world.tick += 1);
            world.flush_kit_gate_batch();
        });
    });
}

#[test]
fn kit_gate_batch_hashes_once_per_contiguous_skipped_run() {
    with_kit_gate_checks(|| {
        let mut world = crate::game::World::new(&crate::KITS);
        let hash_calls = world.step_kit_effects_batched();
        assert!(
            hash_calls > 0 && hash_calls <= 8,
            "expected batched skipped-kit verification to hash once per contiguous run (<= 8 calls), got {hash_calls}"
        );
    });
}

#[test]
fn carrier_index_clears_a_freed_slot_without_table_writes() {
    use crate::game::carriers::Carrier;
    let mut f = drafted_lina();
    let book = f.world.abilities.get_mut(f.hero).unwrap();
    let hunger = book
        .slots
        .iter_mut()
        .find(|slot| slot.id == Ab::BATTLE_HUNGER)
        .unwrap();
    hunger.level = 1;
    assert!(f.world.has_carriers(&[Carrier::Ability(Ab::BATTLE_HUNGER)]));
    assert!(f.world.entities.free(f.hero));
    assert!(!f.world.has_carriers(&[Carrier::Ability(Ab::BATTLE_HUNGER)]));
    f.world.assert_carrier_index();
}
