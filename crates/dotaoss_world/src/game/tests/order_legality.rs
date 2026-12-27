//! Fixed-seed admission checks through the real lockstep order path.

use super::local::mid_config;
use crate::game::{Entity, Modifier, OrderDelay};
use crate::local::LocalMatch;
use dotaoss_core::admission::{Facts, UnknownReason, Verdict, mana_affordability};
use dotaoss_core::{Catalogue, Control, ModifierKind};
use dotaoss_proto::{
    AbilitySlot, Cheat, EffectId, EntityId, Fixed, HeroId, ItemId, ItemSlot, Order, OutgoingOrder,
    ServerMsg, SlotId, Target, Vec2, WorldView,
};

const SEED: u64 = 0x194b_70d3_18ff_2105;

fn send(local: &mut LocalMatch, order: Order, seq: u32) -> Vec<ServerMsg> {
    let given = OutgoingOrder::unit(
        seq,
        None,
        order,
        dotaoss_proto::Tick::new(local.tick()),
        dotaoss_proto::QueueMode::Now,
    );
    local.step(&[&[given], &[]]).expect("step").remove(0)
}

fn send_cheat(local: &mut LocalMatch, cheat: Cheat, seq: u32) -> Vec<ServerMsg> {
    let given = OutgoingOrder::cheat(seq, None, cheat, dotaoss_proto::Tick::new(local.tick()));
    local.step(&[&[given], &[]]).expect("step").remove(0)
}

fn base(hero: HeroId) -> (LocalMatch, Entity) {
    base_on(hero, mid_config().map, dotaoss_proto::RulePreset::SoloMid)
}

fn base_on(
    hero: HeroId,
    map: dotaoss_proto::MapId,
    preset: dotaoss_proto::RulePreset,
) -> (LocalMatch, Entity) {
    let mut config = mid_config();
    config.map = map;
    config.rules = dotaoss_core::rules_for(map, preset);
    config.cheats = true;
    config.picks[0].hero = hero;
    let (mut local, _) =
        LocalMatch::new_with(&crate::KITS, &config, &[OrderDelay::NONE]).expect("match");
    for (index, cheat) in [
        Cheat::Levels { count: 24 },
        Cheat::AllVision { on: true },
        Cheat::Item {
            item: ItemId::MANGO,
        },
        Cheat::Item {
            item: ItemId::TANGO,
        },
        Cheat::Item {
            item: ItemId::MAGIC_STICK,
        },
        Cheat::Item {
            item: ItemId::BOTTLE,
        },
        Cheat::Item {
            item: ItemId::TOWN_PORTAL_SCROLL,
        },
        Cheat::Refresh,
    ]
    .into_iter()
    .enumerate()
    {
        let stream = send_cheat(&mut local, cheat, index as u32 + 1);
        assert!(!is_rejected(&stream), "cheat {cheat:?}");
    }
    for slot in (0..6u8).filter_map(AbilitySlot::new) {
        send(
            &mut local,
            Order::Learn { slot },
            20 + u32::from(slot.index()),
        );
    }
    let hero = local.hero_of(0).expect("hero");
    (local, hero)
}

fn ctx<'a>(
    local: &LocalMatch,
    view: &'a WorldView,
    player: &'a dotaoss_proto::PlayerView,
    cheats: bool,
) -> Facts<'a> {
    Facts::new(
        view,
        player,
        local.world().map,
        local.world().rules,
        Catalogue::FULL,
        cheats,
    )
}

fn is_rejected(stream: &[ServerMsg]) -> bool {
    stream
        .iter()
        .any(|msg| matches!(msg, ServerMsg::OrderRejected { .. }))
}

fn snapshot(local: &mut LocalMatch) -> WorldView {
    local
        .restate()
        .remove(0)
        .into_iter()
        .find_map(|msg| match msg {
            ServerMsg::Tick(record) => Some(record.view),
            _ => None,
        })
        .expect("snapshot")
}

fn compare(local: LocalMatch, order: Order, queue: dotaoss_proto::QueueMode) -> Verdict {
    compare_for(local, None, order, queue)
}

