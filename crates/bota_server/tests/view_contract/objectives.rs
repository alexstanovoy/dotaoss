//! A right-click at a Watcher, an Outpost or a Twin Gate is the hidden channel the server
//! casts for it: the client's legality proves the server's admission of it, reason for
//! reason, through lighting, putting out, capturing and warping. Every tick of each is
//! folded by the Radiant, Dire and spectator sessions, which reject any malformed view.

use bota_client_core::order_legality::Verdict;
use bota_core::{
    CAPTURE_TICKS, DOTA_TWIN_GATES, LAMP_CHANNEL_TICKS, WARP_CHANNEL_TICKS, map_of, rules,
};
use bota_proto::{
    AbilityId, Cheat, ControlKind, EffectId, EntityId, HeroId, Order, RejectReason, SlotId,
    StatusFlags, Target, Team, UnitKind, UnitView, Vec2,
};

use crate::harness::{ContractHarness, MAP0, config_for, pick};

const RADIANT: usize = 0;
const DIRE: usize = 1;

/// Radiant Sven against Dire Puck on the Dota map, both maxed, past the horn.
fn arena() -> ContractHarness {
    let mut h = vulnerable_arena();
    for seat in [RADIANT, DIRE] {
        h.cheat(seat, Cheat::Invulnerable { on: true });
    }
    h.step_idle(1);
    h
}

/// [`arena`] with spells landing on both heroes.
fn vulnerable_arena() -> ContractHarness {
    let picks = vec![
        pick(0, Team::Radiant, HeroId::SVEN),
        pick(1, Team::Dire, HeroId::PUCK),
    ];
    let mut h = ContractHarness::new(config_for(MAP0, picks, true));
    h.cheat(RADIANT, Cheat::StartGame);
    for seat in [RADIANT, DIRE] {
        h.cheat(seat, Cheat::Levels { count: 18 });
        h.cheat(seat, Cheat::MaxAbilities);
    }
    h.step_idle(2);
    h
}

fn own_hero(h: &ContractHarness, seat: usize) -> &UnitView {
    let view = h.seat_view(seat);
    let id = view.player(SlotId(seat as u8)).unwrap().unit.unwrap();
    view.unit(id).expect("own hero in view")
}

/// The handle a seat's view names the unit of a kind standing at a spot by.
fn objective(h: &ContractHarness, seat: usize, kind: UnitKind, at: Vec2) -> EntityId {
    h.seat_view(seat)
        .units
        .iter()
        .find(|unit| unit.kind == kind && unit.pos == at)
        .unwrap_or_else(|| panic!("seat {seat} sees no {kind:?} at {at:?}"))
        .id
}

fn unit_at(h: &ContractHarness, seat: usize, kind: UnitKind, at: Vec2) -> &UnitView {
    let id = objective(h, seat, kind, at);
    h.seat_view(seat).unit(id).expect("objective in view")
}

fn click(target: EntityId) -> [Order; 2] {
    [
        Order::Attack {
            target: Target::Unit(target),
        },
        Order::Move {
            target: Target::Unit(target),
        },
    ]
}

/// Both right-clicks of a seat at a target are admitted exactly as the client says.
fn assert_clicks(h: &ContractHarness, seat: usize, target: EntityId, expected: Verdict) {
    for order in click(target) {
        assert_eq!(h.assert_exact_parity(seat, order), expected, "{order:?}");
    }
}

fn place(h: &mut ContractHarness, seat: usize, at: Vec2) {
    h.cheat(seat, Cheat::Teleport { at });
    h.step_idle(1);
}

/// Attack-clicks a target and runs `ticks`, asserting parity of the click every tick.
fn work(h: &mut ContractHarness, seat: usize, target: EntityId, ticks: u32) {
    let order = click(target)[0];
    assert_eq!(h.assert_exact_parity(seat, order), Verdict::Legal);
    h.step_orders(&[(seat, None, order)]);
    for _ in 0..ticks {
        let _ = h.assert_order_parity(seat, None, order);
        h.step_idle(1);
    }
}

