//! V6: `AbilityView::{visible, enabled, alternate_action}` and `ItemView::alternate_action`
//! derived from the simulation's own rules, with public visibility and own-side/full-view-only
//! private legality in live views and `TeamProjector` replays.

use bota_proto::{
    AbilityId, AbilitySlot, AbilityView, Aim, AlternateAction, Cheat, HeroId, ItemId, ItemView,
    Order, ReplayRecord, ServerMsg, Target, Team, UnitView, Vec2,
};
use bota_replay::project::TeamProjector;
use bota_server::game::Entity;

use crate::harness::{ContractHarness, config_solo_mid, pick};

fn arena(
    heroes: [HeroId; 2],
    all_vision: bool,
    recorded: bool,
) -> (ContractHarness, Entity, Entity) {
    let picks = vec![
        pick(0, Team::Radiant, heroes[0]),
        pick(1, Team::Dire, heroes[1]),
    ];
    let cfg = config_solo_mid(picks, true);
    let mut h = if recorded {
        ContractHarness::new_recorded(cfg)
    } else {
        ContractHarness::new(cfg)
    };
    let mid = Vec2::from_ints(7500, 7500);
    h.cheat(0, Cheat::AllVision { on: all_vision });
    h.cheat(0, Cheat::TimeOfDay { night: false });
    for seat in [0, 1] {
        h.cheat(seat, Cheat::Levels { count: 18 });
        let at = mid + Vec2::from_ints(seat as i32 * 400, 0);
        h.cheat(seat, Cheat::Teleport { at });
    }
    h.step_idle(4);
    let (own, foe) = (h.local.hero_of(0).unwrap(), h.local.hero_of(1).unwrap());
    (h, own, foe)
}

fn unit_of(h: &ContractHarness, seat: usize, bearer: Entity) -> Option<&UnitView> {
    h.seat_view(seat).unit(h.handle_of(seat, bearer)?)
}

fn ability_of(unit: &UnitView, id: AbilityId) -> &AbilityView {
    unit.abilities
        .iter()
        .find(|a| a.id == id)
        .unwrap_or_else(|| {
            panic!(
                "{id:?} not in {:?}",
                unit.abilities.iter().map(|a| a.id).collect::<Vec<_>>()
            )
        })
}

fn ability_slot(h: &ContractHarness, seat: usize, bearer: Entity, id: AbilityId) -> AbilitySlot {
    let idx = unit_of(h, seat, bearer)
        .unwrap()
        .abilities
        .iter()
        .position(|a| a.id == id)
        .unwrap_or_else(|| panic!("{id:?} slot missing"));
    AbilitySlot(idx as u8)
}

fn item_of(unit: &UnitView, id: ItemId) -> &ItemView {
    unit.items
        .iter()
        .flatten()
        .find(|i| i.id == id)
        .unwrap_or_else(|| panic!("{id:?} not in inventory"))
}

fn learn(h: &mut ContractHarness, seat: usize, bearer: Entity, id: AbilityId) {
    let slot = ability_slot(h, seat, bearer, id);
    h.step_orders(&[(seat, None, Order::Learn { slot })]);
    h.step_idle(1);
}

fn last_projected_unit(records: &[ReplayRecord], team: Team, hero: HeroId) -> Option<UnitView> {
    let mut projector = TeamProjector::new(team);
    let mut found = None;
    for record in records {
        if let Some(ServerMsg::Snapshot { view }) = projector.project_record(record) {
            found = view
                .units
                .into_iter()
                .find(|u| u.hero == Some(hero) && !u.is_illusion);
        }
    }
    found
}