fn compare_for(
    mut local: LocalMatch,
    unit: Option<EntityId>,
    order: Order,
    queue: dotaoss_proto::QueueMode,
) -> Verdict {
    let view = snapshot(&mut local);
    let player = view
        .players
        .iter()
        .find(|p| p.slot == SlotId::of::<0>())
        .expect("player");
    let verdict = ctx(&local, &view, player, true).admit(unit, order, queue);
    let given = OutgoingOrder::unit(
        1000,
        unit,
        order,
        dotaoss_proto::Tick::new(local.tick()),
        queue,
    );
    let stream = local.step(&[&[given], &[]]).expect("step").remove(0);
    let refusal = stream.iter().find_map(|msg| match msg {
        ServerMsg::OrderRejected { seq: 1000, reason } => Some(*reason),
        _ => None,
    });
    match verdict {
        Verdict::Legal => assert!(refusal.is_none(), "seed={SEED:x} {order:?}: {refusal:?}"),
        Verdict::Illegal(_) => assert!(
            refusal.is_some(),
            "seed={SEED:x} {order:?} was accepted: {verdict:?}"
        ),
        Verdict::Unknown(_) => (),
    }
    verdict
}

#[test]
fn order_legality_reports_rounded_mana_as_unknown() {
    assert_eq!(
        mana_affordability(1, 1),
        Verdict::Unknown(UnknownReason::RoundedMana)
    );
}

#[test]
fn order_legality_uses_the_issued_ledger_for_a_full_cast_point_queue() {
    use dotaoss_bot_sdk::pseudo_queue::PseudoQueue;
    use dotaoss_client_sdk::{ControlledUnit, IssuedOrder};
    let (mut local, _) = base(HeroId::SHADOW_FIEND);
    let mut ledger = PseudoQueue::default();
    for index in 0..=dotaoss_core::rules::MAX_QUEUED_ORDERS {
        let view = snapshot(&mut local);
        let player = &view.players[0];
        let body = view
            .units
            .iter()
            .find(|unit| Some(unit.id) == player.unit)
            .expect("hero");
        let order = Order::Cast {
            slot: if index == 0 {
                AbilitySlot::of::<5>()
            } else {
                AbilitySlot::of::<0>()
            },
            target: Target::None,
        };
        ledger.give(
            200 + index as u32,
            IssuedOrder::hero(order),
            view.tick.index(),
            body,
        );
        let stream = send(&mut local, order, 200 + index as u32);
        assert!(!is_rejected(&stream), "queue entry {index}");
        let now = snapshot(&mut local);
        let body = now
            .units
            .iter()
            .find(|unit| Some(unit.id) == now.players[0].unit)
            .expect("hero");
        ledger.observe(Some(body), None);
    }
    let view = snapshot(&mut local);
    let context = ctx(&local, &view, &view.players[0], true);
    let cast = Order::Cast {
        slot: AbilitySlot::of::<0>(),
        target: Target::None,
    };
    assert_eq!(
        context.admit(None, cast, dotaoss_proto::QueueMode::Now),
        Verdict::Unknown(UnknownReason::QueueState)
    );
    let owed = ledger.owed(ControlledUnit::Hero);
    assert!(owed.casts_waiting());
    assert!(owed.len() >= dotaoss_core::rules::MAX_QUEUED_ORDERS);
    let verdict = match context.admit(None, cast, dotaoss_proto::QueueMode::Now) {
        Verdict::Unknown(UnknownReason::QueueState)
            if dotaoss_core::order_is_cast(&cast)
                && owed.casts_waiting()
                && owed.len() >= dotaoss_core::rules::MAX_QUEUED_ORDERS =>
        {
            Verdict::Illegal(dotaoss_proto::RejectReason::QueueFull)
        }
        other => other,
    };
    assert_eq!(
        verdict,
        Verdict::Illegal(dotaoss_proto::RejectReason::QueueFull)
    );
    let stream = send(&mut local, cast, 1000);
    assert!(stream.iter().any(|msg| matches!(
        msg,
        ServerMsg::OrderRejected {
            seq: 1000,
            reason: dotaoss_proto::RejectReason::QueueFull
        }
    )));
}

