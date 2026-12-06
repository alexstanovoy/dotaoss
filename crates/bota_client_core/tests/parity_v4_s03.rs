//! Dota 7.42a client-core parity RED E2E tests (`pv4-s03`).
//!
//! Covers:
//! - Double-tap self-cast in `ui::press` for Blink Dagger, Overwhelming Blink,
//!   and Anti-Mage Blink (`S03-33`).
//! - Holding dead-hero orders in `play` when `IssuedOrder::unit` explicitly
//!   names the dead hero's entity handle (`S03-34`).

#![allow(clippy::too_many_lines)]

use std::collections::VecDeque;

use bota_client_core::{IssuedOrder, Seated, Transport, play};
use bota_core::{Catalogue, DOTA_ID, map_of, rules_for};
use bota_proto::{
    ClientMsg, EntityId, HeroId, HeroUpgrades, MatchInfo, MatchStats, Order, Pick, PlayerId,
    PlayerView, RulePreset, ServerMsg, ShopZoneView, SlotId, Target, Team, TickMode, Vec2,
    WorldView,
};

fn base_match_info(hero: HeroId) -> MatchInfo {
    let map = map_of(DOTA_ID);
    MatchInfo {
        match_id: 74203,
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

fn blank_player(unit: Option<EntityId>, dead_for: u32) -> PlayerView {
    PlayerView {
        slot: SlotId(0),
        team: Team::Radiant,
        hero: HeroId::ANTIMAGE,
        unit,
        level: 6,
        xp: 0,
        gold: Some(1000),
        stash: Some(vec![None; 6]),
        kit: None,
        kills: 0,
        deaths: u16::from(dead_for > 0),
        assists: 0,
        respawn_left: dead_for,
        creep_score: None,
        seen_at: Some(10),
        backpack: None,
        bought_back_at: None,
        buyback: None,
        upgrades: Some(HeroUpgrades::default()),
        scepter_active: Some(false),
        current_net_worth: Some(1000),
        courier_bag: None,
        courier_respawn_left: None,
        reliable_gold: Some(0),
        abandoned: false,
        death_cost: None,
        death_time: None,
    }
}

/// S03-33: Double-tapping Overwhelming Blink, Blink Dagger, or Anti-Mage Blink must self-cast
/// toward the team's fountain, matching `bota_core::order_rules::{item,ability}_alternate_action`.
#[cfg(feature = "ui")]
#[test]
fn double_tap_self_cast_blinks_toward_fountain_for_all_blink_items_and_antimage_blink() {
    use bota_client_core::{
        ReplayPlayer, Source,
        ui::{App, Press, Slot, press},
    };
    use bota_proto::{
        AbilityId, AbilitySlot, AbilityView, Aim, Angle, Attributes, Fixed, ItemId, ItemSlot,
        ItemView, StatusFlags, UnitKind, UnitView,
    };

    let blank_item = |id: ItemId, owner: SlotId, aim: Option<Aim>| ItemView {
        alternate_action: None,
        id,
        charges: None,
        cooldown_left: 0,
        mute_left: 0,
        mode: None,
        mana_cost: 0,
        range: 1200,
        aim,
        owner,
        selling: Some(false),
        dispenser: None,
        locked: Some(false),
        disassembly: None,
        rune: None,
        expires_in: None,
        level: 1,
        sell_price: None,
    };

    let blank_ability = |id: AbilityId, aim: Aim| AbilityView {
        alternate_action: None,
        enabled: Some(true),
        visible: true,
        id,
        level: Some(1),
        max_level: 4,
        cooldown_left: 0,
        mana_cost: Some(45),
        range: Some(1200),
        aim,
        passive: false,
        on: false,
        learnable: Some(false),
        charges: 0,
        charge_restore_left: 0,
        courier_role: None,
    };

    let mut hero = UnitView {
        activity: Default::default(),
        objective_ready: None,
        deny: None,
        barriers: Vec::new(),
        id: EntityId {
            idx: 1,
            generation: 1,
        },
        kind: UnitKind::Hero,
        team: Team::Radiant,
        pos: Vec2::from_ints(8000, 5000),
        facing: Angle::default(),
        hp: 800,
        max_hp: 800,
        mana: 400,
        max_mana: 400,
        move_speed: Fixed::from_int(310),
        attack_damage: 57,
        attack_range: Fixed::from_int(150),
        attack_time: 1400,
        attack_point: 300,
        attack_speed: 110,
        armor: Fixed::from_int(4),
        magic_resist: Fixed::from_ratio(1, 4),
        collision: Fixed::from_int(24),
        bound: Fixed::from_int(24),
        vision_radius: Some(Fixed::from_int(1800)),
        true_sight_radius: Some(Fixed::ZERO),
        statuses: StatusFlags::default(),
        attributes: Attributes::default(),
        primary: None,
        hero: Some(HeroId::ANTIMAGE),
        owner: Some(SlotId(0)),
        level: 6,
        abilities: vec![blank_ability(AbilityId::ANTIMAGE_BLINK, Aim::Point)],
        items: vec![None; 9],
        effects: Vec::new(),
        attack_damage_min: 55,
        attack_damage_max: 59,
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
    };
    hero.items[0] = Some(blank_item(ItemId::SWIFT_BLINK, SlotId(0), Some(Aim::Point)));
    hero.items[1] = Some(blank_item(
        ItemId::OVERWHELMING_BLINK,
        SlotId(0),
        Some(Aim::Point),
    ));
    hero.items[2] = Some(blank_item(
        ItemId::BLINK_DAGGER,
        SlotId(0),
        Some(Aim::Point),
    ));

    let reader = ReplayPlayer::from_reader(std::io::Cursor::new(Vec::new()));
    let mut app = App::new(Source::Replay(Box::new(reader)));
    app.my_slot = Some(SlotId(0));
    app.handle(ServerMsg::MatchStart {
        info: base_match_info(HeroId::ANTIMAGE),
    });
    let view = WorldView {
        tick: 10,
        viewer: Some(Team::Radiant),
        units: vec![hero.clone()],
        players: vec![blank_player(Some(hero.id), 0)],
        ..WorldView::default()
    };
    app.handle(ServerMsg::Snapshot { view });

    let radiant_fountain = bota_core::fountain_pos(map_of(DOTA_ID), Team::Radiant);

    // Positive control: Swift Blink already self-casts toward Radiant fountain.
    app.aiming = Some(Slot::Item(0));
    assert_eq!(
        press(&app, Slot::Item(0), false),
        Press::Send(Order::Use {
            slot: ItemSlot(0),
            target: Target::Pos(radiant_fountain),
        }),
        "setup control: Swift Blink double-tap must self-cast toward Radiant fountain"
    );

    // RED: Overwhelming Blink, Blink Dagger, and Anti-Mage Blink must behave the same way.
    app.aiming = Some(Slot::Item(1));
    assert_eq!(
        press(&app, Slot::Item(1), false),
        Press::Send(Order::Use {
            slot: ItemSlot(1),
            target: Target::Pos(radiant_fountain),
        }),
        "double-tapping Overwhelming Blink must self-cast toward Radiant fountain"
    );

    app.aiming = Some(Slot::Item(2));
    assert_eq!(
        press(&app, Slot::Item(2), false),
        Press::Send(Order::Use {
            slot: ItemSlot(2),
            target: Target::Pos(radiant_fountain),
        }),
        "double-tapping Blink Dagger must self-cast toward Radiant fountain"
    );

    app.aiming = Some(Slot::Ability(0));
    assert_eq!(
        press(&app, Slot::Ability(0), false),
        Press::Send(Order::Cast {
            slot: AbilitySlot(0),
            target: Target::Pos(radiant_fountain),
        }),
        "double-tapping Anti-Mage Blink must self-cast toward Radiant fountain"
    );
}

struct ScriptedTransport {
    inbound: VecDeque<ServerMsg>,
    outbound: Vec<ClientMsg>,
}

impl Transport for ScriptedTransport {
    fn recv(&mut self) -> std::io::Result<Option<ServerMsg>> {
        Ok(self.inbound.pop_front())
    }

    fn send(&mut self, msg: &ClientMsg) -> std::io::Result<()> {
        self.outbound.push(msg.clone());
        Ok(())
    }
}

/// S03-34: When the player's hero is dead (absent from `units` while `player.unit` retains the
/// hero handle), `play` must hold back hero orders even when `IssuedOrder::unit` explicitly names
/// that dead hero handle.
#[test]
fn play_holds_back_explicit_dead_hero_orders_while_respawning() {
    let hero_id = EntityId {
        idx: 1,
        generation: 1,
    };
    let mut transport = ScriptedTransport {
        inbound: VecDeque::from([
            ServerMsg::MatchStart {
                info: base_match_info(HeroId::ANTIMAGE),
            },
            // Dead hero: `units` has no living hero body, while `player.unit` still identifies it.
            ServerMsg::Snapshot {
                view: WorldView {
                    tick: 30,
                    viewer: Some(Team::Radiant),
                    players: vec![blank_player(Some(hero_id), 600)],
                    ..WorldView::default()
                },
            },
            ServerMsg::Events {
                tick: 30,
                events: Vec::new(),
            },
            ServerMsg::MatchOver {
                winner: Team::Radiant,
                stats: MatchStats {
                    duration: 30,
                    leaves: Vec::new(),
                    slots: Vec::new(),
                },
            },
        ]),
        outbound: Vec::new(),
    };
    let seated = Seated {
        player: PlayerId(1),
        slot: SlotId(0),
        tick_rate: 30,
        mode: TickMode::Lockstep,
        hero: Some(HeroId::ANTIMAGE),
    };
    let outcome = play(&mut transport, seated, &mut (), |_| {
        [IssuedOrder {
            unit: Some(hero_id),
            order: Order::Move {
                target: Target::Pos(Vec2::from_ints(8100, 5000)),
            },
            queue: false,
        }]
    })
    .expect("play completes");

    let sent_moves = transport
        .outbound
        .iter()
        .filter(|msg| {
            matches!(
                msg,
                ClientMsg::Order {
                    order: Order::Move { .. },
                    ..
                }
            )
        })
        .count();
    assert_eq!(
        sent_moves, 0,
        "explicit-unit Move order targeting a dead hero must be held back instead of sent (unsent_while_dead={})",
        outcome.unsent_while_dead
    );
    assert_eq!(
        outcome.unsent_while_dead, 1,
        "dead-hero explicit-unit Move order must be counted as held back"
    );
}
