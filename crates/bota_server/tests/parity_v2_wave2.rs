//! Wave 2 of the canonical Dota 7.42a build 6997 parity corpus.

mod common;

mod shard_01 {
    use super::common;

    use bota_core::{DOTA_ID, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EntityId, EventKind, HeroId, Order, OutgoingOrder,
        RejectReason, RulePreset, ServerMsg, StatusFlags, Target, Team, UnitView, Vec2, WorldView,
    };
    use bota_server::{game::OrderDelay, local::LocalMatch};

    const WEST: Vec2 = Vec2::from_ints(8000, 5000);

    const EAST: Vec2 = Vec2::from_ints(8250, 5000);

    struct Scenario {
        game: LocalMatch,
        views: Vec<Option<WorldView>>,
        events: Vec<Vec<EventKind>>,
    }

    impl Scenario {
        fn start(
            picks: &[(Team, HeroId)],
            start_match: impl FnOnce(
                &bota_server::game::MatchConfig,
                &[OrderDelay],
            ) -> Result<
                (LocalMatch, Vec<Vec<ServerMsg>>),
                bota_server::local::LocalError,
            >,
        ) -> (Self, ServerMsg) {
            let teams: Vec<_> = picks.iter().map(|&(team, _)| team).collect();
            let mut config = common::match_config_preset(DOTA_ID, RulePreset::Default, &teams);
            for (pick, &(_, hero)) in config.picks.iter_mut().zip(picks) {
                pick.hero = hero;
            }
            config.immortal_heroes = false;
            config.master_key = [7; 32];
            let (game, initial) =
                start_match(&config, &vec![OrderDelay::NONE; picks.len()]).expect("match starts");
            let match_start = initial[0]
                .iter()
                .find(|message| matches!(message, ServerMsg::MatchStart { .. }))
                .expect("match start message")
                .clone();
            let mut scenario = Self {
                game,
                views: vec![None; picks.len()],
                events: vec![Vec::new(); picks.len()],
            };
            scenario.record(initial);
            scenario.cheat(0, Cheat::CreepSpawning { on: false });
            scenario.cheat(0, Cheat::AllVision { on: true });
            for (seat, &(team, _)) in picks.iter().enumerate() {
                scenario.place(seat, if team == Team::Radiant { WEST } else { EAST });
            }
            scenario.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
            (scenario, match_start)
        }

        fn record(&mut self, streams: Vec<Vec<ServerMsg>>) {
            for (seat, stream) in streams.into_iter().enumerate() {
                for message in stream {
                    match message {
                        ServerMsg::Snapshot { view } => self.views[seat] = Some(view),
                        ServerMsg::Events { events, .. } => {
                            self.events[seat].extend(events);
                        }
                        _ => {}
                    }
                }
            }
        }

        fn issue(
            &mut self,
            seat: usize,
            unit: Option<EntityId>,
            order: Order,
        ) -> Vec<RejectReason> {
            let tick = self.game.tick();
            let outgoing = [OutgoingOrder {
                seq: tick,
                seen: tick,
                unit,
                order,
                queue: false,
            }];
            let mut orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
            orders[seat] = &outgoing;
            let streams = self.game.step(&orders).expect("orders step");
            let rejected = streams[seat]
                .iter()
                .filter_map(|message| match message {
                    ServerMsg::OrderRejected { reason, .. } => Some(*reason),
                    _ => None,
                })
                .collect();
            self.record(streams);
            rejected
        }

        fn order(&mut self, seat: usize, order: Order) {
            let rejected = self.issue(seat, None, order);
            assert!(
                rejected.is_empty(),
                "setup order {order:?} rejected: {rejected:?}"
            );
        }

        fn cheat(&mut self, seat: usize, cheat: Cheat) {
            self.order(seat, Order::Cheat { cheat });
        }

        fn place(&mut self, seat: usize, at: Vec2) {
            self.cheat(seat, Cheat::Teleport { at });
            self.stop(seat);
        }

        fn stop(&mut self, seat: usize) {
            self.order(
                seat,
                Order::Move {
                    target: Target::None,
                },
            );
        }

        fn advance(&mut self, ticks: u32) {
            let orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
            for _ in 0..ticks {
                let streams = self.game.step(&orders).expect("idle step");
                self.record(streams);
            }
        }

        fn until(&mut self, limit: u32, ready: impl Fn(&Self) -> bool) {
            for _ in 0..limit {
                if ready(self) {
                    return;
                }
                self.advance(1);
            }
            assert!(
                ready(self),
                "setup condition did not occur within {limit} ticks"
            );
        }

        fn view(&self, seat: usize) -> &WorldView {
            self.views[seat].as_ref().expect("seat snapshot")
        }

        fn handle(&self, viewer: usize, owner: usize) -> EntityId {
            let entity = self.game.hero_of(owner).expect("seat hero");
            self.game.handle_of(viewer, entity).expect("hero handle")
        }

        fn hero(&self, seat: usize) -> &UnitView {
            self.view(seat)
                .unit(self.handle(seat, seat))
                .expect("hero visible")
        }

        fn slot(&self, seat: usize, ability: AbilityId) -> AbilitySlot {
            let index = self
                .hero(seat)
                .abilities
                .iter()
                .position(|slot| slot.id == ability)
                .unwrap_or_else(|| panic!("missing {ability:?} for seat {seat}"));
            AbilitySlot(index as u8)
        }

        fn cast(&mut self, seat: usize, ability: AbilityId, target: Target) {
            self.order(
                seat,
                Order::Cast {
                    slot: self.slot(seat, ability),
                    target,
                },
            );
        }

        fn learn(&mut self, seat: usize, ability: AbilityId) {
            self.cheat(
                seat,
                Cheat::LearnAbility {
                    slot: self.slot(seat, ability).0,
                },
            );
        }
    }

    #[test]
    fn batrider_firefly_grants_flying_movement_without_flying_vision() {
        let (mut m, match_start) = Scenario::start(
            &[
                (Team::Radiant, HeroId::BATRIDER),
                (Team::Dire, HeroId::LINA),
            ],
            LocalMatch::new_recorded,
        );
        m.learn(0, AbilityId::FIREFLY);
        m.cheat(0, Cheat::AllVision { on: false });
        m.cast(0, AbilityId::FIREFLY, Target::None);
        m.until(30, |m| {
            m.hero(0).statuses.bits & StatusFlags::FLYING_MOVEMENT != 0
        });
        let mut projector = bota_replay::project::TeamProjector::new(Team::Radiant);
        projector
            .project_msg(&match_start)
            .expect("projected match start");
        let mut reader = bota_proto::FrameReader::new();
        let mut replay_vision = None;
        for record in m.game.take_records() {
            use bota_proto::ReplayRecord;
            let ReplayRecord::Msg(ServerMsg::Snapshot { .. }) = &record else {
                continue;
            };
            reader.push(&bota_proto::encode_frame_to_vec(&record).expect("record encoded"));
            let Some(ReplayRecord::Msg(message)) = reader.next_message().expect("record decoded")
            else {
                panic!("expected a recorded snapshot");
            };
            let Some(ServerMsg::Snapshot { view }) = projector.project_msg(&message) else {
                panic!("expected a team replay snapshot");
            };
            if view.tick == m.game.tick() {
                replay_vision = view
                    .units
                    .iter()
                    .find(|unit| unit.hero == Some(HeroId::BATRIDER))
                    .map(|unit| unit.statuses.bits & StatusFlags::FLYING_VISION);
            }
        }
        let live_vision = m.hero(0).statuses.bits & StatusFlags::FLYING_VISION;
        assert_eq!(
            (live_vision, replay_vision),
            (0, Some(0)),
            "Firefly projected flying vision in the live view and recorded team replay"
        );
    }
}

mod shard_03 {
    use super::common;

    use bota_core::{DOTA_ID, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, HeroId, Inflictor, Order,
        OutgoingOrder, RejectReason, ReplayRecord, ServerMsg, SlotId, Target, Team, UnitView, Vec2,
        WorldView,
    };
    use bota_server::{game::Entity, game::OrderDelay, local::LocalMatch};

    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    struct Match {
        game: LocalMatch,
        views: Vec<WorldView>,
        events: Vec<Vec<EventKind>>,
        match_start: ServerMsg,
    }

    impl Match {
        fn new(heroes: &[HeroId], teams: &[Team]) -> Self {
            let mut cfg = common::match_config(DOTA_ID, teams);
            cfg.immortal_heroes = false;
            cfg.neutral_items = true;
            for (pick, &hero) in cfg.picks.iter_mut().zip(heroes) {
                pick.hero = hero;
            }
            let (game, streams) =
                LocalMatch::new_recorded(&cfg, &vec![OrderDelay::NONE; teams.len()])
                    .expect("start match");
            let match_start = streams[0]
                .iter()
                .find(|message| matches!(message, ServerMsg::MatchStart { .. }))
                .expect("match start message")
                .clone();
            let mut m = Self {
                game,
                views: Vec::new(),
                events: vec![Vec::new(); teams.len()],
                match_start,
            };
            m.record(streams);
            m.cheat(0, Cheat::CreepSpawning { on: false });
            for seat in 0..teams.len() {
                m.teleport(seat, ARENA + Vec2::from_ints(200 * seat as i32, 0));
            }
            m.wait(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
            m
        }

        fn duel(first: HeroId, second: HeroId) -> Self {
            Self::new(&[first, second], &[Team::Radiant, Team::Dire])
        }

        fn record(&mut self, streams: Vec<Vec<ServerMsg>>) -> Vec<Vec<RejectReason>> {
            let mut rejects = vec![Vec::new(); streams.len()];
            for (seat, stream) in streams.into_iter().enumerate() {
                for message in stream {
                    match message {
                        ServerMsg::Snapshot { view } if seat == self.views.len() => {
                            self.views.push(view);
                        }
                        ServerMsg::Snapshot { view } => self.views[seat] = view,
                        ServerMsg::Events { events, .. } => self.events[seat].extend(events),
                        ServerMsg::OrderRejected { reason, .. } => rejects[seat].push(reason),
                        _ => {}
                    }
                }
            }
            rejects
        }

        fn try_order(&mut self, seat: usize, order: Order) -> Vec<RejectReason> {
            let tick = self.game.tick();
            let outgoing = [OutgoingOrder {
                seq: tick,
                seen: tick,
                unit: None,
                order,
                queue: false,
            }];
            let mut orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
            orders[seat] = &outgoing;
            let streams = self.game.step(&orders).expect("order tick");
            self.record(streams).swap_remove(seat)
        }

        fn order(&mut self, seat: usize, order: Order) {
            let rejects = self.try_order(seat, order);
            assert!(
                rejects.is_empty(),
                "seat {seat} rejected {order:?}: {rejects:?}"
            );
        }

        fn cheat(&mut self, seat: usize, cheat: Cheat) {
            self.order(seat, Order::Cheat { cheat });
        }

        fn teleport(&mut self, seat: usize, at: Vec2) {
            self.cheat(seat, Cheat::Teleport { at });
        }

        fn wait(&mut self, ticks: u32) {
            let orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
            for _ in 0..ticks {
                let streams = self.game.step(&orders).expect("idle tick");
                let rejects = self.record(streams);
                assert!(
                    rejects.iter().all(Vec::is_empty),
                    "deferred rejection: {rejects:?}"
                );
            }
        }

        fn hero(&self, seat: usize) -> &UnitView {
            let player = &self.views[seat].players[seat];
            assert_eq!(player.slot, SlotId(seat as u8));
            self.views[seat]
                .unit(player.unit.expect("seat hero handle"))
                .expect("seat hero view")
        }

        fn has_effect(&self, seat: usize, effect: EffectId) -> bool {
            self.hero(seat).effects.iter().any(|view| view.id == effect)
        }

        fn handle(&self, seat: usize, target: Entity) -> EntityId {
            self.game.handle_of(seat, target).expect("visible target")
        }

        fn target(&self, seat: usize, target_seat: usize) -> Target {
            Target::Unit(self.handle(seat, self.game.hero_of(target_seat).expect("seat hero")))
        }

        fn slot(&self, seat: usize, ability: AbilityId) -> AbilitySlot {
            let slot = self
                .hero(seat)
                .abilities
                .iter()
                .position(|entry| entry.id == ability)
                .unwrap_or_else(|| panic!("seat {seat} lacks {ability:?}"));
            AbilitySlot(slot as u8)
        }

        fn learn(&mut self, seat: usize, ability: AbilityId) {
            let slot = self.slot(seat, ability);
            self.cheat(seat, Cheat::LearnAbility { slot: slot.0 });
            assert_eq!(
                self.hero(seat).abilities[usize::from(slot.0)].level,
                Some(1)
            );
        }

        fn cast(&mut self, seat: usize, ability: AbilityId, target: Target) {
            let slot = self.slot(seat, ability);
            self.order(seat, Order::Cast { slot, target });
        }
    }

