//! The door a player's order comes through: one that was checked is carried out in the world it was checked against or not at
//! all, and there is no way round it.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use dotaoss_core::{ModifierKind, SCEPTER_ITEM, SHARD_ITEM};
use dotaoss_proto::{
    AbilityListIndex, AbilitySlot, Angle, Cheat, EntityId, HeroId, ItemId, ItemSlot, NavTarget,
    Order, PutTarget, QueueMode, RejectReason, SeatOrder, SlotId, TalentSlot, Target, Team,
    UnitKind, UpgradeKind, Vec2,
};
use proc_macro2::{Delimiter, TokenStream, TokenTree};

use super::support::{
    HeroTestFixture, config, fresh_stack, give_item_slot, hand_item, match_hero, picks,
};
use crate::game::admission::{
    AbilityRef, ItemRef, OwnedBody, Purchase, Revalidated, Sale, VisibleTarget,
};
use crate::game::{
    BearShardPurchase, BookSlot, BuybackPermit, Command, CraftPermit, DelayLine, Drift, EddaPermit,
    Entity, GlyphPermit, IllusionLifetime, IllusionSpec, MAX_UPGRADE_CHOICES, Modifier, OrderQueue,
    PendingCast, Queued, RefusedOrder, RelocateSpec, RemovalReason, ResolvedOrder, ScanPermit,
    StashedItem, Tree, UnitOrder, World, wire_id,
};

const SEAT: SlotId = SlotId::of::<0>();

fn unit_order(seq: u32, order: Order) -> Command {
    Command::unit(SEAT, None, order, QueueMode::Now, seq)
}

fn walk() -> Order {
    let target = NavTarget::Pos(Vec2::from_ints(6000, 6000));
    Order::Move { target }
}

// ------------------------------------------------------------------------------------------------- an order that went stale

type Door = fn(&mut World);

fn hero_of(world: &World) -> Entity {
    world.seats[0].unit.expect("a hero")
}

/// What tells the epoch that it changes a world: a tick, a settling, a seat left, a cheat, another order, what does the same as
/// an order, and what changes by itself what a check looks at.
const DOORS: [(&str, Door); 37] = [
    ("a tick", |world| drop(world.step())),
    ("a tick with commands", |world| {
        drop(world.advance_trusted(&[]));
    }),
    ("a settling", World::settle),
    ("a seat left", |world| world.abandon_seat(SEAT)),
    ("a cheat", |world| {
        world.cheat(SEAT, None, Cheat::StartGame, &mut Vec::new());
    }),
    ("an entity", |world| {
        world.spawn();
    }),
    ("an entity less", |world| {
        world.despawn(hero_of(world));
    }),
    ("a purchase", |world| {
        assert!(world.buy(SEAT, ItemId::TANGO, &mut Vec::new()));
    }),
    ("a swap", |world| {
        assert!(world.move_item(SEAT, hero_of(world), 0, 1));
    }),
    ("a skill point", |world| {
        assert!(world.learn(hero_of(world), 0));
    }),
    ("a sale", |world| {
        assert!(world.sell_item(SEAT, hero_of(world), 0));
    }),
    ("a talent", |world| {
        world.learn_talent(hero_of(world), TalentSlot::of::<0>());
    }),
    ("an Attribute Bonus", |world| {
        world.learn_attribute_bonus(hero_of(world));
    }),
    ("an item laid down", |world| {
        world.put_item(hero_of(world), 0, PutTarget::None);
    }),
    ("an item picked up", |world| {
        world.take_item(hero_of(world), EntityId::new(9_999, 1));
    }),
    ("a hero laid down", |world| world.lay_hero_down(0, 100)),
    ("experience", |world| {
        world.grant_xp(0, 100, &mut Vec::new());
    }),
    ("a modifier", |world| {
        let stun = Modifier::new(ModifierKind::Stunned, None, None, Some(30));
        world.put_modifier(hero_of(world), stun);
    }),
    ("a modifier less", |world| {
        world.take_modifier(hero_of(world), ModifierKind::Stunned, None);
    }),
    ("modifiers swept", |world| {
        world.remove_modifiers_where(hero_of(world), RemovalReason::Removed, |_| true);
    }),
    ("an item off the shelf", |world| {
        let taken = world.take_from_stock(Team::Radiant, ItemId::OBSERVER_WARD);
        assert_eq!(taken, Ok(()));
    }),
    ("an item back on the shelf", |world| {
        world.return_to_stock(Team::Radiant, ItemId::OBSERVER_WARD, 1);
    }),
    ("marked sales", World::settle_sales),
    ("bags put together", World::assemble_bags),
    ("a charge spent", |world| {
        world.spend_charge(hero_of(world), 0);
    }),
    ("a relocation", |world| {
        let aim = Vec2::from_ints(7000, 7000);
        world.relocate_unit(hero_of(world), aim, RelocateSpec::TELEPORT);
    }),
    ("a blink", |world| {
        let aim = Target::Pos(Vec2::from_ints(7000, 7000));
        world.blink_to(hero_of(world), aim, 500);
    }),
    ("a teleport that lands", |world| {
        world.teleport_to(hero_of(world), 0);
    }),
    ("a change of sides", |world| {
        world.set_team(hero_of(world), Team::Dire);
    }),
    ("an order set", |world| {
        world.set_order(hero_of(world), UnitOrder::Stand);
    }),
    ("an action broken off", |world| {
        world.cancel_action(hero_of(world));
    }),
    ("a tree felled", |world| {
        world.fell_tree(Tree::Rooted(0), hero_of(world));
    }),
    ("an item begun", |world| {
        world.begin_item(hero_of(world), 0, Target::None);
    }),
    ("an item used", |world| {
        world.use_item(hero_of(world), 0, Target::None, &mut Vec::new());
    }),
    ("an ability begun", |world| {
        world.begin_ability(hero_of(world), BookSlot::new(0), Target::None);
    }),
    ("a cast ordered", |world| {
        let (slot, target) = (BookSlot::new(0), Target::None);
        world.order_cast(hero_of(world), PendingCast::Ability { slot, target });
    }),
    ("an order", |world| {
        let cmd = unit_order(1, walk());
        let order = world.check_alone(&cmd).expect("it may walk");
        assert_eq!(world.apply_alone(order, &mut Vec::new()), Ok(()));
    }),
];

