//! The client core, tested without a window or a socket.

use crate::BAG_SLOTS;
use crate::LinkEnd;
use crate::ui::ChannelStops;
use crate::ui::app::{App, CueKind, FeedKind, Killer, Tap, Victim, tap_again};
use crate::ui::slots::{Look, Press, Slot, ability_look, decide, item_look, order_for};
use bota_proto::{
    AbilityId, AbilitySlot, AbilityView, AbortReason, Aim, Angle, Attributes, EntityId, EventKind,
    Fixed, HeroId, ItemId, ItemSlot, ItemView, Order, PlayerView, SlotId, StatusFlags, Target,
    Team, UnitKind, UnitView, Vec2, WorldView,
};

#[test]
fn the_console_turns_a_typed_line_into_a_cheat_order() {
    use bota_proto::Cheat;
    let parse = crate::commands::parse_console;
    for (line, cheat) in [
        ("-gold 500", Cheat::Gold { amount: 500 }),
        ("gold", Cheat::Gold { amount: 1000 }),
        ("-lvlup 3", Cheat::Levels { count: 3 }),
        ("-refresh", Cheat::Refresh),
        (
            "-item Butterfly",
            Cheat::Item {
                item: ItemId::BUTTERFLY,
            },
        ),
        (
            "-item 42",
            Cheat::Item {
                item: ItemId::MANGO,
            },
        ),
        (
            "-item item_blink",
            Cheat::Item {
                item: ItemId::BLINK_DAGGER,
            },
        ),
        (
            "dota_create_item item_flask",
            Cheat::Item {
                item: ItemId::HEALING_SALVE,
            },
        ),
    ] {
        assert_eq!(parse(line), Ok(Order::Cheat { cheat }), "{line:?}");
    }
    use crate::commands::{CommandError as Why, CursorUse};
    for (line, why) in [
        ("-fly", Why::UnknownCommand("fly".to_string())),
        ("-gold lots", Why::NotANumber("lots".to_string())),
        ("-item wings", Why::UnknownItem("wings".to_string())),
        ("-item", Why::NoItemNamed),
        ("-createhero", Why::NoHeroNamed),
        ("-createhero nobody", Why::UnknownHero("nobody".to_string())),
        ("-createhero 0 foe", Why::NotAllyOrEnemy("foe".to_string())),
        ("-createhero 0", Why::NeedsCursor(CursorUse::CreateHero)),
        ("-teleport", Why::NeedsCursor(CursorUse::Teleport)),
        ("-killcreeps rad", Why::NotCreepSide("rad".to_string())),
        ("dota_ability_debug 2", Why::NotOnOff("2".to_string())),
        ("", Why::Empty),
    ] {
        assert_eq!(parse(line), Err(why), "{line:?}");
    }
}

#[test]
fn a_part_in_hand_comes_off_what_the_shop_asks() {
    use crate::shop::{price_for, whole_price};
    let parts = [ItemId::BOOTS, ItemId::GLOVES, ItemId::BELT];
    let price = |item| whole_price(item).expect("sold");
    let built: i32 = parts.iter().map(|part| price(*part)).sum();
    assert_eq!(
        price_for(ItemId::POWER_TREADS, &[], None),
        built,
        "with nothing in hand the parts are asked for"
    );
    assert_eq!(
        price_for(ItemId::POWER_TREADS, &[ItemId::BOOTS], None),
        built - price(ItemId::BOOTS),
        "the boots already worn are not asked for twice"
    );
    assert_eq!(
        price_for(ItemId::BOOTS, &[ItemId::BOOTS], None),
        price(ItemId::BOOTS),
        "but a second of what is bought whole costs the whole of it"
    );
    assert_eq!(
        price_for(ItemId::POWER_TREADS, &[ItemId::POWER_TREADS], None),
        built,
        "and a second built one is built out of fresh parts"
    );
}

/// A hero body with every field named.
pub(crate) fn a_unit() -> UnitView {
    UnitView {
        activity: Default::default(),
        objective_ready: None,
        deny: None,
        barriers: Vec::new(),
        id: EntityId {
            idx: 3,
            generation: 1,
        },
        kind: UnitKind::Hero,
        team: Team::Radiant,
        pos: Vec2 {
            x: Fixed::from_int(5000),
            y: Fixed::from_int(5000),
        },
        facing: Angle::default(),
        hp: 600,
        max_hp: 620,
        mana: 300,
        max_mana: 300,
        move_speed: Fixed::from_int(300),
        attack_damage: 55,
        attack_damage_min: 55,
        attack_damage_max: 55,
        hp_regen: Fixed::ZERO,
        mana_regen: Fixed::ZERO,
        town_portal: None,
        neutral_creep: None,
        cast: None,
        queue: Vec::new(),
        status_resist: Fixed::ZERO,
        evasion: Fixed::ZERO,
        hit_health: None,
        vision_grant: None,
        cast_rates: None,
        gathering: None,
        lit_for: None,
        forced: None,
        channel: None,
        creep_tier: None,
        action_phase: None,
        seen_by: None,
        attack_range: Fixed::from_int(600),
        attack_time: 1700,
        attack_point: 500,
        attack_speed: 100,
        attack_speed_fraction: 0,
        ability_layout_epoch: 0,
        active_item: None,
        armor: Fixed::from_int(3),
        magic_resist: Fixed::from_ratio(25, 100),
        collision: Fixed::from_int(27),
        bound: Fixed::from_int(24),
        vision_radius: Some(Fixed::from_int(1800)),
        true_sight_radius: Some(Fixed::ZERO),
        statuses: StatusFlags::default(),
        attributes: Attributes::ZERO,
        primary: None,
        hero: Some(HeroId::PUDGE),
        owner: Some(SlotId(0)),
        level: 4,
        abilities: Vec::new(),
        items: vec![None; 9],
        effects: Vec::new(),
        controllable_by: None,
        is_illusion: false,
        model_team_override: None,
        neutral: None,
        control_host: None,
        template: None,
        summoned_by: None,
    }
}

#[test]
fn a_press_means_what_its_slot_and_its_state_settle() {
    // Nothing here looks at cooldown, mana or points: the server is what
    // turns a press down, and it has to be reached to do it.
    let me = EntityId {
        idx: 3,
        generation: 1,
    };
    let own = Some(Some(Aim::Own));
    let point = Some(Some(Aim::Point));
    let unit = Some(Some(Aim::Unit));
    let (q, e, salve) = (Slot::Ability(0), Slot::Ability(2), Slot::Item(0));
    let cast = Press::Send(order_for(q, Target::None));
    let drink = |target| Press::Send(order_for(salve, target));
    let learn = Press::Send(Order::Learn {
        slot: AbilitySlot(2),
    });
    let cases = [
        // What needs no aim goes at once; a passive is nothing to press.
        (q, false, own, None, cast),
        (q, false, Some(None), None, Press::Nothing),
        (salve, false, Some(None), None, Press::Nothing),
        // What is aimed waits for a click.
        (q, false, point, None, Press::Aim(q)),
        // Control levels an ability, and is nothing to an item.
        (e, true, point, None, learn),
        (salve, true, own, None, drink(Target::None)),
        // Empty slots and items that cannot be used arrive without an aim.
        (q, false, None, None, Press::Nothing),
        (Slot::Item(7), false, None, None, Press::Nothing),
        (Slot::Item(11), false, None, None, Press::Nothing),
        // A salve is taken up, and a second press drinks it; what is aimed
        // at the ground has no such shortcut.
        (salve, false, unit, None, Press::Aim(salve)),
        (salve, false, unit, Some(salve), drink(Target::Unit(me))),
        (salve, false, point, Some(salve), Press::Aim(salve)),
    ];
    for (case, (slot, ctrl, held, aiming, expected)) in cases.into_iter().enumerate() {
        let pressed = decide(slot, ctrl, held, aiming, Some(me));
        assert_eq!(pressed, expected, "case {case}");
    }
}

/// An ability slot with the numbers given.
fn an_ability(level: u8, cooldown: u32, mana_cost: i32, passive: bool, on: bool) -> AbilityView {
    AbilityView {
        alternate_action: None,
        enabled: None,
        visible: true,
        id: AbilityId::MEAT_HOOK,
        level: Some(level),
        max_level: 4,
        cooldown_left: cooldown,
        mana_cost: Some(mana_cost),
        range: Some(600),
        aim: Aim::Unit,
        passive,
        on,
        learnable: Some(false),
        charges: 0,
        charge_restore_left: 0,
        courier_role: None,
    }
}

#[test]
fn what_keeps_an_ability_from_working_is_told_apart_from_what_it_is() {
    let ready = ability_look(Some(&an_ability(1, 0, 50, false, false)), 100);
    assert!(ready.filled && ready.learned && ready.usable, "ready");
    assert!(!ready.passive && !ready.toggled);

    let unlearned = ability_look(Some(&an_ability(0, 0, 50, false, false)), 100);
    assert!(unlearned.filled, "it is still in the slot");
    assert!(!unlearned.learned, "with no points in it");
    assert!(!unlearned.usable, "which is also why it cannot be used");

    let waiting = ability_look(Some(&an_ability(1, 45, 50, false, false)), 100);
    assert!(waiting.learned, "learned all the same");
    assert!(!waiting.usable);
    assert_eq!(waiting.cooldown_left, 45, "and the wait is worth showing");

    let poor = ability_look(Some(&an_ability(1, 0, 50, false, false)), 20);
    assert!(poor.learned && !poor.usable, "mana keeps it from working");
    assert_eq!(poor.cooldown_left, 0, "with nothing on the clock");

    let idle = ability_look(Some(&an_ability(1, 0, 0, true, false)), 100);
    assert!(idle.passive && !idle.usable, "a passive is never used");

    let running = ability_look(Some(&an_ability(1, 0, 0, false, true)), 100);
    assert!(running.toggled, "a toggle that is on says so");

    assert_eq!(
        ability_look(None, 100),
        Look::default(),
        "a slot this one does not carry is empty"
    );
}

/// An item view with the numbers given.
fn an_item(charges: Option<u8>, cooldown: u32, mana_cost: i32, aim: Option<Aim>) -> ItemView {
    ItemView {
        alternate_action: None,
        expires_in: None,
        level: 1,
        id: ItemId::BOOTS,
        charges,
        cooldown_left: cooldown,
        mute_left: 0,
        mode: None,
        mana_cost,
        range: 0,
        aim,
        owner: SlotId(0),
        selling: Some(false),
        dispenser: None,
        locked: Some(false),
        disassembly: None,
        rune: None,
        sell_price: None,
    }
}

#[test]
fn an_item_with_no_charges_at_all_is_not_an_empty_one() {
    let boots = an_item(None, 0, 0, None);
    let worn = item_look(Some(&boots), 0, 0);
    assert!(worn.filled && worn.passive, "boots are worn, not used");
    assert!(!worn.usable, "and pressing them does nothing");

    let stick = an_item(Some(0), 0, 0, Some(Aim::Own));
    assert!(
        !item_look(Some(&stick), 0, 0).usable,
        "an empty stack cannot be spent"
    );
    let charged = an_item(Some(3), 0, 0, Some(Aim::Own));
    assert!(
        item_look(Some(&charged), 0, 0).usable,
        "one with charges can"
    );
    assert!(
        !item_look(Some(&charged), 7, 0).usable,
        "the same stack in the backpack cannot"
    );

    let dear = an_item(None, 0, 75, Some(Aim::Own));
    assert!(!item_look(Some(&dear), 0, 50).usable, "mana is short");
    assert!(item_look(Some(&dear), 0, 75).usable, "and now it is not");

    let waiting = an_item(None, 30, 0, Some(Aim::Own));
    let look = item_look(Some(&waiting), 0, 0);
    assert!(
        !look.usable && look.cooldown_left == 30,
        "still on the clock"
    );

    assert_eq!(item_look(None, 0, 0), Look::default(), "an empty slot");
}

#[test]
fn an_item_draws_the_longer_of_its_active_cooldown_and_backpack_inactivity() {
    let mut item = an_item(None, 0, 0, Some(Aim::Own));
    item.mute_left = 180;
    let inactive = item_look(Some(&item), 0, 0);
    assert!(
        !inactive.usable,
        "backpack inactivity prevents using the item"
    );
    assert_eq!(inactive.cooldown_left, 180, "inactivity must be shown");

    item.cooldown_left = 300;
    assert_eq!(
        item_look(Some(&item), 0, 0).cooldown_left,
        300,
        "a longer active cooldown must not be hidden by inactivity"
    );
    item.cooldown_left = 30;
    assert_eq!(
        item_look(Some(&item), 0, 0).cooldown_left,
        180,
        "a shorter active cooldown must not hide inactivity"
    );

    item.cooldown_left = 0;
    item.mute_left = 0;
    assert!(item_look(Some(&item), 0, 0).usable, "both waits are over");
}

#[test]
fn a_second_reach_for_the_same_thing_makes_a_pair() {
    let hero = Tap::Hero;
    let (again, kept) = tap_again(None, hero);
    assert!(!again, "the first press is only a press");
    assert!(kept.is_some(), "and it is remembered for a moment");

    let (again, kept) = tap_again(kept, hero);
    assert!(again, "the second makes the pair");
    assert!(
        kept.is_none(),
        "which is spent: a third press starts over rather than pairing again"
    );

    let (again, kept) = tap_again(kept, hero);
    assert!(!again, "so the third is a single press");
    let (again, _) = tap_again(kept, Tap::Courier);
    assert!(!again, "and reaching for something else never pairs");

    let unit = |idx| Tap::Unit(EntityId { idx, generation: 1 });
    let (_, kept) = tap_again(None, unit(4));
    let (again, _) = tap_again(kept, unit(5));
    assert!(!again, "two units clicked in turn are two picks");
}

/// A seat with every field named.
fn a_player() -> PlayerView {
    PlayerView {
        slot: SlotId(0),
        team: Team::Radiant,
        hero: HeroId::PUDGE,
        unit: None,
        level: 1,
        xp: 0,
        gold: Some(600),
        stash: Some(vec![None; 6]),
        kit: None,
        kills: 0,
        deaths: 0,
        assists: 0,
        respawn_left: 0,
        creep_score: Some(bota_proto::CreepScore {
            last_hits: 0,
            denies: 0,
        }),
        seen_at: Some(0),
        backpack: None,
        bought_back_at: None,
        buyback: None,
        upgrades: None,
        scepter_active: None,
        current_net_worth: None,
        courier_bag: None,
        courier_respawn_left: None,
        reliable_gold: None,
        abandoned: false,
        death_cost: None,
        death_time: None,
    }
}

#[test]
fn a_click_takes_the_ground_item_nearest_the_cursor_and_only_within_reach() {
    let handle = |idx: u32| EntityId { idx, generation: 1 };
    let lying_at = |idx: u32, x: i32, y: i32| bota_proto::LootView {
        level: 1,
        id: handle(idx),
        pos: Vec2::from_ints(x, y),
        item: ItemId::BOOTS,
        charges: None,
        seen_by: None,
    };
    let app = an_app_seeing_loot(vec![lying_at(21, 1000, 1000), lying_at(22, 1040, 1000)]);
    let taken = |at| app.loot_at(at).map(|l| l.id);
    assert_eq!(
        taken((1010.0, 1000.0)),
        Some(handle(21)),
        "the nearer of the two"
    );
    assert_eq!(
        taken((1044.0, 1000.0)),
        Some(handle(22)),
        "and the nearer from the other side"
    );
    assert_eq!(
        taken((5000.0, 5000.0)),
        None,
        "far from both, the click is for the ground"
    );
}

/// A match of seat 0 whose first view holds this loot.
fn an_app_seeing_loot(loot: Vec<bota_proto::LootView>) -> App {
    let mut app = a_silent_app();
    app.my_slot = Some(SlotId(0));
    app.handle(a_match_start());
    let ours = owned(1, UnitKind::Hero, Some(SlotId(0)));
    let us = ours.id;
    let bota_proto::ServerMsg::Snapshot { mut view } =
        snapshot_of(10, vec![ours], vec![a_seat(SlotId(0), Some(us))])
    else {
        panic!("a snapshot");
    };
    view.loot = loot;
    app.handle(bota_proto::ServerMsg::Snapshot { view });
    app
}

/// A view of the whole map lists what no side may see; a click takes, and a front end rings,
/// only what the viewing side sees of it.
#[test]
fn a_smart_click_takes_only_the_ground_items_the_viewing_side_sees() {
    let handle = |idx: u32| EntityId { idx, generation: 1 };
    let lying = |idx: u32, seen: bota_proto::SeenBy| bota_proto::LootView {
        level: 1,
        id: handle(idx),
        pos: Vec2::from_ints(1000, 1000),
        item: ItemId::BOOTS,
        charges: None,
        seen_by: Some(seen),
    };
    let app = an_app_seeing_loot(vec![
        lying(
            21,
            bota_proto::SeenBy {
                radiant: false,
                dire: true,
            },
        ),
        lying(
            22,
            bota_proto::SeenBy {
                radiant: true,
                dire: false,
            },
        ),
    ]);
    let taken = app.lying_at((1000.0, 1000.0)).map(|l| l.id);
    assert_eq!(
        taken,
        Some(handle(22)),
        "the one Radiant sees, not the one only Dire does"
    );
    assert_eq!(
        app.loot_at((1000.0, 1000.0)).map(|l| l.id),
        Some(handle(22)),
        "and an item's name is no more told than it is taken"
    );
}

/// A tick holding these units and these seats.
fn a_tick(tick: u32, units: Vec<UnitView>, players: Vec<PlayerView>) -> WorldView {
    WorldView {
        tick,
        units,
        players,
        ..Default::default()
    }
}

/// A seat with the body it stands in, or none while it is down.
fn a_seat(slot: SlotId, unit: Option<EntityId>) -> PlayerView {
    let mut seat = a_player();
    seat.slot = slot;
    seat.unit = unit;
    seat
}

/// A unit of one kind belonging to one seat.
fn owned(idx: u32, kind: UnitKind, slot: Option<SlotId>) -> UnitView {
    let mut body = a_unit();
    body.id = EntityId { idx, generation: 1 };
    body.kind = kind;
    body.owner = slot;
    body
}

#[test]
fn a_seat_is_picked_by_the_body_it_last_stood_in() {
    let mut app = a_started_app();
    let first = owned(1, UnitKind::Hero, Some(SlotId(0)));
    let id = first.id;
    app.handle(snapshot_of(
        10,
        vec![first],
        vec![a_seat(SlotId(0), Some(id))],
    ));
    app.handle(snapshot_of(60, Vec::new(), vec![a_seat(SlotId(0), None)]));
    assert_eq!(
        app.body_of(SlotId(0)),
        Some(id),
        "the fallen body is the handle"
    );
    assert_eq!(
        app.body_of(SlotId(1)),
        None,
        "nothing is known of another seat"
    );
    let (held, stale) = app.known(id).expect("it is remembered");
    assert_eq!((held.id, stale), (id, 50), "as it was, fifty ticks ago");

    let again = owned(2, UnitKind::Hero, Some(SlotId(0)));
    let fresh = again.id;
    app.handle(snapshot_of(
        600,
        vec![again],
        vec![a_seat(SlotId(0), Some(fresh))],
    ));
    app.handle(snapshot_of(601, Vec::new(), vec![a_seat(SlotId(0), None)]));
    assert_eq!(
        app.body_of(SlotId(0)),
        Some(fresh),
        "the seat answers with the body it stood in last"
    );
}

/// A hostile stream shows one seat a thousand heroes, then none of them:
/// the client remembers one body for the seat, not a thousand (it kept every
/// one, and a stream rotating seats and kinds grew it without bound).
#[test]
fn a_seat_shown_many_bodies_then_none_is_remembered_by_one() {
    let mut app = a_started_app();
    let bodies: Vec<UnitView> = (1..=1000)
        .map(|idx| owned(idx, UnitKind::Hero, Some(SlotId(0))))
        .collect();
    let ids: Vec<EntityId> = bodies.iter().map(|body| body.id).collect();
    app.handle(snapshot_of(10, bodies, vec![a_seat(SlotId(0), None)]));
    app.handle(snapshot_of(2000, Vec::new(), vec![a_seat(SlotId(0), None)]));
    assert!(!app.lost, "the stream holds");
    let remembered = ids.iter().filter(|id| app.known(**id).is_some()).count();
    assert_eq!(remembered, 1, "one body for the seat");
}

/// A unit owned by a seat the match does not have breaks the stream.
#[test]
fn a_unit_owned_by_a_seat_outside_the_match_breaks_the_stream() {
    let mut app = a_started_app();
    let stray = owned(1, UnitKind::Hero, Some(SlotId(7)));
    app.handle(snapshot_of(10, vec![stray], vec![a_seat(SlotId(0), None)]));
    assert!(app.lost, "the client stops listening");
}

/// Teleports are a seat's one channel each: a stream telling one seat's many
/// breaks, as a front end draws and sounds every one each frame against
/// every other.
#[test]
fn a_seat_told_teleporting_twice_breaks_the_stream() {
    let mut app = a_started_app();
    let teleport = bota_proto::TeleportView {
        slot: SlotId(0),
        team: Team::Radiant,
        building: EntityId {
            idx: 9,
            generation: 1,
        },
        destination: Vec2::ZERO,
        ticks_left: 30,
        ticks_total: 90,
    };
    let mut view = a_tick(10, Vec::new(), vec![a_seat(SlotId(0), None)]);
    view.teleports = vec![teleport; 2];
    app.handle(bota_proto::ServerMsg::Snapshot { view });
    assert!(app.lost, "the client stops listening");
}

/// A view's numbers at their extremes are checked and shown without
/// overflowing: an attack point of u32::MAX milliseconds under a swing, and
/// a last hit by an attacker of i32::MAX damage.
#[test]
fn a_view_of_extreme_numbers_is_taken_in_without_overflow() {
    let mut app = a_started_app();
    let mut striker = owned(1, UnitKind::CreepMelee, None);
    striker.attack_point = u32::MAX;
    striker.attack_damage_min = i32::MAX;
    striker.attack_damage = i32::MAX;
    striker.attack_damage_max = i32::MAX;
    let target = owned(2, UnitKind::CreepMelee, None);
    let mut view = a_tick(
        10,
        vec![striker.clone(), target.clone()],
        vec![a_seat(SlotId(0), None)],
    );
    view.aggro = vec![bota_proto::AggroView {
        unit: striker.id,
        target: Some(target.id),
        swing: Some(bota_proto::SwingView {
            target: target.id,
            strike_in: u32::MAX,
        }),
        returning: false,
        held_for: Some(0),
        draw_wait: Some(0),
        engaged: false,
        aggressive: false,
        chasing: false,
    }];
    app.handle(bota_proto::ServerMsg::Snapshot { view });
    assert!(app.lost, "a swing that far out is refused, not overflowed");
    let hit = crate::next_hit_raised(&striker, &target, Fixed::ZERO, i32::MAX);
    assert!(hit.least <= hit.most);
}

/// A lobby a server tells is checked before the lobby screen keeps it: more
/// rows than a match has seats, or a name longer than a server shows, breaks
/// the stream and is not kept.
#[test]
fn a_lobby_past_its_bounds_breaks_the_stream_and_is_not_kept() {
    let row = |slot: u8, name: String| bota_proto::LobbySlot {
        slot: SlotId(slot),
        team: Team::Radiant,
        name,
        role: None,
        hero: None,
        ready: false,
    };
    let state = |slots| bota_proto::ServerMsg::LobbyState {
        slots,
        same_heroes: true,
        pick: bota_proto::PickPhase::Waiting,
        heroes: Vec::new(),
        catalogue: bota_core::Catalogue::FULL.prefix(),
    };
    let crowded = (0..=crate::MAX_SEATS as u8)
        .map(|slot| row(slot, "seat".to_owned()))
        .collect();
    let long = vec![row(
        0,
        "n".repeat(bota_core::rules::MAX_SHOWN_NAME_BYTES + 1),
    )];
    for slots in [crowded, long] {
        let mut app = a_silent_app();
        app.handle(state(slots));
        assert!(app.lost, "the client stops listening");
        assert!(app.lobby.slots.is_empty() && app.identities.is_empty());
    }
}

/// The heroes a lobby offers are a pool of the heroes there are: a server that names more is
/// refused before the lobby screen keeps (and walks, every frame) a list of its making.
#[test]
fn a_lobby_offering_more_heroes_than_there_are_breaks_the_stream() {
    let state = |heroes| bota_proto::ServerMsg::LobbyState {
        slots: Vec::new(),
        same_heroes: true,
        pick: bota_proto::PickPhase::Waiting,
        heroes,
        catalogue: bota_core::Catalogue::FULL.prefix(),
    };
    let every: Vec<HeroId> = (0..bota_core::HEROES.len() as u16).map(HeroId).collect();
    let mut app = a_silent_app();
    app.handle(state(every.clone()));
    assert!(!app.lost, "every hero there is is a pool");
    assert_eq!(app.lobby.heroes, every);
    let mut app = a_silent_app();
    app.handle(state(vec![HeroId::PUDGE; bota_core::HEROES.len() + 1]));
    assert!(app.lost, "the client stops listening");
    assert!(app.lobby.heroes.is_empty());
}

