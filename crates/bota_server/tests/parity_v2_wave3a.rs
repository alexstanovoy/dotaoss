//! Wave 3A of the canonical Dota 7.42a build 6997 parity corpus.

mod common;

mod shard_01 {
    use super::common;

    use bota_core::{DOTA_ID, item_by_key, rules};
    use bota_proto::{
        AbilitySlot, Cheat, EntityId, EventKind, HeroId, ItemSlot, Order, OutgoingOrder,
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
        fn new(picks: &[(Team, HeroId)]) -> Self {
            Self::start(picks, LocalMatch::new).0
        }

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

        fn duel(radiant: HeroId, dire: HeroId) -> Self {
            Self::new(&[(Team::Radiant, radiant), (Team::Dire, dire)])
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

        fn item(&mut self, seat: usize, key: &str) -> ItemSlot {
            let item = item_by_key(key).expect("catalogued item");
            self.cheat(seat, Cheat::Item { item });
            let index = self
                .hero(seat)
                .items
                .iter()
                .position(|held| held.is_some_and(|held| held.id == item))
                .unwrap_or_else(|| panic!("missing {key} for seat {seat}"));
            ItemSlot(index as u8)
        }

        fn use_item(&mut self, seat: usize, slot: ItemSlot, target: Target) {
            self.order(seat, Order::Use { slot, target });
        }
    }

    #[test]
    fn kobold_soldier_steal_weapon_travels_before_hitting_enemy() {
        let mut m = Scenario::duel(HeroId::LINA, HeroId::AXE);
        let helm = m.item(0, "item_helm_of_the_dominator");
        let kind = bota_core::NEUTRALS
            .iter()
            .find(|neutral| neutral.unit == "npc_dota_neutral_kobold_tunneler")
            .expect("Kobold Soldier")
            .kind;
        let entity = m
            .game
            .world_mut()
            .spawn_neutral(kind, WEST + Vec2::from_ints(90, 0), 0, 0);
        m.advance(2);
        let kobold = m.game.handle_of(0, entity).expect("Kobold visible");
        m.use_item(0, helm, Target::Unit(kobold));
        m.advance(4);
        m.place(1, Vec2::from_ints(8520, 5000));
        let ability = bota_core::NeutralAbility::StealWeaponCast.id();
        let slot = m
            .view(0)
            .unit(kobold)
            .unwrap()
            .abilities
            .iter()
            .position(|key| key.id == ability)
            .expect("controlled Kobold Steal Weapon");
        m.events[0].clear();
        let rejected = m.issue(
            0,
            Some(kobold),
            Order::Cast {
                slot: AbilitySlot(slot as u8),
                target: Target::Pos(m.hero(1).pos),
            },
        );
        assert!(
            rejected.is_empty(),
            "setup: controlled Kobold cast rejected: {rejected:?}"
        );
        m.until(55, |m| {
            m.events[0].iter().any(|event| matches!(event,
            EventKind::AbilityCast { caster, ability: got, .. } if *caster == kobold && *got == ability
        ))
        });
        let immediate = m.hero(1).statuses.bits & StatusFlags::BROKEN != 0;
        m.until(25, |m| m.hero(1).statuses.bits & StatusFlags::BROKEN != 0);
        assert!(
            !immediate,
            "Kobold Soldier applied Break at cast completion before the projectile could travel"
        );
    }
}

mod shard_02 {
    use super::common;

    use bota_core::{DOTA_ID, NeutralAbility, NeutralKind, item_by_key, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EntityId, EventKind, HeroId, Inflictor, ItemSlot, Order,
        OutgoingOrder, ReplayRecord, ServerMsg, StatusFlags, Target, Team, UnitView, Vec2,
        WorldView,
    };
    use bota_server::{game::OrderDelay, local::LocalMatch};

    const RADIANT_POSITION: Vec2 = Vec2::from_ints(8000, 5000);
    const ENEMY_POSITION: Vec2 = Vec2::from_ints(8380, 5000);

    type Duel = Arena<2>;

    struct Arena<const SEATS: usize> {
        game: LocalMatch,
        views: [WorldView; SEATS],
        events: [Vec<EventKind>; SEATS],
    }

    impl Arena<2> {
        fn new(radiant: HeroId, dire: HeroId) -> Self {
            Self::with_picks([(Team::Radiant, radiant), (Team::Dire, dire)])
        }
    }

    impl<const SEATS: usize> Arena<SEATS> {
        fn with_picks(picks: [(Team, HeroId); SEATS]) -> Self {
            let mut config = common::match_config(DOTA_ID, &picks.map(|(team, _)| team));
            for (pick, (_, hero)) in config.picks.iter_mut().zip(picks) {
                pick.hero = hero;
            }
            let (game, initial) = LocalMatch::new_recorded(&config, &[OrderDelay::NONE; SEATS])
                .expect("the local match starts with recording enabled");
            let mut duel = Self {
                game,
                views: core::array::from_fn(|_| WorldView::default()),
                events: core::array::from_fn(|_| Vec::new()),
            };
            duel.receive(initial);
            duel.cheat(0, Cheat::CreepSpawning { on: false });
            for (seat, &(team, _)) in picks.iter().enumerate() {
                let at = if seat < 2 {
                    if team == Team::Radiant {
                        RADIANT_POSITION
                    } else {
                        ENEMY_POSITION
                    }
                } else {
                    Vec2::from_ints(8250, 5050)
                };
                duel.teleport(seat, at);
            }
            duel.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
            duel
        }

        fn receive(&mut self, streams: Vec<Vec<ServerMsg>>) {
            for (seat, stream) in streams.into_iter().enumerate() {
                for message in stream {
                    match message {
                        ServerMsg::Snapshot { view } => self.views[seat] = view,
                        ServerMsg::Events { events, .. } => self.events[seat].extend(events),
                        ServerMsg::OrderRejected { reason, .. } => {
                            panic!("unexpected rejection for seat {seat}: {reason:?}");
                        }
                        _ => {}
                    }
                }
            }
        }

        fn step(&mut self, orders: &[&[OutgoingOrder]; SEATS]) {
            let streams = self.game.step(orders).expect("the match advances");
            self.receive(streams);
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
            let mut orders: [&[OutgoingOrder]; SEATS] = [&[]; SEATS];
            orders[seat] = &outgoing;
            self.step(&orders);
        }

        fn advance(&mut self, ticks: u32) {
            for _ in 0..ticks {
                self.step(&[&[]; SEATS]);
            }
        }

        fn cheat(&mut self, seat: usize, cheat: Cheat) {
            self.order(seat, None, Order::Cheat { cheat });
        }

        fn teleport(&mut self, seat: usize, at: Vec2) {
            self.cheat(seat, Cheat::Teleport { at });
            self.order(
                seat,
                None,
                Order::Move {
                    target: Target::None,
                },
            );
        }

        fn hero_handle(&self, viewer: usize, seat: usize) -> EntityId {
            let entity = self.game.hero_of(seat).expect("a hero is assigned");
            self.game.handle_of(viewer, entity).expect("hero handle")
        }

        fn hero(&self, seat: usize) -> &UnitView {
            self.views[seat]
                .unit(self.hero_handle(seat, seat))
                .expect("the hero is visible to its own side")
        }

        fn cast(&mut self, unit: Option<EntityId>, ability: AbilityId, target: Target) {
            let caster = unit.map_or_else(
                || self.hero(0),
                |unit| self.views[0].unit(unit).expect("caster"),
            );
            let slot = caster
                .abilities
                .iter()
                .position(|view| view.id == ability && view.level.is_some_and(|level| level > 0))
                .expect("the caster has learned the ability");
            self.order(
                0,
                unit,
                Order::Cast {
                    slot: AbilitySlot(u8::try_from(slot).expect("ability slot fits on the wire")),
                    target,
                },
            );
        }

        fn learn(&mut self, ability: AbilityId) {
            self.cheat(0, Cheat::Levels { count: 5 });
            let slot = self
                .hero(0)
                .abilities
                .iter()
                .position(|view| view.id == ability)
                .expect("the ability has a slot");
            self.order(
                0,
                None,
                Order::Learn {
                    slot: AbilitySlot(u8::try_from(slot).expect("ability slot fits on the wire")),
                },
            );
        }

        fn give_item(&mut self, seat: usize, key: &str) -> ItemSlot {
            let item = item_by_key(key).expect("known item");
            self.cheat(seat, Cheat::Item { item });
            let slot = self
                .hero(seat)
                .items
                .iter()
                .position(|stack| stack.is_some_and(|held| held.id == item))
                .expect("the hero carries the given item");
            ItemSlot(u8::try_from(slot).expect("inventory slot fits on the wire"))
        }