#[test]
fn an_order_checked_before_the_world_changed_does_nothing_to_it() {
    let sell = Order::Sell {
        slot: ItemSlot::of::<0>(),
    };
    let (mut fresh, hero) = match_hero();
    fresh.cheats = true;
    hand_item(&mut fresh, hero, ItemId::CLARITY, 1);
    for (what, door) in DOORS {
        for order in [
            walk(),
            sell,
            Order::Buy {
                item: ItemId::TANGO,
            },
        ] {
            let mut world = fresh.clone();
            let cmd = unit_order(9, order);
            let checked = world.check_alone(&cmd).expect("it may be given");
            door(&mut world);
            let changed = world.hash();
            let mut events = Vec::new();
            assert_eq!(
                world.apply_alone(checked, &mut events),
                Err(Drift::STALE),
                "{what}"
            );
            assert_eq!(world.hash(), changed, "{what}, {order:?}");
            assert!(events.is_empty(), "{what}, {order:?}");
        }
    }
}

#[test]
fn an_order_checked_against_the_world_as_it_is_is_carried_out_once() {
    let (mut world, hero) = match_hero();
    let cmd = unit_order(3, walk());
    let first = world.check_alone(&cmd).expect("it may walk");
    let second = world.check_alone(&cmd).expect("it may walk");
    assert_eq!(world.apply_alone(first, &mut Vec::new()), Ok(()));
    assert!(!world.order_done(hero));
    assert_eq!(
        world.apply_alone(second, &mut Vec::new()),
        Err(Drift::STALE)
    );
}

#[test]
#[should_panic(
    expected = "drift at tick 1, seat Some(0), order Some(9): the world changed since the order was checked"
)]
fn a_stale_order_stops_a_test_build_and_is_named() {
    let (mut world, _) = match_hero();
    let cmd = unit_order(9, walk());
    let order = world.check_alone(&cmd).expect("it may walk");
    world.step();
    world.carry_out_alone(order, &mut Vec::new());
}

