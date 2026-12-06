//! Dota 7.42a core mechanics parity RED E2E tests for `bota_client_core`.
//!
//! Covers client-side legality, shop availability, flying-courier secret-shop
//! positioning, and channel-stop parity against `bota_server` (`SHOP-20`,
//! `COUR-08`, `ECON-13`).

#![allow(clippy::too_many_lines, clippy::float_arithmetic)]

use std::sync::Arc;

use bota_client_core::{
    ClientSession, MatchStatic, SessionOptions,
    courier::CourierCommand,
    order_legality::{UnknownReason, Verdict},
    shop::{PurchaseAvailability, purchase_availability},
};
use bota_core::{Catalogue, DOTA_ID, map_of, rules_for};
use bota_proto::{
    AbilityId, AbilitySlot, AbilityView, Aim, Angle, Attributes, EntityId, Fixed, HeroId,
    HeroUpgrades, ItemId, ItemSlot, ItemView, Kit, MatchInfo, Order, Pick, PlayerView,
    RejectReason, RulePreset, ShopZoneView, SlotId, StatusFlags, StockView, Target, Team, TickMode,
    UnitKind, UnitView, Vec2, WorldView,
};

fn base_match_info(hero: HeroId) -> MatchInfo {
    let map = map_of(DOTA_ID);
    MatchInfo {
        match_id: 742,
        map: DOTA_ID,
        tick_rate: 30,
        trees: Vec::new(),
        terrain_cells: 288,
        terrain_rle: vec![(65_000, 0x80), (17_944, 0x80)],
        opaque_cells: Vec::new(),
        mode: TickMode::Lockstep,
        picks: vec![Pick {
            slot: SlotId(0),
            team: Team::Radiant,
            hero,
        }],
        shop: Vec::new(),
        fountains: map.fountains,
        cheats: false,
        catalogue: Catalogue::FULL.prefix(),
        secret_shops: map
            .secret_shops
            .iter()
            .map(|shop| ShopZoneView {
                pos: shop.pos,
                corners: shop.corners.to_vec(),
            })
            .collect(),
        neutral_items: false,
        rules: rules_for(DOTA_ID, RulePreset::Default),
    }
}

fn blank_item(id: ItemId, owner: SlotId) -> ItemView {
    ItemView {
        alternate_action: None,
        id,
        charges: None,
        cooldown_left: 0,
        mute_left: 0,
        mode: None,
        mana_cost: 0,
        range: 0,
        aim: None,
        owner,
        selling: Some(false),
        dispenser: None,
        locked: Some(false),
        disassembly: None,
        rune: None,
        expires_in: None,
        level: 1,
        sell_price: None,
    }
}

fn blank_ability(id: AbilityId, level: u8, learnable: Option<bool>) -> AbilityView {
    AbilityView {
        alternate_action: None,
        enabled: None,
        visible: true,
        id,
        level: Some(level),
        max_level: 4,
        cooldown_left: 0,
        mana_cost: Some(0),
        range: Some(600),
        aim: Aim::Unit,
        passive: false,
        on: false,
        learnable,
        charges: 0,
        charge_restore_left: 0,
        courier_role: bota_core::ability_def(id).and_then(|def| def.courier_role),
    }
}