fn has_effect(unit: &UnitView, id: EffectId) -> bool {
    unit.effects.iter().any(|effect| effect.id == id)
}

fn controlled(h: &mut ContractHarness, seat: usize, control: ControlKind) {
    h.cheat(
        seat,
        Cheat::Control {
            target: Target::None,
            control,
            ticks: 90,
        },
    );
    h.step_idle(1);
}

#[test]
fn watcher_clicks_match_server_through_lighting_putting_out_and_lamp_off() {
    let mut h = arena();
    let at = map_of(MAP0).watchers[4];
    place(&mut h, RADIANT, at + Vec2::from_ints(120, 0));
    let watcher = objective(&h, RADIANT, UnitKind::Watcher, at);
    assert_eq!(unit_at(&h, RADIANT, UnitKind::Watcher, at).lit_for, None);
    assert_clicks(&h, RADIANT, watcher, Verdict::Legal);
    work(&mut h, RADIANT, watcher, LAMP_CHANNEL_TICKS + 20);
    assert_eq!(
        unit_at(&h, RADIANT, UnitKind::Watcher, at).lit_for,
        Some(Team::Radiant)
    );
    let lit = h.local.world().watcher_lighters().collect::<Vec<_>>();
    assert_eq!(lit.len(), 1, "one Watcher lit: {lit:?}");
    assert_eq!(lit[0].1, Some(SlotId(0)), "lit by the Radiant seat");
    // A Watcher already lit for the clicker's side is still admitted: the channel never begins.
    assert_clicks(&h, RADIANT, watcher, Verdict::Legal);
    work(&mut h, RADIANT, watcher, LAMP_CHANNEL_TICKS + 5);
    assert!(own_hero(&h, RADIANT).statuses.bits & StatusFlags::CHANNELLING == 0);
    place(&mut h, DIRE, at + Vec2::from_ints(-120, 0));
    let watcher_for_dire = objective(&h, DIRE, UnitKind::Watcher, at);
    assert_clicks(&h, DIRE, watcher_for_dire, Verdict::Legal);
    work(&mut h, DIRE, watcher_for_dire, LAMP_CHANNEL_TICKS + 20);
    let out = unit_at(&h, DIRE, UnitKind::Watcher, at);
    assert_eq!(out.lit_for, None, "put out");
    assert!(has_effect(out, EffectId::LAMP_OFF));
    assert_eq!(h.local.world().watcher_lighters().count(), 0, "cleared");
    for (seat, id) in [(RADIANT, watcher), (DIRE, watcher_for_dire)] {
        assert_clicks(&h, seat, id, Verdict::Legal);
    }
    work(&mut h, RADIANT, watcher, LAMP_CHANNEL_TICKS + 5);
    assert_eq!(unit_at(&h, RADIANT, UnitKind::Watcher, at).lit_for, None);
}

#[test]
fn watcher_clicks_refuse_a_stunned_hero_and_admit_a_silenced_or_rooted_one() {
    let mut h = arena();
    let at = map_of(MAP0).watchers[4];
    place(&mut h, RADIANT, at + Vec2::from_ints(120, 0));
    let watcher = objective(&h, RADIANT, UnitKind::Watcher, at);
    for control in [ControlKind::Silence, ControlKind::Root] {
        controlled(&mut h, RADIANT, control);
        assert_clicks(&h, RADIANT, watcher, Verdict::Legal);
    }
    h.cheat(
        RADIANT,
        Cheat::Stun {
            target: Target::None,
            ticks: 60,
        },
    );
    h.step_idle(1);
    assert_clicks(
        &h,
        RADIANT,
        watcher,
        Verdict::Illegal(RejectReason::Disabled),
    );
}

/// The Radiant Outpost and the handles each seat names it by, Dire standing beside it.
fn at_the_radiant_outpost(h: &mut ContractHarness) -> (Vec2, EntityId, EntityId) {
    let outpost = map_of(MAP0).outposts[0];
    assert_eq!(outpost.home, Team::Radiant);
    place(h, DIRE, outpost.at + Vec2::from_ints(150, 150));
    let for_dire = objective(h, DIRE, UnitKind::Outpost, outpost.at);
    let for_radiant = objective(h, RADIANT, UnitKind::Outpost, outpost.at);
    (outpost.at, for_dire, for_radiant)
}

