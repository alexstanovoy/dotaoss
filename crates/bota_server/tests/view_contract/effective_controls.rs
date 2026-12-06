//! `EffectView::effective_controls`: the controls each effect holds on its bearer right now,
//! after immunity, in the live views of both sides, in the replay's projection and under fog.

use bota_core::{Control, ModFlags, ModifierKind, StatDelta};
use bota_proto::{
    AbilityId, Cheat, EffectId, EffectView, HeroId, ItemId, ItemSlot, Order, ReplayRecord,
    ServerMsg, StatusFlags, Target, Team, UnitView, Vec2,
};
use bota_replay::project::TeamProjector;
use bota_server::game::{Entity, Modifier};

use crate::harness::{ContractHarness, config_solo_mid, pick};
use crate::legality_parity::ability_slot;

const TICKS: u32 = 600;
const CONTROLS: u32 = StatusFlags::CONTROLS;

/// Two heroes standing together, the first recorded when asked.
fn arena(own: HeroId, recorded: bool) -> (ContractHarness, Entity, Entity) {
    let picks = vec![
        pick(0, Team::Radiant, own),
        pick(1, Team::Dire, HeroId::AXE),
    ];
    let cfg = config_solo_mid(picks, true);
    let mut h = if recorded {
        ContractHarness::new_recorded(cfg)
    } else {
        ContractHarness::new(cfg)
    };
    let mid = Vec2::from_ints(7500, 7500);
    h.cheat(0, Cheat::AllVision { on: true });
    for seat in [0, 1] {
        h.cheat(seat, Cheat::Levels { count: 18 });
        let at = mid + Vec2::from_ints(seat as i32 * 110, 0);
        h.cheat(seat, Cheat::Teleport { at });
        h.learn_slots(seat, &[0, 1, 2, 3, 4, 5]);
    }
    let (own, foe) = (h.local.hero_of(0).unwrap(), h.local.hero_of(1).unwrap());
    (h, own, foe)
}

fn flagged(effect: EffectId, flags: ModFlags) -> ModifierKind {
    ModifierKind::StatMod {
        effect,
        stackable: false,
        delta: StatDelta::ZERO,
        flags,
    }
}

fn unit_of(h: &ContractHarness, seat: usize, bearer: Entity) -> Option<&UnitView> {
    h.seat_view(seat).unit(h.handle_of(seat, bearer)?)
}

fn effect_in(h: &ContractHarness, seat: usize, bearer: Entity, id: EffectId) -> EffectView {
    *unit_of(h, seat, bearer)
        .expect("the bearer is in the view")
        .effects
        .iter()
        .find(|effect| effect.id == id)
        .unwrap_or_else(|| panic!("seat {seat} is told no {id:?} on the bearer"))
}

fn put(h: &mut ContractHarness, bearer: Entity, source: Entity, kind: ModifierKind, ticks: u32) {
    h.local
        .world_mut()
        .put_modifier(bearer, Modifier::new(kind, Some(source), None, Some(ticks)));
}

/// What each effect of the unit holds, by effect, in the order told.
fn held(unit: &UnitView) -> Vec<(EffectId, u32)> {
    unit.effects
        .iter()
        .map(|effect| (effect.id, effect.effective_controls))
        .collect()
}

#[test]
fn every_control_modifier_tells_its_controls_on_its_own_effect_to_both_sides() {
    let hexed = StatusFlags::HEXED
        | StatusFlags::SILENCED
        | StatusFlags::DISARMED
        | StatusFlags::MUTED
        | StatusFlags::BROKEN;
    let rows = [
        ("stun", ModifierKind::Stunned, StatusFlags::STUNNED),
        ("fear", ModifierKind::Feared, StatusFlags::FEARED),
        (
            "taunt",
            ModifierKind::Taunted {
                effect: EffectId::BERSERKERS_CALL,
            },
            StatusFlags::TAUNTED,
        ),
        (
            "silence",
            ModifierKind::Control {
                control: Control::Silence,
                effect: EffectId::SILENCED,
            },
            StatusFlags::SILENCED,
        ),
        (
            "mute",
            flagged(EffectId::DOOM, ModFlags::MUTED),
            StatusFlags::MUTED,
        ),
        (
            "hex",
            ModifierKind::Hexed {
                movespeed: 140,
                effect: EffectId::LION_VOODOO,
                breaks: true,
            },
            hexed,
        ),
        ("root", ModifierKind::Rooted, StatusFlags::ROOTED),
        ("disarm", ModifierKind::Disarmed, StatusFlags::DISARMED),
        (
            "leash",
            flagged(EffectId::POUNCE_LEASH, ModFlags::LEASHED),
            StatusFlags::LEASHED,
        ),
        ("break", ModifierKind::Broken, StatusFlags::BROKEN),
        (
            "generic stun",
            ModifierKind::Control {
                control: Control::Stun,
                effect: EffectId::BASHED,
            },
            StatusFlags::STUNNED,
        ),
    ];
    for (name, kind, expected) in rows {
        let (mut h, own, foe) = arena(HeroId::PUDGE, false);
        put(&mut h, foe, own, kind, TICKS);
        h.step_idle(2);
        for seat in [0, 1] {
            let effect = effect_in(&h, seat, foe, kind.effect_id());
            assert_eq!(effect.effective_controls, expected, "{name}, seat {seat}");
            assert_eq!(effect.ticks_total, Some(TICKS), "{name}, seat {seat}");
            assert_eq!(effect.ticks_left, Some(TICKS - 2), "{name}, seat {seat}");
            let bearer = unit_of(&h, seat, foe).unwrap();
            assert_eq!(
                bearer.statuses.bits & CONTROLS,
                expected,
                "{name}, seat {seat}: the unit's own conditions are the effect's controls"
            );
        }
    }
}