fn blank_unit(id: u32, kind: UnitKind, team: Team, pos: Vec2, owner: Option<SlotId>) -> UnitView {
    let slot_count = if kind == UnitKind::Hero { 9 } else { 6 };
    UnitView {
        activity: Default::default(),
        objective_ready: None,
        deny: None,
        barriers: Vec::new(),
        id: EntityId {
            idx: id,
            generation: 1,
        },
        kind,
        team,
        pos,
        facing: Angle::default(),
        hp: 600,
        max_hp: 600,
        mana: 300,
        max_mana: 300,
        move_speed: Fixed::from_int(300),
        attack_damage: 50,
        attack_range: Fixed::from_int(150),
        attack_time: 1700,
        attack_point: 300,
        attack_speed: 100,
        armor: Fixed::from_int(3),
        magic_resist: Fixed::from_ratio(1, 4),
        collision: Fixed::from_int(24),
        bound: Fixed::from_int(24),
        vision_radius: Some(Fixed::from_int(1800)),
        true_sight_radius: Some(Fixed::ZERO),
        statuses: StatusFlags::default(),
        attributes: Attributes::default(),
        primary: None,
        hero: (kind == UnitKind::Hero).then_some(HeroId::AXE),
        owner,
        level: 1,
        abilities: Vec::new(),
        items: vec![None; slot_count],
        effects: Vec::new(),
        attack_damage_min: 48,
        attack_damage_max: 52,
        hp_regen: Fixed::from_int(2),
        mana_regen: Fixed::from_int(1),
        town_portal: None,
        neutral_creep: None,
        cast: None,
        queue: Vec::new(),
        status_resist: Fixed::ZERO,
        evasion: Fixed::ZERO,
        seen_by: None,
        hit_health: None,
        vision_grant: None,
        cast_rates: None,
        gathering: None,
        lit_for: None,
        forced: None,
        channel: None,
        creep_tier: None,
        action_phase: None,
        attack_speed_fraction: 0,
        ability_layout_epoch: 0,
        active_item: None,
        controllable_by: None,
        is_illusion: false,
        model_team_override: None,
        neutral: None,
        control_host: None,
        template: None,
        summoned_by: None,
    }
}

fn blank_player(slot: SlotId, hero: HeroId, unit: Option<EntityId>) -> PlayerView {
    PlayerView {
        slot,
        team: Team::Radiant,
        hero,
        unit,
        level: 1,
        xp: 0,
        gold: Some(5000),
        stash: Some(vec![None; 6]),
        kit: None,
        kills: 0,
        deaths: 0,
        assists: 0,
        respawn_left: 0,
        creep_score: None,
        seen_at: Some(10),
        backpack: None,
        bought_back_at: None,
        buyback: None,
        upgrades: Some(HeroUpgrades::default()),
        scepter_active: Some(false),
        current_net_worth: Some(5000),
        courier_bag: None,
        courier_respawn_left: None,
        reliable_gold: None,
        abandoned: false,
        death_cost: None,
        death_time: None,
    }
}

fn make_session(
    info: &MatchInfo,
    units: Vec<UnitView>,
    players: Vec<PlayerView>,
    stock: Vec<StockView>,
) -> (Arc<MatchStatic>, ClientSession, WorldView) {
    let statics = MatchStatic::new(info).expect("valid match static");
    let mut session =
        ClientSession::seat(statics.clone(), SlotId(0), None, SessionOptions::default())
            .expect("client session");
    let view = WorldView {
        tick: 10,
        viewer: Some(Team::Radiant),
        units,
        players,
        stock,
        ..WorldView::default()
    };
    session
        .ingest_snapshot(view.clone(), &mut ())
        .expect("snapshot accepted");
    (statics, session, view)
}

/// SHOP-20 (1): Dead hero selling an empty inventory slot must report `EmptySlot`
/// (matching `bota_server::game::match_world`), not collapse all dead-sell refusals to `HeroDead`.
#[test]
fn client_dead_sell_empty_slot_reports_empty_slot_not_hero_dead() {
    let info = base_match_info(HeroId::AXE);
    let mut player = blank_player(
        SlotId(0),
        HeroId::AXE,
        Some(EntityId {
            idx: 1,
            generation: 1,
        }),
    );
    player.respawn_left = 300;
    player.kit = Some(Kit {
        abilities: vec![blank_ability(AbilityId::BERSERKERS_CALL, 0, Some(false))],
        items: vec![None; 9],
        town_portal: None,
        sellable_slots: 0,
        reincarnating: false,
        neutral: None,
        max_hp: 0,
        max_mana: 0,
        recap: None,
    });
    let (_statics, session, _view) = make_session(&info, Vec::new(), vec![player], Vec::new());

    let verdict = session.order_context().expect("order context").check(
        None,
        Order::Sell { slot: ItemSlot(0) },
        false,
    );
    assert_eq!(
        verdict,
        Verdict::Illegal(RejectReason::EmptySlot),
        "SHOP-20: dead Order::Sell on an empty slot must match server EmptySlot, got {verdict:?}"
    );
}