#[test]
fn a_released_server_drops_a_stale_order_counts_its_kind_and_plays_on() {
    let (mut world, _) = match_hero();
    world.drifts.as_released();
    let glyph = Command::seat(SEAT, SeatOrder::Glyph, 2);
    world.tick = world.schedule().glyph_first_use();
    let (walking, buying) = (
        unit_order(1, walk()),
        unit_order(
            3,
            Order::Buy {
                item: ItemId::TANGO,
            },
        ),
    );
    for cmd in [&walking, &glyph, &buying, &walking] {
        let order = world.check_alone(cmd).expect("it may be given");
        world.step();
        let changed = world.hash();
        world.carry_out_alone(order, &mut Vec::new());
        assert_eq!(world.hash(), changed);
    }
    let counted = BTreeMap::from([("buy", 1), ("glyph", 1), ("move", 2)]);
    assert_eq!(*world.drifts.by_order(), counted);
    assert_eq!(world.drifts.count(), 4);

    let next = world.check_alone(&walking).expect("it may walk");
    world.carry_out_alone(next, &mut Vec::new());
    assert_eq!(world.drifts.count(), 4, "the next order is carried out");
}

#[test]
fn an_order_taken_up_from_a_queue_goes_stale_too() {
    let (mut world, hero) = match_hero();
    let queued = Queued {
        order: ResolvedOrder::from_hud(walk()),
        seq: 5,
        giver: None,
        layout_epoch: 0,
    };
    let order = world
        .check_queued_alone(hero, SEAT, &queued)
        .expect("it may");
    world.settle();
    assert_eq!(world.apply_alone(order, &mut Vec::new()), Err(Drift::STALE));
    let order = world
        .check_queued_alone(hero, SEAT, &queued)
        .expect("it may");
    assert_eq!(world.apply_alone(order, &mut Vec::new()), Ok(()));
    assert!(!world.order_done(hero));
    assert!(world.queue.get(hero).is_none_or(OrderQueue::is_empty));
}

#[test]
fn an_order_that_is_refused_leaves_the_world_and_its_epoch_as_they_were() {
    let (mut world, _) = match_hero();
    world.seats[0].gold = 0;
    let (epoch, before) = (world.epoch, world.hash());
    let refused = [
        (
            Order::Buy {
                item: ItemId::TANGO,
            },
            RejectReason::NotEnoughGold,
        ),
        (
            Order::Sell {
                slot: ItemSlot::of::<0>(),
            },
            RejectReason::EmptySlot,
        ),
        (
            Order::Move {
                target: NavTarget::Unit(EntityId::new(9_999, 1)),
            },
            RejectReason::UnknownTarget,
        ),
    ];
    for (order, reason) in refused {
        let cmd = unit_order(1, order);
        assert_eq!(world.check_alone(&cmd).map(drop), Err(reason));
        assert_eq!(world.validate_order(SEAT, None, &order), Err(reason));
        assert_eq!(world.epoch, epoch);
        assert_eq!(world.hash(), before);
    }
}

// ----------------------------------------------------------------------------------------------- a drift that changes nothing

fn as_book_slot(at: u8) -> AbilitySlot {
    AbilitySlot::new(at).expect("an ability slot")
}

/// A hero fresh from the fountain with an Edda in its bag, and the order that drinks it.
fn risen_with_an_edda() -> (World, Entity, Command) {
    let HeroTestFixture {
        mut world, hero, ..
    } = HeroTestFixture::new(HeroId::SHADOW_FIEND, 250);
    give_item_slot(&mut world, hero, ItemId::ELDWURMS_EDDA);
    let guard = Modifier::new(ModifierKind::FountainInvulnerable, Some(hero), None, None);
    world.put_modifier(hero, guard);
    let drink = Order::ConsumeEdda {
        slot: as_book_slot(0),
    };
    (world, hero, unit_order(1, drink))
}

