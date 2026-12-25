//! Which unit of Dota's a body is, as the snapshot of a viewer and the replay of a side tell it.

use dotaoss_core::{MELEE_CREEP, SENTRY_WARD};
use dotaoss_proto::{HeroId, Target, Team, UnitTemplateId, UnitView, Vec2};

use super::support::{HeroTestFixture, full_mana};
use super::support::{replay_view, shown};
use crate::game::{Entity, IllusionLifetime, IllusionSpec, World, wire_id};

const SPIRIT_BEAR: &str = "npc_dota_lone_druid_bear1";

fn template_of(key: &str) -> Option<UnitTemplateId> {
    Some(UnitTemplateId::of_key(key).unwrap_or_else(|| panic!("the registry has {key}")))
}

/// Lone Druid at level one, with her Spirit Bear called and standing beside her.
fn a_druid_with_her_bear(enemy_offset: i32) -> (HeroTestFixture, Entity) {
    let mut fx = HeroTestFixture::new(HeroId::LONE_DRUID, enemy_offset);
    fx.set_level_and_skills(fx.hero, 1, [0, 0, 0, 1, 0]);
    full_mana(&mut fx.world, fx.hero);
    assert!(
        fx.world
            .begin_ability(fx.hero, crate::game::BookSlot::new(3), Target::None)
    );
    fx.step(20);
    let bear = fx.world.spirit_bear_of(fx.hero).expect("a bear is called");
    (fx, bear)
}

fn unit_in(view: &dotaoss_proto::WorldView, unit: Entity) -> Option<&UnitView> {
    view.units.iter().find(|shown| shown.id == wire_id(unit))
}

#[test]
fn a_spirit_bear_is_told_to_its_own_side_as_lone_druids_bear() {
    let (fx, bear) = a_druid_with_her_bear(6000);
    assert_eq!(
        shown(&fx.world, Some(Team::Radiant), bear).template,
        template_of(SPIRIT_BEAR)
    );
}

#[test]
fn a_spirit_bear_is_told_to_a_full_view_as_lone_druids_bear() {
    let (fx, bear) = a_druid_with_her_bear(6000);
    assert_eq!(
        shown(&fx.world, None, bear).template,
        template_of(SPIRIT_BEAR)
    );
}

#[test]
fn a_replay_tells_a_spirit_bear_to_its_side_as_lone_druids_bear() {
    let (fx, bear) = a_druid_with_her_bear(6000);
    let told = replay_view(&fx.world, Team::Radiant);
    assert_eq!(
        unit_in(&told, bear).expect("its own side sees it").template,
        template_of(SPIRIT_BEAR)
    );
}

#[test]
fn a_replay_played_into_a_side_tells_a_spirit_bear_as_lone_druids_bear() {
    let (fx, _) = a_druid_with_her_bear(6000);
    let told = replayed_view(&fx.world, Team::Radiant);
    let bears: Vec<_> = told
        .units
        .iter()
        .filter(|unit| unit.template == template_of(SPIRIT_BEAR))
        .collect();
    assert_eq!(bears.len(), 1, "one bear stands in the replayed view");
}

#[test]
fn an_enemy_that_sees_a_spirit_bear_is_told_it_as_lone_druids_bear() {
    let (mut fx, bear) = a_druid_with_her_bear(300);
    let live = shown(&fx.world, Some(Team::Dire), bear);
    assert_eq!(live.template, template_of(SPIRIT_BEAR), "in a live view");
    fx.world.all_vision = false;
    fx.world.refresh_sight();
    let replayed = replay_view(&fx.world, Team::Dire);
    assert_eq!(
        unit_in(&replayed, bear)
            .expect("the foe stands beside it")
            .template,
        template_of(SPIRIT_BEAR),
        "in a replay of the side"
    );
}

#[test]
fn a_spirit_bear_in_fog_is_not_told_to_an_enemy_at_all() {
    let (mut fx, bear) = a_druid_with_her_bear(6000);
    fx.world.all_vision = false;
    fx.world.refresh_sight();
    assert!(
        unit_in(&fx.world.view(Team::Dire), bear).is_none(),
        "a live view of the far side"
    );
    assert!(
        unit_in(&replay_view(&fx.world, Team::Dire), bear).is_none(),
        "a replay of the far side"
    );
}

