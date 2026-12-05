//! End-to-end tests for Nature's Prophet (`npc_dota_hero_furion`).

use bota_core::{ModifierKind as Mk, rules as r};
use bota_proto::{
    AbilityId as Ab, AbilitySlot, Cheat, EffectId as Ef, Fixed, HeroId, ItemId, Order,
    RejectReason, SlotId, TalentSlot, Target, Team, Vec2,
};

use super::hero_harness::{HeroTestFixture, give_item, grant_scepter, grant_shard};
use crate::game::{Entity, World, wire_id};
use bota_core::heroes::furion::data::FURION_WRATH_OF_NATURE_V;

fn set_furion_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r_lvl: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    Ab::SPROUT => q,
                    Ab::TELEPORTATION => w,
                    Ab::FORCE_OF_NATURE => e,
                    Ab::WRATH_OF_NATURE => r_lvl,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

fn learn_slot(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

#[test]
fn furion_spawn_stats_and_spirit_of_the_forest_attack_target_and_break() {
    let mut f = HeroTestFixture::new(HeroId::FURION, 500);
    let st = f.world.stats.get(f.hero).copied().expect("furion stats");
    assert_eq!(st.attributes.strength, Fixed::from_int(19));
    assert_eq!(st.attributes.agility, Fixed::from_int(14));
    assert_eq!(st.attributes.intelligence, Fixed::from_int(22));
    assert_eq!(st.move_speed, Fixed::from_int(295));
    assert_eq!(st.attack_range, Fixed::from_int(600));
    assert_eq!(st.projectile_speed, Some(Fixed::from_int(1125)));
    assert_eq!(f.world.carried_level(f.hero, Ab::SPIRIT_OF_THE_FOREST), 1);

    // Universal base damage: 20 + floor(0.45 * 55) = 44 (spread 6 -> 44..50, matching 7.42 replays).
    let base_dmg = st.damage;
    assert_eq!(base_dmg, 44);

    let origin = f.pos(f.hero);
    let target = f.pos(f.foe);
    for i in 0..5 {
        f.world
            .trees
            .plant(origin - Vec2::from_ints(50 + i * 20, 0), f.world.tick + 300);
    }
    assert_eq!(f.world.spirit_of_the_forest_pct(f.hero, f.foe), 0);
    for i in 0..5 {
        f.world
            .trees
            .plant(target + Vec2::from_ints(50 + i * 20, 0), f.world.tick + 300);
    }
    // At level one, reach is 310. A duplicate level bonus would count this tree.
    f.world
        .trees
        .plant(target + Vec2::from_ints(315, 0), f.world.tick + 300);
    assert_eq!(f.world.spirit_of_the_forest_pct(f.hero, f.foe), 10);

    give_item(&mut f.world, f.hero, SlotId(0), ItemId::BLADES_OF_ATTACK);
    let wielded_damage = f.world.stats.get(f.hero).unwrap().damage;
    let attack = crate::game::InstantAttackSpec::plain(f.hero, f.foe);
    f.world.perform_instant_attack(attack);
    assert_eq!(
        f.world.hits.pop_back().unwrap().amount,
        wielded_damage + base_dmg / 10
    );

    f.world
        .apply_ability_mod(f.hero, Mk::Broken, Some(f.foe), Ab::SPROUT, Some(90));
    f.world.perform_instant_attack(attack);
    assert_eq!(f.world.hits.pop_back().unwrap().amount, wielded_damage);
}

#[test]
fn sprout_ring_of_trees_aoe_damage_linkens_and_expiry() {
    let mut f = HeroTestFixture::new(HeroId::FURION, 400);
    set_furion_skills(&mut f, 7, 4, 0, 0, 0);

    // Scaling cast range: 625 / 700 / 775 / 850.
    assert_eq!(
        f.world.ability_cast_range(f.hero, Ab::SPROUT, 1, false),
        625
    );
    assert_eq!(
        f.world.ability_cast_range(f.hero, Ab::SPROUT, 4, false),
        850
    );

    let planted_before = f.world.trees.planted().len();
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    let events: Vec<_> = (0..15).flat_map(|_| f.world.step()).collect();

    assert_eq!(
        f.world.trees.planted().len(),
        planted_before + 8,
        "Sprout must plant a ring of 8 temporary trees"
    );
    // Rank-four Sprout deals 280 Magical through 27% resistance.
    assert_eq!(
        super::hero_harness::damage_from(
            &events,
            f.hero,
            f.foe,
            Some(bota_proto::Inflictor::Ability(Ab::SPROUT))
        ),
        Some(205)
    );

    // Trees auto-expire after Sprout duration (4.0s = 120 ticks at L4).
    f.step(125);
    assert_eq!(
        f.world.trees.planted().len(),
        planted_before,
        "Sprout temporary trees must auto-expire cleanly"
    );

    // Linken's Sphere blocks unit-targeted Sprout on an enemy.
    give_item(&mut f.world, f.foe, SlotId(1), ItemId::LINKENS_SPHERE);
    f.world.cheats = true;
    f.world.cheat(
        SlotId(0),
        None,
        Cheat::RefreshHero {
            spells: true,
            health: true,
        },
        &mut Vec::new(),
    );
    let hp_linkens = f.hp(f.foe);
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    f.step(15);
    assert!(
        f.hp(f.foe) >= hp_linkens,
        "Linken's Sphere must block unit-targeted Sprout damage"
    );
    assert_eq!(
        f.world.trees.planted().len(),
        planted_before,
        "Linken's Sphere must prevent Sprout from planting trees"
    );
}

#[test]
fn teleportation_global_cast_point_and_l25_zero_cooldown() {
    let mut f = HeroTestFixture::new(HeroId::FURION, 500);
    set_furion_skills(&mut f, 25, 0, 4, 0, 0);
    let start = f.pos(f.hero);
    let far = start + Vec2::from_ints(3000, 1500);

    // Cast Teleportation (slot 1) globally: 3.0s cast point = 90 ticks.
    f.cast(0, 1, Target::Pos(far));
    f.step(45);
    assert_eq!(
        f.pos(f.hero),
        start,
        "Teleportation must not complete before its 3.0s cast point"
    );
    f.step(55);
    assert!(
        f.pos(f.hero).within(far, Fixed::from_int(150)),
        "Teleportation must land globally after 3.0s cast point"
    );

    // L25R talent (`special_bonus_unique_furion_3`) removes Teleportation cooldown (-100%).
    learn_slot(&mut f.world, f.hero, 7);
    assert_eq!(
        f.world.ability_cooldown(f.hero, Ab::TELEPORTATION, 4),
        0,
        "L25R talent must set Teleportation cooldown to 0"
    );
}

#[test]
fn force_of_nature_summons_treants_talents_and_reset_hero() {
    let mut f = HeroTestFixture::new(HeroId::FURION, 400);
    set_furion_skills(&mut f, 25, 0, 0, 4, 0);
    learn_slot(&mut f.world, f.hero, 1); // L10R: -10s Nature's Call CD
    learn_slot(&mut f.world, f.hero, 3); // L15R: +50 Treant MS
    learn_slot(&mut f.world, f.hero, 4); // L20L: +2 Treants & +50 AoE
    learn_slot(&mut f.world, f.hero, 6); // L25L: 3x Treant HP/Damage

    assert_eq!(
        f.world.ability_cooldown(f.hero, Ab::FORCE_OF_NATURE, 4),
        20 * r::TICKS_PER_SECOND,
        "L10R talent must reduce L4 Nature's Call CD from 30s to 20s"
    );

    let spot = f.pos(f.hero) + Vec2::from_ints(200, 0);
    for i in 0..8 {
        f.world
            .trees
            .plant(spot + Vec2::from_ints((i - 4) * 30, 0), f.world.tick + 600);
    }
    f.cast(0, 2, Target::Pos(spot));
    f.step(20);

    let treants: Vec<Entity> = f
        .world
        .timed_summons
        .iter()
        .filter(|s| {
            s.owner == f.hero && s.ability == Ab::FORCE_OF_NATURE && f.world.alive(s.entity)
        })
        .map(|s| s.entity)
        .collect();
    assert_eq!(
        treants.len(),
        7,
        "L4 Nature's Call + L20L talent (+2) must summon 7 Treants"
    );
    let t_stats = f.world.stats.get(treants[0]).unwrap();
    assert_eq!(t_stats.attack_time, 1600);
    assert_eq!(t_stats.attack_range, Fixed::from_int(125));
    assert_eq!(t_stats.magic_resist_bp, 2500);
    assert!(t_stats.tree_walking && !t_stats.phased && !t_stats.unobstructed_movement);

    assert_eq!(
        t_stats.max_hp,
        Fixed::from_int(1500),
        "L25L 3x talent must scale L4 Treant HP from 500 to 1500"
    );
    assert_eq!(
        t_stats.move_speed,
        Fixed::from_int(395),
        "L15R +50 MS talent must scale L4 Treant MS from 345 to 395"
    );

    // `damage_per_tree_pct` 2 for every tree around the target: the count is the map's.
    let percent = f.world.spirit_of_the_forest_pct(treants[0], f.foe);
    assert_eq!(percent % 2, 0);
    assert!(percent > 0);
    assert_eq!(percent + 4, f.world.spirit_of_the_forest_pct(f.hero, f.foe));
    let expected = t_stats.damage + t_stats.base_attack_damage * percent / 100 + 60;
    f.world
        .perform_instant_attack(crate::game::InstantAttackSpec::plain(treants[0], f.foe));
    assert_eq!(f.world.hits.pop_back().unwrap().amount, expected);

    // ResetHero must despawn all Treants cleanly.
    f.world.cheats = true;
    f.world
        .cheat(SlotId(0), None, Cheat::ResetHero, &mut Vec::new());
    let treants_after = f
        .world
        .timed_summons
        .iter()
        .filter(|s| s.owner == f.hero && f.world.alive(s.entity))
        .count();
    assert_eq!(treants_after, 0, "ResetHero must despawn all Treants");
}

#[test]
fn curse_of_the_forest_shard_passive_applies_on_hero_attack() {
    let mut f = HeroTestFixture::new(HeroId::FURION, 300);
    set_furion_skills(&mut f, 10, 0, 0, 0, 0);
    grant_shard(&mut f.world, f.hero);
    f.step(1);

    assert_eq!(f.world.carried_level(f.hero, Ab::CURSE_OF_THE_FOREST), 1);
    let foe_ms_before = f.world.stats.get(f.foe).unwrap().move_speed;

    f.world.on_attack_landed_furion(f.hero, f.foe);
    let events: Vec<_> = (0..35).flat_map(|_| f.world.step()).collect();

    assert!(f.has_effect(f.foe, Ef::CURSE_OF_THE_FOREST));
    // Curse deals 24 Magical per second through 27% resistance.
    assert_eq!(
        super::hero_harness::damage_from(
            &events,
            f.hero,
            f.foe,
            Some(bota_proto::Inflictor::Ability(Ab::CURSE_OF_THE_FOREST))
        ),
        Some(18)
    );
    assert!(
        f.world.stats.get(f.foe).unwrap().move_speed < foe_ms_before,
        "Curse of the Oldgrowth must slow target"
    );
}

#[test]
fn wrath_of_nature_global_bounces_ramping_damage_scepter_root_and_teardown() {
    let mut f = HeroTestFixture::new(HeroId::FURION, 500);
    set_furion_skills(&mut f, 20, 0, 0, 0, 3);
    let data = &FURION_WRATH_OF_NATURE_V;
    assert_eq!(
        [0, 1, 2].map(|level| f.world.lv_int(f.hero, &data.damage, level)),
        [100, 140, 180]
    );
    learn_slot(&mut f.world, f.hero, 0);
    assert_eq!(
        [0, 1, 2].map(|level| f.world.lv_int(f.hero, &data.damage, level)),
        [130, 170, 210]
    );
    learn_slot(&mut f.world, f.hero, 5); // L20R: -20s Wrath of Nature CD
    grant_scepter(&mut f.world, f.hero);
    f.step(1);

    assert_eq!(
        f.world.ability_cooldown(f.hero, Ab::WRATH_OF_NATURE, 3),
        65 * r::TICKS_PER_SECOND,
        "L20R talent must reduce Wrath of Nature CD from 85s to 65s"
    );

    let foe2 = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (900, 0));
    f.world.all_vision = true;
    f.step(1);

    // Wrath of Nature is slot 4 (hidden innate SPIRIT_OF_THE_FOREST is at tail slot 5).
    f.cast(0, 4, Target::Unit(wire_id(f.foe)));
    let mut events = Vec::new();
    let wrath = Some(bota_proto::Inflictor::Ability(Ab::WRATH_OF_NATURE));
    for _ in 0..30 {
        events.extend(f.world.step());
        if super::hero_harness::damage_from(&events, f.hero, foe2, wrath).is_some() {
            break;
        }
    }
    // Rank-three Wrath 180 + 30 talent, with 10% growth per bounce and 27% resistance.
    assert_eq!(
        super::hero_harness::damage_from(
            &events,
            f.hero,
            f.foe,
            Some(bota_proto::Inflictor::Ability(Ab::WRATH_OF_NATURE))
        ),
        Some(154)
    );
    assert_eq!(
        super::hero_harness::damage_from(
            &events,
            f.hero,
            foe2,
            Some(bota_proto::Inflictor::Ability(Ab::WRATH_OF_NATURE))
        ),
        Some(169)
    );
    assert!(
        f.has_effect(f.foe, Ef::WRATH_OF_NATURE_ENTANGLE),
        "Scepter Wrath of Nature must root hit enemies"
    );

    assert!(
        f.world
            .furion
            .wrath_chains
            .iter()
            .any(|chain| { chain.caster == f.hero && chain.hit == [f.foe, foe2] })
    );
    // ResetHero cleans up FurionState.
    f.world.cheats = true;
    f.world
        .cheat(SlotId(0), None, Cheat::ResetHero, &mut Vec::new());
    assert!(
        f.world.furion.wrath_chains.is_empty(),
        "ResetHero must clear active Wrath of Nature chains"
    );
}

