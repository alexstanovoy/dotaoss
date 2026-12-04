//! End-to-end simulation tests for Hoodwink (`npc_dota_hero_hoodwink`, Dota 7.42).

use bota_core::ModifierKind;
use bota_proto::{
    AbilityId, AbilitySlot, Attribute, DamageKind, EffectId, EventKind, Fixed, HeroId, Inflictor,
    TalentSlot, Target, Team, Vec2,
};

use super::hero_harness::{HeroTestFixture, grant_scepter, grant_shard, spawn_creep, stats_of};
use crate::game::{InstantAttackSpec, Modifier, RemovalReason, wire_id};

#[test]
fn hoodwink_l1_stats_and_innate_mistwoods_wayfarer_match_742() {
    let mut f = HeroTestFixture::new(HeroId::HOODWINK, 400);
    let st = stats_of(&f.world, f.hero);

    // Agility hero: STR 16, AGI 22, INT 21; HP 200 + 16*20 = 520; Mana 75 + 21*12 = 327;
    // Damage 25..32 + 22 = 47..54 (spread 7); MS 315; Range 575; Projectile 1800; BAT 2000ms.
    assert_eq!(st.primary, Some(Attribute::Agility));
    assert_eq!(st.attributes.strength, Fixed::from_int(16));
    assert_eq!(st.attributes.agility, Fixed::from_int(22));
    assert_eq!(st.attributes.intelligence, Fixed::from_int(21));
    assert_eq!(st.max_hp, Fixed::from_int(520));
    assert_eq!(st.max_mana, Fixed::from_int(327));
    assert_eq!(st.damage, 47);
    assert_eq!(st.damage_spread, 7);
    assert_eq!(st.move_speed, Fixed::from_int(315));
    assert_eq!(st.attack_range, Fixed::from_int(575));
    assert_eq!(st.projectile_speed, Some(Fixed::from_int(1800)));
    assert_eq!(st.attack_time, 2000);
    assert_eq!(
        f.world
            .carried_level(f.hero, AbilityId::HOODWINK_MISTWOODS_WAYFARER),
        1
    );

    // Mistwoods Wayfarer redirects attacks onto nearby trees deterministically (10% + 1%/lvl).
    f.set_level_and_skills(f.hero, 25, [0, 0, 0, 0, 0, 0, 0, 1]);
    let hero_pos = f.world.pos(f.hero).expect("hero pos");
    let mut redirected = 0;
    for _ in 0..40 {
        let spot = hero_pos + Vec2::from_ints(100, 0);
        if f.world.trees.nearest(spot, Fixed::from_int(64)).is_none() {
            f.world.trees.plant(spot, f.world.tick + 5000);
        }
        let hp_before = f.hp(f.hero);
        let mut spec = InstantAttackSpec::plain(f.foe, f.hero);
        spec.can_miss = false;
        spec.true_strike = true;
        f.world.perform_instant_attack(spec);
        f.world.step();
        if f.hp(f.hero) == hp_before {
            redirected += 1;
        }
        f.world.fill_pools(f.hero);
    }
    assert!(
        redirected > 0,
        "Mistwoods Wayfarer must redirect attacks onto nearby trees"
    );
}

#[test]
fn mistwoods_wayfarer_adds_one_percent_a_hero_level_once() {
    let mut f = HeroTestFixture::new(HeroId::HOODWINK, 350);
    f.set_level_and_skills(f.hero, 1, [0, 0, 0, 0, 0, 0, 0, 1]);
    let at_one = f.world.mistwoods_redirect_chance(f.hero);
    f.set_level_and_skills(f.hero, 25, [0, 0, 0, 0, 0, 0, 0, 1]);
    assert_eq!(
        f.world.mistwoods_redirect_chance(f.hero),
        at_one + 24,
        "24 more hero levels add 24%"
    );
    assert_eq!(f.world.mistwoods_redirect_chance(f.hero), 35);
}

