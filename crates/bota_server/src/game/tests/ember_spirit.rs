//! End-to-end tests for Ember Spirit (`npc_dota_hero_ember_spirit`).

use bota_core::ModifierKind as Mk;
use bota_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, HeroId, Inflictor, ItemId, TalentSlot,
    Target, Team, Vec2,
};

use super::hero_harness::{HeroTestFixture, grant_scepter, grant_shard};
use crate::game::{Entity, Hit, Modifier, World};

fn set_ember_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    Ab::SEARING_CHAINS => q,
                    Ab::SLEIGHT_OF_FIST => w,
                    Ab::FLAME_GUARD => e,
                    Ab::FIRE_REMNANT => r,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
    f.world.sync_shard_abilities();
}

fn learn_slot(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

#[test]
fn ember_spirit_spawn_stats_and_immolation_innate_and_shard() {
    let mut f = HeroTestFixture::new(HeroId::EMBER_SPIRIT, 180);
    let s1 = f.world.stats.get(f.hero).copied().unwrap();
    assert_eq!(s1.attributes.strength, Fixed::from_int(21));
    assert_eq!(s1.attributes.agility, Fixed::from_int(21));
    assert_eq!(s1.attributes.intelligence, Fixed::from_int(20));
    assert_eq!(s1.move_speed, Fixed::from_int(295));
    assert_eq!(f.world.carried_level(f.hero, Ab::IMMOLATION), 1);

    // Disarm both heroes so only Immolation burn affects HP.
    f.world.apply_ability_mod(
        f.hero,
        Mk::Disarmed,
        Some(f.foe),
        Ab::SEARING_CHAINS,
        Some(300),
    );
    f.world.apply_ability_mod(
        f.foe,
        Mk::Disarmed,
        Some(f.hero),
        Ab::SEARING_CHAINS,
        Some(300),
    );
    f.world.set_order(f.hero, crate::game::UnitOrder::Hold);
    f.world.set_order(f.foe, crate::game::UnitOrder::Hold);
    // Immolation burns nearby enemy every 0.2s (6 ticks).
    let hp_before = f.hp(f.foe);
    f.step(30);
    assert!(
        f.hp(f.foe) < hp_before,
        "Immolation innate must burn enemies within 200u"
    );

    // Break disables Immolation burn.
    f.world.apply_ability_mod(
        f.hero,
        Mk::Broken,
        Some(f.foe),
        Ab::SEARING_CHAINS,
        Some(90),
    );
    f.world.ensure_stats(f.hero);
    let hp_broken = f.hp(f.foe);
    f.step(30);
    assert!(
        f.hp(f.foe) >= hp_broken,
        "Broken Ember Spirit must not deal Immolation damage"
    );

    // Shard expands Immolation radius (200 -> 350) and applies Immolation around active Fire Remnants.
    let mut f2 = HeroTestFixture::new(HeroId::EMBER_SPIRIT, 800);
    set_ember_skills(&mut f2, 12, 0, 0, 0, 1);
    grant_shard(&mut f2.world, f2.hero);
    let foe_pos = f2.pos(f2.foe);
    let hp_start = f2.hp(f2.foe);
    f2.world.apply_ability_mod(
        f2.hero,
        Mk::Broken,
        Some(f2.foe),
        Ab::SEARING_CHAINS,
        Some(90),
    );
    f2.world.ensure_stats(f2.hero);
    // Cast Fire Remnant (slot 5) onto foe 800u away.
    f2.cast(0, 5, Target::Pos(foe_pos));
    f2.step(45);
    assert!(
        f2.hp(f2.foe) < hp_start,
        "Shard Fire Remnant burns with Immolation through Break"
    );
}

#[test]
fn searing_chains_roots_deals_dot_and_picks_only_eligible_units() {
    let mut f = HeroTestFixture::new(HeroId::EMBER_SPIRIT, 250);
    set_ember_skills(&mut f, 7, 4, 0, 0, 0);
    let foe2 = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (200, 100));
    let hp1 = f.hp(f.foe);
    let hp2 = f.hp(foe2);

    f.cast(0, 0, Target::None);
    f.step(40);
    assert!(f.has_effect(f.foe, Ef::SEARING_CHAINS));
    assert!(f.has_effect(foe2, Ef::SEARING_CHAINS));
    assert!(f.world.rooted(f.foe));
    assert!(f.hp(f.foe) < hp1);
    assert!(f.hp(foe2) < hp2);

    let mut f2 = HeroTestFixture::new(HeroId::EMBER_SPIRIT, 250);
    set_ember_skills(&mut f2, 20, 4, 0, 0, 0);
    learn_slot(&mut f2.world, f2.hero, 2);
    learn_slot(&mut f2.world, f2.hero, 4);
    let hidden = f2.spawn_seated(2, Team::Dire, HeroId::SVEN, (280, 0));
    let visible = f2.spawn_seated(3, Team::Dire, HeroId::AXE, (300, 60));
    let other = f2.spawn_seated(4, Team::Dire, HeroId::LION, (340, -60));
    f2.world.apply_ability_mod(
        f2.foe,
        Mk::SpellImmunity,
        Some(f2.foe),
        Ab::SEARING_CHAINS,
        Some(30),
    );
    f2.world.apply_ability_mod(
        hidden,
        Mk::ItemInvis {
            effect: Ef::SHADOW_BLADE_INVIS,
            fade_left: 0,
            move_pct: 0,
            backstab_damage: 0,
            break_ticks: 0,
            magic_barrier_left: 0,
            phased: false,
        },
        Some(hidden),
        Ab::SEARING_CHAINS,
        Some(50),
    );
    for unit in [f2.hero, f2.foe, hidden, visible, other] {
        f2.world.set_order(unit, crate::game::UnitOrder::Hold);
        f2.world.apply_ability_mod(
            unit,
            Mk::Disarmed,
            Some(unit),
            Ab::SEARING_CHAINS,
            Some(100),
        );
        f2.world.ensure_stats(unit);
    }
    let excluded = [(f2.foe, f2.hp(f2.foe)), (hidden, f2.hp(hidden))];
    f2.cast(0, 0, Target::None);
    f2.step(35);
    for (unit, hp) in excluded {
        assert_eq!(f2.hp(unit), hp);
        assert!(!f2.has_effect(unit, Ef::SEARING_CHAINS));
        assert!(!f2.world.rooted(unit));
    }
    for unit in [visible, other] {
        assert!(f2.world.rooted(unit));
        assert!(f2.hp(unit) < f2.max_hp(unit));
    }
}