#[test]
fn an_edda_whose_ability_left_its_slot_changes_nothing() {
    let (mut world, hero, drink) = risen_with_an_edda();
    let order = world.check_alone(&drink).expect("it may drink");
    // A write no method makes: the epoch cannot know of it.
    let book = world.abilities.get_mut(hero).expect("a book");
    book.slots.clear();
    let before = world.hash();
    let gone = Drift::new("the ability an Edda is to raise left its slot");
    assert_eq!(world.apply_alone(order, &mut Vec::new()), Err(gone));
    assert_eq!(world.hash(), before);
    assert!(world.wears(hero, ModifierKind::FountainInvulnerable));
}

#[test]
fn an_edda_that_is_drunk_ends_the_guard_of_the_fountain() {
    let (mut world, hero, drink) = risen_with_an_edda();
    let order = world.check_alone(&drink).expect("it may drink");
    assert_eq!(world.apply_alone(order, &mut Vec::new()), Ok(()));
    assert!(!world.wears(hero, ModifierKind::FountainInvulnerable));
}

#[test]
fn a_build_to_take_apart_that_left_its_slot_changes_nothing() {
    let (mut world, hero) = match_hero();
    let build = dotaoss_core::ITEMS
        .iter()
        .find(|def| dotaoss_core::disassembly(def.id, 0).is_some());
    hand_item(&mut world, hero, build.expect("a build").id, 0);
    let apart = unit_order(
        1,
        Order::Disassemble {
            slot: ItemSlot::of::<0>(),
        },
    );
    let order = world.check_alone(&apart).expect("it comes apart");
    let bag = world.inventory.get_mut(hero).expect("a bag");
    bag.slots[0] = None;
    // It just came into the backpack, and nothing has noted that yet.
    bag.slots[6] = Some(fresh_stack(ItemId::CLARITY, 1));
    let before = world.hash();
    let gone = Drift::new("the build to take apart left its slot");
    assert_eq!(world.apply_alone(order, &mut Vec::new()), Err(gone));
    assert_eq!(world.hash(), before);
}

// -------------------------------------------------------------------------------------------- what a check has to say itself

/// A match of an Invoker who holds the Scepter, and `count` copies of him.
fn invokers(count: usize) -> (DelayLine, World, Entity, Vec<Entity>) {
    let mut cfg = config();
    cfg.picks = picks(&[Team::Radiant]);
    cfg.picks[0].hero = HeroId::INVOKER;
    let mut world = World::for_match(&crate::KITS, &cfg, cfg.rng());
    let hero = hero_of(&world);
    hand_item(&mut world, hero, SCEPTER_ITEM, 0);
    let copies = (0..count)
        .map(|_| {
            let copy = IllusionSpec {
                owner: hero,
                template_unit: hero,
                pos: world.pos(hero).expect("on the map"),
                facing: Angle { brads: 0 },
                dealt_bp: 3_000,
                taken_bp: 20_000,
                item_potency: dotaoss_core::ItemPotency::ILLUSION,
                inflictor: None,
                lifetime: IllusionLifetime::OnIllusion(300),
                bounty_override: None,
                copy_hp_mana: false,
            };
            world.spawn_illusion(copy).expect("a copy")
        })
        .collect();
    world.settle();
    let line = DelayLine::new(&cfg, &[]).expect("no delay");
    (line, world, hero, copies)
}

fn choose(upgrade: UpgradeKind, unit: Entity, seq: u32) -> Command {
    let option = core::num::NonZeroU8::MIN;
    let order = Order::ChooseUpgrade { upgrade, option };
    Command::unit(SEAT, Some(wire_id(unit)), order, QueueMode::Now, seq)
}

#[test]
fn copies_of_a_hero_choose_none_of_its_upgrades() {
    let (mut line, mut world, hero, copies) = invokers(MAX_UPGRADE_CHOICES + 1);
    for (seq, &copy) in (0..).zip(&copies) {
        let given = line.give(&world, choose(UpgradeKind::Scepter, copy, seq), None);
        assert_eq!(given, Err(RejectReason::NotAHero));
    }
    let own = choose(UpgradeKind::Scepter, hero, 99);
    assert_eq!(line.give(&world, own, None), Ok(()));
    let mut refused = Vec::new();
    drop(line.advance(&mut world, &mut refused));
    assert_eq!(refused, []);
    let owners: Vec<Entity> = world
        .invoker
        .choices
        .iter()
        .map(|held| held.owner)
        .collect();
    assert_eq!(owners, [hero]);
}