#[test]
fn unstable_concoction_visibility_flips_publicly_while_legality_stays_private() {
    let (mut h, own, _foe) = arena([HeroId::ALCHEMIST, HeroId::AXE], true, true);
    learn(&mut h, 0, own, AbilityId::UNSTABLE_CONCOCTION);

    // Before brewing: Concoction is visible & enabled; Throw is hidden & disabled.
    let own_u = unit_of(&h, 0, own).unwrap();
    let foe_u = unit_of(&h, 1, own).unwrap();
    assert!(ability_of(own_u, AbilityId::UNSTABLE_CONCOCTION).visible);
    assert_eq!(
        ability_of(own_u, AbilityId::UNSTABLE_CONCOCTION).enabled,
        Some(true)
    );
    assert!(!ability_of(own_u, AbilityId::UNSTABLE_CONCOCTION_THROW).visible);
    assert_eq!(
        ability_of(own_u, AbilityId::UNSTABLE_CONCOCTION_THROW).enabled,
        Some(false)
    );
    // Enemy sees public visibility, never private enabled/alternate_action.
    assert!(ability_of(foe_u, AbilityId::UNSTABLE_CONCOCTION).visible);
    assert!(!ability_of(foe_u, AbilityId::UNSTABLE_CONCOCTION_THROW).visible);
    assert_eq!(
        ability_of(foe_u, AbilityId::UNSTABLE_CONCOCTION).enabled,
        None
    );
    assert_eq!(
        ability_of(foe_u, AbilityId::UNSTABLE_CONCOCTION_THROW).enabled,
        None
    );

    // Begin brewing Unstable Concoction.
    let slot = ability_slot(&h, 0, own, AbilityId::UNSTABLE_CONCOCTION);
    h.step_orders(&[(
        0,
        None,
        Order::Cast {
            slot,
            target: Target::None,
        },
    )]);
    h.step_idle(4);

    let own_u = unit_of(&h, 0, own).unwrap();
    let foe_u = unit_of(&h, 1, own).unwrap();
    assert!(!ability_of(own_u, AbilityId::UNSTABLE_CONCOCTION).visible);
    assert!(ability_of(own_u, AbilityId::UNSTABLE_CONCOCTION_THROW).visible);
    assert_eq!(
        ability_of(own_u, AbilityId::UNSTABLE_CONCOCTION_THROW).enabled,
        Some(true)
    );
    // Enemy live view sees the public visibility flip, still no private enabled/alternate_action.
    assert!(!ability_of(foe_u, AbilityId::UNSTABLE_CONCOCTION).visible);
    assert!(ability_of(foe_u, AbilityId::UNSTABLE_CONCOCTION_THROW).visible);
    assert_eq!(
        ability_of(foe_u, AbilityId::UNSTABLE_CONCOCTION_THROW).enabled,
        None
    );
    assert_eq!(
        ability_of(foe_u, AbilityId::UNSTABLE_CONCOCTION_THROW).alternate_action,
        None
    );

    // Replay projection for Dire matches live Dire view.
    let records = h.local.take_records();
    let replayed = last_projected_unit(&records, Team::Dire, HeroId::ALCHEMIST)
        .expect("Dire sees Alchemist in replay");
    assert!(!ability_of(&replayed, AbilityId::UNSTABLE_CONCOCTION).visible);
    assert!(ability_of(&replayed, AbilityId::UNSTABLE_CONCOCTION_THROW).visible);
    assert_eq!(
        ability_of(&replayed, AbilityId::UNSTABLE_CONCOCTION_THROW).enabled,
        None
    );
    assert_eq!(
        ability_of(&replayed, AbilityId::UNSTABLE_CONCOCTION_THROW).alternate_action,
        None
    );
}

#[test]
fn the_four_named_ability_alternate_actions_come_from_rules_and_are_redacted_for_enemies() {
    let cases = [
        (
            HeroId::ABYSSAL_UNDERLORD,
            AbilityId::DARK_PORTAL,
            AlternateAction::Fountain,
        ),
        (
            HeroId::STORM_SPIRIT,
            AbilityId::STATIC_REMNANT,
            AlternateAction::NoneTarget,
        ),
        (
            HeroId::WRAITH_KING,
            AbilityId::REINCARNATION,
            AlternateAction::SelfUnit,
        ),
        (
            HeroId::VISAGE,
            AbilityId::STONE_FORM_SELF_CAST,
            AlternateAction::ToggleAuto,
        ),
    ];
    for (hero, ability, expected) in cases {
        let (mut h, own, _foe) = arena([hero, HeroId::AXE], true, true);
        if hero != HeroId::VISAGE {
            learn(&mut h, 0, own, ability);
        }
        let own_ab = ability_of(unit_of(&h, 0, own).unwrap(), ability);
        assert_eq!(
            own_ab.alternate_action,
            Some(expected),
            "{hero:?} {ability:?}"
        );
        assert!(own_ab.visible, "{hero:?} {ability:?}");

        let foe_ab = ability_of(unit_of(&h, 1, own).unwrap(), ability);
        assert_eq!(
            foe_ab.alternate_action, None,
            "enemy redacted: {hero:?} {ability:?}"
        );
        assert_eq!(foe_ab.enabled, None, "enemy redacted: {hero:?} {ability:?}");

        let records = h.local.take_records();
        let replayed =
            last_projected_unit(&records, Team::Dire, hero).expect("Dire sees hero in replay");
        let rep_ab = ability_of(&replayed, ability);
        assert_eq!(
            rep_ab.alternate_action, None,
            "replay redacted: {hero:?} {ability:?}"
        );
        assert_eq!(
            rep_ab.enabled, None,
            "replay redacted: {hero:?} {ability:?}"
        );
    }
}