/// A unit told to see farther than any unit of the game can lights no more than the farthest
/// sight there is: a view of thousands of such units cannot make the fog take for ever. The
/// base blockers light their own cells whatever the view holds, so only the cells the unit adds
/// to those are measured.
#[test]
fn a_unit_told_to_see_past_the_farthest_sight_there_is_lights_no_farther() {
    use bota_core::{CellGrid, rules};
    let cells = rules::GRID_CELLS * rules::GRID_CELLS;
    let bota_proto::ServerMsg::MatchStart { mut info } = a_match_start() else {
        unreachable!("a match start");
    };
    info.terrain_cells = rules::GRID_CELLS as u32;
    info.terrain_rle = vec![
        (u16::MAX, 0x80),
        ((cells - usize::from(u16::MAX)) as u16, 0x80),
    ];
    let statics = crate::MatchStatic::new(&info).expect("an open map");
    let ground = crate::SightGround::lay(&statics, None).expect("the sight rule's grid");
    let centre = (rules::GRID_CELLS / 2, rules::GRID_CELLS / 2);
    let mut unit = a_unit();
    unit.pos = CellGrid::cell_center(centre);
    unit.vision_radius = Some(Fixed::MAX);
    let mut lit = vec![false; cells];
    let mut lit_without_the_unit = vec![false; cells];
    ground.lit(&a_tick(1, vec![unit], Vec::new()), Team::Radiant, &mut lit);
    ground.lit(
        &a_tick(1, Vec::new(), Vec::new()),
        Team::Radiant,
        &mut lit_without_the_unit,
    );
    let reach = (bota_core::MAX_VISION / rules::GRID_CELL_SIZE + 1) as usize;
    let farthest = lit
        .iter()
        .enumerate()
        .filter(|(at, lit)| **lit && !lit_without_the_unit[*at])
        .map(|(at, _)| {
            let (x, y) = (at % rules::GRID_CELLS, at / rules::GRID_CELLS);
            x.abs_diff(centre.0).max(y.abs_diff(centre.1))
        })
        .max();
    assert!(farthest.is_some(), "the unit sees");
    assert!(
        farthest <= Some(reach),
        "a cell {farthest:?} cells away is lit, past the farthest sight's {reach}"
    );
}

fn snapshot_of(tick: u32, units: Vec<UnitView>, players: Vec<PlayerView>) -> bota_proto::ServerMsg {
    bota_proto::ServerMsg::Snapshot {
        view: a_tick(tick, units, players),
    }
}

/// An app watching a replay of a match on an open 128-cell map with these
/// fountains, a seat for one.
fn a_started_app() -> App {
    let mut app = a_silent_app();
    app.my_slot = Some(SlotId(0));
    app.handle(a_match_start());
    app
}

#[test]
fn wire_v2_shared_control_uses_the_selected_ally_for_purchases() {
    use bota_proto::ServerMsg;

    let mut app = a_silent_app();
    app.my_slot = Some(SlotId(0));
    let ServerMsg::MatchStart { mut info } = a_match_start() else {
        unreachable!();
    };
    info.picks.push(bota_proto::Pick {
        slot: SlotId(1),
        team: Team::Radiant,
        hero: HeroId::PUDGE,
    });
    app.handle(ServerMsg::MatchStart { info });
    let own = owned(1, UnitKind::Hero, Some(SlotId(0)));
    let own_id = own.id;
    let mut ally = owned(2, UnitKind::Hero, Some(SlotId(1)));
    let ally_id = ally.id;
    ally.controllable_by = Some(1);
    let mut abandoned = a_seat(SlotId(1), Some(ally_id));
    abandoned.abandoned = true;
    app.handle(snapshot_of(
        1,
        vec![own, ally],
        vec![a_seat(SlotId(0), Some(own_id)), abandoned],
    ));
    assert!(!app.lost);
    app.choose(Some(ally_id), false);
    assert_eq!(app.ordering_unit(), Some(ally_id));
    assert_eq!(app.buyer_slot(), Some(SlotId(1)));
}

/// The start of that match.
fn a_match_start() -> bota_proto::ServerMsg {
    bota_proto::ServerMsg::MatchStart {
        info: bota_proto::MatchInfo {
            match_id: 1,
            map: bota_proto::MapId(0),
            tick_rate: 30,
            trees: Vec::new(),
            terrain_cells: 128,
            terrain_rle: vec![(16384, 0x80)],
            opaque_cells: Vec::new(),
            mode: bota_proto::TickMode::Lockstep,
            picks: vec![bota_proto::Pick {
                slot: SlotId(0),
                team: Team::Radiant,
                hero: HeroId::PUDGE,
            }],
            shop: Vec::new(),
            fountains: [Vec2::ZERO; 2],
            secret_shops: Vec::new(),
            neutral_items: false,
            cheats: false,
            catalogue: bota_core::Catalogue::FULL.prefix(),
            rules: bota_proto::MatchRules {
                pregame_ticks: 0,
                shop_range: 0,
                objectives: bota_proto::ObjectiveSet::NONE,
                runes: bota_proto::RuneSet::NONE,
                universal_shop: false,
                ..bota_core::rules_for(bota_proto::MapId(0), bota_proto::RulePreset::Default)
            },
        },
    }
}

#[test]
fn items_chosen_in_the_tactical_phase_are_bought_one_a_tick_once_the_match_begins() {
    use crate::ui::intent::Intent;
    let mut app = a_silent_app();
    app.my_slot = Some(SlotId(0));
    app.handle(bota_proto::ServerMsg::LobbyState {
        slots: vec![bota_proto::LobbySlot {
            slot: SlotId(0),
            team: Team::Radiant,
            name: "me".to_string(),
            role: Some(bota_proto::Role::Player),
            hero: Some(HeroId::PUDGE),
            ready: true,
        }],
        same_heroes: true,
        pick: bota_proto::PickPhase::Tactical { left_ms: 20_000 },
        heroes: Vec::new(),
        catalogue: bota_core::Catalogue::FULL.prefix(),
    });
    assert!(app.in_tactical_phase());
    app.act(Intent::Buy(ItemId::MANGO.0));
    app.act(Intent::Buy(ItemId::CLARITY.0));
    app.act(Intent::Buy(ItemId::BUTTERFLY.0));
    assert_eq!(
        app.queued_buys,
        vec![ItemId::MANGO.0, ItemId::CLARITY.0],
        "what the starting gold cannot pay is refused, not queued"
    );
    assert!(app.reject.is_some());
    assert!(app.gold_after_queue() < bota_core::rules::STARTING_GOLD);
    app.handle(a_match_start());
    let sent = |app: &App| app.shown_orders.last().map(|shown| shown.order);
    app.handle(snapshot_of(1, Vec::new(), vec![a_seat(SlotId(0), None)]));
    assert_eq!(
        sent(&app),
        Some(Order::Buy {
            item: ItemId::MANGO
        })
    );
    app.handle(snapshot_of(2, Vec::new(), vec![a_seat(SlotId(0), None)]));
    assert_eq!(
        sent(&app),
        Some(Order::Buy {
            item: ItemId::CLARITY
        })
    );
    assert!(app.queued_buys.is_empty());
}

#[test]
fn a_channel_that_wants_hold_or_stop_keeps_the_last_order_back_until_it_ends() {
    use crate::ui::intent::Intent;
    let channelling = |app: &mut App, tick: u32, on: bool| {
        let mut hero = owned(1, UnitKind::Hero, Some(SlotId(0)));
        if on {
            hero.statuses.bits |= StatusFlags::CHANNELLING;
        }
        let id = hero.id;
        app.handle(snapshot_of(
            tick,
            vec![hero],
            vec![a_seat(SlotId(0), Some(id))],
        ));
    };
    let sent = |app: &App| app.shown_orders.last().map(|shown| shown.order);
    let walk = |x: f32| Order::Move {
        target: Target::Pos(Vec2::from_ints(x as i32, 0)),
    };
    for (stops, held) in [
        (ChannelStops::default(), false),
        (
            ChannelStops {
                teleport: false,
                channels: true,
            },
            true,
        ),
    ] {
        let mut app = a_started_app();
        app.channel_stops = stops;
        channelling(&mut app, 10, true);
        app.act(Intent::MoveTo((100.0, 0.0)));
        app.act(Intent::MoveTo((200.0, 0.0)));
        assert_eq!(sent(&app), (!held).then(|| walk(200.0)), "{stops:?}");
        if !held {
            continue;
        }
        channelling(&mut app, 11, false);
        assert_eq!(
            sent(&app),
            Some(walk(200.0)),
            "only the last one is carried out"
        );
        // A stop is never kept back, and takes the kept order with it.
        channelling(&mut app, 12, true);
        app.act(Intent::MoveTo((300.0, 0.0)));
        app.act(Intent::Stop);
        assert_eq!(
            sent(&app),
            Some(Order::Move {
                target: Target::None
            })
        );
        channelling(&mut app, 13, false);
        assert_eq!(
            sent(&app),
            Some(Order::Move {
                target: Target::None
            }),
            "the move given before the stop is gone"
        );
    }
}

/// Dota keeps the two "Require Hold/Stop" settings apart: a Town Portal's
/// channel holds orders back by the teleport one alone, any other channel by
/// the other.
#[test]
fn a_teleport_holds_orders_back_by_its_own_option_alone() {
    use crate::ui::intent::Intent;
    let teleporting = |app: &mut App| {
        let mut hero = owned(1, UnitKind::Hero, Some(SlotId(0)));
        hero.statuses.bits |= StatusFlags::CHANNELLING;
        let id = hero.id;
        let mut view = a_tick(10, vec![hero], vec![a_seat(SlotId(0), Some(id))]);
        view.teleports = vec![bota_proto::TeleportView {
            slot: SlotId(0),
            team: Team::Radiant,
            building: EntityId {
                idx: 9,
                generation: 1,
            },
            destination: Vec2::ZERO,
            ticks_left: 30,
            ticks_total: 90,
        }];
        app.handle(bota_proto::ServerMsg::Snapshot { view });
        assert!(!app.lost, "the stream holds");
    };
    let walk = Order::Move {
        target: Target::Pos(Vec2::from_ints(100, 0)),
    };
    for (teleport, channels, held) in [(true, false, true), (false, true, false)] {
        let mut app = a_started_app();
        app.channel_stops = ChannelStops { teleport, channels };
        teleporting(&mut app);
        app.act(Intent::MoveTo((100.0, 0.0)));
        assert_eq!(
            app.shown_orders.last().map(|shown| shown.order),
            (!held).then_some(walk),
            "teleport option {teleport}, channels option {channels}"
        );
    }
}

/// One's hero channelling a Twin Gate's warp, as the view tells it at `tick`, beside the gate it
/// warps through; a Phase Boots in its first slot.
fn warping_beside_a_gate(tick: u32, channelling: bool) -> bota_proto::ServerMsg {
    let mut hero = owned(1, UnitKind::Hero, Some(SlotId(0)));
    if channelling {
        hero.statuses.bits |= StatusFlags::CHANNELLING;
        hero.channel = Some(bota_proto::ChannelView {
            ability: bota_proto::AbilityId::TWIN_GATE_WARP,
            elapsed: 0,
        });
    }
    hero.items[0] = Some(ItemView {
        id: ItemId::PHASE_BOOTS,
        ..an_item(None, 0, 0, Some(bota_proto::Aim::Own))
    });
    let mut gate = owned(2, UnitKind::TwinGate, None);
    gate.team = Team::Neutral;
    let id = hero.id;
    snapshot_of(tick, vec![hero, gate], vec![a_seat(SlotId(0), Some(id))])
}

fn a_gate() -> EntityId {
    EntityId {
        idx: 2,
        generation: 1,
    }
}

/// Dota files the Twin Gates under its teleports (7.37's Teleport Classification; Liquipedia's
/// Game Settings, "Teleports Require Hold/Stop to Cancel": Teleport Scrolls, Boots of Travel,
/// Twin Gates, Fiend's Gate): one's hero channelling a warp keeps orders back by the teleport
/// option alone. The view tells the channel, so a client that joined mid-warp and never saw it
/// cast knows it as well.
#[test]
fn a_warp_the_client_never_saw_cast_holds_orders_back_by_the_teleport_option_alone() {
    use crate::ui::intent::Intent;
    let walk = Order::Move {
        target: Target::Pos(Vec2::from_ints(100, 0)),
    };
    for (teleport, channels, held) in [
        (true, false, true),
        (false, true, false),
        (true, true, true),
        (false, false, false),
    ] {
        let mut app = a_started_app();
        app.channel_stops = ChannelStops { teleport, channels };
        app.handle(warping_beside_a_gate(10, true));
        assert!(!app.lost, "the stream holds");
        app.act(Intent::MoveTo((100.0, 0.0)));
        assert_eq!(
            app.shown_orders.last().map(|shown| shown.order),
            (!held).then_some(walk),
            "teleport option {teleport}, channels option {channels}"
        );
    }
}

/// A cast or a use that leaves the channel be, made mid-warp, does not turn the warp into another
/// kind of channel: a walk given after it is still kept back by the teleport option.
#[test]
fn a_channel_safe_cast_or_use_mid_warp_leaves_orders_held_by_the_teleport_option() {
    use crate::ui::intent::Intent;
    let hero = owned(1, UnitKind::Hero, Some(SlotId(0))).id;
    for event in [
        EventKind::ItemUsed {
            caster: Some(hero),
            item: ItemId::PHASE_BOOTS,
            at: None,
            target: None,
        },
        EventKind::AbilityCast {
            caster: hero,
            ability: bota_proto::AbilityId::ROT,
            point: None,
            target: None,
            facing: None,
            level: None,
            audience: None,
        },
    ] {
        let mut app = a_started_app();
        app.channel_stops = ChannelStops {
            teleport: true,
            channels: false,
        };
        app.handle(warping_beside_a_gate(10, true));
        app.handle(bota_proto::ServerMsg::Events {
            tick: 10,
            events: vec![
                EventKind::AbilityCast {
                    caster: hero,
                    ability: bota_proto::AbilityId::TWIN_GATE_WARP,
                    point: None,
                    target: None,
                    facing: None,
                    level: None,
                    audience: None,
                },
                event.clone(),
            ],
        });
        assert!(!app.lost, "the stream holds");
        app.act(Intent::MoveTo((100.0, 0.0)));
        assert_eq!(app.shown_orders.last(), None, "after {event:?}");
    }
}

/// A second click on the gate mid-warp is what the warp goes on through untouched (Dota's
/// DOTA_ABILITY_BEHAVIOR_DONT_CANCEL_CHANNEL): it is sent, not kept back, and leaves the walk kept
/// back before it the one carried out once the hero has arrived.
#[test]
fn a_second_click_on_the_gate_mid_warp_is_sent_through_and_never_replayed() {
    use crate::ui::intent::Intent;
    let mut app = a_started_app();
    app.channel_stops = ChannelStops {
        teleport: true,
        channels: false,
    };
    app.handle(warping_beside_a_gate(10, true));
    app.handle(bota_proto::ServerMsg::Events {
        tick: 10,
        events: vec![EventKind::AbilityCast {
            caster: owned(1, UnitKind::Hero, Some(SlotId(0))).id,
            ability: bota_proto::AbilityId::TWIN_GATE_WARP,
            point: None,
            target: None,
            facing: None,
            level: None,
            audience: None,
        }],
    });
    app.act(Intent::MoveTo((100.0, 0.0)));
    assert_eq!(app.shown_orders.last(), None, "the walk waits");
    let click = Order::Attack {
        target: Target::Unit(a_gate()),
    };
    app.act(Intent::Smart {
        at: (0.0, 0.0),
        unit: Some(a_gate()),
    });
    assert_eq!(
        app.shown_orders.last().map(|shown| shown.order),
        Some(click),
        "the click goes to the server, which leaves the warp be"
    );
    app.handle(warping_beside_a_gate(11, false));
    assert!(!app.lost, "the stream holds");
    assert_eq!(
        app.shown_orders.last().map(|shown| shown.order),
        Some(Order::Move {
            target: Target::Pos(Vec2::from_ints(100, 0)),
        }),
        "the walk is carried out on arrival, the click is not replayed"
    );
}

/// An immediate use breaks a channel it does not ignore, as the server has it: "Require Stop" keeps
/// a Bottle back while a channel runs, and lets the Phase Boots, which ignore it, go through.
#[test]
fn a_channel_that_wants_stop_keeps_back_an_immediate_use_it_does_not_ignore() {
    use crate::ui::intent::Intent;
    use crate::ui::slots::Slot;
    let mut app = a_started_app();
    app.channel_stops = ChannelStops {
        teleport: false,
        channels: true,
    };
    let mut hero = owned(1, UnitKind::Hero, Some(SlotId(0)));
    hero.statuses.bits |= StatusFlags::CHANNELLING;
    let held = |id| {
        Some(ItemView {
            id,
            ..an_item(Some(3), 0, 0, Some(bota_proto::Aim::Own))
        })
    };
    hero.items[0] = held(ItemId::BOTTLE);
    hero.items[1] = held(ItemId::PHASE_BOOTS);
    let id = hero.id;
    app.handle(snapshot_of(
        10,
        vec![hero],
        vec![a_seat(SlotId(0), Some(id))],
    ));
    let sent = |app: &App| app.shown_orders.last().map(|shown| shown.order);
    app.act(Intent::Press {
        slot: Slot::Item(0),
        ctrl: false,
    });
    assert_eq!(sent(&app), None, "the Bottle would break the channel");
    app.act(Intent::Press {
        slot: Slot::Item(1),
        ctrl: false,
    });
    assert_eq!(
        sent(&app),
        Some(Order::Use {
            slot: bota_proto::ItemSlot(1),
            target: Target::None
        })
    );
}

#[test]
fn a_cast_point_shortens_while_a_feast_runs_on_a_hero_with_the_talent() {
    let mut app = a_started_app();
    let mut fiend = owned(1, UnitKind::Hero, Some(SlotId(0)));
    fiend.hero = Some(HeroId::SHADOW_FIEND);
    let id = fiend.id;
    let seat = vec![a_seat(SlotId(0), Some(id))];
    let told = bota_proto::TalentView {
        slot: SlotId(0),
        learned: bota_proto::Talents::default().with(bota_proto::TalentSlot(7)),
        attribute_bonus: 0,
        may_learn: Some(bota_proto::Talents::default()),
        may_learn_attribute_bonus: Some(false),
    };
    let mut view = a_tick(10, vec![fiend.clone()], seat);
    view.talents = vec![told];
    app.handle(bota_proto::ServerMsg::Snapshot { view });
    let raze = AbilityId::RAZE_NEAR;
    assert_eq!(app.cast_point_secs(&fiend, raze), Some(0.55));
    fiend.effects.push(bota_proto::EffectView {
        effective_controls: 0,
        id: bota_proto::EffectId::FEASTING,
        ticks_left: None,
        stacks: None,
        caster: None,
        inflictor: None,
        ticks_total: None,
    });
    assert_eq!(
        app.cast_point_secs(&fiend, raze),
        Some(0.385),
        "the level-25 talent cuts the cast point to 70% while a feast runs"
    );
    assert_eq!(
        app.cast_point_secs(&fiend, AbilityId::ROT),
        Some(0.0),
        "the rot has no cast point of its own"
    );
}

/// An app that has heard nothing, over an empty recording.
fn a_silent_app() -> crate::ui::app::App {
    let player = crate::ReplayPlayer::from_reader(std::io::Cursor::new(Vec::new()));
    crate::ui::app::App::new(crate::Source::Replay(Box::new(player)))
}

#[test]
fn only_what_the_seat_bought_and_keeps_counts_toward_the_price() {
    let mut body = a_unit();
    body.id = EntityId {
        idx: 1,
        generation: 1,
    };
    let kept = ItemView {
        id: ItemId::BOOTS,
        ..an_item(None, 0, 0, None)
    };
    let sold = ItemView {
        id: ItemId::GLOVES,
        selling: Some(true),
        ..kept
    };
    let found = ItemView {
        id: ItemId::BELT,
        owner: SlotId(1),
        ..kept
    };
    body.items = vec![Some(kept), Some(sold), Some(found)];
    let mut seat = a_player();
    seat.unit = Some(body.id);
    seat.stash = Some(vec![Some(ItemView {
        id: ItemId::BLADES_OF_ATTACK,
        ..kept
    })]);
    let view = a_tick(1, vec![body], vec![seat.clone()]);
    assert_eq!(
        crate::shop::held_items(&view, &seat),
        vec![ItemId::BOOTS, ItemId::BLADES_OF_ATTACK],
        "a part marked for sale or bought by another seat is not spent on a build"
    );
}

#[test]
fn the_next_hit_is_what_the_server_would_land() {
    use crate::{HitRange, next_hit_raised};
    let next_hit =
        |attacker: &UnitView, target: &UnitView| next_hit_raised(attacker, target, target.armor, 0);
    let blade = |mute_left| ItemView {
        id: ItemId::QUELLING_BLADE,
        mute_left,
        ..an_item(None, 0, 0, None)
    };
    let mut hero = a_unit();
    hero.attack_damage = 45;
    hero.attack_damage_min = 40;
    hero.attack_damage_max = 50;
    // Two working blades, one muted, one in the backpack: the two quell once ("Effects of multiple
    // quelling blades do not stack", the install's Quelling Blade note; each kind of quell counts once).
    hero.items = vec![
        Some(blade(0)),
        Some(blade(30)),
        Some(blade(0)),
        None,
        None,
        None,
        Some(blade(0)),
    ];
    let mut creep = a_unit();
    creep.kind = UnitKind::CreepMelee;
    creep.team = Team::Dire;
    creep.armor = Fixed::from_int(2);
    // (40 + 8), (45 + 8) and (50 + 8), each times 100 / 112, rounded down.
    assert_eq!(
        next_hit(&hero, &creep),
        HitRange {
            least: 42,
            mid: 47,
            most: 51
        }
    );
    // A ranged hero's blade adds 4, not 8: (40 + 4), (45 + 4), (50 + 4).
    let mut fiend = hero.clone();
    fiend.hero = Some(bota_proto::HeroId::SHADOW_FIEND);
    assert_eq!(
        next_hit(&fiend, &creep),
        HitRange {
            least: 39,
            mid: 43,
            most: 48
        }
    );

    // The creep bonus is worth nothing against a tower, which also takes half.
    let mut tower = creep.clone();
    tower.kind = UnitKind::Tower;
    tower.armor = Fixed::ZERO;
    assert_eq!(
        next_hit(&hero, &tower),
        HitRange {
            least: 20,
            mid: 22,
            most: 25
        }
    );
}

#[test]
fn a_unit_is_drawn_between_two_ticks_and_jumps_are_not_drawn_out() {
    let mut walker = a_unit();
    walker.id = EntityId {
        idx: 1,
        generation: 1,
    };
    let mut blinker = walker.clone();
    blinker.id = EntityId {
        idx: 2,
        generation: 1,
    };
    walker.pos = Vec2::from_ints(1000, 1000);
    blinker.pos = Vec2::from_ints(1000, 1000);
    let before = a_tick(1, vec![walker.clone(), blinker.clone()], vec![]);
    walker.pos = Vec2::from_ints(1030, 1000);
    blinker.pos = Vec2::from_ints(2000, 1000);
    let after = a_tick(2, vec![walker, blinker], vec![]);
    let bodies = crate::ui::smooth::bodies(&after, Some(&before), 0.5);
    assert!((bodies[0].x - 1015.0).abs() < 0.01, "halfway along a step");
    assert!(
        (bodies[1].x - 2000.0).abs() < 0.01,
        "a blink is shown at once"
    );
}

/// `catalog::has_talents` matches every registered hero's `HeroDef::talents` table.
#[test]
fn the_talent_trees_are_shadow_fiends_and_pudges() {
    for (id, hero) in bota_core::HEROES.iter().enumerate() {
        assert!(
            crate::catalog::has_talents(id as u16),
            "every registered hero has a talent tree: {}",
            hero.key
        );
    }
}

/// A hero's attributes of its level are floored as the server floors them;
/// a creep has no base to split its damage by (the hero's split is the
/// server's E2E test `a_branch_is_white_damage_and_green_attributes_...`).
#[test]
fn level_attributes_floor_and_a_creep_does_not_split() {
    let mut fiend = a_unit();
    fiend.hero = Some(HeroId::SHADOW_FIEND);
    fiend.primary = Some(bota_proto::Attribute::Agility);
    fiend.level = 11;
    // Growth is Fixed arithmetic, as the server's own: 19 + 2.7 * 10 stands a
    // hair under 46, and the server floors it too.
    assert_eq!(crate::catalog::base_attributes(&fiend), Some([45, 60, 37]));
    let mut creep = a_unit();
    creep.hero = None;
    creep.attack_damage_min = 19;
    creep.attack_damage_max = 23;
    let d = crate::catalog::damage_range(&creep);
    assert_eq!((d.min, d.max, d.bonus), (19, 23, 0));
}

#[test]
fn a_unit_ability_aimed_at_no_unit_stays_taken_up() {
    use crate::ui::intent::Intent;
    let mut app = a_started_app();
    let mut hero = owned(1, UnitKind::Hero, Some(SlotId(0)));
    hero.abilities = vec![an_ability(1, 0, 0, false, false)];
    hero.abilities[0].id = AbilityId::DISMEMBER;
    let mut enemy = owned(2, UnitKind::CreepMelee, None);
    enemy.team = Team::Dire;
    let target = enemy.id;
    app.handle(snapshot_of(
        1,
        vec![hero.clone(), enemy],
        vec![a_seat(SlotId(0), Some(hero.id))],
    ));
    app.aiming = Some(Slot::Ability(0));
    app.aimed_ability = Some(AbilityId::DISMEMBER);
    app.act(Intent::Aimed {
        at: (10.0, 10.0),
        unit: None,
    });
    assert_eq!(app.aiming, Some(Slot::Ability(0)), "the mode is kept");
    assert!(
        app.reject.is_none(),
        "nothing to tell: the cursor still aims"
    );
    assert!(app.shown_orders.is_empty(), "no order goes out");
    app.act(Intent::Aimed {
        at: (10.0, 10.0),
        unit: Some(target),
    });
    assert_eq!(app.aiming, None);
    assert_eq!(
        app.shown_orders.last().map(|shown| shown.order),
        Some(Order::Cast {
            slot: AbilitySlot(0),
            target: Target::Unit(target)
        })
    );
}

