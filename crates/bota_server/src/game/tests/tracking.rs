//! Wire projection tests for [`crate::game::TrackingProjectile`] (`R0.2`) and
//! cast-range motion buffer (`C1`) checks across heroes #7..#16.

use bota_core::{ModifierKind, rules};
use bota_proto::{
    AbilityId, HeroId, Inflictor, ItemId, ItemSlot, Order, SlotId, Target, Team, Vec2,
};

use crate::game::tests::hero_harness::{HeroTestFixture, give_item, grant_shard};
use crate::game::{Modifier, TrackingPayload, TrackingProjectile, wire_id};

#[test]
fn tracking_projectiles_project_to_world_view_with_exact_inflictor() {
    // Verify QoP Shadow Strike, QoP Scream of Pain, Necro Death Pulse,
    // Sniper Assassinate, Tide Gush, and Viper Strike all appear in
    // `WorldView::projectiles` with the exact right `Inflictor`.
    let cases: &[(HeroId, u8, bool, AbilityId)] = &[
        (HeroId::QUEEN_OF_PAIN, 0, true, AbilityId::SHADOW_STRIKE),
        (HeroId::QUEEN_OF_PAIN, 2, false, AbilityId::SCREAM_OF_PAIN),
        (HeroId::NECROPHOS, 0, false, AbilityId::DEATH_PULSE),
        (HeroId::SNIPER, 4, true, AbilityId::ASSASSINATE),
        (HeroId::TIDEHUNTER, 0, true, AbilityId::GUSH),
        (HeroId::VIPER, 4, true, AbilityId::VIPER_STRIKE),
    ];

    for &(hero, slot, unit_targeted, expected_ability) in cases {
        let mut f = HeroTestFixture::new(hero, 400);
        f.set_level_and_skills(f.hero, 6, [1, 1, 1, 1]);
        if let Some(book) = f.world.abilities.get_mut(f.hero)
            && let Some(s) = book.slots.get_mut(usize::from(slot))
        {
            s.level = 1;
        }
        let target = if unit_targeted {
            Target::Unit(wire_id(f.foe))
        } else {
            Target::None
        };
        f.cast(0, slot, target);

        let mut saw_in_view = false;
        for _ in 0..75 {
            f.step(1);
            let view = f.world.view(Team::Radiant);
            if view
                .projectiles
                .iter()
                .any(|p| p.inflictor == Some(Inflictor::Ability(expected_ability)))
            {
                saw_in_view = true;
                break;
            }
        }
        assert!(
            saw_in_view,
            "{hero:?} ability {expected_ability:?} tracking projectile must appear in WorldView::projectiles"
        );
    }

    // Also verify ItemEffect and ConcussiveGrenade wire projection (ConcussiveGrenade has target: None).
    let mut f = HeroTestFixture::new(HeroId::SNIPER, 450);
    grant_shard(&mut f.world, f.hero);
    let from = f.world.pos(f.hero).expect("hero pos");
    let to = f.world.pos(f.foe).expect("foe pos");
    let item_id = ItemId(100);
    f.world.spawn_tracking_projectile(
        from,
        Team::Radiant,
        TrackingProjectile {
            owner: f.hero,
            target: f.foe,
            last_pos: to,
            speed: 1500,
            disjointable: true,
            payload: TrackingPayload::ItemEffect {
                item: item_id,
                source_team: Team::Radiant,
                blockable: true,
                reflected: false,
            },
        },
    );
    f.world.spawn_tracking_projectile(
        from,
        Team::Radiant,
        TrackingProjectile {
            owner: f.hero,
            target: f.hero,
            last_pos: to,
            speed: rules::CONCUSSIVE_GRENADE_SPEED,
            disjointable: false,
            payload: TrackingPayload::ConcussiveGrenade {
                damage: rules::CONCUSSIVE_GRENADE_DAMAGE,
                radius: rules::CONCUSSIVE_GRENADE_RADIUS,
                kb_dist: rules::CONCUSSIVE_GRENADE_KNOCKBACK_DISTANCE,
                damage_amp_bp: rules::NOMINAL_BP,
                source_team: Team::Radiant,
            },
        },
    );
    let view = f.world.view(Team::Radiant);
    assert!(
        view.projectiles
            .iter()
            .any(|p| p.inflictor == Some(Inflictor::Item(item_id))),
        "ItemEffect tracking projectile must project with Inflictor::Item"
    );
    let grenade = view
        .projectiles
        .iter()
        .find(|p| p.inflictor == Some(Inflictor::Ability(AbilityId::CONCUSSIVE_GRENADE)))
        .expect("ConcussiveGrenade must project to WorldView::projectiles");
    assert_eq!(
        grenade.target, None,
        "ground-targeted ConcussiveGrenade must not report dummy target"
    );
}

