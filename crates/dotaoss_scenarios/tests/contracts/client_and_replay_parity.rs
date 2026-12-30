//! Client-core, BotActions, and replay team-projection parity tests driven by real
//! `TestServer` wire snapshots and replays (zero synthetic `WorldView` / `UnitView` stubs).

use core::convert::Infallible;
use dotaoss_client_sdk::AckPolicy;
use dotaoss_client_sdk::ClientSession;
use dotaoss_client_sdk::Observer;
use dotaoss_client_sdk::SessionError;
use dotaoss_client_sdk::SessionOptions;
use dotaoss_proto::RulePreset;
use dotaoss_scenarios::Build as _;
use std::collections::VecDeque;
use std::io::Cursor;
use std::time::Duration;

use dotaoss_bot_sdk::bot_actions::{
    BotAction, BotActionEffect, BotActionMode, BotActionType, BotActions,
};
use dotaoss_bot_sdk::{BotSession, play_seat};
use dotaoss_client_sdk::courier::CourierCommand;
use dotaoss_client_sdk::shop::{PurchaseAvailability, purchase_availability};
use dotaoss_client_sdk::{IssuedOrder, Seated, Transport};
use dotaoss_core::admission::{UnknownReason, Verdict};
use dotaoss_core::projection::{SideProjector, project_view_for_team};
use dotaoss_core::{BAG_SLOTS, DOTA_ID, map_of};
use dotaoss_proto::{
    AbilityId as Ab, AbilitySlot, Audience, Body, ClientMsg, EffectId as Ef, EventKind, Fixed,
    Heard, HeroId, Inflictor, ItemId, ItemSlot, Line, MatchStats, Order, Ping, PingAt, PingKind,
    PlayerId, RejectReason as Rj, ReplayRecord, ServerMsg, SlotId, SlotOrder, Target, Team,
    TickMode, UnitKind as Uk, UpgradeKind, Vec2, WorldView,
};
use dotaoss_replay::meta::{self, MetaRecord, stat};
use dotaoss_replay::reader::meta_of_replay;
use dotaoss_testkit::{
    ARENA_WEST, Checkpoint, DurationExt, Seat, SeatHandle, SeatedBuilder, TestServer, arena_east,
    item, neutral_tier_of, offset,
};

const OPEN_MID: Vec2 = Vec2::from_ints(8400, 8400);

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

fn replay_arena<const N: usize>(seats: [Seat; N]) -> SeatedBuilder<N> {
    TestServer::arena(seats).with_replay_parity()
}

fn fog_replay_arena<const N: usize>(seats: [Seat; N]) -> SeatedBuilder<N> {
    TestServer::arena(seats).with_fog().with_replay_parity()
}

fn has_ability_projectile(v: &WorldView, ability: Ab) -> bool {
    v.projectiles
        .iter()
        .any(|p| p.inflictor == Some(Inflictor::Ability(ability)))
}

fn find_live_and_replay<T>(
    s: &mut TestServer,
    seat: SeatHandle,
    mark: Checkpoint,
    team: Team,
    f: impl Fn(&EventKind) -> Option<T>,
) -> (Option<T>, Option<T>) {
    let live = s
        .events_for(seat)
        .since(mark)
        .all()
        .find_map(|e| f(&e.kind));
    let replay = s
        .project_replay_events(team)
        .iter()
        .find_map(|e| f(&e.kind));
    (live, replay)
}

fn full_replay_has_proj(s: &mut TestServer, ab: Ab) -> bool {
    s.replay_records().iter().any(|rec| {
        matches!(rec, ReplayRecord::Msg(ServerMsg::Spectate(full)) if has_ability_projectile(&full.view, ab))
    })
}

fn assert_published_flight(
    caster_hero: HeroId,
    ability: Ab,
    arrived: impl Fn(&TestServer, SeatHandle) -> bool,
) {
    let (mut s, [caster, axe]) = replay_arena([
        Seat::rad(caster_hero).learn(ability, 1),
        Seat::dire(HeroId::AXE).offset(0, 700),
    ])
    .build();
    let aim = s.view(axe).pos;
    s.hero(caster).cast_on(ability, aim);
    let live = s.observe_until_within(
        2.5.s(),
        "projectile in flight before impact",
        |s| has_ability_projectile(&s.view_of(caster), ability),
        |s| arrived(s, axe),
    );
    let impact_time = s.game_time();
    let team_replay = s
        .project_replay_views(Team::Radiant)
        .iter()
        .take_while(|&(&t, _)| t < impact_time)
        .any(|(_, v)| has_ability_projectile(v, ability));
    let full_replay = full_replay_has_proj(&mut s, ability);
    assert!(
        live && full_replay && team_replay,
        "{ability:?} in-flight: live={live}, full_replay={full_replay}, team_replay={team_replay}"
    );
}

#[test]
fn dead_hero_client_legality_matches_wire_for_empty_sell_unlearnable_and_living_courier_sell() {
    let (mut s, [axe]) = TestServer::builder()
        .no_creeps()
        .seats([Seat::rad(HeroId::AXE)
            .learn(Ab::BERSERKERS_CALL, 1)
            .gold(2000)])
        .build();
    let courier = s.courier_unit(axe);
    let courier_id = s.unit_view(courier).id;
    s.hero(axe).suicide();
    s.wait_death(axe);

    let sell0 = Order::Sell {
        slot: ItemSlot::of::<0>(),
    };
    let learn0 = Order::Learn {
        slot: AbilitySlot::of::<0>(),
    };
    assert_eq!(
        s.assert_exact_parity(axe, None, sell0, dotaoss_proto::QueueMode::Now),
        Verdict::Illegal(Rj::EmptySlot)
    );
    assert_eq!(
        s.assert_exact_parity(axe, None, learn0, dotaoss_proto::QueueMode::Now),
        Verdict::Illegal(Rj::CannotLearn)
    );

    // Fill dead hero's 9 bag slots + 1 stash slot, then move post-fall Circlet onto courier.
    for _ in 0..=BAG_SLOTS {
        s.hero(axe).buy(ItemId::CIRCLET);
    }
    s.unit(courier).move_item(
        ItemSlot::new(BAG_SLOTS as u8).expect("slot"),
        ItemSlot::of::<0>(),
    );
    s.wait_until(1.s(), "courier holds Circlet", |s| {
        s.unit_view(courier).has_item(ItemId::CIRCLET)
    });
    assert_eq!(
        s.assert_exact_parity(axe, Some(courier_id), sell0, dotaoss_proto::QueueMode::Now),
        Verdict::Legal
    );
}

#[test]
fn shop_availability_rejects_duplicate_shard_and_prioritizes_placement_before_out_of_stock() {
    let shard = item("item_aghanims_shard");
    let (mut s, [axe]) = TestServer::builder()
        .no_creeps()
        .at_game_time(15 * 60 + 5)
        .seats([Seat::rad(HeroId::AXE).gold(10_000)])
        .build();

    let avail = |s: &TestServer, id| {
        purchase_availability(
            s.view_of(axe).as_view(),
            s.player(axe).as_view(),
            s.session(axe).statics(),
            id,
        )
    };
    s.hero(axe).shard();
    assert_ne!(avail(&s, shard), PurchaseAvailability::Available);
    s.hero(axe)
        .try_order(Order::Buy { item: shard })
        .expect_any_rejected();

    // Drain Observer Ward stock, drop wards, teleport away, and fill all 6 stash slots.
    while s
        .view_of(axe)
        .stock_of(Team::Radiant, ItemId::OBSERVER_WARD)
        .is_some_and(|st| st.left > 0)
    {
        s.hero(axe).buy(ItemId::OBSERVER_WARD);
    }
    let fountain_pos = s.view(axe).pos;
    s.hero(axe).drop_item(ItemId::OBSERVER_WARD, fountain_pos);
    s.wait_for_item_gone(axe, ItemId::OBSERVER_WARD, 1.s());
    let courier = s.courier_unit(axe);
    s.hero(axe).at(ARENA_WEST);
    s.unit(courier).at(ARENA_WEST);
    for _ in 0..6 {
        s.hero(axe).buy(ItemId::IRON_BRANCH);
    }
    assert_eq!(
        avail(&s, ItemId::OBSERVER_WARD),
        PurchaseAvailability::NoPlacement
    );
}

#[test]
fn craft_neutral_legality_uses_observable_match_state_when_disabled() {
    let (s, [axe]) = TestServer::builder()
        .no_creeps()
        .neutral_items(false)
        .seats([Seat::rad(HeroId::AXE)])
        .build();
    let verdict = s.assert_exact_parity(
        axe,
        None,
        Order::CraftNeutral {
            artifact: dotaoss_proto::ArtifactIndex::of::<0>(),
            enchantment: dotaoss_proto::EnchantmentIndex::of::<0>(),
        },
        dotaoss_proto::QueueMode::Now,
    );
    assert_ne!(verdict, Verdict::Unknown(UnknownReason::HiddenState));
    assert!(matches!(verdict, Verdict::Illegal(_)));
}

#[test]
fn flying_courier_go_to_secret_shop_uses_740_hidden_offset() {
    let (s, [axe]) = TestServer::builder()
        .no_creeps()
        .seats([Seat::rad(HeroId::AXE).level(5)])
        .build();
    let map = map_of(DOTA_ID);
    let radiant_secret = map
        .secret_shops
        .iter()
        .min_by_key(|shop| shop.pos.distance_squared(map.fountains[0]))
        .expect("Radiant secret shop")
        .pos;
    let Some(Order::Move {
        target: dotaoss_proto::NavTarget::Pos(dest),
    }) = CourierCommand::GoToSecretShop
        .order(s.session(axe))
        .expect("GoToSecretShop order")
        .unit_order()
        .cloned()
    else {
        panic!("expected Order::Move to position");
    };
    assert_eq!(
        dest - radiant_secret,
        Vec2 {
            x: Fixed::from_ratio(-31_423, 100),
            y: Fixed::from_ratio(10_024, 100),
        }
    );
}