#[test]
fn sleight_of_fist_slashes_invulnerably_returns_and_supports_l25r_charges() {
    let mut f = HeroTestFixture::new(HeroId::EMBER_SPIRIT, 400);
    set_ember_skills(&mut f, 7, 4, 4, 0, 0);
    let foe2 = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (450, 80));
    let start_pos = f.pos(f.hero);
    let hp1 = f.hp(f.foe);
    let hp2 = f.hp(foe2);

    f.cast(0, 1, Target::Pos(f.pos(f.foe)));
    f.step(2);
    assert!(f.has_effect(f.hero, Ef::SLEIGHT_OF_FIST_CASTER));
    assert!(f.world.stats.get(f.hero).unwrap().invulnerable);
    // Can cast Searing Chains during Sleight of Fist!
    f.cast(0, 0, Target::None);
    for _ in 0..30 {
        f.step(1);
        if !f.has_effect(f.hero, Ef::SLEIGHT_OF_FIST_CASTER) {
            break;
        }
    }

    assert!(!f.has_effect(f.hero, Ef::SLEIGHT_OF_FIST_CASTER));
    assert!(f.hp(f.foe) < hp1, "Sleight of Fist must slash first foe");
    assert!(f.hp(foe2) < hp2, "Sleight of Fist must slash second foe");
    assert!(
        f.pos(f.hero).within(start_pos, Fixed::from_int(32)),
        "Ember Spirit must return to start position after Sleight of Fist"
    );

    // L25R grants 2 Sleight of Fist charges.
    set_ember_skills(&mut f, 25, 4, 4, 0, 0);
    learn_slot(&mut f.world, f.hero, 7); // L25R
    f.world.refresh_cooldowns(f.hero, false);
    assert_eq!(
        f.world
            .remaining_charges(f.hero, Ab::SLEIGHT_OF_FIST)
            .unwrap_or(0),
        2
    );
    f.cast(0, 1, Target::Pos(f.pos(f.foe)));
    f.step(5);
    assert_eq!(
        f.world
            .remaining_charges(f.hero, Ab::SLEIGHT_OF_FIST)
            .unwrap_or(0),
        1
    );
}