fn radiant_mid_tier_two(h: &ContractHarness, seat: usize) -> EntityId {
    let (_, _, at) = *map_of(MAP0)
        .radiant_towers
        .iter()
        .find(|(lane, tier, _)| *lane == rules::LANE_MID && *tier == 2)
        .expect("a mid tier two");
    objective(h, seat, UnitKind::Tower, at)
}

#[test]
fn outpost_clicks_match_server_while_guarded_open_captured_and_held() {
    let mut h = arena();
    let (at, for_dire, for_radiant) = at_the_radiant_outpost(&mut h);
    assert!(has_effect(
        unit_at(&h, DIRE, UnitKind::Outpost, at),
        EffectId::CAPTURE_GUARD
    ));
    // Guarded: admitted, and the capture never begins.
    assert_clicks(&h, DIRE, for_dire, Verdict::Legal);
    work(&mut h, DIRE, for_dire, rules::TICKS_PER_SECOND * 2);
    assert_eq!(unit_at(&h, DIRE, UnitKind::Outpost, at).team, Team::Radiant);
    // The home side's own Outpost is a plain follow.
    assert_clicks(&h, RADIANT, for_radiant, Verdict::Legal);
    let tower = radiant_mid_tier_two(&h, DIRE);
    h.cheat(
        DIRE,
        Cheat::Destroy {
            target: Target::Unit(tower),
        },
    );
    h.step_idle(2);
    assert!(!has_effect(
        unit_at(&h, DIRE, UnitKind::Outpost, at),
        EffectId::CAPTURE_GUARD
    ));
    assert_clicks(&h, DIRE, for_dire, Verdict::Legal);
    work(
        &mut h,
        DIRE,
        for_dire,
        CAPTURE_TICKS + rules::TICKS_PER_SECOND,
    );
    assert_eq!(unit_at(&h, DIRE, UnitKind::Outpost, at).team, Team::Dire);
    // Held now: a plain follow for Dire, a capture again for the home side.
    assert_clicks(&h, DIRE, for_dire, Verdict::Legal);
    place(&mut h, RADIANT, at + Vec2::from_ints(-150, -150));
    assert_clicks(&h, RADIANT, for_radiant, Verdict::Legal);
    h.cheat(
        RADIANT,
        Cheat::Stun {
            target: Target::None,
            ticks: 60,
        },
    );
    h.step_idle(1);
    assert_clicks(
        &h,
        RADIANT,
        for_radiant,
        Verdict::Illegal(RejectReason::Disabled),
    );
    assert_clicks(&h, DIRE, for_dire, Verdict::Legal);
}

fn the_gate(h: &mut ContractHarness, seat: usize, from: usize) -> EntityId {
    place(h, seat, DOTA_TWIN_GATES[from].at + Vec2::from_ints(0, -170));
    objective(h, seat, UnitKind::TwinGate, DOTA_TWIN_GATES[from].at)
}

#[test]
fn twin_gate_clicks_match_server_on_mana_root_leash_silence_and_stun() {
    let mut h = arena();
    let gate = the_gate(&mut h, RADIANT, 1);
    assert_clicks(&h, RADIANT, gate, Verdict::Legal);
    h.cheat(
        RADIANT,
        Cheat::SetPools {
            health: 100,
            mana: 0,
        },
    );
    h.step_idle(1);
    assert!(own_hero(&h, RADIANT).mana < bota_core::WARP_MANA);
    assert_clicks(
        &h,
        RADIANT,
        gate,
        Verdict::Illegal(RejectReason::NotEnoughMana),
    );
    h.cheat(
        RADIANT,
        Cheat::RefreshHero {
            spells: true,
            health: true,
        },
    );
    h.step_idle(1);
    controlled(&mut h, RADIANT, ControlKind::Silence);
    assert_clicks(&h, RADIANT, gate, Verdict::Legal);
    controlled(&mut h, RADIANT, ControlKind::Root);
    assert_clicks(&h, RADIANT, gate, Verdict::Illegal(RejectReason::Disabled));
    h.cheat(
        RADIANT,
        Cheat::Stun {
            target: Target::None,
            ticks: 30,
        },
    );
    h.step_idle(1);
    assert_clicks(&h, RADIANT, gate, Verdict::Illegal(RejectReason::Disabled));
}