#[test]
fn channel_allows_casting_during_pugna_life_drain() {
    let (mut s, [pugna, victim]) = TestServer::arena([
        Seat::rad(HeroId::PUGNA).level(6).skills(&[
            (Ab::NETHER_BLAST, 1),
            (Ab::DECREPIFY, 1),
            (Ab::NETHER_WARD, 1),
            (Ab::LIFE_DRAIN, 1),
        ]),
        Seat::dire(HeroId::AXE).east(300),
    ])
    .build();
    s.hero(pugna).cast_on(Ab::LIFE_DRAIN, victim).until_cast();
    assert!(s.view(pugna).action.is_some_and(|ch| {
        ch.phase == dotaoss_proto::ActionPhase::Channel
            && ch.inflictor == Some(dotaoss_proto::Inflictor::Ability(Ab::LIFE_DRAIN))
    }));

    let cast_ward = Order::Cast {
        slot: s.view(pugna).ability_slot(Ab::NETHER_WARD),
        target: Target::Pos(arena_east(120)),
    };
    assert_eq!(
        s.assert_exact_parity(pugna, None, cast_ward, dotaoss_proto::QueueMode::Now),
        Verdict::Legal
    );
    s.hero(pugna).order(cast_ward);
    s.advance(100.ms());
    assert!(
        s.view(pugna).action.is_some_and(|ch| {
            ch.phase == dotaoss_proto::ActionPhase::Channel
                && ch.inflictor == Some(dotaoss_proto::Inflictor::Ability(Ab::LIFE_DRAIN))
        }),
        "casting Nether Ward during Pugna Life Drain preserves the channel"
    );
}

#[test]
fn channel_preserves_freezing_field_on_ignores_channel_phase_boots_and_stops_on_stop() {
    let boots = item("item_phase_boots");
    let (mut s, [cm, _]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .level(6)
            .learn(Ab::FREEZING_FIELD, 1)
            .item(boots),
        Seat::dire(HeroId::AXE),
    ])
    .build();
    s.hero(cm).cast(Ab::FREEZING_FIELD).until_cast();
    assert!(s.view(cm).action.is_some_and(|ch| {
        ch.phase == dotaoss_proto::ActionPhase::Channel
            && ch.inflictor == Some(dotaoss_proto::Inflictor::Ability(Ab::FREEZING_FIELD))
    }));

    let use_boots = Order::Use {
        slot: s.view(cm).item_slot(boots),
        target: Target::None,
    };
    assert_eq!(
        s.assert_exact_parity(cm, None, use_boots, dotaoss_proto::QueueMode::Now),
        Verdict::Legal
    );
    s.hero(cm).order(use_boots);
    s.advance(100.ms());
    assert!(
        s.view(cm).action.is_some_and(|ch| {
            ch.phase == dotaoss_proto::ActionPhase::Channel
                && ch.inflictor == Some(dotaoss_proto::Inflictor::Ability(Ab::FREEZING_FIELD))
        }),
        "Phase Boots ignore the channel"
    );

    s.hero(cm).stop();
    s.wait_for_channel_end(cm, 1.s());
    let move_ord = Order::Move {
        target: dotaoss_proto::NavTarget::Pos(arena_east(300)),
    };
    assert_eq!(
        s.assert_exact_parity(cm, None, move_ord, dotaoss_proto::QueueMode::Now),
        Verdict::Legal
    );
}

#[test]
fn blink_fountain_target_is_legal_while_enemy_point_cast_and_backpack_use_are_refused() {
    let (orchid, dagon) = (item("item_orchid"), item("item_dagon"));
    let (mut s, [am]) = TestServer::arena([Seat::rad(HeroId::ANTIMAGE)
        .level(6)
        .learn(Ab::ANTIMAGE_BLINK, 1)
        .items([
            ItemId::SWIFT_BLINK,
            ItemId::OVERWHELMING_BLINK,
            ItemId::BLINK_DAGGER,
            orchid,
            dagon,
            ItemId::IRON_BRANCH,
            ItemId::ELDWURMS_EDDA,
        ])])
    .build();
    if s.view(am).slot_of(ItemId::ELDWURMS_EDDA) != Some(ItemSlot::of::<6>()) {
        s.hero(am)
            .move_item_to(ItemId::IRON_BRANCH, ItemSlot::of::<6>());
    }

    let fountain = Target::Pos(s.fountain_pos(Team::Radiant));
    for blink_item in [
        ItemId::SWIFT_BLINK,
        ItemId::OVERWHELMING_BLINK,
        ItemId::BLINK_DAGGER,
    ] {
        let slot = s.view(am).item_slot(blink_item);
        assert_eq!(
            s.assert_exact_parity(
                am,
                None,
                Order::Use {
                    slot,
                    target: fountain,
                },
                dotaoss_proto::QueueMode::Now,
            ),
            Verdict::Legal
        );
    }

    let blink_ab = s.view(am).ability_slot(Ab::ANTIMAGE_BLINK);
    assert_eq!(
        s.assert_exact_parity(
            am,
            None,
            Order::Cast {
                slot: blink_ab,
                target: fountain,
            },
            dotaoss_proto::QueueMode::Now,
        ),
        Verdict::Legal
    );

    for enemy_item in [orchid, dagon] {
        let slot = s.view(am).item_slot(enemy_item);
        assert!(
            s.assert_exact_parity(
                am,
                None,
                Order::Use {
                    slot,
                    target: fountain,
                },
                dotaoss_proto::QueueMode::Now,
            )
            .is_illegal(),
            "enemy unit-target item {enemy_item:?} must refuse point target"
        );
    }
    assert!(
        s.assert_exact_parity(
            am,
            None,
            Order::Use {
                slot: ItemSlot::of::<6>(),
                target: Target::None,
            },
            dotaoss_proto::QueueMode::Now,
        )
        .is_illegal(),
        "backpack slot 6 item cannot be used"
    );
}

#[test]
fn play_holds_back_explicit_dead_hero_orders_and_dead_stash_disassemble_is_admitted() {
    let (mut s, [sf]) = TestServer::arena([Seat::rad(HeroId::SHADOW_FIEND).gold(5000)]).build();
    s.hero(sf).buy(ItemId::BRACER);
    let hero_id = s.view(sf).id;
    s.hero(sf).suicide();
    s.wait_death(sf);

    let sf_view = s.view_of(sf).as_view().clone();
    let mut transport = ScriptedTransport {
        inbound: VecDeque::from([
            s.match_start_msg(),
            ServerMsg::Tick(Box::new(dotaoss_proto::SideRecord::new(
                sf_view.tick,
                Team::Radiant,
                sf_view,
                Vec::new(),
                Vec::new(),
            ))),
            ServerMsg::MatchOver {
                winner: Team::Radiant,
                stats: MatchStats {
                    duration: dotaoss_proto::Ticks::new(s.view_of(sf).tick.index()),
                    leaves: Vec::new(),
                    slots: Vec::new(),
                },
            },
        ]),
        outbound: Vec::new(),
    };
    let seated = Seated {
        player: PlayerId(1),
        slot: SlotId::of::<0>(),
        tick_rate: s.session(sf).statics().metadata().tick_rate,
        mode: TickMode::Lockstep,
        hero: Some(HeroId::SHADOW_FIEND),
        rejoin: None,
    };
    let outcome = play_seat(&mut transport, seated, &mut (), |_| {
        [IssuedOrder::unit(
            Some(hero_id),
            Order::Move {
                target: dotaoss_proto::NavTarget::Pos(arena_east(100)),
            },
        )]
    })
    .expect("play completes");

    assert!(!transport.outbound.iter().any(|msg| matches!(
        msg,
        ClientMsg::Order {
            order: Order::Move { .. },
            ..
        }
    )));
    assert_eq!(outcome.unsent_while_dead, 1);

    let stash_slot = ItemSlot::new(BAG_SLOTS as u8).expect("slot");
    assert_eq!(
        s.assert_exact_parity(
            sf,
            None,
            Order::Disassemble { slot: stash_slot },
            dotaoss_proto::QueueMode::Now
        ),
        Verdict::Legal
    );
    s.hero(sf).order(Order::Disassemble { slot: stash_slot });
}

#[test]
fn bot_actions_tracks_queued_ability_without_false_completion() {
    let (mut s, [sf]) = TestServer::arena([Seat::rad(HeroId::SHADOW_FIEND)
        .level(3)
        .learn(Ab::RAZE_NEAR, 1)])
    .build();
    let (sf_id, near, mid) = (
        s.view(sf).id,
        s.view(sf).ability_slot(Ab::RAZE_NEAR),
        s.view(sf).ability_slot(Ab::RAZE_MID),
    );

    s.hero(sf).order(Order::Cast {
        slot: near,
        target: Target::None,
    });
    assert!(s.view(sf).action.is_some_and(|c| {
        c.phase == dotaoss_proto::ActionPhase::CastPoint
            && c.inflictor == Some(dotaoss_proto::Inflictor::Ability(Ab::RAZE_NEAR))
    }));

    let mut actions = BotActions::default();
    actions.bind(Some(sf_id));
    let queued = BotAction {
        kind: BotActionType::UseAbility,
        order: Order::Cast {
            slot: mid,
            target: Target::None,
        },
        once: false,
        effect: Some(BotActionEffect::Ability(Ab::RAZE_MID)),
    };
    actions
        .request(queued.clone(), BotActionMode::Queue)
        .unwrap();
    let bot = BotSession::new(s.session(sf).clone());
    assert_eq!(actions.update(&bot), Some(queued.order));
    assert_eq!(actions.current_type(), BotActionType::UseAbility);

    s.advance(50.ms());
    assert!(s.view(sf).action.is_some_and(|c| {
        c.phase == dotaoss_proto::ActionPhase::CastPoint
            && c.inflictor == Some(dotaoss_proto::Inflictor::Ability(Ab::RAZE_NEAR))
    }));
    let bot = BotSession::new(s.session(sf).clone());
    let _ = actions.update(&bot);
    assert_eq!(actions.current_type(), BotActionType::UseAbility);
}

#[test]
fn bot_actions_tracks_neutral_slot_activation() {
    let artifact = item("item_metamorphic_mandible");
    let tier = neutral_tier_of(artifact).expect("neutral tier");
    let (mut s, [axe]) =
        TestServer::arena([Seat::rad(HeroId::AXE).neutral(tier, artifact, None)]).build();

    let order = Order::Use {
        slot: ItemSlot::NEUTRAL,
        target: Target::None,
    };
    let action = BotAction::ordinary(order, s.view(axe).as_view()).expect("ordinary neutral use");
    assert_eq!(action.effect, Some(BotActionEffect::Item(artifact)));

    let mut bot = BotSession::new(s.session(axe).clone());
    let mut actions = BotActions::default();
    actions.bind(Some(s.view(axe).id));
    actions.request(action, BotActionMode::Replace).unwrap();
    assert_eq!(actions.start_ready(&bot), Some(order));

    let prev_tick = s.view_of(axe).as_view().tick;
    s.step_issued(axe, &[IssuedOrder::hero(order)]);
    let next_view = s.view_of(axe).as_view().clone();
    let next_tick = next_view.tick;
    let next_events: Vec<_> = s
        .session(axe)
        .recent_events()
        .iter()
        .filter(|e| e.tick > prev_tick && e.tick <= next_tick)
        .map(|e| e.kind.clone())
        .collect();
    bot.ingest_tick(
        dotaoss_proto::SideRecord::new(
            next_tick,
            Team::Radiant,
            next_view,
            next_events,
            Vec::new(),
        ),
        &mut (),
    )
    .unwrap();
    assert_eq!(actions.update(&bot), None);
    assert_eq!(actions.current_type(), BotActionType::Idle);
}