#[test]
fn an_effect_that_controls_nothing_tells_no_controls() {
    let (mut h, own, foe) = arena(HeroId::PUDGE, false);
    put(
        &mut h,
        foe,
        own,
        flagged(EffectId::POUNCE_LEASH, ModFlags::NONE),
        TICKS,
    );
    h.step_idle(2);
    for seat in [0, 1] {
        let effect = effect_in(&h, seat, foe, EffectId::POUNCE_LEASH);
        assert_eq!(effect.effective_controls, 0, "seat {seat}");
        assert_eq!(unit_of(&h, seat, foe).unwrap().statuses.bits & CONTROLS, 0);
    }
}

#[test]
fn a_hostile_control_under_debuff_immunity_keeps_its_timer_and_holds_nothing() {
    let (mut h, own, foe) = arena(HeroId::PUDGE, false);
    const IMMUNE_TICKS: u32 = 6;
    put(&mut h, foe, own, ModifierKind::SpellImmunity, IMMUNE_TICKS);
    put(&mut h, foe, own, ModifierKind::Stunned, TICKS);
    h.step_idle(3);
    for seat in [0, 1] {
        let stun = effect_in(&h, seat, foe, EffectId::STUNNED);
        assert_eq!(stun.effective_controls, 0, "seat {seat}: dormant");
        assert_eq!(
            stun.ticks_left,
            Some(TICKS - 3),
            "seat {seat}: the timer runs"
        );
        let bearer = unit_of(&h, seat, foe).unwrap();
        assert_eq!(
            bearer.statuses.bits & StatusFlags::STUNNED,
            0,
            "seat {seat}"
        );
    }
    h.step_idle(IMMUNE_TICKS);
    for seat in [0, 1] {
        let stun = effect_in(&h, seat, foe, EffectId::STUNNED);
        assert_eq!(
            stun.effective_controls,
            StatusFlags::STUNNED,
            "seat {seat}: it holds again"
        );
        assert_eq!(
            stun.ticks_left,
            Some(TICKS - 3 - IMMUNE_TICKS),
            "seat {seat}"
        );
        let bearer = unit_of(&h, seat, foe).unwrap();
        assert_eq!(
            bearer.statuses.bits & StatusFlags::STUNNED,
            StatusFlags::STUNNED
        );
    }
}

#[test]
fn a_control_that_pierces_debuff_immunity_holds_while_the_unit_is_immune() {
    let (mut h, own, foe) = arena(HeroId::PUDGE, false);
    put(&mut h, foe, own, ModifierKind::SpellImmunity, TICKS);
    h.local.world_mut().put_modifier(
        foe,
        Modifier::new(ModifierKind::Stunned, Some(own), None, Some(TICKS))
            .with_pierces_immunity(true),
    );
    h.step_idle(2);
    for seat in [0, 1] {
        let stun = effect_in(&h, seat, foe, EffectId::STUNNED);
        assert_eq!(stun.effective_controls, StatusFlags::STUNNED, "seat {seat}");
        let bearer = unit_of(&h, seat, foe).unwrap();
        assert_eq!(
            bearer.statuses.bits & StatusFlags::STUNNED,
            StatusFlags::STUNNED
        );
    }
}