        fn persuade(&mut self, kind: NeutralKind) -> EntityId {
            self.learn(AbilityId::HOLY_PERSUASION);
            let entity = self.game.world_mut().spawn_neutral(
                kind,
                RADIANT_POSITION + Vec2::from_ints(90, 0),
                0,
                0,
            );
            self.advance(1);
            let handle = self.game.handle_of(0, entity).expect("neutral handle");
            self.cast(None, AbilityId::HOLY_PERSUASION, Target::Unit(handle));
            self.advance(30);
            let convert = self.views[0]
                .unit(handle)
                .expect("the converted creep is visible");
            assert_eq!(
                convert.team,
                Team::Radiant,
                "Holy Persuasion converted the creep"
            );
            self.order(
                0,
                Some(handle),
                Order::Move {
                    target: Target::None,
                },
            );
            handle
        }

        fn assert_cast(&self, caster: EntityId, ability: AbilityId) {
            assert!(
                self.events[0].iter().any(|event| matches!(
                    event,
                    EventKind::AbilityCast { caster: unit, ability: id, .. }
                        if (*unit, *id) == (caster, ability)
                )),
                "{ability:?} took effect"
            );
        }
    }

    #[test]
    fn chen_persuaded_fell_spirit_vex_waits_for_its_projectile_to_arrive() {
        let mut duel = Duel::new(HeroId::CHEN, HeroId::SVEN);
        let creep = duel.persuade(NeutralKind::FelBeast);
        let vex = NeutralAbility::Vex.id();
        duel.cast(Some(creep), vex, Target::Unit(duel.hero_handle(0, 1)));
        duel.advance(3);
        duel.assert_cast(creep, vex);

        let control = duel.hero(1).statuses.bits & (StatusFlags::SILENCED | StatusFlags::DISARMED);
        assert_eq!(
            control, 0,
            "Vex cannot disable a distant target on the launch tick"
        );
    }

    #[test]
    fn bloodslinger_flight_is_visible_to_both_teams_and_recorded_for_replay() {
        let mut duel = Duel::new(HeroId::CHEN, HeroId::SVEN);
        let item = item_by_key("item_bloodslinger").expect("Bloodslinger is in the catalogue");
        let inflictor = Inflictor::Item(item);
        let slot = duel.give_item(0, "item_bloodslinger");
        let target = duel.hero(1).pos;
        duel.order(
            0,
            None,
            Order::Use {
                slot,
                target: Target::Pos(target),
            },
        );
        duel.advance(8);
        assert!(
            duel.events[0].iter().any(|event| matches!(
                event, EventKind::ItemUsed { item: used, .. } if *used == item
            )),
            "Sling Grenade was launched"
        );
        assert!(
            !duel.events[0].iter().any(|event| matches!(
                event, EventKind::Landed { inflictor: of, .. } if *of == inflictor
            )),
            "Sling Grenade is still in flight"
        );

        let has_shot = |view: &WorldView| {
            view.projectiles
                .iter()
                .any(|shot| shot.inflictor == Some(inflictor))
        };
        let live = duel.views.each_ref().map(has_shot);
        let tick = duel.views[0].tick;
        let recorded = duel.game.take_records().iter().any(|record| {
            matches!(
                record,
                ReplayRecord::Msg(ServerMsg::Snapshot { view }) if view.tick == tick && has_shot(view)
            )
        });

        duel.advance(25);
        assert!(
            duel.events[1].iter().any(|event| matches!(
                event, EventKind::Landed { inflictor: of, at, .. } if *of == inflictor && *at == target
            )),
            "the shot does arrive at the target point"
        );
        assert_eq!(
            (live, recorded),
            ([true, true], true),
            "visible Bloodslinger flight is represented in both team snapshots and in the full recording"
        );
    }
}

mod shard_04 {
    use super::common;

