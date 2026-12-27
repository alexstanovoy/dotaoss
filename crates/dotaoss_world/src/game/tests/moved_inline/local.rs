mod tests {
    use crate::game::{MatchConfig, OrderDelay};
    use crate::local::*;
    use dotaoss_proto::{ItemId, Order};
    use dotaoss_proto::{
        OutgoingOrder, ReplayRecord, ServerMsg, SideRecord, SlotId, Team, Tick, WorldView,
    };
    use std::sync::Arc;

    fn first_snapshot(streams: &[Vec<LocalMessage>]) -> &Arc<SideRecord> {
        seat_record(&streams[0])
    }

    fn seat_record(stream: &[LocalMessage]) -> &Arc<SideRecord> {
        stream
            .iter()
            .find_map(|message| match message {
                LocalMessage::Tick(record) => Some(record),
                _ => None,
            })
            .expect("seat has a tick record")
    }

    fn seat_snapshot(stream: &[LocalMessage]) -> &WorldView {
        &seat_record(stream).view
    }

    fn recycle_view(game: &mut LocalMatch, view: WorldView) {
        let team = view.viewer.unwrap_or(Team::Radiant);
        game.recycle_snapshots(vec![vec![LocalMessage::Tick(Arc::new(SideRecord::new(
            view.tick,
            team,
            view,
            Vec::new(),
            Vec::new(),
        )))]]);
    }

    #[test]
    fn repeated_oversized_and_full_recycles_leave_the_projection_pool_bounded() {
        use dotaoss_proto::limits::MAX_VIEW_UNITS;

        let cfg = crate::game::tests::support::config();
        let (mut game, _) = LocalMatch::new_shared_with(&crate::KITS, &cfg, &[], false).unwrap();
        let mut unit = game.world().view_full().units.remove(0);
        unit.open_queue_mut().push(Order::Move {
            target: dotaoss_proto::NavTarget::None,
        });

        for (size, admitted) in [(20_000, 0), (MAX_VIEW_UNITS, MAX_VIEW_UNITS)] {
            let mut counts = [0; 4];
            for count in &mut counts {
                let view = WorldView {
                    viewer: Some(Team::Radiant),
                    units: vec![unit.clone(); size],
                    ..WorldView::default()
                };
                recycle_view(&mut game, view);
                assert_eq!(game.test_snapshots()[0].units.len(), admitted);
                drop(game.step_shared(&[&[]], &[]).unwrap());
                *count = game.test_machine().pooled_units();
            }

            assert!(
                counts.iter().all(|&count| count <= MAX_VIEW_UNITS),
                "projection scratch grew across recycles of size {size}: {counts:?}",
            );
        }
    }

    /// A view is told a hero of six abilities where it told one of five before: the list doubles.
    #[test]
    fn recycling_keeps_a_list_that_grew_within_its_limit_from_any_capacity() {
        for limit in [2, dotaoss_proto::limits::MAX_ABILITY_SLOTS, 100] {
            for start in 0..limit {
                let mut list: Vec<u32> = Vec::with_capacity(start);
                for grown in 1..=limit {
                    list.push(0);
                    assert!(
                        crate::game::recyclable_buffer(&list, limit),
                        "{grown} of {limit} from {start}: {}",
                        list.capacity()
                    );
                }
            }
        }
    }

    #[test]
    fn recycling_rejects_excess_capacity_and_neutral_views() {
        use dotaoss_proto::limits::{MAX_HIDDEN_ABILITIES, MAX_QUEUED_ORDERS, MAX_VIEW_UNITS};

        let cfg = crate::game::tests::support::config();
        let (mut game, _) = LocalMatch::new_shared_with(&crate::KITS, &cfg, &[], false).unwrap();
        let full = game.world().view_full();
        let sample_ability = full
            .units
            .iter()
            .find_map(|u| u.abilities.first().copied())
            .expect("hero ability");
        let base_unit = full.units[0].clone();
        let mut queue_unit = base_unit.clone();
        queue_unit.set_queue(Vec::with_capacity(2 * MAX_QUEUED_ORDERS + 1));
        let mut hidden_cap_unit = base_unit.clone();
        hidden_cap_unit.set_hidden_abilities(Vec::with_capacity(2 * MAX_HIDDEN_ABILITIES + 1));
        let mut hidden_len_unit = base_unit;
        hidden_len_unit.set_hidden_abilities(vec![sample_ability; MAX_HIDDEN_ABILITIES + 8]);
        for (viewer, units) in [
            (Team::Radiant, Vec::with_capacity(2 * MAX_VIEW_UNITS + 1)),
            (Team::Radiant, vec![queue_unit]),
            (Team::Radiant, vec![hidden_cap_unit]),
            (Team::Radiant, vec![hidden_len_unit]),
            (Team::Neutral, Vec::new()),
        ] {
            recycle_view(
                &mut game,
                WorldView {
                    viewer: Some(viewer),
                    units,
                    ..WorldView::default()
                },
            );
            assert!(
                game.test_snapshots()
                    .iter()
                    .all(|view| view.viewer.is_none())
            );
        }
    }

    fn poisoned_snapshot(game: &LocalMatch, viewer: Team) -> WorldView {
        use dotaoss_proto::{
            CheatSwitches, CooldownView, EffectId, EffectView, MatchClock, OrderDelayView,
            PauseView, SkippedTick, Vec2,
        };

        let mut view = game.world().view_full();
        let hidden = view
            .units
            .iter()
            .find_map(|u| u.abilities.first().copied())
            .expect("hero ability");
        let item = crate::game::ItemStack::bought(ItemId::CIRCLET, SlotId::of::<0>(), 0).unwrap();
        let item = crate::game::item_view(&item, dotaoss_core::rules::NOMINAL_BP, &[], 0);
        view.tick = Tick::new(u32::MAX);
        view.viewer = Some(viewer);
        view.units.extend_from_within(..);
        for unit in &mut view.units {
            unit.set_hidden_abilities(vec![hidden]);
            unit.set_queue(vec![Order::Move {
                target: dotaoss_proto::NavTarget::Unit(unit.id),
            }]);
            unit.effects = vec![EffectView {
                effective_controls: 0,
                id: EffectId::DARK_ASCENSION,
                key: 0,
                time: Some(CooldownView {
                    left: dotaoss_proto::Ticks::new(7),
                    total: dotaoss_proto::Ticks::new(7),
                }),
                stacks: Some(9),
                caster: Some(unit.id),
                inflictor: None,
            }];
            unit.items = vec![Some(item)];
        }
        for player in &mut view.players {
            player.set_stash(Some(vec![Some(item)]));
        }
        view.players.extend_from_within(..);
        view.clock = MatchClock {
            game: 7,
            paused: false,
            day: dotaoss_proto::Ticks::new(19),
            light: None,
        };
        view.cheats = Some(CheatSwitches {
            all_vision: true,
            creeps: true,
            free_spells: true,
            towers: true,
            regen: true,
            xp: true,
        });
        view.pause = Some(PauseView {
            paused_by: Some(SlotId::of::<0>()),
            resume_countdown: dotaoss_proto::Ticks::new(3),
            unpause_lock: dotaoss_proto::Ticks::new(5),
        });
        view.predicted_power_rune = Some(Vec2::from_ints(17, 31));
        view.skipped_ticks = vec![SkippedTick {
            tick: Tick::new(7),
            events: Vec::new(),
        }];
        view.order_delays = vec![OrderDelayView {
            slot: SlotId::of::<0>(),
            ticks: dotaoss_proto::Ticks::new(9),
            settled: None,
        }];
        view
    }

    #[test]
    fn poisoned_cross_team_recycling_matches_unrecycled_publication() {
        use crate::game::tests::support::{config, fiend_against_fiend};

        let cfg = MatchConfig {
            picks: fiend_against_fiend(),
            ..config()
        };
        let (mut recycled, opening) =
            LocalMatch::new_shared_with(&crate::KITS, &cfg, &[], false).unwrap();
        let mut fresh = recycled.clone();
        let orders: [&[OutgoingOrder]; 2] = [&[]; 2];
        let full = fresh.world().view_full();
        for stream in &opening {
            assert!(seat_snapshot(stream).units.len() < full.units.len());
        }

        for tick in 0..2400 {
            let side = tick % 2;
            let viewer = [Team::Radiant, Team::Dire][side];
            let poison = poisoned_snapshot(&recycled, viewer);
            recycle_view(&mut recycled, poison);
            assert_eq!(
                recycled.test_snapshots()[side].tick,
                Tick::new(u32::MAX),
                "poison was rejected"
            );

            let a = recycled.step_shared(&orders, &[]).unwrap();
            let b = fresh.step_shared(&orders, &[]).unwrap();
            for (seat, (actual, expected)) in a.streams.iter().zip(&b.streams).enumerate() {
                let actual = dotaoss_proto::encode_frame_to_vec(seat_snapshot(actual)).unwrap();
                let expected = dotaoss_proto::encode_frame_to_vec(seat_snapshot(expected)).unwrap();
                assert_eq!(actual, expected, "tick {tick}, seat {seat}");
            }
            recycled.recycle_snapshots(a.streams);
        }
    }

    #[test]
    fn recycling_reuses_returned_storage_and_preserves_held_snapshots() {
        let cfg = crate::game::tests::support::config();
        let (mut game, _) =
            LocalMatch::new_shared_with(&crate::KITS, &cfg, &[], false).expect("shared match");
        let orders = vec![&[][..]; cfg.picks.len()];

        let step = game.step_shared(&orders, &[]).unwrap();
        let held = Arc::clone(first_snapshot(&step.streams));
        let original = held.as_ref().clone();
        game.recycle_snapshots(step.streams);
        assert_eq!(Arc::strong_count(&held), 1);
        assert_eq!(*held, original);

        let step = game.step_shared(&orders, &[]).unwrap();
        let published = first_snapshot(&step.streams);
        let units = published.view.units.as_ptr();
        assert!(!published.view.units.is_empty());
        let released = Arc::downgrade(published);
        game.recycle_snapshots(step.streams);
        assert!(released.upgrade().is_none());

        let step = game.step_shared(&orders, &[]).unwrap();
        assert_eq!(first_snapshot(&step.streams).view.units.as_ptr(), units);
        assert_eq!(*held, original);
    }

    #[test]
    fn recycling_streams_reuses_empty_seat_buffers_and_discards_oversized_ones() {
        let cfg = crate::game::tests::support::config();
        let (mut game, _) =
            LocalMatch::new_shared_with(&crate::KITS, &cfg, &[], false).expect("shared match");
        let orders = vec![&[][..]; cfg.picks.len()];
        let step = game.step_shared(&orders, &[]).unwrap();
        let seats = step.streams.as_ptr();
        let messages = step.streams[0].as_ptr();
        game.recycle_streams(step.streams);
        assert!(game.test_streams().iter().all(Vec::is_empty));

        let mut step = game.step_shared(&orders, &[]).unwrap();
        assert_eq!(step.streams.as_ptr(), seats);
        assert_eq!(step.streams[0].as_ptr(), messages);
        step.streams[0].reserve_exact(test_recycled_messages_per_seat() + 1);
        game.recycle_streams(step.streams);
        assert!(game.test_streams().is_empty());
    }

    #[test]
    fn an_applied_batch_is_recorded_even_without_another_tick_after_match_over() {
        let cfg = MatchConfig {
            map: dotaoss_core::DOTA_ID,
            rules: dotaoss_core::solo_mid_rules(dotaoss_core::map_of(dotaoss_core::DOTA_ID)),
            ..crate::game::tests::support::config()
        };
        let (mut game, _) =
            LocalMatch::new_recorded_with(&crate::KITS, &cfg, &[]).expect("recorded match");
        game.take_records();
        let purchase = crate::game::Command::unit(
            SlotId::of::<0>(),
            None,
            Order::Buy {
                item: ItemId::CIRCLET,
            },
            dotaoss_proto::QueueMode::Now,
            42,
        );
        let gold = game.world().seats[0].gold;
        let seen = game.tick();
        game.test_machine_mut()
            .give_and_advance_for_test(purchase.clone(), seen);
        assert!(game.test_machine().last_refused().is_empty());
        assert!(
            game.world().seats[0].gold < gold,
            "the purchase was applied"
        );
        assert_eq!(game.test_machine().last_taken_orders().len(), 1);
        // An applied batch remains on tape if recording finds the world already complete.
        let tick = game.tick();
        game.world_mut().winner = Some(Team::Neutral);
        assert!(game.world_mut().step().is_empty());
        assert_eq!(game.tick(), tick);
        game.test_record_tick(tick, Vec::new());
        let records = game.take_records();
        assert!(
            matches!(
                records.as_slice(),
                [ReplayRecord::Orders { tick: at, orders }, ReplayRecord::Msg(ServerMsg::MatchOver { .. })]
                    if *at == Tick::new(tick)
                        && orders == &vec![purchase.try_told().expect("HUD slot fits")]
            ),
            "an applied batch keeps its authoritative tick, without repeating a snapshot: {records:?}"
        );
    }

    #[test]
    fn a_tick_with_an_illusion_tapes_its_side_facts_just_before_its_snapshot_and_other_ticks_tape_none()
     {
        use crate::game::{IllusionLifetime, IllusionSpec, wire_id};
        use dotaoss_proto::{Angle, SideFacts};

        let cfg = crate::game::MatchConfig {
            picks: crate::game::tests::support::fiend_against_fiend(),
            ..crate::game::tests::support::config()
        };
        let (mut game, _) =
            LocalMatch::new_recorded_with(&crate::KITS, &cfg, &[]).expect("recorded match");
        game.step(&[&[], &[]]).expect("a tick");
        assert!(
            !game
                .take_records()
                .iter()
                .any(|record| matches!(record, ReplayRecord::SideFacts(_))),
            "a tick with no illusion has nothing to add to its snapshot"
        );

        let template = game.hero_of(0).expect("Radiant hero");
        let controller = game.hero_of(1).expect("Dire hero");
        let pos = game.world().pos(template).expect("hero position");
        let image = game
            .world_mut()
            .spawn_illusion(IllusionSpec {
                owner: controller,
                template_unit: template,
                pos,
                facing: Angle::default(),
                dealt_bp: 10_000,
                taken_bp: 10_000,
                item_potency: dotaoss_core::ItemPotency::ILLUSION,
                inflictor: None,
                lifetime: IllusionLifetime::OnIllusion(300),
                bounty_override: None,
                copy_hp_mana: true,
            })
            .expect("an image of the hero");
        game.step(&[&[], &[]]).expect("a tick");
        let records = game.take_records();
        let facts = records
            .iter()
            .position(|record| matches!(record, ReplayRecord::SideFacts(_)))
            .expect("the image is told to the tape");
        assert_eq!(
            records[facts],
            ReplayRecord::SideFacts(SideFacts {
                tick: Tick::new(game.tick()),
                images: vec![(wire_id(image), wire_id(template))],
                enemy_bars: Vec::new(),
            }),
            "the image names the hero it is of, not the hero that controls it"
        );
        assert!(
            matches!(
                &records[facts + 1],
                ReplayRecord::Msg(ServerMsg::Spectate(rec)) if rec.tick == Tick::new(game.tick())
            ),
            "the facts of a tick come right before its snapshot"
        );
    }

    #[test]
    fn seat_no_auto_attack_suppresses_idle_and_hold_without_disarm_and_allows_explicit_attack() {
        use dotaoss_proto::{Cheat, HeroId, Pick, StatusFlags, Vec2};

        let picks = vec![
            Pick {
                slot: SlotId::of::<0>(),
                team: Team::Radiant,
                hero: HeroId::SVEN,
            },
            Pick {
                slot: SlotId::of::<1>(),
                team: Team::Dire,
                hero: HeroId::SNIPER,
            },
        ];
        let cfg = MatchConfig {
            map: dotaoss_core::DOTA_ID,
            cheats: true,
            picks,
            ..crate::game::tests::support::config_on(dotaoss_core::DOTA_ID)
        };
        let (mut game, _) = LocalMatch::new_with(&crate::KITS, &cfg, &[]).expect("local match");
        let default_hash = game.world().hash();
        let (fresh, _) = LocalMatch::new_with(&crate::KITS, &cfg, &[]).expect("fresh match");
        assert_eq!(default_hash, fresh.world().hash());

        game.set_seat_no_auto_attack(0, true);
        game.set_seat_no_auto_attack(1, true);
        assert_ne!(
            game.world().hash(),
            default_hash,
            "no_auto_attack=true enters world state hash"
        );

        let p0 = Vec2::from_ints(8000, 5000);
        let p1 = Vec2::from_ints(8150, 5000);
        let tp = |seq: u32, seen: Tick, at: Vec2| {
            OutgoingOrder::cheat(seq, None, Cheat::Teleport { at }, seen)
        };
        let seen = Tick::new(game.tick());
        game.step(&[&[tp(1, seen, p0)], &[tp(1, seen, p1)]])
            .expect("teleport");
        let hold = |seq: u32, seen: Tick| {
            OutgoingOrder::unit(
                seq,
                None,
                Order::Attack {
                    target: dotaoss_proto::AttackTarget::None,
                },
                seen,
                dotaoss_proto::QueueMode::Now,
            )
        };
        let seen = Tick::new(game.tick());
        game.step(&[&[hold(2, seen)], &[hold(2, seen)]])
            .expect("hold");

        let h0 = game.hero_of(0).expect("sven");
        let h1 = game.hero_of(1).expect("sniper");
        let hp0 = game.world().health.get(h0).expect("hp0").hp;
        let hp1 = game.world().health.get(h1).expect("hp1").hp;

        // 60 ticks (2s) adjacent on Hold: zero auto-attacks and NOT disarmed.
        for _ in 0..60 {
            game.step(&[&[], &[]]).expect("idle step");
        }
        assert_eq!(game.world().health.get(h0).expect("hp0").hp, hp0);
        assert_eq!(game.world().health.get(h1).expect("hp1").hp, hp1);
        let full = game.world().view_full();
        for u in full.units.iter().filter(|u| u.hero.is_some()) {
            assert_eq!(
                u.statuses.bits & StatusFlags::DISARMED,
                0,
                "no_auto_attack must not set StatusFlags::DISARMED"
            );
        }

        // Explicit attack order still attacks and deals damage.
        let sniper_handle = game.handle_of(0, h1).expect("sniper handle");
        let seen = Tick::new(game.tick());
        let atk = OutgoingOrder::unit(
            3,
            None,
            Order::Attack {
                target: dotaoss_proto::AttackTarget::Unit(sniper_handle),
            },
            seen,
            dotaoss_proto::QueueMode::Now,
        );
        game.step(&[&[atk], &[]]).expect("explicit attack");
        let mut dealt = false;
        for _ in 0..45 {
            game.step(&[&[], &[]]).expect("attack step");
            if game.world().health.get(h1).expect("hp1").hp < hp1 {
                dealt = true;
                break;
            }
        }
        assert!(dealt, "explicit Order::Attack must still land damage");
        assert_eq!(
            game.world().health.get(h0).expect("hp0").hp,
            hp0,
            "passive Sniper must not auto-retaliate"
        );
    }

    #[test]
    fn embedded_local_match_steps_with_offline_client_api() {
        use crate::game::{MatchSecrets, terrain_of, tree_positions};

        let map = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
        let terrain = terrain_of(map);
        let trees = tree_positions(map, terrain);
        assert!(!trees.is_empty());

        let secrets = MatchSecrets::seeded(7);
        let cfg = MatchConfig {
            map: map.id,
            rules: dotaoss_core::solo_mid_rules(dotaoss_core::map_of(dotaoss_core::DOTA_ID)),
            match_id: secrets.match_id,
            master_key: secrets.master_key,
            stream: secrets.stream,
            ..crate::game::tests::support::config()
        };
        let (mut game, opening) =
            LocalMatch::new_shared_with(&crate::KITS, &cfg, &[OrderDelay::NONE], false)
                .expect("local match starts");
        assert!(matches!(
            opening[0].first().and_then(LocalMessage::as_wire),
            Some(ServerMsg::MatchStart { .. })
        ));
        let seen = seat_snapshot(&opening[0]).tick;
        assert_eq!(seen, Tick::new(1));

        let mismatch = game.step_shared(&[], &[]);
        assert!(matches!(
            mismatch,
            Err(LocalError::OrderCount {
                expected: 1,
                got: 0
            })
        ));

        let buy = OutgoingOrder::unit(
            1,
            None,
            Order::Buy {
                item: ItemId::CIRCLET,
            },
            seen,
            dotaoss_proto::QueueMode::Now,
        );
        let step = game
            .step_shared(&[std::slice::from_ref(&buy)], &[])
            .expect("step with order");
        assert_eq!(seat_snapshot(&step.streams[0]).tick, Tick::new(2));
        assert!(step.streams[0].iter().any(|msg| matches!(
            msg,
            LocalMessage::Tick(record)
                if record.events.iter().any(|ev| matches!(
                    ev,
                    dotaoss_proto::EventKind::ItemBought {
                        slot,
                        item: ItemId::CIRCLET
                    } if *slot == SlotId::of::<0>()
                ))
        )));
    }

    #[test]
    fn an_arranged_world_is_told_to_every_seat_as_a_fresh_snapshot() {
        let cfg = crate::game::tests::support::config();
        let (mut local, _) =
            LocalMatch::new_with(&crate::KITS, &cfg, &[OrderDelay::NONE]).expect("match");
        let tick = local.tick();
        local.world_mut().seats[0].gold = 4321;
        let told = local.restate();
        let ServerMsg::Tick(record) = &told[0][0] else {
            panic!("a restated tick opens with the atomic tick record");
        };
        assert_eq!(record.view.tick, Tick::new(tick));
        let gold = record
            .view
            .players
            .iter()
            .find(|p| p.slot.index() == 0)
            .and_then(|p| p.gold());
        assert_eq!(gold, Some(4321));
        assert!(record.events.is_empty());
    }

    #[test]
    fn projected_control_bits_equal_the_authoritative_predicates_instead_of_effect_icons() {
        use crate::game::Modifier;
        use dotaoss_core::{Control, ModifierKind};
        use dotaoss_proto::{EffectId, HeroId, Pick, RulePreset, TickMode};

        let cfg = MatchConfig {
            match_id: 7,
            master_key: [7; 32],
            stream: 1,
            picks: vec![
                Pick {
                    slot: SlotId::of::<0>(),
                    team: Team::Radiant,
                    hero: HeroId::SHADOW_FIEND,
                },
                Pick {
                    slot: SlotId::of::<1>(),
                    team: Team::Dire,
                    hero: HeroId::SHADOW_FIEND,
                },
            ],
            map: dotaoss_core::DOTA_ID,
            rules: dotaoss_core::rules_for(dotaoss_core::DOTA_ID, RulePreset::SoloMid),
            mode: TickMode::Lockstep,
            ack_timeout_ticks: 150,
            cheats: false,
            spawn_modifiers: Vec::new(),
            immortal_structures: false,
            immortal_heroes: false,
            neutral_items: false,
            death_limit_override: None,
            fixed_respawn_override: None,
            skip_fountain_linger: false,
            starting_gold_lost: Vec::new(),
            catalogue: dotaoss_core::Catalogue::FULL,
            economy_events: Vec::new(),
        };
        let (mut local, _) =
            LocalMatch::new_with(&crate::KITS, &cfg, &[OrderDelay::NONE]).expect("match");
        let hero = local.hero_of(0).expect("hero");
        let hero_handle = local.handle_of(0, hero).expect("handle");
        for (control, expected) in [
            (Control::Silence, 1u32 << 13),
            (Control::Root, 1u32 << 14),
            (Control::Disarm, 1u32 << 15),
        ] {
            local.world_mut().put_modifier(
                hero,
                Modifier::new(
                    ModifierKind::Control {
                        control,
                        effect: EffectId::STUNNED,
                    },
                    None,
                    None,
                    Some(3),
                ),
            );
            let mut last_bits = 0u32;
            for _ in 0..4 {
                let streams = local.step(&[&[], &[]]).expect("step");
                let view = streams[0]
                    .iter()
                    .find_map(|msg| match msg {
                        ServerMsg::Tick(rec) => Some(&rec.view),
                        _ => None,
                    })
                    .expect("snapshot");
                let sheet = view.unit(hero_handle).expect("own hero");
                last_bits = sheet.statuses.bits;
                let world = local.world();
                let predicates = [
                    world.silenced(hero),
                    world.rooted(hero),
                    world.disarmed(hero),
                ];
                for (index, on) in predicates.into_iter().enumerate() {
                    assert_eq!(sheet.statuses.bits & (1 << (13 + index)) != 0, on);
                }
            }
            assert_eq!(last_bits & expected, 0, "expired control is cleared");
        }
    }

    #[test]
    fn a_visible_attack_phase_does_not_identify_which_hidden_neutral_is_attacked() {
        use crate::game::{ActionPhase, ActionState, wire_id};
        use dotaoss_proto::{
            ActionPhase as WireActionPhase, Beat, Cheat, HeroId, Pick, RulePreset, TickMode, Vec2,
        };

        let side_of = |i: usize| if i == 0 { Team::Radiant } else { Team::Dire };
        let at = |observer: usize, x: i32, y: i32| {
            if observer == 0 {
                Vec2::from_ints(x, y)
            } else {
                Vec2::from_ints(
                    dotaoss_core::rules::MAP_SIZE - x - 3000,
                    dotaoss_core::rules::MAP_SIZE - y - 3000,
                )
            }
        };
        for observer in [0usize, 1] {
            let actor = 1 - observer;
            let cfg = MatchConfig {
                match_id: 7,
                master_key: [7; 32],
                stream: 1,
                picks: vec![
                    Pick {
                        slot: SlotId::of::<0>(),
                        team: Team::Radiant,
                        hero: HeroId::SHADOW_FIEND,
                    },
                    Pick {
                        slot: SlotId::of::<1>(),
                        team: Team::Dire,
                        hero: HeroId::SHADOW_FIEND,
                    },
                ],
                map: dotaoss_core::DOTA_ID,
                rules: dotaoss_core::rules_for(dotaoss_core::DOTA_ID, RulePreset::SoloMid),
                mode: TickMode::Lockstep,
                ack_timeout_ticks: 150,
                cheats: true,
                spawn_modifiers: Vec::new(),
                immortal_structures: false,
                immortal_heroes: false,
                neutral_items: false,
                death_limit_override: None,
                fixed_respawn_override: None,
                skip_fountain_linger: false,
                starting_gold_lost: Vec::new(),
                catalogue: dotaoss_core::Catalogue::FULL,
                economy_events: Vec::new(),
            };
            let (mut local, _) =
                LocalMatch::new_with(&crate::KITS, &cfg, &[OrderDelay::NONE]).expect("match");
            let (neutral, alternative);
            {
                let world = local.world_mut();
                world.cheat(SlotId::of::<0>(), None, Cheat::StartGame, &mut Vec::new());
                world.cheat(
                    SlotId::of::<0>(),
                    None,
                    Cheat::AllVision { on: true },
                    &mut Vec::new(),
                );
                neutral = world.spawn_neutral(
                    dotaoss_core::NeutralKind::Kobold,
                    at(observer, 9450, 9450),
                    0,
                    0,
                );
                alternative = world.spawn_neutral(
                    dotaoss_core::NeutralKind::Kobold,
                    at(observer, 9500, 9500),
                    0,
                    0,
                );
                for (index, position) in [
                    (observer, at(observer, 8000, 8000)),
                    (actor, at(observer, 9100, 9100)),
                ] {
                    let hero = world.seats[index].unit.expect("hero");
                    world.cheat(
                        SlotId::new(index as u8).expect("slot fits"),
                        Some(hero),
                        Cheat::Teleport { at: position },
                        &mut Vec::new(),
                    );
                }
            }
            let _ = local.step(&[&[], &[]]).expect("step");
            let neutral_handle = local.handle_of(actor, neutral).expect("actor sees neutral");
            let seen = Tick::new(local.tick());
            let stop = OutgoingOrder::unit(
                1,
                None,
                Order::Move {
                    target: dotaoss_proto::NavTarget::None,
                },
                seen,
                dotaoss_proto::QueueMode::Now,
            );
            let attack = OutgoingOrder::unit(
                1,
                None,
                Order::Attack {
                    target: dotaoss_proto::AttackTarget::Unit(neutral_handle),
                },
                seen,
                dotaoss_proto::QueueMode::Now,
            );
            {
                let world = local.world_mut();
                world.cheat(
                    SlotId::of::<0>(),
                    None,
                    Cheat::AllVision { on: false },
                    &mut Vec::new(),
                );
                let body = world.seats[actor].unit.expect("actor");
                let actor_pos = world.transform.get(body).expect("actor pos").pos;
                world.add_ground_fow_viewer(
                    side_of(observer),
                    actor_pos,
                    dotaoss_core::rules::SENTRY_PLACEMENT_VISION_RADIUS,
                    dotaoss_core::rules::SENTRY_PLACEMENT_VISION_TICKS,
                );
            }
            let mut cmds: [Vec<OutgoingOrder>; 2] = [Vec::new(), Vec::new()];
            cmds[observer].push(stop);
            cmds[actor].push(attack);
            let mut last_streams = local.step(&[&cmds[0], &cmds[1]]).expect("attack step");
            let mut reached = false;
            for _ in 0..24 {
                let body = local.world().seats[actor].unit.expect("actor");
                if matches!(
                    local.world().action.get(body).map(|a| a.state),
                    Some(ActionState::Attack {
                        target,
                        phase: ActionPhase::Before { .. }
                    }) if target == neutral
                ) {
                    reached = true;
                    break;
                }
                last_streams = local.step(&[&[], &[]]).expect("wait windup");
            }
            assert!(reached, "ordinary attack reaches wind-up");
            let body = local.world().seats[actor].unit.expect("body");
            assert!(local.world().shows(side_of(observer), body));
            assert!(!local.world().shows(side_of(observer), neutral));
            assert!(!local.world().shows(side_of(observer), alternative));
            let view = last_streams[observer]
                .iter()
                .find_map(|msg| match msg {
                    ServerMsg::Tick(rec) => Some(&rec.view),
                    _ => None,
                })
                .expect("observer view");
            let attacker = view
                .units
                .iter()
                .find(|u| u.hero.is_some() && u.team == side_of(actor))
                .expect("visible enemy body")
                .id;
            let raw_view = local.world().view(side_of(observer));
            assert!(raw_view.unit(wire_id(neutral)).is_none());
            assert!(raw_view.unit(wire_id(alternative)).is_none());
            assert!(
                view.aggro
                    .iter()
                    .find(|row| row.unit == attacker)
                    .is_none_or(|row| row.swing.is_none()),
                "target identity stays withheld"
            );
            let phase = view
                .unit(attacker)
                .expect("attacker")
                .action
                .expect("visible phase");
            assert_eq!(phase.phase, WireActionPhase::AttackWindup);
            assert_eq!(phase.phase_zero, Beat::at(view.tick));

            let before = local.world().hash();
            let full_before = local.world().view_full();
            let mut changed = local.clone();
            let frame: Vec<u8> = local.restate()[observer]
                .iter()
                .flat_map(|m| dotaoss_proto::encode_frame_to_vec(m).expect("encode"))
                .collect();
            let ActionState::Attack { target, .. } = &mut changed
                .world_mut()
                .action
                .get_mut(body)
                .expect("action")
                .state
            else {
                panic!("attack");
            };
            *target = alternative;
            assert_ne!(changed.world().hash(), before);
            assert_ne!(changed.world().view_full(), full_before);
            let after: Vec<u8> = changed.restate()[observer]
                .iter()
                .flat_map(|m| dotaoss_proto::encode_frame_to_vec(m).expect("encode"))
                .collect();
            assert_eq!(
                frame, after,
                "complete observer snapshot stream must stay identical"
            );
        }
    }
}
