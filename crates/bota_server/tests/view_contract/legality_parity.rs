use bota_client_core::order_legality::{UnknownReason, Verdict};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, EffectId, HeroId, ItemId, ItemSlot, Order, RejectReason, SlotId,
    Target, Team, Vec2,
};

use crate::harness::{ContractHarness, MAP0, config_for, config_solo_mid, pick};

pub(crate) fn ability_slot(h: &ContractHarness, seat: usize, ability: AbilityId) -> AbilitySlot {
    let view = h.seat_view(seat);
    let uid = view.player(SlotId(seat as u8)).unwrap().unit.unwrap();
    let unit = view.unit(uid).unwrap();
    let idx = unit
        .abilities
        .iter()
        .position(|a| a.id == ability)
        .unwrap_or_else(|| panic!("seat {seat} missing {ability:?}"));
    AbilitySlot(idx as u8)
}

fn check_command_batch(
    h: &ContractHarness,
    seat: usize,
    unit: Option<bota_proto::EntityId>,
    pos: Vec2,
    foe: Option<bota_proto::EntityId>,
) {
    let mut orders = vec![
        Order::Move {
            target: Target::Pos(pos),
        },
        Order::MoveDirection { toward: pos },
        Order::Attack {
            target: Target::Pos(pos),
        },
        Order::Cast {
            slot: AbilitySlot(0),
            target: Target::None,
        },
        Order::Use {
            slot: ItemSlot(0),
            target: Target::None,
        },
        Order::Put {
            slot: ItemSlot(0),
            target: Target::Pos(pos),
        },
    ];
    if let Some(id) = foe {
        orders.push(Order::Attack {
            target: Target::Unit(id),
        });
        orders.push(Order::Cast {
            slot: AbilitySlot(0),
            target: Target::Unit(id),
        });
    }
    for order in orders {
        let _ = h.assert_order_parity(seat, unit, order);
    }
}

#[test]
fn order_legality_matches_server_admission_across_live_5v5_ticks() {
    let picks = vec![
        pick(0, Team::Radiant, HeroId::AXE),
        pick(1, Team::Radiant, HeroId::TROLL_WARLORD),
        pick(2, Team::Radiant, HeroId::LIFE_STEALER),
        pick(3, Team::Radiant, HeroId::ELDER_TITAN),
        pick(4, Team::Radiant, HeroId::PUDGE),
        pick(5, Team::Dire, HeroId::LEGION_COMMANDER),
        pick(6, Team::Dire, HeroId::HUSKAR),
        pick(7, Team::Dire, HeroId::ALCHEMIST),
        pick(8, Team::Dire, HeroId::LION),
        pick(9, Team::Dire, HeroId::SVEN),
    ];
    let mut h = ContractHarness::new(config_for(MAP0, picks, true));
    let mid = Vec2::from_ints(9200, 9200);
    for seat in 0..10 {
        h.cheat(seat, Cheat::Levels { count: 12 });
        h.cheat(seat, Cheat::Gold { amount: 10_000 });
        let side = if seat < 5 { -200 } else { 200 };
        h.cheat(
            seat,
            Cheat::Teleport {
                at: mid + Vec2::from_ints(side, (seat as i32 % 5) * 80),
            },
        );
        h.learn_slots(seat, &[0, 1, 2, 3]);
    }
    for _ in 0..10 {
        h.step_idle(3);
        for seat in 0..10 {
            let foe = h
                .local
                .hero_of(if seat < 5 { 5 } else { 0 })
                .and_then(|e| h.handle_of(seat, e));
            check_command_batch(&h, seat, None, mid, foe);
            let _ = h.assert_order_parity(
                seat,
                None,
                Order::Buy {
                    item: ItemId::TANGO,
                },
            );
        }
    }
}