/// An Ember fixture that sees only what its own team's eyes show.
fn ember_with_own_sight() -> HeroTestFixture {
    let mut f = HeroTestFixture::new(HeroId::EMBER_SPIRIT, 400);
    f.world.all_vision = false;
    set_ember_skills(&mut f, 7, 0, 4, 0, 0);
    f
}

fn turn_invisible(f: &mut HeroTestFixture, unit: Entity) {
    f.world.put_modifier(
        unit,
        Modifier::new(
            Mk::ItemInvis {
                effect: Ef::SHADOW_BLADE_INVIS,
                fade_left: 0,
                move_pct: 0,
                backstab_damage: 0,
                break_ticks: 0,
                magic_barrier_left: 0,
                phased: false,
            },
            Some(unit),
            Some(Inflictor::Item(ItemId::SHADOW_BLADE)),
            Some(300),
        ),
    );
    f.world.refresh_stats();
    f.world.refresh_sight();
    assert!(!f.world.can_see(Team::Radiant, unit));
}

/// Steps through a whole Sleight, failing if Ember ever stands beside `hidden`: a slash on an
/// unseen unit both damages it and tells Ember where it is.
fn sleight_never_reaches(f: &mut HeroTestFixture, hidden: Entity) {
    for _ in 0..60 {
        assert!(
            !f.pos(f.hero).within(f.pos(hidden), Fixed::from_int(50)),
            "Sleight of Fist slashed a unit its team cannot see"
        );
        f.step(1);
    }
    assert!(!f.has_effect(f.hero, Ef::SLEIGHT_OF_FIST_CASTER));
}

#[test]
fn sleight_of_fist_ignores_an_enemy_its_team_cannot_see() {
    let mut f = ember_with_own_sight();
    let hidden = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (450, 80));
    turn_invisible(&mut f, hidden);
    let hidden_hp = f.hp(hidden);
    let foe_hp = f.hp(f.foe);

    f.cast(0, 1, Target::Pos(f.pos(f.foe)));
    sleight_never_reaches(&mut f, hidden);
    assert_eq!(f.hp(hidden), hidden_hp);
    assert!(f.hp(f.foe) < foe_hp, "the seen foe is still slashed");
}

#[test]
fn sleight_of_fist_skips_a_victim_that_turns_invisible_mid_sleight() {
    let mut f = ember_with_own_sight();
    let fading = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (450, 80));
    let fading_hp = f.hp(fading);

    f.cast(0, 1, Target::Pos(f.pos(f.foe)));
    f.step(1);
    assert!(f.has_effect(f.hero, Ef::SLEIGHT_OF_FIST_CASTER));
    turn_invisible(&mut f, fading);
    sleight_never_reaches(&mut f, fading);
    assert_eq!(f.hp(fading), fading_hp);
}

/// Ember dashing east to a remnant 900 units away, the foe moved `foe_at` off his start.
fn ember_mid_dash(foe_at: (i32, i32)) -> HeroTestFixture {
    let mut f = HeroTestFixture::new(HeroId::EMBER_SPIRIT, 900);
    set_ember_skills(&mut f, 18, 0, 0, 0, 3);
    let remnant = f.pos(f.foe);
    f.cast(0, 5, Target::Pos(remnant));
    f.step(25);
    assert_eq!(f.world.ember_spirit.remnants.len(), 1);
    f.world.transform.get_mut(f.foe).unwrap().pos = f.mid + Vec2::from_ints(foe_at.0, foe_at.1);
    f.world.settle();
    f.cast(0, 3, Target::Pos(remnant));
    for _ in 0..10 {
        if f.world.is_fire_remnant_dashing(f.hero) {
            return f;
        }
        f.step(1);
    }
    panic!("Activate Fire Remnant never began its dash");
}

#[test]
fn a_move_order_mid_dash_adds_no_walking_to_activate_fire_remnant() {
    let mut f = ember_mid_dash((-900, 0));
    let line = f.pos(f.hero).y;
    let north = f.pos(f.hero) + Vec2::from_ints(0, 2000);
    f.order(
        0,
        bota_proto::Order::Move {
            target: Target::Pos(north),
        },
    );
    while f.world.is_fire_remnant_dashing(f.hero) {
        assert_eq!(f.pos(f.hero).y, line, "Ember walked during the dash");
        f.step(1);
    }
}