#[test]
fn an_illusion_is_told_as_the_unit_of_its_original() {
    let mut fx = HeroTestFixture::new(HeroId::PUDGE, 300);
    let spot = fx.mid + Vec2::from_ints(0, 200);
    let illusion = fx
        .world
        .spawn_illusion(IllusionSpec {
            owner: fx.hero,
            template_unit: fx.hero,
            pos: spot,
            facing: dotaoss_proto::Angle::default(),
            dealt_bp: 10_000,
            taken_bp: 10_000,
            item_potency: dotaoss_core::ItemPotency::ILLUSION,
            inflictor: None,
            lifetime: IllusionLifetime::OnIllusion(300),
            bounty_override: None,
            copy_hp_mana: true,
        })
        .expect("an illusion of the hero");
    fx.world.settle();
    let template = template_of("npc_dota_hero_pudge");
    for viewer in [Some(Team::Radiant), Some(Team::Dire), None] {
        let told = shown(&fx.world, viewer, illusion);
        assert!(told.is_illusion || viewer == Some(Team::Dire), "{viewer:?}");
        assert_eq!(told.template, template, "{viewer:?}");
    }
}

#[test]
fn lane_creeps_buildings_wards_and_couriers_are_told_as_the_units_of_their_side() {
    let mut fx = HeroTestFixture::new(HeroId::PUDGE, 6000);
    let at = fx.mid + Vec2::from_ints(0, 400);
    let radiant = fx.world.spawn_unit(&MELEE_CREEP, Team::Radiant, at);
    let dire = fx.world.spawn_unit(&MELEE_CREEP, Team::Dire, at);
    let ward = fx.world.spawn_unit(&SENTRY_WARD, Team::Radiant, at);
    fx.world.settle();
    for (unit, key) in [
        (radiant, "npc_dota_creep_goodguys_melee"),
        (dire, "npc_dota_creep_badguys_melee"),
        (ward, "npc_dota_sentry_wards"),
    ] {
        assert_eq!(shown(&fx.world, None, unit).template, template_of(key));
    }
}

#[test]
fn the_buildings_of_the_map_are_each_told_by_their_dota_names() {
    use dotaoss_proto::UnitKind::{Barracks, Tower};

    let view = World::on_map(dotaoss_core::map_of(dotaoss_core::DOTA_ID)).view_full();
    let keys_of = |kind, team| {
        let mut keys: Vec<&str> = view
            .units
            .iter()
            .filter(|unit| unit.kind == kind && unit.team == team)
            .map(|unit| {
                unit.template
                    .and_then(UnitTemplateId::key)
                    .unwrap_or_else(|| panic!("{kind:?} {:?} has no template", unit.id))
            })
            .collect();
        keys.sort_unstable();
        keys
    };
    assert_eq!(
        keys_of(Tower, Team::Radiant),
        [
            "npc_dota_goodguys_tower1_bot",
            "npc_dota_goodguys_tower1_mid",
            "npc_dota_goodguys_tower1_top",
            "npc_dota_goodguys_tower2_bot",
            "npc_dota_goodguys_tower2_mid",
            "npc_dota_goodguys_tower2_top",
            "npc_dota_goodguys_tower3_bot",
            "npc_dota_goodguys_tower3_mid",
            "npc_dota_goodguys_tower3_top",
            "npc_dota_goodguys_tower4",
            "npc_dota_goodguys_tower4",
        ]
    );
    assert_eq!(
        keys_of(Barracks, Team::Dire),
        [
            "npc_dota_badguys_melee_rax_bot",
            "npc_dota_badguys_melee_rax_mid",
            "npc_dota_badguys_melee_rax_top",
            "npc_dota_badguys_range_rax_bot",
            "npc_dota_badguys_range_rax_mid",
            "npc_dota_badguys_range_rax_top",
        ]
    );
    let nameless: Vec<_> = view
        .units
        .iter()
        .filter(|unit| unit.template.is_none())
        .map(|unit| (unit.id, unit.kind))
        .collect();
    assert_eq!(
        nameless,
        [],
        "every body of a fresh map is some unit of Dota's"
    );
}

/// As [`replay_view`], through the projector a replay is played into: stateful, with the handles
/// remapped to the side's own.
fn replayed_view(
    world: &crate::game::World,
    team: dotaoss_proto::Team,
) -> dotaoss_proto::WorldView {
    let raw = world.view_full();
    let facts = world.side_facts(&raw, &mut crate::game::project::ProjectScratch::default());
    let mut projector = dotaoss_core::projection::SideProjector::for_replay(team);
    assert!(
        projector
            .project_record(&dotaoss_proto::ReplayRecord::SideFacts(facts))
            .is_none()
    );
    let tick = raw.tick;
    match projector.project_record(&dotaoss_proto::ReplayRecord::Msg(
        dotaoss_proto::ServerMsg::Spectate(Box::new(dotaoss_proto::FullRecord::new(
            tick,
            raw,
            Vec::new(),
        ))),
    )) {
        Some(dotaoss_proto::ServerMsg::Tick(record)) => record.view,
        other => panic!("a spectate record projects to a team tick, got {other:?}"),
    }
}