#[test]
fn hoodwink_acorn_shot_plants_tree_bounces_and_slows() {
    let mut f = HeroTestFixture::new(HeroId::HOODWINK, 350);
    f.set_level_and_skills(f.hero, 7, [4, 0, 0, 0, 0, 0, 0, 1]);
    let foe_pos = f.world.pos(f.foe).expect("foe pos");
    let creep = spawn_creep(&mut f.world, Team::Dire, foe_pos + Vec2::from_ints(120, 0));

    let plant_pos = foe_pos + Vec2::from_ints(-100, 0);
    let foe_hp_before = f.hp(f.foe);
    let creep_hp_before = f.hp(creep);

    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Pos(plant_pos))
    );
    f.step(40);

    assert!(
        f.world
            .trees
            .nearest(plant_pos, Fixed::from_int(64))
            .is_some(),
        "Point-targeted Acorn Shot must plant a temporary tree"
    );
    assert!(
        f.hp(f.foe) < foe_hp_before || f.hp(creep) < creep_hp_before,
        "Acorn Shot must bounce from planted tree onto nearby enemies"
    );
}

#[test]
fn hoodwink_bushwhack_stuns_pulls_near_tree_releases_if_felled_and_respects_742_bkb() {
    let mut f = HeroTestFixture::new(HeroId::HOODWINK, 350);
    f.set_level_and_skills(f.hero, 7, [0, 4, 0, 0, 0, 0, 0, 1]);
    let foe_pos = f.world.pos(f.foe).expect("foe pos");
    let tree_spot = foe_pos + Vec2::from_ints(120, 0);
    f.world.trees.plant(tree_spot, f.world.tick + 5000);

    let hp_before = f.hp(f.foe);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(1), Target::Pos(foe_pos))
    );
    f.step(20);

    assert!(
        f.has_effect(f.foe, EffectId::HOODWINK_BUSHWHACK_TRAP),
        "Bushwhack near a tree must trap and stun enemy"
    );
    f.step(20);
    assert!(f.hp(f.foe) < hp_before, "Bushwhack must deal Magical DoT");

    // Felling the bound tree releases the trap immediately.
    if let Some(tree) = f.world.trees.nearest(tree_spot, Fixed::from_int(64)) {
        f.world.fell_tree(tree, f.hero);
    }
    f.step(2);
    assert!(
        !f.has_effect(f.foe, EffectId::HOODWINK_BUSHWHACK_TRAP),
        "Felling the bound tree must release Bushwhack immediately"
    );

    // 7.42 BKB: BKB'd enemy still takes Magical damage without being stunned.
    f.world.trees.plant(tree_spot, f.world.tick + 5000);
    f.world.fill_pools(f.hero);
    f.world.fill_pools(f.foe);
    if let Some(book) = f.world.abilities.get_mut(f.hero) {
        book.slots[1].cooldown = 0;
    }
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(150)),
    );
    f.world.refresh_stats();
    let bkb_hp_before = f.hp(f.foe);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(1), Target::Pos(foe_pos))
    );
    f.step(20);
    assert!(
        !f.has_effect(f.foe, EffectId::HOODWINK_BUSHWHACK_TRAP),
        "BKB must prevent Bushwhack stun"
    );
    assert!(
        f.hp(f.foe) < bkb_hp_before,
        "7.42 BKB must still take mitigated Magical damage from Bushwhack"
    );
}