#[test]
fn ember_starts_no_attack_mid_dash() {
    let mut f = ember_mid_dash((450, 60));
    f.order(
        0,
        bota_proto::Order::Attack {
            target: Target::Unit(crate::game::wire_id(f.foe)),
        },
    );
    while f.world.is_fire_remnant_dashing(f.hero) {
        assert!(
            !matches!(
                f.world.action.get(f.hero).map(|action| action.state),
                Some(crate::game::ActionState::Attack { .. })
            ),
            "Ember swung during the dash"
        );
        f.step(1);
    }
}

#[test]
fn flame_guard_magical_barrier_burn_and_talents() {
    let mut f = HeroTestFixture::new(HeroId::EMBER_SPIRIT, 250);
    set_ember_skills(&mut f, 15, 0, 0, 4, 0);
    learn_slot(&mut f.world, f.hero, 0); // L10L +165 barrier (300 + 165 = 465)
    learn_slot(&mut f.world, f.hero, 3); // L15R +70% DPS

    let foe_hp = f.hp(f.foe);
    f.cast(0, 2, Target::None);
    f.step(2);
    assert!(f.has_effect(f.hero, Ef::FLAME_GUARD));
    f.step(18);
    assert!(f.hp(f.foe) < foe_hp, "Flame Guard must burn nearby enemies");

    let fixed_hp = f.max_hp(f.hero);
    let resist = f.world.stats.get(f.hero).unwrap().magic_resist_bp;
    let after_resist =
        |raw| bota_core::Damage::whole(raw).mitigate(DamageKind::Magical, Fixed::ZERO, resist);
    f.world.health.get_mut(f.hero).unwrap().hp = fixed_hp;
    deal_magic_to_ember(&mut f, 200);
    // Dota 7.33+ (COMB-03): Flame Guard absorbs 70% of post-MR magical damage.
    let post_mr_200 =
        bota_core::Damage::whole(200).mitigate(DamageKind::Magical, Fixed::ZERO, resist);
    let absorbed_200 = post_mr_200.percent(70);
    let capacity = bota_core::Damage::whole(465).subtract(absorbed_200);
    assert_eq!(
        f.hp(f.hero),
        fixed_hp - post_mr_200.subtract(absorbed_200).health()
    );
    assert_eq!(flame_guard_capacity(&f), Some(capacity));

    f.world.health.get_mut(f.hero).unwrap().hp = fixed_hp;
    deal_magic_to_ember(&mut f, 800);
    let post_mr_800 = after_resist(800);
    assert_eq!(
        f.hp(f.hero),
        fixed_hp - post_mr_800.subtract(capacity).health()
    );
    assert_eq!(flame_guard_capacity(&f), None);

    let foe_resist = f.world.stats.get(f.foe).unwrap().magic_resist_bp;
    let burn_damage =
        super::hero_harness::reported_damage(17, DamageKind::Magical, Fixed::ZERO, foe_resist);
    let depletion = f.world.tick;
    for offset in 1..=20 {
        let events = f.world.step();
        let damage: Vec<_> = events
            .iter()
            .filter_map(|event| match event.kind() {
                bota_proto::EventKind::Damaged {
                    amount,
                    inflictor: Some(bota_proto::Inflictor::Ability(Ab::FLAME_GUARD)),
                    ..
                } => Some(amount),
                _ => None,
            })
            .collect();
        let burn_due = offset < 15 && (depletion + offset).is_multiple_of(6);
        assert_eq!(
            damage,
            if burn_due {
                vec![burn_damage]
            } else {
                Vec::new()
            },
            "tick {offset}"
        );
    }
}

fn flame_guard_capacity(f: &HeroTestFixture) -> Option<bota_core::Damage> {
    f.world
        .modifiers
        .get(f.hero)?
        .active()
        .find_map(|modifier| match modifier.kind {
            Mk::Barrier {
                effect: Ef::FLAME_GUARD,
                remaining,
                ..
            } => Some(crate::game::Modifier::damage_amount(
                remaining,
                modifier.damage_fraction,
            )),
            _ => None,
        })
}

fn deal_magic_to_ember(f: &mut HeroTestFixture, damage: i32) {
    f.world.hits.push_back(Hit::spell(
        Some(f.foe),
        None,
        f.hero,
        damage,
        DamageKind::Magical,
        10_000,
    ));
    f.step(1);
}

