//! Wave 4B of the canonical Dota 7.42a build 6997 parity corpus.

mod common;

mod shard_03 {
    use super::common;

    use bota_core::{DOTA_ID, item_by_key, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EntityId, EventKind, HeroId, Inflictor, ItemId, ItemSlot,
        Order, OutgoingOrder, RejectReason, ServerMsg, SlotId, Target, Team, UnitView, Vec2,
        WorldView,
    };
    use bota_server::{
        game::{Entity, ItemStack, NeutralSlot, OrderDelay},
        local::LocalMatch,
    };

    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    struct Match {
        game: LocalMatch,
        views: Vec<WorldView>,
        events: Vec<Vec<EventKind>>,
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
            let mut m = Self {
                game,
                views: Vec::new(),
                events: vec![Vec::new(); teams.len()],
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

        fn give(&mut self, seat: usize, item: ItemId) -> ItemSlot {
            self.cheat(seat, Cheat::Item { item });
            let slot = self
                .hero(seat)
                .items
                .iter()
                .position(|entry| entry.is_some_and(|entry| entry.id == item))
                .unwrap_or_else(|| panic!("seat {seat} lacks {item:?}"));
            ItemSlot(slot as u8)
        }

        fn use_item(&mut self, seat: usize, slot: ItemSlot, target: Target) {
            self.order(seat, Order::Use { slot, target });
        }

        fn equip_neutral(&mut self, seat: usize, key: &str, tier: u8) -> ItemId {
            let artifact = item_by_key(key).expect("neutral item ID");
            let enchantment = item_by_key("item_enhancement_brawny").expect("Brawny ID");
            let hero = self.game.hero_of(seat).expect("seat hero");
            let owner = SlotId(seat as u8);
            let tick = self.game.tick();
            self.game
                .world_mut()
                .inventory
                .get_mut(hero)
                .expect("inventory")
                .neutral = Some(NeutralSlot {
                artifact: ItemStack::granted(artifact, owner, tick, 0),
                enchantment: ItemStack::granted(enchantment, owner, tick, 0),
                tier,
            });
            self.wait(1);
            assert_eq!(
                self.hero(seat).neutral.expect("equipped neutral").artifact,
                artifact
            );
            artifact
        }
    }

    #[test]
    fn conjurers_catalyst_does_not_pool_spell_damage_across_enemies() {
        let mut m = Match::new(
            &[HeroId::ZEUS, HeroId::AXE, HeroId::SVEN],
            &[Team::Radiant, Team::Dire, Team::Dire],
        );
        let catalyst = m.equip_neutral(0, "item_conjurers_catalyst", 4);
        m.learn(0, AbilityId::LIGHTNING_BOLT);
        m.cast(0, AbilityId::LIGHTNING_BOLT, m.target(0, 1));
        m.wait(18);
        m.cheat(
            0,
            Cheat::RefreshHero {
                spells: true,
                health: true,
            },
        );
        m.cast(0, AbilityId::LIGHTNING_BOLT, m.target(0, 2));
        m.wait(18);
        let bolt_hits: Vec<_> = m.events[0]
            .iter()
            .filter_map(|event| match event {
                EventKind::Damaged {
                    inflictor: Some(Inflictor::Ability(AbilityId::LIGHTNING_BOLT)),
                    amount,
                    ..
                } => Some(*amount),
                _ => None,
            })
            .collect();
        assert!(
            matches!(bolt_hits.as_slice(), [first, second] if *first < 150 && *second < 150 && first + second >= 150),
            "two bolts must deal individually subthreshold damage: {bolt_hits:?}"
        );
        let procs = m.events[0].iter().filter(|event| matches!(event,
            EventKind::Damaged { inflictor: Some(Inflictor::Item(item)), .. } if *item == catalyst
        )).count();
        assert_eq!(
            procs, 0,
            "Conjurer's Catalyst needs 150 damage to the same target"
        );
    }

    #[test]
    fn conjurers_catalyst_uses_creep_tier_damage_when_a_lane_creep_overheats() {
        let mut m = Match::duel(HeroId::LINA, HeroId::AXE);
        let catalyst = m.equip_neutral(0, "item_conjurers_catalyst", 4);
        let creep = m.game.world_mut().spawn_creep(
            &bota_core::MELEE_CREEP,
            Team::Dire,
            ARENA + Vec2::from_ints(250, 110),
            1,
            0,
        );
        m.wait(1);
        let dagon = m.give(0, ItemId::DAGON);
        m.use_item(0, dagon, Target::Unit(m.handle(0, creep)));
        m.wait(10);
        let axe = m.hero(1).id;
        let hits: Vec<_> = m.events[1]
            .iter()
            .filter_map(|event| match event {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: Some(Inflictor::Item(id)),
                    ..
                } if *id == catalyst && *target == axe => Some(*amount),
                _ => None,
            })
            .collect();
        assert!(
            !hits.is_empty(),
            "overheating the Dire lane creep damaged nearby Axe"
        );
        let total: i32 = hits.iter().sum();
        assert!(
            total <= 40,
            "creep overload must use 20 base damage per 150-damage trigger even against a hero; total={total}, individual hits={hits:?}"
        );
    }
}

mod shard_05 {
    use super::common;

    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EntityId, EventKind, Fixed, HeroId, Order, OutgoingOrder,
        RejectReason, ServerMsg, Team, UnitView, WorldView,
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

        fn ability_slot(&self, seat: usize, ability: AbilityId) -> AbilitySlot {
            let slot = self
                .hero(seat)
                .abilities
                .iter()
                .position(|view| view.id == ability);
            AbilitySlot(u8::try_from(slot.expect("ability in hero's spell bar")).unwrap())
        }
    }

    #[test]
    fn eldwurms_edda_counts_learned_attribute_bonus_in_base_intelligence() {
        let mut game = Match::new(&[
            (Team::Radiant, HeroId::WINTER_WYVERN),
            (Team::Dire, HeroId::AXE),
        ]);
        game.cheat(0, Cheat::Levels { count: 16 });
        let before_learning = game.hero(0).attributes.intelligence;
        for _ in 0..4 {
            game.order(0, Order::LearnAttributeBonus);
        }
        let before_edda = game.hero(0).attributes.intelligence;
        assert_eq!(
            before_edda - before_learning,
            Fixed::from_int(8),
            "setup: learned four +2 attribute ranks"
        );
        let slot = game.ability_slot(0, AbilityId::ARCTIC_BURN);
        game.order(0, Order::Learn { slot });
        game.cheat(0, Cheat::StartGame);
        game.cheat(0, Cheat::SetGameTime { seconds: 601 });
        game.advance(1);
        game.order(0, Order::ConsumeEdda { slot });

        assert_eq!(
            game.hero(0).abilities[usize::from(slot.0)].level,
            Some(2),
            "setup: Edda upgraded Arctic Burn"
        );
        let gained = game.hero(0).attributes.intelligence - before_edda;
        assert_eq!(
            gained.to_int(),
            before_edda.to_int() / 4,
            "Eldwurm's Edda includes learned Attribute Bonus ranks in current base intelligence"
        );
    }
}

mod shard_06 {
    use super::common;

    use bota_core::{DOTA_ID, item_by_key, rules};
    use bota_proto::{
        Cheat, EntityId, EventKind, HeroId, ItemSlot, Order, OutgoingOrder, ServerMsg, SlotId,
        Target, Team, UnitView, Vec2, WorldView,
    };
    use bota_server::{
        game::{Entity, ItemStack, MatchConfig, NeutralSlot, OrderDelay},
        local::LocalMatch,
    };

    struct Match {
        game: LocalMatch,
        views: Vec<WorldView>,
        events: Vec<Vec<EventKind>>,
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

        fn hero(&self, seat: usize) -> &UnitView {
            let id = self.handle(seat, self.entity(seat));
            self.views[seat].unit(id).expect("hero in own view")
        }
    }