#[test]
fn fogged_watcher_does_not_leak_lamp_modifiers_in_live_stateless_and_replay_team_projection() {
    let (mut s, [rad, dire]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_spectator()
        .with_replay_parity()
        .seats([Seat::rad(HeroId::AXE), Seat::dire(HeroId::AXE)])
        .build();

    s.start_game();
    s.advance(1.s());
    let dire_pos = s.view(dire).pos;
    let mut watchers: Vec<_> = s
        .full_view()
        .units()
        .filter(|u| u.kind == Uk::Watcher)
        .map(|u| (u.id, u.pos))
        .collect();
    watchers.sort_by_key(|(_, p)| std::cmp::Reverse(p.distance_squared(dire_pos)));
    assert!(watchers.len() >= 2);
    let ((w1_id, w1_pos), (_, w2_pos)) = (watchers[0], watchers[1]);

    let mark = s.checkpoint();
    s.hero(rad).at(offset(w1_pos, 80, 0)).clear_modifiers(rad);
    let w1_rad = s.require_unit(rad, |u| u.kind == Uk::Watcher && u.pos == w1_pos);
    let w1_rad_id = s.unit_view(w1_rad).id;
    s.hero(rad).order(Order::Move {
        target: dotaoss_proto::NavTarget::Unit(w1_rad_id),
    });
    s.wait_until(4.s(), "Radiant captures Watcher w1", |s| {
        s.full_view()
            .unit(w1_id)
            .is_some_and(|w| w.lit_for == Some(Team::Radiant))
    });

    let spec_w1 = s.full_view().unit(w1_id).unwrap();
    assert_eq!(spec_w1.lit_for, Some(Team::Radiant));
    assert!(spec_w1.has_effect(Ef::VISION_GRANT));
    s.expect_effect(w1_rad, Ef::VISION_GRANT);

    let check_dire = |label: &str, view: &WorldView| {
        for pos in [w1_pos, w2_pos] {
            let w = view
                .units
                .iter()
                .find(|u| u.kind == Uk::Watcher && u.pos == pos)
                .unwrap_or_else(|| panic!("{label}: watcher at {pos:?}"));
            assert_eq!(
                (w.lit_for, w.objective_ready),
                (
                    None,
                    Some(dotaoss_proto::ObjectiveReadiness {
                        radiant: true,
                        dire: true
                    })
                ),
                "{label}"
            );
            assert!(
                !w.effects
                    .iter()
                    .any(|e| matches!(e.id, Ef::VISION_GRANT | Ef::LAMP_OFF)),
                "{label}: leaked lamp"
            );
        }
    };

    check_dire("live Dire view", s.view_of(dire).as_view());
    check_dire(
        "stateless project_view_for_team",
        &project_view_for_team(s.full_view().as_view(), Team::Dire, None),
    );
    s.assert_replay_parity_since(Team::Dire, mark);
    let projected = s.project_replay_views(Team::Dire);
    check_dire(
        "stateful TeamProjector replay",
        projected.values().last().unwrap(),
    );
}

#[test]
fn team_replay_preserves_fogged_killer_bounty_and_roshan_courier_kill() {
    let (mut s, [zeus, axe]) = TestServer::builder()
        .arena_defaults()
        .with_fog()
        .with_replay_parity()
        .seats([
            Seat::rad(HeroId::ZEUS).learn(Ab::THUNDERGODS_WRATH, 1),
            Seat::dire(HeroId::AXE).at(ARENA_WEST).pools(10, 100),
        ])
        .build();
    assert!(!s.can_see(axe, zeus), "Zeus is in fog");
    let mark = s.checkpoint();
    s.hero(zeus).cast(Ab::THUNDERGODS_WRATH).until_death_of(axe);
    let (live, replay) = find_live_and_replay(&mut s, axe, mark, Team::Dire, |ev| match ev {
        EventKind::Died { killer, .. } => Some(killer.is_some()),
        _ => None,
    });
    assert_eq!(live, Some(true));
    assert_eq!(replay, live);

    let (mut sr, [lich, dire]) = TestServer::builder()
        .arena_defaults()
        .with_fog()
        .with_replay_parity()
        .seats([Seat::rad(HeroId::LICH), Seat::dire(HeroId::AXE)])
        .build();
    let cp = sr.checkpoint();
    sr.start_game();
    let courier = sr.courier_unit(lich);
    sr.unit(courier)
        .at(offset(dotaoss_core::ROSHAN_DAY_PIT, 100, 0))
        .stop();
    assert!(
        sr.view_of(dire)
            .units()
            .all(|u| !(u.team == Team::Radiant && u.kind == Uk::Courier))
    );
    sr.wait_until(6.5.s(), "Roshan kills courier", |s| {
        s.player(lich).courier_respawn_left().is_some()
    });
    let (l_rosh, r_rosh) = find_live_and_replay(&mut sr, dire, cp, Team::Dire, |ev| {
        matches!(ev, EventKind::Died { killer: None, .. }).then_some(())
    });
    assert_eq!((l_rosh, r_rosh), (Some(()), Some(())));
}

#[test]
fn team_replay_preserves_visible_ground_item_attack_target() {
    let blades = item("item_blades_of_attack");
    let (mut s, [luna, axe]) = replay_arena([
        Seat::rad(HeroId::LUNA),
        Seat::dire(HeroId::AXE).east(200).item(blades),
    ])
    .build();
    s.hero(axe).drop_item(blades, Target::None);
    let ground_id = s.wait_for_loot(luna, blades, 1.s());
    let mark = s.checkpoint();
    s.hero(luna).attack(ground_id).until_launched();
    let launch_time = s
        .events_for(luna)
        .since(mark)
        .attack_launched()
        .by(luna)
        .first_time()
        .expect("launch time");
    let expected_loot = s.project_replay_views(Team::Radiant)[&launch_time]
        .loot
        .iter()
        .find(|l| l.item == blades)
        .expect("loot in replay")
        .id;
    let replayed_target = s
        .project_replay_events(Team::Radiant)
        .into_iter()
        .find_map(|e| match e.kind {
            EventKind::AttackLaunched { target, .. } if e.time == launch_time => Some(target),
            _ => None,
        });
    assert_eq!(replayed_target, Some(Some(expected_loot)));
}

#[test]
fn replay_metadata_counts_hero_damage_on_minute_boundary() {
    let (mut s, [tiny, axe]) = replay_arena([
        Seat::rad(HeroId::TINY).item(ItemId::DAGON),
        Seat::dire(HeroId::AXE).east(200),
    ])
    .facing_each_other()
    .build();
    s.start_game();
    let hit1 = s
        .hero(tiny)
        .use_item_on(ItemId::DAGON, axe)
        .until_hit_on(axe);
    let (dmg1, lead) = (hit1.amounts_on(axe)[0], hit1.elapsed);
    s.hero(tiny).refresh_hero(true, true);
    s.hero(axe).refresh_hero(true, true);
    s.set_game_time(59);
    let target_wait = 1.s().saturating_sub(lead);
    if !target_wait.is_zero() {
        s.advance(target_wait);
    }
    let dmg2 = s
        .hero(tiny)
        .use_item_on(ItemId::DAGON, axe)
        .until_hit_on(axe)
        .amounts_on(axe)[0];
    s.advance(400.ms());
    assert_eq!(s.clock_secs(), 60, "second Dagon landed at 1:00");

    let meta_bytes = meta_of_replay(Cursor::new(s.replay_bytes())).expect("meta");
    let decoded = meta::decode(meta_bytes.bytes()).expect("decode meta");
    let minute_sample = decoded
        .records
        .iter()
        .filter_map(|r| match r {
            MetaRecord::Sample {
                tick,
                slot: 0,
                stats,
            } => stats
                .iter()
                .find(|(id, _)| *id == stat::HERO_DAMAGE)
                .map(|(_, v)| (*tick, *v)),
            _ => None,
        })
        .max_by_key(|(tick, _)| *tick)
        .map(|(_, v)| v);
    assert_eq!(minute_sample, Some(i64::from(dmg1 + dmg2)));
}

#[test]
fn travelling_spell_projectiles_are_published_in_snapshots_and_replay() {
    for (hero, ab) in [
        (HeroId::PUCK, Ab::ILLUSORY_ORB),
        (HeroId::RATTLETRAP, Ab::ROCKET_FLARE),
        (HeroId::QUEEN_OF_PAIN, Ab::SONIC_WAVE),
    ] {
        let (mut s, [c, axe]) = replay_arena([
            Seat::rad(hero).learn(ab, 1),
            Seat::dire(HeroId::AXE).east(650),
        ])
        .build();
        let aim = s.view(axe).pos;
        let mark = s.checkpoint();
        if hero == HeroId::PUCK {
            let p = s.view(c).pos;
            s.hero(c).cast_vector(ab, aim, aim + (aim - p));
        } else {
            s.hero(c).cast_on(ab, aim);
        }
        let live = s.observe_until_within(
            2.5.s(),
            "projectile in flight until damage",
            |s| has_ability_projectile(&s.view_of(c), ab),
            |s| {
                s.events_for(axe)
                    .since(mark)
                    .damaged(axe)
                    .by_ability(ab)
                    .any()
            },
        );
        let team = s
            .project_replay_views(Team::Radiant)
            .values()
            .any(|v| has_ability_projectile(v, ab));
        let full = full_replay_has_proj(&mut s, ab);
        assert!(
            live && full && team,
            "{ab:?}: live={live}, full={full}, team={team}"
        );
    }
}

#[test]
fn enemy_fog_withholds_ground_aimed_flights_live_and_in_the_replay() {
    for (hero, ab) in [
        (HeroId::BATRIDER, Ab::FLAMEBREAK),
        (HeroId::DEATH_PROPHET, Ab::SILENCE),
        (HeroId::DROW_RANGER, Ab::GUST),
        (HeroId::RATTLETRAP, Ab::HOOKSHOT),
    ] {
        let (mut s, [c, foe]) = fog_replay_arena([
            Seat::rad(hero).learn(ab, 1),
            Seat::dire(HeroId::AXE).offset(0, 3500),
        ])
        .build();
        s.hero(c).cast_on(ab, arena_east(600));
        s.advance(0.5.s());
        assert!(s.history(c).iter().any(|v| has_ability_projectile(v, ab)));
        assert!(!s.history(foe).iter().any(|v| has_ability_projectile(v, ab)));
        assert!(
            s.project_replay_views(Team::Dire)
                .values()
                .all(|v| !has_ability_projectile(v, ab)),
            "{ab:?}"
        );
    }
}

#[test]
fn flamebreak_flight_is_visible_live_and_in_replay() {
    assert_published_flight(HeroId::BATRIDER, Ab::FLAMEBREAK, |s, a| {
        s.events_for(a).damaged(a).by_ability(Ab::FLAMEBREAK).any()
    });
}

#[test]
fn gust_flight_is_visible_live_and_in_replay() {
    assert_published_flight(HeroId::DROW_RANGER, Ab::GUST, |s, a| {
        s.view(a).has_effect(Ef::GUST_SILENCE)
    });
}

#[test]
fn hookshot_flight_is_visible_live_and_in_replay() {
    assert_published_flight(HeroId::RATTLETRAP, Ab::HOOKSHOT, |s, a| {
        s.events_for(a).damaged(a).by_ability(Ab::HOOKSHOT).any()
    });
}

#[test]
fn team_replay_learns_a_felled_rooted_tree_from_a_visible_covered_cell() {
    let at = Vec2::from_ints(1600, 5376);
    let (mut s, [axe, sven]) = fog_replay_arena([
        Seat::rad(HeroId::AXE),
        Seat::dire(HeroId::SVEN)
            .at(offset(at, 104, 0))
            .item("item_tango"),
    ])
    .build();
    s.hero(sven).use_item_on("item_tango", at).until_cast();
    s.wait_until(1.s(), "Sven fells tree", |s| {
        !s.view_of(sven).felled_trees.is_empty()
    });
    let tree_idx = s.view_of(sven).felled_trees[0];
    assert!(s.view_of(axe).felled_trees.contains(&tree_idx));
    s.assert_replay_view_matches_at_current(Team::Radiant, |v| v.felled_trees.contains(&tree_idx));
}

#[test]
fn replay_team_projector_matches_live_ground_zone_ordering() {
    let run = |delay: Duration| {
        let (mut s, [rad, dire]) = replay_arena([
            Seat::rad(HeroId::ALCHEMIST).learn(Ab::ACID_SPRAY, 1),
            Seat::dire(HeroId::ALCHEMIST)
                .east(400)
                .learn(Ab::ACID_SPRAY, 1),
        ])
        .build();
        s.hero(rad).cast_on(Ab::ACID_SPRAY, arena_east(100));
        s.advance(delay);
        s.hero(dire).cast_on(Ab::ACID_SPRAY, arena_east(300));
        s.advance(1.s().saturating_sub(delay));
        assert_eq!(s.view_of(rad).ground_zones.len(), 2);
        let live = s.view_of(rad).ground_zones.clone();
        s.assert_replay_view_matches_at_current(Team::Radiant, |v| v.ground_zones.clone());
        live
    };
    assert_eq!(run(170.ms()), run(340.ms()));
}

#[test]
fn replay_team_projector_preserves_orders_recorded_before_same_tick_snapshot() {
    let (mut s, [_, _]) =
        replay_arena([Seat::rad(HeroId::AXE), Seat::dire(HeroId::SVEN).east(250)]).build();
    s.advance(50.ms());
    let records = s.replay_records();
    let start_info = records
        .iter()
        .find_map(|r| match r {
            ReplayRecord::Msg(ServerMsg::MatchStart { info }) => Some(info.clone()),
            _ => None,
        })
        .expect("MatchStart");
    let spec = records
        .iter()
        .rev()
        .find_map(|r| match r {
            ReplayRecord::Msg(ServerMsg::Spectate(full)) => Some(full.view.clone()),
            _ => None,
        })
        .expect("Spectate");
    let hero_raw = spec.player(SlotId::of::<0>()).and_then(|p| p.unit).unwrap();
    let slot_ord = |unit, order| SlotOrder {
        slot: SlotId::of::<0>(),
        order: dotaoss_proto::RecordedOrder::Unit {
            unit,
            order,
            queue: dotaoss_proto::QueueMode::Now,
        },
    };
    let move_ord = slot_ord(
        Some(hero_raw),
        Order::Move {
            target: dotaoss_proto::NavTarget::Pos(arena_east(100)),
        },
    );
    let buy = slot_ord(
        None,
        Order::Buy {
            item: ItemId::BOOTS,
        },
    );
    let tick = spec.tick;
    let mut projector = SideProjector::for_replay(Team::Radiant);
    assert!(
        projector
            .project_record(&ReplayRecord::Msg(ServerMsg::MatchStart {
                info: start_info,
            }))
            .is_some()
    );
    let mut out = Vec::new();
    for rec in [
        ReplayRecord::Orders {
            tick,
            orders: vec![move_ord.clone(), buy.clone()],
        },
        ReplayRecord::Msg(ServerMsg::Spectate(Box::new(
            dotaoss_proto::FullRecord::new(tick, spec, Vec::new()),
        ))),
    ] {
        projector.project_record_into(&rec, &mut out);
    }
    projector.drain_buffered_orders(&mut out);

    let (mut saw_snap, mut projected) = (false, Vec::new());
    for msg in out {
        match msg {
            ServerMsg::Tick(rec) if rec.tick == tick => saw_snap = true,
            ServerMsg::Orders { tick: t, orders } if t == tick => projected.extend(orders),
            _ => {}
        }
    }
    assert!(
        saw_snap
            && projected.len() == 2
            && matches!(
                (&projected[0].order, &move_ord.order),
                (
                    dotaoss_proto::RecordedOrder::Unit {
                        unit: Some(_),
                        order: got,
                        ..
                    },
                    dotaoss_proto::RecordedOrder::Unit { order: want, .. }
                ) if got == want
            )
    );
    assert_eq!(projected[1], buy);
}

#[test]
fn replay_planted_trees_preserve_live_sighting_order() {
    let (mut s, [axe, _]) = replay_arena([
        Seat::rad(HeroId::AXE)
            .at(OPEN_MID)
            .items(["item_branches", "item_branches"]),
        Seat::dire(HeroId::SVEN).at(offset(OPEN_MID, 1200, 0)),
    ])
    .build();
    for (dx, count) in [(150, 1), (-150, 2)] {
        s.hero(axe)
            .use_item_on("item_branches", offset(OPEN_MID, dx, 0))
            .until_cast();
        s.wait_until(1.s(), "tree planted", |s| {
            s.view_of(axe).planted_trees.len() == count
        });
    }
    let live = s.view_of(axe).planted_trees.clone();
    assert!(live[0].pos.x > live[1].pos.x);
    s.assert_replay_view_matches_at_current(Team::Radiant, |v| v.planted_trees.clone());
}

#[test]
fn replay_disguised_illusion_matches_live_attack_action_phase() {
    let (mut s, [axe, drow]) = replay_arena([
        Seat::rad(HeroId::AXE).at(OPEN_MID).no_auto_attack(),
        Seat::dire(HeroId::DROW_RANGER)
            .at(offset(OPEN_MID, 350, 0))
            .items([ItemId::MANTA, item("item_mask_of_madness")]),
    ])
    .build();
    s.hero(axe).root_self(15.s());
    let illus = s.spawn_manta_illusions(drow);
    s.hero(drow)
        .use_item("item_mask_of_madness")
        .until_cast()
        .stop();
    for ill in &illus {
        s.unit(*ill).attack(axe);
    }
    let mark = s.checkpoint();
    let saw_phase = s.observe_until_within(
        2.s(),
        "disguised illusion attack action_phase",
        |s| {
            s.view_of(axe)
                .units()
                .any(|u| u.team == Team::Dire && u.kind == Uk::Hero && u.action.is_some())
        },
        |s| s.events_for(axe).since(mark).damaged(axe).by_attack().any(),
    );
    assert!(saw_phase);
    s.assert_replay_parity_since(Team::Radiant, mark);
}

#[test]
fn replay_events_preserve_dead_caster_source_and_inflictor_on_lingering_dot() {
    let (mut s, [axe, veno]) = replay_arena([
        Seat::rad(HeroId::AXE).no_auto_attack(),
        Seat::dire(HeroId::VENOMANCER)
            .east(300)
            .learn(Ab::VENOMOUS_GALE, 1),
    ])
    .build();
    s.hero(axe).root_self(15.s());
    s.hero(veno)
        .cast_on(Ab::VENOMOUS_GALE, ARENA_WEST)
        .until_effect(axe, Ef::VENOMANCER_VENOMOUS_GALE);
    s.hero(axe).destroy(veno);
    s.wait_death(veno);

    let mark = s.checkpoint();
    let is_gale = |ev: &EventKind| {
        matches!(
            ev,
            EventKind::Damaged {
                source: Some(_),
                inflictor: Some(Inflictor::Ability(Ab::VENOMOUS_GALE)),
                ..
            }
        )
    };
    let live = s.wait_event_within(axe, mark, 3.5.s(), "lingering Gale DoT", is_gale);
    let EventKind::Damaged { amount: amt, .. } = live.kind else {
        unreachable!()
    };
    assert!(s.project_replay_events(Team::Radiant).iter().any(|e| {
        e.time == live.time
            && is_gale(&e.kind)
            && matches!(e.kind, EventKind::Damaged { amount, .. } if amount == amt)
    }));
}

#[test]
fn live_and_replay_team_views_agree_on_ground_zones_lit_by_essence_distiller_bottle() {
    let (mut s, [lina, alch]) = fog_replay_arena([
        Seat::rad(HeroId::LINA).item("item_essence_distiller"),
        Seat::dire(HeroId::ALCHEMIST)
            .east(250)
            .level(7)
            .learn(Ab::ACID_SPRAY, 4),
    ])
    .build();
    s.hero(lina).destroy(alch);
    s.wait_death(alch);
    s.hero(alch).respawn();
    s.wait_respawn(alch);

    let spot = arena_east(500);
    s.hero(lina)
        .use_item_on("item_essence_distiller", spot)
        .until_cast();
    s.advance(150.ms());
    s.hero(lina).at(Vec2::from_ints(2000, 2000));
    s.hero(alch)
        .at(offset(spot, 800, 0))
        .cast_on(Ab::ACID_SPRAY, spot)
        .until_cast();
    s.wait_until(2.s(), "Radiant sees Dire Acid Spray", |s| {
        s.ground_zone_count(lina, Ab::ACID_SPRAY) > 0
    });
    s.assert_replay_view_matches_at_current(Team::Radiant, |v| {
        v.ground_zones
            .iter()
            .any(|z| z.inflictor == dotaoss_proto::Inflictor::Ability(Ab::ACID_SPRAY))
    });
}

#[test]
fn replay_team_projector_leaks_scepter_max_level_and_diverges_from_live_view() {
    let (mut s, [inv, sven]) = fog_replay_arena([
        Seat::rad(HeroId::INVOKER).learn(Ab::QUAS, 1),
        Seat::dire(HeroId::SVEN).east(400),
    ])
    .build();
    s.hero(inv)
        .scepter()
        .choose_upgrade(UpgradeKind::Scepter, 1);
    s.wait_until(1.s(), "Quas max_level becomes 9", |s| {
        s.view(inv).ability(Ab::QUAS).max_level == 9
    });
    assert_eq!(s.seen_hero(sven, inv).ability(Ab::QUAS).max_level, 8);
    s.assert_replay_view_matches_at_current(Team::Dire, |v| {
        v.hero(HeroId::INVOKER).unwrap().ability(Ab::QUAS).max_level
    });
}

#[test]
fn item_proc_does_not_leak_real_hero_among_illusions_and_matches_replay() {
    let (mut s, [lion, axe]) = fog_replay_arena([
        Seat::rad(HeroId::LION)
            .learn(Ab::HEX, 1)
            .items(["item_manta", "item_phylactery"]),
        Seat::dire(HeroId::AXE).east(350),
    ])
    .passive()
    .build();
    let _ = s.spawn_manta_illusions(lion);

    let mark = s.checkpoint();
    s.hero(lion)
        .face_toward(axe)
        .cast_on(Ab::HEX, axe)
        .until_cast();
    let _ = s.wait_event(axe, mark, "Phylactery Proc", |ev| {
        matches!(ev, EventKind::Proc { .. })
    });
    let (live_c, replay_c) = find_live_and_replay(&mut s, axe, mark, Team::Dire, |ev| match ev {
        EventKind::Proc { carrier, .. } => Some(*carrier),
        _ => None,
    });
    assert_eq!((live_c, replay_c), (Some(None), Some(None)));
}

#[test]
fn replay_tree_felled_visibility_matches_live_for_fogged_own_cut() {
    let (mut s, [lina, _]) = fog_replay_arena([
        Seat::rad(HeroId::LINA).learn(Ab::LIGHT_STRIKE_ARRAY, 1),
        Seat::dire(HeroId::AXE).at(Vec2::from_ints(14000, 14000)),
    ])
    .passive()
    .build();
    let (_, tree) = s.nearest_tree(ARENA_WEST);
    s.hero(lina)
        .at(offset(tree, -200, 0))
        .face_toward(tree)
        .hold()
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, tree)
        .until_cast();
    let mark = s.checkpoint();
    s.hero(lina).at(Vec2::from_ints(2000, 2000)).hold();
    s.advance(1.s());

    let (live, replay) = find_live_and_replay(&mut s, lina, mark, Team::Radiant, |ev| {
        matches!(ev, EventKind::TreeFelled { at, .. } if at.within(tree, Fixed::from_int(300)))
            .then_some(())
    });
    assert_eq!(live, replay);
}