    use bota_core::rules;
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, HeroId, Inflictor, Order,
        OutgoingOrder, RejectReason, ReplayRecord, ServerMsg, Target, Team, UnitView, Vec2,
        WorldView,
    };
    use bota_replay::writer::ReplayWriter;
    use bota_server::{game::OrderDelay, local::LocalMatch};

    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);
    const SECOND: u32 = rules::TICKS_PER_SECOND;

    struct Match {
        game: LocalMatch,
        views: Vec<WorldView>,
        events: Vec<Vec<EventKind>>,
    }

    impl Match {
        fn new(heroes: &[HeroId], recorded: bool) -> Self {
            let mut teams = vec![Team::Dire; heroes.len()];
            teams[0] = Team::Radiant;
            let mut config = common::match_config(bota_core::DOTA_ID, &teams);
            config.immortal_heroes = false;
            config.immortal_structures = false;
            for (pick, &hero) in config.picks.iter_mut().zip(heroes) {
                pick.hero = hero;
            }
            let delays = vec![OrderDelay::NONE; heroes.len()];
            let (game, opening) = if recorded {
                LocalMatch::new_recorded(&config, &delays)
            } else {
                LocalMatch::new(&config, &delays)
            }
            .expect("match starts");
            let mut game = Self {
                game,
                views: vec![WorldView::default(); heroes.len()],
                events: vec![Vec::new(); heroes.len()],
            };
            game.read(opening);
            game.cheat(0, Cheat::CreepSpawning { on: false });
            for seat in 0..heroes.len() {
                game.place(seat, ARENA + Vec2::from_ints(250 * seat as i32, 0));
            }
            game.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
            game
        }

        fn read(&mut self, streams: Vec<Vec<ServerMsg>>) {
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

        fn send(&mut self, seat: usize, unit: Option<EntityId>, order: Order) -> Vec<RejectReason> {
            let tick = self.game.tick();
            let outgoing = [OutgoingOrder {
                seq: tick,
                seen: tick,
                unit,
                order,
                queue: false,
            }];
            let mut batch: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
            batch[seat] = &outgoing;
            let streams = self.game.step(&batch).expect("match step");
            let rejections = streams[seat]
                .iter()
                .filter_map(|message| match message {
                    ServerMsg::OrderRejected { reason, .. } => Some(*reason),
                    _ => None,
                })
                .collect();
            self.read(streams);
            rejections
        }

        fn order(&mut self, seat: usize, order: Order) {
            let rejections = self.send(seat, None, order);
            assert!(
                rejections.is_empty(),
                "setup order {order:?} was rejected: {rejections:?}"
            );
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

        fn advance(&mut self, ticks: u32) {
            let batch: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
            for _ in 0..ticks {
                let streams = self.game.step(&batch).expect("match tick");
                self.read(streams);
            }
        }

        fn wait_for(&mut self, ticks: u32, ready: impl Fn(&Self) -> bool) -> bool {
            for _ in 0..ticks {
                if ready(self) {
                    return true;
                }
                self.advance(1);
            }
            ready(self)
        }

        fn hero(&self, seat: usize) -> &UnitView {
            let entity = self.game.hero_of(seat).expect("seat has a hero");
            let id = self
                .game
                .handle_of(seat, entity)
                .expect("hero is visible to owner");
            self.unit(seat, id)
        }

        fn unit(&self, seat: usize, id: EntityId) -> &UnitView {
            self.views[seat]
                .units
                .iter()
                .find(|unit| unit.id == id)
                .expect("unit is visible")
        }

        fn learn(&mut self, seat: usize, ability: AbilityId) -> AbilitySlot {
            let slot = self
                .hero(seat)
                .abilities
                .iter()
                .position(|entry| entry.id == ability);
            let slot = slot.expect("hero has ability") as u8;
            self.cheat(seat, Cheat::LearnAbility { slot });
            AbilitySlot(slot)
        }

        fn cast(&mut self, seat: usize, slot: AbilitySlot, target: Target) {
            self.order(seat, Order::Cast { slot, target });
        }
    }

    fn damaged(event: &EventKind, unit: EntityId, source: Option<Inflictor>) -> bool {
        matches!(event, EventKind::Damaged { target, inflictor, amount, .. }
            if *target == unit && *inflictor == source && *amount > 0)
    }

    fn has_effect(unit: &UnitView, id: EffectId) -> bool {
        unit.effects.iter().any(|effect| effect.id == id)
    }

    #[test]
    #[rustfmt::skip]
    fn drow_multishot_arrows_are_published_in_team_view_and_replay() {
        let mut game = Match::new(&[HeroId::DROW_RANGER, HeroId::AXE], true);
        let multishot = game.learn(0, AbilityId::MULTISHOT);
        game.place(1, ARENA + Vec2::from_ints(630, 0));
        game.game.take_records();
        game.cast(0, multishot, Target::Pos(game.hero(1).pos));
        assert!(
            game.wait_for(SECOND, |game| has_effect(
                game.hero(0),
                EffectId::MULTISHOT_CHANNEL
            )),
            "setup: the first Multishot volley has been released"
        );
        game.advance(3);
        let arrows = |view: &WorldView| {
            view.projectiles
                .iter()
                .filter(|missile| missile.inflictor == Some(Inflictor::Ability(AbilityId::MULTISHOT)))
                .count()
        };
        let live = arrows(&game.views[0]);
        let path =
            std::env::temp_dir().join(format!("bota-parity-shard-04-{}.brp", std::process::id()));
        let mut writer = ReplayWriter::create(&path, None).expect("create replay");
        for record in game.game.take_records() {
            writer.record(&record);
        }
        assert!(!writer.finish(), "the replay must not truncate");
        let records = common::replay_records(&path);
        std::fs::remove_file(path).expect("remove replay fixture");
        let recorded = records
            .iter()
            .filter_map(|record| match record {
                ReplayRecord::Msg(ServerMsg::Snapshot { view }) => Some(arrows(view)),
                _ => None,
            })
            .max()
            .expect("replay has snapshots");
        game.advance(2 * SECOND);
        assert!(
            game.events[1].iter().any(|event| damaged(
                event,
                game.hero(1).id,
                Some(Inflictor::Ability(AbilityId::MULTISHOT))
            )),
            "setup: a Multishot arrow hit Axe"
        );
        assert!(
            live > 0 && recorded > 0,
            "in-flight Multishot arrows should appear in side snapshots and replay records: live={live}, recorded={recorded}"
        );
    }

    #[test]
    fn earth_spirit_stone_remnant_position_is_published_to_its_owner() {
        let mut game = Match::new(&[HeroId::EARTH_SPIRIT, HeroId::AXE], false);
        let slot = game
            .hero(0)
            .abilities
            .iter()
            .position(|ability| ability.id == AbilityId::STONE_CALLER)
            .expect("Earth Spirit has Stone Caller");
        let position = ARENA + Vec2::from_ints(400, 0);
        game.cast(0, AbilitySlot(slot as u8), Target::Pos(position));
        assert!(
            game.wait_for(SECOND, |game| !game
                .game
                .world()
                .earth_spirit
                .stones
                .is_empty()),
            "setup: cast placed an authoritative Stone Remnant"
        );
        let remnant = game.game.world().earth_spirit.stones[0].pos;
        assert!(
            game.views[0]
                .units
                .iter()
                .any(|unit| unit.team == Team::Radiant && unit.pos == remnant),
            "the owning side snapshot should show the standing Stone Remnant at {remnant:?}"
        );
    }

    #[test]
    fn ember_fire_remnant_position_is_published_to_its_owner() {
        let mut game = Match::new(&[HeroId::EMBER_SPIRIT, HeroId::AXE], false);
        let remnant = game.learn(0, AbilityId::FIRE_REMNANT);
        let position = ARENA + Vec2::from_ints(400, 0);
        game.cast(0, remnant, Target::Pos(position));
        assert!(
            game.wait_for(3 * SECOND, |game| {
                game.game
                    .world()
                    .ember_spirit
                    .remnants
                    .iter()
                    .any(|remnant| remnant.arrived && remnant.pos == position)
            }),
            "setup: Fire Remnant reached the chosen position"
        );
        assert!(
            game.views[0]
                .units
                .iter()
                .any(|unit| unit.team == Team::Radiant && unit.pos == position),
            "the owning side snapshot should show the standing Fire Remnant at {position:?}"
        );
    }

    #[test]
    fn chronosphere_geometry_is_published_while_the_dome_freezes_units() {
        let mut game = Match::new(&[HeroId::FACELESS_VOID, HeroId::AXE], false);
        let chronosphere = game.learn(0, AbilityId::CHRONOSPHERE);
        let center = game.hero(1).pos;
        game.cast(0, chronosphere, Target::Pos(center));
        assert!(
            game.wait_for(SECOND, |game| has_effect(
                game.hero(1),
                EffectId::CHRONOSPHERE_FREEZE
            )),
            "setup: Chronosphere froze Axe"
        );
        let radiant = game.views[0]
            .ground_zones
            .iter()
            .find(|zone| zone.ability == AbilityId::CHRONOSPHERE);
        let dire = game.views[1]
            .ground_zones
            .iter()
            .find(|zone| zone.ability == AbilityId::CHRONOSPHERE);
        assert!(
            // faceless_void_chronosphere duration at rank one: 3.75 s.
            radiant.is_some_and(|zone| zone.center == center && zone.remaining_ticks == 113)
                && dire.is_some_and(|zone| zone.center == center && zone.remaining_ticks == 0),
            "Chronosphere should publish its visible geometry and disclose its timer only to the owning side: radiant={radiant:?}, dire={dire:?}"
        );
    }
}

mod shard_06 {
    use super::common;

    use bota_core::DOTA_ID;
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EntityId, EventKind, HeroId, Order, OutgoingOrder,
        ServerMsg, Target, Team, UnitView, Vec2, WorldView,
    };
    use bota_server::{
        game::{Entity, MatchConfig, OrderDelay},
        local::LocalMatch,
    };

    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    struct Match {
        game: LocalMatch,
        views: Vec<WorldView>,
        events: Vec<Vec<EventKind>>,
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

        fn cast_occurred(&self, seat: usize, ability: AbilityId) -> bool {
            let caster = self.hero(seat).id;
            self.events[seat].iter().any(|event| {
                matches!(
                    event,
                    EventKind::AbilityCast { caster: who, ability: what, .. }
                        if *who == caster && *what == ability
                )
            })
        }
    }

    #[test]
    fn kez_grappling_claw_waits_for_hook_impact_before_pulling() {
        let mut scenario = Match::new(&[(Team::Radiant, HeroId::KEZ), (Team::Dire, HeroId::AXE)]);
        scenario.level(0);
        scenario.place(0, ARENA);
        scenario.place(1, ARENA + Vec2::from_ints(800, 0));
        let start = scenario.hero(0).pos;
        scenario.cast(0, AbilityId::GRAPPLING_CLAW, scenario.target(0, 1));
        scenario.advance(3);
        assert!(
            scenario.cast_occurred(0, AbilityId::GRAPPLING_CLAW),
            "setup: Grappling Claw cast"
        );

        // A 3,000-unit/s hook has not covered 800 units in four ticks.
        let after = scenario.hero(0).pos;
        assert_eq!(
            after, start,
            "Kez must stay at the cast position until the hook reaches Axe"
        );
    }
}

mod shard_07 {
    use super::common;

    use bota_core::{DOTA_ID, item_by_key, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EntityId, EventKind, HeroId, Inflictor, ItemId, ItemSlot,
        Order, OutgoingOrder, RejectReason, ServerMsg, Target, Team, UnitView, Vec2, WorldView,
    };
    use bota_server::{
        game::{Entity, OrderDelay},
        local::LocalMatch,
    };

    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    struct Scenario {
        game: LocalMatch,
        views: Vec<WorldView>,
        events: Vec<Vec<(u32, EventKind)>>,
    }

    impl Scenario {
        fn new(heroes: &[(Team, HeroId)]) -> Self {
            Self::start(heroes, false)
        }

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

        fn duel(radiant: HeroId, dire: HeroId) -> Self {
            let mut scenario = Self::new(&[(Team::Radiant, radiant), (Team::Dire, dire)]);
            scenario.place(0, ARENA);
            scenario.place(1, ARENA + Vec2::from_ints(250, 0));
            scenario.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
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
                Order::Attack {
                    target: Target::None,
                },
            );
        }

        fn learn(&mut self, seat: usize, ability: AbilityId) {
            let slot = self.slot(seat, ability);
            self.cheat(seat, Cheat::LearnAbility { slot: slot.0 });
        }

