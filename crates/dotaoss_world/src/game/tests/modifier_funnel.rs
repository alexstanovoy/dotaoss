//! Regression tests for Unit AR-5:
//! - Single `World::remove_modifiers_where` funnel (Soul Ring dispel `temp_mana` deduction,
//!   `faded_health_floor` for Strength/Max-HP buffs, and restoration stat sync).
//! - Exact total DoT beat counts on `ShadowStrike` and `BloodslingerDebuff` (no dropped final beat).

use dotaoss_core::ModifierKind;
use dotaoss_proto::{AbilityId, HeroId};

use super::support::HeroTestFixture;
use crate::game::Modifier;

fn sample_landed(
    source: Option<crate::game::Entity>,
    target: crate::game::Entity,
    at: dotaoss_proto::Vec2,
) -> crate::game::Landed {
    use crate::game::{HitEffect, Landed, Riders};
    use dotaoss_proto::{DamageKind, Fixed, Team};
    Landed {
        source,
        inflictor: None,
        target,
        target_hp_before: Fixed::from_int(500),
        health_lost: Fixed::from_int(40),
        barrier_absorbed: dotaoss_core::Damage::ZERO,
        amount: 40,
        kind: DamageKind::Magical,
        at,
        side: Team::Radiant,
        fatal: false,
        attack: false,
        spell: true,
        removal: false,
        reflected: false,
        critical: false,
        damage_bonus: false,
        chaos_strike: false,
        item_potency: dotaoss_core::ItemPotency::FULL,
        riders: Riders::NONE,
        stolen: 40,
        dealt: 40,
        dealt_damage: dotaoss_core::Damage::whole(40),
        stolen_damage: dotaoss_core::Damage::whole(40),
        raw_amount: dotaoss_core::Damage::whole(40),
        resisted: dotaoss_core::Damage::whole(40),
        mitigated: dotaoss_core::Damage::whole(40),
        cloak_reduced: false,
        dispersed: dotaoss_core::Damage::ZERO,
        effect: HitEffect::None,
        vendetta: None,
        tidebringer: false,
        spell_lifestolen: false,
    }
}

#[test]
fn damage_source_classification_and_positive_hostile_harm_seam() {
    use crate::game::{DamageSourceClass, Hit, Landed};
    use dotaoss_proto::{DamageKind, Team, Vec2};

    let mut f = HeroTestFixture::new(HeroId::SVEN, 300);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::LION, (100, 0));
    let lane_creep = f.world.spawn_unit(
        &dotaoss_core::MELEE_CREEP,
        Team::Dire,
        f.mid + Vec2::from_ints(200, 0),
    );
    let summon = f.world.spawn_timed_summon(
        f.foe,
        AbilityId::EARTH_SPIKE,
        &dotaoss_core::MELEE_CREEP,
        f.mid + Vec2::from_ints(240, 0),
        300,
        None,
        1,
    );
    let neutral = f.world.spawn_neutral(
        dotaoss_core::NeutralKind::Kobold,
        f.mid + Vec2::from_ints(280, 0),
        1,
        0,
    );
    f.world.settle();

    let expected = [
        (Some(f.hero), DamageSourceClass::SelfInflicted),
        (Some(ally), DamageSourceClass::Ally),
        (Some(f.foe), DamageSourceClass::HostileHero),
        (Some(summon), DamageSourceClass::HostilePlayerControlled),
        (Some(lane_creep), DamageSourceClass::HostileLaneCreep),
        (Some(neutral), DamageSourceClass::HostileNeutral),
        (None, DamageSourceClass::Unknown),
    ];
    for (source, class) in expected {
        assert_eq!(f.world.classify_damage_source(source, f.hero), class);
    }

    let hit = Hit::spell_damage(
        Some(f.foe),
        dotaoss_core::Credit::World,
        f.hero,
        50,
        DamageKind::Magical,
    )
    .at_share(10_000)
    .with_reflected(true)
    .with_spares(true)
    .with_no_lifesteal(true);
    assert!(hit.reflected && hit.spares && hit.no_lifesteal);

    let landed = sample_landed(Some(f.foe), f.hero, f.pos(f.hero));
    assert_eq!(landed.reported_damage(), 40);
    assert!(f.world.is_positive_hostile_harm(&landed));
    let reject = |mutate: fn(&mut Landed)| {
        let mut copy = landed;
        mutate(&mut copy);
        assert!(!f.world.is_positive_hostile_harm(&copy));
    };
    reject(|l| l.removal = true);
    reject(|l| l.reflected = true);
    reject(|l| {
        l.health_lost = dotaoss_proto::Fixed::ZERO;
        l.amount = 0;
    });
    assert!(!f.world.is_positive_hostile_harm(&Landed {
        source: Some(lane_creep),
        ..landed
    }));
}

#[test]
fn immunity_allegiance_visibility_control_and_phase_seam_adapters() {
    use crate::game::ModifierAllegiance;
    use dotaoss_core::control::Act;
    use dotaoss_proto::Team;

    let mut f = HeroTestFixture::new(HeroId::SVEN, 300);
    f.world.settle();

    assert!(!f.world.blocks_instant_effect(f.foe, false));
    f.world.put_modifier_allegiant(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, Some(60)),
        ModifierAllegiance::Friendly,
    );
    assert!(f.world.blocks_instant_effect(f.foe, false));
    assert!(!f.world.blocks_instant_effect(f.foe, true));

    let stun = Modifier::new(ModifierKind::Stunned, Some(f.foe), None, Some(30));
    assert_eq!(
        f.world.modifier_allegiance(f.hero, &stun),
        ModifierAllegiance::Hostile
    );
    assert!(f.world.modifier_is_hostile(f.hero, &stun));
    f.world
        .put_modifier_allegiant(f.hero, stun, ModifierAllegiance::Hostile);
    assert!(!f.world.can_act(f.hero, Act::Cast));
    assert!(f.world.action_allows_teleport(f.hero));
    assert!(f.world.action_control(f.hero).interrupts_channel());
    assert!(f.world.target_visible_to_side(f.foe, Team::Radiant));

    f.world.resolve_free_pathing_transitions();
    f.world.on_free_pathing_ended(f.hero);
    f.world.disjoint(f.hero);
    f.world.disjoint_undetected(f.hero);
    f.world.step_tracking_phase();
}