    #[test]
    #[rustfmt::skip]
    fn brp_team_projection_hides_poison_touch_tracking_a_target_that_enters_fog() {
        let mut m = Match::duel(HeroId::DAZZLE, HeroId::SVEN);
        m.learn(0, AbilityId::POISON_TOUCH);
        m.teleport(1, ARENA + Vec2::from_ints(550, 0));
        let source = Inflictor::Ability(AbilityId::POISON_TOUCH);
        m.cast(0, AbilityId::POISON_TOUCH, m.target(0, 1));
        m.wait(15);
        assert!(
            m.views[0]
                .projectiles
                .iter()
                .any(|p| p.inflictor == Some(source)),
            "Poison Touch projectile launched"
        );
        m.teleport(1, Vec2::from_ints(13_000, 13_000));
        assert!(m.views[0].players[1].unit.is_none(), "Sven is now in fog");
        assert!(
            !m.views[0]
                .projectiles
                .iter()
                .any(|p| p.inflictor == Some(source)),
            "live server withholds the projectile targeting Sven in fog"
        );

        let path = std::env::temp_dir().join(format!(
            "bota-parity-poison-touch-{}.brp",
            std::process::id()
        ));
        let mut writer = bota_replay::writer::ReplayWriter::create(&path, None).expect("create replay");
        writer.record(&ReplayRecord::Msg(m.match_start.clone()));
        for record in m.game.take_records() {
            writer.record(&record);
        }
        assert!(!writer.finish(), "replay fit in the file");
        let records = common::replay_records(&path);
        std::fs::remove_file(&path).expect("remove replay fixture");
        let mut projector = bota_replay::project::TeamProjector::new(Team::Radiant);
        for record in &records {
            let ReplayRecord::Msg(message) = record else {
                continue;
            };
            let projected = projector.project_msg(message);
            if let ServerMsg::Snapshot { view } = message {
                let Some(ServerMsg::Snapshot { view: projected }) = projected else {
                    panic!("projector must emit a snapshot");
                };
                if view.tick == m.views[0].tick {
                    assert!(
                        view.projectiles.iter().any(|p| p.inflictor == Some(source)),
                        "the full replay carries the in-flight projectile"
                    );
                    assert!(
                        projected.players[1].unit.is_none(),
                        "replay projection also hides Sven"
                    );
                    assert!(
                        !projected
                            .projectiles
                            .iter()
                            .any(|p| p.inflictor == Some(source)),
                        "team replay must withhold the hidden-target projectile like the live seat"
                    );
                    return;
                }
            }
        }
        panic!("the replay must include the same tick as the live stream");
    }

    #[test]
    fn dark_willow_terrorize_keeps_the_feared_target_visible_in_fog() {
        let mut m = Match::duel(HeroId::DARK_WILLOW, HeroId::AXE);
        m.cheat(0, Cheat::Levels { count: 5 });
        m.learn(0, AbilityId::TERRORIZE);
        m.cast(0, AbilityId::TERRORIZE, Target::Pos(m.hero(1).pos));
        m.wait(45);
        assert!(
            m.has_effect(1, EffectId::DARK_WILLOW_FEAR),
            "Terrorize feared Axe"
        );
        let axe = m.handle(0, m.game.hero_of(1).expect("Axe"));
        m.teleport(1, Vec2::from_ints(13_000, 13_000));
        assert!(
            m.has_effect(1, EffectId::DARK_WILLOW_FEAR),
            "Axe is still affected after relocation"
        );
        assert!(
            m.views[0].unit(axe).is_some(),
            "Terrorize must provide sight of its still-feared target beyond normal team vision"
        );
    }
}

mod shard_05 {
    use super::common;

    use bota_core::item_by_key;
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EntityId, EventKind, Fixed, HeroId, ItemId, ItemSlot, Order,
        OutgoingOrder, RejectReason, ServerMsg, StatusFlags, Target, Team, UnitView, Vec2,
        WorldView,
    };
    use bota_server::{game::OrderDelay, local::LocalMatch};

    struct Match {
        game: LocalMatch,
        views: Vec<WorldView>,
        events: Vec<Vec<EventKind>>,
    }

    impl Match {
        fn new(picks: &[(Team, HeroId)]) -> Self {
            Self::start(picks, false)
        }

        fn start(picks: &[(Team, HeroId)], recorded: bool) -> Self {
            let teams: Vec<_> = picks.iter().map(|&(team, _)| team).collect();
            let mut config = common::match_config(bota_core::DOTA_ID, &teams);
            for (pick, &(_, hero)) in config.picks.iter_mut().zip(picks) {
                pick.hero = hero;
            }
            config.immortal_heroes = false;
            config.immortal_structures = false;
            let delays = vec![OrderDelay::NONE; picks.len()];
            let (game, streams) = if recorded {
                LocalMatch::new_recorded(&config, &delays)
            } else {
                LocalMatch::new(&config, &delays)
            }
            .expect("match starts");
            let mut game = Self {
                game,
                views: streams.iter().map(|_| WorldView::default()).collect(),
                events: streams.iter().map(|_| Vec::new()).collect(),
            };
            game.collect(streams);
            game.cheat(0, Cheat::CreepSpawning { on: false });
            game
        }

        fn collect(&mut self, streams: Vec<Vec<ServerMsg>>) -> Vec<Vec<RejectReason>> {
            let mut rejected = vec![Vec::new(); streams.len()];
            for (seat, stream) in streams.into_iter().enumerate() {
                self.events[seat].clear();
                for message in stream {
                    match message {
                        ServerMsg::Snapshot { view } => self.views[seat] = view,
                        ServerMsg::Events { events, .. } => self.events[seat].extend(events),
                        ServerMsg::OrderRejected { reason, .. } => rejected[seat].push(reason),
                        _ => {}
                    }
                }
            }
            rejected
        }

        fn try_order_for(
            &mut self,
            seat: usize,
            unit: Option<EntityId>,
            order: Order,
        ) -> Vec<RejectReason> {
            let tick = self.game.tick();
            let outgoing = [OutgoingOrder {
                seq: tick,
                seen: tick,
                unit,
                order,
                queue: false,
            }];
            let mut orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
            orders[seat] = &outgoing;
            let streams = self.game.step(&orders).expect("match ticks");
            std::mem::take(&mut self.collect(streams)[seat])
        }

        fn try_order(&mut self, seat: usize, order: Order) -> Vec<RejectReason> {
            self.try_order_for(seat, None, order)
        }

        fn order(&mut self, seat: usize, order: Order) {
            let rejected = self.try_order(seat, order);
            assert!(
                rejected.is_empty(),
                "seat {seat} order {order:?} rejected: {rejected:?}"
            );
        }

        fn cheat(&mut self, seat: usize, cheat: Cheat) {
            self.order(seat, Order::Cheat { cheat });
        }

        fn place(&mut self, seat: usize, at: Vec2) {
            self.cheat(seat, Cheat::Teleport { at });
        }

        fn hold_all(&mut self) {
            for seat in 0..self.views.len() {
                self.order(
                    seat,
                    Order::Move {
                        target: Target::None,
                    },
                );
            }
        }

        fn advance(&mut self, ticks: u32) {
            let orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
            for _ in 0..ticks {
                let streams = self.game.step(&orders).expect("match ticks");
                self.collect(streams);
            }
        }

        fn handle(&self, viewer: usize, seat: usize) -> EntityId {
            let entity = self.game.hero_of(seat).expect("seat has a hero");
            self.game
                .handle_of(viewer, entity)
                .expect("hero is visible")
        }

        fn hero(&self, seat: usize) -> &UnitView {
            self.views[seat]
                .unit(self.handle(seat, seat))
                .expect("own hero in view")
        }

        fn level_and_max(&mut self, seat: usize) {
            self.cheat(seat, Cheat::Levels { count: 17 });
            self.cheat(seat, Cheat::MaxAbilities);
            self.cheat(seat, Cheat::Refresh);
        }

        fn ability_slot(&self, seat: usize, ability: AbilityId) -> AbilitySlot {
            let slot = self
                .hero(seat)
                .abilities
                .iter()
                .position(|view| view.id == ability);
            AbilitySlot(u8::try_from(slot.expect("ability in hero's spell bar")).unwrap())
        }

        fn cast(&mut self, seat: usize, ability: AbilityId, target: Target) {
            self.order(
                seat,
                Order::Cast {
                    slot: self.ability_slot(seat, ability),
                    target,
                },
            );
        }

        fn give(&mut self, seat: usize, key: &str) -> ItemSlot {
            let item = item(key);
            self.cheat(seat, Cheat::Item { item });
            let slot = self
                .hero(seat)
                .items
                .iter()
                .position(|held| held.is_some_and(|held| held.id == item));
            ItemSlot(u8::try_from(slot.expect("granted item in inventory")).unwrap())
        }

        fn use_item(&mut self, seat: usize, slot: ItemSlot, target: Target) {
            self.order(seat, Order::Use { slot, target });
        }
    }

    fn item(key: &str) -> ItemId {
        item_by_key(key).unwrap_or_else(|| panic!("unknown item {key}"))
    }

    fn invoke(game: &mut Match, orbs: [AbilityId; 3]) {
        for orb in orbs {
            game.cast(0, orb, Target::None);
        }
        game.cast(0, AbilityId::INVOKE, Target::None);
        game.advance(2);
    }

    fn plant_tree(m: &mut Match, at: Vec2) {
        let until = m.game.tick() + 500;
        m.game.world_mut().trees.plant(at, until);
        m.advance(1);
        assert!(
            m.game
                .world()
                .trees
                .nearest(at, Fixed::from_int(4))
                .is_some(),
            "fixture: tree at {at:?}"
        );
    }

    #[test]
    fn invoker_sun_strike_reveals_remote_enemies_before_impact() {
        let mut game = Match::new(&[(Team::Radiant, HeroId::INVOKER), (Team::Dire, HeroId::AXE)]);
        game.level_and_max(0);
        invoke(&mut game, [AbilityId::EXORT; 3]);
        game.place(0, Vec2::from_ints(8000, 5000));
        game.place(1, Vec2::from_ints(11300, 11000));
        let enemy = game.game.hero_of(1).expect("remote Axe entity");
        assert!(
            game.game
                .handle_of(0, enemy)
                .and_then(|id| game.views[0].unit(id))
                .is_none(),
            "Axe starts outside the Radiant team's fog-of-war vision"
        );

        let target = game.hero(1).pos;
        let health_before = game.hero(1).hp;
        game.cast(0, AbilityId::SUN_STRIKE, Target::Pos(target));
        game.advance(20);
        assert_eq!(
            game.hero(1).hp,
            health_before,
            "Sun Strike is still pending"
        );
        let shown_before_impact = game
            .game
            .handle_of(0, enemy)
            .and_then(|id| game.views[0].unit(id))
            .is_some();
        game.advance(45);
        assert!(
            game.hero(1).hp < health_before,
            "setup: Sun Strike eventually hit Axe"
        );
        assert!(
            shown_before_impact,
            "the Radiant viewer should receive Axe's unit snapshot during Sun Strike's pre-impact delay"
        );
    }