/// Spawns all 10 N1 units through their real gameplay systems and verifies that every spawned
/// entity carries a runtime `Hull` with `hull.bound == unit_data::*_DEF.bound`, matches its
/// live-7029 collision radius (`0` for `NoUnitCollision` units; full VPK collision for Ice Spire
/// and Nimbus), clips AoE queries by its real `bound`, and never blocks walking when `collision=0`.
#[test]
fn spawned_n1_units_carry_vpk_bound_and_respect_collision_at_runtime() {
    use dotaoss_core::unit_data as ud;
    use dotaoss_proto::{AbilityId, Fixed, ItemId};

    let find_by_template = |world: &World, key: &'static str| -> Entity {
        world
            .entities
            .iter()
            .find(|&e| {
                world.alive(e)
                    && world
                        .def
                        .get(e)
                        .is_some_and(|d| d.0.template == dotaoss_core::Template::Unit(key))
            })
            .unwrap_or_else(|| panic!("expected live spawned entity for {key}"))
    };

    let assert_hull =
        |world: &World, key: &'static str, vpk_bound: i32, expected_collision: i32| -> Entity {
            let e = find_by_template(world, key);
            let hull = world
                .hull
                .get(e)
                .unwrap_or_else(|| panic!("{key} must have a runtime Hull attached"));
            assert_eq!(
                hull.bound,
                Fixed::from_int(vpk_bound),
                "{key}: runtime hull.bound"
            );
            assert_eq!(
                hull.collision,
                Fixed::from_int(expected_collision),
                "{key}: runtime hull.collision"
            );
            let view = shown(world, None, e);
            assert_eq!(view.bound, Fixed::from_int(vpk_bound), "{key}: wire bound");
            assert_eq!(
                view.collision,
                Fixed::from_int(expected_collision),
                "{key}: wire collision"
            );
            e
        };

    // 1 & 2. Observer Ward and Sentry Ward (via real item use -> spawn_ward),
    // plus AoE edge-clip inclusion and zero-collision walk-through proof.
    {
        let mut fx = HeroTestFixture::new(HeroId::PUDGE, 600);
        let obs_spot = fx.mid + Vec2::from_ints(120, 0);
        let sen_spot = fx.mid + Vec2::from_ints(0, 120);
        super::support::hand_item(&mut fx.world, fx.hero, ItemId::OBSERVER_WARD, 1);
        fx.use_item(0, 0, Target::Pos(obs_spot));
        fx.step(5);
        super::support::hand_item(&mut fx.world, fx.hero, ItemId::SENTRY_WARD, 1);
        fx.use_item(0, 0, Target::Pos(sen_spot));
        fx.step(5);
        let obs = assert_hull(
            &fx.world,
            "npc_dota_observer_wards",
            ud::OBSERVER_WARD_DEF.bound,
            0,
        );
        assert_hull(
            &fx.world,
            "npc_dota_sentry_wards",
            ud::SENTRY_WARD_DEF.bound,
            0,
        );

        // R2/R3 repro: melee attack reach (`within_reach`) and `area_bound` include the ward's
        // 8u bound (a melee attacker at attack_range + attacker_bound + 4u is in reach, whereas
        // without the attached Hull it fell short by 4u).
        assert_eq!(fx.world.area_bound(obs), Fixed::from_int(8));
        let ward_pos = fx.world.pos(obs).expect("obs pos");
        let reach = Fixed::from_int(175);
        let foe_bound = fx.world.hull.get(fx.foe).expect("foe hull").bound.to_int();
        fx.world.transform.get_mut(fx.foe).expect("foe").pos =
            ward_pos + Vec2::from_ints(175 + foe_bound + 4, 0);
        assert!(
            fx.world.within_reach(fx.foe, obs, reach),
            "melee attacker clipping Observer Ward's 8u bound must be within_reach"
        );
        fx.world.transform.get_mut(fx.foe).expect("foe").pos =
            ward_pos + Vec2::from_ints(175 + foe_bound + 9, 0);
        assert!(
            !fx.world.within_reach(fx.foe, obs, reach),
            "melee attacker 1u outside Observer Ward's 8u bound must be out of reach"
        );

        // Zero-collision proof: a hero walks straight through the Observer Ward with no detour.
        let start = ward_pos - Vec2::from_ints(80, 0);
        let dest = ward_pos + Vec2::from_ints(80, 0);
        fx.world.transform.get_mut(fx.hero).expect("hero").pos = start;
        fx.world.lay_bodies();
        assert_eq!(
            fx.world.body_in_the_way(fx.hero, start, ward_pos),
            None,
            "zero-collision Observer Ward must not block hero steps"
        );
        fx.order(
            0,
            dotaoss_proto::Order::Move {
                target: dotaoss_proto::NavTarget::Pos(dest),
            },
        );
        fx.step(30);
        let after = fx.pos(fx.hero);
        assert!(
            (after.y - ward_pos.y).abs() <= Fixed::from_int(2),
            "hero walking through Observer Ward must not detour vertically (y={:?} vs ward y={:?})",
            after.y,
            ward_pos.y
        );
        assert!(
            after.x > ward_pos.x + Fixed::from_int(30),
            "hero must cross past Observer Ward (x={:?} vs ward x={:?})",
            after.x,
            ward_pos.x
        );
    }

    // 3. Homing Missile (Gyrocopter -> spawn_body + give_hull).
    {
        let mut fx = HeroTestFixture::new(HeroId::GYROCOPTER, 500);
        fx.set_level_and_skills(fx.hero, 6, [1, 1, 1, 1, 0]);
        full_mana(&mut fx.world, fx.hero);
        fx.cast_hero_projected(AbilityId::HOMING_MISSILE, Target::Unit(wire_id(fx.foe)));
        fx.step(15);
        assert_hull(
            &fx.world,
            "npc_dota_gyrocopter_homing_missile",
            ud::GYROCOPTER_HOMING_MISSILE_DEF.bound,
            0,
        );
    }

    // 4. Ice Spire (Lich + Shard -> spawn_summon_with, full VPK collision 36 & bound 16).
    {
        let mut fx = HeroTestFixture::new(HeroId::LICH, 500);
        fx.set_level_and_skills(fx.hero, 6, [1, 1, 1, 1, 0]);
        super::support::grant_shard(&mut fx.world, fx.hero);
        full_mana(&mut fx.world, fx.hero);
        let spot = fx.mid + Vec2::from_ints(150, 0);
        fx.cast_hero_projected(AbilityId::ICE_SPIRE, Target::Pos(spot));
        fx.step(15);
        let spire = assert_hull(
            &fx.world,
            "npc_dota_lich_ice_spire",
            ud::LICH_ICE_SPIRE_DEF.bound,
            ud::LICH_ICE_SPIRE_DEF.collision,
        );
        // Full-collision proof: Ice Spire blocks hero steps.
        let spire_pos = fx.world.pos(spire).expect("spire pos");
        let approach = spire_pos - Vec2::from_ints(80, 0);
        let step_into = spire_pos - Vec2::from_ints(30, 0);
        fx.world.transform.get_mut(fx.hero).expect("hero").pos = approach;
        fx.world.lay_bodies();
        assert_eq!(
            fx.world.body_in_the_way(fx.hero, approach, step_into),
            Some(spire),
            "Ice Spire (collision=36) must block hero steps"
        );
    }

    // 5. Dead in the Water anchor (Tidehunter + Shard -> spawn_body + give_hull).
    {
        let mut fx = HeroTestFixture::new(HeroId::TIDEHUNTER, 300);
        fx.set_level_and_skills(fx.hero, 6, [1, 1, 1, 1, 0]);
        super::support::grant_shard(&mut fx.world, fx.hero);
        full_mana(&mut fx.world, fx.hero);
        fx.cast_hero_projected(AbilityId::DEAD_IN_THE_WATER, Target::Unit(wire_id(fx.foe)));
        fx.step(40);
        assert_hull(
            &fx.world,
            "npc_dota_unit_tidehunter_anchor",
            ud::TIDEHUNTER_ANCHOR_DEF.bound,
            0,
        );
    }

    // 6. Nimbus (Zeus + Scepter -> spawn_timed_summon, full VPK collision 18 & bound 8).
    {
        let mut fx = HeroTestFixture::new(HeroId::ZEUS, 500);
        fx.set_level_and_skills(fx.hero, 6, [1, 1, 1, 1, 0]);
        super::support::grant_scepter(&mut fx.world, fx.hero);
        full_mana(&mut fx.world, fx.hero);
        fx.cast_hero_projected(
            AbilityId::NIMBUS,
            Target::Pos(fx.mid + Vec2::from_ints(200, 0)),
        );
        fx.step(15);
        assert_hull(
            &fx.world,
            "npc_dota_zeus_cloud",
            ud::ZEUS_CLOUD_DEF.bound,
            ud::ZEUS_CLOUD_DEF.collision,
        );
    }

    // 7. Eyes in the Forest (Treant Protector + Shard -> spawn_timed_summon).
    {
        let mut fx = HeroTestFixture::new(HeroId::TREANT, 500);
        fx.set_level_and_skills(fx.hero, 6, [1, 1, 1, 1, 0]);
        super::support::grant_shard(&mut fx.world, fx.hero);
        fx.step(1);
        full_mana(&mut fx.world, fx.hero);
        let tree_pos = fx.mid + Vec2::from_ints(120, 0);
        fx.world.trees.plant(tree_pos, fx.world.tick + 600);
        fx.cast_hero_projected(AbilityId::EYES_IN_THE_FOREST, Target::Pos(tree_pos));
        fx.step(20);
        assert_hull(
            &fx.world,
            "npc_dota_treant_eyes",
            ud::TREANT_EYES_DEF.bound,
            0,
        );
    }

    // 8 & 9. Proximity Mine and MAD barrel (Techies + Shard -> spawn_timed_summon).
    {
        let mut fx = HeroTestFixture::new(HeroId::TECHIES, 600);
        fx.set_level_and_skills(fx.hero, 6, [1, 1, 1, 1, 1]);
        super::support::grant_shard(&mut fx.world, fx.hero);
        fx.step(1);
        full_mana(&mut fx.world, fx.hero);
        fx.cast_hero_projected(
            AbilityId::PROXIMITY_MINES,
            Target::Pos(fx.mid + Vec2::from_ints(150, 0)),
        );
        fx.step(15);
        assert_hull(
            &fx.world,
            "npc_dota_techies_land_mine",
            ud::TECHIES_LAND_MINE_DEF.bound,
            0,
        );
        full_mana(&mut fx.world, fx.hero);
        fx.cast_hero_projected(
            AbilityId::MUTUALLY_ASSURED_DESTRUCTION,
            Target::Pos(fx.mid + Vec2::from_ints(0, 150)),
        );
        fx.step(50);
        assert_hull(
            &fx.world,
            "npc_dota_techies_innate_mine",
            ud::TECHIES_INNATE_MINE_DEF.bound,
            0,
        );
    }

    // 10. Psionic Trap (Templar Assassin -> spawn_timed_summon).
    {
        let mut fx = HeroTestFixture::new(HeroId::TEMPLAR_ASSASSIN, 500);
        fx.set_level_and_skills(fx.hero, 6, [1, 1, 1, 0, 0]);
        super::support::set_level(&mut fx.world, fx.hero, 5, 1);
        fx.world.refresh_stats();
        full_mana(&mut fx.world, fx.hero);
        fx.cast_hero_projected(
            AbilityId::PSIONIC_TRAP,
            Target::Pos(fx.mid + Vec2::from_ints(200, 0)),
        );
        fx.step(15);
        assert_hull(
            &fx.world,
            "npc_dota_templar_assassin_psionic_trap",
            ud::TEMPLAR_ASSASSIN_PSIONIC_TRAP_DEF.bound,
            0,
        );
    }
}

/// What a unit is goes by its definition, not by where that lies in memory: a `const` has no one
/// address, and an unoptimized build gives each of its uses its own.
#[test]
#[ignore = "pv3 RED: Io is known by the address of a `const`, so that a build which gives it two of them makes Io turn before he casts"]
fn io_acts_without_turning_wherever_his_definition_lies() {
    use super::support::HeroTestFixture;
    use crate::game::Def;
    use dotaoss_proto::HeroId;

    let mut fixture = HeroTestFixture::new(HeroId::WISP, 400);
    let (io, foe) = (fixture.hero, fixture.foe);
    let elsewhere = Box::leak(Box::new(*fixture.world.def.get(io).expect("Io").0));
    fixture.world.def.insert(io, Def::new(elsewhere));
    // Control: another hero turns.
    assert!(!fixture.world.acts_without_turning(foe));
    assert!(fixture.world.acts_without_turning(io));
}
