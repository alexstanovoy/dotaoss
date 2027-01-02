use dotaoss_proto::{HeroId, MapId, MatchInfo, Pick, SlotId, Team, TickMode, Ticks};

use crate::{MatchInfoError, MatchStatic, SessionError};

fn info() -> MatchInfo {
    MatchInfo {
        match_id: 1,
        map: MapId(0),
        tick_rate: 30,
        mode: TickMode::Lockstep,
        picks: vec![Pick {
            slot: SlotId::of::<0>(),
            team: Team::Radiant,
            hero: HeroId::PUDGE,
        }],
        neutral_items: false,
        cheats: false,
        catalogue: dotaoss_core::Catalogue::FULL.items(),
        rules: dotaoss_proto::MatchRules {
            pregame_ticks: Ticks::ZERO,
            shop_range: 0,
            objectives: dotaoss_proto::ObjectiveSet::NONE,
            runes: dotaoss_proto::RuneSet::NONE,
            universal_shop: false,
            ..dotaoss_core::rules_for(MapId(0), dotaoss_proto::RulePreset::Default)
        },
    }
}

#[test]
fn retired_map_ids_are_rejected_with_clear_messages() {
    for (id, expected) in [
        (MapId(2), "map id 2 is retired"),
        (MapId(3), "map id 3 is retired"),
        (MapId(99), "unsupported map id 99"),
    ] {
        let mut frame = info();
        frame.map = id;
        let err = MatchStatic::new(&frame).expect_err("retired or unknown map must be refused");
        assert_eq!(
            err,
            SessionError::MatchInfo(MatchInfoError::UnsupportedMap(id))
        );
        assert!(err.to_string().contains(expected), "{err}");
    }
}

#[test]
fn match_static_rejects_out_of_range_rule_bounds() {
    let mut zero_pregame = info();
    zero_pregame.rules.pregame_ticks = Ticks::ZERO;
    assert!(MatchStatic::new(&zero_pregame).is_ok());

    let mut over_death = info();
    let bad_death = dotaoss_core::rules::MAX_DEATH_LIMIT + 1;
    over_death.rules.death_limit = bad_death;
    let err = MatchStatic::new(&over_death).expect_err("death_limit above max must be refused");
    assert!(matches!(
        err,
        SessionError::MatchInfo(MatchInfoError::RuleOutOfRange(_))
    ));
    assert!(
        err.to_string().contains(&bad_death.to_string())
            && err
                .to_string()
                .contains(&dotaoss_core::rules::MAX_DEATH_LIMIT.to_string()),
        "{err}"
    );

    for bad_respawn in [0, dotaoss_core::rules::MAX_FIXED_RESPAWN_TICKS + 1] {
        let mut frame = info();
        frame.rules.fixed_respawn_ticks = Some(Ticks::new(bad_respawn));
        let err = MatchStatic::new(&frame).expect_err("bad respawn must be refused");
        assert!(matches!(
            err,
            SessionError::MatchInfo(MatchInfoError::RuleOutOfRange(_))
        ));
        assert!(
            err.to_string().contains(&bad_respawn.to_string())
                && err
                    .to_string()
                    .contains(&dotaoss_core::rules::MAX_FIXED_RESPAWN_TICKS.to_string()),
            "{err}"
        );
    }

    let mut over_pregame = info();
    let bad_pregame = dotaoss_core::rules::MAX_PREGAME_TICKS + 1;
    over_pregame.rules.pregame_ticks = Ticks::new(bad_pregame);
    let err = MatchStatic::new(&over_pregame).expect_err("pregame above max must be refused");
    assert!(matches!(
        err,
        SessionError::MatchInfo(MatchInfoError::RuleOutOfRange(_))
    ));
    assert!(
        err.to_string().contains(&bad_pregame.to_string())
            && err
                .to_string()
                .contains(&dotaoss_core::rules::MAX_PREGAME_TICKS.to_string()),
        "{err}"
    );
}

#[test]
fn shop_context_rejects_home_ranges_that_cannot_be_predicted_without_overflow() {
    for range in [i32::MIN, -1, 32768, i32::MAX] {
        let mut frame = info();
        frame.rules.shop_range = range;
        let err = MatchStatic::new(&frame).expect_err("bad shop_range must be refused");
        assert!(matches!(
            err,
            SessionError::MatchInfo(MatchInfoError::RuleOutOfRange(_))
        ));
        assert!(
            err.to_string().contains(&range.to_string())
                && err
                    .to_string()
                    .contains(&dotaoss_proto::Fixed::MAX.to_int().to_string()),
            "{err}"
        );
    }
}

#[test]
fn stands_clear_known_checks_terrain_trees_and_structures() {
    use dotaoss_proto::{PlantedTreeView, TreeKind, UnitKind, WorldView};
    let statics = MatchStatic::new(&info()).expect("valid match static");
    let view = WorldView::default();
    let open = dotaoss_core::map_of(dotaoss_core::DOTA_ID).hero_starts[0][0].at;
    assert!(
        statics.stands_clear_known(&view, open),
        "hero start ground is clear"
    );
    let mut view = view;
    view.planted_trees.push(PlantedTreeView {
        id: 1,
        pos: open,
        kind: TreeKind::Ordinary,
    });
    assert!(
        !statics.stands_clear_known(&view, open),
        "planted tree blocks drop/stand spot"
    );
    view.planted_trees.clear();
    let mut tower = crate::session::tests::unit_row(9, UnitKind::Tower, 1000);
    tower.pos = open;
    view.units.push(tower);
    assert!(
        !statics.stands_clear_known(&view, open),
        "living structure blocks drop/stand spot"
    );
}