    #[test]
    fn hoodwink_bushwhack_prevents_a_trapped_hero_from_granting_vision() {
        let mut m = Match::new(&[(Team::Radiant, HeroId::HOODWINK), (Team::Dire, HeroId::AXE)]);
        let center = Vec2::from_ints(8250, 5000);
        m.place(0, center + Vec2::from_ints(0, -230));
        m.place(1, center + Vec2::from_ints(0, -100));
        m.level_and_max(0);
        plant_tree(&mut m, center);
        assert!(
            m.hero(1)
                .vision_radius
                .is_some_and(|radius| radius > Fixed::ZERO)
        );
        m.cast(0, AbilityId::HOODWINK_BUSHWHACK, Target::Pos(center));
        m.advance(27);
        assert!(
            m.hero(1).statuses.bits & StatusFlags::STUNNED != 0,
            "fixture: the victim must be trapped"
        );
        assert_eq!(
            m.hero(1).vision_radius,
            Some(Fixed::ZERO),
            "Bushwhack must reduce its trapped victim's vision to zero"
        );
    }

    #[test]
    #[rustfmt::skip]
    fn grimstroke_soulbind_grants_vision_of_both_latched_heroes_in_fog() {
        let mut m = Match::new(&[
            (Team::Radiant, HeroId::GRIMSTROKE),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ]);
        let fountain = m.hero(0).pos;
        let center = Vec2::from_ints(8350, 5350);
        m.place(1, center + Vec2::from_ints(200, 0));
        m.place(2, center + Vec2::from_ints(270, 100));
        m.hold_all();
        m.level_and_max(0);
        assert!(
            !m.views[0]
                .units
                .iter()
                .any(|u| u.team == Team::Dire
                    && [Some(HeroId::AXE), Some(HeroId::SVEN)].contains(&u.hero)),
            "fixture: both Dire heroes must be in fog before Grimstroke enters the scene"
        );
        m.place(0, center);
        m.hold_all();
        let first = m.handle(0, 1);
        let second = m.handle(0, 2);
        m.cast(0, AbilityId::SOULBIND, Target::Unit(first));
        m.advance(25);
        assert!(
            m.hero(1).statuses.bits & StatusFlags::LEASHED != 0
                && m.hero(2).statuses.bits & StatusFlags::LEASHED != 0,
            "fixture: Soulbind must latch both real heroes"
        );
        m.order(
            0,
            Order::Move {
                target: Target::None,
            },
        );
        m.place(0, fountain);
        m.hold_all();
        m.advance(3);
        assert!(
            [first, second]
                .iter()
                .all(|&id| m.views[0].units.iter().any(|unit| unit.id == id)),
            "Soulbind must give Grimstroke's team vision of both latched heroes while its leash is active"
        );
    }

    #[test]
    fn hoodwink_sharpshooter_vision_talent_reveals_invisible_heroes_during_charge() {
        let mut m = Match::new(&[(Team::Radiant, HeroId::HOODWINK), (Team::Dire, HeroId::AXE)]);
        m.place(0, Vec2::from_ints(8600, 5600));
        m.place(1, Vec2::from_ints(9200, 5600));
        m.hold_all();
        m.level_and_max(0);
        m.cheat(0, Cheat::Levels { count: 2 });
        m.order(
            0,
            Order::LearnTalent {
                talent: bota_proto::TalentSlot(5),
            },
        );
        let axe_visible = |m: &Match| {
            m.views[0]
                .units
                .iter()
                .any(|u| u.team == Team::Dire && u.hero == Some(HeroId::AXE))
        };
        let blade = m.give(1, "item_invis_sword");
        m.use_item(1, blade, Target::None);
        m.advance(20);
        assert!(
            m.hero(1).statuses.bits & StatusFlags::INVISIBLE != 0 && !axe_visible(&m),
            "fixture: Axe starts invisible and absent from Hoodwink's view"
        );
        let aim = m.hero(1).pos;
        m.cast(0, AbilityId::HOODWINK_SHARPSHOOTER, Target::Pos(aim));
        m.advance(12);
        assert!(
            m.hero(0)
                .effects
                .iter()
                .any(|effect| effect.id == bota_proto::EffectId::HOODWINK_SHARPSHOOTER_WINDUP),
            "fixture: Hoodwink must be charging Sharpshooter"
        );
        assert!(
            axe_visible(&m),
            "the level-20 Sharpshooter talent's charging indicator must reveal an invisible enemy hero"
        );
    }
}

mod shard_06 {
    use super::common;

    use bota_core::{DOTA_ID, item_by_key};
    use bota_proto::{
        Cheat, EntityId, EventKind, HeroId, ItemId, ItemSlot, Order, OutgoingOrder, ReplayRecord,
        ServerMsg, Target, Team, UnitView, Vec2, WorldView,
    };
    use bota_server::{game::Entity, game::MatchConfig, game::OrderDelay, local::LocalMatch};

    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    struct Match {
        game: LocalMatch,
        views: Vec<WorldView>,
        events: Vec<Vec<EventKind>>,
        info: bota_proto::MatchInfo,
    }

    impl Match {
        fn config(heroes: &[(Team, HeroId)]) -> MatchConfig {
            let teams: Vec<_> = heroes.iter().map(|&(team, _)| team).collect();
            let mut config = common::match_config(DOTA_ID, &teams);
            config.immortal_heroes = false;
            for (pick, &(_, hero)) in config.picks.iter_mut().zip(heroes) {
                pick.hero = hero;
            }
            config
        }

        fn start(config: &MatchConfig, recorded: bool) -> Self {
            let seat_count = config.picks.len();
            let delays = vec![OrderDelay::NONE; seat_count];
            let (game, streams) = if recorded {
                LocalMatch::new_recorded(config, &delays)
            } else {
                LocalMatch::new(config, &delays)
            }
            .expect("match starts");
            let mut scenario = Self {
                game,
                views: vec![WorldView::default(); seat_count],
                events: vec![Vec::new(); seat_count],
                info: config.info(),
            };
            scenario.record(streams);
            scenario.cheat(0, Cheat::CreepSpawning { on: false });
            scenario.cheat(0, Cheat::AllVision { on: true });
            scenario
        }

        fn record(&mut self, streams: Vec<Vec<ServerMsg>>) {
            for (seat, stream) in streams.into_iter().enumerate() {
                for message in stream {
                    match message {
                        ServerMsg::Snapshot { view } => self.views[seat] = view,
                        ServerMsg::Events { events, .. } => self.events[seat].extend(events),
                        _ => {}
                    }
                }
            }
        }

        fn order(&mut self, seat: usize, order: Order) {
            let rejection = self.submit(seat, order);
            assert!(
                rejection.is_none(),
                "setup: seat {seat} order rejected: {rejection:?}"
            );
        }

        fn submit(&mut self, seat: usize, order: Order) -> Option<bota_proto::RejectReason> {
            let tick = self.game.tick();
            let submitted = [OutgoingOrder {
                seq: tick,
                seen: tick,
                unit: None,
                order,
                queue: false,
            }];
            let mut orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
            orders[seat] = &submitted;
            let streams = self.game.step(&orders).expect("order steps the match");
            let rejection = streams[seat].iter().find_map(|message| match message {
                ServerMsg::OrderRejected { reason, .. } => Some(*reason),
                _ => None,
            });
            self.record(streams);
            rejection
        }

        fn advance(&mut self, ticks: u32) {
            let orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
            for _ in 0..ticks {
                let streams = self.game.step(&orders).expect("idle tick");
                self.record(streams);
            }
        }

        fn cheat(&mut self, seat: usize, cheat: Cheat) {
            self.order(seat, Order::Cheat { cheat });
        }

        fn place(&mut self, seat: usize, at: Vec2) {
            self.cheat(seat, Cheat::Teleport { at });
            self.order(
                seat,
                Order::Move {
                    target: Target::None,
                },
            );
        }

        fn entity(&self, seat: usize) -> Entity {
            self.game.hero_of(seat).expect("seat has a hero")
        }

        fn handle(&self, viewer: usize, target: Entity) -> EntityId {
            self.game
                .handle_of(viewer, target)
                .expect("viewer has a target handle")
        }

        fn target(&self, viewer: usize, seat: usize) -> Target {
            Target::Unit(self.handle(viewer, self.entity(seat)))
        }

        fn hero(&self, seat: usize) -> &UnitView {
            let id = self.handle(seat, self.entity(seat));
            self.views[seat].unit(id).expect("hero in own view")
        }

        fn give(&mut self, seat: usize, key: &str) -> ItemId {
            let item = item_by_key(key).expect("catalogued item");
            self.cheat(seat, Cheat::Item { item });
            item
        }

        fn use_item(&mut self, seat: usize, item: ItemId, target: Target) {
            let slot = self
                .hero(seat)
                .items
                .iter()
                .position(|entry| entry.is_some_and(|entry| entry.id == item))
                .expect("item in inventory");
            self.order(
                seat,
                Order::Use {
                    slot: ItemSlot(u8::try_from(slot).expect("inventory slot")),
                    target,
                },
            );
        }
    }

