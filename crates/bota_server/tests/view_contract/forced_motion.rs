use bota_proto::{
    AbilityId, AbilitySlot, Cheat, EffectId, EntityId, Fixed, ForcedPhase, HeroId, ItemId,
    ItemSlot, Order, SlotId, TalentSlot, Target, Team, Vec2,
};

use crate::harness::{ContractHarness, MAP0, config_for, config_solo_mid, pick};

fn prep_duel(hero_a: HeroId, hero_b: HeroId) -> (ContractHarness, Vec2) {
    let cfg = config_solo_mid(
        vec![pick(0, Team::Radiant, hero_a), pick(1, Team::Dire, hero_b)],
        true,
    );
    let mut h = ContractHarness::new(cfg);
    let mid = Vec2::from_ints(7500, 7500);
    h.cheat(0, Cheat::AllVision { on: true });
    h.cheat(0, Cheat::Levels { count: 24 });
    h.cheat(1, Cheat::Levels { count: 24 });
    h.cheat(0, Cheat::Teleport { at: mid });
    h.cheat(
        1,
        Cheat::Teleport {
            at: mid + Vec2::from_ints(220, 0),
        },
    );
    h.learn_slots(0, &[0, 1, 2, 3, 4, 5]);
    h.learn_slots(1, &[0, 1, 2, 3, 4, 5]);
    (h, mid)
}

fn slot_of_ability(h: &ContractHarness, seat: usize, ability: AbilityId) -> AbilitySlot {
    let view = h.seat_view(seat);
    let uid = view.player(SlotId(seat as u8)).unwrap().unit.unwrap();
    let unit = view.unit(uid).unwrap();
    let idx = unit
        .abilities
        .iter()
        .position(|a| a.id == ability)
        .unwrap_or_else(|| panic!("seat {seat} missing ability {ability:?}"));
    AbilitySlot(idx as u8)
}

fn record_forced(h: &ContractHarness, seen: &mut Vec<(AbilityId, ForcedPhase)>) {
    for unit in &h.spectator.current().expect("spectator").units {
        if let Some(forced) = unit.forced {
            let entry = (forced.ability, forced.phase);
            if !seen.contains(&entry) {
                seen.push(entry);
            }
        }
    }
}

fn step_and_record(h: &mut ContractHarness, ticks: u32, seen: &mut Vec<(AbilityId, ForcedPhase)>) {
    for _ in 0..ticks {
        h.step_idle(1);
        record_forced(h, seen);
    }
}

fn run_single_cast(
    hero: HeroId,
    ability: AbilityId,
    target_kind: CastTarget,
    extra_item: Option<ItemId>,
    seen: &mut Vec<(AbilityId, ForcedPhase)>,
) {
    let (mut h, mid) = prep_duel(hero, HeroId::AXE);
    if let Some(item) = extra_item {
        h.cheat(0, Cheat::Item { item });
    }
    if ability == AbilityId::CONCUSSIVE_GRENADE
        || ability == AbilityId::CRYSTAL_CLONE
        || ability == AbilityId::BUNNY_HOP
    {
        h.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    }
    if ability == AbilityId::ENCHANT_TOTEM {
        h.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    }
    h.cheat(0, Cheat::Refresh);
    let slot = slot_of_ability(&h, 0, ability);
    let dire_ent = h.local.hero_of(1).expect("dire hero");
    let dire_id = h.handle_of(0, dire_ent).expect("dire handle");
    let target = match target_kind {
        CastTarget::None => Target::None,
        CastTarget::Enemy => Target::Unit(dire_id),
        CastTarget::Pos(dx, dy) => Target::Pos(mid + Vec2::from_ints(dx, dy)),
        CastTarget::VectorEnemy => Target::VectorUnit {
            unit: dire_id,
            end: mid + Vec2::from_ints(600, 0),
        },
    };
    h.step_orders(&[(0, None, Order::Cast { slot, target })]);
    step_and_record(&mut h, 45, seen);
}