#[test]
fn fire_remnant_and_activate_charges_scepter_linked_level_and_dash() {
    let mut f = HeroTestFixture::new(HeroId::EMBER_SPIRIT, 600);
    set_ember_skills(&mut f, 18, 0, 0, 0, 1);
    // Linked sub-ability ACTIVATE_FIRE_REMNANT syncs to FIRE_REMNANT level and cannot be raised directly.
    assert_eq!(f.world.carried_level(f.hero, Ab::ACTIVATE_FIRE_REMNANT), 1);
    assert!(!f.world.abilities.get(f.hero).unwrap().can_raise(3, 18));
    assert!(f.world.abilities.get(f.hero).unwrap().can_raise(5, 18));
    set_ember_skills(&mut f, 18, 0, 0, 0, 3);
    assert_eq!(
        f.world
            .remaining_charges(f.hero, Ab::FIRE_REMNANT)
            .unwrap_or(0),
        3
    );

    // Place a Fire Remnant on the foe, then Activate Fire Remnant to dash and explode it.
    let foe_pos = f.pos(f.foe);
    let foe_hp = f.hp(f.foe);
    f.cast(0, 5, Target::Pos(foe_pos));
    f.step(20);
    assert_eq!(
        f.world
            .remaining_charges(f.hero, Ab::FIRE_REMNANT)
            .unwrap_or(0),
        2
    );
    assert_eq!(f.world.ember_spirit.remnants.len(), 1);

    let mana_before = f.world.mana.get(f.hero).unwrap().mana.to_int();
    f.cast(0, 3, Target::Pos(foe_pos));
    f.step(35);
    assert!(
        f.world.ember_spirit.remnants.is_empty(),
        "Activate must consume all remnants"
    );
    assert!(
        f.hp(f.foe) < foe_hp,
        "Activate Fire Remnant must explode for AoE Magical damage"
    );
    assert!(
        f.pos(f.hero).within(foe_pos, Fixed::from_int(64)),
        "Ember Spirit must land at the target remnant"
    );
    let mana_spent = mana_before - f.world.mana.get(f.hero).unwrap().mana.to_int();
    assert!(
        mana_spent >= 140,
        "L3 Activate costs 150 mana without Scepter"
    );

    // Scepter increases max charges to 5 and cast range to 3000; 7.42a Activate mana cost stays 150.
    grant_scepter(&mut f.world, f.hero);
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, Ab::FIRE_REMNANT, 3, false),
        3000
    );
    assert_eq!(
        f.world
            .ability_mana_cost(f.hero, Ab::ACTIVATE_FIRE_REMNANT, 3),
        150
    );
    f.world.refresh_cooldowns(f.hero, false);
    assert_eq!(
        f.world
            .remaining_charges(f.hero, Ab::FIRE_REMNANT)
            .unwrap_or(0),
        5
    );

    // Teardown cleans all Ember Spirit state.
    f.cast(0, 5, Target::Pos(f.mid + Vec2::from_ints(300, 0)));
    f.step(5);
    assert!(!f.world.ember_spirit.remnants.is_empty());
    f.world
        .teardown_unit_combat_state(f.hero, crate::game::TeardownReason::Reset);
    assert!(f.world.ember_spirit.remnants.is_empty());
    assert!(
        f.world
            .remaining_charges(f.hero, Ab::FIRE_REMNANT)
            .unwrap_or(0)
            == 5
    );
}

