//! Illusions of a hero made by a hero of another seat, as every session is told of them: the seat
//! that commands them, and no claim on the seat of a hero on the other side.

use bota_proto::{
    AbilityId, AbilitySlot, Cheat, HeroId, Order, Pick, SlotId, Target, Team, UnitKind, Vec2,
    WorldView,
};

use crate::harness::{ContractHarness, config_solo_mid, pick};

const MID: Vec2 = Vec2::from_ints(7500, 7500);

/// A match of `picks` gathered at mid, every seat at level 25 with Aghanim's Scepter.
fn gathered(picks: Vec<Pick>) -> ContractHarness {
    let seats = picks.len();
    let mut h = ContractHarness::new(config_solo_mid(picks, true));
    for seat in 0..seats {
        h.cheat(seat, Cheat::Levels { count: 24 });
        h.cheat(seat, Cheat::ToggleUpgrade { scepter: true });
        h.cheat(
            seat,
            Cheat::Teleport {
                at: MID + Vec2::from_ints(220 * seat as i32, 0),
            },
        );
    }
    h
}

fn slot_of(h: &ContractHarness, seat: usize, ability: AbilityId) -> AbilitySlot {
    let view = h.seat_view(seat);
    let hero = view.player(SlotId(seat as u8)).unwrap().unit.unwrap();
    let at = view
        .unit(hero)
        .unwrap()
        .abilities
        .iter()
        .position(|row| row.id == ability)
        .unwrap_or_else(|| panic!("seat {seat} lacks {ability:?}"));
    AbilitySlot(at as u8)
}

fn learn_and_cast(h: &mut ContractHarness, seat: usize, ability: AbilityId, target: Target) {
    let slot = slot_of(h, seat, ability);
    h.step_orders(&[(seat, None, Order::Learn { slot })]);
    h.cheat(seat, Cheat::Refresh);
    h.step_orders(&[(seat, None, Order::Cast { slot, target })]);
}

/// A seat's handle for the hero of another seat.
fn hero_handle(h: &ContractHarness, viewer: usize, seat: usize) -> bota_proto::EntityId {
    let hero = h.local.hero_of(seat).expect("seat hero");
    h.handle_of(viewer, hero).expect("visible hero")
}

/// The owners shown on every body of `hero` standing on `team`, other than the real hero, in
/// one view.
fn copy_owners(
    view: &WorldView,
    hero: HeroId,
    team: Team,
    real: Option<bota_proto::EntityId>,
) -> Vec<Option<SlotId>> {
    view.units
        .iter()
        .filter(|unit| {
            unit.kind == UnitKind::Hero
                && unit.hero == Some(hero)
                && unit.team == team
                && Some(unit.id) != real
        })
        .map(|unit| unit.owner)
        .collect()
}

/// Waits out Disruption's banish (2.75 s at rank one) and a second of its illusions.
const DISRUPTION_AND_ILLUSIONS: u32 = 120;

#[test]
fn disruption_of_an_enemy_hero_shows_its_illusions_as_shadow_demons_to_every_session() {
    let mut h = gathered(vec![
        pick(0, Team::Radiant, HeroId::SHADOW_DEMON),
        pick(1, Team::Dire, HeroId::AXE),
    ]);
    let axe = hero_handle(&h, 0, 1);
    learn_and_cast(&mut h, 0, AbilityId::DISRUPTION, Target::Unit(axe));
    h.step_idle(DISRUPTION_AND_ILLUSIONS);
    let shadow_demon = Some(SlotId(0));
    let views = [
        ("Shadow Demon", h.seat_view(0)),
        ("Axe", h.seat_view(1)),
        ("spectator", h.spectator.current().expect("spectator")),
    ];
    for (who, view) in views {
        assert_eq!(
            copy_owners(view, HeroId::AXE, Team::Radiant, None),
            [shadow_demon; 2],
            "{who} must see both Radiant Axe illusions commanded by Shadow Demon's seat"
        );
    }
}

