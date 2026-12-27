mod tests {
    use crate::chat::SeatChat;
    use crate::draft::{AllPickTimings, DraftComplete};
    use crate::game::{Drift, MatchConfig, MatchConfigError, MatchSecrets, OrderDelay};
    use dotaoss_core::Catalogue;
    use dotaoss_core::{DOTA_ID, rules_for};
    use dotaoss_proto::RulePreset;
    use dotaoss_proto::{
        Cheat, DraftedKit, EntityId, EventKind, Fixed, HeroId, MapId, MatchInfo, Order, Pick,
        SlotId, SlotOrder, Team, Tick, TickMode, Vec2, WorldView,
    };
    use std::sync::Arc;

    use crate::session::*;

    fn five_vs_five_picks() -> Vec<Pick> {
        let heroes = [
            HeroId::SHADOW_FIEND,
            HeroId::SVEN,
            HeroId::CRYSTAL_MAIDEN,
            HeroId::LINA,
            HeroId::AXE,
            HeroId::PUDGE,
            HeroId::QUEEN_OF_PAIN,
            HeroId::DRAGON_KNIGHT,
            HeroId::BANE,
            HeroId::ZEUS,
        ];
        heroes
            .into_iter()
            .enumerate()
            .map(|(i, hero)| Pick {
                slot: SlotId::new(i as u8).expect("slot fits"),
                team: if i < 5 { Team::Radiant } else { Team::Dire },
                hero,
            })
            .collect()
    }

    #[test]
    fn match_new_returns_err_instead_of_panicking_on_refused_setup() {
        let mut rules = rules_for(DOTA_ID, RulePreset::HeroDemo);
        rules.needs_cheats = true;
        let setup = MatchSetup {
            map: MapId(99),
            rules,
            mode: TickMode::Lockstep,
            ack_timeout_ticks: 30,
            draft: DraftSetup::Fixed(five_vs_five_picks()),
            delays: Vec::new(),
            starting_gold_lost: Vec::new(),
            neutral_items: false,
            catalogue: Catalogue::FULL,
            sandbox: None,
            chat: SeatChat::Pings,
            disconnect_grace_ticks: None,
        };
        let secrets = MatchSecrets::from_seed(7);
        let err = Match::new_with(&crate::KITS, &setup, &secrets)
            .err()
            .expect("refused map id");
        assert!(
            matches!(
                err,
                SetupError::Config(MatchConfigError::UnsupportedMap { .. })
            ),
            "expected UnsupportedMap, got {err:?}"
        );
    }

    fn duel_seats() -> Vec<crate::DraftSeat> {
        vec![
            crate::DraftSeat::player(SlotId::of::<0>(), Team::Radiant),
            crate::DraftSeat::player(SlotId::of::<1>(), Team::Dire),
        ]
    }

    fn all_pick_duel() -> Match {
        duel(DraftSetup::AllPick(AllPickTimings {
            seats: duel_seats(),
            allowed_heroes: None,
            same_heroes: true,
            forced_hero: None,
            default_hero: None,
            select_ticks: 30,
            penalty_ticks: 0,
            strategy_ticks: 0,
        }))
    }

    /// A match of two about to be drafted, on a released server.
    fn duel(draft: DraftSetup) -> Match {
        let setup = MatchSetup {
            map: DOTA_ID,
            rules: rules_for(DOTA_ID, RulePreset::SoloMid),
            mode: TickMode::Lockstep,
            ack_timeout_ticks: 30,
            draft,
            delays: Vec::new(),
            starting_gold_lost: Vec::new(),
            neutral_items: false,
            catalogue: Catalogue::FULL,
            sandbox: None,
            chat: SeatChat::Pings,
            disconnect_grace_ticks: None,
        };
        let mut game = Match::new_with(&crate::KITS, &setup, &MatchSecrets::from_seed(7))
            .expect("a duel to draft");
        game.test_drifts_mut().as_released();
        game
    }

    fn drafted(picks: Vec<Pick>, kits: Option<Vec<DraftedKit>>) -> DraftComplete {
        DraftComplete {
            picks,
            kits,
            gold_lost: Vec::new(),
            cm_draft: None,
        }
    }

    #[test]
    fn an_ability_draft_with_nothing_left_to_pick_ends_and_cancels_the_match() {
        let mut timings = crate::AdTimings::standard(duel_seats());
        timings.config.pick_timeout_ticks = 1;
        timings.strategy_ticks = 0;
        let mut run_dry = duel(DraftSetup::AbilityDraft(timings.clone()));
        let draft = run_dry.test_draft_mut().expect("a draft");
        draft.test_ability_session().test_take_all();
        let mut whole = duel(DraftSetup::AbilityDraft(timings));
        for _ in 0..20 {
            run_dry.step();
            whole.step();
        }
        assert!(run_dry.is_cancelled());
        assert_eq!(run_dry.drifts(), 1);
        assert!(run_dry.outcome().is_some_and(|end| end.winner.is_none()));
        assert!(!whole.is_cancelled());
        assert!(whole.sim_tick().is_some(), "as many turns draft a duel");
        assert_eq!(whole.drifts(), 0);
    }

    #[test]
    fn a_match_tells_how_often_each_kind_of_order_drifted() {
        let mut game = all_pick_duel();
        while game.sim_tick().is_none() {
            game.step();
            assert!(game.tick().index() < 100, "a duel is drafted by then");
        }
        assert_eq!(game.drifts_by_order(), std::collections::BTreeMap::new());
        let world = game.test_world_mut();
        world.drifts.as_released();
        for label in ["buy", "move", "buy"] {
            let tag = crate::game::OrderTag {
                giver: SlotId::of::<0>(),
                seq: 1,
                label,
            };
            world.with_order_in_hand(tag, |world| world.note_drift(Drift::STALE));
        }
        world.note_drift(Drift::STALE);
        game.test_drifts_mut().note(Drift::STALE, 0);
        let told = game.drifts_by_order();
        assert_eq!(told, [("buy", 2), ("move", 1), ("none", 2)].into());
        assert_eq!(told.values().sum::<u64>(), game.drifts());
    }

    #[test]
    fn a_draft_no_match_can_be_made_of_cancels_the_match() {
        let duel: Vec<Pick> = [(0, Team::Radiant), (1, Team::Dire)]
            .map(|(slot, team)| Pick {
                slot: SlotId::new(slot).expect("a seat"),
                team,
                hero: HeroId::SVEN,
            })
            .to_vec();
        for (what, done) in [
            ("a seat without a hero", drafted(duel[..1].to_vec(), None)),
            ("no seat with a hero", drafted(Vec::new(), None)),
            ("no kits", drafted(duel.clone(), Some(Vec::new()))),
        ] {
            let mut game = all_pick_duel();
            assert!(!game.test_spawn_from_draft(done), "{what}");
            assert!(game.is_cancelled(), "{what}");
            assert_eq!(game.drifts(), 1, "{what}");
            assert!(game.outcome().is_some_and(|end| end.winner.is_none()));
            assert!(game.step().outcome.is_some());
            let order = MatchCommand::Seat(dotaoss_proto::SeatOrder::Glyph);
            assert_eq!(
                game.submit(SlotId::of::<0>(), 1, None, order),
                Err(SubmitError::MatchOver)
            );
        }
        let mut game = all_pick_duel();
        assert!(game.test_spawn_from_draft(drafted(duel, None)));
        assert!(!game.is_cancelled());
        assert_eq!(game.drifts(), 0);
    }

    #[test]
    fn match_step_exposes_phase_sight_audit_and_recycled_projections() {
        let setup = MatchSetup {
            map: DOTA_ID,
            rules: rules_for(DOTA_ID, RulePreset::Default),
            mode: TickMode::Lockstep,
            ack_timeout_ticks: 30,
            draft: DraftSetup::Fixed(five_vs_five_picks()),
            delays: Vec::new(),
            starting_gold_lost: Vec::new(),
            neutral_items: true,
            catalogue: Catalogue::FULL,
            sandbox: None,
            chat: SeatChat::Pings,
            disconnect_grace_ticks: None,
        };
        let secrets = MatchSecrets::from_seed(42);
        let mut m = Match::new_with(&crate::KITS, &setup, &secrets).expect("valid 5v5 setup");
        assert_eq!(m.tick(), Tick::ZERO);
        assert_eq!(m.phase(), Phase::PreGame);
        let report = m.step();
        assert_eq!(report.tick, Tick::new(1));
        assert!(report.outcome.is_none());
        let rec = m.record();
        assert_eq!(rec.tick, Tick::new(1));
        assert!(!rec.view.units.is_empty());
        let rad = Arc::clone(m.side(Side::Radiant));
        let dire = Arc::clone(m.side(Side::Dire));
        assert_eq!(rad.team, Team::Radiant);
        assert_eq!(dire.team, Team::Dire);
        m.recycle_side(rad);
        m.recycle_side(dire);
        let mut audits = Vec::new();
        m.audit_hero_vision(&mut audits);
        assert_eq!(audits.len(), 10);
        let fountains = dotaoss_core::map_of(DOTA_ID).fountains;
        assert!(m.sight().lit(Team::Radiant, fountains[0]));
        assert!(!m.sight().lit(Team::Radiant, fountains[1]));
    }

    #[test]
    fn castability_after_side_clone_and_recycle_preserves_tick_events_and_orders() {
        use dotaoss_proto::ItemId;

        let setup = MatchSetup {
            map: DOTA_ID,
            rules: rules_for(DOTA_ID, RulePreset::Default),
            mode: TickMode::Lockstep,
            ack_timeout_ticks: 30,
            draft: DraftSetup::Fixed(five_vs_five_picks()),
            delays: Vec::new(),
            starting_gold_lost: Vec::new(),
            neutral_items: false,
            catalogue: Catalogue::FULL,
            sandbox: None,
            chat: SeatChat::Pings,
            disconnect_grace_ticks: None,
        };
        let mut m = Match::new_with(&crate::KITS, &setup, &MatchSecrets::from_seed(99))
            .expect("valid setup");

        // Tick 1: Radiant slot 0 buys an Iron Branch so tick 1 carries distinct orders & events.
        m.submit(
            SlotId::of::<0>(),
            1,
            Some(m.tick()),
            MatchCommand::Unit {
                unit: None,
                order: Order::Buy {
                    item: ItemId::IRON_BRANCH,
                },
                queue: dotaoss_proto::QueueMode::Now,
            },
        )
        .expect("buy branch");
        let _ = m.step();
        let prev = Arc::clone(m.side(Side::Radiant));
        let prev_events = prev.events.clone();
        let prev_orders = prev.orders.clone();
        assert!(!prev_events.is_empty(), "tick 1 must produce events");
        assert!(!prev_orders.is_empty(), "tick 1 must produce orders");

        // Tick 2: Radiant slot 0 buys a Healing Salve so tick 2 has distinct orders & events.
        m.submit(
            SlotId::of::<0>(),
            2,
            Some(m.tick()),
            MatchCommand::Unit {
                unit: None,
                order: Order::Buy {
                    item: ItemId::HEALING_SALVE,
                },
                queue: dotaoss_proto::QueueMode::Now,
            },
        )
        .expect("buy salve");
        let _ = m.step();
        let cur = Arc::clone(m.side(Side::Radiant));
        assert_ne!(
            cur.events, prev_events,
            "tick 2 events must differ from tick 1"
        );
        assert_ne!(
            cur.orders, prev_orders,
            "tick 2 orders must differ from tick 1"
        );

        // Recycle tick 1's Arc while tick 2's Arc is still held, then query castability(Radiant).
        // `project_side` swaps `prev` out of `spare_sides` and must rewrite events & orders too.
        m.recycle_side(prev);
        let _ = m.castability(Side::Radiant);
        let after = m.side(Side::Radiant);
        assert_eq!(after.tick, cur.tick);
        assert_eq!(after.view, cur.view);
        assert_eq!(
            after.events, cur.events,
            "castability() after spare swap must preserve tick 2 events"
        );
        assert_eq!(
            after.orders, cur.orders,
            "castability() after spare swap must preserve tick 2 orders"
        );
    }

    #[test]
    fn recycle_side_rejects_foreign_and_cloned_match_records() {
        let setup = MatchSetup {
            map: DOTA_ID,
            rules: rules_for(DOTA_ID, RulePreset::Default),
            mode: TickMode::Lockstep,
            ack_timeout_ticks: 30,
            draft: DraftSetup::Fixed(five_vs_five_picks()),
            delays: Vec::new(),
            starting_gold_lost: Vec::new(),
            neutral_items: false,
            catalogue: Catalogue::FULL,
            sandbox: None,
            chat: SeatChat::Pings,
            disconnect_grace_ticks: None,
        };
        let mut m1 =
            Match::new_with(&crate::KITS, &setup, &MatchSecrets::from_seed(1)).expect("m1");
        let mut m2 =
            Match::new_with(&crate::KITS, &setup, &MatchSecrets::from_seed(2)).expect("m2");
        let mut m3 = m1.clone();
        let _ = m1.step();
        let _ = m2.step();
        let _ = m3.step();

        let from_m2 = Arc::clone(m2.side(Side::Radiant));
        let from_m3 = Arc::clone(m3.side(Side::Radiant));
        // Step m2 and m3 again so strong_count on `from_m2`/`from_m3` drops to 1.
        let _ = m2.step();
        let _ = m2.side(Side::Radiant);
        let _ = m3.step();
        let _ = m3.side(Side::Radiant);
        // Drop m2/m3 so `from_m2`/`from_m3` are guaranteed unshared.
        drop(m2);
        drop(m3);

        m1.recycle_side(from_m2);
        assert!(
            !m1.test_spare_side_is_some(Side::Radiant),
            "foreign Match's SideRecord must be rejected"
        );
        m1.recycle_side(from_m3);
        assert!(
            !m1.test_spare_side_is_some(Side::Radiant),
            "cloned Match's SideRecord must be rejected"
        );

        // Same-match unshared SideRecord from an earlier tick IS admitted into spare_sides.
        let from_m1_t1 = Arc::clone(m1.side(Side::Radiant));
        let _ = m1.step();
        let _ = m1.side(Side::Radiant);
        assert_eq!(Arc::strong_count(&from_m1_t1), 1);
        m1.recycle_side(from_m1_t1);
        assert!(
            m1.test_spare_side_is_some(Side::Radiant),
            "same-match unshared SideRecord must be admitted"
        );
    }

    #[test]
    fn match_and_local_match_agree_per_tick() {
        use crate::local::{LocalMatch, LocalMessage};
        use dotaoss_proto::{AbilitySlot, ItemId, OutgoingOrder, ReplayRecord, ServerMsg};

        let picks = vec![
            Pick {
                slot: SlotId::of::<0>(),
                team: Team::Radiant,
                hero: HeroId::SHADOW_FIEND,
            },
            Pick {
                slot: SlotId::of::<1>(),
                team: Team::Dire,
                hero: HeroId::QUEEN_OF_PAIN,
            },
        ];
        let secrets = MatchSecrets::from_seed(0xC0DE_4242);
        let cfg = MatchConfig {
            match_id: secrets.match_id,
            master_key: secrets.master_key,
            stream: secrets.stream,
            picks,
            map: DOTA_ID,
            rules: rules_for(DOTA_ID, RulePreset::SoloMid),
            mode: TickMode::Lockstep,
            ack_timeout_ticks: 30,
            cheats: false,
            spawn_modifiers: Vec::new(),
            immortal_structures: false,
            immortal_heroes: false,
            neutral_items: true,
            starting_gold_lost: Vec::new(),
            economy_events: Vec::new(),
            catalogue: Catalogue::FULL,
            death_limit_override: None,
            fixed_respawn_override: None,
            skip_fountain_linger: false,
        };
        let delays = [OrderDelay { base: 2, jitter: 1 }, OrderDelay::NONE];

        let (mut local, opening) =
            LocalMatch::new_shared_with(&crate::KITS, &cfg, &delays, true).expect("local match");
        let mut machine = Match::from_config_with(&crate::KITS, &cfg, &delays, SeatChat::Pings)
            .expect("match machine");

        let extract_stream = |stream: &[LocalMessage]| {
            let mut rec = None;
            let mut cast = None;
            for msg in stream {
                match msg {
                    LocalMessage::Tick(r) => rec = Some(r.as_ref().clone()),
                    LocalMessage::Wire(w) => {
                        if let ServerMsg::WorkshopCastability(c) = w.as_ref() {
                            cast = Some(c.clone());
                        }
                    }
                }
            }
            let rec = rec.expect("tick record");
            (rec.view, rec.events, cast)
        };

        let check_tick = |machine: &mut Match,
                          local: &mut LocalMatch,
                          streams: &[Vec<LocalMessage>],
                          expected_orders: Option<&[SlotOrder]>| {
            let tick = machine.tick().index();
            assert_eq!(tick, local.tick(), "tick index diverged");
            assert_eq!(
                machine.hash().0,
                local.hash(),
                "world hash diverged at tick {tick}"
            );

            if let Some(local_slot_orders) = expected_orders {
                assert_eq!(
                    machine.last_taken_orders(),
                    local_slot_orders,
                    "taken orders diverged at tick {tick}"
                );
            }

            let mut match_tape = Vec::new();
            match_tape.push(ReplayRecord::Orders {
                tick: Tick::new(tick),
                orders: machine.last_taken_orders().to_vec(),
            });
            let (full_view, full_events, side_facts) = {
                let rec = machine.record();
                (rec.view.clone(), rec.events.clone(), rec.side_facts.clone())
            };
            if !side_facts.is_empty() {
                match_tape.push(ReplayRecord::SideFacts(side_facts));
            }
            match_tape.push(ReplayRecord::Msg(ServerMsg::Spectate(Box::new(
                dotaoss_proto::FullRecord {
                    tick: Tick::new(tick),
                    view: full_view,
                    events: full_events,
                },
            ))));

            let mut raw_casts = Vec::new();
            for (seat_idx, side) in [(0usize, Side::Radiant), (1usize, Side::Dire)] {
                let (local_view, local_events, local_cast) = extract_stream(&streams[seat_idx]);
                let (side_rec, bot_cast, raw_cast) = machine.project_side(side, true);
                assert_eq!(
                    side_rec.view, local_view,
                    "{side:?} side view diverged at tick {tick}"
                );
                assert_eq!(
                    side_rec.events, local_events,
                    "{side:?} side events diverged at tick {tick}"
                );
                assert_eq!(
                    bot_cast.cloned(),
                    local_cast,
                    "{side:?} castability diverged at tick {tick}"
                );
                if let Some(raw) = raw_cast {
                    raw_casts.push(raw.clone());
                }
            }
            for raw in raw_casts {
                match_tape.push(ReplayRecord::Msg(ServerMsg::WorkshopCastability(raw)));
            }
            if let Some(outcome) = machine.outcome() {
                match_tape.push(ReplayRecord::Msg(ServerMsg::MatchOver {
                    winner: outcome.winner.expect("winner"),
                    stats: outcome.stats,
                }));
            }
            let local_tape = local.take_records();
            assert_eq!(
                match_tape, local_tape,
                "replay tape diverged at tick {tick}"
            );
        };

        // Tick 1 (LocalMatch::new_shared advances tick 0 -> 1 during construction).
        let _ = machine.step();
        check_tick(&mut machine, &mut local, &opening, None);

        // Drive past the SoloMid horn with real orders (buy, learn, move, attack-move).
        let target_ticks = machine.horn_tick() + 120;
        let mut seq = [0u32; 2];
        for step_idx in 2..=target_ticks {
            let mut rad_orders = Vec::new();
            let mut dire_orders = Vec::new();
            let seen = machine.tick();
            if step_idx == 2 {
                seq[0] += 1;
                rad_orders.push(OutgoingOrder::unit(
                    seq[0],
                    None,
                    Order::Buy {
                        item: ItemId::IRON_BRANCH,
                    },
                    seen,
                    dotaoss_proto::QueueMode::Now,
                ));
                seq[1] += 1;
                dire_orders.push(OutgoingOrder::unit(
                    seq[1],
                    None,
                    Order::Buy {
                        item: ItemId::FAERIE_FIRE,
                    },
                    seen,
                    dotaoss_proto::QueueMode::Now,
                ));
            } else if step_idx == 5 {
                seq[0] += 1;
                rad_orders.push(OutgoingOrder::unit(
                    seq[0],
                    None,
                    Order::Learn {
                        slot: AbilitySlot::of::<0>(),
                    },
                    seen,
                    dotaoss_proto::QueueMode::Now,
                ));
                seq[1] += 1;
                dire_orders.push(OutgoingOrder::unit(
                    seq[1],
                    None,
                    Order::Learn {
                        slot: AbilitySlot::of::<0>(),
                    },
                    seen,
                    dotaoss_proto::QueueMode::Now,
                ));
            } else if step_idx == 10 || step_idx == machine.horn_tick() + 30 {
                seq[0] += 1;
                rad_orders.push(OutgoingOrder::unit(
                    seq[0],
                    None,
                    Order::Attack {
                        target: dotaoss_proto::AttackTarget::Pos(Vec2::from_ints(-200, -200)),
                    },
                    seen,
                    dotaoss_proto::QueueMode::Now,
                ));
                seq[1] += 1;
                dire_orders.push(OutgoingOrder::unit(
                    seq[1],
                    None,
                    Order::Attack {
                        target: dotaoss_proto::AttackTarget::Pos(Vec2::from_ints(200, 200)),
                    },
                    seen,
                    dotaoss_proto::QueueMode::Now,
                ));
            } else if step_idx == 20 {
                seq[0] += 1;
                rad_orders.push(OutgoingOrder::unit(
                    seq[0],
                    None,
                    Order::Move {
                        target: dotaoss_proto::NavTarget::Pos(Vec2::from_ints(-800, -800)),
                    },
                    seen,
                    dotaoss_proto::QueueMode::Now,
                ));
            }

            for (slot_idx, orders) in [(0u8, &rad_orders), (1u8, &dire_orders)] {
                let slot = SlotId::new(slot_idx).expect("slot fits");
                for o in orders {
                    machine
                        .submit(
                            slot,
                            o.seq,
                            Some(o.seen),
                            MatchCommand::from_recorded(o.order.clone()),
                        )
                        .expect("match submit");
                }
            }
            let _ = machine.step();
            let local_step = local
                .step_shared(&[rad_orders.as_slice(), dire_orders.as_slice()], &[])
                .expect("local step");
            check_tick(
                &mut machine,
                &mut local,
                &local_step.streams,
                Some(&local_step.orders),
            );
            local.recycle_streams(local_step.streams);
        }
    }

    #[test]
    fn match_config_debug_redacts_master_key_and_stream() {
        let cfg = MatchConfig {
            match_id: 42,
            master_key: [0xAB; 32],
            stream: 0x1234_5678_9ABC_DEF0,
            picks: Vec::new(),
            map: DOTA_ID,
            rules: rules_for(DOTA_ID, RulePreset::Default),
            mode: TickMode::Lockstep,
            ack_timeout_ticks: 30,
            cheats: false,
            spawn_modifiers: Vec::new(),
            immortal_structures: false,
            immortal_heroes: false,
            neutral_items: false,
            starting_gold_lost: Vec::new(),
            economy_events: Vec::new(),
            catalogue: Catalogue::FULL,
            death_limit_override: None,
            fixed_respawn_override: None,
            skip_fountain_linger: false,
        };
        let rendered = format!("{cfg:?}");
        assert!(rendered.contains("master_key: \"[redacted]\""));
        assert!(rendered.contains("stream: \"[redacted]\""));
        assert!(
            !rendered.contains("171"),
            "master_key byte leaked: {rendered}"
        );
        assert!(
            !rendered.contains(&0x1234_5678_9ABC_DEF0_u64.to_string()),
            "stream secret leaked: {rendered}"
        );
    }

    fn sight_parity_grid(info: &MatchInfo, focus: &[Vec2]) -> Vec<Vec2> {
        let geom = dotaoss_core::match_info::MatchGeometry::new(info).expect("geometry");
        let mut pts = Vec::with_capacity(16 * 16 + focus.len() + 2);
        pts.push(geom.fountains()[0]);
        pts.push(geom.fountains()[1]);
        pts.extend_from_slice(focus);
        // 16x16 dense grid spanning the playable DOTA_ID terrain (lanes, river, cliffs, trees, pits).
        for gx in 0..16i32 {
            for gy in 0..16i32 {
                let x = 1024 + gx * 1092;
                let y = 1024 + gy * 1092;
                pts.push(Vec2::from_ints(x, y));
            }
        }
        pts
    }

    fn assert_world_sight_matches_core_grid(
        m: &Match,
        rec: &SpectatorRecord,
        sight_map: &dotaoss_core::vision::SightMap,
        cache: &mut dotaoss_core::vision::SightCache,
        core_sight: &mut dotaoss_core::vision::Sight,
        extra: &[dotaoss_core::vision::ExtraSight],
        grid: &[Vec2],
    ) {
        use dotaoss_core::vision::{Sight as CoreSight, VisionFrame};
        let frame = VisionFrame::from_view(&rec.view).with_extra_sights(extra);
        CoreSight::compute_into(sight_map, rec.tick, &frame, cache, core_sight)
            .expect("compute core sight");
        let world_sight = m.sight();
        let bound = Fixed::from_int(24);
        for team in [Team::Radiant, Team::Dire] {
            for &pt in grid {
                assert_eq!(
                    world_sight.lit(team, pt),
                    core_sight.lit(team, pt),
                    "lit mismatch at tick {} for {team:?} at {pt:?}",
                    rec.tick.index()
                );
                assert_eq!(
                    world_sight.true_sight(team, pt, bound),
                    core_sight.true_sight(team, pt, bound),
                    "true_sight mismatch at tick {} for {team:?} at {pt:?}",
                    rec.tick.index()
                );
            }
        }
    }

    #[test]
    fn world_sight_matches_core_vision_sight_compute_into() {
        use dotaoss_core::match_info::MatchGeometry;
        use dotaoss_core::vision::{Sight as CoreSight, SightCache, SightMap};

        let setup = MatchSetup {
            map: DOTA_ID,
            rules: rules_for(DOTA_ID, RulePreset::Default),
            mode: TickMode::Lockstep,
            ack_timeout_ticks: 30,
            draft: DraftSetup::Fixed(five_vs_five_picks()),
            delays: Vec::new(),
            starting_gold_lost: Vec::new(),
            neutral_items: false,
            catalogue: Catalogue::FULL,
            sandbox: None,
            chat: SeatChat::Pings,
            disconnect_grace_ticks: None,
        };
        let mut m =
            Match::new_with(&crate::KITS, &setup, &MatchSecrets::from_seed(31337)).expect("match");
        let geometry = MatchGeometry::new(m.info()).expect("geometry");
        let sight_map = SightMap::from_geometry(&geometry).expect("sight map");
        let mut cache = SightCache::new();
        let mut core_sight = CoreSight::default();
        let grid = sight_parity_grid(
            m.info(),
            &[
                Vec2::from_ints(9216, 9216),
                Vec2::from_ints(7000, 7000),
                Vec2::from_ints(11500, 11500),
            ],
        );

        for step_idx in 0..=60u32 {
            if step_idx == 2 {
                for (slot, dest) in [
                    (SlotId::of::<0>(), Vec2::from_ints(9216, 9216)),
                    (SlotId::of::<5>(), Vec2::from_ints(9216, 9216)),
                ] {
                    m.submit(
                        slot,
                        1,
                        Some(m.tick()),
                        MatchCommand::Unit {
                            unit: None,
                            order: Order::Move {
                                target: dotaoss_proto::NavTarget::Pos(dest),
                            },
                            queue: dotaoss_proto::QueueMode::Now,
                        },
                    )
                    .expect("submit move");
                }
            }
            let rec = m.record().clone();
            let extra = m.extra_ordinary_sights_for_test();
            assert_world_sight_matches_core_grid(
                &m,
                &rec,
                &sight_map,
                &mut cache,
                &mut core_sight,
                &extra,
                &grid,
            );
            let _ = m.step();
        }
    }

    #[test]
    fn live_match_side_matches_side_projector_byte_for_byte() {
        use dotaoss_core::match_info::MatchGeometry;
        use dotaoss_core::projection::SideProjector;
        use dotaoss_core::vision::{Sight as CoreSight, SightCache, SightMap, VisionFrame};
        use dotaoss_proto::{
            AbilityId, AbilitySlot, EffectId, ItemId, ItemSlot, StatusFlags, Target, UnitKind,
        };

        let picks: Vec<Pick> = [
            HeroId::MONKEY_KING,    // Slot 0 (Radiant): Mischief
            HeroId::TERRORBLADE,    // Slot 1 (Radiant): Conjure Image + Manta illusions
            HeroId::LINA,           // Slot 2 (Radiant): Wards + Essence Distiller + Laguna/LSA
            HeroId::BOUNTY_HUNTER,  // Slot 3 (Radiant): Shadow Walk invisibility
            HeroId::AXE,            // Slot 4 (Radiant): frontline combat
            HeroId::PHANTOM_LANCER, // Slot 5 (Dire): Manta illusions
            HeroId::CRYSTAL_MAIDEN, // Slot 6 (Dire): Wards + Shadow Blade invisibility
            HeroId::LION,           // Slot 7 (Dire): Earth Spike + Finger of Death
            HeroId::VIPER,          // Slot 8 (Dire): Nethertoxin ground zone + frontline combat
            HeroId::ZEUS,           // Slot 9 (Dire): early kill target to charge Distiller
        ]
        .into_iter()
        .enumerate()
        .map(|(i, hero)| Pick {
            slot: SlotId::new(i as u8).expect("slot fits"),
            team: if i < 5 { Team::Radiant } else { Team::Dire },
            hero,
        })
        .collect();

        let setup = MatchSetup {
            map: DOTA_ID,
            rules: rules_for(DOTA_ID, RulePreset::Default),
            mode: TickMode::Lockstep,
            ack_timeout_ticks: 30,
            draft: DraftSetup::Fixed(picks),
            delays: Vec::new(),
            starting_gold_lost: Vec::new(),
            neutral_items: false,
            catalogue: Catalogue::FULL,
            sandbox: Some(Sandbox {
                cheats: true,
                ..Sandbox::default()
            }),
            chat: SeatChat::Pings,
            disconnect_grace_ticks: None,
        };
        let mut m =
            Match::new_with(&crate::KITS, &setup, &MatchSecrets::from_seed(9001)).expect("match");
        let info = m.info().clone();
        let key = m.projection_key();
        let geometry = MatchGeometry::new(&info).expect("geometry");
        let sight_map = SightMap::from_geometry(&geometry).expect("sight map");
        let mut cache_plain = SightCache::new();
        let mut core_sight_plain = CoreSight::default();
        let mut cache_grid = SightCache::new();
        let mut core_sight_grid = CoreSight::default();

        let mut proj_none = [
            SideProjector::new(Side::Radiant, &info, key).expect("rad proj"),
            SideProjector::new(Side::Dire, &info, key).expect("dire proj"),
        ];
        let mut proj_some = [
            SideProjector::new(Side::Radiant, &info, key).expect("rad proj some"),
            SideProjector::new(Side::Dire, &info, key).expect("dire proj some"),
        ];
        let mut out_none = [
            SideRecord::empty(Team::Radiant),
            SideRecord::empty(Team::Dire),
        ];
        let mut out_some = [
            SideRecord::empty(Team::Radiant),
            SideRecord::empty(Team::Dire),
        ];

        let mid = Vec2::from_ints(9216, 9216);
        let rad_obs_spot = Vec2::from_ints(9000, 9100);
        let rad_sen_spot = Vec2::from_ints(9080, 9140);
        let dire_obs_spot = Vec2::from_ints(9320, 9240);
        let dire_sen_spot = Vec2::from_ints(9260, 9190);
        let bottle_spot = Vec2::from_ints(9220, 9210);
        let grid = sight_parity_grid(
            &info,
            &[
                mid,
                rad_obs_spot,
                rad_sen_spot,
                dire_obs_spot,
                dire_sen_spot,
                bottle_spot,
                Vec2::from_ints(8750, 8800),
                Vec2::from_ints(9650, 9600),
            ],
        );

        let mut seqs = [0u32; 10];
        let mut submit = |m: &mut Match, slot: SlotId, cmd: MatchCommand| {
            let idx = slot.index() as usize;
            seqs[idx] += 1;
            m.submit(slot, seqs[idx], Some(m.tick()), cmd)
                .expect("submit combat command");
        };
        let find_ability = |view: &WorldView, slot: SlotId, id: AbilityId| -> AbilitySlot {
            let hero = view
                .units
                .iter()
                .find(|u| u.owner == Some(slot) && u.kind == UnitKind::Hero && !u.is_illusion)
                .expect("hero in view");
            let idx = hero
                .abilities
                .iter()
                .position(|a| a.id == id)
                .unwrap_or_else(|| panic!("ability {id:?} on {slot:?}"));
            AbilitySlot::new(idx as u8).expect("ability slot fits")
        };
        let find_item = |view: &WorldView, slot: SlotId, id: ItemId| -> ItemSlot {
            let hero = view
                .units
                .iter()
                .find(|u| u.owner == Some(slot) && u.kind == UnitKind::Hero && !u.is_illusion)
                .expect("hero in view");
            let idx = hero
                .items
                .iter()
                .position(|it| it.as_ref().is_some_and(|i| i.id == id))
                .unwrap_or_else(|| panic!("item {id:?} on {slot:?}"));
            ItemSlot::new(idx as u8).expect("item slot fits")
        };
        let hero_side_id = |view: &WorldView, slot: SlotId| -> Option<EntityId> {
            view.units
                .iter()
                .find(|u| u.owner == Some(slot) && u.kind == UnitKind::Hero && !u.is_illusion)
                .map(|u| u.id)
        };

        let mut saw_radiant_illusion = false;
        let mut saw_dire_illusion = false;
        let mut saw_mischief = false;
        let mut saw_observer_ward = false;
        let mut saw_sentry_ward = false;
        let mut saw_invisible_hero = false;
        let mut saw_distiller_ground_use = false;
        let mut saw_distiller_debuff = false;
        let mut saw_ground_zone = false;
        let mut saw_hero_damage = false;
        let mut saw_hero_death = false;

        for step_idx in 0..=150u32 {
            // Script a full 5v5 combat sequence exercising illusions, Mischief, Observer+Sentry
            // wards, invisibility, ground zones, hero death, and Essence Distiller ground vision.
            match step_idx {
                1 => {
                    submit(
                        &mut m,
                        SlotId::of::<0>(),
                        MatchCommand::Cheat {
                            unit: None,
                            cheat: Cheat::StartGame,
                        },
                    );
                    // Grant levels and items while heroes are still in their fountains so mid-tick
                    // `LevelUp` visibility matches end-of-tick visibility before teleporting.
                    for slot_idx in [0u8, 1, 2, 3, 4, 5, 6, 7, 8] {
                        submit(
                            &mut m,
                            SlotId::new(slot_idx).expect("slot fits"),
                            MatchCommand::Cheat {
                                unit: None,
                                cheat: Cheat::Levels { count: 12 },
                            },
                        );
                    }
                    for (slot, item) in [
                        (SlotId::of::<1>(), ItemId::MANTA),
                        (SlotId::of::<2>(), ItemId::ESSENCE_DISTILLER),
                        (SlotId::of::<2>(), ItemId::OBSERVER_WARD),
                        (SlotId::of::<2>(), ItemId::DAGON),
                        (SlotId::of::<4>(), ItemId::SENTRY_WARD),
                        (SlotId::of::<5>(), ItemId::MANTA),
                        (SlotId::of::<6>(), ItemId::OBSERVER_WARD),
                        (SlotId::of::<6>(), ItemId::SHADOW_BLADE),
                        (SlotId::of::<8>(), ItemId::SENTRY_WARD),
                    ] {
                        submit(
                            &mut m,
                            slot,
                            MatchCommand::Cheat {
                                unit: None,
                                cheat: Cheat::Item { item },
                            },
                        );
                    }
                }
                2 => {
                    let spots = [
                        (SlotId::of::<0>(), Vec2::from_ints(8800, 8950)), // Monkey King
                        (SlotId::of::<1>(), Vec2::from_ints(8850, 9100)), // Terrorblade
                        (SlotId::of::<2>(), Vec2::from_ints(8950, 9000)), // Lina
                        (SlotId::of::<3>(), Vec2::from_ints(8900, 9200)), // Bounty Hunter
                        (SlotId::of::<4>(), Vec2::from_ints(9050, 9050)), // Axe
                        (SlotId::of::<5>(), Vec2::from_ints(9500, 9350)), // Phantom Lancer
                        (SlotId::of::<6>(), Vec2::from_ints(9450, 9200)), // Crystal Maiden
                        (SlotId::of::<7>(), Vec2::from_ints(9550, 9250)), // Lion
                        (SlotId::of::<8>(), Vec2::from_ints(9400, 9150)), // Sven
                        (SlotId::of::<9>(), Vec2::from_ints(9150, 9050)), // Zeus (level 1 burst target)
                    ];
                    for (slot, at) in spots {
                        submit(
                            &mut m,
                            slot,
                            MatchCommand::Cheat {
                                unit: None,
                                cheat: Cheat::Teleport { at },
                            },
                        );
                    }
                }
                3 => {
                    let rec = m.record().clone();
                    let tb_conjure =
                        find_ability(&rec.view, SlotId::of::<1>(), AbilityId::CONJURE_IMAGE);
                    let lina_lsa =
                        find_ability(&rec.view, SlotId::of::<2>(), AbilityId::LIGHT_STRIKE_ARRAY);
                    let lina_laguna =
                        find_ability(&rec.view, SlotId::of::<2>(), AbilityId::LAGUNA_BLADE);
                    let bh_invis =
                        find_ability(&rec.view, SlotId::of::<3>(), AbilityId::SHADOW_WALK);
                    let lion_spike =
                        find_ability(&rec.view, SlotId::of::<7>(), AbilityId::EARTH_SPIKE);
                    let viper_toxin =
                        find_ability(&rec.view, SlotId::of::<8>(), AbilityId::NETHERTOXIN);
                    for (slot, ab) in [
                        (SlotId::of::<1>(), tb_conjure),
                        (SlotId::of::<2>(), lina_lsa),
                        (SlotId::of::<2>(), lina_laguna),
                        (SlotId::of::<3>(), bh_invis),
                        (SlotId::of::<7>(), lion_spike),
                        (SlotId::of::<8>(), viper_toxin),
                    ] {
                        submit(
                            &mut m,
                            slot,
                            MatchCommand::Unit {
                                unit: None,
                                order: Order::Learn { slot: ab },
                                queue: dotaoss_proto::QueueMode::Now,
                            },
                        );
                    }
                }
                5 => {
                    // Lina casts Laguna Blade + Dagon on level-1 Zeus -> kills Zeus and grants
                    // Essence Distiller charges to Lina.
                    let rad_view = m.side(Side::Radiant).view.clone();
                    let lina_laguna =
                        find_ability(&rad_view, SlotId::of::<2>(), AbilityId::LAGUNA_BLADE);
                    let lina_dagon = find_item(&rad_view, SlotId::of::<2>(), ItemId::DAGON);
                    let zeus_id = hero_side_id(&rad_view, SlotId::of::<9>()).expect("visible Zeus");
                    submit(
                        &mut m,
                        SlotId::of::<2>(),
                        MatchCommand::Unit {
                            unit: None,
                            order: Order::Cast {
                                slot: lina_laguna,
                                target: Target::Unit(zeus_id),
                            },
                            queue: dotaoss_proto::QueueMode::Now,
                        },
                    );
                    submit(
                        &mut m,
                        SlotId::of::<2>(),
                        MatchCommand::Unit {
                            unit: None,
                            order: Order::Use {
                                slot: lina_dagon,
                                target: Target::Unit(zeus_id),
                            },
                            queue: dotaoss_proto::QueueMode::Append,
                        },
                    );
                }
                25 => {
                    // After Zeus dies (charging Essence Distiller): cast Mischief, Conjure Image,
                    // Manta on both sides, Shadow Walk, Shadow Blade, and plant Observer+Sentry wards.
                    let rad_view = m.side(Side::Radiant).view.clone();
                    let dire_view = m.side(Side::Dire).view.clone();
                    let mk_mischief =
                        find_ability(&rad_view, SlotId::of::<0>(), AbilityId::MISCHIEF);
                    let tb_conjure =
                        find_ability(&rad_view, SlotId::of::<1>(), AbilityId::CONJURE_IMAGE);
                    let tb_manta = find_item(&rad_view, SlotId::of::<1>(), ItemId::MANTA);
                    let lina_obs = find_item(&rad_view, SlotId::of::<2>(), ItemId::OBSERVER_WARD);
                    let bh_invis =
                        find_ability(&rad_view, SlotId::of::<3>(), AbilityId::SHADOW_WALK);
                    let pl_manta = find_item(&dire_view, SlotId::of::<5>(), ItemId::MANTA);
                    let cm_obs = find_item(&dire_view, SlotId::of::<6>(), ItemId::OBSERVER_WARD);
                    submit(
                        &mut m,
                        SlotId::of::<0>(),
                        MatchCommand::Unit {
                            unit: None,
                            order: Order::Cast {
                                slot: mk_mischief,
                                target: Target::None,
                            },
                            queue: dotaoss_proto::QueueMode::Now,
                        },
                    );
                    submit(
                        &mut m,
                        SlotId::of::<1>(),
                        MatchCommand::Unit {
                            unit: None,
                            order: Order::Cast {
                                slot: tb_conjure,
                                target: Target::None,
                            },
                            queue: dotaoss_proto::QueueMode::Now,
                        },
                    );
                    submit(
                        &mut m,
                        SlotId::of::<1>(),
                        MatchCommand::Unit {
                            unit: None,
                            order: Order::Use {
                                slot: tb_manta,
                                target: Target::None,
                            },
                            queue: dotaoss_proto::QueueMode::Append,
                        },
                    );
                    submit(
                        &mut m,
                        SlotId::of::<2>(),
                        MatchCommand::Unit {
                            unit: None,
                            order: Order::Use {
                                slot: lina_obs,
                                target: Target::Pos(rad_obs_spot),
                            },
                            queue: dotaoss_proto::QueueMode::Now,
                        },
                    );
                    submit(
                        &mut m,
                        SlotId::of::<3>(),
                        MatchCommand::Unit {
                            unit: None,
                            order: Order::Cast {
                                slot: bh_invis,
                                target: Target::None,
                            },
                            queue: dotaoss_proto::QueueMode::Now,
                        },
                    );
                    submit(
                        &mut m,
                        SlotId::of::<5>(),
                        MatchCommand::Unit {
                            unit: None,
                            order: Order::Use {
                                slot: pl_manta,
                                target: Target::None,
                            },
                            queue: dotaoss_proto::QueueMode::Now,
                        },
                    );
                    submit(
                        &mut m,
                        SlotId::of::<6>(),
                        MatchCommand::Unit {
                            unit: None,
                            order: Order::Use {
                                slot: cm_obs,
                                target: Target::Pos(dire_obs_spot),
                            },
                            queue: dotaoss_proto::QueueMode::Now,
                        },
                    );
                }
                35 => {
                    // Plant Sentry Wards on both sides and activate Crystal Maiden's Shadow Blade.
                    let rad_view = m.side(Side::Radiant).view.clone();
                    let dire_view = m.side(Side::Dire).view.clone();
                    let axe_sen = find_item(&rad_view, SlotId::of::<4>(), ItemId::SENTRY_WARD);
                    let sven_sen = find_item(&dire_view, SlotId::of::<8>(), ItemId::SENTRY_WARD);
                    let cm_sb = find_item(&dire_view, SlotId::of::<6>(), ItemId::SHADOW_BLADE);
                    submit(
                        &mut m,
                        SlotId::of::<4>(),
                        MatchCommand::Unit {
                            unit: None,
                            order: Order::Use {
                                slot: axe_sen,
                                target: Target::Pos(rad_sen_spot),
                            },
                            queue: dotaoss_proto::QueueMode::Now,
                        },
                    );
                    submit(
                        &mut m,
                        SlotId::of::<8>(),
                        MatchCommand::Unit {
                            unit: None,
                            order: Order::Use {
                                slot: sven_sen,
                                target: Target::Pos(dire_sen_spot),
                            },
                            queue: dotaoss_proto::QueueMode::Now,
                        },
                    );
                    submit(
                        &mut m,
                        SlotId::of::<6>(),
                        MatchCommand::Unit {
                            unit: None,
                            order: Order::Use {
                                slot: cm_sb,
                                target: Target::None,
                            },
                            queue: dotaoss_proto::QueueMode::Now,
                        },
                    );
                }
                45 => {
                    // Drop Essence Distiller bottle at `bottle_spot` (within Lina's cast range)
                    // and start mid-river combat engagement (LSA ground zone + Earth Spike + attacks).
                    let rad_view = m.side(Side::Radiant).view.clone();
                    let dire_view = m.side(Side::Dire).view.clone();
                    let lina_distiller =
                        find_item(&rad_view, SlotId::of::<2>(), ItemId::ESSENCE_DISTILLER);
                    let lina_lsa =
                        find_ability(&rad_view, SlotId::of::<2>(), AbilityId::LIGHT_STRIKE_ARRAY);
                    let lion_spike =
                        find_ability(&dire_view, SlotId::of::<7>(), AbilityId::EARTH_SPIKE);
                    let viper_toxin =
                        find_ability(&dire_view, SlotId::of::<8>(), AbilityId::NETHERTOXIN);
                    submit(
                        &mut m,
                        SlotId::of::<2>(),
                        MatchCommand::Unit {
                            unit: None,
                            order: Order::Use {
                                slot: lina_distiller,
                                target: Target::Pos(bottle_spot),
                            },
                            queue: dotaoss_proto::QueueMode::Now,
                        },
                    );
                    submit(
                        &mut m,
                        SlotId::of::<2>(),
                        MatchCommand::Unit {
                            unit: None,
                            order: Order::Cast {
                                slot: lina_lsa,
                                target: Target::Pos(Vec2::from_ints(9400, 9150)),
                            },
                            queue: dotaoss_proto::QueueMode::Append,
                        },
                    );
                    submit(
                        &mut m,
                        SlotId::of::<7>(),
                        MatchCommand::Unit {
                            unit: None,
                            order: Order::Cast {
                                slot: lion_spike,
                                target: Target::Pos(Vec2::from_ints(9050, 9050)),
                            },
                            queue: dotaoss_proto::QueueMode::Now,
                        },
                    );
                    submit(
                        &mut m,
                        SlotId::of::<8>(),
                        MatchCommand::Unit {
                            unit: None,
                            order: Order::Cast {
                                slot: viper_toxin,
                                target: Target::Pos(bottle_spot),
                            },
                            queue: dotaoss_proto::QueueMode::Now,
                        },
                    );
                    // Send frontliners and heroes into active combat across the ward/bottle area.
                    submit(
                        &mut m,
                        SlotId::of::<8>(),
                        MatchCommand::Unit {
                            unit: None,
                            order: Order::Attack {
                                target: dotaoss_proto::AttackTarget::Pos(bottle_spot),
                            },
                            queue: dotaoss_proto::QueueMode::Append,
                        },
                    );
                    for (slot, dest) in [
                        (SlotId::of::<4>(), Vec2::from_ints(9400, 9150)),
                        (SlotId::of::<3>(), dire_sen_spot),
                    ] {
                        submit(
                            &mut m,
                            slot,
                            MatchCommand::Unit {
                                unit: None,
                                order: Order::Attack {
                                    target: dotaoss_proto::AttackTarget::Pos(dest),
                                },
                                queue: dotaoss_proto::QueueMode::Now,
                            },
                        );
                    }
                }
                _ => {}
            }

            let rec = m.record().clone();
            // Record non-vacuous witnesses of all tested 5v5 combat mechanics.
            for u in &rec.view.units {
                if u.is_illusion {
                    if u.team == Team::Radiant {
                        saw_radiant_illusion = true;
                    } else if u.team == Team::Dire {
                        saw_dire_illusion = true;
                    }
                }
                if u.kind == UnitKind::Hero
                    && u.effects
                        .iter()
                        .any(|e| e.id == EffectId::MISCHIEF_TRANSFORM)
                {
                    saw_mischief = true;
                }
                if u.kind == UnitKind::Hero && (u.statuses.bits & StatusFlags::INVISIBLE) != 0 {
                    saw_invisible_hero = true;
                }
                if u.kind == UnitKind::Ward && u.vision_radius().is_some_and(|r| r.raw > 0) {
                    saw_observer_ward = true;
                }
                if u.kind == UnitKind::WardSentry
                    && u.true_sight_radius().is_some_and(|r| r.raw > 0)
                {
                    saw_sentry_ward = true;
                }
                if u.effects
                    .iter()
                    .any(|e| e.id == EffectId::ESSENCE_DISTILLER_DAMAGE)
                {
                    saw_distiller_debuff = true;
                }
            }
            if !rec.view.ground_zones.is_empty() {
                saw_ground_zone = true;
            }
            for ev in &rec.events {
                match ev {
                    EventKind::ItemUsed {
                        item: ItemId::ESSENCE_DISTILLER,
                        at: Some(_),
                        target: None,
                        ..
                    } => saw_distiller_ground_use = true,
                    EventKind::Damaged { .. } => saw_hero_damage = true,
                    EventKind::Died { .. } => saw_hero_death = true,
                    _ => {}
                }
            }

            // Per-tick dense-grid Sight parity check: World::sight() vs CoreSight::compute_into.
            let world_extra = m.extra_ordinary_sights_for_test();
            assert_world_sight_matches_core_grid(
                &m,
                &rec,
                &sight_map,
                &mut cache_grid,
                &mut core_sight_grid,
                &world_extra,
                &grid,
            );

            // Plain precomputed sight intentionally omits `extra_sights` to prove
            // `SideProjector::project_into(.., Some(sight), ..)` still honors Essence Distiller.
            CoreSight::compute_into(
                &sight_map,
                rec.tick,
                &VisionFrame::from_view(&rec.view),
                &mut cache_plain,
                &mut core_sight_plain,
            )
            .expect("core sight");

            for side in Side::ALL {
                let idx = side.index();
                let live = Arc::clone(m.side(side));
                proj_none[idx]
                    .project_into(&rec, None, &mut out_none[idx])
                    .expect("project none");
                proj_some[idx]
                    .project_into(&rec, Some(&core_sight_plain), &mut out_some[idx])
                    .expect("project some");
                assert_eq!(
                    out_none[idx], out_some[idx],
                    "sight:None vs sight:Some mismatch at tick {step_idx} for {side:?}"
                );
                assert_eq!(
                    dotaoss_proto::encode_frame_to_vec(&live.view).expect("encode live"),
                    dotaoss_proto::encode_frame_to_vec(&out_none[idx].view).expect("encode proj"),
                    "live Match::side vs SideProjector view mismatch at tick {step_idx} for {side:?}"
                );
                assert_eq!(
                    live.events, out_none[idx].events,
                    "live vs SideProjector events mismatch at tick {step_idx} for {side:?}"
                );
                assert_eq!(
                    live.orders, out_none[idx].orders,
                    "live vs SideProjector orders mismatch at tick {step_idx} for {side:?}"
                );
                m.recycle_side(live);
            }
            let _ = m.step();
        }

        assert!(
            saw_radiant_illusion,
            "expected Radiant illusions in 5v5 window"
        );
        assert!(saw_dire_illusion, "expected Dire illusions in 5v5 window");
        assert!(
            saw_mischief,
            "expected Monkey King Mischief disguise in 5v5 window"
        );
        assert!(saw_observer_ward, "expected Observer Ward in 5v5 window");
        assert!(saw_sentry_ward, "expected Sentry Ward in 5v5 window");
        assert!(saw_invisible_hero, "expected invisible hero in 5v5 window");
        assert!(
            saw_distiller_ground_use,
            "expected Essence Distiller ground bottle drop in 5v5 window"
        );
        assert!(
            saw_distiller_debuff,
            "expected Essence Distiller ground bottle latch debuff in 5v5 window"
        );
        assert!(saw_ground_zone, "expected ground zone in 5v5 window");
        assert!(saw_hero_damage, "expected hero combat damage in 5v5 window");
        assert!(saw_hero_death, "expected hero death in 5v5 window");
    }
}