#[test]
fn an_upgrade_chosen_when_every_place_is_taken_is_refused_and_no_drift() {
    let (mut line, mut world, hero, bodies) = invokers(MAX_UPGRADE_CHOICES + 1);
    // Bodies that are no copies of a hero, yet hold what he holds.
    for &body in &bodies {
        world.kind.insert(body, UnitKind::CreepHero);
    }
    let mut refused = Vec::new();
    let (last_two, first) = bodies
        .split_last_chunk::<2>()
        .map(|(a, b)| (b, a))
        .expect("two");
    for (seq, &body) in (0..).zip(first) {
        let given = line.give(&world, choose(UpgradeKind::Scepter, body, seq), None);
        assert_eq!(given, Ok(()));
        drop(line.advance(&mut world, &mut refused));
    }
    assert_eq!(world.invoker.choices.len(), MAX_UPGRADE_CHOICES - 1);
    // There is a place for one of the last two as they are given, and none for the second when its turn comes.
    for (seq, &body) in (40..).zip(last_two) {
        let given = line.give(&world, choose(UpgradeKind::Scepter, body, seq), None);
        assert_eq!(given, Ok(()));
    }
    assert_eq!(refused, []);
    drop(line.advance(&mut world, &mut refused));
    let no_place = RefusedOrder {
        slot: SEAT,
        seq: 41,
        reason: RejectReason::NoUpgradeToChoose,
    };
    assert_eq!(refused, [no_place]);
    assert_eq!(world.drifts.count(), 0);

    // The hero finds no place either until a body leaves one, and who has one chooses the other upgrade too.
    let own = choose(UpgradeKind::Scepter, hero, 50);
    let full = world.check_alone(&own).map(drop);
    assert_eq!(full, Err(RejectReason::NoUpgradeToChoose));
    let shard = Some(fresh_stack(SHARD_ITEM, 0));
    world.inventory.get_mut(bodies[1]).expect("a bag").slots[1] = shard;
    let other = choose(UpgradeKind::Shard, bodies[1], 51);
    let order = world.check_alone(&other).expect("it has its place");
    assert_eq!(world.apply_alone(order, &mut Vec::new()), Ok(()));
    world.despawn(bodies[0]);
    let order = world.check_alone(&own).expect("there is a place");
    assert_eq!(world.apply_alone(order, &mut Vec::new()), Ok(()));
    assert_eq!(world.invoker.choices.len(), MAX_UPGRADE_CHOICES);
}

#[test]
fn a_fallen_hero_learns_by_the_level_of_its_body_as_a_standing_one_does() {
    let (mut world, hero) = match_hero();
    let learn = |slot| {
        let slot = as_book_slot(slot);
        unit_order(1, Order::Learn { slot })
    };
    let open = |world: &World| [0, 3].map(|slot| world.check_alone(&learn(slot)).is_ok());
    let standing = open(&world);
    world.lay_hero_down(0, 100);
    assert_eq!(open(&world), standing);
    assert!(world.learn(hero, 0), "the one point it has");
    // The seat's record of the level is no point to spend.
    world.seats[0].level = 30;
    let refused = world.check_alone(&learn(3)).map(drop);
    assert_eq!(refused, Err(RejectReason::CannotLearn));
}

#[test]
fn a_cheat_that_teaches_what_the_bar_does_not_show_is_refused() {
    // An Invoker's bar shows eight places at most.
    let (_, mut world, ..) = invokers(0);
    world.cheats = true;
    let slot = AbilityListIndex::new(31).expect("the last index");
    let cheat = Cheat::LearnAbility { slot };
    world.advance_checked(&[Command::cheat(SEAT, None, cheat, 7)]);
    let refused = RefusedOrder {
        slot: SEAT,
        seq: 7,
        reason: RejectReason::EmptySlot,
    };
    assert_eq!(world.refused, [refused]);
}