        fn max_abilities(&mut self, seat: usize) {
            self.cheat(seat, Cheat::Levels { count: 17 });
            self.cheat(seat, Cheat::MaxAbilities);
            self.cheat(seat, Cheat::Refresh);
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

        fn slot(&self, seat: usize, id: AbilityId) -> AbilitySlot {
            let index = self
                .hero(seat)
                .abilities
                .iter()
                .position(|ability| ability.id == id)
                .unwrap_or_else(|| panic!("setup: ability {id:?} is available"));
            AbilitySlot(index as u8)
        }

        fn cast(&mut self, seat: usize, id: AbilityId, target: Target) {
            self.order(
                seat,
                Order::Cast {
                    slot: self.slot(seat, id),
                    target,
                },
            );
        }

        fn cast_tick(&mut self, seat: usize, id: AbilityId, target: Target) -> u32 {
            self.events[seat].clear();
            self.cast(seat, id, target);
            let caster = self.hero(seat).id;
            for _ in 0..=30 {
                if let Some(&(tick, _)) = self.events[seat].iter().find(|(_, event)| {
                    matches!(event, EventKind::AbilityCast { caster: unit, ability, .. }
                        if *unit == caster && *ability == id)
                }) {
                    return tick;
                }
                self.advance(1);
            }
            panic!("setup: {id:?} did not take effect within one second");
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
    fn medusa_gorgons_grasp_hits_an_enemy_only_once_across_volley_overlap() {
        let mut game = Scenario::duel(HeroId::MEDUSA, HeroId::AXE);
        game.max_abilities(0);
        let target = game.hero(1).pos;
        let victim = game.handle(0, game.entity(1));
        let cast = game.cast_tick(0, AbilityId::GORGON_GRASP, Target::Pos(target));
        game.advance(50);

        // The initial volley hits deal more than the periodic damage ticks.
        let hits: Vec<_> = game.events[0]
            .iter()
            .filter_map(|(tick, event)| match event {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: Some(Inflictor::Ability(AbilityId::GORGON_GRASP)),
                    ..
                } if *target == victim && *tick >= cast && *amount >= 35 => {
                    Some((*tick - cast, *amount))
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            hits.len(),
            1,
            "Gorgon's Grasp must hit Axe with only one burst per cast; observed {hits:?}"
        );
    }

    #[test]
    fn mirana_starstorm_lands_its_primary_and_secondary_meteors_after_the_cast() {
        let mut game = Scenario::duel(HeroId::MIRANA, HeroId::AXE);
        game.place(1, ARENA + Vec2::from_ints(150, 0));
        game.learn(0, AbilityId::STARFALL);
        let victim = game.handle(0, game.entity(1));
        let cast = game.cast_tick(0, AbilityId::STARFALL, Target::None);
        game.advance(65);

        let hits: Vec<_> = game.events[0]
            .iter()
            .filter_map(|(tick, event)| match event {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: Some(Inflictor::Ability(AbilityId::STARFALL)),
                    ..
                } if *target == victim => Some((tick.saturating_sub(cast), *amount)),
                _ => None,
            })
            .collect();
        assert!(
            matches!(hits.as_slice(), [(first, _), (second, _)] if *first > 0 && second > first),
            "Starstorm must hit Axe on two delayed ticks; observed {hits:?}"
        );
    }

    #[test]
    #[rustfmt::skip]
    fn harpoon_waits_for_projectile_impact_before_pulling_an_enemy() {
        let mut game = Scenario::duel(HeroId::SVEN, HeroId::AXE);
        game.place(1, ARENA + Vec2::from_ints(600, 0));
        let slot = game.give(0, "item_harpoon");
        let target = game.handle(0, game.entity(1));
        let before = (game.hero(0).pos, game.hero(1).pos);
        game.order(
            0,
            Order::Use {
                slot,
                target: Target::Unit(target),
            },
        );
        game.advance(2);
        let early = (game.hero(0).pos, game.hero(1).pos);
        game.advance(23);
        assert!(
            game.hero(0).pos.distance_squared(game.hero(1).pos) < before.0.distance_squared(before.1),
            "setup: Harpoon eventually pulled the two units together"
        );

        assert_eq!(
            early, before,
            "Harpoon must leave both units in place before the traveling hook reaches Axe"
        );
    }
}

mod shard_08 {
    use super::common;

    use bota_core::{DOTA_ID, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EntityId, EventKind, HeroId, Inflictor, Order,
        OutgoingOrder, RejectReason, ServerMsg, Target, Team, UnitView, Vec2, WorldView,
    };
    use bota_server::{
        game::{Entity, OrderDelay},
        local::LocalMatch,
    };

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

        fn target(&self, viewer: usize, target: usize) -> Target {
            Target::Unit(self.handle(viewer, self.hero_entity(target)))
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
    }

    #[test]
    fn necrophos_death_seeker_lands_at_the_cast_position_of_a_moving_ally() {
        let mut scenario = Match::new(
            &[
                (Team::Radiant, HeroId::NECROPHOS),
                (Team::Radiant, HeroId::SVEN),
                (Team::Dire, HeroId::AXE),
            ],
            true,
        );
        scenario.level(0);
        scenario.place(0, ARENA);
        scenario.place(1, ARENA + Vec2::from_ints(590, 0));
        scenario.cheat(0, Cheat::ToggleUpgrade { scepter: false });
        let cast_position = scenario.hero(1).pos;
        scenario.cast(0, AbilityId::DEATH_SEEKER, scenario.target(0, 1));
        let caster = scenario.hero(0).id;
        for _ in 0..20 {
            if scenario.events[0].iter().any(|event| {
                matches!(event, EventKind::AbilityCast { caster: source, ability: AbilityId::DEATH_SEEKER, .. }
                    if *source == caster)
            }) {
                break;
            }
            scenario.advance(1);
        }
        assert!(scenario.events[0].iter().any(|event| {
            matches!(event, EventKind::AbilityCast { caster: source, ability: AbilityId::DEATH_SEEKER, .. }
                if *source == caster)
        }), "setup: Death Seeker was released before Sven moved");
        scenario.place(1, cast_position + Vec2::from_ints(0, 480));
        scenario.advance(65);
        let landed = scenario.events[0]
            .iter()
            .find_map(|event| match event {
                EventKind::Landed {
                    at,
                    inflictor: Inflictor::Ability(AbilityId::DEATH_SEEKER),
                    ..
                } => Some(*at),
                _ => None,
            })
            .expect("setup: Death Seeker landed");
        assert!(
            landed.within(cast_position, rules::units(80)),
            "Death Seeker must land at Sven's cast-time location {cast_position:?}, got {landed:?}"
        );
    }
}

mod shard_09 {
    use super::common;

    use bota_core::{NeutralAbility, NeutralKind, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EntityId, EventKind, HeroId, Inflictor, ItemId, ItemSlot,
        Order, OutgoingOrder, ServerMsg, Target, Team, UnitView, Vec2, WorldView,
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
        fn new(picks: &[(Team, HeroId)]) -> Self {
            Self::seeded(picks, 3, false)
        }

        fn seeded(picks: &[(Team, HeroId)], seed: u8, neutral_items: bool) -> Self {
            Self::start(picks, seed, neutral_items, None)
        }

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
                projector
                    .project_record(&bota_proto::ReplayRecord::Msg(start.clone()))
                    .expect("projected MatchStart");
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

        fn give(&mut self, seat: usize, item: ItemId) -> ItemSlot {
            self.cheat(seat, Cheat::Item { item });
            self.hero(seat)
                .items
                .iter()
                .position(|held| held.is_some_and(|entry| entry.id == item))
                .map(|slot| ItemSlot(slot as u8))
                .expect("granted item in inventory")
        }

        fn dominate_ancient(&mut self, seat: usize, kind: NeutralKind) -> EntityId {
            let position = self.hero(seat).pos + Vec2::from_ints(100, 0);
            let creep = self.game.world_mut().spawn_neutral(kind, position, 0, 0);
            self.advance(1);
            let id = self
                .game
                .handle_of(seat, creep)
                .expect("ancient creep visible");
            let slot = self.give(seat, ItemId::HELM_OF_THE_OVERLORD);
            self.order(
                seat,
                None,
                Order::Use {
                    slot,
                    target: Target::Unit(id),
                },
            );
            self.advance(3);
            assert_eq!(
                self.views[seat].unit(id).expect("dominated creep").team,
                Team::Radiant
            );
            id
        }
    }

    #[test]
    fn ice_shaman_incendiary_bomb_applies_burn_on_projectile_impact() {
        let mut game = Match::new(&[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)]);
        let shaman = game.dominate_ancient(0, NeutralKind::IceShaman);
        game.cheat(
            1,
            Cheat::Teleport {
                at: ARENA + Vec2::from_ints(620, 0),
            },
        );
        game.cheat(
            1,
            Cheat::SetPools {
                health: 80,
                mana: 100,
            },
        );
        let bomb = NeutralAbility::IcefireBomb.id();
        game.cast(0, Some(shaman), bomb, game.target(0, 1));
        for _ in 0..24 {
            if game.facts[0].iter().any(|event| {
                matches!(event, EventKind::AbilityCast { caster, ability, .. } if *caster == shaman && *ability == bomb)
            }) {
                break;
            }
            game.advance(1);
        }
        assert!(game.facts[0].iter().any(|event| {
            matches!(event, EventKind::AbilityCast { caster, ability, .. } if *caster == shaman && *ability == bomb)
        }), "fixture: the player-controlled Ice Shaman released Incendiary Bomb");
        let has_burn = |game: &Match| {
            game.hero(1)
                .effects
                .iter()
                .any(|effect| effect.inflictor == Some(Inflictor::Ability(bomb)))
        };
        let burned_on_release = has_burn(&game);
        game.advance(45);
        assert!(
            has_burn(&game),
            "fixture: the same unimpeded cast burns Axe after transit"
        );

        assert!(
            !burned_on_release,
            "Incendiary Bomb must wait for its projectile to reach the distant target before applying the burn"
        );
    }
}

mod shard_10 {
    use super::common;