pub(crate) fn setup_lock_arena(heroes: &[(u8, Team, HeroId)]) -> (ContractHarness, Vec2) {
    let picks = heroes.iter().map(|&(s, t, h)| pick(s, t, h)).collect();
    let mut h = ContractHarness::new(config_solo_mid(picks, true));
    let mid = Vec2::from_ints(7500, 7500);
    h.cheat(0, Cheat::AllVision { on: true });
    for &(seat, _, _) in heroes {
        h.cheat(seat as usize, Cheat::Levels { count: 18 });
        h.cheat(
            seat as usize,
            Cheat::Teleport {
                at: mid + Vec2::from_ints(i32::from(seat) * 110, 0),
            },
        );
        h.learn_slots(seat as usize, &[0, 1, 2, 3, 4, 5]);
    }
    (h, mid)
}

#[test]
fn battle_trance_returns_disabled_and_matches_server() {
    let (mut h, mid) = setup_lock_arena(&[
        (0, Team::Radiant, HeroId::TROLL_WARLORD),
        (1, Team::Dire, HeroId::AXE),
    ]);
    let trance = ability_slot(&h, 0, AbilityId::BATTLE_TRANCE);
    h.step_orders(&[(
        0,
        None,
        Order::Cast {
            slot: trance,
            target: Target::None,
        },
    )]);
    h.step_idle(3);
    assert_eq!(
        h.assert_order_parity(
            0,
            None,
            Order::Move {
                target: Target::Pos(mid)
            }
        ),
        Verdict::Illegal(RejectReason::Disabled)
    );
    assert_eq!(
        h.assert_order_parity(0, None, Order::MoveDirection { toward: mid }),
        Verdict::Illegal(RejectReason::Disabled)
    );
}

#[test]
fn infest_returns_disabled_except_consume_and_matches_server() {
    let (mut h, mid) = setup_lock_arena(&[
        (0, Team::Radiant, HeroId::TROLL_WARLORD),
        (1, Team::Radiant, HeroId::LIFE_STEALER),
        (2, Team::Dire, HeroId::AXE),
    ]);
    let troll_id = h.handle_of(1, h.local.hero_of(0).unwrap()).unwrap();
    let infest = ability_slot(&h, 1, AbilityId::INFEST);
    // Life Stealer enters Troll at once only facing him: a turn from the spawn's heading would
    // take ticks of its own.
    let stealer = h.local.hero_of(1).unwrap();
    let body = h.local.world_mut().transform.get_mut(stealer).unwrap();
    body.facing = bota_core::facing_towards(body.pos, mid);
    h.step_orders(&[(
        1,
        None,
        Order::Cast {
            slot: infest,
            target: Target::Unit(troll_id),
        },
    )]);
    h.step_idle(10);
    assert_eq!(
        h.assert_order_parity(
            1,
            None,
            Order::Move {
                target: Target::Pos(mid)
            }
        ),
        Verdict::Illegal(RejectReason::Disabled)
    );
    let rage = ability_slot(&h, 1, AbilityId::RAGE);
    assert_eq!(
        h.assert_order_parity(
            1,
            None,
            Order::Cast {
                slot: rage,
                target: Target::None
            }
        ),
        Verdict::Illegal(RejectReason::Disabled)
    );
    let consume = ability_slot(&h, 1, AbilityId::CONSUME);
    assert_eq!(
        h.assert_order_parity(
            1,
            None,
            Order::Cast {
                slot: consume,
                target: Target::None
            }
        ),
        Verdict::Legal
    );
}

fn cast_slot(h: &mut ContractHarness, seat: usize, ability: AbilityId, target: Target) {
    let slot = ability_slot(h, seat, ability);
    h.step_orders(&[(seat, None, Order::Cast { slot, target })]);
}