/// SHOP-20 (2): Dead hero attempting `Order::Learn` when `kit.abilities` explicitly says
/// `learnable == Some(false)` must return `Illegal(CannotLearn)`, not `Unknown(HiddenState)`.
#[test]
fn client_learn_while_dead_reports_cannot_learn_when_kit_forbids() {
    let info = base_match_info(HeroId::AXE);
    let mut player = blank_player(
        SlotId(0),
        HeroId::AXE,
        Some(EntityId {
            idx: 1,
            generation: 1,
        }),
    );
    player.respawn_left = 300;
    player.kit = Some(Kit {
        abilities: vec![blank_ability(AbilityId::BERSERKERS_CALL, 1, Some(false))],
        items: vec![None; 9],
        town_portal: None,
        sellable_slots: 0,
        reincarnating: false,
        neutral: None,
        max_hp: 0,
        max_mana: 0,
        recap: None,
    });
    let (_statics, session, _view) = make_session(&info, Vec::new(), vec![player], Vec::new());

    let verdict = session.order_context().expect("order context").check(
        None,
        Order::Learn {
            slot: AbilitySlot(0),
        },
        false,
    );
    assert_eq!(
        verdict,
        Verdict::Illegal(RejectReason::CannotLearn),
        "SHOP-20: dead Order::Learn on unlearnable slot must return Illegal(CannotLearn), got {verdict:?}"
    );
}

/// SHOP-20 (3a): `purchase_availability` must reject buying a duplicate Aghanim's Shard when the
/// player already has `upgrades.shard == true` (currently returns `Available`).
#[test]
fn client_shop_availability_rejects_duplicate_aghanims_shard() {
    let info = base_match_info(HeroId::AXE);
    let hero = blank_unit(
        1,
        UnitKind::Hero,
        Team::Radiant,
        info.fountains[0],
        Some(SlotId(0)),
    );
    let mut player = blank_player(SlotId(0), HeroId::AXE, Some(hero.id));
    player.upgrades = Some(HeroUpgrades {
        shard: true,
        scepter_blessing: false,
        moon_shard: false,
        ..Default::default()
    });
    let shard_id = bota_core::item_by_key("item_aghanims_shard").expect("item_aghanims_shard");
    let stock = vec![StockView {
        team: Team::Radiant,
        item: shard_id,
        left: 1,
        max: 1,
        restock_left: 0,
    }];
    let (statics, _session, view) = make_session(&info, vec![hero], vec![player], stock);

    let avail = purchase_availability(&view, &view.players[0], &statics, shard_id);
    assert_ne!(
        avail,
        PurchaseAvailability::Available,
        "SHOP-20: duplicate Aghanim's Shard must not report Available when shard upgrade is already owned"
    );
}

/// SHOP-20 (3b): `purchase_availability` checks `OutOfStock` before placement/shop access,
/// inverting the server's priority (`match_world.rs:1154-1172` checks placement/shop first).
#[test]
fn client_shop_availability_checks_shop_access_before_out_of_stock() {
    let info = base_match_info(HeroId::AXE);
    // Hero stands far from all shops; stash is completely full so home-shop item cannot be placed,
    // and observer ward stock is simultaneously 0.
    let hero = blank_unit(
        1,
        UnitKind::Hero,
        Team::Radiant,
        Vec2::from_ints(8000, 5000),
        Some(SlotId(0)),
    );
    let mut player = blank_player(SlotId(0), HeroId::AXE, Some(hero.id));
    player.stash = Some(vec![Some(blank_item(ItemId::IRON_BRANCH, SlotId(0))); 6]);
    let stock = vec![StockView {
        team: Team::Radiant,
        item: ItemId::OBSERVER_WARD,
        left: 0,
        max: 4,
        restock_left: 100,
    }];
    let (statics, _session, view) = make_session(&info, vec![hero], vec![player], stock);

    let avail = purchase_availability(&view, &view.players[0], &statics, ItemId::OBSERVER_WARD);
    assert_eq!(
        avail,
        PurchaseAvailability::NoPlacement,
        "SHOP-20: server rejects full stash (NoPlacement) before OutOfStock, got {avail:?}"
    );
}