#[test]
fn sprout_accepts_ground_and_allies_and_reset_removes_only_the_casters_trees() {
    let mut f = HeroTestFixture::new(HeroId::FURION, 600);
    set_furion_skills(&mut f, 7, 4, 0, 0, 0);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (300, 0));
    let point = f.mid + Vec2::from_ints(-300, 0);
    f.world.trees.plant(point, f.world.tick + 600);
    f.world.wtf = true;

    super::hero_harness::face_toward(&mut f.world, f.hero, point);
    f.cast(0, 0, Target::Pos(point));
    f.step(15);
    assert_eq!(f.world.trees.planted().len(), 9);
    let ally_at = f.pos(ally);
    super::hero_harness::face_toward(&mut f.world, f.hero, ally_at);
    f.cast(0, 0, Target::Unit(wire_id(ally)));
    f.step(15);
    assert_eq!(f.world.trees.planted().len(), 17);

    f.world.cheats = true;
    f.world
        .cheat(SlotId(0), None, Cheat::ResetHero, &mut Vec::new());
    assert_eq!(f.world.trees.planted().len(), 1);
    assert_eq!(f.world.trees.planted()[0].at, point);
}

#[test]
fn sprout_rejects_ancients_and_reflects_enemy_unit_cast_once() {
    const ANCIENT_CREEP: bota_core::UnitDef = bota_core::UnitDef {
        ancient: true,
        ..bota_core::MELEE_CREEP
    };
    let mut f = HeroTestFixture::new(HeroId::FURION, 400);
    set_furion_skills(&mut f, 7, 4, 0, 0, 0);
    let ancient = f
        .world
        .spawn_unit(&ANCIENT_CREEP, Team::Dire, f.mid + Vec2::from_ints(450, 0));
    f.world.settle();
    let aim = Target::Unit(wire_id(ancient));
    assert_eq!(
        f.world.validate_order(
            SlotId(0),
            None,
            &Order::Cast {
                slot: AbilitySlot(0),
                target: aim,
            }
        ),
        Err(RejectReason::WrongTargetKind)
    );
    assert!(!f.world.cast_sprout(f.hero, 3, aim));
    assert!(f.world.trees.planted().is_empty());

    f.world
        .apply_ability_mod(f.foe, Mk::EchoShell, Some(f.foe), Ab::SPROUT, Some(90));
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    f.step(15);
    assert_eq!(
        f.world
            .trees
            .planted()
            .iter()
            .filter(|tree| tree.owner == Some(f.hero))
            .count(),
        8
    );
    assert_eq!(
        f.world
            .trees
            .planted()
            .iter()
            .filter(|tree| tree.owner == Some(f.foe))
            .count(),
        8
    );
}