#[derive(Clone, Copy)]
enum CastTarget {
    None,
    Enemy,
    Pos(i32, i32),
    VectorEnemy,
}

#[test]
fn multi_hero_5v5_world_views_pass_all_session_validators() {
    let picks = vec![
        pick(0, Team::Radiant, HeroId::MARCI),
        pick(1, Team::Radiant, HeroId::EARTHSHAKER),
        pick(2, Team::Radiant, HeroId::TINY),
        pick(3, Team::Radiant, HeroId::SLARK),
        pick(4, Team::Radiant, HeroId::BATRIDER),
        pick(5, Team::Dire, HeroId::PUDGE),
        pick(6, Team::Dire, HeroId::MAGNATAUR),
        pick(7, Team::Dire, HeroId::MONKEY_KING),
        pick(8, Team::Dire, HeroId::SNIPER),
        pick(9, Team::Dire, HeroId::CRYSTAL_MAIDEN),
    ];
    let mut h = ContractHarness::new(config_for(MAP0, picks, true));
    let mid = Vec2::from_ints(9200, 9200);
    let first_tick = h.local.tick();
    for seat in 0..10 {
        h.cheat(seat, Cheat::Levels { count: 15 });
        let offset = if seat < 5 { -250 } else { 250 };
        h.cheat(
            seat,
            Cheat::Teleport {
                at: mid + Vec2::from_ints(offset, (seat as i32 % 5) * 90),
            },
        );
        h.learn_slots(seat, &[0, 1, 2, 3]);
    }
    let orders: Vec<_> = (0..10)
        .map(|s| {
            (
                s,
                None,
                Order::Attack {
                    target: Target::Pos(mid),
                },
            )
        })
        .collect();
    h.step_orders(&orders);
    h.step_idle(60);
    // Per seat: levels, teleport and four learns take one tick each; then the order and 60 idle.
    assert_eq!(
        h.spectator.current().expect("spectator").tick,
        first_tick + 10 * 6 + 1 + 60
    );
}

const FORCED_CASES: &[(HeroId, AbilityId, CastTarget)] = &[
    (HeroId::SLARK, AbilityId::POUNCE, CastTarget::None),
    (
        HeroId::CRYSTAL_MAIDEN,
        AbilityId::CRYSTAL_CLONE,
        CastTarget::Pos(200, 0),
    ),
    (HeroId::MARCI, AbilityId::MARCI_DISPOSE, CastTarget::Enemy),
    (
        HeroId::MARCI,
        AbilityId::MARCI_REBOUND,
        CastTarget::VectorEnemy,
    ),
    (
        HeroId::EARTHSHAKER,
        AbilityId::ENCHANT_TOTEM,
        CastTarget::Pos(350, 0),
    ),
    (
        HeroId::SNIPER,
        AbilityId::CONCUSSIVE_GRENADE,
        CastTarget::Pos(200, 0),
    ),
    (
        HeroId::BATRIDER,
        AbilityId::FLAMEBREAK,
        CastTarget::Pos(220, 0),
    ),
    (
        HeroId::BEASTMASTER,
        AbilityId::PRIMAL_ROAR,
        CastTarget::Enemy,
    ),
    (HeroId::ENCHANTRESS, AbilityId::BUNNY_HOP, CastTarget::None),
    (
        HeroId::RINGMASTER,
        AbilityId::WHEEL_OF_WONDER,
        CastTarget::Pos(300, 0),
    ),
    (HeroId::LARGO, AbilityId::CATCHY_LICK, CastTarget::Enemy),
    (HeroId::TINY, AbilityId::TINY_TOSS, CastTarget::Enemy),
    (HeroId::PUDGE, AbilityId::MEAT_HOOK, CastTarget::Pos(220, 0)),
    (HeroId::LION, AbilityId::EARTH_SPIKE, CastTarget::Enemy),
    (
        HeroId::NYX_ASSASSIN,
        AbilityId::NYX_IMPALE,
        CastTarget::Pos(220, 0),
    ),
    (
        HeroId::MAGNATAUR,
        AbilityId::SKEWER,
        CastTarget::Pos(400, 0),
    ),
    (
        HeroId::SNAPFIRE,
        AbilityId::FIRESNAP_COOKIE,
        CastTarget::Enemy,
    ),
];