#[test]
fn the_front_end_is_handed_what_the_server_told_until_the_next_pump() {
    let mut app = a_started_app();
    app.handle(snapshot_of(1, Vec::new(), vec![a_seat(SlotId(0), None)]));
    let told = vec![
        EventKind::Teleported {
            slot: SlotId(0),
            landed: true,
        },
        EventKind::Landed {
            inflictor: bota_proto::Inflictor::Item(bota_proto::ItemId::BLOOD_GRENADE),
            caster: None,
            at: bota_proto::Vec2::from_ints(100, 200),
            missile: None,
        },
    ];
    app.handle(bota_proto::ServerMsg::Events {
        tick: 1,
        events: told.clone(),
    });
    assert_eq!(app.told, told, "a teleport's end and a landing, in order");
    app.pump(0.0);
    assert!(app.told.is_empty(), "each pump starts afresh");
}

/// A replay of the whole map holds both sides' team lines; watched through
/// a seat's eyes it shows everyone's lines and that side's own only, as the
/// seat heard them.
#[test]
fn a_replay_through_a_seats_eyes_hides_the_other_sides_team_lines() {
    use bota_proto::{Audience, Body, Heard, Line, LobbySlot, PickPhase, ServerMsg, Speaker};
    let mut app = a_silent_app();
    let seat = |slot, team| LobbySlot {
        slot: SlotId(slot),
        team,
        name: format!("seat {slot}"),
        role: Some(bota_proto::Role::Bot),
        hero: None,
        ready: false,
    };
    app.handle(ServerMsg::LobbyState {
        slots: vec![seat(0, Team::Radiant), seat(1, Team::Dire)],
        same_heroes: true,
        pick: PickPhase::Waiting,
        heroes: Vec::new(),
        catalogue: bota_core::Catalogue::FULL.prefix(),
    });
    let line = |slot, to, text: &str| {
        ServerMsg::Heard(Heard {
            tick: None,
            from: Speaker::Seat(SlotId(slot)),
            line: Line {
                to,
                body: Body::Text(text.to_owned()),
            },
        })
    };
    app.handle(line(0, Audience::Team, "radiant plans"));
    app.handle(line(1, Audience::Team, "dire plans"));
    app.handle(line(1, Audience::All, "gg"));
    let shown = |app: &crate::ui::app::App| -> Vec<String> {
        app.chat_lines()
            .map(|line| match &line.heard.line.body {
                Body::Text(text) => text.clone(),
                Body::Ping(_) | Body::Call(_) => String::new(),
            })
            .collect()
    };
    assert_eq!(shown(&app), ["radiant plans", "dire plans", "gg"]);
    app.pov = Some(SlotId(0));
    assert_eq!(shown(&app), ["radiant plans", "gg"]);
    app.pov = Some(SlotId(1));
    assert_eq!(shown(&app), ["dire plans", "gg"]);
}

/// An app seated in slot 0 (Radiant Pudge) of a match against slot 1 (Dire
/// Shadow Fiend), shown our hero `idx` 1 standing and the enemy hero `idx`
/// 2 out of sight but on the scoreboard, as a seat's view tells it.
fn a_duel_app() -> (App, EntityId, EntityId) {
    let mut app = a_silent_app();
    app.my_slot = Some(SlotId(0));
    let mut start = a_match_start();
    if let bota_proto::ServerMsg::MatchStart { info } = &mut start {
        info.picks.push(bota_proto::Pick {
            slot: SlotId(1),
            team: Team::Dire,
            hero: HeroId::SHADOW_FIEND,
        });
    }
    app.handle(start);
    let ours = owned(1, UnitKind::Hero, Some(SlotId(0)));
    let theirs = EntityId {
        idx: 2,
        generation: 1,
    };
    let mut enemy = a_seat(SlotId(1), Some(theirs));
    enemy.team = Team::Dire;
    enemy.hero = HeroId::SHADOW_FIEND;
    let us = ours.id;
    app.handle(snapshot_of(
        10,
        vec![ours],
        vec![a_seat(SlotId(0), Some(us)), enemy],
    ));
    (app, us, theirs)
}

#[test]
fn a_core_cue_keeps_the_event_that_determines_its_visibility() {
    let (mut app, us, _) = a_duel_app();
    let event = EventKind::AbilityCast {
        caster: us,
        ability: bota_proto::AbilityId::RAZE_NEAR,
        point: None,
        target: None,
        facing: None,
        level: None,
        audience: None,
    };
    app.handle(bota_proto::ServerMsg::Events {
        tick: 10,
        events: vec![event.clone()],
    });
    let cue = app
        .cues
        .iter()
        .find(|cue| cue.kind == crate::ui::app::CueKind::Raze)
        .expect("the cast's real cue");
    assert_eq!(cue.told.as_ref(), Some(&event));
}

#[test]
fn an_events_previous_unit_stays_at_its_origin_after_later_snapshots_arrive() {
    let (mut app, us, _) = a_duel_app();
    let mut before = app.view().unwrap().clone();
    before.tick = 11;
    let from = before.unit(us).unwrap().pos;
    app.handle(bota_proto::ServerMsg::Snapshot {
        view: before.clone(),
    });
    let mut after = before;
    after.tick = 12;
    let unit = after.units.iter_mut().find(|unit| unit.id == us).unwrap();
    unit.pos = from + bota_proto::Vec2::from_ints(1, 0);
    let to = unit.pos;
    app.handle(bota_proto::ServerMsg::Snapshot {
        view: after.clone(),
    });
    let event = EventKind::ItemUsed {
        caster: Some(us),
        item: bota_proto::ItemId::BLINK_DAGGER,
        at: Some(to),
        target: None,
    };
    app.handle(bota_proto::ServerMsg::Events {
        tick: 12,
        events: vec![event.clone()],
    });
    for tick in [13, 14] {
        after.tick = tick;
        app.handle(bota_proto::ServerMsg::Snapshot {
            view: after.clone(),
        });
    }
    let index = app.told.iter().position(|told| *told == event).unwrap();
    assert_eq!(app.prev_view().unwrap().unit(us).unwrap().pos, to);
    assert_eq!(app.before_event(index, us).unwrap().pos, from);
}

/// A coexistence guard for the HUD feed. The server and headless flagbearer_gold tests
/// reproduce the split awards; this test keeps the one-award hero feed path intact.
#[test]
fn death_awards_keep_one_hero_feed_line_and_do_not_repeat_its_gold_caption_guard() {
    use bota_proto::{GoldAward, GoldAwardKind};
    let (mut app, us, theirs) = a_duel_app();
    let recipient = app.my_slot.expect("own seat");
    let team = app.my_team().expect("own team");
    // The duel helper puts the enemy in the fog; a world caption needs its visible body.
    let mut view = app.view().expect("a view").clone();
    let mut victim = owned(theirs.idx, UnitKind::Hero, Some(SlotId(1)));
    victim.id = theirs;
    victim.team = Team::Dire;
    view.units.push(victim);
    view.tick = 11;
    app.handle(bota_proto::ServerMsg::Snapshot { view });
    app.handle(bota_proto::ServerMsg::Events {
        tick: 11,
        events: vec![EventKind::Died {
            credited_hero: None,
            unit: theirs,
            killer: Some(us),
            denied: false,
            gold: 0,
            bounty: Some(200),
            assists: 0b100,
            awards: Some(Box::new(vec![GoldAward {
                recipient,
                team,
                kind: GoldAwardKind::KillBounty,
                amount: 200,
                gross: 200,
            }])),
            bounty_gross: None,
        }],
    });
    assert_eq!(app.feed.len(), 1, "one death makes one feed line");
    assert!(matches!(
        app.feed[0].kind,
        crate::ui::app::FeedKind::HeroDied {
            gold: 200,
            assists: 0b100,
            ..
        }
    ));
    let captions: Vec<_> = app
        .floaters
        .iter()
        .filter(|floater| floater.kind == crate::ui::app::FloaterKind::Gold)
        .map(|floater| floater.amount)
        .collect();
    assert_eq!(captions, [200], "the feed does not duplicate its award");
}

#[test]
fn an_unseen_kill_award_floats_over_its_recipients_own_hero() {
    use bota_proto::{GoldAward, GoldAwardKind};
    let (mut app, us, theirs) = a_duel_app();
    assert!(
        app.freshest(theirs).is_none(),
        "the fallen hero was never seen"
    );
    let recipient = app.my_slot.expect("own seat");
    let team = app.my_team().expect("own side");
    app.handle(bota_proto::ServerMsg::Events {
        tick: 10,
        events: vec![EventKind::Died {
            credited_hero: None,
            unit: theirs,
            killer: Some(us),
            denied: false,
            gold: 0,
            bounty: Some(37),
            assists: 0,
            awards: Some(Box::new(vec![GoldAward {
                recipient,
                team,
                kind: GoldAwardKind::KillBounty,
                amount: 37,
                gross: 37,
            }])),
            bounty_gross: None,
        }],
    });
    let captions: Vec<_> = app
        .floaters
        .iter()
        .filter(|floater| floater.kind == crate::ui::app::FloaterKind::Gold)
        .map(|floater| (floater.unit, floater.amount))
        .collect();
    assert_eq!(captions, [(us, 37)]);
    assert_eq!(
        app.feed.len(),
        1,
        "the unseen hero kill still has one feed line"
    );
}

#[test]
fn a_hero_slain_in_the_fog_is_fed_by_its_seat_with_its_killer() {
    let (mut app, us, theirs) = a_duel_app();
    app.handle(bota_proto::ServerMsg::Events {
        tick: 10,
        events: vec![EventKind::Died {
            credited_hero: None,
            unit: theirs,
            killer: Some(us),
            denied: false,
            gold: 0,
            bounty: Some(200),
            assists: 0b100,
            awards: None,
            bounty_gross: None,
        }],
    });
    assert_eq!(
        app.feed.last().map(|line| line.kind.clone()),
        Some(FeedKind::HeroDied {
            victim: Victim::Seat(SlotId(1)),
            killer: Some(Killer::Seat(SlotId(0))),
            gold: 200,
            assists: 0b100,
        }),
        "the feed names the hero never in sight by its seat, and the seats that assisted"
    );
}

#[test]
fn a_fallen_tower_is_fed_with_what_it_was_and_where_it_stood() {
    let (mut app, _, _) = a_duel_app();
    app.handle(bota_proto::ServerMsg::Events {
        tick: 10,
        events: vec![EventKind::StructureDestroyed {
            unit: EntityId {
                idx: 9,
                generation: 1,
            },
            team: Team::Dire,
            kind: UnitKind::Tower,
            lane: Some(2),
            tier: Some(1),
            ranged: None,
        }],
    });
    assert_eq!(
        app.feed.last().map(|line| line.kind.clone()),
        Some(FeedKind::StructureFell {
            team: Team::Dire,
            kind: UnitKind::Tower,
            lane: Some(2),
            tier: Some(1),
            ranged: None,
            killer: None,
        })
    );
}

#[test]
fn a_fallen_tower_is_fed_with_the_hero_that_brought_it_down() {
    let (mut app, us, _) = a_duel_app();
    let tower = EntityId {
        idx: 9,
        generation: 1,
    };
    app.handle(bota_proto::ServerMsg::Events {
        tick: 10,
        events: vec![
            EventKind::Died {
                unit: tower,
                killer: Some(us),
                denied: false,
                gold: 0,
                bounty: None,
                assists: 0,
                awards: None,
                credited_hero: None,
                bounty_gross: None,
            },
            EventKind::StructureDestroyed {
                unit: tower,
                team: Team::Dire,
                kind: UnitKind::Tower,
                lane: Some(0),
                tier: Some(1),
                ranged: None,
            },
        ],
    });
    assert_eq!(
        app.feed.last().map(|line| line.kind.clone()),
        Some(FeedKind::StructureFell {
            team: Team::Dire,
            kind: UnitKind::Tower,
            lane: Some(0),
            tier: Some(1),
            ranged: None,
            killer: Some(Killer::Seat(SlotId(0))),
        }),
        "the line names the hero that struck it"
    );
}

#[test]
fn a_fallen_building_is_cued_with_the_event_that_told_of_it() {
    let (mut app, _, _) = a_duel_app();
    let told = EventKind::StructureDestroyed {
        unit: EntityId {
            idx: 9,
            generation: 1,
        },
        team: Team::Dire,
        kind: UnitKind::Barracks,
        lane: Some(0),
        tier: None,
        ranged: Some(false),
    };
    app.handle(bota_proto::ServerMsg::Events {
        tick: 10,
        events: vec![told.clone()],
    });
    let cue = app
        .cues
        .iter()
        .find(|cue| cue.kind == CueKind::StructureFell)
        .expect("a cue for the fall");
    assert_eq!(cue.told, Some(told), "the cue says which building fell");
}

#[test]
fn our_hero_slain_from_the_fog_names_the_hero_the_feed_announced() {
    let (mut app, us, theirs) = a_duel_app();
    app.handle(bota_proto::ServerMsg::Events {
        tick: 10,
        events: vec![EventKind::Died {
            credited_hero: None,
            unit: us,
            killer: Some(theirs),
            denied: false,
            gold: 0,
            bounty: Some(200),
            assists: 0,
            awards: None,
            bounty_gross: None,
        }],
    });
    let line = app.feed.last().map(|line| line.kind.clone()).expect("fed");
    assert!(
        matches!(
            line,
            FeedKind::HeroDied {
                killer: Some(Killer::Seat(SlotId(1))),
                ..
            }
        ),
        "{line:?}"
    );
}

#[test]
fn our_kill_of_a_creep_never_in_sight_sounds_its_last_hit() {
    let (mut app, us, _) = a_duel_app();
    app.cues.clear();
    app.handle(bota_proto::ServerMsg::Events {
        tick: 10,
        events: vec![EventKind::Died {
            credited_hero: None,
            unit: EntityId {
                idx: 3,
                generation: 1,
            },
            killer: Some(us),
            denied: false,
            gold: 0,
            bounty: Some(40),
            assists: 0,
            awards: None,
            bounty_gross: None,
        }],
    });
    app.pump(0.0);
    assert!(
        app.cues
            .iter()
            .any(|cue| cue.kind == crate::ui::app::CueKind::LastHit),
        "the gold of a kill in the fog is ours, and sounds"
    );
    assert!(app.feed.is_empty(), "no hero fell");
}

#[test]
fn a_hero_falling_cues_its_death_for_that_hero() {
    let (mut app, us, theirs) = a_duel_app();
    app.cues.clear();
    app.handle(bota_proto::ServerMsg::Events {
        tick: 10,
        events: vec![EventKind::Died {
            credited_hero: None,
            unit: theirs,
            killer: Some(us),
            denied: false,
            gold: 0,
            bounty: Some(200),
            assists: 0,
            awards: None,
            bounty_gross: None,
        }],
    });
    app.pump(0.0);
    let cue = app
        .cues
        .iter()
        .find(|cue| cue.kind == crate::ui::app::CueKind::HeroDeath)
        .expect("a hero fell");
    assert_eq!(
        cue.hero,
        Some(HeroId::SHADOW_FIEND),
        "the death sound is the fallen hero's own"
    );
}

#[test]
fn events_read_in_one_pump_keep_the_tick_each_happened_on() {
    let (mut app, us, theirs) = a_duel_app();
    let death = |unit, killer| EventKind::Died {
        credited_hero: None,
        unit,
        killer,
        denied: false,
        gold: 0,
        bounty: None,
        assists: 0,
        awards: None,
        bounty_gross: None,
    };
    app.handle(bota_proto::ServerMsg::Events {
        tick: 10,
        events: vec![death(theirs, Some(us))],
    });
    app.handle(bota_proto::ServerMsg::Events {
        tick: 12,
        events: vec![death(us, None), death(theirs, None)],
    });
    assert_eq!(app.told.len(), 3, "the pump told three deaths");
    assert_eq!(
        app.told_ticks,
        [10, 12, 12],
        "each death has the tick of the batch that told it"
    );
    app.pump(0.0);
    assert!(app.told.is_empty(), "the next pump tells afresh");
    assert!(app.told_ticks.is_empty(), "and keeps no stale ticks");
}

#[test]
fn our_blow_cues_the_unit_it_lands_on() {
    let (mut app, us, theirs) = a_duel_app();
    app.cues.clear();
    app.handle(bota_proto::ServerMsg::Events {
        tick: 10,
        events: vec![EventKind::Damaged {
            source: Some(us),
            target: theirs,
            amount: 50,
            kind: bota_proto::DamageKind::Physical,
            inflictor: None,
            removal: false,
            critical: false,
        }],
    });
    app.pump(0.0);
    let cue = app
        .cues
        .iter()
        .find(|cue| cue.kind == crate::ui::app::CueKind::Hit)
        .expect("a blow landed");
    assert_eq!(
        cue.target,
        Some(theirs),
        "the blow is on the unit it lands on"
    );
}

#[test]
fn physical_ability_damage_emits_no_attack_hit_cue() {
    let (mut app, us, theirs) = a_duel_app();
    app.cues.clear();
    app.handle(bota_proto::ServerMsg::Events {
        tick: 10,
        events: vec![EventKind::Damaged {
            source: Some(us),
            target: theirs,
            amount: 80,
            kind: bota_proto::DamageKind::Physical,
            inflictor: Some(bota_proto::Inflictor::Ability(AbilityId::RAZE_NEAR)),
            removal: false,
            critical: false,
        }],
    });
    app.pump(0.0);
    assert!(
        app.cues
            .iter()
            .all(|cue| cue.kind != crate::ui::app::CueKind::Hit),
        "physical ability damage (SF Raze attack talent) must not emit CueKind::Hit"
    );
}

#[test]
fn dismember_double_tap_shard_legality_and_area_of_widening() {
    let shiva = bota_core::item_by_key("item_shivas_guard").unwrap();
    let mut hero = owned(1, UnitKind::Hero, Some(SlotId(0)));
    hero.abilities = vec![
        AbilityView {
            id: AbilityId::ROT,
            aim: Aim::Own,
            range: Some(bota_core::rules::ROT_RADIUS),
            ..an_ability(1, 0, 0, false, false)
        },
        AbilityView {
            id: AbilityId::DISMEMBER,
            aim: Aim::Unit,
            range: Some(bota_core::rules::DISMEMBER_RANGE),
            ..an_ability(1, 0, 100, false, false)
        },
    ];
    hero.items[0] = Some(ItemView {
        id: shiva,
        ..an_item(None, 0, 75, Some(Aim::Own))
    });
    let ally = owned(2, UnitKind::Hero, Some(SlotId(1)));
    let mut seat0 = a_seat(SlotId(0), Some(hero.id));
    seat0.scepter_active = Some(true);
    let seat1 = a_seat(SlotId(1), Some(ally.id));

    let mut app = a_started_app();
    app.my_slot = Some(SlotId(0));
    app.handle(snapshot_of(10, vec![hero.clone()], vec![seat0.clone()]));
    // Rot area_of includes Scepter (+200) and Shiva's Guard (+60).
    assert_eq!(
        app.area_of(crate::ui::Slot::Ability(0)),
        bota_core::rules::ROT_RADIUS + bota_core::rules::ROT_SCEPTER_RADIUS_BONUS + 60
    );
    // Double-tapping Dismember must not self-target.
    app.aiming = Some(crate::ui::Slot::Ability(1));
    assert_eq!(
        crate::ui::press(&app, crate::ui::Slot::Ability(1), false),
        crate::ui::Press::Nothing
    );

    // OrderContext::cast on allied hero Dismember: Unknown without upgrades, Illegal without Shard, Legal with Shard.
    use crate::order_legality::{OrderContext, UnknownReason, Verdict};
    let cast_ally = Order::Cast {
        slot: bota_proto::AbilitySlot(1),
        target: Target::Unit(ally.id),
    };
    let map = bota_core::map_of(bota_proto::MapId(0));
    for (upgrades, expected) in [
        (None, Verdict::Unknown(UnknownReason::HiddenState)),
        (
            Some(bota_proto::HeroUpgrades {
                shard: false,
                scepter_blessing: false,
                moon_shard: false,
                ..Default::default()
            }),
            Verdict::Illegal(bota_proto::RejectReason::WrongTargetKind),
        ),
        (
            Some(bota_proto::HeroUpgrades {
                shard: true,
                scepter_blessing: false,
                moon_shard: false,
                ..Default::default()
            }),
            Verdict::Legal,
        ),
    ] {
        let mut s0 = seat0.clone();
        s0.upgrades = upgrades;
        let view = a_tick(
            10,
            vec![hero.clone(), ally.clone()],
            vec![s0, seat1.clone()],
        );
        let ctx = OrderContext::new(
            &view,
            &view.players[0],
            map,
            bota_core::default_rules(map),
            bota_core::Catalogue::FULL,
            false,
        );
        assert_eq!(ctx.check(None, cast_ally, false), expected, "{upgrades:?}");
    }
}

/// A Radiant view of the duel's two seats, the Dire seat's creep score as
/// given.
fn a_radiant_view_scoring_dire(score: Option<bota_proto::CreepScore>) -> bota_proto::ServerMsg {
    let mut ours = a_seat(SlotId(0), None);
    ours.team = Team::Radiant;
    let mut theirs = a_seat(SlotId(1), None);
    theirs.team = Team::Dire;
    theirs.hero = HeroId::SHADOW_FIEND;
    theirs.gold = None;
    theirs.stash = None;
    theirs.creep_score = score;
    theirs.seen_at = None;
    let mut view = a_tick(20, Vec::new(), vec![ours, theirs]);
    view.viewer = Some(Team::Radiant);
    bota_proto::ServerMsg::Snapshot { view }
}

#[test]
fn a_side_view_that_tells_the_other_sides_creep_score_is_refused() {
    let (mut app, _, _) = a_duel_app();
    app.handle(a_radiant_view_scoring_dire(None));
    assert!(!app.lost, "withheld, it is absent");
    let (mut app, _, _) = a_duel_app();
    app.handle(a_radiant_view_scoring_dire(Some(bota_proto::CreepScore {
        last_hits: 0,
        denies: 0,
    })));
    assert!(app.lost, "told, even as zero, it breaks the contract");
}

#[test]
fn a_side_view_that_tells_the_other_sides_glyph_cooldown_is_refused() {
    let glyph = |ready_after, charges| bota_proto::GlyphView {
        team: Team::Dire,
        active_for: 0,
        ready_after,
        charges,
    };
    for (ready_after, charges, lost) in [
        (None, None, false),
        (Some(0), None, true),
        (None, Some(2), true),
    ] {
        let (mut app, _, _) = a_duel_app();
        let mut msg = a_radiant_view_scoring_dire(None);
        if let bota_proto::ServerMsg::Snapshot { view } = &mut msg {
            view.glyphs = vec![glyph(ready_after, charges)];
        }
        app.handle(msg);
        assert_eq!(app.lost, lost, "{ready_after:?} {charges:?}");
    }
}

#[test]
fn a_side_view_that_tells_the_other_sides_buyback_is_refused_and_when_it_bought_back_is_not() {
    let told = |bought_back_at, buyback| {
        let (mut app, _, _) = a_duel_app();
        let mut msg = a_radiant_view_scoring_dire(None);
        if let bota_proto::ServerMsg::Snapshot { view } = &mut msg {
            view.players[1].bought_back_at = bought_back_at;
            view.players[1].buyback = buyback;
        }
        app.handle(msg);
        app.lost
    };
    assert!(!told(Some(7), None), "when a seat bought back is public");
    assert!(
        told(None, Some(bota_proto::BuybackView::default())),
        "its cost and cooldown, even as zeroes, break the contract"
    );
}

#[test]
fn a_buyback_sounds_the_buyers_stinger_for_the_buyer_and_the_other_for_everyone_else() {
    for (slot, own) in [(SlotId(0), true), (SlotId(1), false)] {
        let (mut app, _, _) = a_duel_app();
        assert_eq!(app.my_slot, Some(SlotId(0)));
        app.handle(a_radiant_view_scoring_dire(None));
        app.pump(0.0);
        app.cues.clear();
        app.feed.clear();
        app.handle(bota_proto::ServerMsg::Events {
            tick: 20,
            events: vec![EventKind::BoughtBack { slot }],
        });
        app.pump(0.0);
        let stingers: Vec<_> = app
            .cues
            .iter()
            .filter(|cue| matches!(cue.kind, CueKind::BoughtBack { .. }))
            .map(|cue| cue.kind)
            .collect();
        assert_eq!(stingers, [CueKind::BoughtBack { own }]);
        let team = if own { Team::Radiant } else { Team::Dire };
        let lines: Vec<_> = app.feed.iter().map(|line| line.kind.clone()).collect();
        assert_eq!(lines, [FeedKind::BoughtBack { slot, team }]);
    }
}