#[test]
fn wrath_refuses_a_hidden_direct_target_and_clamps_point_aims() {
    let mut f = HeroTestFixture::new(HeroId::FURION, 300);
    let visible = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (700, 0));
    f.world.settle();
    assert!(f.world.can_see(Team::Radiant, visible));
    f.world
        .visibility
        .insert(f.foe, crate::game::Visibility::NONE);
    assert!(
        !f.world
            .cast_wrath_of_nature(f.hero, 0, Target::Unit(wire_id(f.foe)))
    );
    assert!(f.world.hits.is_empty());
    assert!(f.world.furion.wrath_chains.is_empty());

    let far = f.spawn_seated(3, Team::Dire, HeroId::SVEN, (9000, -4000));
    f.world.transform.get_mut(visible).unwrap().pos = Vec2::from_ints(17_000, 9_000);
    f.world.settle();
    let point = Vec2::from_ints(30_000, 9000);
    let clamped = bota_core::clamp_to_map(point);
    assert!(point.distance_squared(f.pos(far)) < point.distance_squared(f.pos(visible)));
    assert!(clamped.distance_squared(f.pos(visible)) < clamped.distance_squared(f.pos(far)));
    assert!(f.world.cast_wrath_of_nature(f.hero, 0, Target::Pos(point)));
    let hit = f.world.hits.pop_front().unwrap();
    assert_eq!(hit.target, visible);
    assert!(hit.spell && !hit.pierces_immunity);
}