    #[test]
    fn team_replay_redacts_the_unit_and_position_of_invisible_item_recipients() {
        use bota_proto::{FrameReader, encode_frame_to_vec};

        let config = Match::config(&[
            (Team::Radiant, HeroId::LION),
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ]);
        let mut scenario = Match::start(&config, true);
        scenario.cheat(0, Cheat::AllVision { on: false });
        scenario.place(0, ARENA);
        scenario.place(1, ARENA + Vec2::from_ints(200, 0));
        scenario.place(2, ARENA + Vec2::from_ints(350, 30));
        let force = scenario.give(0, "item_force_staff");
        let mango = scenario.give(0, "item_enchanted_mango");
        let shadow_blade = scenario.give(1, "item_invis_sword");
        scenario.use_item(1, shadow_blade, Target::None);
        scenario.advance(24);
        let visible = |hero| {
            scenario.views[2]
                .units
                .iter()
                .any(|unit| unit.hero == Some(hero))
        };
        assert!(visible(HeroId::LION), "setup: Sven sees the caster");
        assert!(!visible(HeroId::AXE), "setup: Sven does not see Axe");

        scenario.cheat(
            1,
            Cheat::SetPools {
                health: 100,
                mana: 25,
            },
        );
        let target = scenario.target(0, 1);
        scenario.use_item(0, mango, target);
        scenario.use_item(0, force, target);
        scenario.advance(20);
        let destinations = |events: &[EventKind]| {
            events
                .iter()
                .filter_map(|event| match event {
                    EventKind::ItemUsed {
                        item, at, target, ..
                    } if *item == force || *item == mango => Some((*item, *at, *target)),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let expected = [(mango, None, None), (force, None, None)];
        assert_eq!(
            destinations(&scenario.events[2]),
            expected,
            "live Dire stream"
        );

        let mut projector = bota_replay::project::TeamProjector::new(Team::Dire);
        let _ = projector.project_msg(&ServerMsg::MatchStart {
            info: scenario.info.clone(),
        });
        let mut reader = FrameReader::new();
        let mut replay = Vec::new();
        for record in scenario.game.take_records() {
            reader.push(&encode_frame_to_vec(&record).expect("encode replay frame"));
            let decoded: ReplayRecord = reader
                .next_message()
                .expect("valid frame")
                .expect("complete record");
            if let ReplayRecord::Msg(message) = decoded
                && let Some(ServerMsg::Events { events, .. }) = projector.project_msg(&message)
            {
                replay.extend(destinations(&events));
            }
        }
        assert_eq!(
            replay, expected,
            "Dire replay identifies neither invisible item target nor its position"
        );
    }
}

mod shard_07 {
    use super::common;

    use bota_core::{DOTA_ID, item_by_key};
    use bota_proto::{
        Cheat, EntityId, EventKind, HeroId, ItemId, ItemSlot, Order, OutgoingOrder, RejectReason,
        ReplayRecord, ServerMsg, Target, Team, UnitView, Vec2, WorldView,
    };
    use bota_server::{game::Entity, game::OrderDelay, local::LocalMatch};

    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    struct Scenario {
        game: LocalMatch,
        views: Vec<WorldView>,
        events: Vec<Vec<(u32, EventKind)>>,
    }

    impl Scenario {
        fn start(heroes: &[(Team, HeroId)], recorded: bool) -> Self {
            let teams: Vec<_> = heroes.iter().map(|&(team, _)| team).collect();
            let mut config = common::match_config(DOTA_ID, &teams);
            config.immortal_heroes = false;
            for (pick, &(_, hero)) in config.picks.iter_mut().zip(heroes) {
                pick.hero = hero;
            }
            let delays = vec![OrderDelay::NONE; heroes.len()];
            let (game, streams) = if recorded {
                LocalMatch::new_recorded(&config, &delays)
            } else {
                LocalMatch::new(&config, &delays)
            }
            .expect("match starts");
            let mut scenario = Self {
                game,
                views: vec![WorldView::default(); heroes.len()],
                events: vec![Vec::new(); heroes.len()],
            };
            scenario.record(streams);
            scenario.cheat(0, Cheat::CreepSpawning { on: false });
            scenario
        }

        fn record(&mut self, streams: Vec<Vec<ServerMsg>>) {
            for (seat, stream) in streams.into_iter().enumerate() {
                for message in stream {
                    match message {
                        ServerMsg::Snapshot { view } => self.views[seat] = view,
                        ServerMsg::Events { tick, events } => {
                            self.events[seat].extend(events.into_iter().map(|event| (tick, event)));
                        }
                        _ => {}
                    }
                }
            }
        }

        fn submit(
            &mut self,
            seat: usize,
            unit: Option<EntityId>,
            order: Order,
        ) -> Option<RejectReason> {
            let tick = self.game.tick();
            let outgoing = [OutgoingOrder {
                seq: tick,
                seen: tick,
                unit,
                order,
                queue: false,
            }];
            let mut orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
            orders[seat] = &outgoing;
            let streams = self.game.step(&orders).expect("order steps the match");
            let rejection = streams[seat].iter().find_map(|message| match message {
                ServerMsg::OrderRejected { reason, .. } => Some(*reason),
                _ => None,
            });
            self.record(streams);
            rejection
        }

        fn order(&mut self, seat: usize, order: Order) {
            assert_eq!(
                self.submit(seat, None, order),
                None,
                "setup order {order:?}"
            );
        }

        fn cheat(&mut self, seat: usize, cheat: Cheat) {
            self.order(seat, Order::Cheat { cheat });
        }

        fn place(&mut self, seat: usize, at: Vec2) {
            self.cheat(seat, Cheat::Teleport { at });
        }

        fn entity(&self, seat: usize) -> Entity {
            self.game.hero_of(seat).expect("seated hero")
        }

        fn handle(&self, viewer: usize, entity: Entity) -> EntityId {
            self.game
                .handle_of(viewer, entity)
                .expect("visible entity handle")
        }

        fn hero(&self, seat: usize) -> &UnitView {
            self.views[seat]
                .unit(self.handle(seat, self.entity(seat)))
                .expect("own hero in view")
        }

        fn give(&mut self, seat: usize, key: &str) -> ItemSlot {
            let item = item_by_key(key).expect("catalogued item");
            self.cheat(seat, Cheat::Item { item });
            self.item_slot(seat, item)
        }

        fn item_slot(&self, seat: usize, id: ItemId) -> ItemSlot {
            let index = self
                .hero(seat)
                .items
                .iter()
                .position(|stack| stack.is_some_and(|item| item.id == id))
                .unwrap_or_else(|| panic!("setup: item {id:?} exists in inventory"));
            ItemSlot(index as u8)
        }
    }

    #[test]
    fn glimmer_replay_pov_withholds_cast_from_a_caster_outside_vision() {
        let mut game = Scenario::start(
            &[
                (Team::Radiant, HeroId::MIRANA),
                (Team::Radiant, HeroId::SVEN),
                (Team::Dire, HeroId::AXE),
            ],
            true,
        );
        game.place(2, ARENA);
        game.place(1, ARENA + Vec2::from_ints(650, 0));
        game.place(0, ARENA + Vec2::from_ints(1080, 0));
        game.cheat(0, Cheat::TimeOfDay { night: true });
        let item = item_by_key("item_glimmer_cape").expect("Glimmer item");
        let slot = game.give(0, "item_glimmer_cape");
        let is_visible = |game: &Scenario, seat| {
            game.game
                .handle_of(2, game.entity(seat))
                .is_some_and(|id| game.views[2].unit(id).is_some())
        };
        assert!(!is_visible(&game, 0), "setup: Dire cannot see Mirana");
        assert!(is_visible(&game, 1), "setup: Dire can see Sven");
        let target = game.hero(1).id;
        game.events[2].clear();
        game.order(
            0,
            Order::Use {
                slot,
                target: Target::Unit(target),
            },
        );
        let item_use = |events: &[EventKind]| {
            events.iter().any(|event| {
                matches!(event,
                    EventKind::ItemUsed { item: used, .. } if *used == item
                )
            })
        };
        assert!(
            !game.events[2]
                .iter()
                .any(|(_, event)| item_use(std::slice::from_ref(event))),
            "setup: live Dire receives no Glimmer cast"
        );

        let directory =
            std::env::temp_dir().join(format!("bota-shard-07-glimmer-{}", std::process::id()));
        std::fs::create_dir(&directory).expect("create private replay test directory");
        let path = directory.join("glimmer.brp");
        let mut writer =
            bota_replay::writer::ReplayWriter::create(&path, None).expect("open replay writer");
        for record in game.game.take_records() {
            if !matches!(record, ReplayRecord::Header(_)) {
                writer.record(&record);
            }
        }
        assert!(!writer.finish(), "setup: the recorded replay is complete");
        let records = common::replay_records(&path);
        std::fs::remove_file(&path).expect("remove test replay");
        std::fs::remove_dir(&directory).expect("remove empty replay directory");

        let mut projector = bota_replay::project::TeamProjector::new(Team::Dire);
        let mut recorded_use = false;
        let mut projected_uses = Vec::new();
        for record in records {
            if let ReplayRecord::Msg(message) = record {
                if let ServerMsg::Events { ref events, .. } = message {
                    recorded_use |= item_use(events);
                }
                if let Some(ServerMsg::Events { events, .. }) = projector.project_msg(&message) {
                    projected_uses.extend(
                        events
                            .into_iter()
                            .filter(|event| item_use(std::slice::from_ref(event))),
                    );
                }
            }
        }
        assert!(recorded_use, "setup: full tape includes the Glimmer cast");
        assert!(
            projected_uses.is_empty(),
            "Dire replay must omit Glimmer casts from an unseen Mirana; it disclosed {projected_uses:?}"
        );
    }
}

mod shard_08 {
    use super::common;

    use bota_core::{DOTA_ID, item_by_key, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, HeroId, ItemId, ItemSlot,
        Order, OutgoingOrder, RejectReason, ServerMsg, SlotId, Target, Team, UnitView, Vec2,
        WorldView,
    };
    use bota_server::{game::Entity, game::OrderDelay, local::LocalMatch};

    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    struct Match {
        game: LocalMatch,
        views: Vec<WorldView>,
        events: Vec<Vec<EventKind>>,
    }

    impl Match {
        fn new(picks: &[(Team, HeroId)], all_vision: bool) -> Self {
            let teams: Vec<_> = picks.iter().map(|&(team, _)| team).collect();
            let mut config = common::match_config(DOTA_ID, &teams);
            config.immortal_heroes = false;
            config.neutral_items = true;
            config.immortal_structures = false;
            for (pick, &(_, hero)) in config.picks.iter_mut().zip(picks) {
                pick.hero = hero;
            }
            let (game, opening) = LocalMatch::new(&config, &vec![OrderDelay::NONE; picks.len()])
                .expect("match starts");
            let mut scenario = Self {
                game,
                views: vec![WorldView::default(); picks.len()],
                events: vec![Vec::new(); picks.len()],
            };
            scenario.record(opening);
            scenario.cheat(0, Cheat::CreepSpawning { on: false });
            if all_vision {
                scenario.cheat(0, Cheat::AllVision { on: true });
            }
            scenario
        }

        fn record(&mut self, streams: Vec<Vec<ServerMsg>>) {
            for (seat, stream) in streams.into_iter().enumerate() {
                for message in stream {
                    match message {
                        ServerMsg::Snapshot { view } => self.views[seat] = view,
                        ServerMsg::Events { events, .. } => self.events[seat].extend(events),
                        _ => {}
                    }
                }
            }
        }

        fn submit_as(
            &mut self,
            seat: usize,
            unit: Option<EntityId>,
            order: Order,
        ) -> Option<RejectReason> {
            let tick = self.game.tick();
            let submitted = [OutgoingOrder {
                seq: tick,
                seen: tick,
                unit,
                order,
                queue: false,
            }];
            let mut orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
            orders[seat] = &submitted;
            let streams = self.game.step(&orders).expect("order steps the match");
            let rejection = streams[seat].iter().find_map(|message| match message {
                ServerMsg::OrderRejected { reason, .. } => Some(*reason),
                _ => None,
            });
            self.record(streams);
            rejection
        }

        fn order(&mut self, seat: usize, order: Order) {
            let rejection = self.submit_as(seat, None, order);
            assert_eq!(rejection, None, "setup: seat {seat} order {order:?}");
        }

        fn advance(&mut self, ticks: u32) {
            let orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
            for _ in 0..ticks {
                let streams = self.game.step(&orders).expect("idle tick");
                self.record(streams);
            }
        }

        fn cheat(&mut self, seat: usize, cheat: Cheat) {
            self.order(seat, Order::Cheat { cheat });
        }

        fn place(&mut self, seat: usize, at: Vec2) {
            self.cheat(seat, Cheat::Teleport { at });
            self.order(
                seat,
                Order::Move {
                    target: Target::None,
                },
            );
        }

        fn level(&mut self, seat: usize) {
            self.cheat(seat, Cheat::Levels { count: 17 });
            self.cheat(seat, Cheat::MaxAbilities);
            self.cheat(seat, Cheat::Refresh);
        }

        fn hero_entity(&self, seat: usize) -> Entity {
            self.game.hero_of(seat).expect("seat hero")
        }

        fn handle(&self, viewer: usize, target: Entity) -> EntityId {
            self.game.handle_of(viewer, target).expect("target handle")
        }

        fn hero(&self, seat: usize) -> &UnitView {
            let handle = self.handle(seat, self.hero_entity(seat));
            self.views[seat].unit(handle).expect("hero in own view")
        }

        fn ability_slot(&self, seat: usize, ability: AbilityId) -> AbilitySlot {
            let slot = self
                .hero(seat)
                .abilities
                .iter()
                .position(|entry| entry.id == ability)
                .unwrap_or_else(|| panic!("setup: {ability:?} is absent from seat {seat}'s HUD"));
            AbilitySlot(u8::try_from(slot).expect("ability slot fits"))
        }

        fn cast(&mut self, seat: usize, ability: AbilityId, target: Target) {
            self.order(
                seat,
                Order::Cast {
                    slot: self.ability_slot(seat, ability),
                    target,
                },
            );
        }

        fn give(&mut self, seat: usize, key: &str) -> ItemId {
            let item = item_by_key(key).expect("catalogued item");
            self.cheat(seat, Cheat::Item { item });
            item
        }

        fn item_slot(&self, seat: usize, item: ItemId) -> ItemSlot {
            let slot = self
                .hero(seat)
                .items
                .iter()
                .position(|entry| entry.is_some_and(|entry| entry.id == item))
                .expect("item in inventory");
            ItemSlot(u8::try_from(slot).expect("inventory slot fits"))
        }

        fn use_item(&mut self, seat: usize, item: ItemId, target: Target) {
            self.order(
                seat,
                Order::Use {
                    slot: self.item_slot(seat, item),
                    target,
                },
            );
        }

        fn effect(&self, seat: usize, effect: EffectId) -> bool {
            self.hero(seat)
                .effects
                .iter()
                .any(|entry| entry.id == effect)
        }
    }

    #[test]
    fn monkey_king_tree_dance_limits_daytime_vision_while_perched() {
        let mut scenario = Match::new(
            &[
                (Team::Radiant, HeroId::MONKEY_KING),
                (Team::Dire, HeroId::AXE),
            ],
            false,
        );
        scenario.level(0);
        scenario.place(0, ARENA);
        scenario.cheat(0, Cheat::TimeOfDay { night: false });
        let branch = scenario.give(0, "item_branches");
        scenario.use_item(0, branch, Target::Pos(ARENA + Vec2::from_ints(120, 0)));
        let tree = *scenario.views[0]
            .planted_trees
            .first()
            .expect("setup: Monkey King planted a tree");
        scenario.cast(0, AbilityId::TREE_DANCE, Target::Pos(tree));
        scenario.advance(32);
        assert!(
            scenario.effect(0, EffectId::TREE_DANCE_PERCH),
            "setup: Monkey King perched on the planted tree"
        );
        assert_eq!(
            scenario
                .hero(0)
                .vision_radius
                .map(bota_proto::Fixed::to_int),
            Some(700),
            "Tree Dance must limit Monkey King's own unobstructed daytime vision to 700"
        );
    }

    #[test]
    #[rustfmt::skip]
    fn monkey_king_mischief_reveal_matches_the_live_view_in_the_team_replay() {
        use bota_proto::{FrameReader, ReplayRecord, encode_frame_to_vec};
        use bota_replay::project::TeamProjector;

        let mut config = common::match_config(DOTA_ID, &[Team::Radiant, Team::Dire]);
        config.picks[0].hero = HeroId::MONKEY_KING;
        config.picks[1].hero = HeroId::AXE;
        let (game, opening) =
            LocalMatch::new_recorded(&config, &[OrderDelay::NONE; 2]).expect("recorded match starts");
        let match_start = opening[1]
            .iter()
            .find(|message| matches!(message, ServerMsg::MatchStart { .. }))
            .expect("initial MatchStart")
            .clone();
        let mut scenario = Match {
            game,
            views: vec![WorldView::default(); 2],
            events: vec![Vec::new(); 2],
        };
        scenario.record(opening);
        scenario.cheat(0, Cheat::CreepSpawning { on: false });
        scenario.place(0, ARENA);
        scenario.place(1, ARENA + Vec2::from_ints(160, 0));
        scenario.cast(0, AbilityId::MISCHIEF, Target::None);
        assert!(
            scenario.effect(0, EffectId::MISCHIEF_TRANSFORM),
            "setup: Monkey King remains transformed"
        );
        let hero = scenario.handle(1, scenario.hero_entity(0));
        assert_eq!(
            scenario.views[1].unit(hero).and_then(|unit| unit.hero),
            Some(HeroId::MONKEY_KING),
            "setup: nearby Axe detects the transformation in the live team view"
        );

        let mut projector = TeamProjector::new(Team::Dire);
        let _ = projector.project_msg(&match_start);
        let mut reader = FrameReader::new();
        let mut replay_view = None;
        for record in scenario.game.take_records() {
            reader.push(&encode_frame_to_vec(&record).expect("encoded BRP record"));
            let record: ReplayRecord = reader
                .next_message()
                .expect("decode BRP frame")
                .expect("complete BRP record");
            if let ReplayRecord::Msg(message) = record
                && let Some(ServerMsg::Snapshot { view }) = projector.project_msg(&message)
            {
                replay_view = Some(view);
            }
        }
        let replay_view = replay_view.expect("recording contains a projected snapshot");
        assert_eq!(replay_view.tick, scenario.views[1].tick);
        let projected_hero = replay_view
            .player(SlotId(0))
            .and_then(|player| player.unit)
            .and_then(|unit| replay_view.unit(unit))
            .and_then(|unit| unit.hero);
        assert_eq!(
            projected_hero,
            Some(HeroId::MONKEY_KING),
            "the same nearby Axe must detect Monkey King in both the live view and team replay"
        );
    }

    #[test]
    fn hurricane_pike_keeps_its_attack_target_visible_after_pushing_them_into_fog() {
        let mut scenario = Match::new(
            &[
                (Team::Radiant, HeroId::DROW_RANGER),
                (Team::Dire, HeroId::AXE),
            ],
            false,
        );
        scenario.cheat(0, Cheat::SetGameTime { seconds: 310 });
        scenario.place(0, ARENA);
        scenario.place(1, ARENA + Vec2::from_ints(220, 0));
        scenario.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 1);
        let pike = scenario.give(0, "item_hurricane_pike");
        let axe = scenario.hero_entity(1);
        let axe_handle = scenario.handle(0, axe);
        assert!(
            scenario.views[0].unit(axe_handle).is_some(),
            "setup: Drow sees Axe before Pike"
        );
        scenario.use_item(0, pike, Target::Unit(axe_handle));
        scenario.advance(22);
        assert!(
            scenario.effect(0, EffectId::HURRICANE_PIKE_RANGE),
            "setup: Hurricane Pike's target-specific attack buff is active"
        );
        let distance = scenario.hero(0).pos.distance_squared(scenario.hero(1).pos);
        let night_sight = i64::from(rules::units(800).raw);
        assert!(
            distance > night_sight * night_sight,
            "setup: both pushes took Axe beyond night sight"
        );
        assert!(
            scenario.views[0].unit(axe_handle).is_some(),
            "Hurricane Pike must give Drow vision of Axe while her target-specific attacks are available"
        );
    }
}

mod shard_09 {
    use super::common;

    use bota_core::rules;
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, HeroId, Order, OutgoingOrder,
        ReplayRecord, ServerMsg, Target, Team, UnitView, Vec2, WorldView,
    };
    use bota_replay::project::TeamProjector;
    use bota_server::{game::OrderDelay, local::LocalMatch};

    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    struct Match {
        game: LocalMatch,
        views: Vec<WorldView>,
        facts: Vec<Vec<EventKind>>,
    }

    impl Match {
        fn start(
            picks: &[(Team, HeroId)],
            seed: u8,
            neutral_items: bool,
            replay: Option<&mut TeamProjector>,
        ) -> Self {
            let teams: Vec<_> = picks.iter().map(|&(team, _)| team).collect();
            let mut config = common::match_config(bota_core::DOTA_ID, &teams);
            config.immortal_heroes = false;
            config.master_key = [seed; 32];
            config.neutral_items = neutral_items;
            for (pick, &(_, hero)) in config.picks.iter_mut().zip(picks) {
                pick.hero = hero;
            }
            let delays = vec![OrderDelay::NONE; picks.len()];
            let (game, streams) = if replay.is_some() {
                LocalMatch::new_recorded(&config, &delays)
            } else {
                LocalMatch::new(&config, &delays)
            }
            .expect("match starts");
            if let Some(projector) = replay {
                let start = streams[0]
                    .iter()
                    .find(|message| matches!(message, ServerMsg::MatchStart { .. }))
                    .expect("opening MatchStart");
                projector.project_msg(start).expect("projected MatchStart");
            }
            let mut fixture = Self {
                game,
                views: Vec::new(),
                facts: vec![Vec::new(); picks.len()],
            };
            fixture.read_streams(streams);
            fixture.cheat(0, Cheat::CreepSpawning { on: false });
            for seat in 0..picks.len() {
                fixture.cheat(
                    seat,
                    Cheat::Teleport {
                        at: ARENA + Vec2::from_ints(170 * seat as i32, 0),
                    },
                );
            }
            fixture.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
            fixture
        }

        fn read_streams(&mut self, streams: Vec<Vec<ServerMsg>>) {
            self.views.clear();
            for (seat, stream) in streams.into_iter().enumerate() {
                let mut snapshot = None;
                for message in stream {
                    match message {
                        ServerMsg::Snapshot { view } => snapshot = Some(view),
                        ServerMsg::Events { events, .. } => self.facts[seat].extend(events),
                        ServerMsg::OrderRejected { reason, .. } => {
                            panic!("fixture order for seat {seat} rejected: {reason:?}")
                        }
                        _ => {}
                    }
                }
                self.views.push(snapshot.expect("snapshot in seat stream"));
            }
        }

        fn order(&mut self, seat: usize, unit: Option<EntityId>, order: Order) {
            let tick = self.game.tick();
            let outgoing = [OutgoingOrder {
                seq: tick,
                seen: tick,
                unit,
                order,
                queue: false,
            }];
            let mut orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
            orders[seat] = &outgoing;
            let streams = self.game.step(&orders).expect("order step succeeds");
            self.read_streams(streams);
        }

        fn cheat(&mut self, seat: usize, cheat: Cheat) {
            self.order(seat, None, Order::Cheat { cheat });
        }

        fn advance(&mut self, ticks: u32) {
            let orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
            for _ in 0..ticks {
                let streams = self.game.step(&orders).expect("empty step succeeds");
                self.read_streams(streams);
            }
        }

        fn hero(&self, seat: usize) -> &UnitView {
            let entity = self.game.hero_of(seat).expect("hero on seat");
            let id = self.game.handle_of(seat, entity).expect("own hero handle");
            self.views[seat].unit(id).expect("own hero in snapshot")
        }

        fn target(&self, viewer: usize, seat: usize) -> Target {
            let entity = self.game.hero_of(seat).expect("hero on seat");
            Target::Unit(self.game.handle_of(viewer, entity).expect("target visible"))
        }

        fn cast(
            &mut self,
            seat: usize,
            unit: Option<EntityId>,
            ability: AbilityId,
            target: Target,
        ) {
            let body = unit.map_or_else(
                || self.hero(seat),
                |id| self.views[seat].unit(id).expect("controlled unit visible"),
            );
            let slot = body
                .abilities
                .iter()
                .position(|entry| entry.id == ability)
                .expect("ability slot exists");
            self.order(
                seat,
                unit,
                Order::Cast {
                    slot: AbilitySlot(slot as u8),
                    target,
                },
            );
        }

        fn effect_left(&self, seat: usize, effect: EffectId) -> Option<u32> {
            self.hero(seat)
                .effects
                .iter()
                .find(|entry| entry.id == effect)
                .and_then(|entry| entry.ticks_left)
        }
    }

    #[test]
    fn phantom_lancer_doppelganger_hides_its_users_body_from_enemy_views() {
        let mut replay = TeamProjector::new(Team::Dire);
        let mut game = Match::start(
            &[
                (Team::Radiant, HeroId::PHANTOM_LANCER),
                (Team::Dire, HeroId::AXE),
            ],
            3,
            false,
            Some(&mut replay),
        );
        game.cheat(0, Cheat::Levels { count: 6 });
        game.cheat(0, Cheat::MaxAbilities);
        let Target::Unit(real) = game.target(1, 0) else {
            unreachable!()
        };
        assert!(
            game.views[1].unit(real).is_some(),
            "fixture: Axe sees the real Lancer before cast"
        );
        let replay_shows_lancer = |game: &mut Match, projector: &mut TeamProjector| {
            let mut last = None;
            for record in game.game.take_records() {
                if let ReplayRecord::Msg(message) = record
                    && let Some(ServerMsg::Snapshot { view }) = projector.project_msg(&message)
                {
                    last = Some(view);
                }
            }
            last.expect("recorded team snapshot")
                .units
                .iter()
                .any(|unit| unit.team == Team::Radiant && unit.hero == Some(HeroId::PHANTOM_LANCER))
        };
        assert!(
            replay_shows_lancer(&mut game, &mut replay),
            "fixture: Dire replay also sees the real Lancer before cast"
        );
        game.cast(
            0,
            None,
            AbilityId::DOPPELGANGER,
            Target::Pos(game.hero(0).pos),
        );
        for _ in 0..18 {
            if game.effect_left(0, EffectId::DOPPELGANGER_PHASE).is_some() {
                break;
            }
            game.advance(1);
        }
        assert!(
            game.effect_left(0, EffectId::DOPPELGANGER_PHASE).is_some(),
            "fixture: in the one-second vanish window"
        );

        let live_seen = game.views[1].unit(real).is_some();
        let replay_seen = replay_shows_lancer(&mut game, &mut replay);
        assert!(
            !live_seen && !replay_seen,
            "Doppelganger must hide the vanished body from the enemy: live={live_seen}, replay={replay_seen}"
        );
    }
}

mod shard_12 {
    use super::common;

