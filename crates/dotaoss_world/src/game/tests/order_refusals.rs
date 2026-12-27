//! What each order a seat may not give is refused for, as `World::validate_order` and those beside it tell a caller outside the
//! crate. Asking changes nothing.

use dotaoss_proto::{
    AbilitySlot, ArtifactIndex, AttackTarget, Cheat, EnchantmentIndex, EntityId, ItemId, ItemSlot,
    MapPos, NavTarget, Order, PutTarget, QueueMode, RejectReason, SeatOrder, SlotId, StashSlot,
    TakeTarget, TalentSlot, Target, UpgradeKind, Vec2,
};

use super::support::{config, fiend_against_fiend, hand_item, run};
use crate::game::{Entity, World, wire_id};

const SEAT: SlotId = SlotId::of::<0>();
const NOBODY_THERE: EntityId = EntityId::new(9_999, 1);

fn duel() -> (World, Entity, Entity) {
    let mut cfg = config();
    cfg.picks = fiend_against_fiend();
    let mut world = World::for_match(&crate::KITS, &cfg, cfg.rng());
    let [hero, foe] = [0, 1].map(|seat| world.seats[seat].unit.expect("a hero"));
    hand_item(&mut world, hero, ItemId::TANGO, 3);
    world.seats[0].gold = 0;
    run(&mut world, 2);
    (world, hero, foe)
}

fn item(at: u8) -> ItemSlot {
    ItemSlot::new(at).expect("an item slot")
}

fn ability(at: u8) -> AbilitySlot {
    AbilitySlot::new(at).expect("an ability slot")
}

fn walk() -> Order {
    let target = NavTarget::Pos(Vec2::from_ints(6000, 6000));
    Order::Move { target }
}

fn craft() -> Order {
    Order::CraftNeutral {
        artifact: ArtifactIndex::of::<0>(),
        enchantment: EnchantmentIndex::of::<0>(),
    }
}

/// Orders of every kind but the two that are never refused, each in a state that refuses it.
fn unit_orders(foe: EntityId, own: EntityId) -> Vec<(&'static str, Option<EntityId>, Order)> {
    let none = Target::None;
    let at_nobody = NavTarget::Unit(NOBODY_THERE);
    let option = core::num::NonZeroU8::MIN;
    let own_order = |name, order| (name, None, order);
    vec![
        ("walk of the foe", Some(foe), walk()),
        ("walk of nobody", Some(NOBODY_THERE), walk()),
        own_order("walk to nobody", Order::Move { target: at_nobody }),
        own_order(
            "attack unseen",
            Order::Attack {
                target: AttackTarget::Unit(foe),
            },
        ),
        own_order(
            "cast unlearned",
            Order::Cast {
                slot: ability(0),
                target: none,
            },
        ),
        own_order(
            "cast of no slot",
            Order::Cast {
                slot: ability(7),
                target: none,
            },
        ),
        own_order(
            "use of nothing",
            Order::Use {
                slot: item(3),
                target: none,
            },
        ),
        own_order(
            "use from stash",
            Order::Use {
                slot: item(10),
                target: none,
            },
        ),
        own_order(
            "use of a neutral",
            Order::Use {
                slot: item(16),
                target: none,
            },
        ),
        own_order(
            "put nothing",
            Order::Put {
                slot: item(3),
                target: PutTarget::None,
            },
        ),
        own_order(
            "put a neutral",
            Order::Put {
                slot: item(16),
                target: PutTarget::None,
            },
        ),
        own_order(
            "put into unseen",
            Order::Put {
                slot: item(0),
                target: PutTarget::Unit(foe),
            },
        ),
        own_order(
            "put into itself",
            Order::Put {
                slot: item(0),
                target: PutTarget::Unit(own),
            },
        ),
        own_order(
            "take a hero",
            Order::Take {
                target: TakeTarget(own),
            },
        ),
        own_order(
            "take unseen",
            Order::Take {
                target: TakeTarget(foe),
            },
        ),
        own_order(
            "buy unpaid",
            Order::Buy {
                item: ItemId::RAPIER,
            },
        ),
        own_order(
            "buy no item",
            Order::Buy {
                item: ItemId(u16::MAX),
            },
        ),
        own_order("sell nothing", Order::Sell { slot: item(3) }),
        own_order("sell a neutral", Order::Sell { slot: item(16) }),
        own_order(
            "swap nothing",
            Order::Swap {
                from: item(3),
                to: item(4),
            },
        ),
        own_order(
            "swap in place",
            Order::Swap {
                from: item(0),
                to: item(0),
            },
        ),
        own_order("learn no slot", Order::Learn { slot: ability(7) }),
        own_order("learn too early", Order::Learn { slot: ability(5) }),
        own_order(
            "talent too early",
            Order::LearnTalent {
                talent: TalentSlot::of::<0>(),
            },
        ),
        own_order("switch nothing", Order::SwitchWard { slot: item(3) }),
        own_order("switch a tango", Order::SwitchWard { slot: item(0) }),
        own_order("take nothing apart", Order::Disassemble { slot: item(3) }),
        own_order("take a tango apart", Order::Disassemble { slot: item(0) }),
        own_order(
            "lock nothing",
            Order::SetCombineLock {
                slot: item(3),
                locked: true,
            },
        ),
        own_order("craft", craft()),
        own_order("toggle a raze", Order::ToggleAuto { slot: ability(0) }),
        own_order("toggle no slot", Order::ToggleAuto { slot: ability(7) }),
        own_order("Edda without one", Order::ConsumeEdda { slot: ability(0) }),
        own_order(
            "no upgrade",
            Order::ChooseUpgrade {
                upgrade: UpgradeKind::Scepter,
                option,
            },
        ),
    ]
}