    #[test]
    #[rustfmt::skip]
    fn foragers_kit_cannot_grant_rewards_without_a_tree() {
        let mut config = Match::config(&[(Team::Radiant, HeroId::LINA), (Team::Dire, HeroId::AXE)]);
        config.neutral_items = true;
        let mut scenario = Match::start(&config, false);
        let position = (7500..=10000)
            .step_by(250)
            .flat_map(|x| {
                (4750..=8000)
                    .step_by(250)
                    .map(move |y| Vec2::from_ints(x, y))
            })
            .find(|&at| {
                let world = scenario.game.world();
                world.clearance.stands_clear(at) && world.trees.nearest(at, rules::units(300)).is_none()
            })
            .expect("map has an open spot without trees");
        scenario.place(0, position);
        let lina = scenario.entity(0);
        assert!(
            scenario
                .game
                .world()
                .trees
                .nearest(scenario.hero(0).pos, rules::units(250))
                .is_none(),
            "setup: no standing tree within the Forage tree radius"
        );
        let slot = SlotId(0);
        let tick = scenario.game.tick();
        let stack = |key| ItemStack::granted(item_by_key(key).expect("neutral item"), slot, tick, 0);
        let kit = stack("item_foragers_kit");
        scenario
            .game
            .world_mut()
            .inventory
            .get_mut(lina)
            .expect("Lina inventory")
            .neutral = Some(NeutralSlot {
            artifact: kit,
            enchantment: stack("item_enhancement_vital"),
            tier: 1,
        });
        scenario.advance(1);
        assert_eq!(
            scenario
                .hero(0)
                .neutral
                .expect("setup: neutral equipped")
                .artifact,
            kit.id
        );
        let gold = |scenario: &Match| {
            scenario.views[0]
                .player(slot)
                .expect("Lina seat")
                .gold
                .expect("own gold")
        };
        let before = gold(&scenario);
        let rejection = scenario.submit(
            0,
            Order::Use {
                slot: ItemSlot::NEUTRAL,
                target: Target::None,
            },
        );
        scenario.advance(30);
        let cooldown = scenario
            .hero(0)
            .neutral
            .expect("kit remains equipped")
            .cooldown_left;
        assert_eq!(
            (gold(&scenario) - before, cooldown),
            (0, 0),
            "Forager's Kit must neither grant gold nor start cooldown without a nearby forageable tree (order rejection: {rejection:?})"
        );
    }
}

mod shard_07 {
    use super::common;

    use bota_core::{DOTA_ID, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EntityId, EventKind, HeroId, Inflictor, Order,
        OutgoingOrder, RejectReason, ServerMsg, TalentSlot, Target, Team, UnitView, Vec2,
        WorldView,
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
                Order::Move {
                    target: Target::None,
                },
            );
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
    }

    #[test]
    fn magnus_shockwave_talent_extends_only_the_return_leg() {
        let mut game = Scenario::duel(HeroId::MAGNATAUR, HeroId::AXE);
        game.cheat(0, Cheat::AllVision { on: true });
        game.max_abilities(0);
        game.cheat(0, Cheat::Levels { count: 7 });
        game.order(
            0,
            Order::LearnTalent {
                talent: TalentSlot(7),
            },
        );
        let origin = game.hero(0).pos;
        game.place(1, origin + Vec2::from_ints(1510, 0));
        let aim = game.hero(1).pos;
        let distance = origin.distance_squared(aim);
        assert!(
            distance > (rules::units(1200 + 200) + game.hero(1).bound).squared_raw(),
            "setup: Axe is beyond the normal outward reach plus collision width"
        );
        let victim = game.handle(0, game.entity(1));
        let cast = game.cast_tick(
            0,
            AbilityId::SHOCKWAVE,
            Target::Pos(origin + Vec2::from_ints(800, 0)),
        );
        game.advance(35);
        let hits: Vec<_> = game.events[0]
            .iter()
            .filter_map(|(tick, event)| match event {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: Some(Inflictor::Ability(AbilityId::SHOCKWAVE)),
                    ..
                } if *target == victim => Some((*tick - cast, *amount)),
                _ => None,
            })
            .collect();

        assert!(
            hits.is_empty(),
            "the +200 return distance must not extend outgoing Shockwave to Axe; observed {hits:?}"
        );
    }
}

mod shard_08 {
    use super::common;

    use bota_core::{DOTA_ID, NeutralKind, effect_def, item_by_key, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, HeroId, Inflictor, ItemId,
        Order, OutgoingOrder, RejectReason, ServerMsg, Target, Team, UnitView, Vec2, WorldView,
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

        fn give(&mut self, seat: usize, key: &str) -> ItemId {
            let item = item_by_key(key).expect("catalogued item");
            self.cheat(seat, Cheat::Item { item });
            item
        }

        fn effect(&self, seat: usize, effect: EffectId) -> bool {
            self.hero(seat)
                .effects
                .iter()
                .any(|entry| entry.id == effect)
        }
    }

    #[test]
    fn morphling_scepter_echoes_a_copied_unit_target_spell() {
        let mut scenario = Match::new(
            &[
                (Team::Radiant, HeroId::MORPHLING),
                (Team::Dire, HeroId::SVEN),
            ],
            true,
        );
        scenario.level(0);
        scenario.level(1);
        scenario.place(0, ARENA);
        scenario.place(1, ARENA + Vec2::from_ints(400, 0));
        scenario.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 1);
        scenario.give(0, "item_ultimate_scepter");
        scenario.cast(0, AbilityId::MORPH, scenario.target(0, 1));
        scenario.advance(30);
        assert!(
            scenario.effect(0, EffectId::MORPH),
            "setup: Morph is active"
        );

        scenario.events[1].clear();
        scenario.cast(0, AbilityId::STORM_BOLT, scenario.target(0, 1));
        scenario.advance(65);
        let sven = scenario.hero(1).id;
        let damage: Vec<_> = scenario.events[1]
            .iter()
            .filter_map(|event| match event {
                EventKind::Damaged {
                    target,
                    inflictor: Some(Inflictor::Ability(AbilityId::STORM_BOLT)),
                    amount,
                    ..
                } if *target == sven => Some(*amount),
                _ => None,
            })
            .collect();
        assert!(!damage.is_empty(), "setup: copied Storm Hammer hit Sven");
        assert_eq!(
            damage.len(),
            3,
            "one copied Storm Hammer must land with two Scepter echoes: {damage:?}"
        );
    }

    #[test]
    fn shadow_fiend_first_requiem_line_applies_rank_one_base_fear_duration() {
        let mut scenario = Match::new(
            &[
                (Team::Radiant, HeroId::SHADOW_FIEND),
                (Team::Dire, HeroId::AXE),
            ],
            true,
        );
        scenario.cheat(0, Cheat::Levels { count: 5 });
        for ability in [AbilityId::RAZE_MID, AbilityId::REQUIEM] {
            scenario.order(
                0,
                Order::Learn {
                    slot: scenario.ability_slot(0, ability),
                },
            );
        }
        scenario.place(0, ARENA);
        scenario.place(1, ARENA + Vec2::from_ints(625, 0));
        scenario.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 1);
        let creep = scenario.game.world_mut().spawn_neutral(
            NeutralKind::RockGolem,
            ARENA + Vec2::from_ints(100, 0),
            0,
            0,
        );
        scenario.advance(1);
        scenario
            .game
            .world_mut()
            .health
            .get_mut(creep)
            .expect("Rock Golem health")
            .hp = bota_proto::Fixed::ONE;
        let target = Target::Unit(scenario.handle(0, creep));
        scenario.order(0, Order::Attack { target });
        for _ in 0..180 {
            if !scenario.game.world().entities.contains(creep) {
                break;
            }
            scenario.advance(1);
        }
        assert!(
            !scenario.game.world().entities.contains(creep),
            "setup: Shadow Fiend secured the last hit"
        );
        scenario.order(
            0,
            Order::Move {
                target: Target::None,
            },
        );
        scenario.cast(0, AbilityId::REQUIEM, Target::None);
        let mut fear = None;
        for _ in 0..100 {
            scenario.advance(1);
            fear = scenario
                .hero(1)
                .effects
                .iter()
                .find(|effect| {
                    effect_def(effect.id)
                        .is_some_and(|def| def.key == "modifier_nevermore_requiem_fear")
                })
                .and_then(|effect| effect.ticks_total);
            if fear.is_some() {
                break;
            }
        }
        assert!(fear.is_some(), "setup: a Requiem line feared Axe");
        assert_eq!(
            fear,
            Some(36),
            "the first rank-one Requiem line must apply 1.2 seconds of fear"
        );
    }

    #[test]
    fn nyx_scarab_metabolism_breaks_when_hit_by_a_lane_creep() {
        let mut scenario = Match::new(
            &[
                (Team::Radiant, HeroId::NYX_ASSASSIN),
                (Team::Dire, HeroId::AXE),
            ],
            true,
        );
        scenario.place(0, ARENA);
        scenario.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 120);
        let scarab = |scenario: &Match| {
            scenario.hero(0).effects.iter().any(|effect| {
                effect_def(effect.id)
                    .is_some_and(|def| def.key == "modifier_nyx_assassin_scarab_metabolism")
            })
        };
        assert!(
            scarab(&scenario),
            "setup: Scarab Metabolism is active before combat"
        );
        scenario.cheat(
            0,
            Cheat::CreateCreeps {
                enemy: true,
                at: ARENA + Vec2::from_ints(110, 0),
            },
        );
        let nyx = scenario.hero(0).id;
        let mut lane_creep_hit = false;
        for _ in 0..120 {
            scenario.events[0].clear();
            scenario.advance(1);
            if scenario.events[0].iter().any(|event| match event {
                EventKind::Damaged {
                    source: Some(source),
                    target,
                    amount,
                    ..
                } if *target == nyx && *amount > 0 => scenario.views[0]
                    .unit(*source)
                    .is_some_and(|unit| bota_core::kind_def(unit.kind).lane_creep),
                _ => false,
            }) {
                lane_creep_hit = true;
                break;
            }
        }
        assert!(lane_creep_hit, "setup: an enemy lane creep damaged Nyx");
        scenario.advance(1);
        assert!(
            !scarab(&scenario),
            "an ordinary enemy lane creep hit must break Scarab Metabolism"
        );
    }
}

