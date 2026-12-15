//! Client-core, BotActions, and replay team-projection parity tests driven by real
//! `TestServer` wire snapshots and replays (zero synthetic `WorldView` / `UnitView` stubs).

use std::collections::VecDeque;
use std::io::Cursor;
use std::time::Duration;

use dotaoss_bot::bot_actions::{
    BotAction, BotActionEffect, BotActionMode, BotActionType, BotActions,
};
use dotaoss_bot::{BotSession, play_seat};
use dotaoss_client::courier::CourierCommand;
use dotaoss_client::shop::{PurchaseAvailability, purchase_availability};
use dotaoss_client::{IssuedOrder, Seated, Transport};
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

    let sell0 = Order::Sell { slot: ItemSlot(0) };
    let learn0 = Order::Learn {
        slot: AbilitySlot(0),
    };
    assert_eq!(
        s.assert_exact_parity(axe, None, sell0, false),
        Verdict::Illegal(Rj::EmptySlot)
    );
    assert_eq!(
        s.assert_exact_parity(axe, None, learn0, false),
        Verdict::Illegal(Rj::CannotLearn)
    );

    // Fill dead hero's 9 bag slots + 1 stash slot, then move post-fall Circlet onto courier.
    for _ in 0..=BAG_SLOTS {
        s.hero(axe).buy(ItemId::CIRCLET);
    }
    s.unit(courier)
        .move_item(ItemSlot(BAG_SLOTS as u8), ItemSlot(0));
    s.wait_until(1.s(), "courier holds Circlet", |s| {
        s.unit_view(courier).has_item(ItemId::CIRCLET)
    });
    assert_eq!(
        s.assert_exact_parity(axe, Some(courier_id), sell0, false),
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
            artifact: 0,
            enchantment: 0,
        },
        false,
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
    let Order::Move {
        target: Target::Pos(dest),
    } = CourierCommand::GoToSecretShop
        .order(s.session(axe))
        .expect("GoToSecretShop order")
        .order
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
    assert!(
        s.view(pugna)
            .channel
            .is_some_and(|ch| ch.ability == Ab::LIFE_DRAIN)
    );

    let cast_ward = Order::Cast {
        slot: s.view(pugna).ability_slot(Ab::NETHER_WARD),
        target: Target::Pos(arena_east(120)),
    };
    assert_eq!(
        s.assert_exact_parity(pugna, None, cast_ward, false),
        Verdict::Legal
    );
    s.hero(pugna).order(cast_ward);
    s.advance(100.ms());
    assert!(
        s.view(pugna)
            .channel
            .is_some_and(|ch| ch.ability == Ab::LIFE_DRAIN),
        "casting Nether Ward during Pugna Life Drain preserves the channel"
    );
}

