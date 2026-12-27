//! Internal Hero Demo unit tests covering `order_reach`, `LocalMatch::new` config refusal,
//! and mid-match `world.cheats = false` visibility/control reversion.
//! All protocol-observable Hero Demo E2E tests live in `crates/dotaoss_scenarios/tests/vision_lanes_modes/hero_demo.rs`.

use dotaoss_core::{DEMO_ID, hero_demo_rules, map_of, rules, rules_for};
use dotaoss_proto::{
    AbilitySlot, Cheat, EntityId, HeroId, ItemId, MapId, Order, RejectReason, RulePreset, Target,
    Team, Vec2,
};

use super::support::{LocalDriver, config};
use crate::game::{MatchConfig, OrderDelay};
use crate::local::LocalMatch;

/// Two players in one match with cheats on, Radiant in seat 0 and Dire in seat 1.
struct Pair {
    driver: LocalDriver<2>,
}

impl std::ops::Deref for Pair {
    type Target = LocalDriver<2>;
    fn deref(&self) -> &Self::Target {
        &self.driver
    }
}

impl std::ops::DerefMut for Pair {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.driver
    }
}

impl Pair {
    fn on_preset(map: MapId, preset: RulePreset, cheats: bool) -> Pair {
        let cfg = MatchConfig {
            map,
            rules: rules_for(map, preset),
            cheats,
            picks: super::support::fiend_against_fiend(),
            ..config()
        };
        Pair {
            driver: LocalDriver::new(&cfg, false, false),
        }
    }

    fn hero_demo(cheats: bool) -> Pair {
        Self::on_preset(DEMO_ID, RulePreset::HeroDemo, cheats)
    }

    /// The hero seat 1 stands up on its own side with the panel's ALLY, a created hero of Dire.
    fn dire_creates_an_ally(&mut self) -> EntityId {
        self.give_cheat(
            1,
            None,
            Cheat::CreateHero {
                hero: HeroId::PUDGE,
                enemy: false,
                at: rules::DEMO_LANE_CORNERS[2],
            },
        );
        assert_eq!(self.rejected[1], []);
        let row = self.view(1).players.last().expect("the created seat");
        assert!(row.slot.index() >= 2 && row.team == Team::Dire, "{row:?}");
        row.unit.expect("its hero")
    }

    /// Reveals the last created hero to seat 0 and returns seat 0's wire handle for it.
    fn seat0_handle_of_last(&mut self) -> EntityId {
        self.give_cheat(0, None, Cheat::AllVision { on: true });
        self.view(0)
            .players
            .last()
            .expect("the created seat")
            .unit
            .expect("seat 0 sees the created hero")
    }
}

#[test]
fn every_order_names_whose_it_is_and_only_a_heros_doing_reaches_a_controlled_hero() {
    use crate::game::WorldOrder;
    use crate::game::systems::{Reach, order_reach};
    let unit = [
        WorldOrder::from_hud(Order::Move {
            target: dotaoss_proto::NavTarget::None,
        }),
        WorldOrder::from_hud(Order::Attack {
            target: dotaoss_proto::AttackTarget::None,
        }),
        WorldOrder::from_hud(Order::Cast {
            slot: AbilitySlot::of::<0>(),
            target: Target::None,
        }),
        WorldOrder::from_hud(Order::Buy {
            item: ItemId::BLINK_DAGGER,
        }),
        WorldOrder::from_hud(Order::Learn {
            slot: AbilitySlot::of::<0>(),
        }),
        WorldOrder::from_hud(Order::LearnAttributeBonus),
    ];
    let seat = [
        WorldOrder::Seat(dotaoss_proto::SeatOrder::Glyph),
        WorldOrder::Seat(dotaoss_proto::SeatOrder::Buyback),
        WorldOrder::Seat(dotaoss_proto::SeatOrder::Scan {
            at: dotaoss_proto::MapPos::clamped(Vec2::ZERO),
        }),
        WorldOrder::Cheat(Box::new(Cheat::Refresh)),
    ];
    assert!(unit.iter().all(|order| order_reach(order) == Reach::Unit));
    assert!(seat.iter().all(|order| order_reach(order) == Reach::Seat));
}

#[test]
fn with_cheats_off_nobody_controls_a_created_hero_through_the_same_door() {
    let mut pair = Pair::hero_demo(true);
    let pudge1 = pair.dire_creates_an_ally();
    let pudge0 = pair.seat0_handle_of_last();
    // The same world with its cheats gone: the one gate closes control.
    pair.local.world_mut().cheats = false;
    pair.give(
        0,
        Some(pudge0),
        Order::Move {
            target: dotaoss_proto::NavTarget::None,
        },
    );
    assert_eq!(pair.rejected[0], [RejectReason::NotYourUnit]);
    pair.give(
        1,
        Some(pudge1),
        Order::Move {
            target: dotaoss_proto::NavTarget::None,
        },
    );
    assert_eq!(pair.rejected[1], [RejectReason::NotYourUnit]);
}

#[test]
fn a_match_set_up_in_process_refuses_the_hero_demo_without_cheats() {
    let cfg = MatchConfig {
        map: DEMO_ID,
        rules: hero_demo_rules(map_of(DEMO_ID)),
        cheats: false,
        ..config()
    };
    let refused = LocalMatch::new_with(&crate::KITS, &cfg, &[OrderDelay::NONE])
        .err()
        .expect("refused");
    assert_eq!(
        refused.to_string(),
        "match setup was refused: rules 'hero_demo' require cheats on"
    );
}

#[test]
fn with_cheats_off_a_created_hero_of_the_other_side_is_told_as_an_enemys_again() {
    let mut pair = Pair::hero_demo(true);
    pair.dire_creates_an_ally();
    assert!(
        pair.view(0)
            .players
            .last()
            .is_some_and(|row| row.unit.is_some())
    );
    pair.local.world_mut().cheats = false;
    pair.run(1);
    let row = pair.view(0).players.last().expect("the created seat's row");
    assert_eq!(row.unit, None, "a hero in the fog is not told");
    assert_eq!(
        (row.gold(), row.upgrades(), row.stash().is_some()),
        (None, None, false)
    );
    assert!(
        pair.view(0).talents.iter().all(|row| row.slot.index() < 2),
        "the created hero's talents are its side's again"
    );
}