#[test]
fn wrath_direct_cast_handles_linkens_lotus_and_counterspell() {
    let counterspell = Mk::StatMod {
        effect: Ef::COUNTERSPELL,
        stackable: false,
        delta: bota_core::StatDelta::ZERO,
        flags: bota_core::ModFlags::UNDISPELLABLE,
    };
    for (shield, reflected, blocked) in [
        (None, false, true),
        (Some(Mk::EchoShell), true, false),
        (Some(counterspell), true, true),
    ] {
        let mut f = HeroTestFixture::new(HeroId::FURION, 300);
        set_furion_skills(&mut f, 6, 0, 0, 0, 1);
        if let Some(shield) = shield {
            f.world
                .apply_ability_mod(f.foe, shield, Some(f.foe), Ab::COUNTERSPELL, Some(90));
        } else {
            give_item(&mut f.world, f.foe, SlotId(1), ItemId::LINKENS_SPHERE);
        }
        assert!(
            f.world
                .cast_wrath_of_nature(f.hero, 0, Target::Unit(wire_id(f.foe)))
        );
        assert_eq!(
            f.world
                .hits
                .iter()
                .filter(|hit| hit.target == f.hero)
                .count(),
            usize::from(reflected)
        );
        assert_eq!(
            f.world
                .hits
                .iter()
                .filter(|hit| hit.target == f.foe)
                .count(),
            usize::from(!blocked)
        );
    }
}

