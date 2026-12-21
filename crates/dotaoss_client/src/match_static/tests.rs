use dotaoss_proto::{
    HeroId, ItemId, MapId, MatchInfo, Pick, ShopEntry, SlotId, Team, TickMode, Ticks, Vec2,
};

use crate::{MatchStatic, SessionError};

fn info(shop: Vec<ShopEntry>) -> MatchInfo {
    MatchInfo {
        match_id: 1,
        map: MapId(0),
        tick_rate: 30,
        trees: Vec::new(),
        terrain_cells: 128,
        terrain_rle: vec![(16384, 0x80)],
        opaque_cells: Vec::new(),
        mode: TickMode::Lockstep,
        picks: vec![Pick {
            slot: SlotId::of::<0>(),
            team: Team::Radiant,
            hero: HeroId::PUDGE,
        }],
        shop,
        fountains: [Vec2::ZERO; 2],
        secret_shops: Vec::new(),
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
        let mut frame = info(Vec::new());
        frame.map = id;
        let err = MatchStatic::new(&frame).expect_err("retired or unknown map must be refused");
        assert_eq!(err, SessionError::UnsupportedMap(id));
        assert!(err.to_string().contains(expected), "{err}");
    }
}

#[test]
fn match_static_rejects_out_of_range_rule_bounds() {
    let mut zero_pregame = info(Vec::new());
    zero_pregame.rules.pregame_ticks = Ticks::ZERO;
    assert!(MatchStatic::new(&zero_pregame).is_ok());

    let mut over_death = info(Vec::new());
    let bad_death = dotaoss_core::rules::MAX_DEATH_LIMIT + 1;
    over_death.rules.death_limit = bad_death;
    let err = MatchStatic::new(&over_death).expect_err("death_limit above max must be refused");
    assert!(matches!(err, SessionError::RuleOutOfRange(_)));
    assert!(
        err.to_string().contains(&bad_death.to_string())
            && err
                .to_string()
                .contains(&dotaoss_core::rules::MAX_DEATH_LIMIT.to_string()),
        "{err}"
    );

    for bad_respawn in [0, dotaoss_core::rules::MAX_FIXED_RESPAWN_TICKS + 1] {
        let mut frame = info(Vec::new());
        frame.rules.fixed_respawn_ticks = Some(Ticks::new(bad_respawn));
        let err = MatchStatic::new(&frame).expect_err("bad respawn must be refused");
        assert!(matches!(err, SessionError::RuleOutOfRange(_)));
        assert!(
            err.to_string().contains(&bad_respawn.to_string())
                && err
                    .to_string()
                    .contains(&dotaoss_core::rules::MAX_FIXED_RESPAWN_TICKS.to_string()),
            "{err}"
        );
    }

    let mut over_pregame = info(Vec::new());
    let bad_pregame = dotaoss_core::rules::MAX_PREGAME_TICKS + 1;
    over_pregame.rules.pregame_ticks = Ticks::new(bad_pregame);
    let err = MatchStatic::new(&over_pregame).expect_err("pregame above max must be refused");
    assert!(matches!(err, SessionError::RuleOutOfRange(_)));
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
        let mut frame = info(Vec::new());
        frame.rules.shop_range = range;
        let err = MatchStatic::new(&frame).expect_err("bad shop_range must be refused");
        assert!(matches!(err, SessionError::RuleOutOfRange(_)));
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
fn a_secret_shop_rejects_a_crossing_footprint_even_when_each_corner_turns_left() {
    let points = [(200, 64), (329, 158), (280, 310), (120, 310), (71, 158)];
    let mut frame = info(Vec::new());
    frame.secret_shops = vec![dotaoss_proto::ShopZoneView {
        pos: Vec2::from_ints(200, 200),
        corners: [0, 2, 4, 1, 3]
            .map(|index| Vec2::from_ints(points[index].0, points[index].1))
            .to_vec(),
    }];
    assert_eq!(
        MatchStatic::new(&frame),
        Err(SessionError::Stream(
            "shop zone must be a convex counter-clockwise polygon"
        ))
    );
}

#[test]
fn a_secret_shop_rejects_an_out_of_map_shopkeeper() {
    let mut frame = info(Vec::new());
    frame.secret_shops = vec![dotaoss_proto::ShopZoneView {
        pos: Vec2::from_ints(9000, 128),
        corners: vec![
            Vec2::from_ints(64, 64),
            Vec2::from_ints(256, 64),
            Vec2::from_ints(256, 256),
            Vec2::from_ints(64, 256),
        ],
    }];
    let Err(SessionError::PositionOutOfMap { field, .. }) = MatchStatic::new(&frame) else {
        panic!("out-of-map shopkeeper rejected")
    };
    assert_eq!(field, "ShopZoneView.pos");
}

/// Each item of a chain made of sixteen of the next: laid out whole, the
/// first would be 16^39 items, which froze a client asked what it still
/// lacks of it.
#[test]
fn a_shop_whose_recipes_multiply_out_is_refused() {
    let chain = 40u16;
    let shop = (0..chain)
        .map(|at| ShopEntry {
            id: ItemId(at),
            cost: 1,
            components: if at + 1 < chain {
                vec![ItemId(at + 1); 16]
            } else {
                Vec::new()
            },
            alternatives: Vec::new(),
            secret_shop: false,
        })
        .collect();
    assert_eq!(
        MatchStatic::new(&info(shop)),
        Err(SessionError::InvalidShop("has a recipe tree too large"))
    );
}