fn run_cyclone_case(seen: &mut Vec<(AbilityId, ForcedPhase)>) {
    let (mut h, _) = prep_duel(HeroId::LION, HeroId::AXE);
    h.cheat(
        0,
        Cheat::Item {
            item: ItemId::CYCLONE,
        },
    );
    let dire_id = h.handle_of(0, h.local.hero_of(1).unwrap()).unwrap();
    h.step_orders(&[(
        0,
        None,
        Order::Use {
            slot: ItemSlot(0),
            target: Target::Unit(dire_id),
        },
    )]);
    step_and_record(&mut h, 25, seen);
}

#[test]
fn targeted_forced_movement_producers_validate_in_client_sessions() {
    let mut seen = Vec::new();
    for &(hero, ability, target) in FORCED_CASES {
        run_single_cast(hero, ability, target, None, &mut seen);
    }
    run_cyclone_case(&mut seen);
    for required in [
        (AbilityId(0), ForcedPhase::Airborne),
        (AbilityId::POUNCE, ForcedPhase::Airborne),
        (AbilityId::CRYSTAL_CLONE, ForcedPhase::Airborne),
        (AbilityId::MARCI_DISPOSE, ForcedPhase::Airborne),
        (AbilityId::ENCHANT_TOTEM, ForcedPhase::Airborne),
        (AbilityId::FLAMEBREAK, ForcedPhase::Airborne),
        (AbilityId::BUNNY_HOP, ForcedPhase::Airborne),
        (AbilityId::CATCHY_LICK, ForcedPhase::Airborne),
    ] {
        assert!(
            seen.contains(&required),
            "expected ForcedView {required:?} to be emitted and validated; saw {seen:?}"
        );
    }
}

#[test]
fn monkey_king_and_tinker_forced_arcs_validate_in_client_sessions() {
    let mut seen = Vec::new();
    let (mut h, mid) = prep_duel(HeroId::MONKEY_KING, HeroId::AXE);
    h.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    let bs_slot = slot_of_ability(&h, 0, AbilityId::BOUNDLESS_STRIKE);
    h.step_orders(&[(0, None, Order::ToggleAuto { slot: bs_slot })]);
    h.step_orders(&[(
        0,
        None,
        Order::Cast {
            slot: bs_slot,
            target: Target::Pos(mid + Vec2::from_ints(400, 0)),
        },
    )]);
    step_and_record(&mut h, 35, &mut seen);
    assert!(
        seen.contains(&(AbilityId::BOUNDLESS_STRIKE, ForcedPhase::Airborne)),
        "expected Monkey King Boundless Strike leap ForcedView; saw {seen:?}"
    );
    assert!(
        bota_core::forced_movement_bounds(AbilityId::DEPLOY_TURRETS, ForcedPhase::Airborne, false)
            .is_some()
    );
    assert!(
        bota_core::forced_movement_bounds(AbilityId::TREE_DANCE, ForcedPhase::Airborne, false)
            .is_some()
    );
    assert!(
        bota_core::forced_movement_bounds(AbilityId::PRIMAL_SPRING, ForcedPhase::Airborne, false)
            .is_some()
    );
    assert_eq!(
        Fixed::from_int(bota_core::MARCI_FORCED_HEIGHT),
        Fixed::from_int(250)
    );
}

fn assert_seen(seen: &[(AbilityId, ForcedPhase)], ability: AbilityId) {
    assert!(
        seen.contains(&(ability, ForcedPhase::Airborne)),
        "expected an Airborne ForcedView of {ability:?} to be emitted and validated; saw {seen:?}"
    );
}

/// Casts `ability` from the seat's hero, then records 45 ticks of forced motion.
fn cast_and_record(
    h: &mut ContractHarness,
    ability: AbilityId,
    target: Target,
) -> Vec<(AbilityId, ForcedPhase)> {
    let slot = slot_of_ability(h, 0, ability);
    h.step_orders(&[(0, None, Order::Cast { slot, target })]);
    let mut seen = Vec::new();
    step_and_record(h, 45, &mut seen);
    seen
}