#[test]
fn replay_team_projector_matches_live_died_assists_for_disguised_killer() {
    let (mut s, [mk, axe, pudge]) = replay_arena([
        Seat::rad(HeroId::MONKEY_KING).item("item_manta"),
        Seat::rad(HeroId::AXE).east(120),
        Seat::dire(HeroId::PUDGE).east(240),
    ])
    .build();
    let _ = s.spawn_manta_illusions(mk);
    s.hero(pudge).set_pools(25, 100);
    s.hero(axe).attack(pudge).until_hit().stop();
    s.hero(pudge).set_pools(1, 100);
    let m0 = s.checkpoint();
    s.hero(mk).attack(pudge).until_death_of(pudge);

    let (live, replay) = find_live_and_replay(&mut s, pudge, m0, Team::Dire, |ev| match ev {
        EventKind::Died {
            killer, assists, ..
        } => Some((*killer, *assists)),
        _ => None,
    });
    assert!(
        live.is_some_and(|(k, _)| k.is_none()),
        "killer masked while MK has illusions"
    );
    assert_eq!(live, replay);
}

#[test]
fn replay_team_projector_preserves_team_ping_on_visible_dropped_loot() {
    let (mut s, [rad, _]) = fog_replay_arena([
        Seat::rad(HeroId::AXE).item("item_branches"),
        Seat::dire(HeroId::AXE).east(2500),
    ])
    .build();
    s.hero(rad).drop_item("item_branches", arena_east(50));
    let loot_id = s.wait_for_loot(rad, "item_branches", 1.s());
    let line = Line {
        to: Audience::Team,
        body: Body::Ping(Ping {
            kind: PingKind::Regular,
            at: PingAt::Unit(loot_id),
        }),
    };
    let heard = s.send_line(rad, line);
    let is_unit_ping = |body: &Body| {
        matches!(
            body,
            Body::Ping(Ping {
                at: PingAt::Unit(_),
                ..
            })
        )
    };
    assert!(heard.iter().any(|h| is_unit_ping(&h.line.body)));
    let mut proj = SideProjector::for_replay(Team::Radiant);
    assert!(s.replay_records().into_iter().any(|rec| matches!(
        proj.project_record(&rec),
        Some(ServerMsg::Heard(Heard { line, .. })) if is_unit_ping(&line.body)
    )));
}