#[test]
fn chainmail_ward_dispenser_and_generic_items_report_alternate_actions_privately() {
    // Clockwerk (Rattletrap) can consume Chainmail; Axe cannot.
    let (mut h, own, foe) = arena([HeroId::RATTLETRAP, HeroId::AXE], true, true);
    for item in [
        ItemId::CHAINMAIL,
        ItemId::WARD_DISPENSER,
        ItemId::BLINK_DAGGER,
        ItemId::GLIMMER_CAPE,
        ItemId::DAGON,
    ] {
        h.cheat(0, Cheat::Item { item });
    }
    h.cheat(
        0,
        Cheat::Item {
            item: ItemId::TOWN_PORTAL_SCROLL,
        },
    );
    h.cheat(
        1,
        Cheat::Item {
            item: ItemId::CHAINMAIL,
        },
    );
    h.step_idle(2);

    let own_view = unit_of(&h, 0, own).unwrap();
    // Temporarily consumable Chainmail on Clockwerk: Aim::Unit + SelfUnit.
    let cm = item_of(own_view, ItemId::CHAINMAIL);
    assert_eq!(cm.aim, Some(Aim::Unit));
    assert_eq!(cm.alternate_action, Some(AlternateAction::SelfUnit));

    // Normal Chainmail on Axe (own view of Axe): Aim::None + alternate_action::None.
    let axe_cm = item_of(unit_of(&h, 1, foe).unwrap(), ItemId::CHAINMAIL);
    assert_eq!(axe_cm.aim, None);
    assert_eq!(axe_cm.alternate_action, None);

    // Ward Dispenser, Blink Dagger, TP Scroll, Glimmer Cape, Dagon on Clockwerk's own view.
    assert_eq!(
        item_of(own_view, ItemId::WARD_DISPENSER).alternate_action,
        Some(AlternateAction::SwitchMode)
    );
    assert_eq!(
        item_of(own_view, ItemId::BLINK_DAGGER).alternate_action,
        Some(AlternateAction::Fountain)
    );
    assert_eq!(
        own_view.town_portal.as_ref().unwrap().alternate_action,
        Some(AlternateAction::Fountain)
    );
    assert_eq!(
        item_of(own_view, ItemId::GLIMMER_CAPE).alternate_action,
        Some(AlternateAction::SelfUnit)
    );
    assert_eq!(item_of(own_view, ItemId::DAGON).alternate_action, None);

    // Opponent (live view AND TeamProjector replay) gets None for every item alternate_action
    // and never learns Clockwerk's consumable Chainmail override.
    let foe_sees_clock = unit_of(&h, 1, own).unwrap();
    assert_eq!(item_of(foe_sees_clock, ItemId::CHAINMAIL).aim, None);
    for item in foe_sees_clock
        .items
        .iter()
        .flatten()
        .chain(foe_sees_clock.town_portal.iter())
    {
        assert_eq!(item.alternate_action, None, "enemy live item {:?}", item.id);
    }

    let records = h.local.take_records();
    let replayed = last_projected_unit(&records, Team::Dire, HeroId::RATTLETRAP)
        .expect("Dire sees Rattletrap in replay");
    assert_eq!(item_of(&replayed, ItemId::CHAINMAIL).aim, None);
    for item in replayed
        .items
        .iter()
        .flatten()
        .chain(replayed.town_portal.iter())
    {
        assert_eq!(
            item.alternate_action, None,
            "enemy replay item {:?}",
            item.id
        );
    }
}

#[test]
fn companion_ability_enabled_tracks_live_spell_state_privately() {
    let (mut h, own, _foe) = arena([HeroId::PUCK, HeroId::AXE], true, true);
    // Before learning Illusory Orb: both orb and jaunt are disabled.
    assert_eq!(
        ability_of(unit_of(&h, 0, own).unwrap(), AbilityId::ILLUSORY_ORB).enabled,
        Some(false)
    );
    assert_eq!(
        ability_of(unit_of(&h, 0, own).unwrap(), AbilityId::ETHEREAL_JAUNT).enabled,
        Some(false)
    );

    learn(&mut h, 0, own, AbilityId::ILLUSORY_ORB);
    assert_eq!(
        ability_of(unit_of(&h, 0, own).unwrap(), AbilityId::ILLUSORY_ORB).enabled,
        Some(true)
    );
    assert_eq!(
        ability_of(unit_of(&h, 0, own).unwrap(), AbilityId::ETHEREAL_JAUNT).enabled,
        Some(false)
    );

    // Cast Illusory Orb: Ethereal Jaunt flips to enabled while the orb is in flight!
    let slot = ability_slot(&h, 0, own, AbilityId::ILLUSORY_ORB);
    let from = unit_of(&h, 0, own).unwrap().pos;
    h.step_orders(&[(
        0,
        None,
        Order::Cast {
            slot,
            target: Target::Pos(from + Vec2::from_ints(1200, 0)),
        },
    )]);
    let mut jaunt_enabled = false;
    for _ in 0..20 {
        h.step_idle(1);
        let own_j = ability_of(unit_of(&h, 0, own).unwrap(), AbilityId::ETHEREAL_JAUNT);
        if own_j.enabled == Some(true) {
            jaunt_enabled = true;
            assert_eq!(
                ability_of(unit_of(&h, 1, own).unwrap(), AbilityId::ETHEREAL_JAUNT).enabled,
                None
            );
            break;
        }
    }
    assert!(
        jaunt_enabled,
        "Ethereal Jaunt becomes enabled while Illusory Orb flies"
    );

    let records = h.local.take_records();
    let replayed =
        last_projected_unit(&records, Team::Dire, HeroId::PUCK).expect("Dire sees Puck in replay");
    assert_eq!(
        ability_of(&replayed, AbilityId::ETHEREAL_JAUNT).enabled,
        None
    );
}