#[test]
fn disruption_of_an_ally_masks_its_illusions_as_the_ally_to_the_other_side() {
    let mut h = gathered(vec![
        pick(0, Team::Radiant, HeroId::SHADOW_DEMON),
        pick(1, Team::Radiant, HeroId::AXE),
        pick(2, Team::Dire, HeroId::LION),
    ]);
    let axe = hero_handle(&h, 0, 1);
    learn_and_cast(&mut h, 0, AbilityId::DISRUPTION, Target::Unit(axe));
    h.step_idle(DISRUPTION_AND_ILLUSIONS);
    let real = h.seat_view(0).player(SlotId(1)).unwrap().unit;
    assert_eq!(
        copy_owners(h.seat_view(0), HeroId::AXE, Team::Radiant, real),
        [Some(SlotId(0)); 2],
        "Radiant is told its Axe illusions are Shadow Demon's to command"
    );
    // Dire cannot tell the illusions from the hero: every Axe body claims Axe's seat.
    assert_eq!(
        copy_owners(h.seat_view(2), HeroId::AXE, Team::Radiant, None),
        [Some(SlotId(1)); 3],
        "Dire must see the real Axe and both illusions under Axe's seat"
    );
}

#[test]
fn disruption_of_shadow_demon_himself_shows_his_illusions_as_his_own() {
    let mut h = gathered(vec![
        pick(0, Team::Radiant, HeroId::SHADOW_DEMON),
        pick(1, Team::Dire, HeroId::AXE),
    ]);
    let shadow_demon = hero_handle(&h, 0, 0);
    learn_and_cast(&mut h, 0, AbilityId::DISRUPTION, Target::Unit(shadow_demon));
    h.step_idle(DISRUPTION_AND_ILLUSIONS);
    assert_eq!(
        copy_owners(h.seat_view(1), HeroId::SHADOW_DEMON, Team::Radiant, None),
        [Some(SlotId(0)); 3],
        "Axe must see Shadow Demon and both illusions under Shadow Demon's seat"
    );
}

#[test]
fn reflection_of_an_enemy_hero_is_shown_without_an_owner_to_every_session() {
    let mut h = gathered(vec![
        pick(0, Team::Radiant, HeroId::TERRORBLADE),
        pick(1, Team::Dire, HeroId::AXE),
    ]);
    learn_and_cast(
        &mut h,
        0,
        AbilityId::REFLECTION,
        Target::Pos(MID + Vec2::from_ints(220, 0)),
    );
    h.step_idle(30);
    for (who, view) in [("Terrorblade", h.seat_view(0)), ("Axe", h.seat_view(1))] {
        assert_eq!(
            copy_owners(view, HeroId::AXE, Team::Radiant, None),
            [None],
            "{who} must see the Radiant Axe reflection commanded by no seat"
        );
    }
}

#[test]
fn wall_of_replica_of_an_enemy_hero_is_shown_as_dark_seers_to_every_session() {
    let mut h = gathered(vec![
        pick(0, Team::Radiant, HeroId::DARK_SEER),
        pick(1, Team::Dire, HeroId::AXE),
    ]);
    learn_and_cast(
        &mut h,
        0,
        AbilityId::WALL_OF_REPLICA,
        Target::Pos(MID + Vec2::from_ints(220, 0)),
    );
    h.step_idle(30);
    // Dark Seer's attacks on Axe add a Normal Punch replica of their own: every copy is his.
    for (who, view) in [("Dark Seer", h.seat_view(0)), ("Axe", h.seat_view(1))] {
        let owners = copy_owners(view, HeroId::AXE, Team::Radiant, None);
        assert!(
            !owners.is_empty() && owners.iter().all(|&owner| owner == Some(SlotId(0))),
            "{who} must see every Radiant Axe replica commanded by Dark Seer's seat: {owners:?}"
        );
    }
}

#[test]
fn dark_portrait_of_an_enemy_hero_is_shown_as_grimstrokes_to_every_session() {
    let mut h = gathered(vec![
        pick(0, Team::Radiant, HeroId::GRIMSTROKE),
        pick(1, Team::Dire, HeroId::AXE),
    ]);
    let axe = hero_handle(&h, 0, 1);
    h.cheat(0, Cheat::Refresh);
    let slot = slot_of(&h, 0, AbilityId::DARK_PORTRAIT);
    h.step_orders(&[(
        0,
        None,
        Order::Cast {
            slot,
            target: Target::Unit(axe),
        },
    )]);
    h.step_idle(30);
    for (who, view) in [("Grimstroke", h.seat_view(0)), ("Axe", h.seat_view(1))] {
        assert_eq!(
            copy_owners(view, HeroId::AXE, Team::Radiant, None),
            [Some(SlotId(0))],
            "{who} must see the Radiant Axe portrait commanded by Grimstroke's seat"
        );
    }
}