#[test]
fn order_legality_handles_oversized_and_extreme_public_views_without_panicking() {
    use dotaoss_bot_sdk::Reservations;
    use dotaoss_core::admission::{ability_readiness, item_readiness};
    let (mut local, _) = base(HeroId::SHADOW_FIEND);
    let mut view = snapshot(&mut local);
    let hero = view.players[0].unit.expect("hero");
    let unit = view
        .units
        .iter_mut()
        .find(|unit| unit.id == hero)
        .expect("unit");
    unit.mana = i32::MIN;
    unit.abilities[0].set_mana_cost(Some(i32::MAX));
    assert!(ability_readiness(unit, &unit.abilities[0]).is_illegal());
    unit.items[0]
        .as_mut()
        .expect("item")
        .set_mana_cost(i32::MIN);
    assert!(
        !item_readiness(
            unit,
            ItemSlot::of::<0>(),
            unit.items[0].as_ref().expect("item")
        )
        .is_legal()
    );
    let reservations = Reservations::of(unit, &Default::default());
    assert!(!reservations.allows_cast(unit.mana, unit.abilities[0].id, i32::MAX, false));
    assert!(!reservations.names(usize::MAX));
    unit.pos.x = Fixed::MIN;
    let context = ctx(&local, &view, &view.players[0], true);
    assert_eq!(
        context.admit(
            None,
            Order::Move {
                target: dotaoss_proto::NavTarget::None
            },
            dotaoss_proto::QueueMode::Now
        ),
        Verdict::Unknown(UnknownReason::MalformedView)
    );
    let template = view.units[0].clone();
    view.units
        .resize(dotaoss_proto::limits::MAX_VIEW_UNITS + 1, template);
    assert_eq!(
        ctx(&local, &view, &view.players[0], true).admit_seat(dotaoss_proto::SeatOrder::Glyph),
        Verdict::Unknown(UnknownReason::MalformedView)
    );
}

#[test]
fn order_legality_keeps_fractional_and_exact_one_mana_admission_distinct_from_the_view() {
    let (mut fraction, hero) = base(HeroId::SHADOW_FIEND);
    fraction
        .world_mut()
        .inventory
        .get_mut(hero)
        .expect("bag")
        .slots[5] =
        crate::game::ItemStack::bought(ItemId::TOWN_PORTAL_SCROLL, SlotId::of::<0>(), 0);
    fraction.world_mut().seats[0].item_clocks.clear();
    fraction
        .world_mut()
        .stats
        .get_mut(hero)
        .expect("stats")
        .mana_cost_rate_bp = 200;
    fraction.world_mut().mana.get_mut(hero).expect("mana").mana = Fixed::from_ratio(1, 2);
    let mut exact = fraction.clone();
    exact.world_mut().mana.get_mut(hero).expect("mana").mana = Fixed::ONE;
    for local in [&mut fraction, &mut exact] {
        let view = snapshot(local);
        let unit = view
            .units
            .iter()
            .find(|unit| Some(unit.id) == view.players[0].unit)
            .expect("hero");
        assert_eq!(unit.mana, 1);
        assert_eq!(unit.items[5].as_ref().expect("scroll").mana_cost(), 1);
    }
    let view = snapshot(&mut exact);
    let fountain = view
        .units
        .iter()
        .find(|unit| {
            unit.kind == dotaoss_proto::UnitKind::Fountain && unit.team == view.players[0].team
        })
        .expect("fountain")
        .id;
    let order = Order::Use {
        slot: ItemSlot::of::<5>(),
        target: Target::Unit(fountain),
    };
    assert_eq!(
        compare(fraction.clone(), order, dotaoss_proto::QueueMode::Now),
        Verdict::Unknown(UnknownReason::RoundedMana)
    );
    assert_eq!(
        compare(exact.clone(), order, dotaoss_proto::QueueMode::Now),
        Verdict::Unknown(UnknownReason::RoundedMana)
    );
    let refused = send(&mut fraction, order, 6000);
    assert!(refused.iter().any(|msg| matches!(
        msg,
        ServerMsg::OrderRejected {
            reason: dotaoss_proto::RejectReason::NotEnoughMana,
            ..
        }
    )));
    let accepted = send(&mut exact, order, 6000);
    assert!(!is_rejected(&accepted));
}

