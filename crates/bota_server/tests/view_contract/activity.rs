//! `UnitView::activity` (V2): public effective activity modifiers (haste, injured, run-fast,
//! walk, visual flight distinct from ground unobstructed movement) and effective animation
//! playback rate in live views, team replay projections and fog.

use bota_core::{ModFlags, ModifierKind, StatDelta};
use bota_proto::{
    AbilityId, ActivityFlags, ActivityView, Cheat, DamageKind, EffectId, HeroId, Order,
    ReplayRecord, ServerMsg, StatusFlags, Target, Team, UnitActionPhase, UnitKind, UnitView, Vec2,
};
use bota_replay::project::TeamProjector;
use bota_server::game::{Entity, Modifier};

use crate::harness::{ContractHarness, config_solo_mid, pick};

fn arena_spaced(
    heroes: [HeroId; 2],
    gap: i32,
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
        let at = mid + Vec2::from_ints(seat as i32 * gap, 0);
        h.cheat(seat, Cheat::Teleport { at });
    }
    h.step_idle(4);
    let (own, foe) = (h.local.hero_of(0).unwrap(), h.local.hero_of(1).unwrap());
    (h, own, foe)
}

fn arena(
    heroes: [HeroId; 2],
    all_vision: bool,
    recorded: bool,
) -> (ContractHarness, Entity, Entity) {
    arena_spaced(heroes, 2000, all_vision, recorded)
}