#[test]
fn two_effects_of_one_control_each_hold_it_for_their_own_time() {
    let (mut h, own, foe) = arena(HeroId::PUDGE, false);
    put(&mut h, foe, own, ModifierKind::Stunned, 30);
    put(
        &mut h,
        foe,
        own,
        ModifierKind::Control {
            control: Control::Stun,
            effect: EffectId::BASHED,
        },
        90,
    );
    h.step_idle(1);
    for seat in [0, 1] {
        assert_eq!(
            effect_in(&h, seat, foe, EffectId::STUNNED).ticks_left,
            Some(29)
        );
        assert_eq!(
            effect_in(&h, seat, foe, EffectId::BASHED).ticks_left,
            Some(89)
        );
        for id in [EffectId::STUNNED, EffectId::BASHED] {
            assert_eq!(
                effect_in(&h, seat, foe, id).effective_controls,
                StatusFlags::STUNNED
            );
        }
    }
    h.step_idle(30);
    for seat in [0, 1] {
        let bearer = unit_of(&h, seat, foe).unwrap();
        assert_eq!(
            held(bearer).iter().find(|(id, _)| *id == EffectId::STUNNED),
            None,
            "seat {seat}: the short stun is over"
        );
        assert_eq!(
            effect_in(&h, seat, foe, EffectId::BASHED).effective_controls,
            StatusFlags::STUNNED
        );
        assert_eq!(
            bearer.statuses.bits & StatusFlags::STUNNED,
            StatusFlags::STUNNED
        );
    }
}

#[test]
fn a_hex_cast_by_a_hero_tells_every_control_it_holds() {
    let (mut h, _, foe) = arena(HeroId::LION, false);
    let hex = ability_slot(&h, 0, AbilityId::HEX);
    let target = h.handle_of(0, foe).unwrap();
    h.step_orders(&[(
        0,
        None,
        Order::Cast {
            slot: hex,
            target: Target::Unit(target),
        },
    )]);
    for _ in 0..60 {
        if unit_of(&h, 0, foe)
            .unwrap()
            .effects
            .iter()
            .any(|effect| effect.id == EffectId::LION_VOODOO)
        {
            break;
        }
        h.step_idle(1);
    }
    for seat in [0, 1] {
        let effect = effect_in(&h, seat, foe, EffectId::LION_VOODOO);
        let must =
            StatusFlags::HEXED | StatusFlags::SILENCED | StatusFlags::DISARMED | StatusFlags::MUTED;
        assert_eq!(effect.effective_controls & must, must, "seat {seat}");
        assert_eq!(
            effect.effective_controls,
            unit_of(&h, seat, foe).unwrap().statuses.bits & CONTROLS,
            "seat {seat}: no other effect holds a control here"
        );
        assert!(effect.ticks_left.is_some_and(|left| left > 0));
    }
}

/// The unit of the Axe seat in the last snapshot the replay projects for `team`.
fn replayed_foe(records: &[ReplayRecord], team: Team) -> Option<UnitView> {
    let mut replay = TeamProjector::new(team);
    let view = records
        .iter()
        .filter_map(|record| match replay.project_record(record)? {
            ServerMsg::Snapshot { view } => Some(view),
            _ => None,
        })
        .last()
        .expect("the replay has a projected snapshot");
    view.units
        .iter()
        .find(|unit| unit.hero == Some(HeroId::AXE))
        .cloned()
}

#[test]
fn the_team_replay_projects_effective_controls_as_the_live_views_tell_them() {
    let (mut h, own, foe) = arena(HeroId::PUDGE, true);
    put(&mut h, foe, own, ModifierKind::SpellImmunity, TICKS);
    put(&mut h, foe, own, ModifierKind::Stunned, TICKS);
    h.local.world_mut().put_modifier(
        foe,
        Modifier::new(
            ModifierKind::Control {
                control: Control::Silence,
                effect: EffectId::SILENCED,
            },
            Some(own),
            None,
            Some(TICKS),
        )
        .with_pierces_immunity(true),
    );
    h.step_idle(5);
    let live = [0, 1].map(|seat| held(unit_of(&h, seat, foe).unwrap()));
    assert!(
        live[0].contains(&(EffectId::SILENCED, StatusFlags::SILENCED))
            && live[0].contains(&(EffectId::STUNNED, 0)),
        "the live view tells a held silence and a dormant stun: {:?}",
        live[0]
    );
    let records = h.local.take_records();
    for (team, told) in [(Team::Radiant, &live[0]), (Team::Dire, &live[1])] {
        let projected = replayed_foe(&records, team).expect("the foe is in the projection");
        assert_eq!(&held(&projected), told, "{team:?}");
    }
}