#[test]
fn fire_remnant_shard_refunds_real_deaths_and_preserves_placement_cooldown() {
    let mut f = HeroTestFixture::new(HeroId::EMBER_SPIRIT, 350);
    set_ember_skills(&mut f, 12, 0, 0, 0, 1);
    grant_shard(&mut f.world, f.hero);
    f.world.set_order(f.hero, crate::game::UnitOrder::Hold);
    f.world.set_order(f.foe, crate::game::UnitOrder::Hold);
    let target = Target::Pos(f.mid + Vec2::from_ints(5, 0));
    for remaining in (0..3).rev() {
        f.cast(0, 5, target);
        for _ in 0..10 {
            if f.world.remaining_charges(f.hero, Ab::FIRE_REMNANT) == Some(remaining) {
                break;
            }
            f.step(1);
        }
        assert_eq!(
            f.world.remaining_charges(f.hero, Ab::FIRE_REMNANT),
            Some(remaining)
        );
        if remaining > 0 {
            f.step(15);
        }
    }
    assert_eq!(f.world.remaining_charges(f.hero, Ab::FIRE_REMNANT), Some(0));

    f.world
        .apply_ability_mod(f.foe, Mk::Illusion, Some(f.foe), Ab::SEARING_CHAINS, None);
    f.world.on_death_ember_spirit(f.foe, Some(f.hero));
    assert_eq!(f.world.remaining_charges(f.hero, Ab::FIRE_REMNANT), Some(0));
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Consumed, |held| {
            held.kind == Mk::Illusion
        });

    let order = bota_proto::Order::Cast {
        slot: bota_proto::AbilitySlot(5),
        target,
    };
    f.world.on_death_ember_spirit(f.foe, Some(f.hero));
    assert_eq!(f.world.remaining_charges(f.hero, Ab::FIRE_REMNANT), Some(1));
    assert_eq!(
        f.world.validate_order(bota_proto::SlotId(0), None, &order),
        Err(bota_proto::RejectReason::OnCooldown)
    );
    f.step(15);
    assert!(
        f.world
            .validate_order(bota_proto::SlotId(0), None, &order)
            .is_ok()
    );
    let hero = crate::game::wire_id(f.hero);
    let view = f.world.view(Team::Radiant);
    assert_eq!(view.unit(hero).unwrap().abilities[5].cooldown_left, 0);
    f.cast(0, 5, target);

    f.step(5);
    let at = f.pos(f.hero);
    f.world
        .push_hit(Some(f.foe), f.hero, 10_000, DamageKind::Pure, None);
    f.step(1);
    assert!(!f.world.alive(f.hero));
    assert!(
        f.world
            .ember_spirit
            .remnants
            .last()
            .is_some_and(|r| r.owner == f.hero && r.pos == at && r.arrived)
    );
    assert_eq!(f.world.ember_spirit.remnants.len(), 5);
}

#[test]
fn activate_routes_nearest_next_and_sends_the_aimed_remnant_last() {
    let mut f = HeroTestFixture::new(HeroId::EMBER_SPIRIT, 1200);
    set_ember_skills(&mut f, 12, 0, 0, 0, 1);
    grant_scepter(&mut f.world, f.hero);
    let positions = [
        f.mid + Vec2::from_ints(500, 0),
        f.mid + Vec2::from_ints(0, 100),
        f.mid + Vec2::from_ints(0, -100),
        f.mid + Vec2::from_ints(30, 0),
    ];
    for pos in positions {
        f.cast(0, 5, Target::Pos(pos));
        f.step(20);
    }
    assert!(
        f.world
            .cast_activate_fire_remnant(f.hero, 0, Target::Pos(positions[3]))
    );
    assert_eq!(
        f.world.ember_spirit.dashes[0].waypoints,
        [positions[1], positions[2], positions[0], positions[3]]
    );
}

#[test]
fn sleight_attacks_with_eighty_percent_item_potency_and_cleave() {
    use bota_proto::{Inflictor, ItemId, SlotId};
    let mut f = HeroTestFixture::new(HeroId::EMBER_SPIRIT, 450);
    set_ember_skills(&mut f, 4, 0, 1, 0, 0);
    let secondary = f.spawn_seated(2, Team::Dire, HeroId::AXE, (800, 0));
    let inventory = f.world.inventory.get_mut(f.hero).unwrap();
    inventory.put_in(
        0,
        crate::game::ItemStack::bought(ItemId::DESOLATOR, SlotId(0), 0).unwrap(),
    );
    inventory.put_in(
        1,
        crate::game::ItemStack::bought(ItemId::BATTLE_FURY, SlotId(0), 0).unwrap(),
    );
    f.world.ensure_stats(f.hero);
    let aim = Target::Pos(f.pos(f.foe));
    assert!(f.world.cast_sleight_of_fist(f.hero, 0, aim).is_some());
    let strike = f.world.hits.front().unwrap();
    assert!(strike.attack && !strike.spell);
    assert_eq!(
        strike.inflictor,
        Some(Inflictor::Ability(Ab::SLEIGHT_OF_FIST))
    );
    assert_eq!(strike.laid.potency.basis_points(), 8000);
    assert!(strike.laid.items().any(|item| item == ItemId::DESOLATOR));
    let hp = f.hp(secondary);
    f.step(1);
    assert!(f.hp(secondary) < hp);
}