#[test]
fn replay_parity_tb_public_conjure_image_single_level_up() {
    let (mut s, [tb, axe]) = replay_arena([
        Seat::rad(HeroId::TERRORBLADE).learn(Ab::CONJURE_IMAGE, 1),
        Seat::dire(HeroId::AXE).east(300),
    ])
    .build();
    s.hero(tb).cast(Ab::CONJURE_IMAGE).until_cast();
    s.wait_until(1.s(), "Conjure Image spawns", |s| {
        s.view(tb).allied_illusions_of(HeroId::TERRORBLADE).count() >= 1
    });
    let (m0, t_lvl) = (s.checkpoint(), s.game_time());
    s.hero(tb).level(2);
    let live = s
        .events_for(axe)
        .since(m0)
        .all()
        .filter(|e| matches!(e.kind, EventKind::LevelUp { .. }))
        .count();
    let replay = s
        .project_replay_events(Team::Dire)
        .into_iter()
        .filter(|e| e.time >= t_lvl && matches!(e.kind, EventKind::LevelUp { .. }))
        .count();
    assert_eq!((live, replay), (1, 1));
}

#[test]
fn replay_parity_gyro_homing_missile_mark_retained_after_death() {
    let (mut s, [gyro, axe]) = replay_arena([
        Seat::rad(HeroId::GYROCOPTER).learn(Ab::HOMING_MISSILE, 1),
        Seat::dire(HeroId::AXE).east(900),
    ])
    .build();
    s.hero(gyro).cast_on(Ab::HOMING_MISSILE, axe).until_cast();
    s.hero(gyro).suicide();
    s.wait_death(gyro);
    s.assert_replay_view_matches_at_current(Team::Radiant, |view| {
        let mark = view
            .units()
            .find(|u| u.team == Team::Dire && u.kind == Uk::Hero)
            .expect("Axe visible via Homing Missile")
            .effect(Ef::HOMING_MISSILE)
            .expect("HOMING_MISSILE mark retained");
        assert_eq!(mark.caster, None, "dead caster cleared to None");
        (mark.id, mark.caster.is_some())
    });
}

/// Every message a replay player gives, from the start of `player` to the end of the replay.
fn played_messages(mut player: dotaoss_replay::reader::ReplayPlayer) -> Vec<ServerMsg> {
    let mut messages = Vec::new();
    for _ in 0..1_000_000 {
        if player.finished() {
            return messages;
        }
        assert!(
            player.error().is_none(),
            "replay error: {:?}",
            player.error()
        );
        messages.extend(player.read_messages_through(u32::MAX));
    }
    panic!("the replay did not end");
}

/// The world a viewer who took `messages` in holds at their end.
fn world_after(messages: &[ServerMsg]) -> WorldView {
    let mut seat =
        dotaoss_client_sdk::Seat::watching(dotaoss_client_sdk::SessionOptions::default());
    for message in messages {
        if let Err(error) = seat.ingest(message.clone(), &mut ()) {
            panic!("the viewer refuses {message:?}: {error:?}");
        }
    }
    seat.session()
        .and_then(dotaoss_client_sdk::ClientSession::current)
        .expect("a world")
        .clone()
}

#[test]
fn a_replay_read_from_any_keyframe_tells_the_same_match_as_one_read_from_its_start() {
    let (mut s, [axe, lina]) = replay_arena([
        Seat::rad(HeroId::AXE).at(ARENA_WEST),
        Seat::dire(HeroId::LINA).offset(0, 700),
    ])
    .build();
    s.hero(axe).attack(lina);
    // Two keyframes' worth of play (one every 30 game seconds).
    let start = s.clock_secs();
    s.wait_for_game_clock(start + 65, 120.s());
    let bytes = s.replay_bytes();
    let keyframes = dotaoss_replay::reader::scan_keyframes(&mut Cursor::new(&bytes)).expect("scan");
    assert!(keyframes.len() >= 2, "keyframes: {keyframes:?}");
    let from_start = played_messages(dotaoss_replay::reader::ReplayPlayer::from_bytes(
        bytes.clone(),
    ));
    let world = world_after(&from_start);
    for (tick, offset) in keyframes {
        let player =
            dotaoss_replay::reader::ReplayPlayer::from_keyframe(Cursor::new(bytes.clone()), offset)
                .expect("opens at its keyframe");
        let joined = played_messages(player);
        assert_eq!(
            world_after(&joined),
            world,
            "the world after the keyframe of tick {tick}"
        );
        // From the first message of a later tick on, both readers are told the very same messages.
        let later = |messages: &[ServerMsg]| -> Vec<ServerMsg> {
            let tick_of = |message: &ServerMsg| match message {
                ServerMsg::Tick(rec) => Some(rec.tick),
                ServerMsg::Spectate(full) => Some(full.tick),
                ServerMsg::Orders { tick, .. } => Some(*tick),
                ServerMsg::WorkshopCastability(view) => Some(view.tick),
                _ => None,
            };
            let at = messages
                .iter()
                .position(|m| tick_of(m).is_some_and(|at| at.index() > tick))
                .expect("a tick after the keyframe");
            messages[at..].to_vec()
        };
        assert_eq!(
            later(&joined),
            later(&from_start),
            "the messages after tick {tick}"
        );
    }
}