#[test]
fn a_missile_that_looks_as_something_other_than_what_let_it_go_is_refused() {
    use bota_proto::{AbilityId, Angle, Inflictor, ProjectileModel, ProjectileView, Vec2};
    let shot = |team, inflictor, model| ProjectileView {
        id: EntityId {
            idx: 40,
            generation: 0,
        },
        pos: Vec2::from_ints(5000, 5000),
        facing: Angle::default(),
        team,
        source: None,
        target: None,
        inflictor,
        seen_by: None,
        model,
        disjointable: false,
        homing: false,
    };
    let creep = Some(ProjectileModel::RangedCreep);
    let spell = Some(Inflictor::Ability(AbilityId::REQUIEM));
    for (missile, lost) in [
        (shot(Team::Dire, None, creep), false),
        (shot(Team::Dire, spell, None), false),
        (shot(Team::Dire, spell, creep), true),
        (shot(Team::Neutral, None, creep), true),
    ] {
        let (mut app, _, _) = a_duel_app();
        let mut msg = a_radiant_view_scoring_dire(None);
        if let bota_proto::ServerMsg::Snapshot { view } = &mut msg {
            view.projectiles = vec![missile];
        }
        app.handle(msg);
        assert_eq!(app.lost, lost, "{missile:?}");
    }
}

#[test]
fn a_captured_outpost_is_fed_with_its_building_and_carries_its_event() {
    let (mut app, us, theirs) = a_duel_app();
    let mut outpost = owned(5, UnitKind::Outpost, None);
    outpost.pos = bota_proto::Vec2::from_ints(3000, 3000);
    outpost.team = Team::Dire;
    app.handle(snapshot_of(
        11,
        vec![owned(1, UnitKind::Hero, Some(SlotId(0))), outpost.clone()],
        vec![a_seat(SlotId(0), Some(us)), {
            let mut enemy = a_seat(SlotId(1), Some(theirs));
            enemy.team = Team::Dire;
            enemy.hero = HeroId::SHADOW_FIEND;
            enemy
        }],
    ));
    assert!(
        app.freshest(outpost.id).is_some(),
        "the outpost is in view: {:?}",
        app.feed.last().map(|line| line.kind.clone())
    );
    let told = |team| EventKind::Captured {
        unit: outpost.id,
        team,
        by: None,
    };
    app.handle(bota_proto::ServerMsg::Events {
        tick: 11,
        events: vec![told(Team::Radiant), told(Team::Dire)],
    });
    let lines: Vec<(FeedKind, Option<EventKind>)> = app
        .feed
        .iter()
        .map(|line| (line.kind.clone(), line.told.clone()))
        .collect();
    assert_eq!(
        lines,
        [
            (
                FeedKind::Captured {
                    building: Some((UnitKind::Outpost, Team::Dire, outpost.pos)),
                    by: Team::Radiant,
                },
                Some(told(Team::Radiant))
            ),
            (
                FeedKind::Captured {
                    building: Some((UnitKind::Outpost, Team::Dire, outpost.pos)),
                    by: Team::Dire,
                },
                Some(told(Team::Dire))
            ),
        ],
        "each line carries the event it tells"
    );
}

#[test]
fn a_gathered_shrine_is_fed_with_the_seat_that_gathered_it() {
    let (mut app, us, _) = a_duel_app();
    let shrine = EntityId {
        idx: 9,
        generation: 1,
    };
    let told = |team, by| EventKind::ShrineActivated {
        unit: shrine,
        team,
        xp: 200,
        by,
    };
    app.handle(bota_proto::ServerMsg::Events {
        tick: 11,
        events: vec![told(Team::Radiant, Some(us)), told(Team::Dire, None)],
    });
    let kinds: Vec<FeedKind> = app.feed.iter().map(|line| line.kind.clone()).collect();
    assert_eq!(
        kinds,
        [
            FeedKind::ShrineActivated {
                by: Some(SlotId(0)),
                team: Team::Radiant,
                xp: 200
            },
            FeedKind::ShrineActivated {
                by: None,
                team: Team::Dire,
                xp: 200
            },
        ]
    );
}

#[test]
fn a_front_end_lists_every_effect_but_the_bar_ones() {
    use bota_proto::EffectId;
    assert!(crate::catalog::effect_listed(EffectId::MENDING.0));
    assert!(!crate::catalog::effect_listed(EffectId::TIMED_LIFE.0));
    assert!(!crate::catalog::effect_listed(EffectId::FOUNTAIN_PASSIVE.0));
    assert!(!crate::catalog::effect_listed(0), "the retired effect");
    assert!(!crate::catalog::effect_listed(u16::MAX));
}

/// Owner report: quick buy counted the stash only. What the hero carries and
/// what its courier carries are owned just as much, and only what is still
/// missing is listed.
#[test]
fn quick_buy_lists_only_what_is_missing_after_the_hero_stash_and_courier() {
    let mut app = a_started_app();
    let mut hero = owned(1, UnitKind::Hero, Some(SlotId(0)));
    hero.items = vec![Some(ItemView {
        id: ItemId::CIRCLET,
        ..an_item(None, 0, 0, None)
    })];
    let mut courier = owned(2, UnitKind::Courier, Some(SlotId(0)));
    courier.items = vec![Some(ItemView {
        id: ItemId::GAUNTLETS,
        ..an_item(None, 0, 0, None)
    })];
    let mut seat = a_seat(SlotId(0), Some(hero.id));
    seat.stash = Some(vec![None; 6]);
    app.handle(snapshot_of(10, vec![hero, courier], vec![seat]));
    app.set_quick_buy(ItemId::BRACER.0, false);
    assert_eq!(
        app.missing_for(ItemId::BRACER.0),
        vec![ItemId::RECIPE_BRACER]
    );
    assert_eq!(
        app.price_of(ItemId::BRACER.0).0,
        bota_core::item_def(ItemId::RECIPE_BRACER)
            .expect("a recipe")
            .cost,
        "the price shown is the recipe alone"
    );
}

/// An app with our hero holding an item in its first slot, an allied hero and courier, and an
/// enemy hero.
fn an_app_with_an_item_and_allies(item: ItemId) -> (App, EntityId, EntityId, EntityId) {
    let mut app = a_started_app();
    let mut hero = owned(1, UnitKind::Hero, Some(SlotId(0)));
    hero.items = vec![Some(ItemView {
        id: item,
        aim: bota_core::item_def(item).and_then(|def| def.aim),
        range: bota_core::item_def(item).map_or(0, |def| def.cast_range),
        ..an_item(None, 0, 0, None)
    })];
    let courier = owned(2, UnitKind::Courier, Some(SlotId(0)));
    let ally = owned(4, UnitKind::Hero, None);
    let mut enemy = owned(5, UnitKind::Hero, None);
    enemy.team = Team::Dire;
    let (hero_id, courier_id, ally_id) = (hero.id, courier.id, ally.id);
    app.handle(snapshot_of(
        10,
        vec![hero, courier, ally, enemy],
        vec![a_seat(SlotId(0), Some(hero_id))],
    ));
    (
        app,
        courier_id,
        ally_id,
        EntityId {
            idx: 5,
            generation: 1,
        },
    )
}

/// Control on an item that does something for an ally takes it up for one: the ring is the ally
/// use's reach, the slot is aimed at a unit, and a click on an allied hero uses it on that hero.
#[test]
fn control_takes_up_a_mango_for_an_allied_hero_at_its_reach() {
    use crate::ui::intent::Intent;
    use crate::ui::slots::Slot;
    let (mut app, _courier, ally, enemy) = an_app_with_an_item_and_allies(ItemId::MANGO);
    let slot = Slot::Item(0);
    assert_eq!(app.aim_in(slot), Some(bota_proto::Aim::Own));
    app.act(Intent::Press { slot, ctrl: true });
    assert_eq!(
        app.aim_in(slot),
        Some(bota_proto::Aim::Unit),
        "aimed at a unit now"
    );
    assert_eq!(
        app.reach_of(slot),
        400,
        "and its ring is a Mango's ally reach"
    );
    let sent = |app: &App| app.shown_orders.last().map(|shown| shown.order);
    app.act(Intent::Aimed {
        at: (0.0, 0.0),
        unit: Some(enemy),
    });
    app.act(Intent::Aimed {
        at: (0.0, 0.0),
        unit: None,
    });
    assert_eq!(
        sent(&app),
        None,
        "an enemy or the ground is no one to use it on"
    );
    app.act(Intent::Aimed {
        at: (0.0, 0.0),
        unit: Some(ally),
    });
    assert_eq!(
        sent(&app),
        Some(Order::Use {
            slot: bota_proto::ItemSlot(0),
            target: Target::Unit(ally)
        })
    );
    assert_eq!(app.aiming, None);
    // Pressed plain it is the Mango for its user again.
    app.act(Intent::Press { slot, ctrl: false });
    assert_eq!(app.aim_in(slot), Some(bota_proto::Aim::Own));
}

/// A ward is given to a hero or a courier, a Mango's effect lands on a hero only; neither goes to
/// an enemy.
#[test]
fn using_an_item_on_a_unit_names_only_one_it_does_something_for() {
    use crate::ui::intent::Intent;
    for (item, courier_ok) in [(ItemId::OBSERVER_WARD, true), (ItemId::MANGO, false)] {
        let (mut app, courier, ally, enemy) = an_app_with_an_item_and_allies(item);
        let sent = |app: &App| app.shown_orders.last().map(|shown| shown.order);
        app.act(Intent::UseOn {
            slot: 0,
            unit: enemy,
        });
        assert_eq!(sent(&app), None, "{item:?}: not an enemy");
        app.act(Intent::UseOn {
            slot: 0,
            unit: courier,
        });
        assert_eq!(sent(&app).is_some(), courier_ok, "{item:?}: the courier");
        app.act(Intent::UseOn {
            slot: 0,
            unit: ally,
        });
        assert_eq!(
            sent(&app),
            Some(Order::Use {
                slot: bota_proto::ItemSlot(0),
                target: Target::Unit(ally)
            }),
            "{item:?}: the allied hero"
        );
    }
}

/// A dead hero may swap what it carries, as in Dota: the panel's bag slots
/// read its kit while it lies dead and is the one commanded.
#[test]
fn a_dead_heros_bag_slots_read_its_kit() {
    let mut app = a_started_app();
    let hero = EntityId {
        idx: 7,
        generation: 1,
    };
    let boots = an_item(None, 0, 0, None);
    let mut dead = a_player();
    dead.unit = Some(hero);
    dead.respawn_left = 90;
    dead.kit = Some(bota_proto::Kit {
        abilities: Vec::new(),
        items: vec![Some(boots), None, None, None, None, None, None, None, None],
        town_portal: None,
        sellable_slots: 1,
        reincarnating: false,
        neutral: None,
        max_hp: 0,
        max_mana: 0,
        recap: None,
    });
    app.handle(snapshot_of(1, Vec::new(), vec![dead]));
    assert_eq!(app.item_in(0), Some(boots), "its kit, while it lies dead");
    assert_eq!(app.item_in(1), None);
    assert_eq!(app.dead_sale_allowed(0), Some(true));
    assert_eq!(app.dead_sale_allowed(1), Some(false));
    assert_eq!(app.dead_sale_allowed(u8::MAX), Some(false));
}

/// A link that is closed from its first poll on, and hands over the end of the match only at its
/// second: the end of the match sent just before the server hung up, still on its way when the
/// client polled.
#[derive(Default)]
struct HangingUp {
    polls: u32,
}

impl crate::LiveLink for HangingUp {
    fn poll(&mut self) -> Vec<bota_proto::ServerMsg> {
        self.polls += 1;
        match self.polls {
            1 => Vec::new(),
            _ => vec![bota_proto::ServerMsg::MatchOver {
                winner: Team::Radiant,
                stats: bota_proto::MatchStats {
                    duration: 10,
                    slots: Vec::new(),
                    leaves: Vec::new(),
                },
            }],
        }
    }

    fn send(&mut self, _: &bota_proto::ClientMsg) -> std::io::Result<()> {
        Ok(())
    }

    fn is_closed(&self) -> bool {
        self.polls >= 1
    }
}

#[test]
fn a_match_whose_end_is_still_on_the_way_when_the_link_closes_is_not_lost() {
    let mut app = App::new(crate::Source::Live(Box::new(HangingUp::default())));
    app.my_slot = Some(SlotId(0));
    app.handle(a_match_start());

    app.pump(0.016);
    assert!(!app.lost, "the end of the match was not read yet");

    app.pump(0.016);
    assert!(app.over.is_some(), "the end of the match came");
    assert!(!app.lost, "a match that ended is not a lost connection");
}

/// An app whose hero and Roshan stand at the places given, one snapshot into a match on the
/// whole Dota map.
fn an_app_with_roshan(hero_at: Vec2, roshan_at: Vec2) -> (App, EntityId) {
    let mut app = a_silent_app();
    app.my_slot = Some(SlotId(0));
    let mut start = a_match_start();
    if let bota_proto::ServerMsg::MatchStart { info } = &mut start {
        info.terrain_cells = 288;
        info.terrain_rle = vec![(41_472, 0x80), (41_472, 0x80)];
    }
    app.handle(start);
    let mut me = owned(1, UnitKind::Hero, Some(SlotId(0)));
    me.pos = hero_at;
    let mut roshan = a_unit();
    roshan.id = EntityId {
        idx: 2,
        generation: 1,
    };
    roshan.kind = UnitKind::Roshan;
    roshan.team = Team::Neutral;
    roshan.pos = roshan_at;
    let mut player = a_player();
    player.unit = Some(me.id);
    app.handle(snapshot_of(1, vec![me, roshan.clone()], vec![player]));
    app.handle(bota_proto::ServerMsg::Events {
        tick: 1,
        events: Vec::new(),
    });
    assert!(
        !app.lost,
        "the stream holds: {:?}",
        app.feed
            .iter()
            .map(|line| format!("{:?}", line.kind))
            .collect::<Vec<_>>()
    );
    (app, roshan.id)
}

/// Roshan is attacked only from inside his pits ([`bota_core::attackable_from`], the rule the
/// server holds attacks to): a click on him from outside is a click on the ground under it, and
/// the front end is told he is no attack target; from inside the click attacks.
#[test]
fn a_click_on_roshan_from_outside_the_pits_is_a_click_on_the_ground_and_from_inside_an_attack() {
    use crate::ui::intent::Intent;
    let ground = (7010.0, 7010.0);
    let (mut outside, roshan) =
        an_app_with_roshan(Vec2::from_ints(7000, 6600), Vec2::from_ints(7000, 7000));
    assert!(outside.attack_closed(roshan), "outside the pits");
    outside.act(Intent::Smart {
        at: ground,
        unit: Some(roshan),
    });
    assert!(
        matches!(
            outside.shown_orders.last().map(|shown| shown.order),
            Some(Order::Move {
                target: Target::Pos(_)
            })
        ),
        "a walk to the ground: {:?}",
        outside.shown_orders.last()
    );
    let (mut inside, roshan) = an_app_with_roshan(
        bota_core::ROSHAN_DAY_PIT + Vec2::from_ints(200, 0),
        bota_core::ROSHAN_DAY_PIT,
    );
    assert!(!inside.attack_closed(roshan), "inside a pit");
    inside.act(Intent::Smart {
        at: ground,
        unit: Some(roshan),
    });
    assert_eq!(
        inside.shown_orders.last().map(|shown| shown.order),
        Some(Order::Attack {
            target: Target::Unit(roshan)
        }),
        "from inside, the click attacks"
    );
}

/// A link that hangs up at its first poll after saying what it was given to say.
struct Parting {
    last_words: Vec<bota_proto::ServerMsg>,
    polls: u32,
}

impl crate::LiveLink for Parting {
    fn poll(&mut self) -> Vec<bota_proto::ServerMsg> {
        self.polls += 1;
        std::mem::take(&mut self.last_words)
    }

    fn send(&mut self, _: &bota_proto::ClientMsg) -> std::io::Result<()> {
        Ok(())
    }

    fn is_closed(&self) -> bool {
        self.polls >= 1
    }
}

fn a_match_whose_link_hangs_up_after(last_words: Vec<bota_proto::ServerMsg>) -> App {
    let mut app = App::new(crate::Source::Live(Box::new(Parting {
        last_words,
        polls: 0,
    })));
    app.my_slot = Some(SlotId(0));
    app.handle(a_match_start());
    app.pump(0.016);
    app.pump(0.016);
    app
}

#[test]
fn a_match_the_service_ended_is_over_and_names_who_ended_it_and_is_not_a_lost_connection() {
    for reason in [AbortReason::TimeLimit, AbortReason::Stopped] {
        let app = a_match_whose_link_hangs_up_after(vec![bota_proto::ServerMsg::MatchAborted {
            reason,
            stats: Some(bota_proto::MatchStats {
                duration: 900,
                slots: Vec::new(),
                leaves: Vec::new(),
            }),
        }]);
        assert_eq!(app.aborted, Some(reason));
        assert_eq!(
            app.over
                .as_ref()
                .map(|(winner, stats)| (*winner, stats.duration)),
            Some((Team::Neutral, 900)),
            "nobody won, and the numbers up to the end are kept"
        );
        assert!(
            !app.lost,
            "{reason:?}: an ended match is not a lost connection"
        );
    }
}

#[test]
fn a_connection_that_breaks_without_an_ending_is_lost_and_is_no_abort() {
    let app = a_match_whose_link_hangs_up_after(Vec::new());
    assert!(app.lost, "no end came: the connection is lost");
    assert_eq!(app.aborted, None);
    assert!(app.over.is_none());
}

#[test]
fn a_warning_of_the_time_limit_is_kept_for_the_front_end_and_the_match_goes_on() {
    let mut app = a_started_app();
    app.handle(bota_proto::ServerMsg::TimeLimitNear {
        remaining_secs: 300,
    });
    assert_eq!(app.limit_near, Some(300));
    assert!(app.over.is_none() && !app.lost);
}

#[test]
fn a_respawning_heros_kit_accepts_base_items_but_no_dead_carrier_grants_secret_access() {
    let mut hero = a_unit();
    hero.kind = UnitKind::Hero;
    hero.owner = Some(SlotId(0));
    hero.pos = Vec2::from_ints(200, 200);
    hero.hp = 0;
    let mut player = a_player();
    player.unit = Some(hero.id);
    player.stash = Some(vec![
        Some(an_item(None, 0, 0, None));
        bota_core::rules::STASH_SLOTS
    ]);
    for courier in [false, true] {
        player.respawn_left = if courier { 0 } else { 90 };
        player.kit = (!courier).then(|| bota_proto::Kit {
            abilities: Vec::new(),
            items: vec![None; usize::from(crate::BAG_SLOTS)],
            town_portal: None,
            sellable_slots: 0,
            reincarnating: false,
            neutral: None,
            max_hp: 0,
            max_mana: 0,
            recap: None,
        });
        let mut body = hero.clone();
        if courier {
            body.kind = UnitKind::Courier;
            body.hero = None;
            player.unit = None;
        }
        let mut start = a_match_start();
        let bota_proto::ServerMsg::MatchStart { info } = &mut start else {
            unreachable!()
        };
        info.secret_shops = vec![bota_proto::ShopZoneView {
            pos: Vec2::from_ints(200, 200),
            corners: [(100, 100), (300, 100), (300, 300), (100, 300)]
                .map(|(x, y)| Vec2::from_ints(x, y))
                .to_vec(),
        }];
        let mut app = a_silent_app();
        app.my_slot = Some(SlotId(0));
        app.handle(start);
        app.handle(snapshot_of(1, vec![body.clone()], vec![player.clone()]));
        assert!(!app.at_secret_shop());
        assert!(!app.unit_at_secret_shop(body.id));
        // Prediction reads the same transmitted shop as the access indicator.
        let view = a_tick(1, vec![body], vec![player.clone()]);
        assert!(!crate::shop::purchase_fits(
            &view,
            &player,
            app.statics().expect("match statics"),
            ItemId::DEMON_EDGE
        ));
        assert_eq!(
            crate::shop::purchase_fits(
                &view,
                &player,
                app.statics().expect("match statics"),
                ItemId::BOOTS
            ),
            !courier,
            "only the normal-respawn kit supplies inventory space with a full stash"
        );
    }
}

#[test]
fn quick_buy_refuses_an_excess_copy_with_a_message_and_denial_cue() {
    let mut app = a_started_app();
    for _ in 0..crate::MAX_QUICK_BUY_TARGETS {
        app.set_quick_buy(ItemId::BOOTS.0, true);
    }
    app.set_quick_buy(ItemId::BOOTS.0, true);
    assert_eq!(app.quick_buy.targets().len(), crate::MAX_QUICK_BUY_TARGETS);
    assert_eq!(
        app.reject.as_ref().map(|(why, _)| why),
        Some(&crate::Refused::QuickBuyFull)
    );
    assert!(
        app.cues
            .iter()
            .any(|cue| cue.kind == crate::CueKind::QuickBuyFull)
    );
    app.set_quick_buy(ItemId::CLARITY.0, false);
    assert_eq!(
        app.quick_buy.targets(),
        &[ItemId::CLARITY.0],
        "replacement still works at the bound"
    );
}

#[test]
fn assist_gold_floats_over_its_recipient_when_the_victim_is_unseen() {
    use bota_proto::{GoldAward, GoldAwardKind};
    let (mut app, us, victim) = a_duel_app();
    assert!(app.view().unwrap().unit(victim).is_none());
    app.handle(bota_proto::ServerMsg::Events {
        tick: 10,
        events: vec![EventKind::Died {
            credited_hero: None,
            unit: victim,
            killer: None,
            denied: false,
            gold: 0,
            bounty: Some(345),
            assists: 1,
            awards: Some(Box::new(vec![
                GoldAward {
                    recipient: SlotId(0),
                    team: Team::Radiant,
                    kind: GoldAwardKind::AssistGold,
                    amount: 77,
                    gross: 77,
                },
                GoldAward {
                    recipient: SlotId(1),
                    team: Team::Dire,
                    kind: GoldAwardKind::AssistGold,
                    amount: 99,
                    gross: 99,
                },
            ])),
            bounty_gross: None,
        }],
    });
    let gold: Vec<_> = app
        .floaters
        .iter()
        .filter(|floater| floater.kind == crate::ui::app::FloaterKind::Gold)
        .map(|floater| (floater.unit, floater.amount))
        .collect();
    assert_eq!(
        gold,
        [(us, 77)],
        "only the watched recipient's actual credit is presented"
    );
}

#[test]
fn shared_kill_gold_floats_over_its_recipient_when_no_hero_lands_the_last_blow() {
    use bota_proto::{GoldAward, GoldAwardKind};
    let (mut app, us, victim) = a_duel_app();
    app.handle(bota_proto::ServerMsg::Events {
        tick: 10,
        events: vec![EventKind::Died {
            credited_hero: None,
            unit: victim,
            killer: None,
            denied: false,
            gold: 0,
            bounty: Some(133),
            assists: 0,
            awards: Some(Box::new(vec![GoldAward {
                recipient: SlotId(0),
                team: Team::Radiant,
                kind: GoldAwardKind::KillBounty,
                amount: 133,
                gross: 133,
            }])),
            bounty_gross: None,
        }],
    });
    let gold: Vec<_> = app
        .floaters
        .iter()
        .filter(|floater| floater.kind == crate::ui::app::FloaterKind::Gold)
        .map(|floater| (floater.unit, floater.amount))
        .collect();
    assert_eq!(gold, [(us, 133)]);
}

#[test]
fn a_credited_tower_kill_names_the_hero_but_tracks_the_physical_attacker() {
    let (mut app, us, victim) = a_duel_app();
    let tower = EntityId {
        idx: 9,
        generation: 1,
    };
    let mut view = app.view().unwrap().clone();
    view.tick += 1;
    let mut enemy = owned(2, UnitKind::Hero, Some(SlotId(1)));
    enemy.team = Team::Dire;
    view.units.push(enemy);
    view.units.push(owned(9, UnitKind::Tower, None));
    app.handle(bota_proto::ServerMsg::Snapshot { view });
    app.handle(bota_proto::ServerMsg::Events {
        tick: 11,
        events: vec![EventKind::Died {
            unit: victim,
            killer: Some(tower),
            denied: false,
            gold: 0,
            bounty: Some(370),
            assists: 0,
            awards: None,
            credited_hero: Some(Box::new(us)),
            bounty_gross: None,
        }],
    });
    assert!(
        matches!(
            app.feed.last().unwrap().kind,
            FeedKind::HeroDied {
                killer: Some(Killer::Seat(SlotId(0))),
                ..
            }
        ),
        "the public announcement names the credited hero"
    );
    assert_eq!(
        app.session()
            .unwrap()
            .entity(victim)
            .unwrap()
            .last_death
            .unwrap()
            .killer,
        Some(tower),
        "the physical death observation retains its meaning"
    );
    assert!(
        app.cues
            .iter()
            .any(|cue| cue.kind == crate::ui::app::CueKind::HeroKill)
    );
}

#[test]
fn scenery_reconnect_keeps_the_original_scenery_for_players_and_spectators() {
    for slots in [
        [Some(SlotId(0)), Some(SlotId(0))],
        [None, None],
        [None, Some(SlotId(0))],
    ] {
        let mut app = App::new(crate::Source::Live(Box::<HangingUp>::default()));
        assert_eq!(app.scenery_map(), None);
        for (slot, trees) in slots
            .into_iter()
            .zip([vec![Vec2::from_ints(100, 100)], Vec::new()])
        {
            app.handle(bota_proto::ServerMsg::Welcome {
                player_id: bota_proto::PlayerId(1),
                slot,
                tick_rate: 30,
                mode: bota_proto::TickMode::Realtime,
            });
            app.handle(bota_proto::ServerMsg::Scenery {
                map: bota_proto::MapId(0),
                trees,
            });
            assert_eq!(app.scenery_map(), Some(bota_proto::MapId(0)));
        }
        assert!(
            app.lost,
            "a reconnect cannot replace previously used scenery"
        );
        assert!(
            matches!(app.feed.last().map(|line| &line.kind), Some(FeedKind::ProtocolBroken { why }) if why == "server told another scenery")
        );
    }
}