#[test]
fn a_scroll_a_courier_carries_is_sold_at_a_shop_or_refused_though_its_hero_lies_dead() {
    let (mut world, _) = match_hero();
    let courier = world.seats[0].courier.expect("a courier");
    world.lay_hero_down(0, 100);
    let bought = world.tick;
    let sell = |world: &World| {
        let at = dotaoss_core::rules::TOWN_PORTAL_SLOT;
        world
            .check_sale(courier, &world.seats[0], at)
            .map(|sale| sale.at_shop())
    };
    let scroll = crate::game::ItemStack::granted(ItemId::TOWN_PORTAL_SCROLL, SEAT, bought, 1);
    world.inventory.get_mut(courier).expect("a bag").town_portal = Some(Some(scroll));
    assert_eq!(sell(&world), Ok(true));
    let away = (1..18).any(|step| {
        let body = world.transform.get_mut(courier).expect("a body");
        body.pos = Vec2::from_ints(step * 1_000, step * 1_000);
        !world.at_any_shop(courier)
    });
    assert!(away, "no spot on the diagonal is away from every shop");
    assert_eq!(sell(&world), Err(RejectReason::NotAtShop));
}

// ----------------------------------------------------------------------------------------------------- what cannot be forged

/// Fails to compile when a type is `Clone`: the name below would then mean two things.
macro_rules! never_clone {
    ($($held:ty),* $(,)?) => {$(
        const _: fn() = || {
            trait Meant<How> {
                fn once() {}
            }
            impl<T: ?Sized> Meant<()> for T {}
            struct Cloned;
            impl<T: ?Sized + Clone> Meant<Cloned> for T {}
            let _ = <$held as Meant<_>>::once;
        };
    )*};
}

never_clone! {
    Revalidated<'static>, OwnedBody, VisibleTarget, ItemRef, AbilityRef, Sale, Purchase, GlyphPermit, BuybackPermit,
    ScanPermit, StashedItem, CraftPermit, EddaPermit, BearShardPurchase,
}