type ViewEdit = fn(&mut WorldView);

fn sf_solomid() -> (TestServer, [SeatHandle; 2]) {
    TestServer::builder()
        .preset(RulePreset::SoloMid)
        .seats([
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::dire(HeroId::SHADOW_FIEND),
        ])
        .build()
}

fn sf_session(
    statics: &std::sync::Arc<dotaoss_client_sdk::MatchStatic>,
    ack: Option<AckPolicy>,
) -> ClientSession {
    let mut opts = SessionOptions::default();
    if let Some(a) = ack {
        opts.ack = a;
    }
    ClientSession::seat(
        statics.clone(),
        SlotId::of::<0>(),
        Some(HeroId::SHADOW_FIEND),
        opts,
    )
    .unwrap()
}

struct Reshape(ViewEdit);

impl Observer for Reshape {
    type Error = Infallible;
    fn prepare(&mut self, view: &mut WorldView) -> Result<(), Infallible> {
        (self.0)(view);
        Ok(())
    }
}

fn later(base: &WorldView, dt: u32) -> WorldView {
    let mut v = base.clone();
    v.tick = v.tick.saturating_add(dotaoss_proto::Ticks::new(dt));
    v
}

fn side_rec(view: WorldView, events: Vec<EventKind>) -> dotaoss_proto::SideRecord {
    let tick = view.tick;
    let team = view.viewer.unwrap_or(Team::Radiant);
    dotaoss_proto::SideRecord::new(tick, team, view, events, Vec::new())
}

fn fold_events(
    session: &mut ClientSession,
    view: WorldView,
    events: Vec<EventKind>,
) -> Result<(), SessionError> {
    session.ingest(ServerMsg::Tick(Box::new(side_rec(view, events))), &mut ())?;
    Ok(())
}

fn fold_view(session: &mut ClientSession, view: WorldView) -> Result<(), SessionError> {
    fold_events(session, view, Vec::new())
}

fn standing_order(s: &TestServer, seat: SeatHandle) -> Option<Order> {
    s.session(seat)
        .ledger()
        .standing(None)
        .and_then(|(_, i)| i.unit_order().cloned())
}

#[test]
fn client_session_ledger_standing_orders_and_tp_events() {
    use dotaoss_client_sdk::IssuedOrder;
    use dotaoss_core::rules;
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::EntityId;
    use dotaoss_proto::EventKind;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::ItemId;
    use dotaoss_proto::Order;
    use dotaoss_proto::RulePreset;
    use dotaoss_proto::SlotId;
    use dotaoss_proto::Team;
    use dotaoss_scenarios::helpers::has_ev;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::offset;

    let (mut s, [rad, _]) = TestServer::builder()
        .preset(RulePreset::SoloMid)
        .with_replay_parity()
        .seats([
            Seat::rad(HeroId::SHADOW_FIEND)
                .item(ItemId::HEALING_SALVE)
                .learn(Ab::RAZE_NEAR, 1),
            Seat::dire(HeroId::SHADOW_FIEND),
        ])
        .build();

    let bogus = IssuedOrder::hero(Order::Attack {
        target: dotaoss_proto::AttackTarget::Unit(EntityId::new(9_000, 1)),
    });
    s.hero(rad)
        .try_order(bogus.unit_order().cloned().expect("unit order"))
        .expect_any_rejected();
    assert!(!s.session(rad).ledger().repeats(bogus));

    let home = s.view(rad).pos;
    let walk = Order::Move {
        target: dotaoss_proto::NavTarget::Pos(offset(home, 1_500, 1_500)),
    };
    s.hero(rad).order(walk);
    s.advance(150.ms());
    assert_eq!(standing_order(&s, rad), Some(walk));

    s.hero(rad)
        .set_pools(50, 100)
        .use_item_on(ItemId::HEALING_SALVE, rad)
        .until_cast();
    assert_eq!(standing_order(&s, rad), Some(walk));
    s.hero(rad).cast(Ab::RAZE_NEAR).until_completed();
    assert_eq!(standing_order(&s, rad), Some(walk));

    let dir_move = Order::MoveDirection {
        toward: offset(home, 0, 700),
    };
    s.hero(rad).order(dir_move);
    assert_eq!(standing_order(&s, rad), Some(dir_move));
    assert!(!s.session(rad).ledger().repeats(IssuedOrder::hero(walk)));

    // Cancelled TP emits Teleported(landed=false); completed TP emits Teleported(landed=true) & clears ledger.
    let tp_ev = |want| move |ev: &EventKind| matches!(ev, EventKind::Teleported { slot, landed } if *slot == SlotId::of::<0>() && *landed == want);
    let t1 = s.tower(rad, Team::Radiant, rules::LANE_MID, 1);
    s.hero(rad).refresh();
    let mark_tp = s.checkpoint();
    s.hero(rad).use_item_on(ItemId::TOWN_PORTAL_SCROLL, t1);
    s.advance(0.4.s());
    s.hero(rad).stop();
    assert!(has_ev(&s, rad, mark_tp, tp_ev(false)));

    s.hero(rad)
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .refresh()
        .order(walk);
    let mark_tp2 = s.checkpoint();
    s.hero(rad).use_item_on(ItemId::TOWN_PORTAL_SCROLL, t1);
    s.wait_until(6.s(), "TP scroll lands", |s| {
        has_ev(s, rad, mark_tp2, tp_ev(true))
    });
    assert_eq!(standing_order(&s, rad), None);
}

#[test]
fn client_session_attack_launch_bursts_do_not_evict_recent_events() {
    use dotaoss_bot_sdk::AttackLaunchObservation;
    use dotaoss_bot_sdk::BotSession;
    use dotaoss_client_sdk::AckPolicy;
    use dotaoss_client_sdk::MAX_RECENT_EVENTS;
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::EventKind;
    use dotaoss_proto::SkippedTick;

    let (s, [rad, _]) = sf_solomid();
    let (statics, base_view) = (
        s.session(rad).statics().clone(),
        s.view_of(rad).as_view().clone(),
    );

    for skipped in [false, true] {
        let mut cs = BotSession::new(sf_session(&statics, Some(AckPolicy::Never)));
        cs.ingest_tick(side_rec(base_view.clone(), Vec::new()), &mut ())
            .unwrap();
        let attacker = cs.own_hero().unwrap().id;
        let cast_ev = EventKind::AbilityCast {
            caster: attacker,
            ability: Ab::RAZE_NEAR,
            point: None,
            aim_end: None,
            target: None,
            facing: None,
            level: None,
            audience: None,
        };
        let v1 = later(&base_view, 1);
        cs.ingest_tick(side_rec(v1, vec![cast_ev]), &mut ())
            .unwrap();
        let before = cs.recent_events().clone();
        let mut v2 = later(cs.current().unwrap(), if skipped { 2 } else { 1 });
        let launch_t = if skipped {
            dotaoss_proto::Tick::new(v2.tick.index() - 1)
        } else {
            v2.tick
        };
        let burst = vec![
            EventKind::AttackLaunched {
                attacker,
                target: None
            };
            MAX_RECENT_EVENTS
        ];
        if skipped {
            v2.skipped_ticks = vec![SkippedTick {
                tick: launch_t,
                events: burst,
            }];
            cs.ingest_tick(side_rec(v2, Vec::new()), &mut ()).unwrap();
        } else {
            cs.ingest_tick(side_rec(v2, burst), &mut ()).unwrap();
        }
        assert_eq!(cs.recent_events(), &before);
        assert_eq!(
            cs.entity(attacker).unwrap().last_attack_launched,
            Some(AttackLaunchObservation {
                tick: launch_t.index(),
                target: None
            })
        );
    }
}