#[test]
fn order_legality_does_not_infer_an_empty_mana_capacity_from_a_rounded_zero_maximum() {
    let (mut has_pool, hero) = base(HeroId::SHADOW_FIEND);
    has_pool
        .world_mut()
        .stats
        .get_mut(hero)
        .expect("stats")
        .max_mana = Fixed::from_ratio(1, 2);
    has_pool.world_mut().mana.get_mut(hero).expect("mana").mana = Fixed::ZERO;
    let mut empty = has_pool.clone();
    empty
        .world_mut()
        .stats
        .get_mut(hero)
        .expect("stats")
        .max_mana = Fixed::ZERO;
    for local in [&mut has_pool, &mut empty] {
        let view = snapshot(local);
        let unit = view
            .units
            .iter()
            .find(|unit| Some(unit.id) == view.players[0].unit)
            .expect("hero");
        assert_eq!((unit.mana, unit.max_mana), (0, 0));
    }
    let order = Order::Use {
        slot: ItemSlot::of::<0>(),
        target: Target::None,
    };
    let unknown = Verdict::Unknown(UnknownReason::RoundedMana);
    assert_eq!(
        compare(has_pool.clone(), order, dotaoss_proto::QueueMode::Now),
        unknown
    );
    assert_eq!(
        compare(empty.clone(), order, dotaoss_proto::QueueMode::Now),
        unknown
    );
    let accepted = send(&mut has_pool, order, 7000);
    assert!(!is_rejected(&accepted));
    let refused = send(&mut empty, order, 7000);
    assert!(refused.iter().any(|msg| matches!(
        msg,
        ServerMsg::OrderRejected {
            reason: dotaoss_proto::RejectReason::NotReady,
            ..
        }
    )));
}

#[test]
fn order_legality_does_not_equate_a_shown_target_with_cached_hostility_sight() {
    let (mut stale, caster) = base(HeroId::SHADOW_FIEND);
    let off = OutgoingOrder::cheat(
        8000,
        None,
        Cheat::AllVision { on: false },
        dotaoss_proto::Tick::new(stale.tick()),
    );
    let stop = OutgoingOrder::unit(
        8000,
        None,
        Order::Move {
            target: dotaoss_proto::NavTarget::None,
        },
        dotaoss_proto::Tick::new(stale.tick()),
        dotaoss_proto::QueueMode::Now,
    );
    stale
        .step(&[&[off], &[stop]])
        .expect("normal vision and both spawn protections ended");
    let enemy = stale.hero_of(1).expect("enemy");
    let at = stale
        .world()
        .transform
        .get(caster)
        .expect("caster position")
        .pos;
    stale
        .world_mut()
        .transform
        .get_mut(enemy)
        .expect("enemy position")
        .pos = at + Vec2::from_ints(100, 0);
    // Exercise a unit-target spell without a hidden self-control capability. The server
    // validates the held slot, not the hero's catalogue kit.
    let ability = &mut stale
        .world_mut()
        .abilities
        .get_mut(caster)
        .expect("book")
        .slots[0];
    ability.id = dotaoss_proto::AbilityId::DISMEMBER;
    ability.level = 1;
    let mut fresh = stale.clone();
    fresh.world_mut().settle();
    let mut stale_view = snapshot(&mut stale);
    let mut fresh_view = snapshot(&mut fresh);
    // No unit holds a target or swings here: what the aggro entries tell is the stance of a hero,
    // which reads the sight its own side holds of the enemy, the cache this test leaves stale.
    for view in [&mut stale_view, &mut fresh_view] {
        assert!(
            view.aggro
                .iter()
                .all(|entry| entry.target.is_none() && entry.swing.is_none()),
            "only a stance is told"
        );
        view.aggro.clear();
    }
    let target = stale_view
        .units
        .iter()
        .find(|unit| Some(unit.id) == stale_view.players[1].unit)
        .expect("shown enemy")
        .id;
    assert_eq!(
        stale_view, fresh_view,
        "the cached hostility visibility is absent from the snapshot"
    );
    let order = Order::Cast {
        slot: AbilitySlot::of::<0>(),
        target: Target::Unit(target),
    };
    let before = compare(stale.clone(), order, dotaoss_proto::QueueMode::Now);
    let after = compare(fresh.clone(), order, dotaoss_proto::QueueMode::Now);
    assert!(matches!(before, Verdict::Unknown(_)));
    assert_eq!(before, after);
    let refused = send(&mut stale, order, 8001);
    assert!(refused.iter().any(|msg| matches!(
        msg,
        ServerMsg::OrderRejected {
            reason: dotaoss_proto::RejectReason::WrongTargetKind,
            ..
        }
    )));
    let accepted = send(&mut fresh, order, 8001);
    assert!(!is_rejected(&accepted));
}

