//! Replay fog-of-war projection witnesses for Dota 7.42a build 6997.

use bota_proto::{
    ActivityView, Angle, Attributes, EffectId, EffectView, EntityId, Fixed, ObjectiveReadiness,
    ReplayRecord, SeenBy, ServerMsg, StatusFlags, Team, UnitKind, UnitView, Vec2, WorldView,
};
use bota_replay::project::{TeamProjector, project_view_for_team};

fn fogged_watcher(id: EntityId, effect: EffectId, lit_for: Option<Team>) -> UnitView {
    UnitView {
        id,
        kind: UnitKind::Watcher,
        team: Team::Neutral,
        pos: Vec2::from_ints(2000, 2000),
        facing: Angle::default(),
        hp: 1,
        max_hp: 1,
        mana: 0,
        max_mana: 0,
        move_speed: Fixed::ZERO,
        attack_damage: 0,
        attack_range: Fixed::ZERO,
        attack_time: 0,
        attack_point: 0,
        attack_speed: 100,
        armor: Fixed::ZERO,
        magic_resist: Fixed::ZERO,
        collision: Fixed::from_int(64),
        bound: Fixed::from_int(64),
        vision_radius: None,
        true_sight_radius: None,
        statuses: StatusFlags::default(),
        attributes: Attributes::ZERO,
        primary: None,
        hero: None,
        owner: None,
        level: 0,
        abilities: Vec::new(),
        items: Vec::new(),
        effects: vec![EffectView {
            id: effect,
            ticks_left: Some(6300),
            stacks: None,
            caster: None,
            inflictor: None,
            ticks_total: Some(12600),
            effective_controls: 0,
        }],
        attack_damage_min: 0,
        attack_damage_max: 0,
        hp_regen: Fixed::ZERO,
        mana_regen: Fixed::ZERO,
        town_portal: None,
        neutral_creep: None,
        cast: None,
        queue: Vec::new(),
        status_resist: Fixed::ZERO,
        evasion: Fixed::ZERO,
        seen_by: Some(SeenBy {
            radiant: true,
            dire: true,
        }),
        hit_health: None,
        vision_grant: lit_for.map(|team| (team, Fixed::from_int(800))),
        cast_rates: None,
        gathering: None,
        lit_for,
        forced: None,
        channel: None,
        creep_tier: None,
        action_phase: None,
        attack_speed_fraction: 0,
        ability_layout_epoch: 0,
        active_item: None,
        controllable_by: None,
        neutral: None,
        is_illusion: false,
        model_team_override: None,
        barriers: Vec::new(),
        activity: ActivityView::default(),
        summoned_by: None,
        control_host: None,
        template: None,
        objective_ready: Some(ObjectiveReadiness {
            radiant: false,
            dire: lit_for.is_some(),
        }),
        deny: None,
    }
}

#[test]
fn fogged_watcher_does_not_leak_lamp_modifiers_in_stateless_team_projection() {
    let lit_id = EntityId {
        idx: 10,
        generation: 1,
    };
    let off_id = EntityId {
        idx: 11,
        generation: 1,
    };
    let raw = WorldView {
        tick: 9000,
        units: vec![
            fogged_watcher(lit_id, EffectId::VISION_GRANT, Some(Team::Radiant)),
            fogged_watcher(off_id, EffectId::LAMP_OFF, None),
        ],
        ..WorldView::default()
    };

    let dire = project_view_for_team(&raw, Team::Dire, None);
    let lit = dire.unit(lit_id).expect("lit watcher stays in map layout");
    let off = dire.unit(off_id).expect("off watcher stays in map layout");
    assert_eq!(lit.lit_for, None, "fixture watcher lit_for is redacted");
    assert_eq!(
        lit.objective_ready, None,
        "fixture watcher objective_ready is redacted"
    );
    assert_eq!(
        off.objective_ready, None,
        "fixture off watcher objective_ready is redacted"
    );

    let leaked_lit: Vec<_> = lit.effects.iter().map(|e| e.id).collect();
    let leaked_off: Vec<_> = off.effects.iter().map(|e| e.id).collect();
    assert!(
        !leaked_lit.contains(&EffectId::VISION_GRANT) && !leaked_off.contains(&EffectId::LAMP_OFF),
        "expected fogged watchers to hide lamp state modifiers from Dire, got lit={leaked_lit:?}, off={leaked_off:?}"
    );
}

#[test]
fn fogged_watcher_does_not_leak_lamp_modifiers_in_stateful_team_projector() {
    let lit_id = EntityId {
        idx: 20,
        generation: 1,
    };
    let off_id = EntityId {
        idx: 21,
        generation: 1,
    };
    let raw = WorldView {
        tick: 9000,
        units: vec![
            fogged_watcher(lit_id, EffectId::VISION_GRANT, Some(Team::Radiant)),
            fogged_watcher(off_id, EffectId::LAMP_OFF, None),
        ],
        ..WorldView::default()
    };

    let mut projector = TeamProjector::new(Team::Dire);
    let Some(ServerMsg::Snapshot { view }) =
        projector.project_record(&ReplayRecord::Msg(ServerMsg::Snapshot { view: raw }))
    else {
        panic!("expected projected snapshot from TeamProjector");
    };

    let lit_handle = projector
        .remapped_id(lit_id)
        .expect("lit watcher remapped handle");
    let off_handle = projector
        .remapped_id(off_id)
        .expect("off watcher remapped handle");
    let lit = view.unit(lit_handle).expect("projected lit watcher");
    let off = view.unit(off_handle).expect("projected off watcher");
    assert_eq!(lit.lit_for, None, "fixture watcher lit_for is redacted");
    assert_eq!(
        lit.objective_ready, None,
        "fixture watcher objective_ready is redacted"
    );

    let leaked_lit: Vec<_> = lit.effects.iter().map(|e| e.id).collect();
    let leaked_off: Vec<_> = off.effects.iter().map(|e| e.id).collect();
    assert!(
        !leaked_lit.contains(&EffectId::VISION_GRANT) && !leaked_off.contains(&EffectId::LAMP_OFF),
        "expected TeamProjector to hide lamp state modifiers on fogged watchers, got lit={leaked_lit:?}, off={leaked_off:?}"
    );
}