/// Puck in `puck` coils the hero of `seat` where it stands, and the latch's stun runs out
/// while the leash holds; parity of a click of `seat` at `gate` is kept every tick.
fn dream_coil(h: &mut ContractHarness, puck: usize, seat: usize, gate: EntityId) {
    let spot = own_hero(h, seat).pos;
    let coil = own_hero(h, puck)
        .abilities
        .iter()
        .position(|ability| ability.id == AbilityId::DREAM_COIL)
        .expect("Dream Coil");
    h.step_orders(&[(
        puck,
        None,
        Order::Cast {
            slot: bota_proto::AbilitySlot(coil as u8),
            target: Target::Pos(spot),
        },
    )]);
    for _ in 0..rules::TICKS_PER_SECOND * 3 {
        h.step_idle(1);
        for order in click(gate) {
            let _ = h.assert_order_parity(seat, None, order);
        }
        let hero = own_hero(h, seat);
        if has_effect(hero, EffectId::DREAM_COIL) && hero.statuses.bits & StatusFlags::STUNNED == 0
        {
            return;
        }
    }
    panic!("Dream Coil never leashed seat {seat}");
}

/// The hero of `seat` turns on a Black King Bar: Debuff Immunity, under which a Dream
/// Coil's leash lies dormant.
fn black_king_bar(h: &mut ContractHarness, seat: usize) {
    let bkb = bota_core::item_by_key("item_black_king_bar").expect("Black King Bar");
    h.cheat(seat, Cheat::Item { item: bkb });
    h.step_idle(1);
    let slot = own_hero(h, seat)
        .items
        .iter()
        .position(|held| held.is_some_and(|held| held.id == bkb))
        .expect("carried");
    h.step_orders(&[(
        seat,
        None,
        Order::Use {
            slot: bota_proto::ItemSlot(slot as u8),
            target: Target::None,
        },
    )]);
    h.step_idle(1);
    let hero = own_hero(h, seat);
    assert!(
        hero.statuses.bits & StatusFlags::MAGIC_IMMUNE != 0,
        "debuff immune"
    );
    assert!(
        has_effect(hero, EffectId::DREAM_COIL),
        "the coil stays, dormant"
    );
}

/// A coiled hero under a Black King Bar: the server admits the gate, the client cannot
/// tell a dormant coil from a Scepter's piercing one, and never refuses it.
fn assert_dormant_leash_never_refused(h: &ContractHarness, seat: usize, gate: EntityId) {
    for order in click(gate) {
        assert_eq!(h.server_admission(seat, None, order), Ok(()), "{order:?}");
        assert_eq!(
            h.assert_order_parity(seat, None, order),
            Verdict::Unknown(bota_client_core::order_legality::UnknownReason::RootState),
            "{order:?}"
        );
    }
}

#[test]
fn twin_gate_refuses_a_leashed_hero_by_dream_coil() {
    let mut h = vulnerable_arena();
    let gate = the_gate(&mut h, RADIANT, 1);
    let spot = own_hero(&h, RADIANT).pos;
    place(&mut h, DIRE, spot + Vec2::from_ints(300, 0));
    dream_coil(&mut h, DIRE, RADIANT, gate);
    assert_clicks(&h, RADIANT, gate, Verdict::Illegal(RejectReason::Disabled));
}