fn unit_of(h: &ContractHarness, seat: usize, bearer: Entity) -> Option<&UnitView> {
    h.seat_view(seat).unit(h.handle_of(seat, bearer)?)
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

fn put(h: &mut ContractHarness, bearer: Entity, kind: ModifierKind) {
    let m = Modifier::new(kind, Some(bearer), None, Some(600));
    h.local.world_mut().put_modifier(bearer, m);
}

#[test]
fn kv_move_speed_classes_and_haste_match_in_both_views_and_replay() {
    // Crystal Maiden has KV MovementSpeedActivityModifiers: walk >= 0, run >= 320, run_fast >= 345.
    let (mut h, own, _foe) = arena([HeroId::CRYSTAL_MAIDEN, HeroId::AXE], true, true);
    let base = unit_of(&h, 0, own).unwrap().activity;
    assert_eq!(base.modifiers.bits, ActivityFlags::WALK);
    assert_eq!(base.rate_bp, ActivityView::NOMINAL_RATE_BP);
    assert_eq!(unit_of(&h, 1, own).unwrap().activity, base);

    // +40 flat MS (280 -> 320): enters KV "run" tier (0 speed bits).
    put(
        &mut h,
        own,
        ModifierKind::stat_mod(
            EffectId::HASTENED,
            StatDelta {
                move_speed: 40,
                ..StatDelta::ZERO
            },
            ModFlags::NONE,
        ),
    );
    h.step_idle(2);
    let run_own = unit_of(&h, 0, own).unwrap().activity;
    assert_eq!(run_own, unit_of(&h, 1, own).unwrap().activity);
    assert_eq!(run_own.modifiers.bits, 0);

    // +70 flat MS (280 -> 350 >= 345): enters KV "run_fast" tier.
    h.local
        .world_mut()
        .modifiers
        .get_mut(own)
        .unwrap()
        .0
        .clear();
    put(
        &mut h,
        own,
        ModifierKind::stat_mod(
            EffectId::HASTENED,
            StatDelta {
                move_speed: 70,
                ..StatDelta::ZERO
            },
            ModFlags::NONE,
        ),
    );
    h.step_idle(2);
    let fast_own = unit_of(&h, 0, own).unwrap().activity;
    assert_eq!(fast_own, unit_of(&h, 1, own).unwrap().activity);
    assert_eq!(fast_own.modifiers.bits, ActivityFlags::RUN_FAST);
    assert_eq!(fast_own.rate_bp, 12_500);

    // Haste Rune sets HASTE (overriding RUN_FAST); low HP does NOT set a hand-tuned INJURED bit.
    h.local
        .world_mut()
        .modifiers
        .get_mut(own)
        .unwrap()
        .0
        .clear();
    put(&mut h, own, ModifierKind::RuneHaste);
    let max_hp = unit_of(&h, 0, own).unwrap().max_hp;
    let drop_hp = max_hp - (max_hp / 5).max(1);
    h.local
        .world_mut()
        .push_hit(None, own, drop_hp, DamageKind::Pure, None);
    h.step_idle(2);
    let hasted_own = unit_of(&h, 0, own).unwrap().activity;
    let hasted_foe = unit_of(&h, 1, own).unwrap().activity;
    assert_eq!(hasted_own, hasted_foe);
    assert_eq!(hasted_own.modifiers.bits, ActivityFlags::HASTE);
    assert!(hasted_own.rate_bp > 19_000, "{hasted_own:?}");

    // Replay projection for Dire matches live Dire view.
    let records = h.local.take_records();
    let replayed = last_projected_unit(&records, Team::Dire, HeroId::CRYSTAL_MAIDEN)
        .expect("Dire sees Radiant hero in replay");
    assert_eq!(replayed.activity, hasted_foe);

    // A hero with no KV MovementSpeedActivityModifiers (Pudge) gets no invented speed bits.
    let (mut h2, pudge, _) = arena([HeroId::PUDGE, HeroId::AXE], true, false);
    put(&mut h2, pudge, ModifierKind::Hastened { pct: 40 });
    h2.step_idle(2);
    let pudge_act = unit_of(&h2, 0, pudge).unwrap().activity;
    assert_eq!(pudge_act.modifiers.bits, 0);
    assert!(
        pudge_act.rate_bp >= 13_900 && pudge_act.rate_bp <= 14_100,
        "{pudge_act:?}"
    );
}

#[test]
fn visual_flight_is_distinct_from_ground_unobstructed_movement() {
    let (mut h, own, _foe) = arena([HeroId::BATRIDER, HeroId::AXE], true, true);

    // Ground unobstructed movement (ModFlags::FREE_PATHING without FLIES):
    // sets StatusFlags::FLYING_MOVEMENT, must NOT set ActivityFlags::FLYING.
    put(
        &mut h,
        own,
        ModifierKind::state(EffectId::HASTENED, ModFlags::FREE_PATHING),
    );
    h.step_idle(2);
    let ground_free = unit_of(&h, 0, own).unwrap();
    assert_ne!(
        ground_free.statuses.bits & StatusFlags::FLYING_MOVEMENT,
        0,
        "free pathing sets FLYING_MOVEMENT"
    );
    assert_eq!(
        ground_free.activity.modifiers.bits & ActivityFlags::FLYING,
        0,
        "ground free-pathing must NOT set visual ActivityFlags::FLYING"
    );
    assert_eq!(unit_of(&h, 1, own).unwrap().activity, ground_free.activity);

    // Visual flight (ModifierKind::Flying): sets BOTH FLYING_MOVEMENT and ActivityFlags::FLYING.
    h.local
        .world_mut()
        .modifiers
        .get_mut(own)
        .unwrap()
        .0
        .clear();
    put(&mut h, own, ModifierKind::Flying);
    h.step_idle(2);
    let flying_own = unit_of(&h, 0, own).unwrap();
    let flying_foe_activity = unit_of(&h, 1, own).unwrap().activity;
    assert_ne!(flying_own.statuses.bits & StatusFlags::FLYING_MOVEMENT, 0);
    assert_ne!(
        flying_own.activity.modifiers.bits & ActivityFlags::FLYING,
        0
    );
    assert_eq!(flying_own.activity, flying_foe_activity);

    // Native flying courier (level 18 hero -> flying courier) also carries ActivityFlags::FLYING.
    let courier = h
        .seat_view(0)
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Courier)
        .expect("Radiant courier");
    assert_ne!(
        courier.activity.modifiers.bits & ActivityFlags::FLYING,
        0,
        "flying courier sets ActivityFlags::FLYING"
    );

    // Replay parity for opponent.
    let records = h.local.take_records();
    let replayed = last_projected_unit(&records, Team::Dire, HeroId::BATRIDER)
        .expect("Dire sees Batrider in replay");
    assert_eq!(replayed.activity, flying_foe_activity);
}