#[test]
fn hoodwink_scurry_decoy_scepter_and_hunters_boomerang_shard() {
    let mut f = HeroTestFixture::new(HeroId::HOODWINK, 350);
    f.set_level_and_skills(f.hero, 18, [1, 4, 4, 1, 1, 3, 3, 1]);
    grant_scepter(&mut f.world, f.hero);
    grant_shard(&mut f.world, f.hero);

    // Scurry grants bonus move speed + tree-walking and consumes a charge.
    let ms_before = stats_of(&f.world, f.hero).move_speed;
    assert!(f.world.begin_ability(f.hero, AbilitySlot(2), Target::None));
    assert!(f.has_effect(f.hero, EffectId::HOODWINK_SCURRY_ACTIVE));
    // Level 4 Scurry `movement_speed_pct` 32.
    assert_eq!(
        stats_of(&f.world, f.hero).move_speed,
        ms_before.mul_ratio(132, 100)
    );
    let scurried = stats_of(&f.world, f.hero);
    assert!(scurried.tree_walking, "Scurry walks through trees");
    assert!(scurried.phased, "Scurry phases through units");
    assert!(
        !scurried.unobstructed_movement,
        "Scurry must not let Hoodwink walk over cliffs"
    );

    // Scepter Decoy grants invisibility and spawns decoy illusion that counter-Bushwhacks attackers.
    assert!(f.world.begin_ability(f.hero, AbilitySlot(3), Target::None));
    assert!(f.has_effect(f.hero, EffectId::HOODWINK_DECOY_INVIS));
    f.world.reveal_from_attack(f.hero, f.foe);
    assert!(!f.has_effect(f.hero, EffectId::HOODWINK_DECOY_INVIS));
    assert_eq!(f.world.hoodwink.decoys.len(), 1);
    let decoy = f.world.hoodwink.decoys[0].illusion;
    // Move enemy next to decoy and hit decoy -> detonates and stuns foe!
    if let Some(dpos) = f.world.pos(decoy)
        && let Some(tr) = f.world.transform.get_mut(f.foe)
    {
        tr.pos = dpos + Vec2::from_ints(80, 0);
    }
    super::hero_harness::push_attack_hit(&mut f.world, f.foe, decoy, 50);
    f.step(2);
    assert!(
        f.world.hoodwink.decoys.is_empty(),
        "A direct attack must detonate Decoy"
    );
    assert!(
        f.has_effect(f.foe, EffectId::HOODWINK_BUSHWHACK_TRAP),
        "Detonated Decoy must counter-Bushwhack nearby enemy"
    );

    // Shard Hunter's Boomerang deals Magical damage and applies slow + spell vulnerability mark.
    f.world
        .remove_modifiers_where(f.foe, RemovalReason::Replaced, |h| {
            h.kind.effect_id() == EffectId::HOODWINK_BUSHWHACK_TRAP
        });
    let foe_pos = f.world.pos(f.foe).expect("foe pos");
    let hp_before = f.hp(f.foe);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(4), Target::Pos(foe_pos))
    );
    f.step(60);
    assert!(
        f.hp(f.foe) < hp_before,
        "Hunter's Boomerang must damage foe"
    );
    assert!(
        f.has_effect(f.foe, EffectId::HOODWINK_BOOMERANG_MARK),
        "Hunter's Boomerang must apply mark debuff"
    );
    let marked = stats_of(&f.world, f.foe);
    assert_eq!(marked.spell_amp_taken_pct, 15);
    assert_eq!(marked.damage_taken_bp, bota_core::rules::NOMINAL_BP);
}

#[test]
fn hoodwink_release_follows_sharpshooter_and_spends_no_skill_points() {
    let mut f = HeroTestFixture::new(HeroId::HOODWINK, 500);
    f.set_level_and_skills(f.hero, 18, []);
    for level in 0..3 {
        let book = f.world.abilities.get(f.hero).expect("ability book");
        assert!(!book.can_raise(6, 18));
        assert_eq!(
            f.world
                .carried_level(f.hero, AbilityId::HOODWINK_SHARPSHOOTER_RELEASE),
            level
        );
        assert!(f.world.learn(f.hero, 5));
    }
    assert_eq!(
        f.world
            .carried_level(f.hero, AbilityId::HOODWINK_SHARPSHOOTER_RELEASE),
        3
    );
    assert_eq!(f.world.points_spent(f.hero), 3);

    f.world.abilities.get_mut(f.hero).expect("book").slots[6].level = 0;
    f.world.sync_shard_abilities();
    assert_eq!(
        f.world
            .carried_level(f.hero, AbilityId::HOODWINK_SHARPSHOOTER_RELEASE),
        3
    );
}

#[test]
fn hoodwink_acorn_shot_alt_cast_plants_a_tree_at_a_unit_target() {
    let mut f = HeroTestFixture::new(HeroId::HOODWINK, 350);
    f.set_level_and_skills(f.hero, 1, [1]);
    let at = f.pos(f.foe);
    f.world.toggle_auto_cast(f.hero, 0);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Unit(wire_id(f.foe)))
    );
    f.step(12);
    assert!(f.world.trees.nearest(at, Fixed::from_int(64)).is_some());
}