    use bota_core::{NeutralKind, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, HeroId, Inflictor, Order,
        OutgoingOrder, RejectReason, ReplayRecord, ServerMsg, Target, Team, UnitView, Vec2,
        WorldView,
    };
    use bota_replay::{project::TeamProjector, writer::ReplayWriter};
    use bota_server::{game::OrderDelay, local::LocalMatch};

    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);
    const SECOND: u32 = rules::TICKS_PER_SECOND;

    struct Match {
        game: LocalMatch,
        views: Vec<WorldView>,
        events: Vec<Vec<EventKind>>,
    }

    impl Match {
        fn new(picks: &[(Team, HeroId)], recorded: bool) -> Self {
            let teams: Vec<_> = picks.iter().map(|&(team, _)| team).collect();
            let mut config = common::match_config(bota_core::DOTA_ID, &teams);
            config.immortal_heroes = false;
            config.immortal_structures = false;
            for (pick, &(_, hero)) in config.picks.iter_mut().zip(picks) {
                pick.hero = hero;
            }
            let delays = vec![OrderDelay::NONE; picks.len()];
            let (game, opening) = if recorded {
                LocalMatch::new_recorded(&config, &delays)
            } else {
                LocalMatch::new(&config, &delays)
            }
            .expect("match starts");
            let mut game = Self {
                game,
                views: vec![WorldView::default(); picks.len()],
                events: vec![Vec::new(); picks.len()],
            };
            game.read(opening);
            game.cheat(0, Cheat::CreepSpawning { on: false });
            for seat in 0..picks.len() {
                game.place(seat, ARENA + Vec2::from_ints(250 * seat as i32, 0));
            }
            game.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
            game
        }

        fn read(&mut self, streams: Vec<Vec<ServerMsg>>) {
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

        fn send(&mut self, seat: usize, unit: Option<EntityId>, order: Order) -> Vec<RejectReason> {
            let tick = self.game.tick();
            let outgoing = [OutgoingOrder {
                seq: tick,
                seen: tick,
                unit,
                order,
                queue: false,
            }];
            let mut batch: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
            batch[seat] = &outgoing;
            let streams = self.game.step(&batch).expect("match step");
            let rejections = streams[seat]
                .iter()
                .filter_map(|message| match message {
                    ServerMsg::OrderRejected { reason, .. } => Some(*reason),
                    _ => None,
                })
                .collect();
            self.read(streams);
            rejections
        }

        fn order(&mut self, seat: usize, order: Order) {
            let rejections = self.send(seat, None, order);
            assert!(
                rejections.is_empty(),
                "setup order {order:?} was rejected: {rejections:?}"
            );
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

        fn advance(&mut self, ticks: u32) {
            let batch: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
            for _ in 0..ticks {
                let streams = self.game.step(&batch).expect("match tick");
                self.read(streams);
            }
        }

        fn wait_for(&mut self, ticks: u32, ready: impl Fn(&Self) -> bool) -> bool {
            for _ in 0..ticks {
                if ready(self) {
                    return true;
                }
                self.advance(1);
            }
            ready(self)
        }

        fn hero(&self, seat: usize) -> &UnitView {
            let entity = self.game.hero_of(seat).expect("seat has a hero");
            let id = self
                .game
                .handle_of(seat, entity)
                .expect("hero is visible to owner");
            self.unit(seat, id)
        }

        fn unit(&self, seat: usize, id: EntityId) -> &UnitView {
            self.views[seat]
                .units
                .iter()
                .find(|unit| unit.id == id)
                .expect("unit is visible")
        }

        fn ability_slot(&self, seat: usize, ability: AbilityId) -> AbilitySlot {
            let slot = self
                .hero(seat)
                .abilities
                .iter()
                .position(|entry| entry.id == ability);
            AbilitySlot(slot.expect("hero has ability") as u8)
        }

        fn learn(&mut self, seat: usize, ability: AbilityId) -> AbilitySlot {
            let slot = self.ability_slot(seat, ability);
            self.cheat(seat, Cheat::LearnAbility { slot: slot.0 });
            slot
        }

        fn cast(&mut self, seat: usize, slot: AbilitySlot, target: Target) {
            self.order(seat, Order::Cast { slot, target });
        }
    }

    fn damage_count(game: &Match, seat: usize, ability: AbilityId) -> usize {
        let id = game.hero(seat).id;
        game.events[seat]
            .iter()
            .filter(|event| {
                matches!(event, EventKind::Damaged { target, inflictor, amount, .. }
                    if *target == id && *inflictor == Some(Inflictor::Ability(ability)) && *amount > 0)
            })
            .count()
    }

    fn has_effect(unit: &UnitView, effect: EffectId) -> bool {
        unit.effects.iter().any(|active| active.id == effect)
    }

    #[test]
    fn riki_smoke_screen_publishes_its_visible_zone_with_a_private_timer() {
        let mut game = Match::new(
            &[(Team::Radiant, HeroId::RIKI), (Team::Dire, HeroId::AXE)],
            false,
        );
        let center = ARENA + Vec2::from_ints(200, 0);
        let smoke = AbilityId::SMOKE_SCREEN;
        let slot = game.learn(0, smoke);
        game.cast(0, slot, Target::Pos(center));
        assert!(game.wait_for(SECOND, |game| has_effect(
            game.hero(1),
            EffectId::RIKI_SMOKE_SCREEN
        )));
        let zone = |seat: usize| {
            game.views[seat]
                .ground_zones
                .iter()
                .find(|zone| zone.ability == smoke && zone.center == center && zone.radius == 400)
        };
        let own = zone(0).map(|zone| zone.remaining_ticks);
        let enemy = zone(1).map(|zone| zone.remaining_ticks);

        assert!(
            // riki_smoke_screen AbilityDuration at rank one: 4.5 s.
            own == Some(135) && enemy == Some(0),
            "Smoke Screen should publish the visible zone with a timer for its team: Radiant={own:?}, Dire={enemy:?}"
        );
    }

    #[test]
    fn travelling_spell_projectiles_are_published_in_snapshots_and_replay() {
        let cases = [
            ("Illusory Orb", HeroId::PUCK, AbilityId::ILLUSORY_ORB),
            ("Rocket Flare", HeroId::RATTLETRAP, AbilityId::ROCKET_FLARE),
            ("Sonic Wave", HeroId::QUEEN_OF_PAIN, AbilityId::SONIC_WAVE),
        ];
        let mut actual = Vec::new();
        for (name, hero, ability) in cases {
            let mut game = Match::new(&[(Team::Radiant, hero), (Team::Dire, HeroId::AXE)], true);
            let aim = ARENA + Vec2::from_ints(650, 0);
            game.cheat(0, Cheat::AllVision { on: true });
            game.place(1, aim);
            let aim = game.hero(1).pos;
            let slot = game.learn(0, ability);
            let order = if hero == HeroId::PUCK {
                Target::Vector {
                    start: aim,
                    end: aim + (aim - game.hero(0).pos),
                }
            } else {
                Target::Pos(aim)
            };
            game.cast(0, slot, order);
            let in_flight = |view: &WorldView| {
                view.projectiles
                    .iter()
                    .any(|projectile| projectile.inflictor == Some(Inflictor::Ability(ability)))
            };
            let mut live = in_flight(&game.views[0]);
            for _ in 0..2 * SECOND {
                game.advance(1);
                live |= in_flight(&game.views[0]);
            }
            assert!(damage_count(&game, 1, ability) > 0, "setup: {name} hit Axe");
            let path = std::env::temp_dir().join(format!(
                "bota-parity-shard-10-{}-{}.brp",
                std::process::id(),
                ability.0
            ));
            let mut writer = ReplayWriter::create(&path, None).expect("create replay");
            for record in game.game.take_records() {
                writer.record(&record);
            }
            assert!(!writer.finish(), "replay was truncated");
            let records = common::replay_records(&path);
            std::fs::remove_file(path).expect("remove replay fixture");
            let mut projector = TeamProjector::new(Team::Radiant);
            let (mut replay, mut team_replay) = (false, false);
            for record in records {
                let team_view = projector.project_record(&record);
                if let ReplayRecord::Msg(ServerMsg::Snapshot { view }) = &record {
                    replay |= in_flight(view);
                    if let Some(ServerMsg::Snapshot { view }) = team_view {
                        team_replay |= in_flight(&view);
                    }
                }
            }
            actual.push((name, live, replay, team_replay));
        }
        assert!(
            actual
                .iter()
                .all(|&(_, live, replay, team_replay)| live && replay && team_replay),
            "expected in-flight spell projectiles (ability, live, replay, replay POV): {actual:?}"
        );
    }

    #[test]
    fn frog_spike_damage_arrives_after_the_activation_tick() {
        let cases = [
            (
                NeutralKind::Froglet,
                bota_core::NeutralAbility::ArmOfTheDeep,
            ),
            (
                NeutralKind::GrownFrog,
                bota_core::NeutralAbility::TendrilsOfTheDeep,
            ),
        ];
        let mut delays = Vec::new();
        for (kind, spell) in cases {
            // Dota 7.38+: Froglet/GrownFrog spike AI requires >= 3 enemies in crowd radius.
            let mut game = Match::new(
                &[
                    (Team::Radiant, HeroId::AXE),
                    (Team::Radiant, HeroId::SVEN),
                    (Team::Radiant, HeroId::LION),
                    (Team::Dire, HeroId::PUDGE),
                ],
                false,
            );
            game.place(1, ARENA + Vec2::from_ints(0, 80));
            game.place(2, ARENA + Vec2::from_ints(0, -80));
            game.place(3, ARENA + Vec2::from_ints(1200, 400));
            game.cheat(0, Cheat::AllVision { on: true });
            game.cheat(0, Cheat::StartGame);
            game.game
                .world_mut()
                .spawn_neutral(kind, ARENA + Vec2::from_ints(230, 0), 0, 0);
            let ability = spell.id();
            let mut cast_tick = None;
            let mut hit_tick = None;
            for _ in 0..(3 * SECOND) {
                let previous = game.events[0].len();
                game.advance(1);
                for event in &game.events[0][previous..] {
                    match event {
                        EventKind::AbilityCast { ability: cast, .. } if *cast == ability => {
                            cast_tick = Some(game.game.tick());
                        }
                        EventKind::Damaged {
                            inflictor: Some(Inflictor::Ability(hit)),
                            target,
                            amount,
                            ..
                        } if *hit == ability && *target == game.hero(0).id && *amount > 0 => {
                            hit_tick = Some(game.game.tick());
                        }
                        _ => {}
                    }
                }
                if cast_tick.is_some() && hit_tick.is_some() {
                    break;
                }
            }
            let cast = cast_tick.expect("setup: the frog cast its spikes");
            let hit = hit_tick.expect("setup: the spikes hit Axe");
            delays.push((kind, hit - cast));
        }
        assert!(
            delays.iter().all(|&(_, delay)| delay > 0),
            "frog spikes should deal damage after the cast's activation tick (creep, delay): {delays:?}"
        );
    }
}

mod shard_11 {
    use super::common;