#[test]
fn cast_range_motion_buffer_allows_250u_on_cast_point_completion() {
    assert_eq!(rules::CAST_RANGE_MOTION_BUFFER, 250);

    // 1. Unit-targeted ability via `resolve_ability_unit_target` (Tidehunter Gush: 700 range, 0.3s cp).
    // Start at 650u (in range), then move foe 150u past cast range during windup (within +250u buffer).
    let mut f = HeroTestFixture::new(HeroId::TIDEHUNTER, 650);
    f.set_level_and_skills(f.hero, 3, [1, 0, 0, 0]);
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    f.step(2); // mid cast-point windup
    f.world.transform.get_mut(f.foe).expect("foe").pos = f.mid + Vec2::from_ints(850, 0);
    f.step(12);
    assert!(
        f.world.entities.iter().any(|e| {
            f.world
                .tracking
                .get(e)
                .is_some_and(|p| p.payload.inflictor() == Inflictor::Ability(AbilityId::GUSH))
        }),
        "Gush must complete cast when target moves 150u past base cast range (within +250u buffer)"
    );

    // Move foe 350u past base cast range (beyond hulls + 250u buffer) -> cast refused.
    let mut f2 = HeroTestFixture::new(HeroId::TIDEHUNTER, 650);
    f2.set_level_and_skills(f2.hero, 3, [1, 0, 0, 0]);
    f2.cast(0, 0, Target::Unit(wire_id(f2.foe)));
    f2.step(2);
    f2.world.transform.get_mut(f2.foe).expect("foe").pos = f2.mid + Vec2::from_ints(1050, 0);
    f2.step(12);
    assert!(
        !f2.world.entities.iter().any(|e| {
            f2.world
                .tracking
                .get(e)
                .is_some_and(|p| p.payload.inflictor() == Inflictor::Ability(AbilityId::GUSH))
        }),
        "Gush must be refused when target moves beyond cast_range + hulls + 250u buffer"
    );

    // 2. Direct cast-range re-check (Viper Poison Attack: 575 + 25 = 600 range; +250u motion buffer).
    let mut fv = HeroTestFixture::new(HeroId::VIPER, 580);
    fv.set_level_and_skills(fv.hero, 3, [1, 0, 0, 0]);
    fv.world.transform.get_mut(fv.foe).expect("foe").pos = fv.mid + Vec2::from_ints(750, 0);
    assert!(
        fv.world
            .cast_poison_attack(fv.hero, 0, Target::Unit(wire_id(fv.foe))),
        "Viper manual Poison Attack must accept target within +250u cast-range motion buffer"
    );
}

#[test]
fn aoe_gleipnir_on_invisible_enemy_projects_zero_projectiles_to_caster_team() {
    let mut f = HeroTestFixture::new(HeroId::SNIPER, 400);
    let gungir = bota_core::ITEMS
        .iter()
        .find(|i| i.key == "item_gungir")
        .expect("item_gungir")
        .id;
    give_item(&mut f.world, f.hero, SlotId(0), gungir);
    let max_mana = f.world.stats.get(f.hero).expect("stats").max_mana;
    f.world.mana.get_mut(f.hero).expect("mana").mana = max_mana;
    f.world.all_vision = false;
    f.world.put_modifier(
        f.foe,
        Modifier::new(
            ModifierKind::ShadowDance { bonus_as: 0 },
            Some(f.foe),
            None,
            Some(300),
        ),
    );
    f.world.refresh_stats();
    f.world.refresh_sight();
    assert!(
        !f.world.shows(Team::Radiant, f.foe),
        "foe must be hidden from Radiant before Gleipnir cast"
    );

    let foe_pos = f.world.pos(f.foe).expect("foe pos");
    f.order(
        0,
        Order::Use {
            slot: ItemSlot(0),
            target: Target::Pos(foe_pos),
        },
    );
    f.step(2);
    assert!(
        !f.world.shows(Team::Radiant, f.foe),
        "foe must remain hidden from Radiant while Gleipnir is in flight"
    );
    assert!(
        f.world.entities.iter().any(|e| {
            f.world.tracking.get(e).is_some_and(|p| {
                matches!(
                    p.payload,
                    TrackingPayload::ItemEffect {
                        blockable: false,
                        ..
                    }
                )
            })
        }),
        "Gleipnir AoE tracking projectile must be in flight towards unseen foe"
    );
    let radiant_view = f.world.view(Team::Radiant);
    assert!(
        radiant_view.projectiles.is_empty(),
        "AoE Gleipnir projectile targeting an unseen enemy must NOT leak into caster team view (got {:?})",
        radiant_view.projectiles
    );
}