#[test]
fn swallow_and_astral_spirit_never_report_false_legal() {
    let (mut h, mid) = setup_lock_arena(&[
        (0, Team::Radiant, HeroId::PUDGE),
        (1, Team::Radiant, HeroId::ELDER_TITAN),
        (2, Team::Dire, HeroId::AXE),
    ]);
    h.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    cast_slot(
        &mut h,
        1,
        AbilityId::ANCESTRAL_SPIRIT,
        Target::Pos(mid + Vec2::from_ints(500, 0)),
    );
    h.step_idle(15);
    cast_slot(&mut h, 1, AbilityId::RETURN_SPIRIT, Target::None);
    h.step_idle(2);
    let spirit_id = h
        .seat_view(1)
        .units
        .iter()
        .find(|u| u.owner == Some(SlotId(1)) && u.kind == bota_proto::UnitKind::Summon)
        .expect("returning Astral Spirit must be present in seat 1 view")
        .id;
    let v = h.assert_order_parity(
        1,
        Some(spirit_id),
        Order::Move {
            target: Target::Pos(mid),
        },
    );
    assert!(!v.is_legal(), "returning Astral Spirit must not be Legal");
    // Pudge Shard Dismember ally-swallow was removed in 7.38/7.42a; apply Swallowed directly
    // to verify client/server legality parity when a hero carries PUDGE_SWALLOW_HIDE.
    let pudge = h.local.hero_of(0).unwrap();
    let et = h.local.hero_of(1).unwrap();
    h.local.world_mut().put_modifier(
        et,
        bota_server::game::Modifier::new(
            bota_core::ModifierKind::Swallowed { lock_ticks: 90 },
            Some(pudge),
            Some(bota_proto::Inflictor::Ability(AbilityId::DISMEMBER)),
            None,
        ),
    );
    h.local.world_mut().settle();
    h.step_idle(1);
    let et_view_id = h.seat_view(1).player(SlotId(1)).unwrap().unit.unwrap();
    let et_unit = h.seat_view(1).unit(et_view_id).expect("swallowed ET");
    assert!(
        et_unit
            .effects
            .iter()
            .any(|e| e.id == EffectId::PUDGE_SWALLOW_HIDE),
        "swallowed Elder Titan must carry PUDGE_SWALLOW_HIDE"
    );
    assert_eq!(
        h.assert_order_parity(
            1,
            None,
            Order::Move {
                target: Target::Pos(mid)
            }
        ),
        Verdict::Unknown(UnknownReason::HiddenState)
    );
    check_command_batch(&h, 1, None, mid, None);
}

#[test]
fn overwhelming_odds_in_duel_with_overlapping_taunt_matches_server() {
    let (mut h, _) = setup_lock_arena(&[
        (0, Team::Radiant, HeroId::LEGION_COMMANDER),
        (1, Team::Dire, HeroId::PUDGE),
        (2, Team::Dire, HeroId::AXE),
    ]);
    let pudge_id = h.handle_of(0, h.local.hero_of(1).unwrap()).unwrap();
    let duel = ability_slot(&h, 0, AbilityId::DUEL);
    h.step_orders(&[(
        0,
        None,
        Order::Cast {
            slot: duel,
            target: Target::Unit(pudge_id),
        },
    )]);
    h.step_idle(14);
    let call = ability_slot(&h, 2, AbilityId::BERSERKERS_CALL);
    h.step_orders(&[(
        2,
        None,
        Order::Cast {
            slot: call,
            target: Target::None,
        },
    )]);
    h.step_idle(14);
    let lc_id = h.seat_view(0).player(SlotId(0)).unwrap().unit.unwrap();
    let lc = h.seat_view(0).unit(lc_id).expect("duelling LC");
    assert!(
        lc.effects.iter().any(|e| e.id == EffectId::DUEL)
            && lc.effects.iter().any(|e| e.id == EffectId::BERSERKERS_CALL),
        "LC must hold both DUEL and BERSERKERS_CALL: {:?}",
        lc.effects
    );
    let oo = ability_slot(&h, 0, AbilityId::OVERWHELMING_ODDS);
    let verdict = h.assert_order_parity(
        0,
        None,
        Order::Cast {
            slot: oo,
            target: Target::None,
        },
    );
    assert!(
        !matches!(verdict, Verdict::Illegal(_)),
        "Overwhelming Odds in Duel + Berserker's Call must not be Illegal: {verdict:?}"
    );
    // Confirm the server actually executes the cast (Overwhelming Odds has a 0.3s cast point).
    h.step_orders(&[(
        0,
        None,
        Order::Cast {
            slot: oo,
            target: Target::None,
        },
    )]);
    h.step_idle(12);
    let lc_after = h.seat_view(0).unit(lc_id).expect("LC after OO");
    assert_eq!(
        lc_after.abilities[usize::from(oo.0)].cooldown_left,
        // 18 s cooldown (540 ticks) starts when the 0.3 s (9 tick) cast point ends, 3 ticks before.
        537,
        "server must cast Overwhelming Odds during Duel + Berserker's Call"
    );
}