mod shard_10 {
    use super::common;

    use bota_core::rules;
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EntityId, EventKind, HeroId, Inflictor, Order,
        OutgoingOrder, RejectReason, ServerMsg, Target, Team, UnitView, Vec2, WorldView,
    };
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

    #[test]
    fn primal_beast_rock_throw_hits_with_the_forward_fragment() {
        let mut game = Match::new(
            &[
                (Team::Radiant, HeroId::PRIMAL_BEAST),
                (Team::Dire, HeroId::CENTAUR),
                (Team::Dire, HeroId::AXE),
            ],
            false,
        );
        game.cheat(0, Cheat::AllVision { on: true });
        let impact = ARENA + Vec2::from_ints(700, 0);
        game.place(1, impact);
        let impact = game.hero(1).pos;
        game.place(2, impact + Vec2::from_ints(525, 0));
        game.cheat(0, Cheat::ToggleUpgrade { scepter: false });
        let rock = AbilityId::ROCK_THROW;
        let slot = game.ability_slot(0, rock);
        game.cast(0, slot, Target::Pos(impact));
        game.advance(3 * SECOND);

        assert!(
            damage_count(&game, 1, rock) > 0,
            "setup: the main rock hit Centaur"
        );
        let forward = damage_count(&game, 2, rock);
        assert!(
            forward > 0,
            "the forward Rock Throw fragment should hit Axe 525 units past impact: hits={forward}"
        );
    }
}

mod shard_11 {
    //! Dota 7.42a (build 6997) Shard 11 parity regressions through match orders,
    //! projected observations, and client legality checks.

    use super::common;