#[test]
fn channel_preserves_freezing_field_on_ignores_channel_mango_and_stops_on_stop() {
    let mango = item("item_enchanted_mango");
    let (mut s, [cm, _]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .level(6)
            .learn(Ab::FREEZING_FIELD, 1)
            .item(mango),
        Seat::dire(HeroId::AXE),
    ])
    .build();
    s.hero(cm).cast(Ab::FREEZING_FIELD).until_cast();
    assert!(
        s.view(cm)
            .channel
            .is_some_and(|ch| ch.ability == Ab::FREEZING_FIELD)
    );

    let use_mango = Order::Use {
        slot: s.view(cm).item_slot(mango),
        target: Target::None,
    };
    assert_eq!(
        s.assert_exact_parity(cm, None, use_mango, false),
        Verdict::Legal
    );
    s.hero(cm).order(use_mango);
    s.advance(100.ms());
    assert!(
        s.view(cm)
            .channel
            .is_some_and(|ch| ch.ability == Ab::FREEZING_FIELD),
        "Mango ignores channel"
    );

    s.hero(cm).stop();
    s.wait_for_channel_end(cm, 1.s());
    let move_ord = Order::Move {
        target: Target::Pos(arena_east(300)),
    };
    assert_eq!(
        s.assert_exact_parity(cm, None, move_ord, false),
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
    if s.view(am).slot_of(ItemId::ELDWURMS_EDDA) != Some(ItemSlot(6)) {
        s.hero(am).move_item_to(ItemId::IRON_BRANCH, ItemSlot(6));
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
                false,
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
            false,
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
                false,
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
                slot: ItemSlot(6),
                target: Target::None,
            },
            false,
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
            ServerMsg::Tick(dotaoss_proto::SideRecord::new(
                sf_view.tick,
                Team::Radiant,
                sf_view,
                Vec::new(),
                Vec::new(),
            )),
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
        slot: SlotId(0),
        tick_rate: s.session(sf).statics().metadata().tick_rate,
        mode: TickMode::Lockstep,
        hero: Some(HeroId::SHADOW_FIEND),
        rejoin: None,
    };
    let outcome = play_seat(&mut transport, seated, &mut (), |_| {
        [IssuedOrder {
            unit: Some(hero_id),
            order: Order::Move {
                target: Target::Pos(arena_east(100)),
            },
            queue: false,
        }]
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

    let stash_slot = ItemSlot(BAG_SLOTS as u8);
    assert_eq!(
        s.assert_exact_parity(sf, None, Order::Disassemble { slot: stash_slot }, false),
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
    assert!(
        s.view(sf)
            .cast
            .is_some_and(|c| c.ability == Some(Ab::RAZE_NEAR))
    );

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
    actions.request(queued, BotActionMode::Queue).unwrap();
    let bot = BotSession::new(s.session(sf).clone());
    assert_eq!(actions.update(&bot), Some(queued.order));
    assert_eq!(actions.current_type(), BotActionType::UseAbility);

    s.advance(50.ms());
    assert!(
        s.view(sf)
            .cast
            .is_some_and(|c| c.ability == Some(Ab::RAZE_NEAR))
    );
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
        target: Target::Unit(w1_rad_id),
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
            assert_eq!((w.lit_for, w.objective_ready), (None, None), "{label}");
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
        EventKind::Died { killer, bounty, .. } => Some((killer.is_some(), *bounty)),
        _ => None,
    });
    assert!(live.is_some_and(|(k, b)| k && b.is_some_and(|g| g > 0)));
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
        s.player(lich).courier_respawn_left.is_some()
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
    let hero_raw = spec.player(SlotId(0)).and_then(|p| p.unit).unwrap();
    let slot_ord = |unit, order| SlotOrder {
        slot: SlotId(0),
        unit,
        order,
        queue: false,
    };
    let move_ord = slot_ord(
        Some(hero_raw),
        Order::Move {
            target: Target::Pos(arena_east(100)),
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
            orders: vec![move_ord, buy],
        },
        ReplayRecord::Msg(ServerMsg::Spectate(dotaoss_proto::FullRecord::new(
            tick,
            spec,
            Vec::new(),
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
            && projected[0].order == move_ord.order
            && projected[0].unit.is_some()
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
    assert!(live[0].x > live[1].x);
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
                .any(|u| u.team == Team::Dire && u.kind == Uk::Hero && u.action_phase.is_some())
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
        v.ground_zones.iter().any(|z| z.ability == Ab::ACID_SPRAY)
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
    let _ = s.wait_event(axe, mark, "Phylactery ItemProc", |ev| {
        matches!(ev, EventKind::ItemProc { .. })
    });
    let (live_c, replay_c) = find_live_and_replay(&mut s, axe, mark, Team::Dire, |ev| match ev {
        EventKind::ItemProc { carrier, .. } => Some(*carrier),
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
    s.hero(pudge).set_pools(10, 100);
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
    let mut seat = dotaoss_client::Seat::watching(dotaoss_client::SessionOptions::default());
    for message in messages {
        if let Err(error) = seat.ingest(message.clone(), &mut ()) {
            panic!("the viewer refuses {message:?}: {error:?}");
        }
    }
    seat.session()
        .and_then(dotaoss_client::ClientSession::current)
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