#[test]
fn sleight_obeys_cast_range() {
    let mut f = HeroTestFixture::new(HeroId::EMBER_SPIRIT, 5000);
    set_ember_skills(&mut f, 7, 0, 4, 0, 0);
    let slot = bota_proto::AbilitySlot(1);
    for target in [
        Target::Pos(f.pos(f.foe)),
        Target::Unit(crate::game::wire_id(f.foe)),
    ] {
        assert!(!f.world.begin_ability(f.hero, slot, target));
    }

    super::hero_harness::give_item(
        &mut f.world,
        f.hero,
        bota_proto::SlotId(0),
        bota_proto::ItemId::AETHER_LENS,
    );
    f.world.ensure_stats(f.hero);
    let at = f.pos(f.hero) + Vec2::from_ints(800, 0);
    assert!(f.world.begin_ability(f.hero, slot, Target::Pos(at)));
}

#[test]
fn sleight_hides_and_protects_ember_without_leaving_world() {
    let mut f = HeroTestFixture::new(HeroId::EMBER_SPIRIT, 400);
    set_ember_skills(&mut f, 7, 0, 4, 0, 0);
    let aim = f.pos(f.foe);
    assert!(
        f.world
            .begin_ability(f.hero, bota_proto::AbilitySlot(1), Target::Pos(aim))
    );
    let stats = f.world.stats.get(f.hero).unwrap();
    assert!(!stats.out_of_world && stats.invulnerable && stats.hides && stats.true_sight_immune);
    f.step(20);
    let stats = f.world.stats.get(f.hero).unwrap();
    assert!(!stats.out_of_world && !stats.invulnerable && !stats.hides);
}

#[test]
fn sleight_allows_mid_sleight_searing_chains_items_and_flame_guard() {
    let mut f = HeroTestFixture::new(HeroId::EMBER_SPIRIT, 400);
    f.world.all_vision = false;
    set_ember_skills(&mut f, 7, 4, 4, 4, 0);
    let foe2 = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (450, 80));
    super::hero_harness::give_item_key(&mut f.world, f.hero, 0, "item_black_king_bar");
    f.world.fill_pools(f.hero);

    // Activate Flame Guard, then enter Sleight of Fist via real order path.
    f.cast(0, 2, Target::None);
    f.step(2);
    assert!(f.has_effect(f.hero, Ef::FLAME_GUARD));
    f.cast(0, 1, Target::Pos(f.pos(f.foe)));
    f.step(2);
    assert!(f.has_effect(f.hero, Ef::SLEIGHT_OF_FIST_CASTER));
    let stats = f.world.stats.get(f.hero).unwrap();
    assert!(
        !stats.out_of_world && stats.invulnerable && stats.hides && stats.true_sight_immune,
        "Ember must be invulnerable, hidden, and untargetable without being out_of_world"
    );
    assert!(
        !f.world.shows(Team::Dire, f.hero),
        "Ember must be hidden from enemies during Sleight of Fist"
    );

    // Enemy targeted cast cannot target hidden/invulnerable Ember, and spells deal 0 damage.
    assert!(
        f.world
            .validate_unit_cast(
                f.foe,
                Ab::STORM_BOLT,
                Target::Unit(crate::game::wire_id(f.hero)),
                None,
                false,
            )
            .is_none()
    );
    let ember_hp = f.hp(f.hero);
    f.world
        .push_hit(Some(f.foe), f.hero, 300, bota_proto::DamageKind::Pure, None);

    // Cast Searing Chains and activate BKB mid-Sleight through the real order path.
    f.cast(0, 0, Target::None);
    f.use_item(0, 0, Target::None);
    f.step(1);
    assert_eq!(
        f.hp(f.hero),
        ember_hp,
        "Ember remains invulnerable mid-Sleight"
    );
    assert!(
        f.has_effect(f.foe, Ef::SEARING_CHAINS) || f.has_effect(foe2, Ef::SEARING_CHAINS),
        "Searing Chains must cast and root during Sleight of Fist"
    );
    assert!(
        f.world.is_debuff_immune(f.hero),
        "Items (BKB) must activate during Sleight of Fist"
    );

    // Step across Flame Guard's 0.2s burn interval while still in Sleight (4 targets or 2 targets).
    let hp_before_burn = f.hp(f.foe);
    f.step(10);
    assert!(
        f.hp(f.foe) < hp_before_burn,
        "Flame Guard burn must stay active during Sleight of Fist"
    );
}