    use bota_core::{DOTA_ID, item_by_key, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EffectView, EntityId, EventKind, HeroId,
        Inflictor, ItemId, ItemSlot, Order, OutgoingOrder, RejectReason, RulePreset, ServerMsg,
        SlotId, Target, Team, UnitView, Vec2, WorldView,
    };
    use bota_server::{
        game::{ItemStack, NeutralSlot, OrderDelay},
        local::LocalMatch,
    };

    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    struct Match {
        game: LocalMatch,
        streams: Vec<Vec<ServerMsg>>,
        events: Vec<Vec<EventKind>>,
        hero_views: Vec<Option<UnitView>>,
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
                hero_views: vec![None; picks.len()],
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
                    match message {
                        ServerMsg::Events { events, .. } => {
                            self.events[seat].extend_from_slice(events)
                        }
                        ServerMsg::Snapshot { view } => {
                            if let Some(hero) = view
                                .player(SlotId(seat as u8))
                                .and_then(|player| player.unit)
                                .and_then(|id| view.unit(id))
                            {
                                self.hero_views[seat] = Some(hero.clone());
                            }
                        }
                        _ => {}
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

        fn hero(&self, seat: usize) -> UnitView {
            if let Some(hero) = self.view(seat).unit(self.handle(seat, seat)) {
                return hero.clone();
            }
            // A dead hero has a scoreboard row and no on-map snapshot.
            assert!(
                self.view(seat)
                    .player(SlotId(seat as u8))
                    .unwrap()
                    .respawn_left
                    > 0
            );
            let mut hero = self.hero_views[seat]
                .clone()
                .expect("previous hero snapshot");
            let entity = self.game.hero_of(seat).expect("hero entity survives death");
            hero.effects = self
                .game
                .world()
                .modifiers
                .get(entity)
                .into_iter()
                .flat_map(|mods| mods.active())
                .map(|held| EffectView {
                    effective_controls: 0,
                    id: held.kind.effect_id(),
                    ticks_left: held.ticks_left,
                    ticks_total: held.ticks_total,
                    inflictor: held.inflictor,
                    caster: None,
                    stacks: held.kind.stacks(),
                })
                .collect();
            hero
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

        fn level_up(&mut self, seat: usize, count: u8) {
            self.cheat(seat, Cheat::Levels { count });
        }

        fn learn(&mut self, seat: usize, ability: AbilityId) {
            let slot = Self::slot(&self.hero(seat), ability);
            self.cheat(seat, Cheat::LearnAbility { slot: slot.0 });
        }

        fn learn_n(&mut self, seat: usize, ability: AbilityId, ranks: u8) {
            for _ in 0..ranks {
                self.learn(seat, ability);
            }
        }

        fn slot(unit: &UnitView, ability: AbilityId) -> AbilitySlot {
            let slot = unit
                .abilities
                .iter()
                .position(|held| held.id == ability)
                .unwrap_or_else(|| panic!("setup ability {ability:?} missing"));
            AbilitySlot(slot as u8)
        }

        fn cast(&mut self, seat: usize, ability: AbilityId, target: Target) {
            let slot = Self::slot(&self.hero(seat), ability);
            self.order(seat, None, Order::Cast { slot, target });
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

        fn equip_artifact(&mut self, seat: usize, key: &str) -> ItemId {
            let artifact = item_by_key(key).expect("known artifact");
            let enchantment = item_by_key("item_enhancement_brawny").expect("known enchantment");
            let hero = self.game.hero_of(seat).expect("seated hero");
            let tick = self.game.tick();
            let grant = |item| ItemStack::granted(item, SlotId(seat as u8), tick, 0);
            self.game
                .world_mut()
                .inventory
                .get_mut(hero)
                .expect("hero inventory")
                .neutral = Some(NeutralSlot {
                artifact: grant(artifact),
                enchantment: grant(enchantment),
                tier: 1,
            });
            self.advance(1);
            artifact
        }

        fn use_artifact(&mut self, seat: usize, target: Target) {
            self.order(
                seat,
                None,
                Order::Use {
                    slot: ItemSlot::NEUTRAL,
                    target,
                },
            );
        }

        fn stand_still(&mut self, seat: usize) {
            self.order(
                seat,
                None,
                Order::Move {
                    target: Target::None,
                },
            );
        }

        fn gold(&self, seat: usize) -> i32 {
            self.view(seat)
                .player(SlotId(seat as u8))
                .and_then(|player| player.gold)
                .expect("own gold is public to the seat")
        }

        fn execute_with_laguna(&mut self, victim: usize) -> i32 {
            self.cheat(0, Cheat::Refresh);
            self.cheat(
                victim,
                Cheat::SetPools {
                    health: 1,
                    mana: 100,
                },
            );
            let target = self.handle(0, victim);
            let before = self.gold(0);
            let events_before = self.events[0].len();
            self.cast(0, AbilityId::LAGUNA_BLADE, Target::Unit(target));
            self.advance(30);
            assert!(
                self.view(victim)
                    .player(SlotId(victim as u8))
                    .unwrap()
                    .respawn_left
                    > 0,
                "setup: Laguna Blade killed the bounty target"
            );
            // Ledger gold changes net worth and can change the next ordinary kill bounty.
            let bounty = self.events[0][events_before..]
                .iter()
                .find_map(|event| match event {
                    EventKind::Died { unit, bounty, .. } if *unit == target => *bounty,
                    _ => None,
                })
                .expect("Laguna Blade kill reports its ordinary bounty");
            self.gold(0) - before - bounty
        }
    }

    fn ledger_match(enemies: &[HeroId], ledger: bool) -> Match {
        let mut picks = vec![(Team::Radiant, HeroId::LINA)];
        picks.extend(enemies.iter().map(|&hero| (Team::Dire, hero)));
        let mut battle = Match::new(&picks, true, false);
        battle.place(&[(-150, 0), (130, 0), (130, 130)][..picks.len()]);
        battle.learn(0, AbilityId::LAGUNA_BLADE);
        if ledger {
            let item = battle.equip_artifact(0, "item_red_ledger");
            battle.use_artifact(0, Target::None);
            assert!(battle.events[0].iter().any(|event| matches!(
                event, EventKind::ItemUsed { item: used, .. } if *used == item
            )));
        } else {
            battle.advance(2);
        }
        battle
    }

    // =============================================================================
    // Cross-System, Client-Server Legality, and Systemic Water-Check Parity
    // =============================================================================

    // =============================================================================
    // Frog Neutral Creeps (7.42a)
    // =============================================================================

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

    #[test]
    fn red_ledger_lists_two_targets_when_two_enemy_heroes_exist() {
        let enemies = [HeroId::AXE, HeroId::JUGGERNAUT];
        let mut plain = ledger_match(&enemies, false);
        let mut ledger = ledger_match(&enemies, true);
        let plain_gold = [plain.execute_with_laguna(1), plain.execute_with_laguna(2)];
        let ledger_gold = [ledger.execute_with_laguna(1), ledger.execute_with_laguna(2)];
        let rewards = [
            ledger_gold[0] - plain_gold[0],
            ledger_gold[1] - plain_gold[1],
        ];
        assert_eq!(
            rewards,
            [50, 50],
            "Most Wanted pays its base bounty for each of the two enemies"
        );
    }

    #[test]
    fn red_ledger_renews_an_exhausted_list_without_another_activation() {
        let enemies = [HeroId::AXE];
        let mut plain = ledger_match(&enemies, false);
        let mut ledger = ledger_match(&enemies, true);
        let first = ledger.execute_with_laguna(1) - plain.execute_with_laguna(1);
        assert_eq!(first, 50, "setup: the original Most Wanted payout");
        for battle in [&mut plain, &mut ledger] {
            battle.cheat(1, Cheat::Respawn);
            battle.place(&[(-150, 0), (130, 0)]);
        }
        let next = ledger.execute_with_laguna(1) - plain.execute_with_laguna(1);
        assert_eq!(
            next, 50,
            "Most Wanted automatically generates fresh bounties after the list is exhausted"
        );
    }

    #[test]
    fn ringmaster_tame_the_beasts_full_channel_deals_four_times_min_damage() {
        let mut battle = Match::new(
            &[
                (Team::Radiant, HeroId::RINGMASTER),
                (Team::Dire, HeroId::AXE),
            ],
            true,
            false,
        );
        battle.place(&[(0, 0), (260, 0)]);
        battle.stand_still(0);
        battle.stand_still(1);
        battle.level_up(0, 6);
        battle.learn_n(0, AbilityId::TAME_THE_BEASTS, 4);

        // At level 4, damage_min = 125; full 1.0s channel yields 4 * 125 = 500 base magical damage
        // (~366 after level-1 Axe's 25% base + 1.8% INT MR), whereas capping at unused damage_max = 480
        // yields at most ~351-353.
        let events_before = battle.events[0].len();
        battle.cast(
            0,
            AbilityId::TAME_THE_BEASTS,
            Target::Pos(ARENA + Vec2::from_ints(260, 0)),
        );
        battle.advance(60);

        let whip_dmg: i32 = battle.events[0][events_before..]
            .iter()
            .filter_map(|e| match e {
                EventKind::Damaged {
                    amount,
                    inflictor: Some(Inflictor::Ability(AbilityId::TAME_THE_BEASTS)),
                    ..
                } => Some(*amount),
                _ => None,
            })
            .sum();
        assert!(
            whip_dmg >= 360,
            "Level 4 full-channel Tame the Beasts must deal 4 * damage_min (500 raw -> ~366 after Axe's 26.8% MR), got {whip_dmg}"
        );
    }

    #[test]
    fn rubick_spell_steal_can_steal_pudge_rot_toggle() {
        let mut battle = Match::new(
            &[(Team::Radiant, HeroId::RUBICK), (Team::Dire, HeroId::PUDGE)],
            true,
            false,
        );
        battle.place(&[(0, 0), (450, 0)]);
        battle.level_up(0, 5);
        battle.learn(0, AbilityId::SPELL_STEAL);
        battle.learn(1, AbilityId::ROT);

        // Pudge toggles Rot on; Rot is stealable in Dota 7.42a.
        battle.cast(1, AbilityId::ROT, Target::None);
        battle.advance(5);
        assert!(
            battle.hero(1).effects.iter().any(|e| e.id == EffectId::ROT),
            "setup: Pudge toggled Rot on"
        );

        let pudge_handle = battle.handle(0, 1);
        battle.cast(0, AbilityId::SPELL_STEAL, Target::Unit(pudge_handle));
        battle.advance(35);

        let stole_rot = battle
            .hero(0)
            .abilities
            .iter()
            .any(|held| held.id == AbilityId::ROT);
        assert!(
            stole_rot,
            "Rubick's Spell Steal must be able to steal stealable toggle spells such as Pudge's Rot"
        );
    }

    #[test]
    fn rubick_curiosity_grants_permanent_stack_on_same_tick_cast_and_kill() {
        let mut battle = Match::new(
            &[
                (Team::Radiant, HeroId::RUBICK),
                (Team::Dire, HeroId::SLARDAR),
            ],
            true,
            false,
        );
        battle.place(&[(0, 0), (350, 0)]);
        battle.stand_still(0);
        battle.stand_still(1);
        battle.level_up(0, 5);
        battle.learn_n(0, AbilityId::FADE_BOLT, 4);
        battle.learn(1, AbilityId::GUARDIAN_SPRINT);

        // Drop Slardar to 1% HP so Fade Bolt kills him in one hit.
        battle.cheat(
            1,
            Cheat::SetPools {
                health: 1,
                mana: 100,
            },
        );
        battle.advance(2);
        let stacks_before = battle
            .hero(0)
            .effects
            .iter()
            .find(|e| e.id == EffectId::CURIOSITY)
            .and_then(|e| e.stacks)
            .unwrap_or(0);

        // Fade Bolt has a 0.1s (3-tick) cast point; Guardian Sprint is instant (0.0s cast point).
        // Cast Fade Bolt, advance 2 ticks, then cast Guardian Sprint on the exact tick Fade Bolt resolves
        // so Slardar triggers Curiosity and dies to Rubick's Fade Bolt on the same tick.
        let slardar_handle = battle.handle(0, 1);
        battle.cast(0, AbilityId::FADE_BOLT, Target::Unit(slardar_handle));
        battle.advance(2);
        battle.cast(1, AbilityId::GUARDIAN_SPRINT, Target::None);
        battle.advance(5);
        assert!(
            battle.view(1).player(SlotId(1)).unwrap().respawn_left > 0,
            "setup: Fade Bolt killed Slardar"
        );
        // Wait past the temporary Curiosity duration (20s = 600 ticks in 7.42a) so only permanent stacks remain.
        battle.advance(630);

        let permanent_stacks = battle
            .hero(0)
            .effects
            .iter()
            .find(|e| e.id == EffectId::CURIOSITY)
            .and_then(|e| e.stacks)
            .unwrap_or(0);
        assert!(
            permanent_stacks > stacks_before,
            "Rubick must retain a permanent Curiosity kill stack even when the enemy casts and dies on the same tick (before={stacks_before}, after={permanent_stacks})"
        );
    }

    #[test]
    fn shadow_shaman_scepter_shackles_ether_shock_radiates_from_shackled_target() {
        let mut battle = Match::new(
            &[
                (Team::Radiant, HeroId::SHADOW_SHAMAN),
                (Team::Dire, HeroId::AXE),
                (Team::Dire, HeroId::PUDGE),
                (Team::Dire, HeroId::LINA),
            ],
            true,
            false,
        );
        // Shadow Shaman at (0,0), Axe (shackled) at (300,0), Pudge at (300, 480), Lina at (300, -480):
        // Both Pudge and Lina are 480 units from Axe (inside the 600-radius Scepter radial burst),
        // yet 960 units apart from each other and outside a single directional Ether Shock cone from Shadow Shaman->Axe.
        battle.place(&[(0, 0), (300, 0), (300, 480), (300, -480)]);
        battle.stand_still(1);
        battle.stand_still(2);
        battle.stand_still(3);
        battle.level_up(0, 6);
        battle.learn_n(0, AbilityId::ETHER_SHOCK, 4);
        battle.learn_n(0, AbilityId::SHACKLES, 4);
        battle.give_key(0, "item_ultimate_scepter");
        battle.advance(2);

        let events_before = battle.events[0].len();
        let axe_handle = battle.handle(0, 1);
        let pudge_handle = battle.handle(0, 2);
        let lina_handle = battle.handle(0, 3);
        battle.cast(0, AbilityId::SHACKLES, Target::Unit(axe_handle));
        // Wait for Shackles cast point + >1.0s of channeling so Scepter Ether Shock triggers.
        battle.advance(55);

        let shock_hits: Vec<EntityId> = battle.events[0][events_before..]
            .iter()
            .filter_map(|e| match e {
                EventKind::Damaged {
                    target,
                    inflictor: Some(Inflictor::Ability(AbilityId::ETHER_SHOCK)),
                    ..
                } => Some(*target),
                _ => None,
            })
            .collect();
        assert!(
            shock_hits.contains(&pudge_handle) && shock_hits.contains(&lina_handle),
            "Scepter Shackles must fire Ether Shock radially in a 600 radius around the shackled unit, hitting both Pudge and Lina (hits={shock_hits:?}, axe={axe_handle:?}, pudge={pudge_handle:?}, lina={lina_handle:?})"
        );
    }

    #[test]
    fn shadow_shaman_fowl_play_does_not_prevent_necrophos_reapers_scythe_kill() {
        let mut battle = Match::new(
            &[
                (Team::Radiant, HeroId::SHADOW_SHAMAN),
                (Team::Dire, HeroId::NECROPHOS),
            ],
            true,
            false,
        );
        battle.place(&[(0, 0), (350, 0)]);
        battle.level_up(1, 5);
        battle.learn(1, AbilityId::REAPERS_SCYTHE);

        // Lower Shadow Shaman to 20% HP so Reaper's Scythe deals lethal damage.
        battle.cheat(
            0,
            Cheat::SetPools {
                health: 20,
                mana: 100,
            },
        );
        battle.advance(2);

        let ss_handle = battle.handle(1, 0);
        battle.cast(1, AbilityId::REAPERS_SCYTHE, Target::Unit(ss_handle));
        // Wait for cast point (0.45s) + Reaper's Scythe stun (1.5s) + damage tick.
        battle.advance(80);

        let respawn_left = battle.view(0).player(SlotId(0)).unwrap().respawn_left;
        let chickened = battle
            .hero(0)
            .effects
            .iter()
            .any(|e| e.id == EffectId::FOWL_PLAY_CHICKEN);
        assert!(
            respawn_left > 0 && !chickened,
            "Fowl Play must NOT prevent lethal damage from Necrophos's Reaper's Scythe (respawn_left={respawn_left}, chickened={chickened})"
        );
    }

    #[test]
    fn silencer_brain_drain_does_not_steal_item_bonus_intelligence_past_one_base_int() {
        let mut battle = Match::new(
            &[
                (Team::Radiant, HeroId::SILENCER),
                (Team::Dire, HeroId::PHANTOM_ASSASSIN),
            ],
            true,
            false,
        );
        battle.place(&[(0, 0), (300, 0)]);
        // Give Phantom Assassin (15 base INT at level 1) +25 bonus INT from Mystic Staff.
        battle.give_key(1, "item_mystic_staff");
        battle.advance(2);

        // Brain Drain steals 1 INT per nearby enemy hero death (max 14 from PA's 15 base INT so base INT >= 1).
        // Kill PA 16 times near Silencer; Silencer must cap at 14 stolen INT, never stealing from Mystic Staff's +25 INT.
        for _ in 0..16 {
            battle.cheat(1, Cheat::Suicide);
            battle.advance(3);
            battle.cheat(1, Cheat::Respawn);
            battle.place(&[(0, 0), (300, 0)]);
        }

        let stolen = battle
            .hero(0)
            .effects
            .iter()
            .find(|e| e.id == EffectId::BRAIN_DRAIN_GAIN)
            .and_then(|e| e.stacks)
            .unwrap_or(0);
        assert!(
            stolen <= 14,
            "Brain Drain can only steal base Intelligence (never reducing base INT below 1 or stealing item bonus INT), but stole {stolen} from a level-1 PA (base INT 15)"
        );
    }
}

mod shard_12 {
    use super::common;

    use bota_core::DOTA_ID;
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, HeroId, ModifierSpec, Order,
        OutgoingOrder, ServerMsg, Target, Team, UnitView, Vec2, WorldView,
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

        fn effect(&self, seat: usize, effect: EffectId) -> bool {
            self.hero(seat)
                .effects
                .iter()
                .any(|entry| entry.id == effect)
        }
    }

    fn east(distance: i32) -> Vec2 {
        ARENA + Vec2::from_ints(distance, 0)
    }

    #[test]
    fn snapfire_scatterblast_point_blank_increases_attack_slow_magnitude() {
        let mut game = Match::new(&[
            (Team::Radiant, HeroId::SNAPFIRE),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::AXE),
        ]);
        game.level(0);
        game.place(0, ARENA);
        game.place(1, east(300));
        game.place(2, east(510));
        for seat in [1, 2] {
            game.cheat(
                seat,
                Cheat::ApplyModifier {
                    target: Target::None,
                    spec: ModifierSpec {
                        attack_speed: 300,
                        ..ModifierSpec::NOMINAL
                    },
                    ticks: 300,
                },
            );
        }
        let near_before = game.hero(1).attack_speed;
        let far_before = game.hero(2).attack_speed;

        game.cast(0, AbilityId::SCATTERBLAST, Target::Pos(east(650)));
        game.advance(20);
        for seat in [1, 2] {
            assert!(
                game.effect(seat, EffectId::SNAPFIRE_SCATTERBLAST_SLOW),
                "setup: Axe {seat} is slowed"
            );
        }

        let near_slow = near_before - game.hero(1).attack_speed;
        let far_slow = far_before - game.hero(2).attack_speed;
        assert_eq!(
            near_slow * 2,
            far_slow * 3,
            "Point-blank Scatterblast must slow attacks 50% more, reductions were {near_slow} and {far_slow}"
        );
    }
}

mod shard_14 {
    use super::common;