#[test]
fn a_dream_coil_dormant_under_black_king_bar_never_refuses_a_twin_gate() {
    let mut h = vulnerable_arena();
    let gate = the_gate(&mut h, RADIANT, 1);
    let spot = own_hero(&h, RADIANT).pos;
    place(&mut h, DIRE, spot + Vec2::from_ints(300, 0));
    dream_coil(&mut h, DIRE, RADIANT, gate);
    black_king_bar(&mut h, RADIANT);
    assert_dormant_leash_never_refused(&h, RADIANT, gate);
}

#[test]
fn a_hero_warps_through_a_twin_gate_with_every_tick_folded_by_every_session() {
    let mut h = arena();
    let gate = the_gate(&mut h, RADIANT, 1);
    let order = click(gate)[0];
    assert_eq!(h.assert_exact_parity(RADIANT, order), Verdict::Legal);
    h.step_orders(&[(RADIANT, None, order)]);
    let mut channelled = 0;
    for _ in 0..WARP_CHANNEL_TICKS + rules::TICKS_PER_SECOND {
        let _ = h.assert_order_parity(RADIANT, None, order);
        h.step_idle(1);
        let hero = own_hero(&h, RADIANT);
        if hero.channel.map(|channel| channel.ability) == Some(AbilityId::TWIN_GATE_WARP) {
            channelled += 1;
        }
    }
    assert!(
        channelled + 1 >= WARP_CHANNEL_TICKS,
        "channelled the warp {channelled} ticks"
    );
    let hero = own_hero(&h, RADIANT);
    assert!(
        hero.pos
            .within(DOTA_TWIN_GATES[0].exit, bota_proto::Fixed::from_int(200)),
        "landed at the north-western exit: {:?}",
        hero.pos
    );
}

const UNDERLORD: usize = 0;
const ALLY: usize = 1;
const FOE: usize = 2;

/// Radiant Underlord and Sven against Dire Puck, all maxed, the Underlord's Fiend's Gate
/// open from the middle of the map to the Radiant fountain.
fn fiends_gate_arena() -> ContractHarness {
    let picks = vec![
        pick(0, Team::Radiant, HeroId::ABYSSAL_UNDERLORD),
        pick(1, Team::Radiant, HeroId::SVEN),
        pick(2, Team::Dire, HeroId::PUCK),
    ];
    let mut h = ContractHarness::new(config_for(MAP0, picks, true));
    h.cheat(UNDERLORD, Cheat::StartGame);
    let middle = Vec2::from_ints(9200, 9200);
    for (seat, dx) in [(UNDERLORD, 0), (ALLY, 300), (FOE, 600)] {
        h.cheat(seat, Cheat::Levels { count: 18 });
        h.cheat(seat, Cheat::MaxAbilities);
        place(&mut h, seat, middle + Vec2::from_ints(dx, 0));
    }
    let gate = own_hero(&h, UNDERLORD)
        .abilities
        .iter()
        .position(|ability| ability.id == AbilityId::DARK_PORTAL)
        .expect("Fiend's Gate");
    h.step_orders(&[(
        UNDERLORD,
        None,
        Order::Cast {
            slot: bota_proto::AbilitySlot(gate as u8),
            target: Target::None,
        },
    )]);
    for _ in 0..rules::TICKS_PER_SECOND * 3 {
        if fiends_gates(&h, ALLY).len() == 2 {
            return h;
        }
        h.step_idle(1);
    }
    panic!("the Fiend's Gate never opened");
}

/// The Radiant Fiend's Gate endpoints a seat's view names.
fn fiends_gates(h: &ContractHarness, seat: usize) -> Vec<EntityId> {
    h.seat_view(seat)
        .units
        .iter()
        .filter(|unit| unit.kind == UnitKind::TwinGate && unit.team == Team::Radiant)
        .map(|unit| unit.id)
        .collect()
}

fn courier_of(h: &ContractHarness, seat: usize) -> EntityId {
    h.seat_view(seat)
        .units
        .iter()
        .find(|unit| unit.kind == UnitKind::Courier && unit.owner == Some(SlotId(seat as u8)))
        .expect("the seat's courier")
        .id
}

