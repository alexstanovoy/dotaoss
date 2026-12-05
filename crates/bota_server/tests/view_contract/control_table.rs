//! Every order against every control state, given at once or queued: the client's legality
//! never certifies an order the server refuses nor refutes one it admits, and an order the
//! controls the client can see decide alone is answered exactly as the server answers it.

use bota_client_core::order_legality::Verdict;
use bota_core::{Control, ModFlags, ModifierKind, StatDelta};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, EffectId, EntityId, HeroId, ItemId, ItemSlot, Order, SlotId,
    TalentSlot, Target, Team, UnitView, UpgradeKind, Vec2,
};
use bota_server::game::Modifier;

use crate::harness::ContractHarness;
use crate::legality_parity::{ability_slot, setup_lock_arena};

const SEAT: usize = 0;
const CONTROL_TICKS: u32 = 600;

/// The control the seat's hero stands under: a modifier the view shows, or its death.
#[derive(Clone, Copy)]
enum Under {
    Clear,
    Dead,
    Modifier(ModifierKind),
}

fn control_states() -> [(&'static str, Under); 11] {
    let flagged = |effect, flags| ModifierKind::StatMod {
        effect,
        stackable: false,
        delta: StatDelta::ZERO,
        flags,
    };
    [
        ("clear", Under::Clear),
        ("dead", Under::Dead),
        ("stunned", Under::Modifier(ModifierKind::Stunned)),
        ("feared", Under::Modifier(ModifierKind::Feared)),
        (
            "taunted",
            Under::Modifier(ModifierKind::Taunted {
                effect: EffectId::BERSERKERS_CALL,
            }),
        ),
        (
            "silenced",
            Under::Modifier(ModifierKind::Control {
                control: Control::Silence,
                effect: EffectId::SILENCED,
            }),
        ),
        (
            "muted",
            Under::Modifier(flagged(EffectId::DOOM, ModFlags::MUTED)),
        ),
        (
            "hexed",
            Under::Modifier(ModifierKind::Hexed {
                movespeed: 140,
                effect: EffectId::LION_VOODOO,
                breaks: true,
            }),
        ),
        ("rooted", Under::Modifier(ModifierKind::Rooted)),
        ("disarmed", Under::Modifier(ModifierKind::Disarmed)),
        (
            "leashed",
            Under::Modifier(flagged(EffectId::POUNCE_LEASH, ModFlags::LEASHED)),
        ),
    ]
}

fn own_body(h: &ContractHarness, seat: usize) -> &UnitView {
    let view = h.seat_view(seat);
    let hero = view.player(SlotId(seat as u8)).unwrap().unit.unwrap();
    view.unit(hero).expect("the hero in its own view")
}

fn item_slot(h: &ContractHarness, item: ItemId) -> ItemSlot {
    let at = own_body(h, SEAT)
        .items
        .iter()
        .position(|held| held.is_some_and(|held| held.id == item))
        .unwrap_or_else(|| panic!("seat {SEAT} holds no {item:?}"));
    ItemSlot(at as u8)
}

/// The seat's hero lays an Iron Branch it holds where it stands.
fn drop_branch(h: &mut ContractHarness, seat: usize) {
    let body = own_body(h, seat);
    let at = body.pos;
    let branch = body
        .items
        .iter()
        .position(|held| held.is_some_and(|held| held.id == ItemId::IRON_BRANCH))
        .expect("a Branch to drop");
    h.step_orders(&[(
        seat,
        None,
        Order::Put {
            slot: ItemSlot(branch as u8),
            target: Target::Pos(at),
        },
    )]);
}

/// The fixture: Pudge and Antimage against Axe, every hero at the middle with its spells
/// learned and everything in view, Pudge holding a Mango, a Tango and a Branch it drops, and
/// Antimage a Branch it drops, so that a ground item of the seat and one of a teammate lie
/// in sight.
fn arena() -> (ContractHarness, Vec2) {
    let (mut h, mid) = setup_lock_arena(&[
        (0, Team::Radiant, HeroId::PUDGE),
        (1, Team::Radiant, HeroId::ANTIMAGE),
        (2, Team::Dire, HeroId::AXE),
    ]);
    for item in [ItemId::MANGO, ItemId::TANGO, ItemId::IRON_BRANCH] {
        h.cheat(0, Cheat::Item { item });
    }
    h.cheat(
        1,
        Cheat::Item {
            item: ItemId::IRON_BRANCH,
        },
    );
    for seat in [0, 1] {
        drop_branch(&mut h, seat);
    }
    h.step_orders(&[(
        SEAT,
        None,
        Order::Buy {
            item: ItemId::CIRCLET,
        },
    )]);
    h.step_idle(15);
    assert_eq!(
        h.seat_view(SEAT)
            .player(SlotId(SEAT as u8))
            .unwrap()
            .stash
            .as_ref()
            .expect("own stash")[0]
            .map(|item| item.id),
        Some(ItemId::CIRCLET),
    );
    (h, mid)
}

/// An order of the table and whether the controls visible in the view alone decide it.
struct Row {
    name: &'static str,
    order: Order,
    exact: bool,
}

fn rows(h: &ContractHarness, mid: Vec2) -> Vec<Row> {
    let handle = |seat: usize| -> EntityId {
        h.handle_of(SEAT, h.local.hero_of(seat).unwrap())
            .expect("a hero in sight")
    };
    let (mate, foe) = (handle(1), handle(2));
    let view = h.seat_view(SEAT);
    let loot_near = |hero: EntityId| {
        let at = view.unit(hero).expect("a hero in sight").pos;
        view.loot
            .iter()
            .min_by_key(|loot| loot.pos.distance_squared(at))
            .expect("a dropped item in sight")
            .id
    };
    let (own_loot, mate_loot) = (loot_near(handle(0)), loot_near(mate));
    let hook = ability_slot(h, SEAT, AbilityId::MEAT_HOOK);
    let rot = ability_slot(h, SEAT, AbilityId::ROT);
    let dismember = ability_slot(h, SEAT, AbilityId::DISMEMBER);
    let mango = item_slot(h, ItemId::MANGO);
    let tango = item_slot(h, ItemId::TANGO);
    let row = |name, order, exact| Row { name, order, exact };
    vec![
        row(
            "move_ground",
            Order::Move {
                target: Target::Pos(mid),
            },
            true,
        ),
        row(
            "move_foe",
            Order::Move {
                target: Target::Unit(foe),
            },
            true,
        ),
        row("move_direction", Order::MoveDirection { toward: mid }, true),
        row("patrol", Order::Patrol { to: mid }, true),
        row(
            "attack_ground",
            Order::Attack {
                target: Target::Pos(mid),
            },
            true,
        ),
        row(
            "attack_foe",
            Order::Attack {
                target: Target::Unit(foe),
            },
            true,
        ),
        row(
            "attack_loot_of_a_teammate",
            Order::Attack {
                target: Target::Unit(mate_loot),
            },
            false,
        ),
        row(
            "attack_loot_of_the_seat",
            Order::Attack {
                target: Target::Unit(own_loot),
            },
            false,
        ),
        row(
            "cast_at_ground",
            Order::Cast {
                slot: hook,
                target: Target::Pos(mid),
            },
            false,
        ),
        row(
            "cast_without_target",
            Order::Cast {
                slot: rot,
                target: Target::None,
            },
            false,
        ),
        row(
            "cast_at_foe",
            Order::Cast {
                slot: dismember,
                target: Target::Unit(foe),
            },
            false,
        ),
        row(
            "use_item",
            Order::Use {
                slot: mango,
                target: Target::None,
            },
            false,
        ),
        row(
            "put_at_the_feet",
            Order::Put {
                slot: tango,
                target: Target::None,
            },
            true,
        ),
        row(
            "take_loot_of_the_seat",
            Order::Take {
                target: Target::Unit(own_loot),
            },
            false,
        ),
        row(
            "learn",
            Order::Learn {
                slot: AbilitySlot(4),
            },
            false,
        ),
        row(
            "learn_talent",
            Order::LearnTalent {
                talent: TalentSlot(0),
            },
            false,
        ),
        row("learn_attribute_bonus", Order::LearnAttributeBonus, false),
        row(
            "buy",
            Order::Buy {
                item: ItemId::TANGO,
            },
            false,
        ),
        row("sell", Order::Sell { slot: tango }, false),
        row(
            "eject_from_stash",
            Order::EjectFromStash {
                slot: ItemSlot(bota_core::BAG_SLOTS as u8),
            },
            true,
        ),
        row(
            "swap",
            Order::Swap {
                from: mango,
                to: tango,
            },
            false,
        ),
        row("switch_ward", Order::SwitchWard { slot: tango }, false),
        row("toggle_auto", Order::ToggleAuto { slot: rot }, false),
        row("disassemble", Order::Disassemble { slot: tango }, false),
        row(
            "set_combine_lock",
            Order::SetCombineLock {
                slot: tango,
                locked: true,
            },
            false,
        ),
        row(
            "consume_edda",
            Order::ConsumeEdda {
                slot: AbilitySlot(0),
            },
            false,
        ),
        row(
            "choose_upgrade",
            Order::ChooseUpgrade {
                upgrade: UpgradeKind::Shard,
                option: 1,
            },
            false,
        ),
        row("glyph", Order::Glyph, false),
        row("scan", Order::Scan { at: mid }, false),
        row("buyback", Order::Buyback, false),
        row(
            "craft_neutral",
            Order::CraftNeutral {
                artifact: 0,
                enchantment: 0,
            },
            false,
        ),
        row(
            "cheat",
            Order::Cheat {
                cheat: Cheat::Gold { amount: 1 },
            },
            false,
        ),
    ]
}

/// Names every order of the protocol once, so that one added to it fails to build until the
/// table has a row for it (and `KINDS` grows).
const KINDS: usize = 26;

const fn kind(order: &Order) -> usize {
    match order {
        Order::Move { .. } => 0,
        Order::MoveDirection { .. } => 1,
        Order::Patrol { .. } => 2,
        Order::Attack { .. } => 3,
        Order::Cast { .. } => 4,
        Order::Use { .. } => 5,
        Order::Put { .. } => 6,
        Order::Take { .. } => 7,
        Order::Learn { .. } => 8,
        Order::LearnTalent { .. } => 9,
        Order::LearnAttributeBonus => 10,
        Order::Buy { .. } => 11,
        Order::Sell { .. } => 12,
        Order::Swap { .. } => 13,
        Order::SwitchWard { .. } => 14,
        Order::ToggleAuto { .. } => 15,
        Order::Disassemble { .. } => 16,
        Order::SetCombineLock { .. } => 17,
        Order::ConsumeEdda { .. } => 18,
        Order::Glyph => 19,
        Order::Scan { .. } => 20,
        Order::Buyback => 21,
        Order::CraftNeutral { .. } => 22,
        Order::Cheat { .. } => 23,
        Order::EjectFromStash { .. } => 24,
        Order::ChooseUpgrade { .. } => 25,
    }
}

#[test]
fn client_legality_never_contradicts_server_admission_for_any_order_in_any_control_state() {
    let mut failures = Vec::new();
    let mut covered = [false; KINDS];
    let mut decided = 0;
    for (state, control) in control_states() {
        let (mut h, mid) = arena();
        // Named while the hero stands: a fallen hero is in no view.
        let rows = rows(&h, mid);
        let hero = h.local.hero_of(SEAT).unwrap();
        let source = h.local.hero_of(2);
        match control {
            Under::Clear => {}
            Under::Dead => h.cheat(SEAT, Cheat::Suicide),
            Under::Modifier(kind) => h
                .local
                .world_mut()
                .put_modifier(hero, Modifier::new(kind, source, None, Some(CONTROL_TICKS))),
        }
        h.step_idle(2);
        for Row { name, order, exact } in rows {
            covered[kind(&order)] = true;
            for queue in [false, true] {
                let cell = format!("{state} / {name} / queued {queue}");
                let (verdict, server) = h.parity(SEAT, None, order, queue);
                if let Err(contradiction) = &verdict {
                    failures.push(format!("{cell}: {contradiction}"));
                    continue;
                }
                let verdict = verdict.unwrap();
                if exact && verdict != Verdict::from(server) {
                    failures.push(format!(
                        "{cell}: client {verdict:?}, server {server:?}, and no control hidden from the client decides it"
                    ));
                }
                decided += usize::from(!matches!(verdict, Verdict::Unknown(_)));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} cells where the client contradicts the server:\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert!(covered.iter().all(|&order| order), "an order has no row");
    assert!(decided > 300, "the client decided only {decided} cells");
}

#[test]
fn an_attack_on_a_dropped_item_is_legal_for_a_seat_alone_on_its_side() {
    let (mut h, _) = setup_lock_arena(&[
        (0, Team::Radiant, HeroId::PUDGE),
        (1, Team::Dire, HeroId::AXE),
    ]);
    for seat in [0, 1] {
        h.cheat(
            seat,
            Cheat::Item {
                item: ItemId::IRON_BRANCH,
            },
        );
        drop_branch(&mut h, seat);
    }
    h.step_idle(15);
    let loot: Vec<EntityId> = h.seat_view(0).loot.iter().map(|loot| loot.id).collect();
    assert_eq!(loot.len(), 2, "a Branch of each seat lies in sight");
    for target in loot {
        let verdict = h.assert_exact_parity_for(
            0,
            None,
            Order::Attack {
                target: Target::Unit(target),
            },
        );
        assert_eq!(
            verdict,
            Verdict::Legal,
            "{target:?}: no teammate could own it"
        );
    }
}