#[test]
fn a_use_waiting_behind_an_identical_items_cast_point_is_not_reserved_off_cooldown() {
    use dotaoss_bot_sdk::Reservations;
    use dotaoss_bot_sdk::pseudo_queue::PseudoQueue;
    use dotaoss_client_sdk::{ControlledUnit, IssuedOrder};
    let (mut local, hero) = base(HeroId::SHADOW_FIEND);
    let tick = local.tick();
    let bag = local.world_mut().inventory.get_mut(hero).expect("bag");
    for slot in [0, 1] {
        bag.slots[slot] =
            crate::game::ItemStack::bought(ItemId::BLOOD_GRENADE, SlotId::of::<0>(), tick);
    }
    let at = local.world().transform.get(hero).expect("hero").pos + Vec2::from_ints(300, 0);
    super::support::face_toward(local.world_mut(), hero, at);
    let throw = |slot| Order::Use {
        slot: ItemSlot::new(slot).expect("slot fits"),
        target: Target::Pos(at),
    };
    let hero_view = |view: &WorldView| {
        view.units
            .iter()
            .find(|unit| Some(unit.id) == view.players[0].unit)
            .expect("hero")
            .clone()
    };
    let mut ledger = PseudoQueue::default();
    let view = snapshot(&mut local);
    ledger.give(
        300,
        IssuedOrder::hero(throw(1)),
        view.tick.index(),
        &hero_view(&view),
    );
    let stream = send(&mut local, throw(1), 300);
    assert!(!is_rejected(&stream), "the first grenade is thrown");
    let view = snapshot(&mut local);
    let body = hero_view(&view);
    ledger.observe(Some(&body), None);
    assert!(
        body.action
            .is_some_and(|a| a.phase == dotaoss_proto::ActionPhase::CastPoint),
        "the throw stands in its cast point"
    );
    let other = body.items[0].as_ref().expect("the other grenade");
    assert_eq!(
        other.cooldown_left(),
        dotaoss_proto::Ticks::ZERO,
        "the other stack shows no cooldown yet"
    );
    let owing = Reservations::of(&body, ledger.owed(ControlledUnit::Hero));
    let reserved = owing.allows_use(body.mana, ItemSlot::of::<0>(), other);
    let mut stream = send(&mut local, throw(0), 301);
    let mut refusal = None;
    for _ in 0..64 {
        refusal = stream.iter().find_map(|msg| match msg {
            ServerMsg::OrderRejected { seq: 301, reason } => Some(*reason),
            _ => None,
        });
        if refusal.is_some() {
            break;
        }
        stream = local.step(&[&[], &[]]).expect("cast completes").remove(0);
    }
    assert_eq!(
        refusal,
        Some(dotaoss_proto::RejectReason::OnCooldown),
        "identical items share the cooldown the throw ahead starts"
    );
    assert!(
        !reserved,
        "a use waiting behind an identical item's cast cannot be reserved off cooldown"
    );
}