/// Two heroes far out of one another's sight, the second recorded.
fn parted(recorded: bool) -> (ContractHarness, Entity, Entity) {
    let picks = vec![
        pick(0, Team::Radiant, HeroId::PUDGE),
        pick(1, Team::Dire, HeroId::AXE),
    ];
    let cfg = config_solo_mid(picks, true);
    let mut h = if recorded {
        ContractHarness::new_recorded(cfg)
    } else {
        ContractHarness::new(cfg)
    };
    h.cheat(
        0,
        Cheat::Teleport {
            at: Vec2::from_ints(4500, 4500),
        },
    );
    h.cheat(
        1,
        Cheat::Teleport {
            at: Vec2::from_ints(10500, 10500),
        },
    );
    let (own, foe) = (h.local.hero_of(0).unwrap(), h.local.hero_of(1).unwrap());
    (h, own, foe)
}

#[test]
fn a_side_that_cannot_see_the_unit_is_told_none_of_its_controls() {
    let (mut h, own, foe) = parted(true);
    put(&mut h, foe, own, ModifierKind::Stunned, TICKS);
    h.step_idle(3);
    assert!(
        unit_of(&h, 0, foe).is_none(),
        "the foe is in fog for seat 0"
    );
    let told = held(unit_of(&h, 1, foe).unwrap());
    assert!(
        told.contains(&(EffectId::STUNNED, StatusFlags::STUNNED)),
        "{told:?}"
    );
    let records = h.local.take_records();
    assert!(replayed_foe(&records, Team::Radiant).is_none());
    let projected = replayed_foe(&records, Team::Dire).expect("the Dire team sees its own");
    assert_eq!(held(&projected), told);
}

#[test]
fn a_stun_only_its_wearer_is_told_has_no_effect_row_and_stays_off_the_other_side() {
    let (mut h, own, foe) = arena(HeroId::PUDGE, true);
    put(&mut h, foe, own, ModifierKind::HookFollowthrough, TICKS);
    h.step_idle(3);
    let [opponent_told, wearer_told] = [0, 1].map(|seat| {
        let unit = unit_of(&h, seat, foe).unwrap();
        assert!(
            held(unit)
                .iter()
                .all(|(id, _)| *id != EffectId::HOOK_FOLLOWTHROUGH),
            "seat {seat}: no effect row tells it"
        );
        (unit.statuses.bits & StatusFlags::STUNNED, held(unit))
    });
    assert_eq!(
        wearer_told.0,
        StatusFlags::STUNNED,
        "the wearer's side is told it is held"
    );
    assert_eq!(opponent_told.0, 0, "the other side is not");
    let full = h.local.world().view_full();
    let recorded = full
        .units
        .iter()
        .find(|unit| unit.hero == Some(HeroId::AXE))
        .unwrap();
    assert!(
        held(recorded).contains(&(
            EffectId::HOOK_FOLLOWTHROUGH,
            StatusFlags::STUNNED | StatusFlags::MUTED
        )),
        "the whole-map view names its cause: {:?}",
        held(recorded)
    );
    let records = h.local.take_records();
    let wearer = replayed_foe(&records, Team::Dire).unwrap();
    assert_eq!(
        wearer.statuses.bits & StatusFlags::STUNNED,
        StatusFlags::STUNNED
    );
    assert_eq!(held(&wearer), wearer_told.1);
    let opponent = replayed_foe(&records, Team::Radiant).unwrap();
    assert_eq!(opponent.statuses.bits & StatusFlags::STUNNED, 0);
    assert_eq!(held(&opponent), opponent_told.1);
}

#[test]
fn a_unit_lifted_by_a_cyclone_is_held_by_the_effect_that_lifts_it() {
    let (mut h, own, foe) = arena(HeroId::PUDGE, false);
    h.cheat(
        0,
        Cheat::Item {
            item: ItemId::CYCLONE,
        },
    );
    let slot = unit_of(&h, 0, own)
        .unwrap()
        .items
        .iter()
        .position(|held| held.is_some_and(|held| held.id == ItemId::CYCLONE))
        .expect("the Cyclone is held");
    let target = h.handle_of(0, foe).unwrap();
    h.step_orders(&[(
        0,
        None,
        Order::Use {
            slot: ItemSlot(slot as u8),
            target: Target::Unit(target),
        },
    )]);
    for _ in 0..30 {
        h.step_idle(1);
        if unit_of(&h, 0, foe)
            .unwrap()
            .effects
            .iter()
            .any(|effect| effect.id == EffectId::CYCLONE)
        {
            break;
        }
    }
    for seat in [0, 1] {
        let unit = unit_of(&h, seat, foe).unwrap();
        let lift = effect_in(&h, seat, foe, EffectId::CYCLONE);
        assert_eq!(
            lift.effective_controls,
            StatusFlags::STUNNED | StatusFlags::MUTED,
            "seat {seat}: the lift holds the unit and its items"
        );
        assert_eq!(
            unit.statuses.bits & CONTROLS,
            StatusFlags::MUTED,
            "seat {seat}: the unit's conditions name the mute and leave the stun to the effect"
        );
    }
}