fn seat_orders() -> [(&'static str, SeatOrder); 4] {
    let at = MapPos::new(Vec2::from_ints(7000, 7000)).expect("on the map");
    let slot = StashSlot::FIRST;
    [
        ("Glyph", SeatOrder::Glyph),
        ("buyback", SeatOrder::Buyback),
        ("Scan", SeatOrder::Scan { at }),
        ("eject nothing", SeatOrder::EjectFromStash { slot }),
    ]
}

type Told = Vec<(&'static str, Result<(), RejectReason>)>;

/// What `slot` is told of each order, asked of a world that is the same after.
fn told(world: &World, slot: SlotId, [own, foe]: [Entity; 2]) -> Told {
    let before = world.hash();
    let mut told: Told = Vec::new();
    for (name, unit, order) in unit_orders(wire_id(foe), wire_id(own)) {
        told.push((name, world.validate_order(slot, unit, &order)));
    }
    for (name, order) in seat_orders() {
        told.push((name, world.validate_seat_order(slot, order)));
    }
    let gold = Cheat::StartGame;
    told.push(("cheat", world.validate_cheat(slot, None, &gold)));
    assert_eq!(world.hash(), before);
    told
}

#[test]
fn a_seat_whose_hero_stands_is_told_why_each_order_is_refused() {
    let (world, hero, foe) = duel();
    assert_eq!(told(&world, SEAT, [hero, foe]), STANDING.map(refused));
}

#[test]
fn a_seat_whose_hero_lies_dead_is_told_why_each_order_is_refused() {
    let (mut world, hero, foe) = duel();
    world.lay_hero_down(0, 100);
    assert_eq!(told(&world, SEAT, [hero, foe]), DEAD.map(refused));
}

#[test]
fn a_slot_no_seat_has_is_told_that_it_has_no_hero() {
    let (world, hero, foe) = duel();
    let told = told(&world, SlotId::of::<9>(), [hero, foe]);
    for (name, told) in told {
        assert_eq!(told, Err(RejectReason::HeroDead), "{name}");
    }
}

#[test]
fn an_order_behind_a_full_queue_is_refused_for_the_queue() {
    let (mut world, hero, _) = duel();
    let order = crate::game::ResolvedOrder::from_hud(walk());
    for seq in 0..dotaoss_core::rules::MAX_QUEUED_ORDERS as u32 {
        world.enqueue(hero, SEAT, SEAT, seq, &order);
    }
    let asked = |order, queue| world.check_order(SEAT, None, &order, queue);
    assert_eq!(
        asked(walk(), QueueMode::Append),
        Err(RejectReason::QueueFull)
    );
    assert_eq!(asked(walk(), QueueMode::Now), Ok(()));
    let nothing = Order::Sell { slot: item(3) };
    assert_eq!(
        asked(nothing, QueueMode::Append),
        Err(RejectReason::EmptySlot)
    );
}

const fn refused(
    (name, reason): (&'static str, RejectReason),
) -> (&'static str, Result<(), RejectReason>) {
    (name, Err(reason))
}

const STANDING: [(&str, RejectReason); 39] = [
    ("walk of the foe", RejectReason::NotYourUnit),
    ("walk of nobody", RejectReason::NotYourUnit),
    ("walk to nobody", RejectReason::UnknownTarget),
    ("attack unseen", RejectReason::UnknownTarget),
    ("cast unlearned", RejectReason::NotLearned),
    ("cast of no slot", RejectReason::EmptySlot),
    ("use of nothing", RejectReason::EmptySlot),
    ("use from stash", RejectReason::WrongTargetKind),
    ("use of a neutral", RejectReason::NeutralItemsDisabled),
    ("put nothing", RejectReason::EmptySlot),
    ("put a neutral", RejectReason::ItemRestricted),
    ("put into unseen", RejectReason::UnknownTarget),
    ("put into itself", RejectReason::WrongTargetKind),
    ("take a hero", RejectReason::WrongTargetKind),
    ("take unseen", RejectReason::UnknownTarget),
    ("buy unpaid", RejectReason::NotEnoughGold),
    ("buy no item", RejectReason::UnknownItem),
    ("sell nothing", RejectReason::EmptySlot),
    ("sell a neutral", RejectReason::ItemRestricted),
    ("swap nothing", RejectReason::EmptySlot),
    ("swap in place", RejectReason::EmptySlot),
    ("learn no slot", RejectReason::EmptySlot),
    ("learn too early", RejectReason::CannotLearn),
    ("talent too early", RejectReason::CannotLearn),
    ("switch nothing", RejectReason::EmptySlot),
    ("switch a tango", RejectReason::NotCastable),
    ("take nothing apart", RejectReason::EmptySlot),
    ("take a tango apart", RejectReason::NotDisassemblable),
    ("lock nothing", RejectReason::EmptySlot),
    ("craft", RejectReason::NeutralItemsDisabled),
    ("toggle a raze", RejectReason::NotCastable),
    ("toggle no slot", RejectReason::EmptySlot),
    ("Edda without one", RejectReason::NotCastable),
    ("no upgrade", RejectReason::NoUpgradeToChoose),
    ("Glyph", RejectReason::OnCooldown),
    ("buyback", RejectReason::HeroAlive),
    ("Scan", RejectReason::NoScanCharge),
    ("eject nothing", RejectReason::EmptySlot),
    ("cheat", RejectReason::NoCheats),
];

const DEAD: [(&str, RejectReason); 39] = [
    ("walk of the foe", RejectReason::NotYourUnit),
    ("walk of nobody", RejectReason::NotYourUnit),
    ("walk to nobody", RejectReason::HeroDead),
    ("attack unseen", RejectReason::HeroDead),
    ("cast unlearned", RejectReason::HeroDead),
    ("cast of no slot", RejectReason::HeroDead),
    ("use of nothing", RejectReason::HeroDead),
    ("use from stash", RejectReason::HeroDead),
    ("use of a neutral", RejectReason::HeroDead),
    ("put nothing", RejectReason::HeroDead),
    ("put a neutral", RejectReason::HeroDead),
    ("put into unseen", RejectReason::HeroDead),
    ("put into itself", RejectReason::HeroDead),
    ("take a hero", RejectReason::HeroDead),
    ("take unseen", RejectReason::HeroDead),
    ("buy unpaid", RejectReason::NotEnoughGold),
    ("buy no item", RejectReason::UnknownItem),
    ("sell nothing", RejectReason::EmptySlot),
    ("sell a neutral", RejectReason::ItemRestricted),
    ("swap nothing", RejectReason::EmptySlot),
    ("swap in place", RejectReason::EmptySlot),
    ("learn no slot", RejectReason::CannotLearn),
    ("learn too early", RejectReason::CannotLearn),
    ("talent too early", RejectReason::CannotLearn),
    ("switch nothing", RejectReason::HeroDead),
    ("switch a tango", RejectReason::HeroDead),
    ("take nothing apart", RejectReason::EmptySlot),
    ("take a tango apart", RejectReason::NotDisassemblable),
    ("lock nothing", RejectReason::EmptySlot),
    ("craft", RejectReason::NeutralItemsDisabled),
    ("toggle a raze", RejectReason::HeroDead),
    ("toggle no slot", RejectReason::HeroDead),
    ("Edda without one", RejectReason::HeroDead),
    ("no upgrade", RejectReason::HeroDead),
    ("Glyph", RejectReason::OnCooldown),
    ("buyback", RejectReason::NotEnoughGold),
    ("Scan", RejectReason::NoScanCharge),
    ("eject nothing", RejectReason::EmptySlot),
    ("cheat", RejectReason::NoCheats),
];