    use bota_core::{DOTA_ID, NeutralAbility, NeutralKind, item_by_key, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EntityId, EventKind, HeroId, ItemId, ItemSlot, Order,
        OutgoingOrder, RejectReason, RulePreset, ServerMsg, SlotId, Target, Team, UnitView, Vec2,
        WorldView,
    };
    use bota_server::{game::OrderDelay, local::LocalMatch};

    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    struct Match {
        game: LocalMatch,
        streams: Vec<Vec<ServerMsg>>,
        events: Vec<Vec<EventKind>>,
    }

    impl Match {
        fn new(picks: &[(Team, HeroId)], all_vision: bool, recorded: bool) -> Self {
            let teams: Vec<_> = picks.iter().map(|&(team, _)| team).collect();
            let mut config = common::match_config_preset(DOTA_ID, RulePreset::Default, &teams);
            config.immortal_heroes = false;
            config.neutral_items = true;
            for (pick, &(_, hero)) in config.picks.iter_mut().zip(picks) {
                pick.hero = hero;
            }
            let delays = vec![OrderDelay::NONE; picks.len()];
            let (game, streams) = if recorded {
                LocalMatch::new_recorded(&config, &delays)
            } else {
                LocalMatch::new(&config, &delays)
            }
            .expect("start lockstep match");
            let mut battle = Self {
                game,
                streams,
                events: vec![Vec::new(); picks.len()],
            };
            battle.cheat(0, Cheat::CreepSpawning { on: false });
            if all_vision {
                battle.cheat(0, Cheat::AllVision { on: true });
            }
            battle
        }

        fn step_many(&mut self, orders: &[(usize, OutgoingOrder)]) {
            let mut batches: Vec<Vec<OutgoingOrder>> = vec![Vec::new(); self.streams.len()];
            for &(seat, outgoing) in orders {
                batches[seat].push(outgoing);
            }
            let refs: Vec<&[OutgoingOrder]> = batches.iter().map(Vec::as_slice).collect();
            self.streams = self.game.step(&refs).expect("advance lockstep match");
            for (seat, stream) in self.streams.iter().enumerate() {
                for message in stream {
                    if let ServerMsg::Events { events, .. } = message {
                        self.events[seat].extend_from_slice(events);
                    }
                }
            }
        }

        fn step(&mut self, order: Option<(usize, OutgoingOrder)>) {
            match order {
                Some(pair) => self.step_many(&[pair]),
                None => self.step_many(&[]),
            }
        }

        fn outgoing(&self, unit: Option<EntityId>, order: Order) -> OutgoingOrder {
            let tick = self.game.tick();
            OutgoingOrder {
                seq: tick,
                seen: tick,
                unit,
                order,
                queue: false,
            }
        }

        fn send(&mut self, seat: usize, unit: Option<EntityId>, order: Order) -> Vec<RejectReason> {
            let outgoing = self.outgoing(unit, order);
            self.step(Some((seat, outgoing)));
            self.streams[seat]
                .iter()
                .filter_map(|message| match message {
                    ServerMsg::OrderRejected { reason, .. } => Some(*reason),
                    _ => None,
                })
                .collect()
        }

        fn order(&mut self, seat: usize, unit: Option<EntityId>, order: Order) {
            let rejected = self.send(seat, unit, order);
            assert!(
                rejected.is_empty(),
                "setup order {order:?} refused: {rejected:?}"
            );
        }

        fn cheat(&mut self, seat: usize, cheat: Cheat) {
            self.order(seat, None, Order::Cheat { cheat });
        }

        fn advance(&mut self, ticks: u32) {
            for _ in 0..ticks {
                self.step(None);
            }
        }

        fn view(&self, seat: usize) -> &WorldView {
            self.streams[seat]
                .iter()
                .find_map(|message| match message {
                    ServerMsg::Snapshot { view } => Some(view),
                    _ => None,
                })
                .expect("seat receives a snapshot")
        }

        fn handle(&self, viewer: usize, seat: usize) -> EntityId {
            self.view(viewer)
                .player(SlotId(seat as u8))
                .and_then(|player| player.unit)
                .expect("hero is visible")
        }

        fn hero(&self, seat: usize) -> &UnitView {
            self.view(seat)
                .unit(self.handle(seat, seat))
                .expect("seat sees its hero")
        }

        fn place(&mut self, offsets: &[(i32, i32)]) {
            for (seat, &(x, y)) in offsets.iter().enumerate() {
                self.cheat(
                    seat,
                    Cheat::Teleport {
                        at: ARENA + Vec2::from_ints(x, y),
                    },
                );
            }
            self.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
        }