#[test]
fn taunts_and_duel_match_server_admission() {
    let (mut h, mid) = setup_lock_arena(&[
        (0, Team::Radiant, HeroId::PUDGE),
        (1, Team::Dire, HeroId::AXE),
        (2, Team::Dire, HeroId::LEGION_COMMANDER),
    ]);
    let call = ability_slot(&h, 1, AbilityId::BERSERKERS_CALL);
    h.step_orders(&[(
        1,
        None,
        Order::Cast {
            slot: call,
            target: Target::None,
        },
    )]);
    h.step_idle(14);
    assert_eq!(
        h.assert_order_parity(
            0,
            None,
            Order::Move {
                target: Target::Pos(mid)
            }
        ),
        Verdict::Illegal(RejectReason::Disabled)
    );
    let pudge_id = h.handle_of(2, h.local.hero_of(0).unwrap()).unwrap();
    let duel = ability_slot(&h, 2, AbilityId::DUEL);
    h.step_orders(&[(
        2,
        None,
        Order::Cast {
            slot: duel,
            target: Target::Unit(pudge_id),
        },
    )]);
    h.step_idle(14);
    let oo = ability_slot(&h, 2, AbilityId::OVERWHELMING_ODDS);
    let _ = h.assert_order_parity(
        2,
        None,
        Order::Cast {
            slot: oo,
            target: Target::None,
        },
    );
}

/// The server refuses a Ball Lightning recast while a zip travels; the owner sees the zip's
/// buff, so its own verdict must be the same refusal, never a false Legal.
#[test]
fn ball_lightning_recast_mid_zip_is_disabled_and_matches_server() {
    let (mut h, mid) = setup_lock_arena(&[
        (0, Team::Radiant, HeroId::STORM_SPIRIT),
        (1, Team::Dire, HeroId::AXE),
    ]);
    h.cheat(0, Cheat::Refresh);
    let ball = ability_slot(&h, 0, AbilityId::BALL_LIGHTNING);
    let recast = Order::Cast {
        slot: ball,
        target: Target::Pos(mid + Vec2::from_ints(-1500, 0)),
    };
    assert_eq!(h.assert_order_parity(0, None, recast), Verdict::Legal);
    cast_slot(
        &mut h,
        0,
        AbilityId::BALL_LIGHTNING,
        Target::Pos(mid + Vec2::from_ints(2000, 0)),
    );
    h.step_idle(15);
    let storm_id = h.seat_view(0).player(SlotId(0)).unwrap().unit.unwrap();
    let storm = h.seat_view(0).unit(storm_id).expect("zipping Storm");
    assert!(
        storm
            .effects
            .iter()
            .any(|e| e.id == EffectId::BALL_LIGHTNING),
        "the zip is still travelling: {:?}",
        storm.effects
    );
    assert_eq!(
        h.assert_order_parity(0, None, recast),
        Verdict::Illegal(RejectReason::Disabled)
    );
}