#[test]
fn attack_and_cast_animation_rates_track_effective_attack_and_cast_speed() {
    let (mut h, own, foe) = arena_spaced([HeroId::PUDGE, HeroId::AXE], 300, true, false);
    // Boost attack speed by +150 (effective AS well above 250, beyond any old 1.85x clamp).
    put(
        &mut h,
        own,
        ModifierKind::stat_mod(
            EffectId::HASTENED,
            StatDelta {
                attack_speed: 150,
                ..StatDelta::ZERO
            },
            ModFlags::NONE,
        ),
    );
    h.step_idle(1);
    let target = h.handle_of(0, foe).unwrap();
    h.step_orders(&[(
        0,
        None,
        Order::Attack {
            target: Target::Unit(target),
        },
    )]);
    let mut saw_attack_rate = None;
    for _ in 0..40 {
        h.step_idle(1);
        let u = unit_of(&h, 0, own).unwrap();
        if matches!(
            u.action_phase.map(|p| p.phase),
            Some(UnitActionPhase::AttackWindup | UnitActionPhase::AttackBackswing)
        ) {
            saw_attack_rate = Some((u.attack_speed, u.activity.rate_bp));
            assert_eq!(unit_of(&h, 1, own).unwrap().activity, u.activity);
            break;
        }
    }
    let (as_int, rate_bp) = saw_attack_rate.expect("observed attack animation phase");
    assert!(as_int >= 250, "attack speed boosted: {as_int}");
    assert!(
        rate_bp >= 25_000,
        "attack animation rate scales linearly without 1.85x cap: as={as_int} rate_bp={rate_bp}"
    );

    // Cast Meat Hook (0.3s cast point) and verify cast animation rate during CastPoint.
    let hook_slot = unit_of(&h, 0, own)
        .unwrap()
        .abilities
        .iter()
        .position(|a| a.id == AbilityId::MEAT_HOOK)
        .expect("Meat Hook slot") as u8;
    h.step_orders(&[(
        0,
        None,
        Order::Learn {
            slot: bota_proto::AbilitySlot(hook_slot),
        },
    )]);
    h.step_idle(1);
    let aim = unit_of(&h, 0, foe).unwrap().pos;
    h.step_orders(&[(
        0,
        None,
        Order::Cast {
            slot: bota_proto::AbilitySlot(hook_slot),
            target: Target::Pos(aim),
        },
    )]);
    let mut saw_cast_rate = None;
    for _ in 0..20 {
        h.step_idle(1);
        let u = unit_of(&h, 0, own).unwrap();
        if matches!(
            u.action_phase.map(|p| p.phase),
            Some(UnitActionPhase::CastPoint)
        ) {
            saw_cast_rate = Some(u.activity.rate_bp);
            assert_eq!(unit_of(&h, 1, own).unwrap().activity, u.activity);
            break;
        }
    }
    assert_eq!(saw_cast_rate, Some(ActivityView::NOMINAL_RATE_BP));
}

#[test]
fn fogged_unit_activity_is_withheld_from_opponent_in_live_view_and_replay() {
    let (mut h, own, foe) = arena([HeroId::PUDGE, HeroId::AXE], false, true);
    h.cheat(
        1,
        Cheat::Teleport {
            at: Vec2::from_ints(12000, 12000),
        },
    );
    h.step_idle(6);
    put(&mut h, own, ModifierKind::RuneHaste);
    h.step_idle(2);

    // Own side sees haste; Dire sees nothing of the fogged Radiant hero.
    assert_ne!(
        unit_of(&h, 0, own).unwrap().activity.modifiers.bits & ActivityFlags::HASTE,
        0
    );
    assert!(unit_of(&h, 1, own).is_none());
    let _ = foe;

    let records = h.local.take_records();
    assert!(last_projected_unit(&records, Team::Dire, HeroId::PUDGE).is_none());
    let own_replayed = last_projected_unit(&records, Team::Radiant, HeroId::PUDGE)
        .expect("Radiant sees own hero in replay");
    assert_ne!(
        own_replayed.activity.modifiers.bits & ActivityFlags::HASTE,
        0
    );
}