#[test]
fn curse_of_the_oldgrowth_refreshes_each_attackers_stack_without_reveal() {
    let mut f = HeroTestFixture::new(HeroId::FURION, 450);
    grant_shard(&mut f.world, f.hero);
    f.step(1);
    let treants = [-200, -400].map(|offset| {
        f.world.spawn_timed_summon(
            f.hero,
            Ab::FORCE_OF_NATURE,
            &bota_core::heroes::furion::TREANT_UNIT,
            f.mid + Vec2::from_ints(offset, 0),
            300,
            None,
            12,
        )
    });

    let initial_tick = f.world.tick;
    f.world.on_attack_landed_furion(f.hero, f.foe);
    f.step(5);
    for attacker in treants {
        f.world.on_attack_landed_furion(attacker, f.foe);
    }
    f.step(10);
    f.world.on_attack_landed_furion(f.hero, f.foe);

    let modifiers = f.world.modifiers.get(f.foe).unwrap();
    let curse: Vec<_> = modifiers
        .active()
        .filter_map(|held| {
            if let Mk::Periodic {
                effect: Ef::CURSE_OF_THE_FOREST,
                amount,
                since,
                flags,
                ..
            } = held.kind
            {
                assert!(!flags.has(bota_core::ModFlags::REVEALED));
                Some((held.source.unwrap(), amount, since))
            } else {
                None
            }
        })
        .collect();
    assert_eq!(
        curse,
        [
            (treants[0], 12, initial_tick + 5),
            (treants[1], 12, initial_tick + 5),
            (f.hero, 24, initial_tick),
        ]
    );
}