        fn slot(unit: &UnitView, ability: AbilityId) -> AbilitySlot {
            let slot = unit
                .abilities
                .iter()
                .position(|held| held.id == ability)
                .unwrap_or_else(|| panic!("setup ability {ability:?} missing"));
            AbilitySlot(slot as u8)
        }

        fn give(&mut self, seat: usize, id: ItemId) -> ItemSlot {
            self.cheat(seat, Cheat::Item { item: id });
            let slot = self
                .hero(seat)
                .items
                .iter()
                .position(|item| item.is_some_and(|item| item.id == id))
                .expect("setup item is in the inventory");
            ItemSlot(slot as u8)
        }

        fn give_key(&mut self, seat: usize, key: &str) -> ItemSlot {
            let id = item_by_key(key).unwrap_or_else(|| panic!("unknown item key {key}"));
            self.give(seat, id)
        }

        fn use_item(&mut self, seat: usize, slot: ItemSlot, target: Target) {
            self.order(seat, None, Order::Use { slot, target });
        }

        fn dominate_neutral(
            &mut self,
            seat: usize,
            kind: NeutralKind,
            at: Vec2,
            ancient: bool,
        ) -> (bota_server::engine::Entity, EntityId) {
            let raw = self.game.world_mut().spawn_neutral(kind, at, 0, 0);
            self.advance(1);
            let helm_key = if ancient {
                "item_helm_of_the_overlord"
            } else {
                "item_helm_of_the_dominator"
            };
            let helm = self.give_key(seat, helm_key);
            let handle = self.game.handle_of(seat, raw).expect("neutral visible");
            common::face_hero(&mut self.game, seat, at);
            self.use_item(seat, helm, Target::Unit(handle));
            self.advance(3);
            let handle = self
                .game
                .handle_of(seat, raw)
                .expect("dominated neutral visible");
            let unit = self.view(seat).unit(handle).expect("dominated neutral");
            assert_eq!(
                unit.team,
                self.hero(seat).team,
                "setup: {helm_key} took control of the neutral"
            );
            // Start the travel measurement at full health to exclude fractional regeneration.
            let side = unit.team;
            for other in 0..self.streams.len() {
                if self.hero(other).team != side {
                    self.cheat(
                        other,
                        Cheat::SetPools {
                            health: 100,
                            mana: 100,
                        },
                    );
                }
            }
            (raw, handle)
        }
    }

    // =============================================================================
    // Cross-System, Client-Server Legality, and Systemic Water-Check Parity
    // =============================================================================

    // =============================================================================
    // Frog Neutral Creeps (7.42a)
    // =============================================================================

    #[test]
    fn ancient_frog_congregation_of_the_deep_fires_traveling_projectiles() {
        let mut battle = Match::new(
            &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::LINA)],
            true,
            false,
        );
        // Place Ancient Frog at ARENA facing +x (default facing 0) and enemy Lina 270 units ahead
        // (within the 300-unit range, well outside the 100-unit projectile width at origin).
        battle.place(&[(0, 350), (270, 0)]);
        // Before 15:00 the Frog spawns with rank one. Helm of the Overlord’s
        // creep_ability_level_increase raises it to rank two on domination.
        let (_raw, frog) = battle.dominate_neutral(0, NeutralKind::AncientFrog, ARENA, true);

        let lina_before = battle.hero(1).hp;

        let unit = battle.view(0).unit(frog).expect("dominated Ancient Frog");
        let ability = NeutralAbility::CongregationsOfTheDeep.entry().def.id;
        let slot = Match::slot(unit, ability);
        assert_eq!(unit.abilities[slot.0 as usize].level, Some(2));
        battle.order(
            0,
            Some(frog),
            Order::Cast {
                slot,
                target: Target::None,
            },
        );
        // Cast point is 0.3s (9 ticks). Advance 10 ticks so the cast has just completed and launched
        // its 6 radial projectiles at speed 725 u/s (~24 units traveled in 1 tick, far short of 270).
        battle.advance(10);
        let cd_after_cast = battle
            .view(0)
            .unit(frog)
            .expect("dominated Ancient Frog")
            .abilities[slot.0 as usize]
            .cooldown_left;
        assert!(
            cd_after_cast > 0,
            "setup: Congregation of the Deep finished casting (cooldown_left={cd_after_cast})"
        );

        let lina_on_cast = battle.hero(1).hp;
        let lina_stunned_on_cast =
            (battle.hero(1).statuses.bits & bota_proto::StatusFlags::STUNNED) != 0;
        assert!(
            lina_on_cast == lina_before && !lina_stunned_on_cast,
            "Congregation of the Deep launches traveling projectiles at speed 725 u/s and must not hit an enemy 270 units away instantaneously on cast completion (hp {lina_before} -> {lina_on_cast}, stunned={lina_stunned_on_cast})"
        );

        // After another 16 ticks (~0.53s total travel), the 725 u/s projectile reaches 270 units.
        battle.advance(16);
        let lina = battle.hero(1).id;
        let damage: Vec<_> = battle.events[1]
            .iter()
            .filter_map(|event| match event {
                bota_proto::EventKind::Damaged {
                    target,
                    amount,
                    inflictor: Some(bota_proto::Inflictor::Ability(id)),
                    ..
                } if *target == lina && *id == ability => Some(*amount),
                _ => None,
            })
            .collect();
        // Rank-two Congregation damage is 275 Magical; Lina's 28 INT gives 28.5% MR.
        assert_eq!(damage, [197]);
    }

    // =============================================================================
    // Shard 11 Items (7.42a)
    // =============================================================================

    // =============================================================================
    // Hero 1: Ringmaster (7.42a)
    // =============================================================================

    // =============================================================================
    // Hero 2: Rubick (7.42a)
    // =============================================================================

    // =============================================================================
    // Hero 3: Sand King (7.42a)
    // =============================================================================

    // =============================================================================
    // Hero 4: Shadow Demon (7.42a)
    // =============================================================================

    // =============================================================================
    // Hero 5: Shadow Shaman (7.42a)
    // =============================================================================

    // =============================================================================
    // Hero 6: Timbersaw / Shredder (7.42a)
    // =============================================================================

    // =============================================================================
    // Hero 7: Silencer (7.42a)
    // =============================================================================

    // =============================================================================
    // Hero 8: Wraith King (7.42a)
    // =============================================================================
}

mod shard_13 {
    use super::common;

    use bota_core::{DOTA_ID, NeutralAbility, NeutralKind, item_by_key, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EntityId, EventKind, HeroId, Inflictor, ItemSlot, Order,
        OutgoingOrder, RejectReason, ServerMsg, Target, Team, UnitView, Vec2, WorldView,
    };

    use bota_server::{game::OrderDelay, local::LocalMatch};

    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    struct Match {
        game: LocalMatch,
        views: Vec<WorldView>,
        events: Vec<EventKind>,
    }

    impl Match {
        fn start(picks: &[(Team, HeroId)]) -> Self {
            Self::start_with_recording(picks, false)
        }

        fn start_with_recording(picks: &[(Team, HeroId)], recorded: bool) -> Self {
            let teams: Vec<_> = picks.iter().map(|&(team, _)| team).collect();
            let mut config = common::match_config(DOTA_ID, &teams);
            for (pick, &(_, hero)) in config.picks.iter_mut().zip(picks) {
                pick.hero = hero;
            }
            config.immortal_heroes = false;
            let start = if recorded {
                LocalMatch::new_recorded
            } else {
                LocalMatch::new
            };
            let (game, streams) =
                start(&config, &vec![OrderDelay::NONE; picks.len()]).expect("start local match");
            let mut scenario = Self {
                game,
                views: Vec::new(),
                events: Vec::new(),
            };
            scenario.observe(streams);
            scenario.cheat(0, Cheat::CreepSpawning { on: false });
            scenario
        }

        fn observe(&mut self, streams: Vec<Vec<ServerMsg>>) {
            for (seat, stream) in streams.into_iter().enumerate() {
                for message in stream {
                    match message {
                        ServerMsg::Snapshot { view } if seat == self.views.len() => {
                            self.views.push(view)
                        }
                        ServerMsg::Snapshot { view } => self.views[seat] = view,
                        ServerMsg::Events { events, .. } if seat == 0 => self.events.extend(events),
                        _ => {}
                    }
                }
            }
        }