/// SHOP-20 (4): `Order::CraftNeutral` must check observable match state (e.g. `neutral_items == false`)
/// instead of unconditionally returning `Unknown(HiddenState)`.
#[test]
fn client_craft_neutral_order_checks_observable_state_instead_of_always_unknown() {
    let info = base_match_info(HeroId::AXE);
    assert!(
        !info.neutral_items,
        "precondition: neutral crafting disabled"
    );
    let hero = blank_unit(
        1,
        UnitKind::Hero,
        Team::Radiant,
        info.fountains[0],
        Some(SlotId(0)),
    );
    let player = blank_player(SlotId(0), HeroId::AXE, Some(hero.id));
    let (_statics, session, _view) = make_session(&info, vec![hero], vec![player], Vec::new());

    let verdict = session.order_context().expect("order context").check(
        None,
        Order::CraftNeutral {
            artifact: 0,
            enchantment: 0,
        },
        false,
    );
    assert_ne!(
        verdict,
        Verdict::Unknown(UnknownReason::HiddenState),
        "SHOP-20: Order::CraftNeutral with neutral_items disabled must be deterministically rejected, not Unknown(HiddenState)"
    );
}

/// SHOP-20 (5): A living courier standing at the home shop selling its owner's item while the
/// hero is dead must evaluate `Verdict::Legal`, not `Unknown(PurchaseHistory)`.
#[test]
fn client_living_courier_sell_at_shop_while_hero_dead_is_legal() {
    let info = base_match_info(HeroId::AXE);
    let mut courier = blank_unit(
        2,
        UnitKind::Courier,
        Team::Radiant,
        info.fountains[0],
        Some(SlotId(0)),
    );
    courier.items[0] = Some(blank_item(ItemId::IRON_BRANCH, SlotId(0)));
    let courier_id = courier.id;

    let mut player = blank_player(
        SlotId(0),
        HeroId::AXE,
        Some(EntityId {
            idx: 1,
            generation: 1,
        }),
    );
    player.respawn_left = 300;
    player.kit = Some(Kit {
        abilities: Vec::new(),
        items: vec![None; 9],
        town_portal: None,
        sellable_slots: 0,
        reincarnating: false,
        neutral: None,
        max_hp: 0,
        max_mana: 0,
        recap: None,
    });
    let (_statics, session, _view) = make_session(&info, vec![courier], vec![player], Vec::new());

    let verdict = session.order_context().expect("order context").check(
        Some(courier_id),
        Order::Sell { slot: ItemSlot(0) },
        false,
    );
    assert_eq!(
        verdict,
        Verdict::Legal,
        "SHOP-20: living courier selling owner's item at home shop while hero is dead must be Legal, got {verdict:?}"
    );
}