    use bota_core::{DOTA_ID, NeutralAbility, NeutralKind, item_by_key};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, Fixed, HeroId, ItemId,
        ItemSlot, Order, OutgoingOrder, ReplayHeader, ReplayRecord, ServerMsg, StatusFlags, Target,
        Team, UnitKind, UnitView, Vec2, WorldView,
    };
    use bota_server::{game::Entity, game::MatchConfig, game::OrderDelay, local::LocalMatch};

    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    struct Match {
        game: LocalMatch,
        views: Vec<WorldView>,
        events: Vec<Vec<EventKind>>,
        info: bota_proto::MatchInfo,
    }

    impl Match {
        fn new(heroes: &[(Team, HeroId)]) -> Self {
            Self::start(&Self::config(heroes), false)
        }

        fn config(heroes: &[(Team, HeroId)]) -> MatchConfig {
            let teams: Vec<_> = heroes.iter().map(|&(team, _)| team).collect();
            let mut config = common::match_config(DOTA_ID, &teams);
            config.immortal_heroes = false;
            for (pick, &(_, hero)) in config.picks.iter_mut().zip(heroes) {
                pick.hero = hero;
            }
            config
        }

        fn start(config: &MatchConfig, recorded: bool) -> Self {
            let seat_count = config.picks.len();
            let delays = vec![OrderDelay::NONE; seat_count];
            let (game, streams) = if recorded {
                LocalMatch::new_recorded(config, &delays)
            } else {
                LocalMatch::new(config, &delays)
            }
            .expect("match starts");
            let mut scenario = Self {
                game,
                views: vec![WorldView::default(); seat_count],
                events: vec![Vec::new(); seat_count],
                info: config.info(),
            };
            scenario.record(streams);
            scenario.cheat(0, Cheat::CreepSpawning { on: false });
            scenario.cheat(0, Cheat::AllVision { on: true });
            scenario
        }