        fn order_for(
            &mut self,
            seat: usize,
            unit: Option<EntityId>,
            order: Order,
        ) -> Vec<RejectReason> {
            let tick = self.game.tick();
            let sent = [OutgoingOrder {
                seq: tick,
                seen: tick,
                unit,
                order,
                queue: false,
            }];
            let mut orders = vec![&[][..]; self.views.len()];
            orders[seat] = &sent;
            let streams = self.game.step(&orders).expect("step with order");
            let rejected = streams[seat]
                .iter()
                .filter_map(|message| match message {
                    ServerMsg::OrderRejected { reason, .. } => Some(*reason),
                    _ => None,
                })
                .collect();
            self.observe(streams);
            rejected
        }

        fn order(&mut self, seat: usize, order: Order) {
            let rejected = self.order_for(seat, None, order);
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
            self.order(
                seat,
                Order::Move {
                    target: Target::None,
                },
            );
        }

        fn advance(&mut self, ticks: u32) {
            let orders = vec![&[][..]; self.views.len()];
            for _ in 0..ticks {
                let streams = self.game.step(&orders).expect("advance local match");
                self.observe(streams);
            }
        }

        fn target(&self, viewer: usize, seat: usize) -> Target {
            let hero = self.game.hero_of(seat).expect("seat hero");
            Target::Unit(
                self.game
                    .handle_of(viewer, hero)
                    .expect("visible hero handle"),
            )
        }

        fn hero(&self, seat: usize) -> &UnitView {
            let Target::Unit(id) = self.target(seat, seat) else {
                unreachable!()
            };
            self.views[seat].unit(id).expect("hero in own snapshot")
        }

        fn give(&mut self, seat: usize, key: &str) -> ItemSlot {
            let item = item_by_key(key).expect("item in catalogue");
            self.cheat(seat, Cheat::Item { item });
            let slot = self
                .hero(seat)
                .items
                .iter()
                .position(|entry| entry.is_some_and(|held| held.id == item))
                .expect("item in inventory");
            ItemSlot(u8::try_from(slot).expect("inventory slot fits in u8"))
        }
    }

    fn ability_slot(unit: &UnitView, id: AbilityId) -> AbilitySlot {
        let slot = unit
            .abilities
            .iter()
            .position(|ability| ability.id == id)
            .expect("ability on unit");
        AbilitySlot(u8::try_from(slot).expect("ability slot fits in u8"))
    }

    fn dominate(scenario: &mut Match, kind: NeutralKind, offset: Vec2) -> EntityId {
        let helm = scenario.give(0, "item_helm_of_the_overlord");
        let location = scenario.hero(0).pos + offset;
        let neutral = scenario
            .game
            .world_mut()
            .spawn_neutral(kind, location, 0, 0);
        scenario.advance(1);
        let id = scenario
            .game
            .handle_of(0, neutral)
            .expect("neutral visible for Dominate");
        scenario.order(
            0,
            Order::Use {
                slot: helm,
                target: Target::Unit(id),
            },
        );
        scenario.advance(6);
        let id = scenario
            .game
            .handle_of(0, neutral)
            .expect("dominated neutral visible");
        assert_eq!(
            scenario.views[0].unit(id).expect("dominated neutral").team,
            Team::Radiant
        );
        id
    }

    #[test]
    fn dominated_snowball_shot_first_hits_after_its_cast_event() {
        fn ticks(kind: NeutralKind) -> (u32, u32) {
            let mut scenario =
                Match::start(&[(Team::Radiant, HeroId::CHEN), (Team::Dire, HeroId::AXE)]);
            scenario.place(0, ARENA);
            scenario.place(1, ARENA + Vec2::from_ints(580, 0));
            scenario.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
            let mage = dominate(&mut scenario, kind, Vec2::from_ints(80, 0));
            let snowball = NeutralAbility::SnowballShot.id();
            let slot = ability_slot(
                scenario.views[0]
                    .unit(mage)
                    .expect("controlled Snowball Shot caster in snapshot"),
                snowball,
            );
            let victim = scenario.target(0, 1);
            let Target::Unit(victim_id) = victim else {
                unreachable!()
            };
            scenario.events.clear();
            let rejected = scenario.order_for(
                0,
                Some(mage),
                Order::Cast {
                    slot,
                    target: victim,
                },
            );
            assert!(
                rejected.is_empty(),
                "Snowball Shot order rejected: {rejected:?}"
            );
            let mut cast_tick = None;
            let mut hit_tick = None;
            for _ in 0..60 {
                for event in scenario.events.drain(..) {
                    match event {
                        EventKind::AbilityCast {
                            caster, ability, ..
                        } if caster == mage && ability == snowball => {
                            cast_tick.get_or_insert(scenario.game.tick());
                        }
                        EventKind::Damaged {
                            source: Some(source),
                            target,
                            inflictor: Some(Inflictor::Ability(ability)),
                            ..
                        } if source == mage && target == victim_id && ability == snowball => {
                            hit_tick.get_or_insert(scenario.game.tick());
                        }
                        _ => {}
                    }
                }
                if hit_tick.is_some() && cast_tick.is_some() {
                    break;
                }
                scenario.advance(1);
            }
            let cast = cast_tick.expect("Snowball Shot cast resolved");
            let hit = hit_tick.expect("first snowball hit reached Axe");
            (cast, hit)
        }
        let times = [NeutralKind::WarpineRaider, NeutralKind::OdobenusFrostmage]
            .map(|kind| (kind, ticks(kind)));
        assert!(
            times.iter().all(|(_, (cast, hit))| hit > cast),
            "Snowball Shot must travel before its first hit: {times:?}"
        );
    }
}

mod shard_15 {
    use super::common;

    use bota_core::rules;
    use bota_proto::{
        AbilitySlot, Cheat, EntityId, EventKind, HeroId, Order, OutgoingOrder, Pick, RejectReason,
        RulePreset, ServerMsg, SlotId, Target, Team, UnitView, Vec2, WorldView,
    };
    use bota_server::{
        game::{Entity, MatchConfig, OrderDelay},
        local::LocalMatch,
    };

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

        /// Flat, tower-free arena with Radiant and Dire on opposite ends.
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
                    Team::Neutral | Team::Demo => Vec2::from_ints(8000, 5200),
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

        fn cast(&mut self, seat: usize, ability_key: &str, target: Target) {
            let slot = self.ability_slot(seat, ability_key);
            self.order(seat, Order::Cast { slot, target });
        }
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

    use bota_proto::{AbilityId, Inflictor};

    const HERO_ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    fn has_ability_damage(events: &[EventKind], ability: AbilityId, target_id: EntityId) -> bool {
        events.iter().any(|event| {
            matches!(
                event,
                EventKind::Damaged { target, inflictor: Some(Inflictor::Ability(key)), amount, .. }
                    if *target == target_id && *key == ability && *amount > 0
            )
        })
    }

    #[test]
    fn death_ward_can_be_ordered_to_attack_a_specific_enemy_hero() {
        let mut m = ParityHarness::new(
            &[
                (Team::Radiant, HeroId::WITCH_DOCTOR),
                (Team::Dire, HeroId::AXE),
                (Team::Dire, HeroId::SVEN),
            ],
            false,
            7,
            true,
        );
        m.level_and_max(0, 18);
        m.teleport(2, Vec2::from_ints(8400, 5000));
        let first = m.hero_id_as_seen_by(0, 1);
        let second = m.hero_id_as_seen_by(0, 2);
        let before: Vec<_> = m.views[0].units.iter().map(|unit| unit.id).collect();

        m.clear_facts();
        m.cast(0, "witch_doctor_death_ward", Target::Pos(HERO_ARENA));
        m.advance(30);
        assert!(
            has_ability_damage(&m.all_facts[0], AbilityId::DEATH_WARD, first),
            "setup: the channeled Death Ward automatically shoots nearer Axe"
        );
        let ward = m.views[0]
            .units
            .iter()
            .find(|unit| unit.team == Team::Radiant && !before.contains(&unit.id))
            .expect("the channeled Death Ward should expose a selectable unit to Witch Doctor")
            .id;

        m.clear_facts();
        let rejected = m.try_order_unit_reasons(
            0,
            Some(ward),
            Order::Attack {
                target: Target::Unit(second),
            },
        );
        assert!(
            rejected.is_empty(),
            "Death Ward should accept a direct attack order: {rejected:?}"
        );
        m.advance(40);
        assert!(
            has_ability_damage(&m.all_facts[0], AbilityId::DEATH_WARD, second),
            "Death Ward should switch its shots to the explicitly selected enemy Sven"
        );
    }
}