#[test]
fn non_piercing_magical_spell_projectile_hits_bkb_with_dormant_debuff_and_non_piercing_hit() {
    let mut f = HeroTestFixture::new(HeroId::SVEN, 300);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, Some(30)),
    );
    f.world.refresh_stats();
    let from = f.pos(f.hero);
    let to = f.pos(f.foe);
    f.world.spawn_tracking_projectile(
        from,
        Team::Radiant,
        TrackingProjectile {
            owner: f.hero,
            target: f.foe,
            last_pos: to,
            speed: 3000,
            disjointable: true,
            payload: TrackingPayload::SpellHit {
                ability: AbilityId::DRAGON_TAIL,
                damage: 200,
                damage_kind: bota_proto::DamageKind::Magical,
                damage_amp_bp: rules::NOMINAL_BP,
                stun_ticks: 90,
                modifier: None,
                modifier_ticks: 0,
                aoe_radius: 0,
                pierces_bkb: false,
                blockable: false,
                reflected: false,
                source_team: Team::Radiant,
                lance_summon: None,
            },
        },
    );
    let events: Vec<_> = (0..5).flat_map(|_| f.world.step()).collect();
    // The 200 Magical packet pays Pudge’s 27% resistance and Avatar’s 60%.
    assert_eq!(
        super::hero_harness::damage_from(
            &events,
            f.hero,
            f.foe,
            Some(bota_proto::Inflictor::Ability(AbilityId::DRAGON_TAIL))
        ),
        Some(59)
    );
    assert!(
        !f.world.held(f.foe),
        "stun debuff must remain dormant while Debuff Immunity is active"
    );
    f.step(30);
    assert!(
        f.world.held(f.foe),
        "dormant stun must activate once Debuff Immunity expires"
    );
}

#[test]
fn magical_splash_tracking_skips_spell_immune_courier() {
    let mut f = HeroTestFixture::new(HeroId::SVEN, 300);
    let courier = f.world.spawn_unit(
        &bota_core::COURIER,
        Team::Dire,
        f.pos(f.foe) + Vec2::from_ints(50, 0),
    );
    f.world.refresh_stats();
    let courier_hp = f.hp(courier);
    f.world.spawn_tracking_projectile(
        f.pos(f.hero),
        Team::Radiant,
        TrackingProjectile {
            owner: f.hero,
            target: f.foe,
            last_pos: f.pos(f.foe),
            speed: 3000,
            disjointable: false,
            payload: TrackingPayload::SpellHit {
                ability: AbilityId::DRAGON_TAIL,
                damage: 200,
                damage_kind: bota_proto::DamageKind::Magical,
                damage_amp_bp: rules::NOMINAL_BP,
                stun_ticks: 0,
                modifier: None,
                modifier_ticks: 0,
                aoe_radius: 300,
                pierces_bkb: false,
                blockable: false,
                reflected: false,
                source_team: Team::Radiant,
                lance_summon: None,
            },
        },
    );
    f.step(5);
    assert_eq!(
        f.hp(courier),
        courier_hp,
        "spell-immune courier must remain immune to generic non-piercing Magical splash"
    );
}

#[test]
fn non_piercing_physical_concoction_tracking_hits_avatar() {
    let mut f = HeroTestFixture::new(HeroId::SVEN, 300);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, Some(30)),
    );
    f.world.refresh_stats();
    f.world.spawn_tracking_projectile(
        f.pos(f.hero),
        Team::Radiant,
        TrackingProjectile {
            owner: f.hero,
            target: f.foe,
            last_pos: f.pos(f.foe),
            speed: 3000,
            disjointable: false,
            payload: TrackingPayload::SpellHit {
                ability: AbilityId::UNSTABLE_CONCOCTION,
                damage: 250,
                damage_kind: bota_proto::DamageKind::Physical,
                damage_amp_bp: rules::NOMINAL_BP,
                stun_ticks: 90,
                modifier: None,
                modifier_ticks: 0,
                aoe_radius: 250,
                pierces_bkb: false,
                blockable: false,
                reflected: false,
                source_team: Team::Radiant,
                lance_summon: None,
            },
        },
    );
    let events: Vec<_> = (0..5).flat_map(|_| f.world.step()).collect();
    // The 250 Physical packet faces 13/6 armor, unaffected by Avatar.
    assert_eq!(
        super::hero_harness::damage_from(
            &events,
            f.hero,
            f.foe,
            Some(bota_proto::Inflictor::Ability(
                AbilityId::UNSTABLE_CONCOCTION
            ))
        ),
        Some(222)
    );
    assert!(!f.world.held(f.foe), "stun stays dormant during Avatar");
    f.step(30);
    assert!(f.world.held(f.foe), "dormant stun activates after Avatar");
}