        fn record(&mut self, streams: Vec<Vec<ServerMsg>>) {
            for (seat, stream) in streams.into_iter().enumerate() {
                for message in stream {
                    match message {
                        ServerMsg::Snapshot { view } => self.views[seat] = view,
                        ServerMsg::Events { events, .. } => self.events[seat].extend(events),
                        _ => {}
                    }
                }
            }
        }

        fn order(&mut self, seat: usize, order: Order) {
            self.order_unit(seat, None, order);
        }

        fn order_unit(&mut self, seat: usize, unit: Option<EntityId>, order: Order) {
            let rejection = self.submit(seat, unit, order);
            assert!(
                rejection.is_none(),
                "setup: seat {seat} order rejected: {rejection:?}"
            );
        }

        fn submit(
            &mut self,
            seat: usize,
            unit: Option<EntityId>,
            order: Order,
        ) -> Option<bota_proto::RejectReason> {
            let tick = self.game.tick();
            let submitted = [OutgoingOrder {
                seq: tick,
                seen: tick,
                unit,
                order,
                queue: false,
            }];
            let mut orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
            orders[seat] = &submitted;
            let streams = self.game.step(&orders).expect("order steps the match");
            let rejection = streams[seat].iter().find_map(|message| match message {
                ServerMsg::OrderRejected { reason, .. } => Some(*reason),
                _ => None,
            });
            self.record(streams);
            rejection
        }

        fn advance(&mut self, ticks: u32) {
            let orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
            for _ in 0..ticks {
                let streams = self.game.step(&orders).expect("idle tick");
                self.record(streams);
            }
        }

        fn cheat(&mut self, seat: usize, cheat: Cheat) {
            self.order(seat, Order::Cheat { cheat });
        }

        fn place(&mut self, seat: usize, at: Vec2) {
            self.cheat(seat, Cheat::Teleport { at });
            self.order(
                seat,
                Order::Move {
                    target: Target::None,
                },
            );
        }

        fn level(&mut self, seat: usize) {
            self.cheat(seat, Cheat::Levels { count: 17 });
            self.cheat(seat, Cheat::MaxAbilities);
            self.cheat(seat, Cheat::Refresh);
        }

        fn entity(&self, seat: usize) -> Entity {
            self.game.hero_of(seat).expect("seat has a hero")
        }

        fn handle(&self, viewer: usize, target: Entity) -> EntityId {
            self.game
                .handle_of(viewer, target)
                .expect("viewer has a target handle")
        }

        fn target(&self, viewer: usize, seat: usize) -> Target {
            Target::Unit(self.handle(viewer, self.entity(seat)))
        }

        fn hero(&self, seat: usize) -> &UnitView {
            let id = self.handle(seat, self.entity(seat));
            self.views[seat].unit(id).expect("hero in own view")
        }

        fn cast(&mut self, seat: usize, ability: AbilityId, target: Target) {
            let slot = self
                .hero(seat)
                .abilities
                .iter()
                .position(|entry| entry.id == ability)
                .unwrap_or_else(|| panic!("setup: {ability:?} is not in the seat {seat} HUD"));
            self.order(
                seat,
                Order::Cast {
                    slot: AbilitySlot(u8::try_from(slot).expect("HUD slot")),
                    target,
                },
            );
        }

        fn give(&mut self, seat: usize, key: &str) -> ItemId {
            let item = item_by_key(key).expect("catalogued item");
            self.cheat(seat, Cheat::Item { item });
            item
        }

        fn use_item(&mut self, seat: usize, item: ItemId, target: Target) {
            let slot = self
                .hero(seat)
                .items
                .iter()
                .position(|entry| entry.is_some_and(|entry| entry.id == item))
                .expect("item in inventory");
            self.order(
                seat,
                Order::Use {
                    slot: ItemSlot(u8::try_from(slot).expect("inventory slot")),
                    target,
                },
            );
        }
    }

    fn east(distance: i32) -> Vec2 {
        ARENA + Vec2::from_ints(distance, 0)
    }

    fn capture_neutral(game: &mut Match, kind: NeutralKind, at: Vec2) -> Entity {
        let dominator = game.give(0, "item_helm_of_the_dominator");
        let creep = game.game.world_mut().spawn_neutral(kind, at, u8::MAX, 0);
        game.advance(2);
        let id = game.game.handle_of(0, creep).unwrap_or_else(|| {
            panic!(
                "setup: {kind:?} view missing at {at:?}, caster at {:?}, alive {}",
                game.hero(0).pos,
                game.game.world().alive(creep)
            )
        });
        game.use_item(0, dominator, Target::Unit(id));
        game.advance(6);
        assert_eq!(
            game.views[0]
                .unit(id)
                .expect("controlled neutral in view")
                .team,
            Team::Radiant,
            "setup: Helm of the Dominator captured {kind:?}"
        );
        creep
    }

    fn cast_neutral(game: &mut Match, creep: Entity, ability: NeutralAbility, target: Target) {
        let unit = game.handle(0, creep);
        let slot = game.views[0]
            .unit(unit)
            .expect("controlled neutral in view")
            .abilities
            .iter()
            .position(|entry| entry.id == ability.id())
            .expect("neutral ability in view");
        let rejection = game.submit(
            0,
            Some(unit),
            Order::Cast {
                slot: AbilitySlot(u8::try_from(slot).expect("neutral ability slot")),
                target,
            },
        );
        assert_eq!(
            rejection, None,
            "{ability:?} must accept the controlled creep's order aimed at {target:?}"
        );
    }

    #[test]
    fn charge_of_darkness_target_indicator_is_visible_only_to_the_casting_side() {
        let config = Match::config(&[
            (Team::Radiant, HeroId::SPIRIT_BREAKER),
            (Team::Dire, HeroId::AXE),
        ]);
        let mut game = Match::start(&config, true);
        game.cheat(0, Cheat::AllVision { on: false });
        game.level(0);
        game.place(0, ARENA);
        game.place(1, east(600));
        game.cast(0, AbilityId::CHARGE_OF_DARKNESS, game.target(0, 1));
        game.advance(14);

        let has_marker = |view: &WorldView| {
            view.units.iter().any(|unit| {
                unit.hero == Some(HeroId::AXE)
                    && unit
                        .effects
                        .iter()
                        .any(|it| it.id == EffectId::CHARGE_OF_DARKNESS_TARGET)
            })
        };
        assert!(
            has_marker(&game.views[0]),
            "setup: Radiant sees Charge of Darkness target indicator"
        );

        let path = std::env::temp_dir().join(format!(
            "bota-shard-12-charge-marker-{}.brp",
            std::process::id()
        ));
        let mut writer = bota_replay::writer::ReplayWriter::create(&path, None)
            .expect("setup: create temporary BRP");
        writer.record(&ReplayRecord::Header(ReplayHeader::new(
            bota_core::WIRE_FINGERPRINT,
        )));
        writer.record(&ReplayRecord::Msg(ServerMsg::MatchStart {
            info: game.info.clone(),
        }));
        for record in game.game.take_records() {
            writer.record(&record);
        }
        let truncated = writer.finish();
        let records = common::replay_records(&path);
        std::fs::remove_file(&path).expect("remove temporary BRP");
        assert!(!truncated, "setup: replay writer kept all records");
        assert!(
            records.iter().any(|record| matches!(
                record, ReplayRecord::Msg(ServerMsg::Snapshot { view }) if has_marker(view)
            )),
            "setup: full replay has the Charge of Darkness indicator"
        );

        let mut projector = bota_replay::project::TeamProjector::new(Team::Dire);
        let projected_marker = records
            .iter()
            .filter_map(|record| match record {
                ReplayRecord::Msg(message) => projector.project_msg(message),
                _ => None,
            })
            .any(|message| matches!(message, ServerMsg::Snapshot { view } if has_marker(&view)));

        assert_eq!(
            (has_marker(&game.views[1]), projected_marker),
            (false, false),
            "The enemy's live HUD and team replay must withhold the caster-side Charge of Darkness indicator"
        );
    }

    #[test]
    fn radigull_eggs_keep_their_reveal_delay_in_snapshots() {
        let mut game = Match::new(&[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SVEN)]);
        game.cheat(0, Cheat::AllVision { on: false });
        game.place(0, ARENA);
        game.place(1, east(550));
        let creep = capture_neutral(&mut game, NeutralKind::Radigull, east(250));
        let id = game.handle(0, creep);

        cast_neutral(
            &mut game,
            creep,
            NeutralAbility::Eggstremism,
            Target::Pos(east(600)),
        );
        for _ in 0..30 {
            if game.events[0].iter().any(|event| matches!(event,
                EventKind::AbilityCast { caster, ability } if *caster == id && *ability == NeutralAbility::Eggstremism.id()
            )) {
                break;
            }
            game.advance(1);
        }
        let egg_count = |view: &WorldView| {
            view.units
                .iter()
                .filter(|unit| {
                    unit.team == Team::Radiant
                        && unit.kind == UnitKind::WardCombat
                        && unit.pos.within(east(500), Fixed::from_int(280))
                })
                .count()
        };
        assert_eq!(
            game.game
                .world()
                .timed_summons
                .iter()
                .filter(|summon| summon.owner == creep
                    && summon.ability == NeutralAbility::Eggstremism.id())
                .count(),
            2,
            "setup: controlled Radigull spawned the eggs"
        );
        let before_reveal = (egg_count(&game.views[0]), egg_count(&game.views[1]));
        game.advance(12);
        assert_eq!(
            (egg_count(&game.views[0]), egg_count(&game.views[1])),
            (2, 2),
            "setup: both sides see the eggs after the 0.3s reveal delay"
        );