/// An order comes to the world on the stack: nothing of it is allocated on the way, and a planned purchase is the most it holds.
const _: () = assert!(core::mem::size_of::<Revalidated<'_>>() <= 104);
const _: () = assert!(core::mem::size_of::<ScanPermit>() < core::mem::size_of::<Purchase>());

/// What may be called only where it says. The compiler holds most of it, by the visibility of these; this holds it against a
/// change of that.
const CALLED_FROM: [(&str, &[&str]); 42] = [
    // The door.
    ("admit", &["components/modifiers.rs", "match_world.rs"]),
    ("admit_queued", &["systems/queue.rs"]),
    // Making evidence, and carrying it to the world.
    ("admitted", &["admission/checks.rs", "admission/trusted.rs"]),
    ("revalidate", &["admission/apply.rs", "admission/checks.rs"]),
    ("revalidate_queued", &["admission/apply.rs"]),
    ("trust", &["admission/trusted.rs"]),
    ("carry_out", &["admission/apply.rs", "admission/trusted.rs"]),
    // Beside the door, a cast's cooldown and a hit's damage have a method of this name.
    (
        "apply",
        &[
            "admission/apply.rs",
            "systems/cast_settle.rs",
            "systems/hitting.rs",
        ],
    ),
    ("apply_seat_act", &["admission/apply.rs"]),
    ("apply_deed", &["admission/apply.rs"]),
    ("apply_cheat", &["admission/apply.rs", "systems/cheats.rs"]),
    ("take_command", &["admission/apply.rs"]),
    ("run_command", &["admission/apply.rs"]),
    // The way an order was carried out before; nothing brings it back.
    ("take_order", &[]),
    ("take_order_while_down", &[]),
    // What an order does to a body.
    ("take_body_order", &["admission/apply.rs"]),
    ("set_off_this_tick", &["admission/apply.rs"]),
    ("wait_in_turn", &["admission/apply.rs"]),
    ("take_place_in_queue", &["admission/apply.rs"]),
    ("enqueue", &["admission/apply.rs"]),
    // What it does beside one.
    ("use_glyph", &["admission/apply.rs"]),
    ("buy_back", &["admission/apply.rs"]),
    ("use_scan", &["admission/apply.rs"]),
    ("eject_from_stash", &["admission/apply.rs"]),
    ("make_purchase", &["admission/apply.rs", "systems/gear.rs"]),
    (
        "buy_bear_shard",
        &[
            "admission/apply.rs",
            "kits/dotaoss_kit05/lib.rs",
            "systems/kit_calls/lone_druid.rs",
        ],
    ),
    ("craft_neutral", &["admission/apply.rs"]),
    ("carry_out_sale", &["admission/apply.rs", "systems/gear.rs"]),
    ("swap_item", &["admission/apply.rs", "systems/gear.rs"]),
    ("disassemble_item", &["admission/apply.rs"]),
    ("set_combine_lock", &["admission/apply.rs"]),
    (
        "toggle_auto_cast",
        &[
            "admission/apply.rs",
            "kits/dotaoss_kit09/lib.rs",
            "systems/kit_calls/sven.rs",
        ],
    ),
    (
        "choose_upgrade",
        &[
            "admission/apply.rs",
            "kits/dotaoss_kit04/lib.rs",
            "systems/kit_calls/invoker.rs",
        ],
    ),
    (
        "consume_edda",
        &[
            "admission/apply.rs",
            "kits/dotaoss_kit10/lib.rs",
            "systems/kit_calls/winter_wyvern.rs",
        ],
    ),
    ("apply_learn", &["admission/apply.rs", "systems/gear.rs"]),
    (
        "apply_learn_attribute_bonus",
        &["admission/apply.rs", "systems/gear.rs"],
    ),
    ("take_talent", &["admission/apply.rs", "systems/gear.rs"]),
    (
        "take_bear_talent",
        &[
            "kits/dotaoss_kit05/lib.rs",
            "systems/gear.rs",
            "systems/kit_calls/lone_druid.rs",
        ],
    ),
    // A Ward Dispenser's stack has a method of this name, which the world's calls.
    ("switch_ward", &["admission/apply.rs", "systems/ward.rs"]),
    // What an order to the body has it do, and the public methods that do the same.
    ("put_item_to", &["match_world.rs", "systems/handling.rs"]),
    ("take_from_afar", &["match_world.rs", "systems/handling.rs"]),
    ("advance_trusted", &["../bench_support.rs"]),
];

fn sources() -> Vec<(String, TokenStream)> {
    fn gather(directory: &Path, files: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(directory).expect("a directory of sources") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                if path.file_name().is_some_and(|name| name != "tests") {
                    gather(&path, files);
                }
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                files.push(path);
            }
        }
    }
    let crates_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates directory");
    let sim_root = crates_root.join("dotaoss_sim/src");
    let mut out = Vec::new();
    let mut sim_files = Vec::new();
    gather(&sim_root, &mut sim_files);
    sim_files.sort();
    for path in sim_files {
        let source = fs::read_to_string(&path).expect("a source");
        let within = path.strip_prefix(&sim_root).expect("under sim root");
        let name = within.strip_prefix("game").map_or_else(
            |_| format!("../{}", within.display()),
            |name| name.display().to_string(),
        );
        out.push((name, source.parse().expect("Rust")));
    }
    let world_root = crates_root.join("dotaoss_world/src");
    let mut world_files = Vec::new();
    gather(&world_root, &mut world_files);
    world_files.sort();
    for path in world_files {
        let source = fs::read_to_string(&path).expect("a world facade source");
        let within = path.strip_prefix(&world_root).expect("under world root");
        out.push((
            format!("world/{}", within.display()),
            source.parse().expect("Rust"),
        ));
    }
    let kits_dir = crates_root.join("kits");
    let mut kit_crates: Vec<PathBuf> = fs::read_dir(&kits_dir)
        .expect("crates/kits directory")
        .map(|entry| entry.expect("kit dir entry").path())
        .filter(|path| path.is_dir())
        .collect();
    kit_crates.sort();
    for kit_crate in kit_crates {
        let kit_name = kit_crate
            .file_name()
            .expect("kit crate name")
            .to_string_lossy()
            .into_owned();
        let kit_src = kit_crate.join("src");
        let mut kit_files = Vec::new();
        gather(&kit_src, &mut kit_files);
        kit_files.sort();
        for path in kit_files {
            let source = fs::read_to_string(&path).expect("a kit source");
            let within = path.strip_prefix(&kit_src).expect("under kit src");
            out.push((
                format!("kits/{kit_name}/{}", within.display()),
                source.parse().expect("Rust"),
            ));
        }
    }
    out
}