#[test]
fn projected_action_control_agrees_with_server_for_each_visible_control() {
    use dotaoss_core::control::observed_control;
    let (local, hero) = base(HeroId::PUDGE);
    let caster = local.hero_of(1).unwrap();
    let visible: [dotaoss_core::DeltaModifier; 7] = [
        ModifierKind::Stunned.into(),
        ModifierKind::Feared.into(),
        ModifierKind::Rooted.into(),
        ModifierKind::Disarmed.into(),
        ModifierKind::Control {
            control: Control::Silence,
            effect: EffectId::SILENCED,
        }
        .into(),
        ModifierKind::Taunted {
            effect: EffectId::HUSKAR_LIFE_BREAK_TAUNT,
        }
        .into(),
        ModifierKind::state(EffectId::POUNCE_LEASH, dotaoss_core::ModFlags::LEASHED),
    ];
    for modifier in std::iter::once(None).chain(visible.into_iter().map(Some)) {
        let mut local = local.clone();
        let clear = local.world().action_control(hero);
        if let Some(kind) = modifier {
            local.world_mut().put_modifier(
                hero,
                Modifier::from_delta(kind, Some(caster), None, Some(30)),
            );
        }
        let authoritative = local.world().action_control(hero);
        if modifier.is_some() {
            assert_ne!(authoritative, clear, "{modifier:?}");
        }
        let view = snapshot(&mut local);
        let projected = view.unit(view.players[0].unit.unwrap()).unwrap();
        assert_eq!(observed_control(projected), authoritative, "{modifier:?}");
    }
    // The dead row projects through PlayerView and admits all three learning orders
    // in a_dead_hero_can_learn_abilities_talents_and_attribute_bonuses.
    let mut local = local;
    local.world_mut().kill_by_hp_removal(hero, hero);
    assert!(local.world().action_control(hero).dead);
    let walk = Order::Move {
        target: dotaoss_proto::NavTarget::None,
    };
    assert_eq!(
        compare(local, walk, dotaoss_proto::QueueMode::Now),
        Verdict::Illegal(dotaoss_proto::RejectReason::HeroDead)
    );
}

fn learn_rejection(
    local: &mut LocalMatch,
    unit: Option<EntityId>,
    slot: AbilitySlot,
    seq: u32,
) -> Option<dotaoss_proto::RejectReason> {
    let given = OutgoingOrder::unit(
        seq,
        unit,
        Order::Learn { slot },
        dotaoss_proto::Tick::new(local.tick()),
        dotaoss_proto::QueueMode::Now,
    );
    local
        .step(&[&[given], &[]])
        .expect("step")
        .remove(0)
        .into_iter()
        .find_map(|msg| match msg {
            ServerMsg::OrderRejected { seq: s, reason } if s == seq => Some(reason),
            _ => None,
        })
}

#[test]
fn server_learn_rejects_empty_hidden_cancel_and_unraisable_slots() {
    let mut cfg = mid_config();
    cfg.cheats = true;
    cfg.picks[0].hero = HeroId::NAGA_SIREN;
    let (mut local, _) =
        LocalMatch::new_with(&crate::KITS, &cfg, &[OrderDelay::NONE]).expect("match");
    let hero = local.hero_of(0).expect("hero");

    assert_eq!(AbilitySlot::new(20), None);
    assert_eq!(
        learn_rejection(&mut local, None, AbilitySlot::of::<7>(), 1),
        Some(dotaoss_proto::RejectReason::EmptySlot)
    );
    assert_eq!(
        learn_rejection(&mut local, None, AbilitySlot::of::<5>(), 2),
        Some(dotaoss_proto::RejectReason::CannotLearn)
    );

    local.world_mut().abilities.get_mut(hero).unwrap().slots[1].id =
        dotaoss_proto::AbilityId::CAPTURE;
    assert_eq!(
        local.world().validate_resolved_unit_order(
            SlotId::of::<0>(),
            None,
            &crate::game::ResolvedOrder::Learn {
                slot: crate::game::BookSlot::new(1),
            },
        ),
        Err(dotaoss_proto::RejectReason::EmptySlot)
    );
    assert_eq!(
        learn_rejection(&mut local, None, AbilitySlot::of::<5>(), 3),
        Some(dotaoss_proto::RejectReason::EmptySlot)
    );

    local.world_mut().abilities.get_mut(hero).unwrap().slots[1].id =
        dotaoss_proto::AbilityId::SONG_OF_THE_SIREN_CANCEL;
    assert_eq!(
        local.world().validate_resolved_unit_order(
            SlotId::of::<0>(),
            None,
            &crate::game::ResolvedOrder::Learn {
                slot: crate::game::BookSlot::new(1),
            },
        ),
        Err(dotaoss_proto::RejectReason::CannotLearn)
    );
}