#[test]
fn scenery_map_comes_from_match_start_when_no_scenery_was_announced() {
    let mut app = a_silent_app();
    assert_eq!(app.scenery_map(), None);
    app.handle(a_match_start());
    assert_eq!(app.scenery_map(), Some(bota_proto::MapId(0)));
}

#[test]
fn shop_context_uses_transmitted_geometry_for_hero_courier_and_universal_purchase() {
    let custom = Vec2::from_ints(200, 200);
    let away = Vec2::from_ints(5000, 5000);
    let compiled = bota_core::DOTA_SECRET_SHOPS[0].pos;
    for (name, hero_at, hero_hp, courier_at, courier_hp, universal, physical, fits) in [
        ("hero", custom, 600, away, 600, false, true, true),
        ("courier", away, 600, custom, 600, false, true, true),
        ("dead hero", custom, 0, away, 600, false, false, false),
        ("dead courier", away, 600, custom, 0, false, false, false),
        (
            "compiled zone is not this match's",
            compiled,
            600,
            away,
            600,
            false,
            false,
            false,
        ),
        ("universal", away, 600, away, 600, true, false, true),
    ] {
        let mut hero = a_unit();
        hero.pos = hero_at;
        hero.hp = hero_hp;
        let mut courier = owned(4, UnitKind::Courier, Some(SlotId(0)));
        courier.hero = None;
        courier.items.truncate(6);
        courier.pos = courier_at;
        courier.hp = courier_hp;
        let mut player = a_player();
        player.unit = Some(hero.id);
        let mut start = a_match_start();
        if let bota_proto::ServerMsg::MatchStart { info } = &mut start {
            info.terrain_cells = bota_core::rules::GRID_CELLS as u32;
            let cells = info.terrain_cells * info.terrain_cells;
            info.terrain_rle = vec![
                (u16::MAX, 0x80),
                ((cells - u32::from(u16::MAX)) as u16, 0x80),
            ];
            info.rules.universal_shop = universal;
            info.secret_shops = vec![bota_proto::ShopZoneView {
                pos: custom,
                corners: [(100, 100), (300, 100), (300, 300), (100, 300)]
                    .map(|(x, y)| Vec2::from_ints(x, y))
                    .to_vec(),
            }];
        }
        let mut app = a_silent_app();
        app.my_slot = Some(SlotId(0));
        app.handle(start);
        app.handle(snapshot_of(1, vec![hero, courier], vec![player]));
        assert!(!app.lost, "{name}: the stream is valid");
        assert_eq!(app.at_secret_shop(), physical, "{name}: physical access");
        assert_eq!(
            app.secret_shop_accessible(),
            physical || universal,
            "{name}: universal access"
        );
        let view = app.view().expect("a snapshot");
        assert_eq!(
            crate::purchase_fits(
                view,
                &view.players[0],
                app.statics().unwrap(),
                ItemId::DEMON_EDGE
            ),
            fits,
            "{name}: purchase prediction uses the same carrier/shop facts"
        );
    }
}

#[test]
fn shop_context_home_access_and_placement_use_the_transmitted_fountain_and_radius() {
    for (position, in_shop) in [
        (Vec2::from_ints(200, 200), true),
        (Vec2::from_ints(1500, 200), false),
    ] {
        let mut start = a_match_start();
        if let bota_proto::ServerMsg::MatchStart { info } = &mut start {
            info.fountains[0] = Vec2::from_ints(200, 200);
            info.rules.shop_range = bota_core::rules::SHOP_RANGE + 100;
        }
        let mut hero = a_unit();
        hero.pos = position;
        let mut player = a_player();
        player.unit = Some(hero.id);
        player.stash = Some(vec![Some(an_item(None, 0, 0, None)); 6]);
        let mut app = a_silent_app();
        app.my_slot = Some(SlotId(0));
        app.handle(start);
        app.handle(snapshot_of(1, vec![hero], vec![player]));
        assert!(!app.lost, "the stream is valid");
        assert_eq!(
            app.at_home_shop(),
            in_shop,
            "home shop access follows the match"
        );
        let view = app.view().unwrap();
        assert_eq!(
            crate::purchase_fits(
                view,
                &view.players[0],
                app.statics().unwrap(),
                ItemId::IRON_BRANCH
            ),
            in_shop,
            "a full stash permits a purchase only into an eligible hero bag"
        );
    }
}

/// The middle of the match's map's first home shop volume: where a courier reaches the stash.
fn a_home_shop_spot() -> Vec2 {
    let corners = bota_core::map_of(bota_proto::MapId(0)).home_shops[0].corners;
    let count = corners.len() as i32;
    let sum = |axis: fn(&Vec2) -> i32| corners.iter().map(axis).sum::<i32>() / count;
    Vec2::from_ints(sum(|at| at.x.to_int()), sum(|at| at.y.to_int()))
}

fn home_context_app(hero_at: Vec2, courier_at: Vec2, dead: bool) -> App {
    let mut start = a_match_start();
    if let bota_proto::ServerMsg::MatchStart { info } = &mut start {
        info.fountains[0] = a_home_shop_spot();
        info.rules.shop_range = 64;
    }
    let mut hero = a_unit();
    hero.pos = hero_at;
    if dead {
        hero.hp = 0;
    }
    let mut courier = owned(4, UnitKind::Courier, Some(SlotId(0)));
    courier.hero = None;
    courier.items.truncate(6);
    courier.pos = courier_at;
    let mut player = a_player();
    player.unit = Some(hero.id);
    player.respawn_left = if dead { 30 } else { 0 };
    let mut built = an_item(None, 0, 0, None);
    built.id = ItemId::BRACER;
    built.disassembly = Some(bota_proto::Disassembly::Window { ticks_left: 300 });
    player.stash.as_mut().unwrap()[0] = Some(built);
    let mut app = a_silent_app();
    app.my_slot = Some(SlotId(0));
    app.handle(start);
    app.handle(snapshot_of(1, vec![hero, courier], vec![player]));
    assert!(!app.lost, "valid shop context");
    app
}

#[test]
fn shop_context_home_indicator_includes_a_courier_without_the_hero() {
    let app = home_context_app(Vec2::from_ints(5000, 5000), a_home_shop_spot(), false);
    assert!(
        app.at_home_shop(),
        "the owner's courier provides physical home access"
    );
    let context = app.shop_context().unwrap();
    assert!(!context.hero.unwrap().shops.base);
    assert!(context.courier.unwrap().shops.base);
    assert!(
        !app.stash_accessible(),
        "a courier at base does not let the remote living hero retrieve the stash"
    );
}

#[test]
fn shop_context_stash_disassembly_uses_the_commanded_carriers_announced_home() {
    let mut app = home_context_app(Vec2::from_ints(5000, 5000), a_home_shop_spot(), false);
    app.act(crate::Intent::SelectCourier);
    assert!(
        app.can_disassemble(BAG_SLOTS),
        "the courier reaches this match's stash"
    );
    app.act(crate::Intent::SelectHero);
    assert!(
        !app.can_disassemble(BAG_SLOTS),
        "the commanded hero is away"
    );
}

#[test]
fn shop_context_dead_hero_has_no_physical_home_access_but_can_buy_into_stash() {
    let app = home_context_app(a_home_shop_spot(), Vec2::from_ints(5000, 5000), true);
    assert!(!app.at_home_shop(), "a dead body is not a physical carrier");
    let view = app.view().unwrap();
    assert!(
        crate::purchase_fits(
            view,
            &view.players[0],
            app.statics().unwrap(),
            ItemId::IRON_BRANCH
        ),
        "base purchases remain possible into the stash during death"
    );
    assert!(
        app.can_disassemble(BAG_SLOTS),
        "the server permits stash disassembly during death"
    );
}

#[test]
fn an_attack_click_resolves_a_ground_item_to_its_handle() {
    use crate::ui::Intent;
    let mut app = a_started_app();
    let hero = owned(1, UnitKind::Hero, Some(SlotId(0)));
    let id = hero.id;
    let mut view = a_tick(10, vec![hero], vec![a_seat(SlotId(0), Some(id))]);
    let item = EntityId {
        idx: 21,
        generation: 1,
    };
    view.loot.push(bota_proto::LootView {
        level: 1,
        id: item,
        pos: Vec2::from_ints(1000, 1000),
        item: ItemId::AEGIS,
        charges: None,
        seen_by: None,
    });
    app.handle(bota_proto::ServerMsg::Snapshot { view });
    app.act(Intent::AttackAt {
        at: (1000.0, 1000.0),
        unit: None,
    });
    assert_eq!(
        app.shown_orders.last().map(|shown| shown.order),
        Some(Order::Attack {
            target: Target::Unit(item)
        })
    );
}

#[test]
fn aiming_a_physical_banner_uses_its_own_upgrade_level() {
    for (level, radius) in [(1, 600), (2, 900), (3, 1200)] {
        let mut app = a_started_app();
        let mut hero = owned(1, UnitKind::Hero, Some(SlotId(0)));
        let mut banner = an_item(Some(1), 0, 0, Some(Aim::Point));
        banner.id = ItemId::ROSHANS_BANNER;
        banner.level = level;
        hero.items = vec![Some(banner)];
        let id = hero.id;
        app.my_slot = Some(SlotId(0));
        app.handle(snapshot_of(
            10,
            vec![hero],
            vec![a_seat(SlotId(0), Some(id))],
        ));
        assert_eq!(app.area_of(Slot::Item(0)), radius);
    }
}

#[test]
fn a_declared_delayed_roar_windup_is_accepted_but_a_longer_one_breaks_the_stream() {
    let mut boss = a_unit();
    boss.kind = UnitKind::Roshan;
    boss.hero = None;
    boss.owner = None;
    boss.team = Team::Neutral;
    boss.neutral_creep = Some(bota_core::NeutralKind::Roshan.id());
    boss.statuses.bits = StatusFlags::CASTING | StatusFlags::STUNNED;
    for (ticks, accepted) in [(15, true), (16, false)] {
        let mut app = a_started_app();
        let mut boss = boss.clone();
        boss.cast = Some(bota_proto::CastView {
            ability: Some(bota_core::NeutralAbility::RevengeRoar.id()),
            goes_off_in: ticks,
        });
        app.handle(snapshot_of(1, vec![boss], vec![a_seat(SlotId(0), None)]));
        assert_eq!(!app.lost, accepted, "declared windup boundary {ticks}");
    }
}

#[test]
fn a_boss_roaring_out_of_sight_announces_globally_without_a_position_or_hidden_handle() {
    let (mut app, _, _) = a_duel_app();
    app.cues.clear();
    app.handle(bota_proto::ServerMsg::Events {
        tick: 10,
        events: vec![EventKind::BossRoared {
            objective: bota_proto::ObjectiveKind::Roshan,
            team: Team::Radiant,
        }],
    });
    app.pump(0.0);
    let cue = app
        .cues
        .iter()
        .find(|c| c.kind == crate::ui::app::CueKind::BossRoar)
        .expect("global roar sound cue");
    assert_eq!(cue.at, None);
    assert_eq!(cue.target, None);
    assert_eq!(cue.hero, None);
    assert!(
        app.feed
            .iter()
            .any(|line| matches!(line.kind, FeedKind::BossRoared { .. }))
    );
}

#[test]
fn forced_height_interpolates_with_the_body_and_snaps_when_a_displacement_is_a_jump() {
    use bota_proto::{ForcedPhase, ForcedView};
    let mut old = a_unit();
    old.pos = Vec2::from_ints(1000, 1000);
    old.forced = Some(ForcedView {
        ability: bota_core::NeutralAbility::GrabAndThrow.id(),
        phase: ForcedPhase::Airborne,
        height: Fixed::ZERO,
        inflictor: Some(bota_proto::Inflictor::Ability(
            bota_core::NeutralAbility::GrabAndThrow.id(),
        )),
    });
    let mut new = old.clone();
    new.pos = Vec2::from_ints(1100, 1000);
    new.forced.as_mut().expect("motion").height = Fixed::from_int(100);
    let prev = a_tick(1, vec![old], vec![]);
    let next = a_tick(2, vec![new.clone()], vec![]);
    let body = crate::ui::smooth::bodies(&next, Some(&prev), 0.5);
    assert_eq!(body[0].x, 1050.0);
    assert_eq!(body[0].height, 50.0);
    new.pos = Vec2::from_ints(2000, 1000);
    let jumped = a_tick(2, vec![new], vec![]);
    let body = crate::ui::smooth::bodies(&jumped, Some(&prev), 0.5);
    assert_eq!(body[0].x, 2000.0);
    assert_eq!(body[0].height, 100.0);
}

#[test]
fn forced_motion_and_channel_snapshots_reject_unknown_abilities_heights_and_incompatible_status() {
    use bota_proto::{ChannelView, ForcedPhase, ForcedView};
    let throw = bota_core::NeutralAbility::GrabAndThrow.id();
    let body = a_unit();
    for (phase, height, ability, stunned, accepted) in [
        (ForcedPhase::Held, 0, throw, true, true),
        (ForcedPhase::Held, 1, throw, true, false),
        (ForcedPhase::Airborne, 100, throw, true, true),
        (ForcedPhase::Airborne, 101, throw, true, false),
        (ForcedPhase::Airborne, -1, throw, true, false),
        (ForcedPhase::Airborne, 50, AbilityId::MEAT_HOOK, true, false),
        (ForcedPhase::Airborne, 50, throw, false, false),
    ] {
        let mut app = a_started_app();
        let mut body = body.clone();
        body.forced = Some(ForcedView {
            ability,
            phase,
            height: Fixed::from_int(height),
            inflictor: Some(bota_proto::Inflictor::Ability(ability)),
        });
        body.statuses.bits = if stunned { StatusFlags::STUNNED } else { 0 };
        app.handle(snapshot_of(
            1,
            vec![body.clone()],
            vec![a_seat(SlotId(0), Some(body.id))],
        ));
        assert_eq!(!app.lost, accepted, "phase={phase:?} height={height}");
    }
    let duration = bota_core::ability_def(throw).expect("Throw").duration;
    for (ability, elapsed, channeling, accepted) in [
        (throw, duration, true, true),
        (throw, duration + 1, true, false),
        (throw, 0, false, false),
        (AbilityId::MEAT_HOOK, 0, true, false),
    ] {
        let mut app = a_started_app();
        let mut body = body.clone();
        body.channel = Some(ChannelView { ability, elapsed });
        body.statuses.bits = if channeling {
            StatusFlags::CHANNELLING
        } else {
            0
        };
        app.handle(snapshot_of(
            1,
            vec![body.clone()],
            vec![a_seat(SlotId(0), Some(body.id))],
        ));
        assert_eq!(
            !app.lost, accepted,
            "channel ability={ability:?} elapsed={elapsed}"
        );
    }
}

#[test]
fn f07_review_shop_access_and_placement_use_the_same_primary_courier() {
    for (at, hp, available) in [
        (Vec2::from_ints(500, 500), 600, false),
        (Vec2::from_ints(200, 200), 600, true),
        (Vec2::from_ints(200, 200), 0, false),
    ] {
        let mut app = a_silent_app();
        app.my_slot = Some(SlotId(0));
        let mut start = a_match_start();
        let bota_proto::ServerMsg::MatchStart { info } = &mut start else {
            unreachable!()
        };
        info.secret_shops = vec![bota_proto::ShopZoneView {
            pos: Vec2::from_ints(200, 200),
            corners: vec![
                Vec2::from_ints(100, 100),
                Vec2::from_ints(300, 100),
                Vec2::from_ints(300, 300),
                Vec2::from_ints(100, 300),
            ],
        }];
        app.handle(start);
        let hero = owned(1, UnitKind::Hero, Some(SlotId(0)));
        let mut first = owned(2, UnitKind::Courier, Some(SlotId(0)));
        first.pos = at;
        first.hp = hp;
        first.items = vec![None; 6];
        let mut second = first.clone();
        second.id.idx = 3;
        second.hp = 600;
        second.pos = Vec2::from_ints(200, 200);
        let mut player = a_seat(SlotId(0), Some(hero.id));
        player.gold = Some(10000);
        app.handle(snapshot_of(1, vec![hero, first, second], vec![player]));
        assert_eq!(
            app.at_secret_shop(),
            available,
            "only the personal courier used by placement grants access"
        );
        assert_eq!(
            app.purchase_availability(ItemId::DEMON_EDGE.0)
                == crate::PurchaseAvailability::Available,
            available
        );
    }
}

#[test]
fn mega_creeps_sound_globally_and_at_the_public_enemy_ancient() {
    let (mut app, _, _) = a_duel_app();
    app.cues.clear();
    app.handle(bota_proto::ServerMsg::Events {
        tick: 10,
        events: vec![EventKind::MegaCreeps {
            team: Team::Radiant,
        }],
    });
    app.pump(0.0);
    assert_eq!(
        app.cues.len(),
        2,
        "the 2D stinger and the enemy Ancient's horn"
    );
    assert_eq!(app.cues[0].at, None);
    assert_eq!(
        app.cues[1].at,
        Some((
            bota_core::rules::DIRE_ANCIENT_POS.x.to_f32(),
            bota_core::rules::DIRE_ANCIENT_POS.y.to_f32()
        ))
    );
    assert!(
        app.cues
            .iter()
            .all(|cue| cue.target.is_none() && cue.hero.is_none()),
        "no hidden unit handles"
    );
}

/// The Scan facts a seat is told, as the server tells them every batch once its side scanned.
fn scan_fact(
    team: Team,
    charges: u8,
    next_charge_in: Option<u32>,
    radars: Vec<bota_proto::RadarView>,
) -> EventKind {
    EventKind::Scan {
        team,
        charges,
        next_charge_in,
        radars,
    }
}

fn a_radar(at: Vec2, ticks_left: u32, found: bool) -> bota_proto::RadarView {
    bota_proto::RadarView {
        at,
        ticks_left,
        found,
    }
}

#[test]
fn a_seat_knows_its_scan_from_the_clock_until_told() {
    let (mut app, us, theirs) = a_duel_app();
    let mut enemy = a_seat(SlotId(1), Some(theirs));
    enemy.team = Team::Dire;
    enemy.hero = HeroId::SHADOW_FIEND;
    // The duel stands at tick 10: the views go on from there.
    let mut radiant_eyes = a_tick(
        11,
        vec![owned(1, UnitKind::Hero, Some(SlotId(0)))],
        vec![a_seat(SlotId(0), Some(us)), enemy],
    );
    app.handle(bota_proto::ServerMsg::Snapshot {
        view: radiant_eyes.clone(),
    });
    app.pump(0.0);
    let schedule = bota_core::rules::Schedule::of(app.pregame_ticks());
    let own = app.scan().expect("one's own side's Scan is known");
    assert_eq!(
        own.ledger,
        bota_core::ScanLedger::pregame(schedule),
        "no charge before the first, the clock alone says"
    );
    assert!(own.radars.is_empty());
    radiant_eyes.tick = 12;
    app.handle(bota_proto::ServerMsg::Snapshot { view: radiant_eyes });
    app.pump(0.0);
    app.handle(bota_proto::ServerMsg::Events {
        tick: 12,
        events: vec![scan_fact(
            Team::Radiant,
            1,
            Some(500),
            vec![a_radar(Vec2::from_ints(5, 5), 200, true)],
        )],
    });
    let told = app.scan().expect("told");
    assert_eq!(told.ledger.charges, 1);
    assert_eq!(told.ledger.next_charge, Some(12 + 500));
    assert_eq!(told.radars.len(), 1);
    assert!(
        app.session()
            .expect("a session")
            .recent_events()
            .iter()
            .all(|event| !matches!(event.kind, EventKind::Scan { .. })),
        "a restated fact is no happening"
    );
}

#[test]
fn the_sounds_of_a_scan_are_one_at_its_placing_and_one_at_each_look_to_its_own_side_alone() {
    let (mut app, _, _) = a_duel_app();
    app.cues.clear();
    let at = Vec2::from_ints(5, 5);
    let batches = [
        // Placed, the tick after; then thirty ticks into its life, the second look.
        (3, vec![a_radar(at, 239, false)]),
        (4, vec![a_radar(at, 238, false)]),
        (5, vec![a_radar(at, 210, true)]),
    ];
    for (tick, radars) in batches {
        app.handle(bota_proto::ServerMsg::Events {
            tick,
            events: vec![scan_fact(Team::Radiant, 1, Some(500), radars)],
        });
        app.pump(0.0);
    }
    let kinds: Vec<_> = app.cues.iter().map(|cue| cue.kind).collect();
    assert_eq!(
        kinds,
        [
            CueKind::ScanActivated,
            CueKind::ScanLooked { found: false },
            CueKind::ScanLooked { found: true },
        ]
    );
    app.cues.clear();
    app.handle(bota_proto::ServerMsg::Events {
        tick: 6,
        events: vec![scan_fact(
            Team::Dire,
            1,
            Some(500),
            vec![a_radar(at, 239, true)],
        )],
    });
    app.pump(0.0);
    assert!(app.cues.is_empty(), "the other side's scan makes no sound");
}

#[test]
fn two_scans_of_one_side_at_one_point_each_sound_their_placing_and_their_looks() {
    let (mut app, _, _) = a_duel_app();
    app.cues.clear();
    let at = Vec2::from_ints(5, 5);
    let batches = [
        (3, vec![a_radar(at, 239, false)]),
        // The second scan is placed on the first one's point while the first looks.
        (4, vec![a_radar(at, 238, false), a_radar(at, 239, true)]),
        // The first one's second look, the second's none yet.
        (5, vec![a_radar(at, 210, false), a_radar(at, 238, true)]),
        // The first one is over.
        (6, vec![a_radar(at, 237, true)]),
    ];
    for (tick, radars) in batches {
        app.handle(bota_proto::ServerMsg::Events {
            tick,
            events: vec![scan_fact(Team::Radiant, 0, Some(500), radars)],
        });
        app.pump(0.0);
    }
    let kinds: Vec<_> = app.cues.iter().map(|cue| cue.kind).collect();
    assert_eq!(
        kinds,
        [
            CueKind::ScanActivated,
            CueKind::ScanLooked { found: false },
            CueKind::ScanActivated,
            CueKind::ScanLooked { found: true },
            CueKind::ScanLooked { found: false },
        ]
    );
}

/// The reach drawn for a Blink Dagger takes the cast range bonus of an Aether Lens shown carried,
/// as the server lengthens the blink: 1,200 and 225.
#[test]
fn an_aether_lens_lengthens_the_drawn_reach_of_a_blink_dagger() {
    use crate::ui::slots::Slot;
    let (mut app, ..) = an_app_with_an_item_and_allies(ItemId::BLINK_DAGGER);
    let blink = bota_core::item_def(ItemId::BLINK_DAGGER)
        .expect("a dagger")
        .cast_range;
    assert_eq!(app.reach_of(Slot::Item(0)), blink, "the dagger's own");
    let mut hero = owned(1, UnitKind::Hero, Some(SlotId(0)));
    hero.items = [ItemId::BLINK_DAGGER, ItemId::AETHER_LENS]
        .into_iter()
        .map(|item| {
            Some(ItemView {
                id: item,
                aim: bota_core::item_def(item).and_then(|def| def.aim),
                range: bota_core::item_def(item).map_or(0, |def| def.cast_range),
                ..an_item(None, 0, 0, None)
            })
        })
        .collect();
    let id = hero.id;
    app.handle(snapshot_of(
        11,
        vec![hero],
        vec![a_seat(SlotId(0), Some(id))],
    ));
    // 7.42: the lens's "Cast Range bonus decreased from +225 to +200".
    assert_eq!(app.reach_of(Slot::Item(0)), blink + 200);
}

#[test]
fn order_legality_ledger_replaces_same_tick_orders_and_forgets_rejections() {
    use crate::order_legality::pseudo_queue::PseudoQueue;
    use crate::{ControlledUnit, IssuedOrder};
    let mut unit = a_unit();
    unit.abilities.push(an_ability(1, 0, 50, false, false));
    unit.cast = Some(bota_proto::CastView {
        ability: Some(AbilityId::MEAT_HOOK),
        goes_off_in: 10,
    });
    let cast = IssuedOrder::hero(Order::Cast {
        slot: AbilitySlot(0),
        target: Target::Pos(unit.pos),
    });
    let mut ledger = PseudoQueue::default();
    ledger.observe(Some(&unit), None);
    ledger.give(1, cast, 10, &unit);
    ledger.give(2, cast, 10, &unit);
    assert!(
        !ledger.waits(1),
        "same-tick replacement must roll back the earlier issue"
    );
    assert!(ledger.waits(2));
    assert_eq!(ledger.owed(ControlledUnit::Hero).len(), 1);
    ledger.reject(2);
    assert!(ledger.owed(ControlledUnit::Hero).is_empty());
    ledger.give(3, cast, 11, &unit);
    unit.hp = 0;
    ledger.observe(Some(&unit), None);
    assert!(!ledger.waits(3), "death clears the previous body's debt");
}