fn drained(h: &mut ContractHarness, seat: usize) {
    h.cheat(
        seat,
        Cheat::SetPools {
            health: 100,
            mana: 0,
        },
    );
    h.step_idle(1);
    assert!(own_hero(h, seat).mana < bota_core::WARP_MANA);
}

fn stunned(h: &mut ContractHarness, seat: usize) {
    h.cheat(
        seat,
        Cheat::Stun {
            target: Target::None,
            ticks: 30,
        },
    );
    h.step_idle(1);
}

#[test]
fn an_allied_hero_takes_a_fiends_gate_for_no_mana_unless_rooted_or_stunned() {
    let mut h = fiends_gate_arena();
    let gates = fiends_gates(&h, ALLY);
    for &gate in &gates {
        assert_clicks(&h, UNDERLORD, gate, Verdict::Legal);
        assert_clicks(&h, ALLY, gate, Verdict::Legal);
    }
    drained(&mut h, ALLY);
    assert_clicks(&h, ALLY, gates[0], Verdict::Legal);
    controlled(&mut h, ALLY, ControlKind::Silence);
    assert_clicks(&h, ALLY, gates[0], Verdict::Legal);
    controlled(&mut h, ALLY, ControlKind::Root);
    let disabled = Verdict::Illegal(RejectReason::Disabled);
    for &gate in &gates {
        assert_clicks(&h, ALLY, gate, disabled);
    }
    stunned(&mut h, ALLY);
    assert_clicks(&h, ALLY, gates[1], disabled);
}

#[test]
fn an_allied_hero_leashed_by_dream_coil_is_refused_a_fiends_gate() {
    let mut h = fiends_gate_arena();
    let gates = fiends_gates(&h, ALLY);
    dream_coil(&mut h, FOE, ALLY, gates[0]);
    assert_clicks(&h, ALLY, gates[0], Verdict::Illegal(RejectReason::Disabled));
}

#[test]
fn a_dream_coil_dormant_under_black_king_bar_never_refuses_a_fiends_gate() {
    let mut h = fiends_gate_arena();
    let gates = fiends_gates(&h, ALLY);
    dream_coil(&mut h, FOE, ALLY, gates[0]);
    black_king_bar(&mut h, ALLY);
    for &gate in &gates {
        assert_dormant_leash_never_refused(&h, ALLY, gate);
    }
}

#[test]
fn a_courier_or_an_enemy_hero_only_follows_a_fiends_gate() {
    let mut h = fiends_gate_arena();
    let gates = fiends_gates(&h, ALLY);
    let courier = courier_of(&h, ALLY);
    let assert_courier = |h: &ContractHarness| {
        for order in click(gates[0]) {
            assert_eq!(
                h.assert_exact_parity_for(ALLY, Some(courier), order),
                Verdict::Legal
            );
        }
    };
    assert_courier(&h);
    h.cheat(
        ALLY,
        Cheat::Control {
            target: Target::Unit(courier),
            control: ControlKind::Root,
            ticks: 90,
        },
    );
    h.step_idle(1);
    assert_courier(&h);
    let seen = fiends_gates(&h, FOE);
    assert_eq!(seen.len(), 2, "the Dire see the Radiant gate");
    drained(&mut h, FOE);
    for &gate in &seen {
        assert_clicks(&h, FOE, gate, Verdict::Legal);
    }
    controlled(&mut h, FOE, ControlKind::Root);
    assert_clicks(&h, FOE, seen[0], Verdict::Legal);
    stunned(&mut h, FOE);
    assert_clicks(&h, FOE, seen[1], Verdict::Legal);
}

#[test]
fn a_fiends_gate_closes_on_the_tick_one_endpoint_falls() {
    let mut h = fiends_gate_arena();
    let gates = fiends_gates(&h, UNDERLORD);
    h.cheat(
        UNDERLORD,
        Cheat::Destroy {
            target: Target::Unit(gates[0]),
        },
    );
    for seat in [UNDERLORD, ALLY, FOE] {
        assert!(
            fiends_gates(&h, seat).is_empty(),
            "seat {seat} still sees an endpoint"
        );
    }
}