    use bota_core::{DOTA_ID, NeutralKind, item_by_key};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, HeroId, Inflictor, ItemId,
        ItemSlot, Order, OutgoingOrder, RejectReason, ServerMsg, StatusFlags, Target, Team,
        UnitView, Vec2, WorldView,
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
            scenario.cheat(0, Cheat::AllVision { on: true });
            scenario
        }

        fn duel(radiant: HeroId, dire: HeroId) -> Self {
            let mut game = Self::new(&[(Team::Radiant, radiant), (Team::Dire, dire)]);
            game.place(0, ARENA);
            game.place(1, east(200));
            game.advance(bota_core::rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
            game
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
                .expect("visible unit handle")
        }

        fn target(&self, viewer: usize, seat: usize) -> Target {
            Target::Unit(self.handle(viewer, self.entity(seat)))
        }

        fn hero(&self, seat: usize) -> &UnitView {
            self.views[seat]
                .unit(self.handle(seat, self.entity(seat)))
                .expect("own hero")
        }

        fn cast_order(&self, seat: usize, ability: AbilityId, target: Target) -> Order {
            let slot = self
                .hero(seat)
                .abilities
                .iter()
                .position(|entry| entry.id == ability)
                .unwrap_or_else(|| panic!("setup ability {ability:?} missing from HUD"));
            Order::Cast {
                slot: AbilitySlot(u8::try_from(slot).expect("HUD slot")),
                target,
            }
        }

        fn cast(&mut self, seat: usize, ability: AbilityId, target: Target) {
            let order = self.cast_order(seat, ability, target);
            self.order(seat, order);
        }

        fn give(&mut self, seat: usize, key: &str) -> ItemId {
            let item = item_by_key(key).expect("catalogued item");
            self.cheat(seat, Cheat::Item { item });
            item
        }

        fn item_order(&self, seat: usize, item: ItemId, target: Target) -> Order {
            let slot = self
                .hero(seat)
                .items
                .iter()
                .position(|entry| entry.is_some_and(|entry| entry.id == item))
                .expect("item in inventory");
            Order::Use {
                slot: ItemSlot(u8::try_from(slot).expect("inventory slot")),
                target,
            }
        }

        fn use_item(&mut self, seat: usize, item: ItemId, target: Target) {
            let order = self.item_order(seat, item, target);
            self.order(seat, order);
        }

        fn has_effect(&self, seat: usize, effect: EffectId) -> bool {
            self.hero(seat)
                .effects
                .iter()
                .any(|entry| entry.id == effect)
        }

        fn cast_occurred(&self, seat: usize, ability: AbilityId) -> bool {
            let caster = self.hero(seat).id;
            self.events[seat].iter().any(|event| {
                matches!(event, EventKind::AbilityCast { caster: who, ability: what, .. }
                    if *who == caster && *what == ability)
            })
        }

        fn neutral(&mut self, kind: NeutralKind, at: Vec2) -> EntityId {
            let creep = self.game.world_mut().spawn_neutral(kind, at, u8::MAX, 0);
            self.advance(1);
            self.handle(0, creep)
        }
    }