/// Reports every call of a method, and every path that names one, outside the modules only tests are built with.
fn calls(tokens: TokenStream, report: &mut impl FnMut(&str)) {
    let tokens: Vec<TokenTree> = tokens.into_iter().collect();
    let mut at = 0;
    while at < tokens.len() {
        if test_only(&tokens[at..]) {
            // The attribute, and the item it is on: up to its body or its end.
            at += 2;
            while at < tokens.len() && !ends_item(&tokens[at]) {
                at += 1;
            }
            at += 1;
            continue;
        }
        match &tokens[at] {
            TokenTree::Group(group) => calls(group.stream(), report),
            TokenTree::Ident(name) => {
                let after = |back: usize, mark: char| {
                    at.checked_sub(back).is_some_and(
                        |at| matches!(&tokens[at], TokenTree::Punct(punct) if punct.as_char() == mark),
                    )
                };
                if after(1, '.') || (after(1, ':') && after(2, ':')) {
                    report(&name.to_string());
                }
            }
            TokenTree::Punct(_) | TokenTree::Literal(_) => {}
        }
        at += 1;
    }
}

fn test_only(tokens: &[TokenTree]) -> bool {
    let [TokenTree::Punct(pound), TokenTree::Group(attribute), ..] = tokens else {
        return false;
    };
    if pound.as_char() != '#' {
        return false;
    }
    let normalized = attribute.to_string().replace(' ', "");
    normalized == "[cfg(test)]"
        || normalized == r#"[cfg(any(test,feature="testing"))]"#
        || normalized == r#"[cfg(all(test,feature="testing"))]"#
}

fn ends_item(token: &TokenTree) -> bool {
    match token {
        TokenTree::Group(group) => group.delimiter() == Delimiter::Brace,
        TokenTree::Punct(punct) => punct.as_char() == ';',
        TokenTree::Ident(_) | TokenTree::Literal(_) => false,
    }
}

#[test]
fn what_an_order_does_is_reached_through_admission_alone() {
    let mut callers: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for (file, tokens) in sources() {
        calls(tokens, &mut |name| {
            if let Some((name, _)) = CALLED_FROM.iter().find(|(held, _)| *held == name) {
                callers.entry(name).or_default().insert(file.clone());
            }
        });
    }
    for (name, allowed) in CALLED_FROM {
        let allowed: BTreeSet<String> = allowed.iter().map(|file| (*file).to_owned()).collect();
        let found = callers.remove(name).unwrap_or_default();
        assert_eq!(found, allowed, "who calls `{name}`");
    }
}

#[test]
fn the_scan_for_callers_sees_calls_and_paths_and_passes_tests_by() {
    let source = "
        fn a(world: &mut World) { world.found(); if x { y(|| World::found(world)) } }
        fn found() { found() }
        #[cfg(test)] fn b(world: &mut World) { world.unseen(); }
        #[cfg(test)] mod tests { fn c(world: &mut World) { world.unseen(); } }
        #[cfg(test)] use some::unseen;
        fn d(world: &mut World) { world.last() }
    ";
    let mut seen = Vec::new();
    calls(source.parse().expect("Rust"), &mut |name| {
        seen.push(name.to_owned());
    });
    assert_eq!(seen, ["found", "found", "last"]);
}

// --------------------------------------------------------------------------------------------- what the kinds are counted as

#[test]
fn every_kind_of_order_has_a_label_of_its_own_and_there_are_few() {
    let source = include_str!("../../../../dotaoss_sim/src/game/book_order.rs");
    let labels: Vec<&str> = source
        .split("fn label(&self) -> &'static str {")
        .skip(1)
        .flat_map(|body| body.split("\n    }\n").next().expect("a body").lines())
        .filter_map(|line| line.split_once("=> \"")?.1.split_once('"'))
        .map(|(label, _)| label)
        .collect();
    let distinct: BTreeSet<&str> = labels.iter().copied().collect();
    assert_eq!(distinct.len(), labels.len(), "{labels:?}");
    // And `none`, for what no order had a part in.
    assert_eq!(labels.len() + 1, 27);
    assert!(!distinct.contains("none"));
}