#[test]
fn sprout_magical_damage_pays_debuff_immunity_magic_resistance() {
    let sample = |immune: bool| {
        let mut f = HeroTestFixture::new(HeroId::FURION, 400);
        set_furion_skills(&mut f, 7, 1, 0, 0, 0);
        if immune {
            f.world.put_modifier(
                f.foe,
                crate::game::Modifier::new(Mk::SpellImmunity, Some(f.foe), None, Some(120)),
            );
            f.world.refresh_stats();
        }
        assert!(
            f.world
                .begin_ability(f.hero, AbilitySlot(0), Target::Unit(wire_id(f.foe)))
        );
        let events: Vec<_> = (0..2).flat_map(|_| f.world.step()).collect();
        super::hero_harness::damage_from(
            &events,
            f.hero,
            f.foe,
            Some(bota_proto::Inflictor::Ability(Ab::SPROUT)),
        )
    };
    // Rank-one Sprout deals 70 Magical through 27% resistance and Avatar’s 60%.
    assert_eq!(sample(false), Some(52));
    assert_eq!(sample(true), Some(21));
}

#[test]
fn sprout_planting_and_expiry_lay_sight_and_ground_as_from_scratch() {
    let mut f = HeroTestFixture::new(HeroId::FURION, 400);
    set_furion_skills(&mut f, 7, 4, 0, 0, 0);
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    f.step(15);
    assert_eq!(f.world.trees.planted().len(), 8);
    super::shredder::assert_forest_laid_as_from_scratch(&mut f.world);
    f.step(125);
    assert!(f.world.trees.planted().is_empty(), "the ring has gone");
    super::shredder::assert_forest_laid_as_from_scratch(&mut f.world);
}