    fn east(distance: i32) -> Vec2 {
        ARENA + Vec2::from_ints(distance, 0)
    }

    fn damage_to(events: &[EventKind], target_id: EntityId, ability: AbilityId) -> Vec<i32> {
        events
            .iter()
            .filter_map(|event| match event {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: Some(Inflictor::Ability(spell)),
                    ..
                } if *target == target_id && *spell == ability => Some(*amount),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn undying_bite_silences_and_turns_ranged_hero_melee_until_strong_dispel() {
        let mut game = Match::duel(HeroId::UNDYING, HeroId::DROW_RANGER);
        game.level(0);
        game.cheat(0, Cheat::ToggleUpgrade { scepter: false });
        let manta = game.give(1, "item_manta");
        let ranged = game.hero(1).attack_range;
        game.cast(0, AbilityId::UNDYING_BITE, game.target(0, 1));
        game.advance(20);
        assert!(
            game.cast_occurred(0, AbilityId::UNDYING_BITE),
            "setup: Bite resolved"
        );
        let before_dispel = (
            game.hero(1).statuses.bits & StatusFlags::SILENCED != 0,
            game.hero(1).attack_range < ranged,
        );
        game.use_item(1, manta, Target::None);
        game.advance(8);
        let after_dispel = (
            game.hero(1).statuses.bits & StatusFlags::SILENCED != 0,
            game.hero(1).attack_range < ranged,
        );
        assert_eq!(
            (before_dispel, after_dispel),
            ((true, true), (true, true)),
            "Bite's silence and melee conversion must survive Manta's basic dispel"
        );
    }

    #[test]
    fn undying_bite_kills_a_healthy_non_ancient_and_converts_it() {
        let mut game = Match::duel(HeroId::UNDYING, HeroId::AXE);
        game.place(1, east(1500));
        game.level(0);
        game.cheat(0, Cheat::ToggleUpgrade { scepter: false });
        let creep = game.neutral(NeutralKind::CentaurKhan, east(200));
        assert!(
            game.views[0].unit(creep).is_some_and(|unit| unit.hp > 600),
            "setup: healthy non-ancient Centaur"
        );
        game.cast(0, AbilityId::UNDYING_BITE, Target::Unit(creep));
        game.advance(24);
        assert!(
            game.cast_occurred(0, AbilityId::UNDYING_BITE),
            "setup: Bite resolved"
        );
        let killed = game.events[0]
            .iter()
            .any(|event| matches!(event, EventKind::Died { unit, .. } if *unit == creep));
        let zombie = game.views[0].units.iter().any(|unit| {
            unit.owner.is_some_and(|owner| owner.0 == 0)
                && unit.kind != bota_proto::UnitKind::Hero
                && unit.kind != bota_proto::UnitKind::Courier
                && unit.pos.within(east(200), bota_core::rules::units(220))
        });
        assert_eq!(
            (killed, zombie),
            (true, true),
            "Bite must instantly kill a non-ancient creep and produce a controllable zombie"
        );
    }

    #[test]
    fn undying_bite_heals_undying_for_the_damage_it_deals_to_a_hero() {
        let mut game = Match::duel(HeroId::UNDYING, HeroId::AXE);
        game.level(0);
        game.cheat(0, Cheat::ToggleUpgrade { scepter: false });
        game.cheat(
            0,
            Cheat::SetPools {
                health: 30,
                mana: 100,
            },
        );
        // Dota 7.42a: Bite lands an instant physical attack (+250 flat bonus) so Axe's innate
        // 16 melee damage block and attack damage spread apply before Axe's armor.
        let paid_min = bota_core::Damage::whole(250 + game.hero(0).attack_damage_min - 16)
            .mitigate(bota_proto::DamageKind::Physical, game.hero(1).armor, 0);
        let paid_max = bota_core::Damage::whole(250 + game.hero(0).attack_damage_max).mitigate(
            bota_proto::DamageKind::Physical,
            game.hero(1).armor,
            0,
        );
        game.cast(0, AbilityId::UNDYING_BITE, game.target(0, 1));
        game.advance(20);
        let target = game.handle(0, game.entity(1));
        let damage: i32 = damage_to(&game.events[0], target, AbilityId::UNDYING_BITE)
            .into_iter()
            .sum();
        assert!(
            (paid_min.ceil()..=paid_max.ceil()).contains(&damage),
            "Bite reports paid attack damage within [{}, {}], got {damage}",
            paid_min.ceil(),
            paid_max.ceil()
        );
        let undying = game.hero(0).id;
        let healed: i32 = game.events[0]
            .iter()
            .filter_map(|event| match event {
                EventKind::Healed {
                    target,
                    amount,
                    inflictor: Some(Inflictor::Ability(AbilityId::UNDYING_BITE)),
                    ..
                } if *target == undying => Some(*amount),
                _ => None,
            })
            .sum();
        assert!(
            (damage - 1..=damage).contains(&healed),
            "Bite heals for the exact damage it dealt (damage={damage}, healed={healed})"
        );
    }

    #[test]
    fn magic_missile_shard_bounce_uses_aether_lens_cast_range() {
        let mut game = Match::new(&[
            (Team::Radiant, HeroId::VENGEFUL_SPIRIT),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::PUDGE),
        ]);
        game.place(0, ARENA);
        game.place(1, east(200));
        game.place(2, east(780));
        game.level(0);
        game.cheat(0, Cheat::ToggleUpgrade { scepter: false });
        game.give(0, "item_aether_lens");
        let axe = game.handle(0, game.entity(1));
        let pudge = game.handle(0, game.entity(2));
        game.cast(0, AbilityId::MAGIC_MISSILE, Target::Unit(axe));
        game.advance(60);
        assert!(
            !damage_to(&game.events[0], axe, AbilityId::MAGIC_MISSILE).is_empty(),
            "setup: Magic Missile hits its primary target"
        );
        assert!(
            !damage_to(&game.events[0], pudge, AbilityId::MAGIC_MISSILE).is_empty(),
            "Shard Magic Missile must bounce to Pudge 580 units away with Aether Lens"
        );
    }

    #[test]
    fn poison_sting_can_finish_off_a_hero_after_venomancer_stops_attacking() {
        let mut game = Match::duel(HeroId::VENOMANCER, HeroId::AXE);
        game.level(0);
        let axe = game.hero(1).id;
        game.order(
            0,
            Order::Attack {
                target: game.target(0, 1),
            },
        );
        for _ in 0..40 {
            if game.has_effect(1, EffectId::VENOMANCER_POISON_STING) {
                break;
            }
            game.advance(1);
        }
        assert!(
            game.has_effect(1, EffectId::VENOMANCER_POISON_STING),
            "setup: Venomancer's attack applied Sting"
        );
        game.place(0, east(-1450));
        game.cheat(
            1,
            Cheat::SetPools {
                health: 1,
                mana: 100,
            },
        );
        let amount = u16::try_from(game.hero(1).hp - 2).expect("positive setup damage");
        game.cheat(
            1,
            Cheat::Damage {
                target: Target::None,
                amount,
                kind: bota_proto::DamageKind::Pure,
            },
        );
        game.advance(36);
        assert!(
            game.events[1]
                .iter()
                .any(|event| matches!(event, EventKind::Died { unit, .. } if *unit == axe)),
            "Poison Sting's next damage beat must kill a hero reduced to two HP"
        );
    }

    #[test]
    fn silent_as_the_grave_invisibility_is_independent_for_visage_and_his_familiars() {
        let mut game = Match::duel(HeroId::VISAGE, HeroId::AXE);
        game.place(1, east(1600));
        game.level(0);
        game.cheat(0, Cheat::ToggleUpgrade { scepter: true });
        game.cast(0, AbilityId::SUMMON_FAMILIARS, Target::None);
        game.advance(22);
        game.cast(0, AbilityId::SILENT_AS_THE_GRAVE, Target::None);
        game.advance(12);
        let familiar = game.views[0]
            .units
            .iter()
            .find(|unit| {
                unit.owner == Some(bota_proto::SlotId(0))
                    && unit
                        .effects
                        .iter()
                        .any(|entry| entry.id == EffectId::SILENT_AS_THE_GRAVE)
                    && unit.id != game.hero(0).id
            })
            .expect("setup: a familiar with Silent as the Grave")
            .id;
        assert_ne!(
            game.hero(0).statuses.bits & StatusFlags::INVISIBLE,
            0,
            "setup: Visage is invisible with Scepter"
        );
        assert_ne!(
            game.views[0].unit(familiar).unwrap().statuses.bits & StatusFlags::INVISIBLE,
            0,
            "setup: familiar is invisible"
        );
        game.place(1, east(520));
        let target = game.target(0, 1);
        let rejection = game.submit(0, Some(familiar), Order::Attack { target });
        assert_eq!(rejection, None, "setup: familiar accepts an attack order");
        for _ in 0..85 {
            if game.views[0].unit(familiar).unwrap().statuses.bits & StatusFlags::INVISIBLE == 0 {
                break;
            }
            game.advance(1);
        }
        assert_eq!(
            game.views[0].unit(familiar).unwrap().statuses.bits & StatusFlags::INVISIBLE,
            0,
            "setup: the familiar attacked and broke its own invisibility"
        );
        assert_ne!(
            game.hero(0).statuses.bits & StatusFlags::INVISIBLE,
            0,
            "A familiar attacking must preserve Visage's own Scepter invisibility"
        );
    }
}

mod shard_15 {
    use super::common;