        assert_eq!(
            before_reveal,
            (0, 0),
            "Eggstremism eggs must remain suppressed from snapshots for the initial 0.3s reveal delay"
        );
    }

    #[test]
    fn rod_of_atos_cripple_reveals_an_enemy_who_fades_with_shadow_amulet() {
        let mut game = Match::new(&[(Team::Radiant, HeroId::LION), (Team::Dire, HeroId::AXE)]);
        game.cheat(0, Cheat::AllVision { on: false });
        game.place(0, ARENA);
        game.place(1, east(250));
        let atos = game.give(0, "item_rod_of_atos");
        let amulet = game.give(1, "item_shadow_amulet");
        let axe = game.handle(0, game.entity(1));
        game.use_item(1, amulet, game.target(1, 1));
        game.use_item(0, atos, Target::Unit(axe));
        game.advance(45);
        assert_ne!(
            game.hero(1).statuses.bits & StatusFlags::ROOTED,
            0,
            "setup: Cripple still roots Axe"
        );
        assert_ne!(
            game.hero(1).statuses.bits & StatusFlags::INVISIBLE,
            0,
            "setup: Axe has faded"
        );

        assert!(
            game.views[0].unit(axe).is_some(),
            "Rod of Atos must reveal the invisible Axe while Cripple remains active"
        );
    }
}

mod shard_14 {
    use super::common;

    use bota_core::DOTA_ID;
    use bota_proto::{
        Cheat, EntityId, EventKind, HeroId, ItemSlot, MatchInfo, Order, OutgoingOrder,
        RejectReason, ReplayHeader, ReplayRecord, ServerMsg, SlotId, Target, Team, UnitKind, Vec2,
        WorldView,
    };
    use bota_server::{game::OrderDelay, local::LocalMatch};

    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    struct Match {
        game: LocalMatch,
        info: MatchInfo,
        views: Vec<WorldView>,
        events: Vec<Vec<EventKind>>,
    }

    impl Match {
        fn start(heroes: &[(Team, HeroId)], recorded: bool) -> Self {
            let teams: Vec<_> = heroes.iter().map(|&(team, _)| team).collect();
            let mut config = common::match_config(DOTA_ID, &teams);
            config.immortal_heroes = false;
            for (pick, &(_, hero)) in config.picks.iter_mut().zip(heroes) {
                pick.hero = hero;
            }
            let delays = vec![OrderDelay::NONE; heroes.len()];
            let (game, streams) = if recorded {
                LocalMatch::new_recorded(&config, &delays)
            } else {
                LocalMatch::new(&config, &delays)
            }
            .expect("match starts");
            let mut scenario = Self {
                game,
                info: config.info(),
                views: vec![WorldView::default(); heroes.len()],
                events: vec![Vec::new(); heroes.len()],
            };
            scenario.record(streams);
            scenario.cheat(0, Cheat::CreepSpawning { on: false });
            scenario.cheat(0, Cheat::AllVision { on: true });
            scenario
        }

        fn record(&mut self, streams: Vec<Vec<ServerMsg>>) {
            for (seat, stream) in streams.into_iter().enumerate() {
                for message in stream {
                    match message {
                        ServerMsg::Snapshot { view } => self.views[seat] = view,
                        ServerMsg::Events { events, .. } => self.events[seat].extend(events),
                        _ => {}
                    }
                }
            }
        }

        fn submit(
            &mut self,
            seat: usize,
            unit: Option<EntityId>,
            order: Order,
        ) -> Option<RejectReason> {
            let tick = self.game.tick();
            let submitted = [OutgoingOrder {
                seq: tick,
                seen: tick,
                unit,
                order,
                queue: false,
            }];
            let mut orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
            orders[seat] = &submitted;
            let streams = self.game.step(&orders).expect("order steps the match");
            let rejection = streams[seat].iter().find_map(|message| match message {
                ServerMsg::OrderRejected { reason, .. } => Some(*reason),
                _ => None,
            });
            self.record(streams);
            rejection
        }

        fn order(&mut self, seat: usize, order: Order) {
            assert_eq!(self.submit(seat, None, order), None, "setup order rejected");
        }

        fn advance(&mut self, ticks: u32) {
            let orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
            for _ in 0..ticks {
                let streams = self.game.step(&orders).expect("idle tick");
                self.record(streams);
            }
        }

        fn cheat(&mut self, seat: usize, cheat: Cheat) {
            self.order(seat, Order::Cheat { cheat });
        }

        fn place(&mut self, seat: usize, at: Vec2) {
            self.cheat(seat, Cheat::Teleport { at });
            self.order(
                seat,
                Order::Move {
                    target: Target::None,
                },
            );
        }

        fn round_trip_replay(&mut self) -> Vec<ReplayRecord> {
            let path = std::env::temp_dir().join(format!(
                "bota-shard-14-town-portal-{}.brp",
                std::process::id()
            ));
            let mut writer =
                bota_replay::writer::ReplayWriter::create(&path, None).expect("create BRP");
            writer.record(&ReplayRecord::Header(ReplayHeader::new(
                bota_core::WIRE_FINGERPRINT,
            )));
            writer.record(&ReplayRecord::Msg(ServerMsg::MatchStart {
                info: self.info.clone(),
            }));
            for record in self.game.take_records() {
                writer.record(&record);
            }
            let truncated = writer.finish();
            let records = common::replay_records(&path);
            std::fs::remove_file(path).expect("remove BRP");
            assert!(!truncated, "setup: replay kept all records");
            records
        }
    }

    fn east(distance: i32) -> Vec2 {
        ARENA + Vec2::from_ints(distance, 0)
    }

    #[test]
    #[rustfmt::skip]
    fn fogged_town_portal_to_public_tower_is_withheld_in_live_and_team_replay() {
        let mut game = Match::start(
            &[
                (Team::Radiant, HeroId::AXE),
                (Team::Dire, HeroId::TROLL_WARLORD),
            ],
            true,
        );
        game.place(1, east(200));
        game.cheat(1, Cheat::Refresh);
        let tower = game.views[1]
            .units
            .iter()
            .filter(|unit| unit.team == Team::Dire && unit.kind == UnitKind::Tower)
            .max_by_key(|unit| unit.pos.distance_squared(ARENA))
            .expect("Dire tower");
        let (target, tower_pos) = (Target::Unit(tower.id), tower.pos);
        game.cheat(0, Cheat::AllVision { on: false });
        assert!(
            !game.game.world().can_see_point(Team::Radiant, tower_pos),
            "setup: the publicly known tower's terrain is fogged"
        );
        game.order(
            1,
            Order::Use {
                slot: ItemSlot::TOWN_PORTAL,
                target,
            },
        );
        game.advance(12);
        let active = |view: &WorldView| view.teleports.iter().any(|tp| tp.slot == SlotId(1));
        let channel = game.views[1]
            .teleports
            .iter()
            .find(|tp| tp.slot == SlotId(1))
            .expect("setup: Troll's Town Portal is channeling");
        assert!(
            !game
                .game
                .world()
                .can_see_point(Team::Radiant, channel.destination),
            "setup: the channel's destination is also fogged"
        );
        let live_has_channel = active(&game.views[0]);
        let canceled = |events: &[EventKind]| {
            events.iter().any(|event| {
                matches!(
                    event,
                    EventKind::Teleported {
                        slot: SlotId(1),
                        landed: false
                    }
                )
            })
        };
        game.order(
            1,
            Order::Move {
                target: Target::None,
            },
        );
        game.advance(2);
        assert!(
            canceled(&game.events[1]),
            "setup: Troll canceled the scroll"
        );
        let live_has_cancel = canceled(&game.events[0]);

        let records = game.round_trip_replay();
        assert!(
            records
                .iter()
                .any(|r| matches!(r, ReplayRecord::Msg(ServerMsg::Snapshot { view }) if active(view))),
            "setup: full replay contains the channel"
        );

        let mut projector = bota_replay::project::TeamProjector::new(Team::Radiant);
        let mut projected_has_channel = false;
        let mut projected_has_cancel = false;
        for record in records {
            if let ReplayRecord::Msg(message) = record {
                match projector.project_msg(&message) {
                    Some(ServerMsg::Snapshot { view }) => projected_has_channel |= active(&view),
                    Some(ServerMsg::Events { events, .. }) => projected_has_cancel |= canceled(&events),
                    _ => {}
                }
            }
        }
        assert_eq!(
            (
                (live_has_channel, live_has_cancel),
                (projected_has_channel, projected_has_cancel)
            ),
            ((false, false), (false, false)),
            "A tower in fog must withhold enemy Town Portal snapshots and cancellation events in both live and team replay",
        );
    }
}

mod shard_15 {
    use super::common;

    use bota_core::{item_by_key, rules};
    use bota_proto::{
        AbilitySlot, Cheat, EffectId, EntityId, EventKind, FrameReader, HeroId, ItemId, ItemSlot,
        ObjectiveKind, ObjectiveSet, Order, OutgoingOrder, Pick, RejectReason, ReplayRecord,
        RulePreset, ServerMsg, SlotId, Target, Team, UnitKind, UnitView, Vec2, WorldView,
        encode_frame_to_vec,
    };
    use bota_server::{game::Entity, game::MatchConfig, game::OrderDelay, local::LocalMatch};

    const HERO_ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    struct ParityHarness {
        game: LocalMatch,
        views: Vec<WorldView>,
        all_facts: Vec<Vec<EventKind>>,
    }

    impl ParityHarness {
        fn start(mut cfg: MatchConfig, picks: &[(Team, HeroId)], all_vision: bool) -> Self {
            cfg.picks = picks
                .iter()
                .enumerate()
                .map(|(idx, &(team, hero))| Pick {
                    slot: SlotId(idx as u8),
                    team,
                    hero,
                })
                .collect();
            let delays = vec![OrderDelay::NONE; picks.len()];
            let (game, streams) = LocalMatch::new(&cfg, &delays).expect("match starts");
            let n = picks.len();
            let mut h = Self {
                game,
                views: extract_views(&streams),
                all_facts: vec![Vec::new(); n],
            };
            h.record_step(&streams);
            h.cheat(0, Cheat::CreepSpawning { on: false });
            if all_vision {
                h.cheat(0, Cheat::AllVision { on: true });
            }
            h
        }

        fn new(picks: &[(Team, HeroId)], neutral_items: bool, seed: u8, all_vision: bool) -> Self {
            let teams: Vec<Team> = picks.iter().map(|&(t, _)| t).collect();
            let mut cfg =
                common::match_config_preset(bota_core::DOTA_ID, RulePreset::Default, &teams);
            cfg.master_key = [seed; 32];
            cfg.neutral_items = neutral_items;
            cfg.immortal_heroes = false;
            cfg.immortal_structures = true;
            let mut h = Self::start(cfg, picks, all_vision);
            let (mut rad_i, mut dire_i) = (0i32, 0i32);
            for (seat, &(team, _)) in picks.iter().enumerate() {
                let pos = match team {
                    Team::Radiant => {
                        let p = Vec2::from_ints(8000 - rad_i * 180, 5000);
                        rad_i += 1;
                        p
                    }
                    Team::Dire => {
                        let p = Vec2::from_ints(8250 + dire_i * 180, 5000);
                        dire_i += 1;
                        p
                    }
                    Team::Neutral => Vec2::from_ints(8000, 5200),
                };
                h.teleport(seat, pos);
            }
            h.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
            h.clear_facts();
            h
        }

        fn record_step(&mut self, streams: &[Vec<ServerMsg>]) {
            self.views = extract_views(streams);
            for (all, step) in self.all_facts.iter_mut().zip(extract_facts(streams)) {
                all.extend(step);
            }
        }

        fn clear_facts(&mut self) {
            for seat in &mut self.all_facts {
                seat.clear();
            }
        }