#[test]
fn huskar_inner_fire_knockback_validates_in_client_sessions() {
    let (mut h, _) = prep_duel(HeroId::HUSKAR, HeroId::AXE);
    h.cheat(0, Cheat::Refresh);
    let seen = cast_and_record(&mut h, AbilityId::INNER_FIRE, Target::None);
    assert_seen(&seen, AbilityId::INNER_FIRE);
}

#[test]
fn tusk_walrus_kick_flight_validates_in_client_sessions() {
    let (mut h, _) = prep_duel(HeroId::TUSK, HeroId::AXE);
    h.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    h.cheat(0, Cheat::Refresh);
    let axe = h
        .handle_of(0, h.local.hero_of(1).expect("Axe"))
        .expect("Axe handle");
    let seen = cast_and_record(&mut h, AbilityId::WALRUS_KICK, Target::Unit(axe));
    assert_seen(&seen, AbilityId::WALRUS_KICK);
}

#[test]
fn mars_arena_spear_knockback_validates_in_client_sessions() {
    let (mut h, mid) = prep_duel(HeroId::MARS, HeroId::AXE);
    // In the band between Arena's wall and its spears' reach.
    h.cheat(
        1,
        Cheat::Teleport {
            at: mid + Vec2::from_ints(490, 120),
        },
    );
    h.cheat(0, Cheat::Refresh);
    let seen = cast_and_record(&mut h, AbilityId::ARENA_OF_BLOOD, Target::Pos(mid));
    assert_seen(&seen, AbilityId::ARENA_OF_BLOOD);
}

#[test]
fn snapfire_scatterblast_point_blank_knockback_validates_in_client_sessions() {
    let (mut h, mid) = prep_duel(HeroId::SNAPFIRE, HeroId::AXE);
    h.cheat(0, Cheat::Levels { count: 5 });
    h.cheat(0, Cheat::MaxAbilities);
    // The level-20 talent that knocks point-blank targets out to the point-blank boundary.
    h.step_orders(&[(
        0,
        None,
        Order::LearnTalent {
            talent: TalentSlot(4),
        },
    )]);
    h.cheat(0, Cheat::Refresh);
    let seen = cast_and_record(
        &mut h,
        AbilityId::SCATTERBLAST,
        Target::Pos(mid + Vec2::from_ints(650, 0)),
    );
    assert_seen(&seen, AbilityId::SCATTERBLAST);
}

/// Splits the seat-0 Brewmaster beside Axe and returns its brewling carrying `ability`.
fn split_brewling_with(h: &mut ContractHarness, ability: AbilityId) -> EntityId {
    let slot = slot_of_ability(h, 0, AbilityId::PRIMAL_SPLIT);
    h.step_orders(&[(
        0,
        None,
        Order::Cast {
            slot,
            target: Target::None,
        },
    )]);
    h.step_idle(45);
    h.seat_view(0)
        .units
        .iter()
        .find(|unit| {
            unit.owner == Some(SlotId(0)) && unit.abilities.iter().any(|row| row.id == ability)
        })
        .unwrap_or_else(|| panic!("seat 0 drives no brewling with {ability:?}"))
        .id
}

fn brewling_cast_and_record(
    h: &mut ContractHarness,
    brewling: EntityId,
    ability: AbilityId,
    target: Target,
) -> Vec<(AbilityId, ForcedPhase)> {
    let view = h.seat_view(0);
    let unit = view.unit(brewling).expect("own brewling");
    let slot = unit
        .abilities
        .iter()
        .position(|row| row.id == ability)
        .expect("brewling ability");
    h.step_orders(&[(
        0,
        Some(brewling),
        Order::Cast {
            slot: AbilitySlot(slot as u8),
            target,
        },
    )]);
    let mut seen = Vec::new();
    step_and_record(h, 45, &mut seen);
    seen
}