    use bota_core::{item_by_key, rules};
    use bota_proto::{
        AbilitySlot, Cheat, EffectId, EntityId, EventKind, HeroId, ItemId, ItemSlot, Order,
        OutgoingOrder, Pick, RejectReason, RulePreset, ServerMsg, SlotId, Target, Team, UnitView,
        Vec2, WorldView,
    };
    use bota_server::{
        game::{Entity, MatchConfig, OrderDelay},
        local::LocalMatch,
    };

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

        fn duel(radiant: HeroId, dire: HeroId) -> Self {
            Self::new(
                &[(Team::Radiant, radiant), (Team::Dire, dire)],
                false,
                7,
                true,
            )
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
            // The source scenario selects the L20 spread talent in slot 4. The
            // imported 6997 tree places that talent in slot 5.
            let order = match order {
                Order::LearnTalent {
                    talent: bota_proto::TalentSlot(4),
                } if self.views[seat]
                    .player(bota_proto::SlotId(seat as u8))
                    .is_some_and(|player| player.hero == HeroId::WITCH_DOCTOR) =>
                {
                    let key = bota_core::Talent::MaledictSpread.key();
                    let tree = bota_core::hero_def(HeroId::WITCH_DOCTOR)
                        .unwrap()
                        .talents
                        .unwrap();
                    let index = tree
                        .iter()
                        .position(|talent| talent.key() == key)
                        .expect("Maledict spread talent");
                    Order::LearnTalent {
                        talent: bota_proto::TalentSlot(index as u8),
                    }
                }
                order => order,
            };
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

        fn use_item(&mut self, seat: usize, key: &str, target: Target) {
            let slot = self
                .find_item_slot_id(seat, item(key))
                .unwrap_or_else(|| panic!("item {key} missing on seat {seat}"));
            self.order(seat, Order::Use { slot, target });
        }

        fn cast(&mut self, seat: usize, ability_key: &str, target: Target) {
            let slot = self.ability_slot(seat, ability_key);
            self.order(seat, Order::Cast { slot, target });
        }
    }

    fn item(key: &str) -> ItemId {
        item_by_key(key).unwrap_or_else(|| panic!("unknown item key: {key}"))
    }