#[test]
fn order_legality_reservations_keep_pending_mana_and_item_slots_until_a_halt() {
    use crate::order_legality::{Reservations, pseudo_queue::PseudoQueue};
    use crate::{ControlledUnit, IssuedOrder};
    let mut unit = a_unit();
    let mut first = an_ability(1, 0, 100, false, false);
    first.id = AbilityId::RAZE_NEAR;
    unit.abilities.push(first);
    unit.cast = Some(bota_proto::CastView {
        ability: Some(first.id),
        goes_off_in: 10,
    });
    let mut ledger = PseudoQueue::default();
    ledger.observe(Some(&unit), None);
    ledger.give(
        1,
        IssuedOrder::hero(Order::Put {
            slot: ItemSlot(2),
            target: Target::None,
        }),
        1,
        &unit,
    );
    let reserved = Reservations::of(&unit, ledger.owed(ControlledUnit::Hero));
    assert!(reserved.names(2));
    assert!(!reserved.allows_take());
    assert!(!reserved.allows_cast(149, AbilityId::MEAT_HOOK, 50, true));
    assert!(reserved.allows_cast(150, AbilityId::MEAT_HOOK, 50, true));
    assert!(
        !reserved.allows_cast(300, first.id, 100, false),
        "the spell in hand is ahead of itself"
    );
    ledger.give(
        2,
        IssuedOrder::hero(Order::Move {
            target: Target::None,
        }),
        2,
        &unit,
    );
    unit.cast = None;
    ledger.observe(Some(&unit), None);
    let free = Reservations::of(&unit, ledger.owed(ControlledUnit::Hero));
    assert!(!free.names(2));
    assert!(free.allows_take());
    assert!(free.allows_cast(50, AbilityId::MEAT_HOOK, 50, true));
}

#[test]
fn order_legality_slot_hints_require_proven_resources_and_accept_a_stored_rune() {
    let ability = an_ability(1, 0, 1, false, false);
    assert!(!ability_look(Some(&ability), 1).usable);
    assert!(ability_look(Some(&ability), 2).usable);
    let negative = an_ability(1, 0, -1, false, false);
    assert!(!ability_look(Some(&negative), 100).usable);
    let mut bottle = an_item(Some(0), 0, 0, Some(Aim::Own));
    bottle.id = ItemId::BOTTLE;
    bottle.rune = Some(bota_proto::StoredRune {
        kind: bota_proto::RuneKind::Haste,
        ticks_left: Some(100),
    });
    assert!(item_look(Some(&bottle), 0, 0).usable);
    bottle.rune = None;
    assert!(!item_look(Some(&bottle), 0, 0).usable);
}

#[test]
fn action_phase_snapshots_reject_elapsed_time_for_idle() {
    for (elapsed, accepted) in [(0, true), (1, false)] {
        let mut app = a_started_app();
        let mut body = a_unit();
        body.action_phase = Some(bota_proto::ActionPhaseView {
            phase: bota_proto::UnitActionPhase::IdleMove,
            elapsed,
        });
        app.handle(snapshot_of(
            1,
            vec![body.clone()],
            vec![a_seat(SlotId(0), Some(body.id))],
        ));
        assert_eq!(!app.lost, accepted);
    }
}

mod damage_numbers {
    use super::*;
    use crate::ui::app::FloaterKind;
    use bota_proto::DamageKind;

    /// A blow on the enemy hero `later` match ticks after the last tick, as the server tells it.
    struct Scene {
        app: App,
        us: EntityId,
        theirs: EntityId,
    }

    impl Scene {
        /// An enemy hero in sight, the watched hero's blows on it.
        fn new() -> Self {
            let (mut app, us, theirs) = a_duel_app();
            let mut view = app.view().expect("a view").clone();
            view.tick += 1;
            let mut enemy = owned(2, UnitKind::Hero, Some(SlotId(1)));
            enemy.team = Team::Dire;
            view.units.push(enemy);
            app.handle(bota_proto::ServerMsg::Snapshot { view });
            Scene { app, us, theirs }
        }

        fn window(&self) -> u32 {
            self.app.damage_window_ticks()
        }

        fn deal(&mut self, later: u32, amount: i32, kind: DamageKind, critical: bool) {
            // Each blow is a tick of its own: the stream tells a tick's events once.
            let mut view = self.app.view().expect("a view").clone();
            view.tick += later;
            let tick = view.tick;
            self.app.handle(bota_proto::ServerMsg::Snapshot { view });
            self.app.handle(bota_proto::ServerMsg::Events {
                tick,
                events: vec![EventKind::Damaged {
                    source: Some(self.us),
                    target: self.theirs,
                    amount,
                    kind,
                    inflictor: None,
                    removal: false,
                    critical,
                }],
            });
        }

        fn blow(&mut self, later: u32, amount: i32, kind: DamageKind) {
            self.deal(later, amount, kind, false);
        }

        fn numbers(&self) -> Vec<(FloaterKind, i32)> {
            self.app
                .floaters
                .iter()
                .map(|f| (f.kind, f.amount))
                .collect()
        }
    }

    #[test]
    fn five_ticks_inside_the_window_float_one_number_with_their_sum() {
        let mut scene = Scene::new();
        for amount in [10, 20, 30, 40, 50] {
            scene.blow(6, amount, DamageKind::Magical);
            scene.app.tick_effects(0.2);
        }
        assert_eq!(scene.numbers(), [(FloaterKind::Magic, 150)]);
    }

    #[test]
    fn a_joined_number_lives_again_but_goes_on_climbing_from_where_it_is() {
        let mut scene = Scene::new();
        scene.blow(1, 10, DamageKind::Magical);
        scene.app.tick_effects(0.5);
        scene.blow(15, 10, DamageKind::Magical);
        assert_eq!(scene.app.floaters[0].age, 0.0, "its life starts afresh");
        assert_eq!(scene.app.floaters[0].climbed, 0.5, "its climb does not");
    }

    #[test]
    fn a_blow_after_the_window_floats_a_second_number_and_the_first_finishes_its_climb() {
        let mut scene = Scene::new();
        scene.blow(1, 10, DamageKind::Magical);
        scene.app.tick_effects(1.0);
        scene.blow(scene.window(), 7, DamageKind::Magical);
        assert_eq!(
            scene.numbers(),
            [(FloaterKind::Magic, 10), (FloaterKind::Magic, 7)]
        );
        assert!(
            scene.app.floaters[0].age > 0.0,
            "the old number goes on climbing"
        );
    }

    #[test]
    fn a_blow_on_the_last_tick_of_the_window_still_joins() {
        let mut scene = Scene::new();
        scene.blow(1, 10, DamageKind::Magical);
        scene.blow(scene.window() - 1, 7, DamageKind::Magical);
        assert_eq!(scene.numbers(), [(FloaterKind::Magic, 17)]);
    }

    #[test]
    fn the_window_runs_from_the_first_blow_not_the_latest() {
        let mut scene = Scene::new();
        let third = scene.window() * 3 / 5;
        scene.blow(1, 10, DamageKind::Magical);
        scene.blow(third, 10, DamageKind::Magical);
        scene.blow(third, 10, DamageKind::Magical);
        assert_eq!(
            scene.numbers(),
            [(FloaterKind::Magic, 20), (FloaterKind::Magic, 10)]
        );
    }

    /// The same blows, every `gap` ticks, as a replay at `speed` times shows them: the frames
    /// between two ticks are as short as the speed makes them. The number each blow ends in.
    fn sums_at_replay_speed(speed: f32) -> Vec<(FloaterKind, i32)> {
        let mut scene = Scene::new();
        let gap = scene.window() * 2 / 3;
        let mut shown = Vec::new();
        for amount in [10, 20, 40] {
            scene.blow(gap, amount, DamageKind::Magical);
            shown.push(*scene.numbers().last().expect("the blow's number"));
            let seconds = gap as f32 / f32::from(scene.app.tick_rate());
            scene.app.tick_effects(seconds / speed);
        }
        shown
    }

    #[test]
    fn blows_sum_the_same_at_every_replay_speed() {
        let live = sums_at_replay_speed(1.0);
        assert_eq!(
            live,
            [
                (FloaterKind::Magic, 10),
                (FloaterKind::Magic, 30),
                (FloaterKind::Magic, 40)
            ]
        );
        for speed in [4.0, 16.0] {
            assert_eq!(sums_at_replay_speed(speed), live, "at {speed}x");
        }
    }

    #[test]
    fn a_pause_inside_the_window_does_not_close_it() {
        let mut scene = Scene::new();
        scene.blow(1, 10, DamageKind::Magical);
        // A pause: frames go on, the match does not.
        scene.app.tick_effects(1.2);
        scene.blow(3, 5, DamageKind::Magical);
        assert_eq!(scene.numbers(), [(FloaterKind::Magic, 15)]);
    }

    #[test]
    fn a_jump_forward_in_a_replay_keeps_the_seconds_it_skips_apart() {
        let mut scene = Scene::new();
        scene.blow(1, 10, DamageKind::Magical);
        // A seek delivers the next blow in the same frame, a minute of the match later.
        scene.blow(
            60 * u32::from(scene.app.tick_rate()),
            5,
            DamageKind::Magical,
        );
        assert_eq!(
            scene.numbers(),
            [(FloaterKind::Magic, 10), (FloaterKind::Magic, 5)]
        );
    }

    #[test]
    fn blows_that_took_nothing_float_no_number_and_open_no_window() {
        let mut scene = Scene::new();
        for _ in 0..5 {
            scene.blow(3, 0, DamageKind::Magical);
            scene.app.tick_effects(0.1);
        }
        assert_eq!(scene.numbers(), []);
        scene.blow(3, 9, DamageKind::Magical);
        let opened = scene.app.floaters[0].opened;
        scene.blow(scene.window() - 1, 1, DamageKind::Magical);
        assert_eq!(
            scene.numbers(),
            [(FloaterKind::Magic, 10)],
            "the window opened with the first damage, at tick {opened}"
        );
    }

    #[test]
    fn each_damage_type_sums_into_a_number_of_its_own() {
        let mut scene = Scene::new();
        for (amount, kind) in [
            (10, DamageKind::Magical),
            (20, DamageKind::Physical),
            (30, DamageKind::Pure),
            (1, DamageKind::Magical),
            (2, DamageKind::Physical),
            (3, DamageKind::Pure),
        ] {
            scene.blow(1, amount, kind);
        }
        assert_eq!(
            scene.numbers(),
            [
                (FloaterKind::Magic, 11),
                (FloaterKind::Damage, 22),
                (FloaterKind::Pure, 33)
            ]
        );
    }

    #[test]
    fn damage_to_two_units_sums_apart() {
        let mut scene = Scene::new();
        scene.blow(1, 10, DamageKind::Physical);
        let (us, theirs) = (scene.us, scene.theirs);
        (scene.us, scene.theirs) = (theirs, us);
        scene.blow(1, 5, DamageKind::Physical);
        (scene.us, scene.theirs) = (us, theirs);
        scene.blow(1, 10, DamageKind::Physical);
        assert_eq!(
            scene.numbers(),
            [(FloaterKind::Damage, 20), (FloaterKind::Damage, 5)]
        );
    }

    #[test]
    fn a_critical_strike_floats_a_number_of_its_own_that_the_sum_does_not_take_in() {
        let mut scene = Scene::new();
        scene.blow(1, 50, DamageKind::Physical);
        scene.deal(1, 160, DamageKind::Physical, true);
        scene.blow(1, 50, DamageKind::Physical);
        assert_eq!(
            scene.numbers(),
            [(FloaterKind::Damage, 100), (FloaterKind::Crit, 160)]
        );
    }

    #[test]
    fn two_critical_strikes_float_two_numbers() {
        let mut scene = Scene::new();
        scene.deal(1, 160, DamageKind::Physical, true);
        scene.deal(1, 170, DamageKind::Physical, true);
        assert_eq!(
            scene.numbers(),
            [(FloaterKind::Crit, 160), (FloaterKind::Crit, 170)]
        );
    }

    #[test]
    fn a_surviving_number_keeps_its_slot_when_an_older_type_fades_out() {
        let mut scene = Scene::new();
        scene.blow(1, 10, DamageKind::Magical);
        assert_eq!(scene.app.floaters[0].slot, 0);
        scene.app.tick_effects(0.5);
        scene.blow(15, 20, DamageKind::Physical);
        assert_eq!(scene.app.floaters[1].slot, 1);

        // The older magical number finishes its life and leaves; the physical number keeps slot 1.
        scene.app.tick_effects(0.9);
        assert_eq!(scene.numbers(), [(FloaterKind::Damage, 20)]);
        assert_eq!(
            scene.app.floaters[0].slot, 1,
            "the surviving number stays in its lane"
        );

        // A fresh blow of another type claims the vacated slot 0 beside the surviving number.
        scene.blow(15, 12, DamageKind::Pure);
        assert_eq!(
            scene
                .app
                .floaters
                .iter()
                .map(|f| (f.kind, f.slot))
                .collect::<Vec<_>>(),
            [(FloaterKind::Damage, 1), (FloaterKind::Pure, 0)]
        );
    }

    #[test]
    fn a_new_window_of_the_same_type_keeps_its_previous_numbers_slot() {
        let mut scene = Scene::new();
        scene.blow(1, 10, DamageKind::Magical);
        scene.blow(3, 20, DamageKind::Physical);
        scene.app.tick_effects(0.6);
        // Refresh physical so it outlives the first magical window.
        scene.blow(15, 5, DamageKind::Physical);
        scene.app.tick_effects(0.4);
        scene.blow(scene.window() - 15, 15, DamageKind::Magical);
        assert_eq!(
            scene
                .app
                .floaters
                .iter()
                .map(|f| (f.kind, f.amount, f.slot))
                .collect::<Vec<_>>(),
            [
                (FloaterKind::Magic, 10, 0),
                (FloaterKind::Damage, 25, 1),
                (FloaterKind::Magic, 15, 0),
            ]
        );

        // When the first magical window expires, neither the physical number nor the new magical
        // window changes slot.
        scene.app.tick_effects(0.4);
        assert_eq!(
            scene
                .app
                .floaters
                .iter()
                .map(|f| (f.kind, f.amount, f.slot))
                .collect::<Vec<_>>(),
            [(FloaterKind::Damage, 25, 1), (FloaterKind::Magic, 15, 0)]
        );
    }

    #[test]
    fn each_units_slots_start_at_zero_apart_from_other_units() {
        let mut scene = Scene::new();
        scene.blow(1, 10, DamageKind::Magical);
        scene.blow(1, 20, DamageKind::Physical);
        let (us, theirs) = (scene.us, scene.theirs);
        (scene.us, scene.theirs) = (theirs, us);
        scene.blow(1, 15, DamageKind::Physical);
        assert_eq!(
            scene
                .app
                .floaters
                .iter()
                .map(|f| (f.unit, f.kind, f.slot))
                .collect::<Vec<_>>(),
            [
                (theirs, FloaterKind::Magic, 0),
                (theirs, FloaterKind::Damage, 1),
                (us, FloaterKind::Damage, 0),
            ]
        );
    }
}
/// An app whose seat drives a Shadow Fiend of `level` with `told` as its talents.
fn a_fiend_with_talents(level: u8, told: bota_proto::TalentView) -> App {
    let mut app = a_started_app();
    let mut fiend = owned(1, UnitKind::Hero, Some(SlotId(0)));
    fiend.hero = Some(HeroId::SHADOW_FIEND);
    fiend.level = level;
    let id = fiend.id;
    let mut seat = a_seat(SlotId(0), Some(id));
    seat.level = level;
    let mut view = a_tick(10, vec![fiend], vec![seat]);
    view.talents = vec![told];
    app.handle(bota_proto::ServerMsg::Snapshot { view });
    app
}

fn last_order(app: &App) -> Option<Order> {
    app.shown_orders.last().map(|shown| shown.order)
}

fn talents_told(learned: &[u8], may_learn: &[u8], attribute_bonus: u8) -> bota_proto::TalentView {
    let set = |slots: &[u8]| {
        slots
            .iter()
            .fold(bota_proto::Talents::default(), |set, slot| {
                set.with(bota_proto::TalentSlot(*slot))
            })
    };
    bota_proto::TalentView {
        slot: SlotId(0),
        learned: set(learned),
        attribute_bonus,
        may_learn: Some(set(may_learn)),
        may_learn_attribute_bonus: Some(false),
    }
}

#[test]
fn the_left_talent_key_takes_the_left_talent_of_the_lowest_open_tier() {
    use crate::TalentSide;
    // Level 15 with nothing taken: the level-10 and the level-15 tier are both open.
    let mut app = a_fiend_with_talents(15, talents_told(&[], &[0, 1, 2, 3], 0));
    app.learn_talent_of_side(TalentSide::Left);
    assert_eq!(
        last_order(&app),
        Some(Order::LearnTalent {
            talent: bota_proto::TalentSlot(0)
        }),
        "the left key takes the level-10 tier's left talent first"
    );
    let mut app = a_fiend_with_talents(15, talents_told(&[0], &[2, 3], 0));
    app.learn_talent_of_side(TalentSide::Left);
    assert_eq!(
        last_order(&app),
        Some(Order::LearnTalent {
            talent: bota_proto::TalentSlot(2)
        }),
        "with the level-10 tier taken, the left key goes on to the level-15 tier"
    );
    let mut app = a_fiend_with_talents(15, talents_told(&[], &[0, 1, 2, 3], 0));
    app.learn_talent_of_side(TalentSide::Right);
    assert_eq!(
        last_order(&app),
        Some(Order::LearnTalent {
            talent: bota_proto::TalentSlot(1)
        }),
        "the right key takes the right talent"
    );
}

#[test]
fn a_talent_key_with_no_tier_open_tells_the_level_the_next_tier_opens_at_and_sends_nothing() {
    let mut app = a_fiend_with_talents(9, talents_told(&[], &[], 0));
    app.learn_talent_of_side(crate::TalentSide::Left);
    assert_eq!(last_order(&app), None, "nothing is asked of the server");
    assert_eq!(
        app.reject.as_ref().map(|(refused, _)| refused),
        Some(&crate::Refused::Talent(
            crate::TalentRefusal::LevelNotReached(10)
        )),
        "the refusal names the level of the lowest tier"
    );
}

#[test]
fn a_talent_asked_for_by_slot_that_is_taken_already_is_refused_as_taken() {
    let mut app = a_fiend_with_talents(15, talents_told(&[0], &[2, 3], 0));
    app.learn_talent(0);
    assert_eq!(last_order(&app), None);
    assert_eq!(
        app.reject.as_ref().map(|(refused, _)| refused),
        Some(&crate::Refused::Talent(
            crate::TalentRefusal::AlreadyLearned
        ))
    );
}

#[test]
fn the_other_talent_of_a_taken_tier_waits_for_the_late_level() {
    let mut app = a_fiend_with_talents(15, talents_told(&[0], &[2, 3], 0));
    app.learn_talent(1);
    assert_eq!(last_order(&app), None);
    assert_eq!(
        app.reject.as_ref().map(|(refused, _)| refused),
        Some(&crate::Refused::Talent(
            crate::TalentRefusal::LevelNotReached(bota_core::rules::TALENT_SECOND_LEVELS[0])
        ))
    );
}

#[test]
fn a_talent_slot_outside_the_tree_reaches_the_server_without_indexing_a_tier() {
    let mut app = a_fiend_with_talents(15, talents_told(&[], &[0, 1], 0));
    app.learn_talent(u8::MAX);
    assert_eq!(
        last_order(&app),
        Some(Order::LearnTalent {
            talent: bota_proto::TalentSlot(u8::MAX)
        })
    );
}

#[test]
fn an_attribute_bonus_above_the_cap_is_refused_without_calculating_a_level_floor() {
    let mut app = a_fiend_with_talents(30, talents_told(&[], &[], u8::MAX));
    app.learn_attribute_bonus();
    assert_eq!(
        app.reject.as_ref().map(|(refused, _)| refused),
        Some(&crate::Refused::Talent(crate::TalentRefusal::BonusComplete))
    );
}

#[test]
fn an_attribute_bonus_asked_for_below_its_level_is_refused_with_that_level_and_sends_nothing() {
    let mut app = a_fiend_with_talents(1, talents_told(&[], &[], 0));
    app.learn_attribute_bonus();
    assert_eq!(last_order(&app), None);
    assert_eq!(
        app.reject.as_ref().map(|(refused, _)| refused),
        Some(&crate::Refused::Talent(
            crate::TalentRefusal::LevelNotReached(bota_core::attribute_bonus_floor(0))
        ))
    );
}

#[test]
fn the_attribute_bonus_says_why_it_takes_nothing() {
    use crate::{TalentRefusal, attribute_refusal};
    let told = |bonus, open| bota_proto::TalentView {
        attribute_bonus: bonus,
        may_learn_attribute_bonus: Some(open),
        ..talents_told(&[], &[], 0)
    };
    assert_eq!(
        attribute_refusal(&told(0, false), 6, 0),
        Some(TalentRefusal::NoPoint),
        "the level is there, no point is unspent"
    );
    assert_eq!(
        attribute_refusal(
            &told(bota_core::rules::ATTRIBUTE_BONUS_MAX_LEVEL, false),
            30,
            3
        ),
        Some(TalentRefusal::BonusComplete),
        "every level taken"
    );
    assert_eq!(
        attribute_refusal(&told(2, false), 4, 1),
        Some(TalentRefusal::LevelNotReached(
            bota_core::attribute_bonus_floor(2)
        )),
        "the third level waits for its floor"
    );
    assert_eq!(
        attribute_refusal(&told(2, true), 6, 1),
        None,
        "the view says it can"
    );
    assert_eq!(
        attribute_refusal(&told(2, false), 6, 1),
        None,
        "a point and the level, yet closed: the hero stands dead, and no reason is told"
    );
}

#[test]
fn a_backpacked_banner_is_usable_and_ordinary_items_stay_inactive() {
    use crate::order_legality::{OrderContext, Verdict};
    use crate::ui::intent::Intent;

    let slot = crate::ui::slots::INVENTORY_SLOTS;
    for (item, expected) in [
        (ItemId::BLINK_DAGGER, None),
        (ItemId::ROSHANS_BANNER, Some(Slot::Item(slot))),
    ] {
        let mut app = a_started_app();
        let mut hero = owned(1, UnitKind::Hero, Some(SlotId(0)));
        let def = bota_core::item_def(item).unwrap();
        hero.items[usize::from(slot)] = Some(ItemView {
            id: item,
            aim: def.aim,
            range: def.cast_range,
            ..an_item(Some(1), 0, 0, None)
        });
        let hero_id = hero.id;
        app.handle(snapshot_of(
            10,
            vec![hero],
            vec![a_seat(SlotId(0), Some(hero_id))],
        ));
        app.act(Intent::Press {
            slot: Slot::Item(slot),
            ctrl: false,
        });
        assert_eq!(app.aiming, expected);

        let view = app.view().expect("the current snapshot");
        let hero = view.unit(hero_id).expect("the hero on the map");
        let demo_map = bota_core::map_of(bota_core::DEMO_ID);
        let context = OrderContext::new(
            view,
            &view.players[0],
            demo_map,
            bota_core::default_rules(demo_map),
            bota_core::Catalogue::FULL,
            false,
        );
        let order = order_for(Slot::Item(slot), Target::Pos(hero.pos));
        let verdict = if expected.is_some() {
            Verdict::Legal
        } else {
            Verdict::Illegal(bota_proto::RejectReason::WrongTargetKind)
        };
        assert_eq!(context.check(None, order, false), verdict, "{item:?}");
        assert_eq!(
            item_look(hero.items[usize::from(slot)].as_ref(), slot, hero.mana).usable,
            expected.is_some(),
            "{item:?}",
        );
    }
}