#[test]
fn brewmaster_cinder_dash_pull_validates_in_client_sessions() {
    let (mut h, _) = prep_duel(HeroId::BREWMASTER, HeroId::AXE);
    let fire = split_brewling_with(&mut h, AbilityId::CINDER_DASH);
    let axe = h
        .handle_of(0, h.local.hero_of(1).expect("Axe"))
        .expect("Axe handle");
    let seen = brewling_cast_and_record(&mut h, fire, AbilityId::CINDER_DASH, Target::Unit(axe));
    assert_seen(&seen, AbilityId::CINDER_DASH);
}

/// The lift effects worn by every unit the spectator sees lifted by a Cyclone-like modifier.
fn record_lifts(h: &ContractHarness, lifts: &mut Vec<EffectId>) {
    let view = h.spectator.current().expect("spectator");
    for unit in &view.units {
        let Some(forced) = unit.forced else { continue };
        if forced.ability != AbilityId(0) || forced.phase != ForcedPhase::Airborne {
            continue;
        }
        for effect in &unit.effects {
            if !lifts.contains(&effect.id) {
                lifts.push(effect.id);
            }
        }
    }
}

fn step_and_record_lifts(h: &mut ContractHarness, ticks: u32) -> Vec<EffectId> {
    let mut lifts = Vec::new();
    for _ in 0..ticks {
        h.step_idle(1);
        record_lifts(h, &mut lifts);
    }
    lifts
}

#[test]
fn brewmaster_storm_cyclone_lift_validates_in_client_sessions() {
    let (mut h, _) = prep_duel(HeroId::BREWMASTER, HeroId::AXE);
    let storm = split_brewling_with(&mut h, AbilityId::STORM_CYCLONE);
    let axe = h
        .handle_of(0, h.local.hero_of(1).expect("Axe"))
        .expect("Axe handle");
    let view = h.seat_view(0);
    let slot = view
        .unit(storm)
        .expect("own brewling")
        .abilities
        .iter()
        .position(|row| row.id == AbilityId::STORM_CYCLONE)
        .expect("Storm Cyclone");
    h.step_orders(&[(
        0,
        Some(storm),
        Order::Cast {
            slot: AbilitySlot(slot as u8),
            target: Target::Unit(axe),
        },
    )]);
    let lifts = step_and_record_lifts(&mut h, 45);
    assert!(
        lifts.contains(&EffectId::STORM_CYCLONE),
        "expected Axe lifted by Storm Cyclone; lift effects seen {lifts:?}"
    );
}

#[test]
fn invoker_tornado_lift_validates_in_client_sessions() {
    const QUAS: AbilitySlot = AbilitySlot(0);
    const WEX: AbilitySlot = AbilitySlot(1);
    const FRONT: AbilitySlot = AbilitySlot(3);
    const INVOKE: AbilitySlot = AbilitySlot(5);
    let (mut h, mid) = prep_duel(HeroId::INVOKER, HeroId::AXE);
    h.cheat(0, Cheat::MaxAbilities);
    h.cheat(0, Cheat::Refresh);
    for slot in [WEX, WEX, QUAS, INVOKE] {
        h.step_orders(&[(
            0,
            None,
            Order::Cast {
                slot,
                target: Target::None,
            },
        )]);
    }
    let view = h.seat_view(0);
    let hero = view.player(SlotId(0)).unwrap().unit.unwrap();
    assert_eq!(
        view.unit(hero).unwrap().abilities[usize::from(FRONT.0)].id,
        AbilityId::TORNADO,
        "setup: Wex Wex Quas invokes Tornado to the front slot"
    );
    h.step_orders(&[(
        0,
        None,
        Order::Cast {
            slot: FRONT,
            target: Target::Pos(mid + Vec2::from_ints(220, 0)),
        },
    )]);
    let lifts = step_and_record_lifts(&mut h, 45);
    assert!(
        lifts.contains(&EffectId::INVOKER_TORNADO),
        "expected Axe lifted by Tornado; lift effects seen {lifts:?}"
    );
}
