//! Which unit of Dota's a body is, as the snapshot of a viewer and the replay of a side tell it.

use dotaoss_core::{MELEE_CREEP, SENTRY_WARD};
use dotaoss_proto::{AbilitySlot, HeroId, Target, Team, UnitTemplateId, UnitView, Vec2};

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
            .begin_ability(fx.hero, AbilitySlot(3), Target::None)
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