/// What a client is told of the world rests on the snapshot, which restates it whole every tick; what is
/// told only by events (the observations of the session, the feed) arrives with them. A window hidden
/// across a kill, a purchase and a level-up has its ticks folded into the newer snapshot's skipped ticks
/// and ends exactly where a client that saw every message does: the same events in the same order, the
/// same feed, the same tick. (Only the events of ticks more than MAX_SKIPPED_TICKS back are let go: see
/// the inbox's module.)
#[test]
fn a_page_hidden_across_a_kill_a_purchase_and_a_level_up_ends_where_one_that_saw_everything_does() {
    let (mut seen, us, theirs) = a_duel_app();
    let (mut away, _, _) = a_duel_app();
    for app in [&mut seen, &mut away] {
        app.handle(bota_proto::ServerMsg::Events {
            tick: 10,
            events: Vec::new(),
        });
    }
    let ours = owned(1, UnitKind::Hero, Some(SlotId(0)));
    let mut enemy = a_seat(SlotId(1), Some(theirs));
    enemy.team = Team::Dire;
    enemy.hero = HeroId::SHADOW_FIEND;
    let tick = |at: u32, events: Vec<EventKind>| {
        [
            snapshot_of(
                at,
                vec![ours.clone()],
                vec![a_seat(SlotId(0), Some(us)), enemy.clone()],
            ),
            bota_proto::ServerMsg::Events { tick: at, events },
        ]
    };
    let happenings = [
        (
            11,
            vec![EventKind::Died {
                credited_hero: None,
                unit: theirs,
                killer: Some(us),
                denied: false,
                gold: 0,
                bounty: Some(200),
                assists: 0,
                awards: None,
                bounty_gross: None,
            }],
        ),
        (
            12,
            vec![EventKind::ItemBought {
                slot: SlotId(0),
                item: ItemId::PHASE_BOOTS,
            }],
        ),
        (13, vec![EventKind::LevelUp { unit: us, level: 2 }]),
    ];
    for (at, events) in &happenings {
        for message in tick(*at, events.clone()) {
            seen.handle(message);
        }
    }
    // The window is away: 70 messages that cannot be folded make the inbox fold the ticks.
    let mut inbox = crate::inbox::Inbox::default();
    for _ in 0..70 {
        inbox.push(bota_proto::ServerMsg::Ping).expect("room");
    }
    for (at, events) in &happenings {
        for message in tick(*at, events.clone()) {
            inbox.push(message).expect("room");
        }
    }
    let delivered = inbox.take_all();
    assert!(
        delivered.iter().any(|message| matches!(
            message,
            bota_proto::ServerMsg::Snapshot { view } if !view.skipped_ticks.is_empty()
        )),
        "the ticks were folded"
    );
    for message in delivered {
        if !matches!(message, bota_proto::ServerMsg::Ping) {
            away.handle(message);
        }
    }
    away.pump(0.0);
    seen.pump(0.0);
    let observed = |app: &App| {
        app.session()
            .expect("a session")
            .recent_events()
            .iter()
            .map(|event| (event.tick, event.kind.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(observed(&away).len(), 3, "kill, purchase and level-up");
    assert_eq!(observed(&away), observed(&seen));
    assert_eq!(
        away.session().and_then(|s| s.current()).map(|v| v.tick),
        seen.session().and_then(|s| s.current()).map(|v| v.tick)
    );
    assert_eq!(
        format!(
            "{:?}",
            away.feed.iter().map(|l| &l.kind).collect::<Vec<_>>()
        ),
        format!(
            "{:?}",
            seen.feed.iter().map(|l| &l.kind).collect::<Vec<_>>()
        )
    );
}

/// A link the server let go of without a word, after the app had not taken its messages for `away`.
struct LetGoAfter {
    away: std::time::Duration,
    ending: Option<LinkEnd>,
}

impl crate::LiveLink for LetGoAfter {
    fn poll(&mut self) -> Vec<bota_proto::ServerMsg> {
        Vec::new()
    }

    fn send(&mut self, _: &bota_proto::ClientMsg) -> std::io::Result<()> {
        Ok(())
    }

    fn is_closed(&self) -> bool {
        true
    }

    fn ending(&self) -> Option<LinkEnd> {
        self.ending
    }

    fn away(&self) -> Option<std::time::Duration> {
        Some(self.away)
    }
}

fn link_end_after(away_secs: u64, ending: Option<LinkEnd>) -> FeedKind {
    let mut app = App::new(crate::Source::Live(Box::new(LetGoAfter {
        away: std::time::Duration::from_secs(away_secs),
        ending,
    })));
    app.pump(0.016);
    assert!(app.lost);
    app.feed.pop().expect("the lost link is told").kind
}

/// A window in the background for long enough and a link the server let go of without a reason say so:
/// the player gets the bound, not a mystery. A short absence, or a close that gave its own reason, does not.
#[test]
fn a_link_let_go_after_the_window_stayed_away_says_how_long_and_the_bound() {
    assert!(matches!(
        link_end_after(40, Some(LinkEnd::WebSocketClosed(1006))),
        FeedKind::LinkEnded(LinkEnd::WindowAway { secs: 40 })
    ));
    assert!(matches!(
        link_end_after(40, None),
        FeedKind::LinkEnded(LinkEnd::WindowAway { secs: 40 })
    ));
    assert!(matches!(
        link_end_after(3, Some(LinkEnd::WebSocketClosed(1006))),
        FeedKind::LinkEnded(LinkEnd::WebSocketClosed(1006))
    ));
    assert!(matches!(
        link_end_after(40, Some(LinkEnd::WebSocketIdle)),
        FeedKind::LinkEnded(LinkEnd::WebSocketIdle)
    ));
    assert_eq!(crate::BACKGROUND_LIMIT_SECS, 30);
}

#[test]
fn websocket_idle_close_has_a_distinct_connection_end() {
    assert_eq!(
        LinkEnd::websocket_status(bota_proto::WEBSOCKET_IDLE_CLOSE),
        LinkEnd::WebSocketIdle
    );
    assert_eq!(
        LinkEnd::websocket_status(1006),
        LinkEnd::WebSocketClosed(1006)
    );
}

#[test]
fn twenty_nine_levels_gained_at_once_sound_one_level_up() {
    let (mut app, us, _) = a_duel_app();
    app.cues.clear();
    app.handle(bota_proto::ServerMsg::Events {
        tick: 10,
        events: (2..=30)
            .map(|level| EventKind::LevelUp { unit: us, level })
            .collect(),
    });
    app.pump(0.0);
    let sounded = app
        .cues
        .iter()
        .filter(|cue| cue.kind == crate::ui::app::CueKind::LevelUp)
        .count();
    assert_eq!(sounded, 1, "one cue for one unit's levels in one batch");
}

#[test]
fn spectator_and_replay_neutral_visibility_gates_by_viewer_and_pov() {
    use bota_proto::{NeutralCraftingView, NeutralEnchantmentView, Pick, SeenBy, ServerMsg};

    let cup = bota_core::item_by_key("item_kobold_cup").expect("cup");
    let dice = bota_core::item_by_key("item_weighted_dice").expect("dice");
    let ench = bota_core::item_by_key("item_enhancement_quickened").expect("quickened");

    let mut start = a_match_start();
    if let ServerMsg::MatchStart { info } = &mut start {
        info.neutral_items = true;
        info.picks.push(Pick {
            slot: SlotId(1),
            team: Team::Dire,
            hero: HeroId::SHADOW_FIEND,
        });
    }

    let mut rad_unit = owned(1, UnitKind::Hero, Some(SlotId(0)));
    rad_unit.team = Team::Radiant;
    rad_unit.seen_by = Some(SeenBy {
        radiant: true,
        dire: false,
    });
    let mut dire_unit = owned(2, UnitKind::Hero, Some(SlotId(1)));
    dire_unit.team = Team::Dire;
    dire_unit.hero = Some(HeroId::SHADOW_FIEND);
    dire_unit.seen_by = Some(SeenBy {
        radiant: false,
        dire: true,
    });

    let rad_player = a_seat(SlotId(0), Some(rad_unit.id));
    let mut dire_player = a_seat(SlotId(1), Some(dire_unit.id));
    dire_player.team = Team::Dire;
    dire_player.hero = HeroId::SHADOW_FIEND;

    rad_unit.neutral = Some(bota_proto::NeutralEquipmentView {
        artifact: cup,
        enchantment: Some(NeutralEnchantmentView {
            item: ench,
            level: 1,
        }),
        cooldown_left: 190,
        mana_cost: Some(40),
        active: false,
    });
    dire_unit.neutral = rad_unit
        .neutral
        .map(|equipment| bota_proto::NeutralEquipmentView {
            artifact: dice,
            ..equipment
        });

    let make_snapshot = |tick: u32, viewer: Option<Team>, units: Vec<UnitView>| {
        let mut msg = snapshot_of(tick, units, vec![rad_player.clone(), dire_player.clone()]);
        if let ServerMsg::Snapshot { view } = &mut msg {
            view.viewer = viewer;
        }
        msg
    };

    let neutral_events = vec![
        EventKind::NeutralCrafting(Box::new(NeutralCraftingView {
            slot: SlotId(0),
            madstone: 6,
            madstone_cap: Some(6),
            crafted_tier: 1,
            recrafts: 0,
            offer_tier: Some(1),
            craft_cost: Some(6),
            artifacts: vec![cup],
            enchantments: vec![NeutralEnchantmentView {
                item: ench,
                level: 1,
            }],
        })),
        EventKind::NeutralCrafting(Box::new(NeutralCraftingView {
            slot: SlotId(1),
            madstone: 5,
            madstone_cap: Some(6),
            crafted_tier: 1,
            recrafts: 0,
            offer_tier: Some(1),
            craft_cost: Some(6),
            artifacts: vec![dice],
            enchantments: vec![NeutralEnchantmentView {
                item: ench,
                level: 1,
            }],
        })),
    ];

    // 1. Replay full -> sees BOTH teams; NextEyes (POV Radiant) -> hides Dire Madstone/offers & unseen slot.
    let mut replay = a_silent_app();
    replay.handle(start.clone());
    replay.handle(make_snapshot(
        10,
        None,
        vec![rad_unit.clone(), dire_unit.clone()],
    ));
    assert!(replay.view().is_some(), "replay snapshot accepted");
    replay.handle(ServerMsg::Events {
        tick: 10,
        events: neutral_events.clone(),
    });
    assert_eq!(replay.fog_team(), None);
    assert_eq!(
        replay.neutral_crafting(SlotId(0)).map(|c| c.madstone),
        Some(6)
    );
    assert_eq!(
        replay.neutral_crafting(SlotId(1)).map(|c| c.madstone),
        Some(5)
    );
    assert_eq!(
        replay.neutral_slot(SlotId(0)).map(|e| e.artifact),
        Some(cup)
    );
    assert_eq!(
        replay.neutral_slot(SlotId(1)).map(|e| e.artifact),
        Some(dice)
    );
    assert!(!replay.can_craft_panel_neutral(), "replay is read-only");

    // NextEyes switches replay POV to SlotId(0) (Radiant).
    replay.act(crate::ui::Intent::NextEyes);
    assert_eq!(replay.fog_team(), Some(Team::Radiant));
    assert_eq!(
        replay.neutral_crafting(SlotId(0)).map(|c| c.madstone),
        Some(6)
    );
    assert!(
        replay.neutral_crafting(SlotId(1)).is_none(),
        "replay POV must hide enemy Madstone and offers"
    );
    assert!(
        replay.neutral_slot(SlotId(1)).is_none(),
        "replay POV must hide fogged enemy neutral slot"
    );
    assert!(!replay.can_craft_panel_neutral(), "replay POV is read-only");
    // Pressing neutral slot in replay POV must never enter aiming or send orders.
    replay.act(crate::ui::Intent::Press {
        slot: Slot::Item(crate::ui::slots::NEUTRAL_SLOT),
        ctrl: false,
    });
    assert_eq!(replay.aiming, None);

    // Cycle NextEyes -> Dire POV -> None (full replay): BOTH teams' facts stay intact!
    replay.act(crate::ui::Intent::NextEyes);
    assert_eq!(replay.fog_team(), Some(Team::Dire));
    assert!(replay.neutral_crafting(SlotId(0)).is_none());
    assert_eq!(
        replay.neutral_crafting(SlotId(1)).map(|c| c.madstone),
        Some(5)
    );
    assert_eq!(
        replay.neutral_slot(SlotId(1)).map(|e| e.artifact),
        Some(dice)
    );
    replay.act(crate::ui::Intent::NextEyes);
    assert_eq!(replay.fog_team(), None);
    assert_eq!(
        replay.neutral_crafting(SlotId(0)).map(|c| c.madstone),
        Some(6)
    );
    assert_eq!(
        replay.neutral_crafting(SlotId(1)).map(|c| c.madstone),
        Some(5)
    );
    assert_eq!(
        replay.neutral_slot(SlotId(0)).map(|e| e.artifact),
        Some(cup)
    );
    assert_eq!(
        replay.neutral_slot(SlotId(1)).map(|e| e.artifact),
        Some(dice)
    );

    // 2. Live spectator ViewAs: None -> Some(Radiant) clears Dire immediately, and pressing
    // NEUTRAL_SLOT as a spectator never enters aiming or sends an order.
    let mut spec = a_silent_app();
    spec.handle(start);
    spec.handle(make_snapshot(10, None, vec![rad_unit.clone(), dire_unit]));
    assert!(spec.view().is_some(), "spectator snapshot accepted");
    spec.handle(ServerMsg::Events {
        tick: 10,
        events: neutral_events,
    });
    assert!(spec.neutral_crafting(SlotId(0)).is_some());
    assert!(spec.neutral_crafting(SlotId(1)).is_some());
    assert!(
        spec.item_in(crate::ui::slots::NEUTRAL_SLOT).is_none(),
        "spectator must not resolve NEUTRAL_SLOT as an actionable item"
    );
    spec.act(crate::ui::Intent::Press {
        slot: Slot::Item(crate::ui::slots::NEUTRAL_SLOT),
        ctrl: false,
    });
    assert_eq!(spec.aiming, None);

    // Server sends ViewAs(Radiant) snapshot (viewer = Some(Radiant), Dire unit fogged out,
    // side-filtered snapshots carry `seen_by: None` and hide enemy private player fields).
    let mut rad_unit_side = rad_unit;
    rad_unit_side.seen_by = None;
    let mut dire_player_side = dire_player;
    dire_player_side.gold = None;
    dire_player_side.stash = None;
    dire_player_side.creep_score = None;
    dire_player_side.seen_at = None;
    let mut side_msg = snapshot_of(12, vec![rad_unit_side], vec![rad_player, dire_player_side]);
    if let ServerMsg::Snapshot { view } = &mut side_msg {
        view.viewer = Some(Team::Radiant);
    }
    spec.handle(side_msg);
    assert_eq!(spec.view().map(|v| v.tick), Some(12));
    assert_eq!(spec.fog_team(), Some(Team::Radiant));
    assert!(spec.neutral_crafting(SlotId(0)).is_some());
    assert!(
        spec.neutral_crafting(SlotId(1)).is_none(),
        "ViewAs(Radiant) must clear enemy Madstone/offers immediately"
    );
    assert!(
        spec.neutral_slot(SlotId(1)).is_none(),
        "ViewAs(Radiant) must clear unseen enemy neutral slot immediately"
    );
}

#[test]
fn clear_cursor_and_enemy_selection_blocks_aim_and_inventory_intents() {
    let (mut app, _own, enemy) = a_duel_app();
    app.scan_aim = true;
    app.aiming = Some(Slot::Ability(0));
    app.held_item = Some(1);
    app.attack_move_armed = true;
    app.clear_cursor();
    assert!(
        !app.scan_aim && app.aiming.is_none() && app.held_item.is_none() && !app.attack_move_armed
    );

    // Selecting an enemy hero clears cursor and blocks spend_aim & inventory intents.
    app.aiming = Some(Slot::Ability(0));
    app.choose(Some(enemy), false);
    assert!(app.aiming.is_none());
    app.aiming = Some(Slot::Ability(0));
    let before = app.shown_orders.len();
    for intent in [
        crate::ui::Intent::Aimed {
            at: (100.0, 100.0),
            unit: None,
        },
        crate::ui::Intent::Swap { from: 0, to: 1 },
        crate::ui::Intent::Sell(0),
        crate::ui::Intent::Disassemble(0),
        crate::ui::Intent::SetCombineLock {
            slot: 0,
            locked: true,
        },
        crate::ui::Intent::PutAt {
            slot: 0,
            at: (100.0, 100.0),
            unit: None,
        },
        crate::ui::Intent::HandTo {
            slot: 0,
            seat: SlotId(0),
        },
    ] {
        app.act(intent);
    }
    assert_eq!(
        app.shown_orders.len(),
        before,
        "enemy selection must block spend_aim and all inventory-mutating intents"
    );
    assert!(app.aiming.is_none());

    // Non-finite ReplayPlayer poll/advance_ticks must not panic.
    let mut player = crate::ReplayPlayer::from_reader(std::io::Cursor::new(Vec::new()));
    player.advance_ticks(f64::NAN);
    player.advance_ticks(-5.0);
    let _ = player.poll(f32::NAN);
    let _ = player.poll(-1.0);
}

#[test]
fn data_driven_area_of_covers_all_heroes_and_bonuses() {
    let shiva = bota_core::item_by_key("item_shivas_guard").expect("shiva");

    let run_area = |hero_id: bota_proto::HeroId,
                    ability_id: bota_proto::AbilityId,
                    level: u8,
                    scepter: bool,
                    shard: bool,
                    with_shiva: bool,
                    learned: bota_proto::Talents|
     -> i32 {
        let mut hero = owned(1, UnitKind::Hero, Some(SlotId(0)));
        hero.hero = Some(hero_id);
        hero.abilities = vec![AbilityView {
            id: ability_id,
            ..an_ability(level, 0, 100, false, false)
        }];
        if with_shiva {
            hero.items[0] = Some(ItemView {
                id: shiva,
                ..an_item(None, 0, 75, Some(Aim::Own))
            });
        }
        let mut seat = a_seat(SlotId(0), Some(hero.id));
        seat.hero = hero_id;
        seat.scepter_active = Some(scepter);
        seat.upgrades = Some(bota_proto::HeroUpgrades {
            shard,
            scepter_blessing: false,
            moon_shard: false,
            ..Default::default()
        });
        let mut start = a_match_start();
        if let bota_proto::ServerMsg::MatchStart { info } = &mut start {
            info.picks[0].hero = hero_id;
        }
        let mut app = a_silent_app();
        app.handle(start);
        app.my_slot = Some(SlotId(0));
        let mut snap = snapshot_of(10, vec![hero], vec![seat]);
        if let bota_proto::ServerMsg::Snapshot { view } = &mut snap {
            view.talents.push(bota_proto::TalentView {
                slot: SlotId(0),
                learned,
                attribute_bonus: 0,
                may_learn: None,
                may_learn_attribute_bonus: None,
            });
        }
        app.handle(snap);
        assert!(app.view().is_some(), "snapshot accepted for {hero_id:?}");
        app.area_of(Slot::Ability(0))
    };

    // Sven: Storm Bolt (250..310 + aoe_bonus), Warcry (700 + 200 Shard + aoe_bonus)
    assert_eq!(
        run_area(
            bota_proto::HeroId::SVEN,
            bota_proto::AbilityId::STORM_BOLT,
            4,
            false,
            false,
            false,
            bota_proto::Talents::default()
        ),
        310
    );
    assert_eq!(
        run_area(
            bota_proto::HeroId::SVEN,
            bota_proto::AbilityId::STORM_BOLT,
            4,
            false,
            false,
            true,
            bota_proto::Talents::default()
        ),
        370
    );
    assert_eq!(
        run_area(
            bota_proto::HeroId::SVEN,
            bota_proto::AbilityId::WARCRY,
            4,
            false,
            false,
            false,
            bota_proto::Talents::default()
        ),
        700
    );
    assert_eq!(
        run_area(
            bota_proto::HeroId::SVEN,
            bota_proto::AbilityId::WARCRY,
            4,
            false,
            true,
            false,
            bota_proto::Talents::default()
        ),
        900
    );

    // Lion: Hex (0 without L25 talent, 250 with L25 AoE Hex talent, widened by Shiva)
    let lion_tree = bota_core::hero_def(bota_proto::HeroId::LION)
        .and_then(|d| d.talents)
        .expect("lion talent tree");
    let aoe_hex_slot = lion_tree
        .iter()
        .position(|t| t.key() == "special_bonus_unique_lion_4")
        .expect("aoe hex talent slot");
    let lion_aoe_hex =
        bota_proto::Talents::default().with(bota_proto::TalentSlot(aoe_hex_slot as u8));
    assert_eq!(
        run_area(
            bota_proto::HeroId::LION,
            bota_proto::AbilityId::HEX,
            4,
            false,
            false,
            true,
            bota_proto::Talents::default()
        ),
        0
    );
    assert_eq!(
        run_area(
            bota_proto::HeroId::LION,
            bota_proto::AbilityId::HEX,
            4,
            false,
            false,
            false,
            lion_aoe_hex
        ),
        250
    );
    assert_eq!(
        run_area(
            bota_proto::HeroId::LION,
            bota_proto::AbilityId::HEX,
            4,
            false,
            false,
            true,
            lion_aoe_hex
        ),
        310
    );

    // Queen of Pain: Scream of Pain (600), Shadow Strike (0 without Scepter, 300 with Scepter)
    assert_eq!(
        run_area(
            bota_proto::HeroId::QUEEN_OF_PAIN,
            bota_proto::AbilityId::SCREAM_OF_PAIN,
            4,
            false,
            false,
            false,
            bota_proto::Talents::default()
        ),
        600
    );
    assert_eq!(
        run_area(
            bota_proto::HeroId::QUEEN_OF_PAIN,
            bota_proto::AbilityId::SHADOW_STRIKE,
            4,
            false,
            false,
            false,
            bota_proto::Talents::default()
        ),
        0
    );
    assert_eq!(
        run_area(
            bota_proto::HeroId::QUEEN_OF_PAIN,
            bota_proto::AbilityId::SHADOW_STRIKE,
            4,
            true,
            false,
            false,
            bota_proto::Talents::default()
        ),
        300
    );

    // Axe: Berserker's Call (315), Counter Helix (275), Culling Blade (900)
    assert_eq!(
        run_area(
            bota_proto::HeroId::AXE,
            bota_proto::AbilityId::BERSERKERS_CALL,
            4,
            false,
            false,
            false,
            bota_proto::Talents::default()
        ),
        315
    );
    assert_eq!(
        run_area(
            bota_proto::HeroId::AXE,
            bota_proto::AbilityId::COUNTER_HELIX,
            4,
            false,
            false,
            false,
            bota_proto::Talents::default()
        ),
        275
    );
    assert_eq!(
        run_area(
            bota_proto::HeroId::AXE,
            bota_proto::AbilityId::CULLING_BLADE,
            3,
            false,
            false,
            false,
            bota_proto::Talents::default()
        ),
        900
    );

    // Witch Doctor: Maledict (200), Voodoo Restoration (650)
    assert_eq!(
        run_area(
            bota_proto::HeroId::WITCH_DOCTOR,
            bota_proto::AbilityId::MALEDICT,
            4,
            false,
            false,
            false,
            bota_proto::Talents::default()
        ),
        200
    );
    assert_eq!(
        run_area(
            bota_proto::HeroId::WITCH_DOCTOR,
            bota_proto::AbilityId::VOODOO_RESTORATION,
            4,
            false,
            false,
            false,
            bota_proto::Talents::default()
        ),
        650
    );

    // Earthshaker: Fissure (225, not widened), Enchant Totem (0 without Scepter, 650 with Scepter),
    // Aftershock (350), Echo Slam (700)
    assert_eq!(
        run_area(
            bota_proto::HeroId::EARTHSHAKER,
            bota_proto::AbilityId::FISSURE,
            4,
            false,
            false,
            true,
            bota_proto::Talents::default()
        ),
        225
    );
    assert_eq!(
        run_area(
            bota_proto::HeroId::EARTHSHAKER,
            bota_proto::AbilityId::ENCHANT_TOTEM,
            4,
            false,
            false,
            false,
            bota_proto::Talents::default()
        ),
        0
    );
    assert_eq!(
        run_area(
            bota_proto::HeroId::EARTHSHAKER,
            bota_proto::AbilityId::ENCHANT_TOTEM,
            4,
            true,
            false,
            false,
            bota_proto::Talents::default()
        ),
        650
    );
    assert_eq!(
        run_area(
            bota_proto::HeroId::EARTHSHAKER,
            bota_proto::AbilityId::AFTERSHOCK,
            4,
            false,
            false,
            false,
            bota_proto::Talents::default()
        ),
        350
    );
    assert_eq!(
        run_area(
            bota_proto::HeroId::EARTHSHAKER,
            bota_proto::AbilityId::ECHO_SLAM,
            3,
            false,
            false,
            true,
            bota_proto::Talents::default()
        ),
        760
    );

    // Shadow Fiend & Pudge
    assert_eq!(
        run_area(
            bota_proto::HeroId::SHADOW_FIEND,
            bota_proto::AbilityId::RAZE_NEAR,
            4,
            false,
            false,
            false,
            bota_proto::Talents::default()
        ),
        bota_core::rules::RAZE_RADIUS
    );
    assert_eq!(
        run_area(
            bota_proto::HeroId::SHADOW_FIEND,
            bota_proto::AbilityId::REQUIEM,
            3,
            false,
            false,
            false,
            bota_proto::Talents::default()
        ),
        bota_core::rules::REQUIEM_LINE_DISTANCE
    );
    assert_eq!(
        run_area(
            bota_proto::HeroId::PUDGE,
            bota_proto::AbilityId::FLESH_HEAP,
            1,
            false,
            false,
            false,
            bota_proto::Talents::default()
        ),
        bota_core::rules::FLESH_HEAP_RANGE
    );
}

#[test]
fn unrestricted_spectator_and_next_eyes_pov_switch_flushes_last_seen_tracks() {
    use bota_proto::ServerMsg;

    let mut start = a_match_start();
    if let ServerMsg::MatchStart { info } = &mut start {
        info.picks.push(bota_proto::Pick {
            slot: SlotId(1),
            team: Team::Dire,
            hero: bota_proto::HeroId::SHADOW_FIEND,
        });
    }
    let mut rad_unit = owned(1, UnitKind::Hero, Some(SlotId(0)));
    rad_unit.team = Team::Radiant;
    rad_unit.seen_by = Some(bota_proto::SeenBy {
        radiant: true,
        dire: false,
    });
    let mut dire_unit = owned(2, UnitKind::Hero, Some(SlotId(1)));
    dire_unit.team = Team::Dire;
    dire_unit.hero = Some(bota_proto::HeroId::SHADOW_FIEND);
    dire_unit.seen_by = Some(bota_proto::SeenBy {
        radiant: false,
        dire: true,
    });
    let rad_player = a_seat(SlotId(0), Some(rad_unit.id));
    let mut dire_player = a_seat(SlotId(1), Some(dire_unit.id));
    dire_player.team = Team::Dire;
    dire_player.hero = bota_proto::HeroId::SHADOW_FIEND;

    let make_full_snap = |tick: u32, units: Vec<UnitView>| {
        let mut msg = snapshot_of(tick, units, vec![rad_player.clone(), dire_player.clone()]);
        if let ServerMsg::Snapshot { view } = &mut msg {
            view.viewer = None;
        }
        msg
    };

    let mut replay = a_silent_app();
    replay.handle(start);
    replay.handle(make_full_snap(
        10,
        vec![rad_unit.clone(), dire_unit.clone()],
    ));
    assert!(replay.view().is_some(), "full replay snapshot accepted");
    // Full-stream replay starts as an unrestricted spectator.
    assert!(replay.unrestricted_spectator());
    assert!(
        replay.session().unwrap().entity(dire_unit.id).is_some(),
        "Dire hero is tracked before POV switch"
    );

    // NextEyes switches replay POV to Radiant -> no longer unrestricted spectator, and tracks flushed.
    replay.act(crate::ui::Intent::NextEyes);
    assert_eq!(replay.fog_team(), Some(Team::Radiant));
    assert!(!replay.unrestricted_spectator());
    assert!(
        replay.session().unwrap().entities().is_empty(),
        "switching fog_team in NextEyes must flush last-seen entity tracks"
    );

    // Tick 11 arrives under Radiant POV: Dire hero is tracked again, then NextEyes switches to Dire POV.
    replay.handle(make_full_snap(11, vec![rad_unit, dire_unit]));
    assert!(!replay.session().unwrap().entities().is_empty());
    replay.act(crate::ui::Intent::NextEyes);
    assert_eq!(replay.fog_team(), Some(Team::Dire));
    assert!(!replay.unrestricted_spectator());
    assert!(
        replay.session().unwrap().entities().is_empty(),
        "switching Radiant -> Dire POV must flush Team A's last-seen enemy tracks"
    );

    // NextEyes cycles back to full-stream unrestricted spectator.
    replay.act(crate::ui::Intent::NextEyes);
    assert_eq!(replay.fog_team(), None);
    assert!(replay.unrestricted_spectator());
}

struct RecordingLink {
    sent: std::rc::Rc<std::cell::RefCell<Vec<bota_proto::OutgoingOrder>>>,
}

impl crate::LiveLink for RecordingLink {
    fn poll(&mut self) -> Vec<bota_proto::ServerMsg> {
        Vec::new()
    }

    fn send(&mut self, msg: &bota_proto::ClientMsg) -> std::io::Result<()> {
        if let bota_proto::ClientMsg::Order {
            seq,
            unit,
            order,
            seen,
            queue,
        } = *msg
        {
            self.sent.borrow_mut().push(bota_proto::OutgoingOrder {
                seq,
                unit,
                order,
                seen: seen.unwrap_or(0),
                queue,
            });
        }
        Ok(())
    }

    fn is_closed(&self) -> bool {
        false
    }
}

fn recording_app() -> (
    App,
    std::rc::Rc<std::cell::RefCell<Vec<bota_proto::OutgoingOrder>>>,
) {
    let sent = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let mut app = App::new(crate::Source::Live(Box::new(RecordingLink {
        sent: sent.clone(),
    })));
    app.my_slot = Some(SlotId(0));
    app.handle(a_match_start());
    (app, sent)
}

#[test]
fn multi_select_group_filters_deduplicates_caps_and_toggles() {
    use crate::ui::app::MAX_SELECTED_UNITS;
    use crate::ui::intent::Intent;

    let mut app = a_started_app();
    let hero = owned(1, UnitKind::Hero, Some(SlotId(0)));
    let ill1 = owned(2, UnitKind::Hero, Some(SlotId(0)));
    let ill2 = owned(3, UnitKind::Hero, Some(SlotId(0)));
    let dead_ill_id = EntityId {
        idx: 4,
        generation: 1,
    };
    let mut enemy = owned(5, UnitKind::CreepMelee, None);
    enemy.team = Team::Dire;
    enemy.hero = None;

    let mut units = vec![hero.clone(), ill1.clone(), ill2.clone(), enemy.clone()];
    let mut extra_ids = Vec::new();
    for idx in 10..50 {
        let u = owned(idx, UnitKind::Hero, Some(SlotId(0)));
        extra_ids.push(u.id);
        units.push(u);
    }
    units.sort_by_key(|u| u.id);
    app.handle(snapshot_of(
        1,
        units,
        vec![a_seat(SlotId(0), Some(hero.id))],
    ));
    assert!(!app.lost, "snapshot accepted");

    // SelectGroup filters dead/enemy units, deduplicates, and places own hero first.
    app.act(Intent::SelectGroup(vec![
        enemy.id,
        dead_ill_id,
        ill1.id,
        hero.id,
        ill1.id,
        ill2.id,
    ]));
    assert_eq!(app.selected, Some(hero.id));
    assert_eq!(app.selected_units(), &[hero.id, ill1.id, ill2.id]);
    assert!(app.is_selected(hero.id));
    assert!(app.is_selected(ill1.id));
    assert!(!app.is_selected(enemy.id));

    // SelectGroup with all invalid units leaves existing selection intact.
    app.act(Intent::SelectGroup(vec![enemy.id, dead_ill_id]));
    assert_eq!(app.selected_units(), &[hero.id, ill1.id, ill2.id]);

    // SelectGroup caps at MAX_SELECTED_UNITS.
    let mut big_group = vec![hero.id, ill1.id, ill2.id];
    big_group.extend(extra_ids.iter().copied());
    app.act(Intent::SelectGroup(big_group));
    assert_eq!(app.selected_units().len(), MAX_SELECTED_UNITS);
    assert_eq!(app.selected, Some(hero.id));

    // ToggleSelectUnit removes units while len > 1, and keeps at least 1 unit when toggling the last.
    app.act(Intent::SelectGroup(vec![hero.id, ill1.id]));
    app.act(Intent::ToggleSelectUnit(ill2.id));
    assert_eq!(app.selected_units(), &[hero.id, ill1.id, ill2.id]);

    app.act(Intent::ToggleSelectUnit(hero.id));
    assert_eq!(app.selected_units(), &[ill1.id, ill2.id]);
    assert_eq!(app.selected, Some(ill1.id));

    app.act(Intent::ToggleSelectUnit(ill1.id));
    assert_eq!(app.selected_units(), &[ill2.id]);
    assert_eq!(app.selected, Some(ill2.id));

    // Toggling the sole remaining unit keeps it selected.
    app.act(Intent::ToggleSelectUnit(ill2.id));
    assert_eq!(app.selected_units(), &[ill2.id]);
    assert_eq!(app.selected, Some(ill2.id));

    // AddSelectGroup appends controllable living units without duplicates.
    app.act(Intent::AddSelectGroup(vec![ill2.id, ill1.id, enemy.id]));
    assert_eq!(app.selected_units(), &[ill2.id, ill1.id]);
    assert_eq!(app.selected, Some(ill2.id));
}

#[test]
fn multi_select_all_other_cycle_and_snapshot_pruning() {
    use crate::ui::intent::Intent;

    let mut app = a_started_app();
    let hero = owned(1, UnitKind::Hero, Some(SlotId(0)));
    let ill1 = owned(2, UnitKind::Hero, Some(SlotId(0)));
    let ill2 = owned(3, UnitKind::Hero, Some(SlotId(0)));
    let courier = owned(4, UnitKind::Courier, Some(SlotId(0)));

    app.handle(snapshot_of(
        1,
        vec![hero.clone(), ill1.clone(), ill2.clone(), courier.clone()],
        vec![a_seat(SlotId(0), Some(hero.id))],
    ));

    // SelectAllUnits selects hero + illusions, excluding courier.
    app.act(Intent::SelectAllUnits);
    assert_eq!(app.selected_units(), &[hero.id, ill1.id, ill2.id]);
    assert_eq!(app.selected, Some(hero.id));

    // SelectOtherUnits selects illusions, excluding hero and courier.
    app.act(Intent::SelectOtherUnits);
    assert_eq!(app.selected_units(), &[ill1.id, ill2.id]);
    assert_eq!(app.selected, Some(ill1.id));

    // CycleSelected wraps forward and backward within selected_group without changing selected_group.
    app.act(Intent::SelectAllUnits);
    assert_eq!(app.selected, Some(hero.id));
    app.act(Intent::CycleSelected { reverse: false });
    assert_eq!(app.selected, Some(ill1.id));
    assert_eq!(app.selected_units(), &[hero.id, ill1.id, ill2.id]);
    app.act(Intent::CycleSelected { reverse: false });
    assert_eq!(app.selected, Some(ill2.id));
    app.act(Intent::CycleSelected { reverse: false });
    assert_eq!(app.selected, Some(hero.id));
    app.act(Intent::CycleSelected { reverse: true });
    assert_eq!(app.selected, Some(ill2.id));

    // When only 1 unit is selected, CycleSelected cycles through controllable_units(true, false).
    app.act(Intent::SelectHero);
    assert_eq!(app.selected_units(), &[hero.id]);
    app.act(Intent::CycleSelected { reverse: false });
    assert_eq!(app.selected, Some(ill1.id));
    assert_eq!(app.selected_units(), &[ill1.id]);
    app.act(Intent::CycleSelected { reverse: false });
    assert_eq!(app.selected, Some(ill2.id));
    app.act(Intent::CycleSelected { reverse: true });
    assert_eq!(app.selected, Some(ill1.id));

    // Pruning on snapshot when the focused unit dies advances selected to the next live unit.
    app.act(Intent::SelectAllUnits);
    app.act(Intent::CycleSelected { reverse: false });
    assert_eq!(app.selected, Some(ill1.id));

    // Next snapshot: ill1 is gone (died).
    app.handle(snapshot_of(
        2,
        vec![hero.clone(), ill2.clone(), courier.clone()],
        vec![a_seat(SlotId(0), Some(hero.id))],
    ));
    assert_eq!(app.selected_units(), &[hero.id, ill2.id]);
    assert_eq!(app.selected, Some(ill2.id));

    // Next snapshot: ill2 loses control.
    let mut lost_ill2 = ill2.clone();
    lost_ill2.owner = None;
    app.handle(snapshot_of(
        3,
        vec![hero.clone(), lost_ill2, courier],
        vec![a_seat(SlotId(0), Some(hero.id))],
    ));
    assert_eq!(app.selected_units(), &[hero.id]);
    assert_eq!(app.selected, Some(hero.id));
}

#[test]
fn multi_select_order_dispatch_and_unified_orders() {
    use crate::ui::intent::Intent;

    let (mut app, sent) = recording_app();
    let mut hero = owned(1, UnitKind::Hero, Some(SlotId(0)));
    hero.abilities = vec![an_ability(1, 0, 50, false, false)];
    hero.abilities[0].aim = Aim::Own;
    let mut ill1 = owned(2, UnitKind::Hero, Some(SlotId(0)));
    ill1.abilities = hero.abilities.clone();
    let mut ill2 = owned(3, UnitKind::Hero, Some(SlotId(0)));
    ill2.abilities = hero.abilities.clone();
    let mut courier = owned(4, UnitKind::Courier, Some(SlotId(0)));
    courier.hero = None;
    let mut enemy = owned(5, UnitKind::CreepMelee, None);
    enemy.team = Team::Dire;
    enemy.hero = None;

    app.handle(snapshot_of(
        1,
        vec![
            hero.clone(),
            ill1.clone(),
            ill2.clone(),
            courier.clone(),
            enemy.clone(),
        ],
        vec![a_seat(SlotId(0), Some(hero.id))],
    ));
    assert!(!app.lost, "snapshot accepted");

    // Select group [hero, ill1, ill2] and test MoveTo, AttackMoveTo, Smart, Stop, Hold.
    app.act(Intent::SelectGroup(vec![hero.id, ill1.id, ill2.id]));
    sent.borrow_mut().clear();

    app.act(Intent::MoveTo((1200.0, 1400.0)));
    {
        let batch = sent.borrow();
        assert_eq!(batch.len(), 3);
        let units: Vec<_> = batch.iter().map(|o| o.unit).collect();
        assert_eq!(units, vec![Some(hero.id), Some(ill1.id), Some(ill2.id)]);
        assert!(batch.iter().all(|o| matches!(
            o.order,
            Order::Move {
                target: Target::Pos(_)
            }
        )));
    }

    sent.borrow_mut().clear();
    app.queueing = true;
    app.act(Intent::AttackMoveTo((1500.0, 1600.0)));
    app.queueing = false;
    {
        let batch = sent.borrow();
        assert_eq!(batch.len(), 3);
        assert!(batch.iter().all(|o| o.queue
            && matches!(
                o.order,
                Order::Attack {
                    target: Target::Pos(_)
                }
            )));
    }

    sent.borrow_mut().clear();
    app.act(Intent::Smart {
        at: (2000.0, 2000.0),
        unit: Some(enemy.id),
    });
    {
        let batch = sent.borrow();
        assert_eq!(batch.len(), 3);
        assert!(batch.iter().all(|o| {
            o.order
                == Order::Attack {
                    target: Target::Unit(enemy.id),
                }
        }));
    }

    sent.borrow_mut().clear();
    app.act(Intent::Stop);
    assert_eq!(sent.borrow().len(), 3);
    assert!(sent.borrow().iter().all(|o| {
        o.order
            == Order::Move {
                target: Target::None,
            }
    }));

    sent.borrow_mut().clear();
    app.act(Intent::Hold);
    assert_eq!(sent.borrow().len(), 3);
    assert!(sent.borrow().iter().all(|o| {
        o.order
            == Order::Attack {
                target: Target::None,
            }
    }));

    // Unified orders: select ONLY the hero, set unified_orders = true -> dispatches to hero, ill1, ill2 (excluding courier).
    app.act(Intent::SelectHero);
    assert_eq!(app.selected_units(), &[hero.id]);
    app.unified_orders = true;
    sent.borrow_mut().clear();
    app.act(Intent::MoveTo((3000.0, 3000.0)));
    {
        let batch = sent.borrow();
        assert_eq!(batch.len(), 3);
        let units: Vec<_> = batch.iter().map(|o| o.unit).collect();
        assert_eq!(units, vec![Some(hero.id), Some(ill1.id), Some(ill2.id)]);
    }

    // Ability cast (Intent::Press) still targets ONLY the focused unit even with unified_orders = true and a multi-unit group selected.
    app.act(Intent::SelectGroup(vec![hero.id, ill1.id, ill2.id]));
    app.act(Intent::CycleSelected { reverse: false });
    assert_eq!(app.selected, Some(ill1.id));
    sent.borrow_mut().clear();
    app.act(Intent::Press {
        slot: Slot::Ability(0),
        ctrl: false,
    });
    {
        let batch = sent.borrow();
        assert_eq!(batch.len(), 1);
        assert_eq!(batch[0].unit, Some(ill1.id));
        assert!(matches!(batch[0].order, Order::Cast { .. }));
    }
}

#[test]
fn multi_select_and_unified_orders_preserve_held_order_on_channelling_hero() {
    use crate::ui::ChannelStops;
    use crate::ui::intent::Intent;

    let (mut app, sent) = recording_app();
    app.channel_stops = ChannelStops {
        teleport: true,
        channels: true,
    };
    let mut hero = owned(1, UnitKind::Hero, Some(SlotId(0)));
    hero.statuses = StatusFlags {
        bits: StatusFlags::CHANNELLING,
    };
    let ill1 = owned(2, UnitKind::Hero, Some(SlotId(0)));
    let ill2 = owned(3, UnitKind::Hero, Some(SlotId(0)));

    app.handle(snapshot_of(
        1,
        vec![hero.clone(), ill1.clone(), ill2.clone()],
        vec![a_seat(SlotId(0), Some(hero.id))],
    ));

    // Multi-unit selection with channelling hero first: MoveTo holds the hero's order in held_order
    // while immediately dispatching MoveTo to ill1 and ill2 without wiping held_order.
    app.act(Intent::SelectGroup(vec![hero.id, ill1.id, ill2.id]));
    sent.borrow_mut().clear();
    app.act(Intent::MoveTo((1800.0, 2200.0)));
    {
        let batch = sent.borrow();
        let units: Vec<_> = batch.iter().map(|o| o.unit).collect();
        assert_eq!(units, vec![Some(ill1.id), Some(ill2.id)]);
    }
    let held = app
        .held_order
        .expect("channelling hero order must not be wiped by subsequent illusion orders");
    assert_eq!(held.unit, Some(hero.id));
    assert!(matches!(
        held.order,
        Order::Move {
            target: Target::Pos(_)
        }
    ));

    // Ctrl unified orders while only an illusion is selected also preserve held_order on the channelling hero.
    app.held_order = None;
    app.choose(Some(ill1.id), false);
    app.unified_orders = true;
    sent.borrow_mut().clear();
    app.act(Intent::MoveTo((2400.0, 2600.0)));
    {
        let batch = sent.borrow();
        let units: Vec<_> = batch.iter().map(|o| o.unit).collect();
        assert_eq!(units, vec![Some(ill1.id), Some(ill2.id)]);
    }
    let held = app
        .held_order
        .expect("unified order must hold the channelling hero's order without wiping it");
    assert_eq!(held.unit, Some(hero.id));

    // When the hero's channel finishes on the next snapshot, the preserved held_order is sent for the hero.
    hero.statuses = StatusFlags::default();
    sent.borrow_mut().clear();
    app.handle(snapshot_of(
        2,
        vec![hero.clone(), ill1, ill2],
        vec![a_seat(SlotId(0), Some(hero.id))],
    ));
    assert!(app.held_order.is_none());
    {
        let batch = sent.borrow();
        assert_eq!(batch.len(), 1);
        assert_eq!(batch[0].unit, Some(hero.id));
    }
}

#[test]
fn multi_select_gives_orders_to_living_illusions_while_own_hero_is_dead() {
    use crate::ui::intent::Intent;

    let (mut app, sent) = recording_app();
    let hero = owned(1, UnitKind::Hero, Some(SlotId(0)));
    let ill1 = owned(2, UnitKind::Hero, Some(SlotId(0)));

    let mut dead_seat = a_seat(SlotId(0), Some(hero.id));
    dead_seat.respawn_left = 300;
    // While the hero is dead, only the living illusion stands in view.units.
    app.handle(snapshot_of(1, vec![ill1.clone()], vec![dead_seat]));
    assert!(!app.lost, "snapshot accepted");

    // When only the dead hero is selected (implicitly or explicitly via SelectHero), gives_orders() is false.
    assert!(!app.gives_orders());
    app.act(Intent::SelectHero);
    assert_eq!(app.selected, Some(hero.id));
    assert!(!app.gives_orders());

    // Selecting the living illusion while the hero is dead enables gives_orders() and dispatches orders to it.
    app.act(Intent::SelectGroup(vec![hero.id, ill1.id]));
    assert_eq!(app.selected_units(), &[ill1.id]);
    assert_eq!(app.selected, Some(ill1.id));
    assert!(app.gives_orders());

    sent.borrow_mut().clear();
    app.act(Intent::MoveTo((1500.0, 1500.0)));
    {
        let batch = sent.borrow();
        assert_eq!(batch.len(), 1);
        assert_eq!(batch[0].unit, Some(ill1.id));
    }
}

#[test]
fn multi_select_toggle_and_add_seed_from_implicit_standing_hero_before_f1() {
    use crate::ui::intent::Intent;

    let mut app = a_started_app();
    let hero = owned(1, UnitKind::Hero, Some(SlotId(0)));
    let ill1 = owned(2, UnitKind::Hero, Some(SlotId(0)));
    let ill2 = owned(3, UnitKind::Hero, Some(SlotId(0)));

    app.handle(snapshot_of(
        1,
        vec![hero.clone(), ill1.clone(), ill2.clone()],
        vec![a_seat(SlotId(0), Some(hero.id))],
    ));

    // Before pressing F1, selected is None and selected_group is empty.
    assert_eq!(app.selected, None);
    assert!(app.selected_units().is_empty());

    // Shift+clicking (ToggleSelectUnit) an illusion seeds from the implicit standing hero first.
    app.act(Intent::ToggleSelectUnit(ill1.id));
    assert_eq!(app.selected_units(), &[hero.id, ill1.id]);
    assert_eq!(app.selected, Some(hero.id));

    // Reset to initial unchosen state and verify Shift+boxing (AddSelectGroup) also seeds from the implicit hero.
    let mut app2 = a_started_app();
    app2.handle(snapshot_of(
        1,
        vec![hero.clone(), ill1.clone(), ill2.clone()],
        vec![a_seat(SlotId(0), Some(hero.id))],
    ));
    assert_eq!(app2.selected, None);
    app2.act(Intent::AddSelectGroup(vec![ill1.id, ill2.id]));
    assert_eq!(app2.selected_units(), &[hero.id, ill1.id, ill2.id]);
    assert_eq!(app2.selected, Some(hero.id));
}

/// Build 6997 Spectral Dagger and Lightning Bolt take a point or a unit: a click on a unit
/// names it, so the cast follows that unit.
#[test]
fn a_point_or_unit_spell_clicked_on_a_unit_is_cast_at_the_unit() {
    use crate::ui::intent::Intent;
    for ability in [AbilityId::SPECTRAL_DAGGER, AbilityId::LIGHTNING_BOLT] {
        let mut app = a_started_app();
        let mut hero = owned(1, UnitKind::Hero, Some(SlotId(0)));
        hero.abilities = vec![an_ability(1, 0, 0, false, false)];
        hero.abilities[0].id = ability;
        hero.abilities[0].aim = Aim::Point;
        hero.abilities[0].range = Some(2000);
        let mut enemy = owned(2, UnitKind::Hero, None);
        enemy.team = Team::Dire;
        let target = enemy.id;
        app.handle(snapshot_of(
            1,
            vec![hero.clone(), enemy],
            vec![a_seat(SlotId(0), Some(hero.id))],
        ));
        app.aiming = Some(Slot::Ability(0));
        app.aimed_ability = Some(ability);
        app.act(Intent::Aimed {
            at: (10.0, 10.0),
            unit: Some(target),
        });
        assert_eq!(
            app.shown_orders.last().map(|shown| shown.order),
            Some(Order::Cast {
                slot: AbilitySlot(0),
                target: Target::Unit(target)
            }),
            "{ability:?}"
        );
    }
}

/// "Require Stop" keeps back what would break a channel, but not what the server lets go on
/// through it: Smoke Screen during Tricks of the Trade, and another spell during a Scepter
/// Sinister Gaze.
#[test]
fn require_stop_sends_the_casts_a_channel_goes_on_through() {
    use crate::ui::intent::Intent;
    let cast_during = |channel: AbilityId, cast: AbilityId, scepter: bool, tricks: bool| {
        let mut app = a_started_app();
        app.channel_stops = ChannelStops {
            teleport: false,
            channels: true,
        };
        let mut hero = owned(1, UnitKind::Hero, Some(SlotId(0)));
        hero.statuses.bits |= StatusFlags::CHANNELLING;
        hero.channel = Some(bota_proto::ChannelView {
            ability: channel,
            elapsed: 3,
        });
        hero.abilities = vec![an_ability(1, 0, 0, false, false)];
        hero.abilities[0].id = cast;
        hero.abilities[0].aim = Aim::Point;
        hero.abilities[0].range = Some(2000);
        if tricks {
            hero.effects.push(bota_proto::EffectView {
                effective_controls: 0,
                id: bota_proto::EffectId::RIKI_TRICKS_OF_THE_TRADE_PHASE,
                ticks_left: None,
                stacks: None,
                caster: None,
                inflictor: None,
                ticks_total: None,
            });
        }
        let id = hero.id;
        let mut seat = a_seat(SlotId(0), Some(id));
        seat.scepter_active = Some(scepter);
        app.handle(snapshot_of(10, vec![hero], vec![seat]));
        app.aiming = Some(Slot::Ability(0));
        app.aimed_ability = Some(cast);
        app.act(Intent::Aimed {
            at: (10.0, 10.0),
            unit: None,
        });
        app.shown_orders.last().map(|shown| shown.order).is_some()
    };
    let tricks = AbilityId::TRICKS_OF_THE_TRADE;
    let gaze = AbilityId::SINISTER_GAZE;
    assert!(cast_during(tricks, AbilityId::SMOKE_SCREEN, false, true));
    assert!(cast_during(gaze, AbilityId::LIGHTNING_BOLT, true, false));
    assert!(
        !cast_during(gaze, AbilityId::LIGHTNING_BOLT, false, false),
        "without a Scepter the gaze breaks"
    );
}

#[test]
fn combine_lock_of_covers_any_owned_inventory_item() {
    let mut app = a_started_app();
    let mut hero = owned(1, UnitKind::Hero, Some(SlotId(0)));
    let stack = |id: ItemId, locked: bool| {
        Some(ItemView {
            id,
            locked: Some(locked),
            ..an_item(Some(1), 0, 0, Some(Aim::Own))
        })
    };
    hero.items[0] = stack(ItemId::TANGO, true);
    hero.items[1] = stack(ItemId::MANGO, false);
    hero.items[2] = stack(ItemId::OBSERVER_WARD, false);
    hero.items[3] = stack(ItemId::RAPIER, false);
    hero.town_portal = stack(ItemId::TOWN_PORTAL_SCROLL, true);
    let id = hero.id;
    app.handle(snapshot_of(
        10,
        vec![hero],
        vec![a_seat(SlotId(0), Some(id))],
    ));
    assert_eq!(app.combine_lock_of(0), Some(true));
    assert_eq!(app.combine_lock_of(1), Some(false));
    assert_eq!(app.combine_lock_of(2), Some(false));
    assert_eq!(app.combine_lock_of(3), Some(false));
    assert_eq!(app.combine_lock_of(4), None);
    assert_eq!(app.combine_lock_of(ItemSlot::TOWN_PORTAL.0), Some(true));
}