#[test]
fn hoodwink_rooted_sharpshooter_releases_from_its_visible_slot_without_recoil() {
    let mut f = HeroTestFixture::new(HeroId::HOODWINK, 500);
    let hero = f.hero;
    f.set_level_and_skills(hero, 20, [0, 0, 0, 0, 0, 3, 0, 1]);
    let book = f.world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(5));
    f.world.sync_shard_abilities();

    let release_slot = |world: &crate::game::World| {
        world
            .view(Team::Radiant)
            .units
            .iter()
            .find(|unit| unit.id == wire_id(hero))
            .expect("Hoodwink view")
            .abilities
            .iter()
            .position(|ability| ability.id == AbilityId::HOODWINK_SHARPSHOOTER_RELEASE)
    };
    assert_eq!(release_slot(&f.world), None);
    let from = f.pos(hero);
    let foe_pos = f.pos(f.foe);
    f.world.put_modifier(
        hero,
        Modifier::new(ModifierKind::Rooted, Some(f.foe), None, Some(60)),
    );
    assert!(
        f.world
            .begin_ability(hero, AbilitySlot(5), Target::Pos(foe_pos))
    );
    let sights: Vec<_> = f.world.sharpshooter_charge_sights().collect();
    assert_eq!(sights.len(), 5);
    assert!(sights.iter().all(|&(_, _, radius)| radius == 385));

    let slot = release_slot(&f.world).expect("visible Release");
    f.cast(0, slot as u8, Target::None);
    assert_eq!(release_slot(&f.world), None);
    assert!(f.world.hoodwink.recoils.is_empty());
    assert_eq!(f.pos(hero), from);
    assert_eq!(f.world.hoodwink.bolts.len(), 1);
}

#[test]
fn hoodwink_sharpshooter_charges_releases_breaks_and_recoils() {
    let mut f = HeroTestFixture::new(HeroId::HOODWINK, 500);
    f.set_level_and_skills(f.hero, 18, [0, 0, 0, 0, 0, 3, 3, 1]);
    f.set_level_and_skills(f.foe, 18, [1, 1, 1, 1, 0, 0, 0]);
    let hero_pos_before = f.world.pos(f.hero).expect("hero pos");
    let foe_pos = f.world.pos(f.foe).expect("foe pos");
    let hp_before = f.hp(f.foe);
    let creep = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(240, 0));

    // Begin Sharpshooter windup.
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(5), Target::Pos(foe_pos))
    );
    assert!(f.has_effect(f.hero, EffectId::HOODWINK_SHARPSHOOTER_WINDUP));

    // Charge for 60 ticks (2.0s), then Release!
    f.step(60);
    assert!(f.world.begin_ability(f.hero, AbilitySlot(6), Target::None));
    assert!(!f.has_effect(f.hero, EffectId::HOODWINK_SHARPSHOOTER_WINDUP));

    let mut creep_hits = Vec::new();
    for _ in 0..30 {
        for event in f.world.step() {
            if let EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(AbilityId::HOODWINK_SHARPSHOOTER)),
                ..
            } = event.kind()
                && target == wire_id(creep)
            {
                creep_hits.push(amount);
            }
        }
    }
    assert!(
        f.hp(f.foe) < hp_before - Fixed::from_int(400),
        "Charged Sharpshooter must deal heavy Magical damage"
    );
    assert!(
        f.has_effect(f.foe, EffectId::HOODWINK_SHARPSHOOTER_DEBUFF),
        "Sharpshooter must apply Break + slow debuff"
    );
    assert!(
        f.world.broken(f.foe),
        "Sharpshooter debuff must Break target"
    );
    assert!(
        f.world.broken(creep),
        "Sharpshooter must also Break the pierced creep"
    );
    let creep_stats = stats_of(&f.world, creep);
    // 60 of 90 ticks charged at 20% base power gives 879 damage before piercing.
    assert_eq!(
        creep_hits,
        [bota_core::mitigate(
            439,
            DamageKind::Magical,
            creep_stats.armor,
            creep_stats.magic_resist_bp,
        )]
    );
    let hero_pos_after = f.world.pos(f.hero).expect("hero pos after");
    assert!(
        hero_pos_after.x < hero_pos_before.x - Fixed::from_int(200),
        "Sharpshooter must recoil Hoodwink backward"
    );

    // Teardown cleanly clears Hoodwink state on full teardown.
    f.world.teardown_hoodwink(f.hero, true);
    assert!(f.world.hoodwink.bolts.is_empty());
    assert!(f.world.hoodwink.sharpshooters.is_empty());
}

#[test]
fn bushwhack_resists_status_once() {
    let mut f = HeroTestFixture::new(HeroId::HOODWINK, 350);
    f.set_level_and_skills(f.hero, 7, [0, 4, 0, 0, 0, 0, 0, 1]);
    let aim = f.pos(f.foe);
    f.world
        .trees
        .plant(aim + Vec2::from_ints(120, 0), f.world.tick + 500);
    super::modifier_funnel::half_status_resistance(&mut f.world, f.foe);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(1), Target::Pos(aim))
    );
    let base = f.world.lv_ticks(
        f.hero,
        &bota_core::heroes::hoodwink::data::HOODWINK_BUSHWHACK_V.debuff_duration,
        3,
    );
    assert!(base > 4);
    super::modifier_funnel::assert_half_duration(&mut f, EffectId::HOODWINK_BUSHWHACK_TRAP, base);
}