        fn try_order_unit_reasons(
            &mut self,
            seat: usize,
            unit: Option<EntityId>,
            order: Order,
        ) -> Vec<RejectReason> {
            let tick = self.game.tick();
            let out = [OutgoingOrder {
                seq: tick,
                seen: tick,
                unit,
                order,
                queue: false,
            }];
            let mut orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
            orders[seat] = &out;
            let streams = self.game.step(&orders).expect("step succeeds");
            self.record_step(&streams);
            streams[seat]
                .iter()
                .filter_map(|message| match message {
                    ServerMsg::OrderRejected { reason, .. } => Some(*reason),
                    _ => None,
                })
                .collect()
        }

        fn try_order_reasons(&mut self, seat: usize, order: Order) -> Vec<RejectReason> {
            self.try_order_unit_reasons(seat, None, order)
        }

        fn order(&mut self, seat: usize, order: Order) {
            let rej = self.try_order_reasons(seat, order);
            assert!(
                rej.is_empty(),
                "order {order:?} for seat {seat} was unexpectedly rejected: {rej:?}"
            );
        }

        fn cheat(&mut self, seat: usize, cheat: Cheat) {
            self.order(seat, Order::Cheat { cheat });
        }

        fn teleport(&mut self, seat: usize, at: Vec2) {
            self.cheat(seat, Cheat::Teleport { at });
            self.order(
                seat,
                Order::Move {
                    target: Target::None,
                },
            );
        }

        fn advance(&mut self, ticks: u32) {
            let empty: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
            for _ in 0..ticks {
                let streams = self.game.step(&empty).expect("advance step succeeds");
                self.record_step(&streams);
            }
        }

        fn give(&mut self, seat: usize, key: &str) -> ItemSlot {
            let id = item(key);
            self.cheat(seat, Cheat::Item { item: id });
            self.advance(1);
            self.find_item_slot_id(seat, id)
                .unwrap_or_else(|| panic!("item {key} not found in seat {seat} inventory"))
        }

        fn find_item_slot_id(&self, seat: usize, id: ItemId) -> Option<ItemSlot> {
            let hero = self.hero(seat);
            if hero.town_portal.is_some_and(|tp| tp.id == id) {
                return Some(ItemSlot::TOWN_PORTAL);
            }
            hero.items
                .iter()
                .enumerate()
                .find_map(|(i, slot)| slot.filter(|iv| iv.id == id).map(|_| ItemSlot(i as u8)))
        }

        fn level_and_max(&mut self, seat: usize, extra_levels: u8) {
            if extra_levels > 0 {
                self.cheat(
                    seat,
                    Cheat::Levels {
                        count: extra_levels,
                    },
                );
            }
            self.cheat(seat, Cheat::MaxAbilities);
            self.cheat(seat, Cheat::Refresh);
            self.advance(1);
        }

        fn hero_entity(&self, seat: usize) -> Entity {
            self.game.hero_of(seat).expect("hero entity")
        }

        fn hero(&self, seat: usize) -> &UnitView {
            let ent = self.hero_entity(seat);
            let handle = self.game.handle_of(seat, ent).expect("hero handle");
            self.views[seat]
                .unit(handle)
                .expect("hero present in own snapshot")
        }

        fn handle_as(&self, viewer_seat: usize, target_seat: usize) -> Option<EntityId> {
            let ent = self.game.hero_of(target_seat)?;
            self.game.handle_of(viewer_seat, ent)
        }

        fn hero_id_as_seen_by(&self, viewer_seat: usize, target_seat: usize) -> EntityId {
            self.handle_as(viewer_seat, target_seat)
                .expect("target handle in viewer snapshot")
        }

        fn ability_slot(&self, seat: usize, key: &str) -> AbilitySlot {
            ability_slot(self.hero(seat), key)
        }

        fn has_effect(&self, seat: usize, which: impl EffectLookup) -> bool {
            let id = which.resolve();
            self.hero(seat).effects.iter().any(|e| e.id == id)
        }

        fn cast(&mut self, seat: usize, ability_key: &str, target: Target) {
            let slot = self.ability_slot(seat, ability_key);
            self.order(seat, Order::Cast { slot, target });
        }
    }

    trait EffectLookup {
        fn resolve(self) -> EffectId;
    }

    impl EffectLookup for EffectId {
        fn resolve(self) -> EffectId {
            self
        }
    }

    impl EffectLookup for &str {
        fn resolve(self) -> EffectId {
            effect(self)
        }
    }

    fn effect(key: &str) -> EffectId {
        bota_core::EFFECTS
            .iter()
            .find(|d| d.key == key)
            .unwrap_or_else(|| panic!("unknown effect key: {key}"))
            .id
    }

    fn item(key: &str) -> ItemId {
        item_by_key(key).unwrap_or_else(|| panic!("unknown item key: {key}"))
    }

    fn ability_slot(unit: &UnitView, key: &str) -> AbilitySlot {
        unit.abilities
            .iter()
            .enumerate()
            .find_map(|(i, a)| {
                let def = bota_core::ability_def(a.id)?;
                (def.key == key).then_some(AbilitySlot(i as u8))
            })
            .unwrap_or_else(|| {
                let keys: Vec<_> = unit
                    .abilities
                    .iter()
                    .filter_map(|a| bota_core::ability_def(a.id).map(|d| d.key))
                    .collect();
                panic!("hero lacks ability {key}; has {keys:?}");
            })
    }

    fn extract_views(streams: &[Vec<ServerMsg>]) -> Vec<WorldView> {
        streams
            .iter()
            .map(|s| {
                s.iter()
                    .find_map(|m| match m {
                        ServerMsg::Snapshot { view } => Some(view.clone()),
                        _ => None,
                    })
                    .expect("snapshot in tick stream")
            })
            .collect()
    }

    fn extract_facts(streams: &[Vec<ServerMsg>]) -> Vec<Vec<EventKind>> {
        streams
            .iter()
            .map(|s| {
                s.iter()
                    .find_map(|m| match m {
                        ServerMsg::Events { events, .. } => Some(events.clone()),
                        _ => None,
                    })
                    .unwrap_or_default()
            })
            .collect()
    }

    #[test]
    fn winters_curse_grants_fog_vision_around_its_primary_target() {
        let mut m = ParityHarness::new(
            &[
                (Team::Radiant, HeroId::WINTER_WYVERN),
                (Team::Dire, HeroId::AXE),
                (Team::Dire, HeroId::SVEN),
            ],
            false,
            7,
            false,
        );
        m.level_and_max(0, 18);
        let afar = Vec2::from_ints(5200, 5000);
        m.teleport(0, afar);
        let sven = m.hero_id_as_seen_by(2, 2);
        let sven_pos = m.hero(2).pos;
        assert!(
            !m.views[0]
                .units
                .iter()
                .any(|unit| unit.team == Team::Dire && unit.hero == Some(HeroId::SVEN)),
            "setup: Sven is in fog when Wyvern stands far away"
        );
        m.teleport(0, HERO_ARENA);
        let axe = m.hero_id_as_seen_by(0, 1);
        m.cast(0, "winter_wyvern_winters_curse", Target::Unit(axe));
        m.advance(15);
        assert!(
            m.has_effect(1, EffectId::WINTERS_CURSE_AURA),
            "setup: Axe is cursed"
        );

        m.teleport(0, afar);
        assert!(
            m.has_effect(1, EffectId::WINTERS_CURSE_AURA),
            "setup: curse is still active"
        );
        assert!(
            m.views[0]
                .units
                .iter()
                .any(|unit| unit.team == Team::Dire && unit.hero == Some(HeroId::SVEN)),
            "Winter's Curse should keep the area around Axe visible through fog, including Sven ({sven:?} at {sven_pos:?})"
        );
    }

    #[test]
    fn winters_curse_reveals_its_primary_target_when_moonlight_shadow_fades_in() {
        let mut m = ParityHarness::new(
            &[
                (Team::Radiant, HeroId::WINTER_WYVERN),
                (Team::Dire, HeroId::AXE),
                (Team::Dire, HeroId::SVEN),
                (Team::Dire, HeroId::MIRANA),
            ],
            false,
            7,
            false,
        );
        m.level_and_max(0, 18);
        m.level_and_max(1, 18);
        m.level_and_max(3, 18);
        m.give(1, "item_vitality_booster");
        m.teleport(3, Vec2::from_ints(8950, 5000));
        let axe = m.hero_id_as_seen_by(0, 1);

        m.cast(0, "winter_wyvern_winters_curse", Target::Unit(axe));
        m.advance(14);
        m.cast(3, "mirana_invis", Target::None);
        m.advance(75);
        assert!(
            m.has_effect(1, EffectId::WINTERS_CURSE_AURA),
            "setup: Axe is still cursed"
        );
        assert!(
            m.has_effect(1, EffectId::MOONLIGHT_SHADOW),
            "setup: Moonlight Shadow targets Axe"
        );
        assert_ne!(
            m.hero(3).statuses.bits & bota_proto::StatusFlags::INVISIBLE,
            0,
            "setup: Moonlight Shadow's fade period elapsed for Mirana"
        );

        assert!(
            m.views[0]
                .units
                .iter()
                .any(|unit| unit.team == Team::Dire && unit.hero == Some(HeroId::AXE)),
            "Winter's Curse should reveal its primary target to the casting side while Moonlight Shadow is active"
        );
    }

    #[test]
    fn roshan_respawn_prediction_survives_replay_for_oracles_team_only() {
        let mut config = common::match_config(bota_core::DOTA_ID, &[Team::Radiant, Team::Dire]);
        config.picks[0].hero = HeroId::ORACLE;
        config.picks[1].hero = HeroId::AXE;
        config.rules.objectives = ObjectiveSet::of(ObjectiveKind::Roshan);
        let (local, opening) = LocalMatch::new_recorded(&config, &[OrderDelay::NONE; 2])
            .expect("recorded match with Roshan and Oracle");
        let mut game = ParityHarness {
            game: local,
            views: extract_views(&opening),
            all_facts: vec![Vec::new(); 2],
        };
        game.teleport(0, bota_core::ROSHAN_DAY_PIT + Vec2::from_ints(0, 90));
        let roshan = game.views[0]
            .units
            .iter()
            .find(|unit| unit.kind == UnitKind::Roshan)
            .expect("Oracle standing next to Roshan can see him")
            .id;
        game.cheat(
            0,
            Cheat::Destroy {
                target: Target::Unit(roshan),
            },
        );
        let live = &game.views[0].lairs[0];
        assert_eq!(live.falls, 1, "Roshan died on the recorded tick");
        let live_prediction = live
            .predicted_respawn_at
            .expect("live Oracle team has exact respawn prediction");
        assert_eq!(
            game.views[1].lairs[0].predicted_respawn_at, None,
            "live enemy team cannot see the exact prediction"
        );

        let death_tick = game.game.tick();
        let record = game.game.take_records().into_iter().find(|record| {
        matches!(record, ReplayRecord::Msg(ServerMsg::Snapshot { view }) if view.tick == death_tick)
    }).expect("recorded snapshot for Roshan's death tick");
        let bytes = encode_frame_to_vec(&record).expect("encode replay frame");
        let mut reader = FrameReader::new();
        reader.push(&bytes);
        let Some(ReplayRecord::Msg(ServerMsg::Snapshot { view })) =
            reader.next_message().expect("decode replay frame")
        else {
            panic!("Roshan's death tick must decode as a snapshot");
        };
        let allied_replay =
            bota_replay::project::TeamProjector::new(Team::Radiant).project_view(&view);
        let enemy_replay = bota_replay::project::TeamProjector::new(Team::Dire).project_view(&view);
        assert_eq!(
            enemy_replay.lairs[0].predicted_respawn_at, None,
            "enemy team replay keeps the prediction private"
        );
        assert_eq!(
            allied_replay.lairs[0].predicted_respawn_at,
            Some(live_prediction),
            "Oracle's team must see the same exact Roshan respawn in live and replay views"
        );
    }
}