#[test]
fn client_session_hostile_snapshot_validation_rejects_tampering() {
    use dotaoss_client_sdk::AckPolicy;
    use dotaoss_client_sdk::IngestError;
    use dotaoss_client_sdk::SessionError;
    use dotaoss_core::rules;
    use dotaoss_proto::AggroView;
    use dotaoss_proto::Angle;
    use dotaoss_proto::EffectId as Ef;
    use dotaoss_proto::EffectView;
    use dotaoss_proto::EntityId;
    use dotaoss_proto::ItemId;
    use dotaoss_proto::LootView;
    use dotaoss_proto::ProjectileView;
    use dotaoss_proto::ServerMsg;
    use dotaoss_proto::StockView;
    use dotaoss_proto::Team;
    use dotaoss_proto::UnitKind as Uk;
    use dotaoss_proto::Vec2;

    let (mut s, [rad, _]) = sf_solomid();
    let (statics, base_view) = (
        s.session(rad).statics().clone(),
        s.view_of(rad).as_view().clone(),
    );
    let make_session = || {
        let mut cs = sf_session(&statics, Some(AckPolicy::Never));
        fold_view(&mut cs, base_view.clone()).unwrap();
        cs
    };

    let eid = |idx| EntityId::new(idx, 1);
    let missile = |idx| ProjectileView {
        id: eid(idx),
        pos: Vec2::ZERO,
        facing: Angle::default(),
        team: Team::Radiant,
        source: None,
        target: None,
        inflictor: None,
        seen_by: None,
        model: None,
        disjointable: false,
        homing: false,
    };
    let loot = |idx| LootView {
        level: 1,
        id: eid(idx),
        pos: Vec2::ZERO,
        item: ItemId::HEALING_SALVE,
        charges: None,
        seen_by: None,
    };
    for ids in [[1, 2, 3], [1, 3, 2], [3, 2, 1], [1, 2, 2]] {
        let (mut cs1, mut v1) = (make_session(), later(&base_view, 1));
        v1.projectiles = ids.map(missile).to_vec();
        assert_eq!(fold_view(&mut cs1, v1).is_ok(), ids == [1, 2, 3]);
        let (mut cs2, mut v2) = (make_session(), later(&base_view, 1));
        v2.loot = ids.map(loot).to_vec();
        assert_eq!(fold_view(&mut cs2, v2).is_ok(), ids == [1, 2, 3]);
    }

    let (mut cs, mut v) = (make_session(), later(&base_view, 1));
    let eff = EffectView {
        key: 0,
        effective_controls: 0,
        id: Ef(0),
        time: None,
        stacks: None,
        caster: None,
        inflictor: None,
    };
    v.units
        .iter_mut()
        .find(|u| u.kind == Uk::Hero)
        .unwrap()
        .effects = vec![eff; rules::MAX_EFFECTS_PER_UNIT];
    assert_eq!(fold_view(&mut cs, v.clone()), Ok(()));
    let mut v2 = later(&v, 1);
    v2.units
        .iter_mut()
        .find(|u| u.kind == Uk::Hero)
        .unwrap()
        .effects
        .push(eff);
    assert!(matches!(
        fold_view(&mut cs, v2),
        Err(SessionError::LimitExceeded { .. })
    ));

    let fold_edits: [ViewEdit; 2] = [
        |v| v.felled_trees = vec![3, 1],
        |v| {
            let shelf = |team| StockView {
                team,
                item: ItemId::HEALING_SALVE,
                left: 1,
                restock_left: dotaoss_proto::Ticks::ZERO,
            };
            v.stock = vec![shelf(Team::Dire), shelf(Team::Radiant)];
        },
    ];
    for edit in fold_edits {
        let (mut cs, mut v) = (make_session(), later(&base_view, 1));
        edit(&mut v);
        assert!(fold_view(&mut cs, v).is_err());
    }

    let observer_edits: [ViewEdit; 3] = [
        |v| v.units.reverse(),
        |v| v.tick = dotaoss_proto::Tick::ZERO,
        |v| {
            v.aggro.push(AggroView {
                unit: EntityId::new(99_999, 1),
                target: Some(EntityId::new(99_998, 1)),
                swing: None,
                returning: false,
                held_for: None,
                draw_wait: None,
                engaged: false,
                aggressive: false,
                chasing: false,
            });
        },
    ];
    for edit in observer_edits {
        let mut cs = make_session();
        let msg = ServerMsg::Tick(Box::new(side_rec(later(&base_view, 1), Vec::new())));
        assert!(matches!(
            cs.ingest(msg, &mut Reshape(edit)),
            Err(IngestError::Session(_))
        ));
    }

    // Untagged extra own-hero copy (missing ILLUSION effect) rejected with AmbiguousOwnHero.
    s.hero(rad).item(ItemId::MANTA);
    let _ = s.spawn_manta_illusions(rad);
    let mut bad = s.view_of(rad).as_view().clone();
    bad.units
        .iter_mut()
        .find(|u| u.is_illusion)
        .unwrap()
        .effects
        .retain(|e| e.id != Ef::ILLUSION);
    let mut cs = sf_session(&statics, Some(AckPolicy::Never));
    assert!(matches!(
        cs.ingest_tick(side_rec(bad, Vec::new()), &mut ()),
        Err(IngestError::Session(SessionError::AmbiguousOwnHero { .. }))
    ));
}

#[test]
fn client_session_lair_snapshot_validation() {
    use dotaoss_client_sdk::IngestError;
    use dotaoss_client_sdk::SessionError;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::ObjectiveKind;
    use dotaoss_proto::ObjectiveSet;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (sl, [lrad]) = TestServer::builder()
        .no_creeps()
        .rule(|r| r.objectives = ObjectiveSet::of(ObjectiveKind::Roshan))
        .seats([Seat::rad(HeroId::SHADOW_FIEND)])
        .build();
    let (lstat, lview) = (
        sl.session(lrad).statics().clone(),
        sl.view_of(lrad).as_view().clone(),
    );
    let cases: [(ViewEdit, SessionError); 5] = [
        (
            |v| v.lairs[0].falls = 1,
            SessionError::Stream("lair fall count and time disagree"),
        ),
        (|v| v.lairs[0].lair = 255, SessionError::LairOutOfRange(255)),
        (
            |v| {
                v.lairs[0].fell_at = Some(
                    v.game_tick(dotaoss_proto::Ticks::new(
                        dotaoss_core::rules::DOTA_PREGAME_TICKS,
                    ))
                    .saturating_add(dotaoss_proto::Ticks::new(1)),
                )
            },
            SessionError::LairTimeOutOfRange(0),
        ),
        (
            |v| v.lairs[0].alive_known_by.dire = true,
            SessionError::LairAudience(0),
        ),
        (
            |v| v.lairs.push(v.lairs[0]),
            SessionError::Stream("lair records are not strictly sorted by map index"),
        ),
    ];
    for (edit, want) in cases {
        let mut cs1 = sf_session(&lstat, None);
        let mut v = lview.clone();
        edit(&mut v);
        assert!(matches!(
            cs1.ingest_tick(side_rec(v, Vec::new()), &mut ()),
            Err(IngestError::Session(ref e)) if *e == want
        ));

        let mut cs2 = sf_session(&lstat, None);
        assert!(matches!(
            cs2.ingest_tick(side_rec(lview.clone(), Vec::new()), &mut Reshape(edit)),
            Err(IngestError::Session(ref e)) if *e == want
        ));
    }
}

#[test]
fn client_inbox_does_not_fold_events_across_spectator_viewer_switch() {
    use dotaoss_client_sdk::ClientSession;
    use dotaoss_client_sdk::Inbox;
    use dotaoss_client_sdk::SessionOptions;
    use dotaoss_proto::EventKind;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::ServerMsg;
    use dotaoss_proto::Team;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (s, [axe, lion]) =
        TestServer::arena([Seat::rad(HeroId::AXE), Seat::dire(HeroId::LION).east(250)])
            .with_replay_parity()
            .build();
    let mut session =
        ClientSession::spectator(s.session(axe).statics().clone(), SessionOptions::default());
    let mut inbox = Inbox::default();
    let (base_rad, base_dire, rad_hero) = (
        (*s.view_of(axe)).clone(),
        (*s.view_of(lion)).clone(),
        s.view(axe).id,
    );

    for step in 1u32..=34 {
        let mut rad = base_rad.clone();
        rad.tick = base_rad
            .tick
            .saturating_add(dotaoss_proto::Ticks::new(step));
        rad.viewer = Some(Team::Radiant);
        let events = if step == 34 {
            vec![EventKind::LevelUp {
                unit: rad_hero,
                level: 2,
            }]
        } else {
            Vec::new()
        };
        inbox
            .push(ServerMsg::Tick(Box::new(side_rec(rad, events))))
            .unwrap();
    }
    let mut dire = base_dire;
    dire.tick = base_rad.tick.saturating_add(dotaoss_proto::Ticks::new(35));
    dire.viewer = Some(Team::Dire);
    inbox
        .push(ServerMsg::Tick(Box::new(side_rec(dire, Vec::new()))))
        .unwrap();

    for msg in inbox.take_all() {
        session.ingest(msg, &mut ()).unwrap();
    }
    assert!(
        !session
            .recent_events()
            .iter()
            .any(|ev| matches!(ev.kind, EventKind::LevelUp { unit, level: 2 } if unit == rad_hero))
    );
}

#[test]
fn client_session_chat_and_passive_slot_admission() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::Audience;
    use dotaoss_proto::Body;
    use dotaoss_proto::Heard;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::Line;
    use dotaoss_proto::Order;
    use dotaoss_proto::RejectReason as Rj;
    use dotaoss_proto::ServerMsg;
    use dotaoss_proto::SlotId;
    use dotaoss_proto::Speaker;
    use dotaoss_proto::Target;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    // 1. Session ingests Heard for both a dead ally (respawn_left > 0) and an alive fogged enemy.
    let (mut s, [rad, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::dire(HeroId::AXE).at(arena_east(4000)),
    ])
    .with_fog()
    .build();
    s.hero(rad).suicide();
    let snap = s.view_of(rad).as_view().clone();
    assert!(!snap.players[0].respawn_left.is_zero() && snap.players[0].unit.is_some());
    assert!(snap.players[1].respawn_left.is_zero() && snap.players[1].unit.is_none());

    let mut session = s.session(rad).clone();
    for (slot, to, text, expect_dead) in [
        (SlotId::of::<0>(), Audience::Team, "dead ally", true),
        (
            SlotId::of::<1>(),
            Audience::All,
            "alive fogged enemy",
            false,
        ),
    ] {
        let msg = ServerMsg::Heard(Heard {
            tick: Some(snap.tick),
            from: Speaker::Seat(slot),
            line: Line {
                to,
                body: Body::Text(text.to_string()),
            },
        });
        assert!(matches!(
            session.ingest(msg, &mut ()),
            Ok(dotaoss_client_sdk::Ingested::Passed(_))
        ));
        let player = session.current().unwrap().player(slot).unwrap();
        assert_eq!(!player.respawn_left.is_zero(), expect_dead);
    }

    // 2. Passive Great Cleave is refused while active Storm Hammer is admitted on the server.
    let (s2, [sven, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(2)
            .skills(&[(Ab::STORM_BOLT, 1), (Ab::GREAT_CLEAVE, 1)]),
        Seat::dire(HeroId::AXE).east(300),
    ])
    .build();
    let storm_slot = s2.view(sven).ability_slot(Ab::STORM_BOLT);
    let cleave_slot = s2.view(sven).ability_slot(Ab::GREAT_CLEAVE);
    assert!(s2.view(sven).ability(Ab::GREAT_CLEAVE).passive);
    let foe_id = s2.entity_of(sven, foe).unwrap();
    let cast_storm = Order::Cast {
        slot: storm_slot,
        target: Target::Unit(foe_id),
    };
    assert!(
        !s2.session(sven)
            .admission_facts()
            .unwrap()
            .admit(None, cast_storm, dotaoss_proto::QueueMode::Now)
            .is_illegal()
    );
    assert_eq!(
        s2.server_admission(sven, None, cast_storm, dotaoss_proto::QueueMode::Now),
        Ok(())
    );
    assert_eq!(
        s2.assert_exact_parity(
            sven,
            None,
            Order::Cast {
                slot: cleave_slot,
                target: Target::None,
            },
            dotaoss_proto::QueueMode::Now,
        ),
        dotaoss_core::admission::Verdict::Illegal(Rj::NotCastable)
    );
}