#[test]
fn an_acorn_bounce_passes_over_an_invisible_enemy() {
    for invisible in [false, true] {
        let mut f = HeroTestFixture::new(HeroId::HOODWINK, 350);
        f.world.all_vision = false;
        f.set_level_and_skills(f.hero, 7, [4, 0, 0, 0, 0, 0, 0, 1]);
        if invisible {
            f.world.put_modifier(
                f.foe,
                Modifier::new(
                    ModifierKind::ItemInvis {
                        effect: EffectId::SHADOW_BLADE_INVIS,
                        fade_left: 0,
                        move_pct: 0,
                        backstab_damage: 0,
                        break_ticks: 0,
                        magic_barrier_left: 0,
                        phased: false,
                    },
                    Some(f.foe),
                    Some(Inflictor::Item(bota_proto::ItemId::SHADOW_BLADE)),
                    Some(300),
                ),
            );
        }
        f.world.refresh_stats();
        f.world.refresh_sight();
        let plant_pos = f.pos(f.foe) + Vec2::from_ints(-100, 0);
        let hp = f.hp(f.foe);
        assert!(
            f.world
                .begin_ability(f.hero, AbilitySlot(0), Target::Pos(plant_pos))
        );
        f.step(40);
        assert_eq!(f.hp(f.foe) < hp, !invisible, "invisible: {invisible}");
    }
}

/// What a Bushwhack at `rank` deals a lone creep with no magic resistance, the creep's status
/// resistance halved when `half_resistance`.
fn bushwhack_on_a_creep(rank: u8, half_resistance: bool) -> (Fixed, Vec<i32>) {
    let mut f = HeroTestFixture::new(HeroId::HOODWINK, 3000);
    f.set_level_and_skills(f.hero, 7, [0, rank, 0, 0, 0, 0, 0, 1]);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(200)),
    );
    let aim = f.pos(f.hero) + Vec2::from_ints(400, 0);
    let creep = spawn_creep(&mut f.world, Team::Dire, aim);
    f.world.set_order(creep, crate::game::UnitOrder::Hold);
    f.world.stats.get_mut(creep).expect("creep").magic_resist_bp = 0;
    if half_resistance {
        super::modifier_funnel::half_status_resistance(&mut f.world, creep);
    }
    f.world
        .trees
        .plant(aim + Vec2::from_ints(120, 0), f.world.tick + 5000);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(1), Target::Pos(aim))
    );
    let bushwhack = Some(Inflictor::Ability(AbilityId::HOODWINK_BUSHWHACK));
    let full = f.hp(creep);
    let mut loss = Fixed::ZERO;
    let mut reports = Vec::new();
    for _ in 0..150 {
        f.world.health.get_mut(creep).expect("creep").hp = full;
        for event in f.world.step() {
            if let EventKind::Damaged {
                amount,
                target,
                inflictor,
                ..
            } = event.kind()
                && target == wire_id(creep)
                && inflictor == bushwhack
            {
                loss += full - f.hp(creep);
                reports.push(amount);
            }
        }
    }
    assert!(!f.has_effect(creep, EffectId::HOODWINK_BUSHWHACK_TRAP));
    (loss, reports)
}

#[test]
fn bushwhack_deals_its_whole_total_damage_over_the_trap() {
    // Budgets 90/180/270/360 over 42/48/54/60 ticks. Each beat spans nine ticks
    // and the final beat gets only the remaining ticks.
    for (rank, total, expected) in [
        (1, 90, &[20, 20, 20, 20, 13][..]),
        (2, 180, &[34, 34, 34, 34, 34, 12]),
        (3, 270, &[45; 6]),
        (4, 360, &[54, 54, 54, 54, 54, 54, 36]),
    ] {
        let (loss, reports) = bushwhack_on_a_creep(rank, false);
        assert_eq!(loss, Fixed::from_int(total), "rank {rank}");
        assert_eq!(reports, expected, "rank {rank}");
    }
}