/// COUR-08: Since Dota 7.40, a flying courier ordered `GoToSecretShop` must fly to the hidden
/// cliff/tree offset (`(-314, +100)` Radiant / `(+283, +133)` Dire) rather than exact `shop.pos`.
#[test]
fn client_flying_courier_go_to_secret_shop_uses_740_hidden_offset() {
    let info = base_match_info(HeroId::AXE);
    let hero = blank_unit(
        1,
        UnitKind::Hero,
        Team::Radiant,
        info.fountains[0],
        Some(SlotId(0)),
    );
    let mut courier = blank_unit(
        2,
        UnitKind::Courier,
        Team::Radiant,
        info.fountains[0],
        Some(SlotId(0)),
    );
    courier.level = 5;

    let player = blank_player(SlotId(0), HeroId::AXE, Some(hero.id));
    let (_statics, session, _view) =
        make_session(&info, vec![hero, courier], vec![player], Vec::new());

    let radiant_secret = info
        .secret_shops
        .iter()
        .min_by_key(|shop| shop.pos.distance_squared(info.fountains[0]))
        .expect("Radiant secret shop")
        .pos;

    let issued = CourierCommand::GoToSecretShop
        .order(&session)
        .expect("GoToSecretShop produces an order");
    let Order::Move {
        target: Target::Pos(dest),
    } = issued.order
    else {
        panic!("expected Order::Move to position, got {:?}", issued.order);
    };

    // 7.42a's `CDOTA_Ability_Courier_GoToSecretShop` parks a Radiant flyer at (-314.23, +100.24).
    assert_eq!(
        dest - radiant_secret,
        bota_proto::Vec2 {
            x: bota_proto::Fixed::from_ratio(-31_423, 100),
            y: bota_proto::Fixed::from_ratio(10_024, 100),
        },
        "COUR-08: flying Radiant courier must target the hidden secret shop offset from {radiant_secret:?}"
    );
}

/// ECON-13: Client `channel_stop` ("Require Hold/Stop to cancel channel") must allow casting
/// other spells while Pugna channels Life Drain (matching `match_world.rs:399-407` Oblivion Savant).
#[cfg(feature = "ui")]
#[test]
fn client_channel_stop_allows_cast_during_pugna_oblivion_savant_life_drain() {
    use bota_client_core::{
        ReplayPlayer, Source,
        ui::{App, ChannelStops, Intent, Slot},
    };
    use bota_proto::{ChannelView, ServerMsg};

    let info = base_match_info(HeroId::PUGNA);
    let player_reader = ReplayPlayer::from_reader(std::io::Cursor::new(Vec::new()));
    let mut app = App::new(Source::Replay(Box::new(player_reader)));
    app.my_slot = Some(SlotId(0));
    app.handle(ServerMsg::MatchStart { info: info.clone() });
    app.channel_stops = ChannelStops {
        teleport: false,
        channels: true,
    };

    let mut pugna = blank_unit(
        1,
        UnitKind::Hero,
        Team::Radiant,
        info.fountains[0],
        Some(SlotId(0)),
    );
    pugna.hero = Some(HeroId::PUGNA);
    pugna.statuses.bits |= StatusFlags::CHANNELLING;
    pugna.channel = Some(ChannelView {
        ability: AbilityId::LIFE_DRAIN,
        elapsed: 5,
    });
    pugna.abilities = vec![
        blank_ability(AbilityId::NETHER_BLAST, 1, Some(false)),
        blank_ability(AbilityId::DECREPIFY, 1, Some(false)),
        blank_ability(AbilityId::NETHER_WARD, 1, Some(false)),
        blank_ability(AbilityId::LIFE_DRAIN, 1, Some(false)),
    ];
    // Nether Ward is point-targeted (Aim::Point); Decrepify is Aim::Unit; let's test pressing
    // an Aim::Own or Aim::Point spell so App sends Order::Cast immediately on press/aim.
    pugna.abilities[2].aim = Aim::Own;

    let mut player = blank_player(SlotId(0), HeroId::PUGNA, Some(pugna.id));
    player.scepter_active = Some(false);

    let view = WorldView {
        tick: 10,
        viewer: Some(Team::Radiant),
        units: vec![pugna],
        players: vec![player],
        ..WorldView::default()
    };
    app.handle(ServerMsg::Snapshot { view });

    app.act(Intent::Press {
        slot: Slot::Ability(2),
        ctrl: false,
    });

    assert_eq!(
        app.shown_orders.last().map(|shown| shown.order),
        Some(Order::Cast {
            slot: AbilitySlot(2),
            target: Target::None,
        }),
        "ECON-13: client channel_stop must allow casting other spells during Pugna Life Drain (Oblivion Savant), but the order was held back"
    );
}