#[test]
fn replay_recorded_orders_preserve_hud_slots_for_hidden_slot_heroes() {
    use dotaoss_client_sdk::MatchStatic;

    for (hero, ability) in [
        (HeroId::RATTLETRAP, Ab::HOOKSHOT),
        (HeroId::SNAPFIRE, Ab::MORTIMER_KISSES),
    ] {
        let (mut s, [caster, target]) =
            replay_arena([Seat::rad(hero).level(6), Seat::dire(HeroId::AXE).east(500)])
                .order_delay(0, 100.ms())
                .build();

        let hud_slot = s.view(caster).ability_slot(ability);
        assert!(
            usize::from(hud_slot.index()) < s.view(caster).abilities.len(),
            "{hero:?}: {ability:?} must appear on the projected HUD bar"
        );
        // Both Clockwerk and Snapfire hide Scepter/Shard slots ahead of their ultimate,
        // so the projected HUD index (3) differs from the internal book index (5).
        assert_eq!(
            hud_slot,
            AbilitySlot::of::<3>(),
            "{hero:?}: expected shifted HUD slot 3 for {ability:?}"
        );
        assert!(
            s.view(caster).abilities.len() <= 5,
            "{hero:?}: hidden slots must remain absent so internal book slot 5 is out of HUD bounds (len={})",
            s.view(caster).abilities.len()
        );

        s.hero(caster).order(Order::Learn { slot: hud_slot });
        s.wait_until(1.s(), "ultimate learned", |s| {
            s.view(caster).ability(ability).level == Some(1)
        });
        let aim = s.view(target).pos;
        s.hero(caster).cast_on(ability, aim).until_cast();
        s.advance(200.ms());

        let records = s.replay_records();
        let start_info = records
            .iter()
            .find_map(|r| match r {
                ReplayRecord::Msg(ServerMsg::MatchStart { info }) => Some(info.clone()),
                _ => None,
            })
            .expect("MatchStart");

        // 1. Raw ReplayRecord::Orders must preserve the HUD/view slot (3), never book slot (5).
        let raw_ability_orders: Vec<Order> = records
            .iter()
            .filter_map(|r| match r {
                ReplayRecord::Orders { orders, .. } => Some(orders.as_slice()),
                _ => None,
            })
            .flatten()
            .filter_map(|o| match &o.order {
                dotaoss_proto::RecordedOrder::Unit { order, .. } => Some(*order),
                _ => None,
            })
            .filter(|o| matches!(o, Order::Learn { .. } | Order::Cast { .. }))
            .collect();
        assert_eq!(
            raw_ability_orders.len(),
            2,
            "{hero:?}: expected recorded Learn + Cast in ReplayRecord::Orders, got {raw_ability_orders:?}"
        );
        for ord in &raw_ability_orders {
            match ord {
                Order::Learn { slot } | Order::Cast { slot, .. } => {
                    assert_eq!(
                        *slot, hud_slot,
                        "{hero:?}: ReplayRecord::Orders must record HUD slot {hud_slot:?}, got {slot:?}"
                    );
                }
                other => unreachable!("unexpected filtered order {other:?}"),
            }
        }

        // 2. Replaying through SideProjector + ClientSession admission audit must report Legal
        //    with zero false Illegal(EmptySlot) rejections.
        let mut projector = SideProjector::for_replay(Team::Radiant);
        let mut session = ClientSession::seat(
            MatchStatic::new(&start_info).expect("match static"),
            SlotId::of::<0>(),
            Some(hero),
            SessionOptions::default(),
        )
        .expect("replay session");
        let mut prev_session: Option<ClientSession> = None;
        let mut projected = Vec::new();
        let mut audited_learn = 0usize;
        let mut audited_cast = 0usize;

        for rec in &records {
            projected.clear();
            projector.project_record_into(rec, &mut projected);
            for msg in projected.drain(..) {
                match msg {
                    ServerMsg::Tick(_) => {
                        prev_session = session.current().is_some().then(|| session.clone());
                        session.ingest(msg, &mut ()).expect("ingest projected tick");
                    }
                    ServerMsg::Orders { orders, .. } => {
                        for ord in orders {
                            if let dotaoss_proto::RecordedOrder::Unit { unit, order, queue } =
                                ord.order
                            {
                                match order {
                                    Order::Learn { slot } => {
                                        let audit = prev_session
                                            .as_ref()
                                            .expect("Learn tick has preceding projected view");
                                        let facts =
                                            audit.admission_facts().expect("admission facts");
                                        assert_eq!(slot, hud_slot);
                                        assert_eq!(
                                            facts.admit(unit, order, queue),
                                            Verdict::Legal,
                                            "{hero:?}: recorded Learn must audit Legal against projected view"
                                        );
                                        audited_learn += 1;
                                    }
                                    Order::Cast { slot, .. } => {
                                        let audit = prev_session
                                            .as_ref()
                                            .expect("Cast tick has preceding projected view");
                                        let facts =
                                            audit.admission_facts().expect("admission facts");
                                        assert_eq!(slot, hud_slot);
                                        assert_eq!(
                                            facts.admit(unit, order, queue),
                                            Verdict::Legal,
                                            "{hero:?}: recorded Cast must audit Legal against projected view"
                                        );
                                        audited_cast += 1;
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        assert_eq!(audited_learn, 1, "{hero:?}: must audit recorded Learn");
        assert_eq!(audited_cast, 1, "{hero:?}: must audit recorded Cast");
    }
}

#[test]
fn replay_recorded_orders_follow_moving_ability_bar_across_order_delay() {
    use dotaoss_client_sdk::{ClientSession, MatchStatic, SessionOptions};
    use dotaoss_core::admission::Verdict;

    let (mut s, [kotl, _]) = TestServer::builder()
        .arena_defaults()
        .with_replay_parity()
        .order_delay(0, 200.ms())
        .seats([
            Seat::rad(HeroId::KEEPER_OF_THE_LIGHT)
                .level(6)
                .item(item("item_ultimate_scepter"))
                .learn(Ab::SPIRIT_FORM, 1),
            Seat::dire(HeroId::AXE).east(600),
        ])
        .build();

    let hud_slot_of = |s: &TestServer, ab: Ab| -> AbilitySlot {
        let idx = s
            .view(kotl)
            .abilities
            .iter()
            .position(|a| a.id == ab)
            .unwrap_or_else(|| panic!("expected {ab:?} on KotL HUD bar"));
        AbilitySlot::new(u8::try_from(idx).expect("HUD slot index fits u8")).expect("slot")
    };

    let spirit_form_slot = hud_slot_of(&s, Ab::SPIRIT_FORM);
    let wisp_before = hud_slot_of(&s, Ab::WILL_O_WISP);
    assert!(
        !s.view(kotl)
            .abilities
            .iter()
            .any(|a| a.id == Ab::SOLAR_BIND),
        "Solar Bind must be hidden before Spirit Form activates"
    );

    // Issue Spirit Form, then advance inside the 200 ms delay window so Will-O-Wisp is admitted
    // against the pre-shift HUD bar while Spirit Form is still in flight.
    s.hero(kotl).order(Order::Cast {
        slot: spirit_form_slot,
        target: Target::None,
    });
    s.advance(100.ms());
    assert!(
        !s.view(kotl).has_effect(Ef::SPIRIT_FORM),
        "Spirit Form must still be in flight during the order delay window"
    );
    assert_eq!(
        hud_slot_of(&s, Ab::WILL_O_WISP),
        wisp_before,
        "Will-O-Wisp must still sit at its pre-shift HUD slot at admission time"
    );
    let wisp_spot = offset(s.view(kotl).pos, 300, 0);
    s.hero(kotl).order(Order::Cast {
        slot: wisp_before,
        target: Target::Pos(wisp_spot),
    });

    s.wait_until(1.s(), "Spirit Form and Will-O-Wisp both execute", |s| {
        s.view(kotl).has_effect(Ef::SPIRIT_FORM)
            && !s
                .view(kotl)
                .ability(Ab::WILL_O_WISP)
                .cooldown_left()
                .is_zero()
    });
    let wisp_after = hud_slot_of(&s, Ab::WILL_O_WISP);
    assert_eq!(
        wisp_after,
        AbilitySlot::new(wisp_before.index() + 1).expect("slot"),
        "Solar Bind appearing before Will-O-Wisp must shift Will-O-Wisp by +1 on the HUD bar"
    );
    s.advance(100.ms());

    let records = s.replay_records();
    let start_info = records
        .iter()
        .find_map(|r| match r {
            ReplayRecord::Msg(ServerMsg::MatchStart { info }) => Some(info.clone()),
            _ => None,
        })
        .expect("MatchStart");

    let mut projector = SideProjector::for_replay(Team::Radiant);
    let mut session = ClientSession::seat(
        MatchStatic::new(&start_info).expect("match static"),
        SlotId::of::<0>(),
        Some(HeroId::KEEPER_OF_THE_LIGHT),
        SessionOptions::default(),
    )
    .expect("replay session");
    let mut prev_session: Option<ClientSession> = None;
    let mut projected = Vec::new();
    let mut cast_slots_and_ids = Vec::new();

    for rec in &records {
        projected.clear();
        projector.project_record_into(rec, &mut projected);
        for msg in projected.drain(..) {
            match msg {
                ServerMsg::Tick(_) => {
                    prev_session = session.current().is_some().then(|| session.clone());
                    session.ingest(msg, &mut ()).expect("ingest projected tick");
                }
                ServerMsg::Orders { orders, .. } => {
                    for ord in orders {
                        if let dotaoss_proto::RecordedOrder::Unit {
                            unit,
                            order: order @ Order::Cast { slot, .. },
                            queue,
                        } = ord.order
                        {
                            let audit = prev_session
                                .as_ref()
                                .expect("Cast tick has preceding projected view");
                            let hero_id = audit
                                .current()
                                .expect("current view")
                                .player(SlotId::of::<0>())
                                .and_then(|p| p.unit)
                                .expect("hero entity");
                            let ab_id = audit
                                .current()
                                .expect("current view")
                                .unit(hero_id)
                                .expect("hero unit")
                                .abilities
                                .get(usize::from(slot.index()))
                                .map(|a| a.id);
                            let facts = audit.admission_facts().expect("admission facts");
                            assert_eq!(
                                facts.admit(unit, order, queue),
                                Verdict::Legal,
                                "recorded Cast at slot {slot:?} ({ab_id:?}) must audit Legal against T-1 bar"
                            );
                            cast_slots_and_ids.push((slot, ab_id));
                        }
                    }
                }
                _ => {}
            }
        }
    }

    assert_eq!(
        cast_slots_and_ids,
        vec![
            (spirit_form_slot, Some(Ab::SPIRIT_FORM)),
            (wisp_after, Some(Ab::WILL_O_WISP)),
        ],
        "delayed Will-O-Wisp order must be recorded at its T-1 shifted HUD slot, not the stale Solar Bind slot"
    );
}