    fn effect(key: &str) -> EffectId {
        bota_core::EFFECTS
            .iter()
            .find(|d| d.key == key)
            .unwrap_or_else(|| panic!("unknown effect key: {key}"))
            .id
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

    mod heroes_b {
        use super::*;
        use bota_proto::{AbilityId, DamageKind, Fixed, Inflictor};

        const HERO_ARENA: Vec2 = Vec2::from_ints(8000, 5000);

        fn has_ability_damage(
            events: &[EventKind],
            ability: AbilityId,
            target_id: EntityId,
        ) -> bool {
            events.iter().any(|event| {
                matches!(
                    event,
                    EventKind::Damaged { target, inflictor: Some(Inflictor::Ability(key)), amount, .. }
                        if *target == target_id && *key == ability && *amount > 0
                )
            })
        }

        #[test]
        fn powershot_slow_weakens_after_passing_through_an_enemy() {
            let mut h = ParityHarness::new(
                &[
                    (Team::Radiant, HeroId::WINDRUNNER),
                    (Team::Dire, HeroId::AXE),
                    (Team::Dire, HeroId::AXE),
                ],
                false,
                17,
                true,
            );
            h.level_and_max(0, 5);
            let aim = h.hero(2).pos;
            let first_base = h.hero(1).move_speed;
            let second_base = h.hero(2).move_speed;
            h.cast(0, "windrunner_powershot", Target::Pos(aim));
            h.advance(43);
            assert!(h.has_effect(1, EffectId::POWERSHOT_SLOW));
            assert!(h.has_effect(2, EffectId::POWERSHOT_SLOW));
            let first = first_base - h.hero(1).move_speed;
            let second = second_base - h.hero(2).move_speed;
            assert!(
                first > second && second > Fixed::ZERO,
                "Powershot should slow the second enemy less: first={first:?}, second={second:?}"
            );
        }
        #[test]
        fn powershot_partial_channel_reduces_slow_magnitude() {
            let measure = |early: bool| {
                let mut h = ParityHarness::duel(HeroId::WINDRUNNER, HeroId::AXE);
                h.level_and_max(0, 5);
                let aim = h.hero(1).pos;
                let before = h.hero(1).move_speed;
                h.cast(0, "windrunner_powershot", Target::Pos(aim));
                if early {
                    h.advance(15);
                    h.order(
                        0,
                        Order::Move {
                            target: Target::None,
                        },
                    );
                }
                h.advance(if early { 10 } else { 40 });
                assert!(h.has_effect(1, EffectId::POWERSHOT_SLOW));
                before - h.hero(1).move_speed
            };
            let partial = measure(true);
            let full = measure(false);
            assert!(
                partial < full && partial > Fixed::ZERO,
                "Powershot should slow less on a partial channel: partial={partial:?}, full={full:?}"
            );
        }
        #[test]
        fn maledict_spread_talent_hits_nearby_heroes_on_a_living_targets_burst() {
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
            m.level_and_max(0, 19);
            m.level_and_max(1, 20);
            m.give(1, "item_vitality_booster");
            m.order(
                0,
                Order::LearnTalent {
                    talent: bota_proto::TalentSlot(4),
                },
            );
            m.teleport(2, Vec2::from_ints(8740, 5000));
            let primary = m.hero_id_as_seen_by(0, 1);
            let secondary = m.hero_id_as_seen_by(0, 2);
            let center = m.hero(1).pos;

            m.cast(0, "witch_doctor_maledict", Target::Pos(center));
            m.advance(18);
            assert!(m.has_effect(1, "modifier_maledict"), "setup: Axe is cursed");
            assert!(
                !m.has_effect(2, "modifier_maledict"),
                "setup: Sven is outside the cast area"
            );
            m.cheat(
                1,
                Cheat::Damage {
                    target: Target::None,
                    amount: 190,
                    kind: DamageKind::Pure,
                },
            );
            m.clear_facts();
            m.advance(145);
            assert!(m.hero(1).hp > 0, "setup: Axe survives the first burst");
            assert!(
                has_ability_damage(&m.all_facts[0], AbilityId::MALEDICT, primary),
                "setup: Maledict still damages Axe after the first burst interval"
            );

            assert!(
                has_ability_damage(&m.all_facts[0], AbilityId::MALEDICT, secondary),
                "Maledict's level-20 talent should send burst damage to nearby Sven while Axe is still alive"
            );
        }
        #[test]
        fn winters_curse_dispels_ghost_scepters_ethereal_buff() {
            let mut m = ParityHarness::duel(HeroId::WINTER_WYVERN, HeroId::AXE);
            m.level_and_max(0, 18);
            m.give(1, "item_ghost");
            m.use_item(1, "item_ghost", Target::None);
            assert!(
                m.has_effect(1, "modifier_ghost_state"),
                "setup: Axe is ethereal"
            );
            let target = m.hero_id_as_seen_by(0, 1);

            m.cast(0, "winter_wyvern_winters_curse", Target::Unit(target));
            m.advance(15);
            assert!(
                m.has_effect(1, EffectId::WINTERS_CURSE_AURA),
                "setup: Axe is cursed"
            );

            assert!(
                !m.has_effect(1, "modifier_ghost_state"),
                "Winter's Curse should dispel Ghost Scepter before freezing its primary target"
            );
        }
        #[test]
        fn wisp_spirits_retain_the_selected_radius_after_expiry_and_recast() {
            let mut m = ParityHarness::duel(HeroId::WISP, HeroId::AXE);
            m.teleport(1, Vec2::from_ints(10000, 5000));
            m.level_and_max(0, 18);
            let io = m.hero_entity(0);
            m.cast(0, "wisp_spirits", Target::None);
            m.advance(12);
            let default_radius = m
                .game
                .world_mut()
                .wisp_spirits_radius(io)
                .expect("setup: spirits orbit Io");

            m.cast(0, "wisp_spirits_in", Target::None);
            m.advance(60);
            let selected_radius = m
                .game
                .world_mut()
                .wisp_spirits_radius(io)
                .expect("setup: narrowed orbit persists");
            assert!(
                selected_radius < default_radius,
                "setup: Spirits In reduced the orbit radius"
            );
            m.advance(720);
            assert!(
                m.game.world_mut().wisp_spirits_radius(io).is_none(),
                "setup: first spirits expired"
            );
            m.cast(0, "wisp_spirits", Target::None);
            m.advance(12);
            let recast_radius = m
                .game
                .world_mut()
                .wisp_spirits_radius(io)
                .expect("setup: second spirits orbit Io");

            assert_eq!(
                recast_radius, selected_radius,
                "Spirits should remember the previous orbit radius after expiration"
            );
        }
        #[test]
        fn nimbus_keeps_its_interval_when_zeus_equips_octarine_core() {
            let count_strikes = |with_octarine| {
                let mut m = ParityHarness::duel(HeroId::ZEUS, HeroId::AXE);
                m.level_and_max(0, 18);
                m.level_and_max(1, 18);
                m.give(0, "item_ultimate_scepter");
                if with_octarine {
                    m.give(0, "item_octarine_core");
                }
                let axe_id = m.hero_id_as_seen_by(0, 1);

                m.clear_facts();
                m.cast(0, "zuus_cloud", Target::Pos(HERO_ARENA));
                m.advance(66);
                m.all_facts[0].iter().filter(|event| matches!(
                event, EventKind::Damaged { target, inflictor: Some(Inflictor::Ability(AbilityId::LIGHTNING_BOLT)), .. }
                    if *target == axe_id
            )).count()
            };
            let normal = count_strikes(false);
            let with_octarine = count_strikes(true);
            assert_eq!(
                normal, 1,
                "setup: the ordinary cloud struck once before its second scheduled pulse"
            );
            assert_eq!(
                with_octarine, normal,
                "Octarine Core should leave the Nimbus lightning interval unchanged"
            );
        }
        #[test]
        fn wisp_tether_uses_base_speed_floor_with_a_slower_ally_and_boots() {
            let mut m = ParityHarness::new(
                &[
                    (Team::Radiant, HeroId::WISP),
                    (Team::Radiant, HeroId::CRYSTAL_MAIDEN),
                    (Team::Dire, HeroId::AXE),
                ],
                false,
                7,
                true,
            );
            let slot = m.ability_slot(0, "wisp_tether");
            m.order(0, Order::Learn { slot });
            m.give(0, "item_boots");
            assert_eq!(
                m.hero(0).move_speed.to_int(),
                365,
                "setup: Io has Boots of Speed"
            );
            let maiden = m.hero_id_as_seen_by(0, 1);

            m.cast(0, "wisp_tether", Target::Unit(maiden));
            m.advance(10);
            assert!(
                m.has_effect(1, EffectId::WISP_TETHER_HASTE),
                "setup: Crystal Maiden is tethered"
            );
            assert_eq!(
                m.hero(1).move_speed.to_int(),
                296,
                "setup: rank-1 Tether hastes the slower ally"
            );
            assert_eq!(
                m.hero(0).move_speed.to_int(),
                320,
                "Io's Tether should use its base movement speed floor with slower Crystal Maiden"
            );
        }
    }
}