#[test]
fn a_bushwhack_shortened_by_status_resistance_deals_damage_for_the_time_it_holds() {
    // 21 of the 42 ticks pay half the 90 budget in two full beats and a three-tick tail.
    let (loss, reports) = bushwhack_on_a_creep(1, true);
    assert_eq!(loss, Fixed::from_int(45));
    assert_eq!(reports, [20, 20, 7]);
}

#[test]
fn decoy_ignores_invisible_or_fogged_enemies_and_unlearned_sharpshooter() {
    // 1. Invisible enemy hero: Decoy must not aim or charge Sharpshooter (zero FoW leak).
    let mut f = HeroTestFixture::new(HeroId::HOODWINK, 400);
    f.world.all_vision = false;
    f.set_level_and_skills(f.hero, 18, [4, 4, 4, 1, 1, 3, 3, 1]);
    grant_scepter(&mut f.world, f.hero);
    f.world.put_modifier(
        f.foe,
        Modifier::new(
            ModifierKind::ItemInvis {
                effect: EffectId::SHADOW_BLADE_INVIS,
                fade_left: 0,
                move_pct: 0,
                backstab_damage: 0,
                break_ticks: 0,
                magic_barrier_left: 0,
                phased: false,
            },
            Some(f.foe),
            Some(Inflictor::Item(bota_proto::ItemId::SHADOW_BLADE)),
            Some(300),
        ),
    );
    f.world.refresh_stats();
    f.world.refresh_sight();
    assert!(!f.world.shows(Team::Radiant, f.foe));
    assert!(f.world.cast_decoy(f.hero));
    assert_eq!(f.world.hoodwink.decoys.len(), 1);
    assert!(
        f.world.hoodwink.sharpshooters.is_empty(),
        "Decoy must not acquire an invisible enemy hero"
    );

    // 2. Unlearned Sharpshooter (level 0): Decoy must not charge or fire Sharpshooter.
    let mut g = HeroTestFixture::new(HeroId::HOODWINK, 400);
    g.set_level_and_skills(g.hero, 5, [2, 2, 1, 0, 0, 0, 0, 1]);
    grant_scepter(&mut g.world, g.hero);
    g.world.refresh_stats();
    g.world.refresh_sight();
    assert_eq!(
        g.world
            .carried_level(g.hero, AbilityId::HOODWINK_SHARPSHOOTER),
        0
    );
    assert!(g.world.cast_decoy(g.hero));
    assert!(
        g.world.hoodwink.sharpshooters.is_empty(),
        "Decoy must not fire Sharpshooter when Hoodwink has not learned Sharpshooter"
    );
}

#[test]
fn decoy_sharpshooter_bolt_survives_decoy_despawn_and_uses_owners_spell_amp() {
    use super::hero_harness::give_item;
    use bota_proto::{ItemId, SlotId};

    let hit_damage = |with_kaya: bool| {
        let mut f = HeroTestFixture::new(HeroId::HOODWINK, 1400);
        f.set_level_and_skills(f.hero, 18, [4, 4, 4, 1, 1, 3, 3, 1]);
        grant_scepter(&mut f.world, f.hero);
        if with_kaya {
            give_item(&mut f.world, f.hero, SlotId(0), ItemId::KAYA_AND_SANGE);
        }
        f.world.refresh_stats();
        f.world.refresh_sight();
        assert!(f.world.cast_decoy(f.hero));
        let decoy = f.world.hoodwink.decoys[0].illusion;
        let hp_before = f.hp(f.foe);
        // Advance until the decoy releases its Sharpshooter bolt.
        for _ in 0..160 {
            f.step(1);
            if !f.world.hoodwink.bolts.is_empty() {
                break;
            }
        }
        assert_eq!(
            f.world.hoodwink.bolts.len(),
            1,
            "setup: decoy released its Sharpshooter bolt"
        );
        // Despawn the decoy while the bolt is still mid-flight.
        f.world.despawn(decoy);
        f.step(30);
        (hp_before - f.hp(f.foe)).to_int()
    };

    let plain = hit_damage(false);
    let amped = hit_damage(true);
    assert!(
        plain > 400,
        "decoy Sharpshooter bolt must still land after decoy despawn; dealt {plain}"
    );
    assert!(
        amped > plain + 30,
        "decoy Sharpshooter bolt must use Hoodwink's spell amp even after decoy despawn: plain={plain}, amped={amped}"
    );
}
