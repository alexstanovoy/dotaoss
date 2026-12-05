//! Wave 1 of the canonical Dota 7.42a build 6997 parity corpus.

mod common;

mod shard_01 {
    use super::common;

    use bota_core::{DOTA_ID, item_by_key, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EffectView, EntityId, EventKind, Fixed, HeroId,
        Inflictor, ItemSlot, Order, OutgoingOrder, RejectReason, RulePreset, ServerMsg,
        StatusFlags, Target, Team, UnitView, Vec2, WorldView,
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

        fn level(&mut self, seat: usize) {
            self.cheat(seat, Cheat::Levels { count: 17 });
            self.cheat(seat, Cheat::MaxAbilities);
            self.cheat(seat, Cheat::Refresh);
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

        fn cast_at_hero(&mut self, seat: usize, ability: AbilityId, target: usize) {
            self.cast(seat, ability, Target::Unit(self.handle(seat, target)));
        }

        fn learn(&mut self, seat: usize, ability: AbilityId) {
            self.cheat(
                seat,
                Cheat::LearnAbility {
                    slot: self.slot(seat, ability).0,
                },
            );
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

        fn effect(&self, seat: usize, effect: EffectId) -> Option<EffectView> {
            self.hero(seat)
                .effects
                .iter()
                .find(|entry| entry.id == effect)
                .copied()
        }

        fn attack(&mut self, seat: usize, target: usize) {
            self.order(
                seat,
                Order::Attack {
                    target: Target::Unit(self.handle(seat, target)),
                },
            );
        }
    }

    #[test]
    fn antimage_counterspell_shard_spawns_illusion_on_hostile_item_reflection() {
        let mut m = Scenario::duel(HeroId::ANTIMAGE, HeroId::LINA);
        m.level(0);
        m.cheat(0, Cheat::ToggleUpgrade { scepter: false });
        let abyssal = m.item(1, "item_abyssal_blade");
        m.cast(0, AbilityId::COUNTERSPELL, Target::None);
        m.until(15, |m| m.effect(0, EffectId::COUNTERSPELL).is_some());
        let antimage_at = m.hero(0).pos;
        common::face_hero(&mut m.game, 1, antimage_at);
        m.use_item(1, abyssal, Target::Unit(m.handle(1, 0)));
        // Lina walks round an obstacle to Antimage and turns to face him before the cast starts:
        // two ticks later than when a cast took no facing.
        m.until(12, |m| m.hero(1).statuses.bits & StatusFlags::STUNNED != 0);
        assert_ne!(
            m.hero(1).statuses.bits & StatusFlags::STUNNED,
            0,
            "Overwhelm reflected"
        );
        assert_eq!(
            m.hero(0).statuses.bits & StatusFlags::STUNNED,
            0,
            "Counterspell blocked Overwhelm"
        );
        let copies = m
            .view(0)
            .units
            .iter()
            .filter(|unit| unit.hero == Some(HeroId::ANTIMAGE) && unit.id != m.hero(0).id)
            .count();
        assert_eq!(
            copies, 1,
            "reflected Overwhelm should create one Counterspell Shard illusion"
        );
    }

    #[test]
    fn arc_warden_spark_wraith_hits_through_linkens_without_consuming_it() {
        let mut m = Scenario::duel(HeroId::ARC_WARDEN, HeroId::LINA);
        m.learn(0, AbilityId::SPARK_WRAITH);
        let sphere = m.item(1, "item_sphere");
        let point = m.hero(1).pos;
        m.cast(0, AbilityId::SPARK_WRAITH, Target::Pos(point));
        m.advance(140);
        let struck = m.events[1].iter().any(|event| {
            matches!(
                event,
                EventKind::Damaged {
                    inflictor: Some(Inflictor::Ability(AbilityId::SPARK_WRAITH)),
                    ..
                }
            )
        });
        let cooldown = m.hero(1).items[usize::from(sphere.0)]
            .unwrap()
            .cooldown_left;
        assert_eq!(
            (struck, cooldown),
            (true, 0),
            "Spark Wraith is an area trap and leaves Linken's ready"
        );
    }

    #[test]
    fn bane_nightmare_accepts_vector_unit_aim() {
        let mut m = Scenario::duel(HeroId::BANE, HeroId::LINA);
        m.learn(0, AbilityId::NIGHTMARE);
        let start = m.hero(1).pos;
        let target = Target::VectorUnit {
            unit: m.handle(0, 1),
            end: Vec2 {
                x: start.x,
                y: start.y + Fixed::from_int(400),
            },
        };
        let rejected = m.issue(
            0,
            None,
            Order::Cast {
                slot: m.slot(0, AbilityId::NIGHTMARE),
                target,
            },
        );
        assert!(
            rejected.is_empty(),
            "Nightmare rejected vector unit aim: {rejected:?}"
        );
        m.advance(45);
        assert!(
            m.hero(1).pos.y > start.y,
            "Nightmare should walk in the chosen direction"
        );
    }

    #[test]
    fn abaddon_aphotic_shield_shard_does_not_return_blade_mail_reflection() {
        let mut m = Scenario::duel(HeroId::ABADDON, HeroId::LINA);
        m.place(0, Vec2::from_ints(8150, 5000));
        m.learn(0, AbilityId::APHOTIC_SHIELD);
        m.cheat(0, Cheat::ToggleUpgrade { scepter: false });
        m.item(1, "item_blade_mail");
        m.cast_at_hero(0, AbilityId::APHOTIC_SHIELD, 0);
        m.until(30, |m| m.effect(0, EffectId::APHOTIC_SHIELD).is_some());
        m.attack(0, 1);
        let victim = m.hero(1).id;
        m.until(45, |m| {
            m.events[1].iter().any(|event| {
                matches!(event,
                    EventKind::Damaged { target, inflictor: None, .. } if *target == victim
                )
            })
        });
        m.stop(0);
        m.advance(2);
        assert!(
            m.effect(0, EffectId::APHOTIC_SHIELD).is_some(),
            "reflection left the shield intact"
        );
        assert!(!m.events[1].iter().any(|event| matches!(event,
            EventKind::Damaged { target, inflictor: Some(Inflictor::Ability(AbilityId::APHOTIC_SHIELD)), .. }
                if *target == victim
        )), "Aphotic Shield returned damage received from Blade Mail");
    }

    #[test]
    fn dominated_forest_troll_high_priest_can_toggle_heal_autocast() {
        let mut m = Scenario::duel(HeroId::LINA, HeroId::AXE);
        let helm = m.item(0, "item_helm_of_the_dominator");
        let priest_kind = bota_core::NEUTRALS
            .iter()
            .find(|neutral| neutral.unit == "npc_dota_neutral_forest_troll_high_priest")
            .expect("Forest Troll High Priest")
            .kind;
        let entity =
            m.game
                .world_mut()
                .spawn_neutral(priest_kind, WEST + Vec2::from_ints(120, 0), 0, 0);
        m.advance(2);
        let priest = m.game.handle_of(0, entity).expect("priest visible");
        common::face_hero(&mut m.game, 0, WEST + Vec2::from_ints(120, 0));
        m.use_item(0, helm, Target::Unit(priest));
        let controlled = m.view(0).unit(priest).expect("dominated priest");
        assert_eq!(controlled.team, Team::Radiant);
        let heal = bota_core::NeutralAbility::Heal.id();
        let slot = controlled
            .abilities
            .iter()
            .position(|slot| slot.id == heal)
            .expect("Heal");
        let rejected = m.issue(
            0,
            Some(priest),
            Order::ToggleAuto {
                slot: AbilitySlot(slot as u8),
            },
        );
        assert!(
            rejected.is_empty(),
            "controlled High Priest rejected Heal autocast toggle: {rejected:?}"
        );
        let enabled = m.view(0).unit(priest).unwrap().abilities[slot].on;
        let rejected = m.issue(
            0,
            Some(priest),
            Order::ToggleAuto {
                slot: AbilitySlot(slot as u8),
            },
        );
        assert!(
            rejected.is_empty(),
            "second Heal autocast toggle rejected: {rejected:?}"
        );
        assert_ne!(m.view(0).unit(priest).unwrap().abilities[slot].on, enabled);
    }
}

mod shard_02 {
    use super::common;

    use bota_core::{DOTA_ID, NeutralAbility, NeutralKind, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EntityId, EventKind, HeroId, Order, OutgoingOrder,
        ServerMsg, StatusFlags, Target, Team, UnitView, Vec2, WorldView,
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
    fn chen_persuaded_fell_spirit_vex_silences_the_enemy_hero() {
        let mut duel = Duel::new(HeroId::CHEN, HeroId::SVEN);
        let creep = duel.persuade(NeutralKind::FelBeast);
        let vex = NeutralAbility::Vex.id();
        duel.cast(Some(creep), vex, Target::Unit(duel.hero_handle(0, 1)));
        duel.advance(35);
        duel.assert_cast(creep, vex);

        let control = duel.hero(1).statuses.bits & (StatusFlags::SILENCED | StatusFlags::DISARMED);
        assert_eq!(
            control,
            StatusFlags::SILENCED,
            "Vex must silence the target"
        );
    }
}

mod shard_03 {
    use super::common;

    use bota_core::{DOTA_ID, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, HeroId, ItemId, ItemSlot,
        Order, OutgoingOrder, RejectReason, ServerMsg, SlotId, Target, Team, UnitView, Vec2,
        WorldView,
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
    }

    #[test]
    fn dark_seer_wall_of_replica_accepts_a_vector_cast_order() {
        let mut m = Match::duel(HeroId::DARK_SEER, HeroId::AXE);
        m.cheat(0, Cheat::Levels { count: 5 });
        m.learn(0, AbilityId::WALL_OF_REPLICA);
        let slot = m.slot(0, AbilityId::WALL_OF_REPLICA);
        let start = m.hero(0).pos + Vec2::from_ints(250, 0);
        let end = start + Vec2::from_ints(250, 150);
        let rejected = m.try_order(
            0,
            Order::Cast {
                slot,
                target: Target::Vector { start, end },
            },
        );
        assert!(
            rejected.is_empty(),
            "Wall of Replica must accept vector targeting; rejections={rejected:?}"
        );
        m.wait(20);
        assert!(
            m.hero(0).abilities[usize::from(slot.0)].cooldown_left > 0,
            "Wall of Replica was cast"
        );
        let wall = m
            .game
            .world()
            .dark_seer
            .walls
            .last()
            .expect("active replica wall");
        assert!(
            wall.start.x.to_int().abs_diff(wall.end.x.to_int()) > 100,
            "the diagonal aim must rotate the replica wall away from the perpendicular to the cast line"
        );
    }

    #[test]
    fn disruptor_kinetic_fence_accepts_a_vector_cast_order() {
        let mut m = Match::duel(HeroId::DISRUPTOR, HeroId::AXE);
        m.cheat(0, Cheat::ToggleUpgrade { scepter: false });
        let slot = m.slot(0, AbilityId::KINETIC_FENCE);
        let start = m.hero(0).pos + Vec2::from_ints(250, 0);
        let end = start + Vec2::from_ints(250, 150);
        let rejected = m.try_order(
            0,
            Order::Cast {
                slot,
                target: Target::Vector { start, end },
            },
        );
        assert!(
            rejected.is_empty(),
            "Kinetic Fence must accept vector targeting; rejections={rejected:?}"
        );
        m.wait(10);
        assert!(
            m.hero(0).abilities[usize::from(slot.0)].cooldown_left > 0,
            "Kinetic Fence was cast"
        );
        let fence = m
            .game
            .world()
            .disruptor
            .fences
            .last()
            .expect("active fence");
        assert!(
            fence.a.x.to_int().abs_diff(fence.b.x.to_int()) > 100,
            "the diagonal aim must rotate the Kinetic Fence away from the perpendicular to the cast line"
        );
    }

    #[test]
    fn dazzle_weave_persists_through_a_friendly_manta_dispel() {
        let mut m = Match::duel(HeroId::DAZZLE, HeroId::AXE);
        m.learn(0, AbilityId::POISON_TOUCH);
        let manta = m.give(1, ItemId::MANTA);
        m.cast(0, AbilityId::POISON_TOUCH, m.target(0, 1));
        m.wait(28);
        assert!(
            m.has_effect(1, EffectId::INNATE_WEAVE_ARMOR),
            "Poison Touch applied Weave"
        );
        m.use_item(1, manta, Target::None);
        m.wait(6);
        assert!(
            m.has_effect(1, EffectId::INNATE_WEAVE_ARMOR),
            "Manta's basic dispel must preserve Dazzle's undispellable Weave armor reduction"
        );
    }
}

mod shard_04 {
    use super::common;

    use bota_core::{NeutralAbility, NeutralKind, item_by_key, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, Fixed, HeroId, ItemSlot,
        Order, OutgoingOrder, RejectReason, ServerMsg, Target, Team, UnitView, Vec2, WorldView,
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

        fn target(&self, viewer: usize, seat: usize) -> Target {
            let entity = self.game.hero_of(seat).expect("seat has a hero");
            Target::Unit(
                self.game
                    .handle_of(viewer, entity)
                    .expect("target hero is visible"),
            )
        }

        fn give(&mut self, seat: usize, key: &str) -> ItemSlot {
            let item = item_by_key(key).expect("item is in the catalogue");
            self.cheat(seat, Cheat::Item { item });
            let slot = self
                .hero(seat)
                .items
                .iter()
                .position(|held| held.is_some_and(|held| held.id == item));
            ItemSlot(slot.expect("item is in the inventory") as u8)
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

    fn has_effect(unit: &UnitView, id: EffectId) -> bool {
        unit.effects.iter().any(|effect| effect.id == id)
    }

    #[test]
    fn drow_multishot_allows_movement_at_sixty_five_percent_speed() {
        let mut game = Match::new(&[HeroId::DROW_RANGER, HeroId::AXE], false);
        let multishot = game.learn(0, AbilityId::MULTISHOT);
        let origin = game.hero(0).pos;
        let speed = game.hero(0).move_speed;
        game.cast(0, multishot, Target::Pos(ARENA + Vec2::from_ints(300, 0)));
        assert!(
            game.wait_for(SECOND, |game| game
                .hero(0)
                .channel
                .is_some_and(|ch| ch.ability == AbilityId::MULTISHOT)),
            "setup: Drow is channeling Multishot"
        );
        game.order(
            0,
            Order::Move {
                target: Target::Pos(ARENA + Vec2::from_ints(0, 350)),
            },
        );
        game.advance(5);
        let drow = game.hero(0);
        assert!(
            drow.channel
                .is_some_and(|ch| ch.ability == AbilityId::MULTISHOT)
                && drow.pos != origin
                && (drow.move_speed.raw - (speed * Fixed::from_ratio(65, 100)).raw).abs()
                    <= Fixed::ONE.raw,
            "Drow should walk at 65% speed without canceling Multishot: channel={:?}, moved={}, speed={}/{} (Q16.16)",
            drow.channel,
            drow.pos != origin,
            drow.move_speed.raw,
            speed.raw
        );
    }

    #[test]
    fn drow_multishot_allows_dust_without_canceling_later_waves() {
        let mut game = Match::new(&[HeroId::DROW_RANGER, HeroId::AXE], false);
        let multishot = game.learn(0, AbilityId::MULTISHOT);
        let dust = game.give(0, "item_dust");
        game.cast(0, multishot, Target::Pos(game.hero(1).pos));
        assert!(
            game.wait_for(SECOND, |game| game
                .hero(0)
                .channel
                .is_some_and(|ch| ch.ability == AbilityId::MULTISHOT)),
            "setup: Drow is channeling Multishot"
        );
        let rejects = game.send(
            0,
            None,
            Order::Use {
                slot: dust,
                target: Target::None,
            },
        );
        game.advance(3);
        let used = game.events[0].iter().any(|event| {
            matches!(event, EventKind::ItemUsed { item, .. }
            if *item == item_by_key("item_dust").unwrap())
        });
        let channel = game.hero(0).channel;
        assert!(
            used && channel.is_some_and(|channel| channel.ability == AbilityId::MULTISHOT),
            "Dust should activate during Multishot without canceling it: used={used}, channel={channel:?}, rejections={rejects:?}"
        );
    }

    #[test]
    fn enchanted_satyr_trickster_purges_diffusal_slow_from_an_ally() {
        let mut game = Match::new(&[HeroId::ENCHANTRESS, HeroId::AXE], false);
        let enchant = game.learn(0, AbilityId::ENCHANT);
        let diffusal = game.give(1, "item_diffusal_blade");
        let satyr = game.game.world_mut().spawn_neutral(
            NeutralKind::SatyrTrickster,
            ARENA + Vec2::from_ints(-110, 0),
            0,
            0,
        );
        game.advance(1);
        let satyr = game
            .game
            .handle_of(0, satyr)
            .expect("Enchantress sees the Satyr");
        game.cast(0, enchant, Target::Unit(satyr));
        assert!(
            game.wait_for(SECOND, |game| game.unit(0, satyr).team == Team::Radiant),
            "setup: Enchant transferred control"
        );
        game.order(
            1,
            Order::Use {
                slot: diffusal,
                target: game.target(1, 0),
            },
        );
        assert!(
            game.wait_for(SECOND, |game| has_effect(
                game.hero(0),
                EffectId::DIFFUSAL_BLADE_SLOW
            )),
            "setup: Enchantress is slowed by Diffusal Blade"
        );
        let purge = game
            .unit(0, satyr)
            .abilities
            .iter()
            .position(|ability| ability.id == NeutralAbility::Purge.id())
            .expect("controlled Satyr has Purge");
        let rejects = game.send(
            0,
            Some(satyr),
            Order::Cast {
                slot: AbilitySlot(purge as u8),
                target: game.target(0, 0),
            },
        );
        game.advance(SECOND);
        assert!(
            !has_effect(game.hero(0), EffectId::DIFFUSAL_BLADE_SLOW),
            "Satyr Purge should apply a basic dispel to allied Enchantress: rejections={rejects:?}"
        );
    }
}

mod shard_05 {
    use super::common;

    use bota_core::{NeutralAbility, NeutralKind, item_by_key};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, Fixed, HeroId, ItemId,
        ItemSlot, Order, OutgoingOrder, RejectReason, ServerMsg, SlotId, Target, Team, UnitView,
        Vec2, WorldView,
    };
    use bota_server::{game::OrderDelay, local::LocalMatch};

    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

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
            // Prevent staged targets from chasing each other after the tested spell ends.
            self.order(
                seat,
                Order::Attack {
                    target: Target::None,
                },
            );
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

    #[test]
    fn gyrocopter_homing_missile_awards_gold_and_xp_when_destroyed_by_enemy_attacks() {
        let mut m = Match::new(&[
            (Team::Radiant, HeroId::GYROCOPTER),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::DROW_RANGER),
        ]);
        m.place(0, Vec2::from_ints(8000, 5000));
        m.place(1, Vec2::from_ints(8580, 5000));
        m.place(2, Vec2::from_ints(8190, 5050));
        m.level_and_max(0);
        m.level_and_max(2);
        m.cheat(
            2,
            Cheat::ApplyModifier {
                target: Target::None,
                spec: bota_proto::ModifierSpec {
                    attack_speed: 600,
                    ..bota_proto::ModifierSpec::NOMINAL
                },
                ticks: 165,
            },
        );
        let target = m.handle(0, 1);
        m.cast(0, AbilityId::HOMING_MISSILE, Target::Unit(target));
        for _ in 0..35 {
            if !m.game.world().gyrocopter.missiles.is_empty() {
                break;
            }
            m.advance(1);
        }
        let missile_body = m
            .game
            .world()
            .gyrocopter
            .missiles
            .first()
            .expect("Homing Missile spawned")
            .entity;
        let missile = m
            .game
            .handle_of(2, missile_body)
            .expect("Drow Ranger sees the Homing Missile");
        m.order(
            2,
            Order::Attack {
                target: Target::Unit(missile),
            },
        );
        let drow = m.hero(2).id;
        let team_xp = |game: &Match| {
            [SlotId(1), SlotId(2)]
                .into_iter()
                .map(|slot| game.views[2].player(slot).expect("Dire player row").xp)
                .sum::<i32>()
        };
        let xp_before = team_xp(&m);
        let mut death = None;
        for _ in 0..80 {
            m.advance(1);
            death = m.events[2].iter().find_map(|event| match event {
                EventKind::Died {
                    unit,
                    killer: Some(killer),
                    bounty,
                    ..
                } if *unit == missile && *killer == drow => Some(*bounty),
                _ => None,
            });
            if death.is_some() {
                break;
            }
        }
        assert_eq!(
            (
                death.expect("fixture: Drow Ranger must destroy the missile before impact"),
                team_xp(&m) - xp_before
            ),
            (Some(50), 20),
            "Gyrocopter's Homing Missile must award 50 gold to the destroyer and 20 XP to nearby enemies"
        );
    }

    #[test]
    fn player_controlled_shard_golems_can_cast_hurl_boulder_in_quick_succession() {
        let mut game = Match::new(&[(Team::Radiant, HeroId::LYCAN), (Team::Dire, HeroId::SVEN)]);
        game.place(0, ARENA);
        game.place(1, ARENA + Vec2::from_ints(380, 0));
        let golem = game.game.world_mut().spawn_neutral(
            NeutralKind::MudGolem,
            ARENA + Vec2::from_ints(120, 0),
            0,
            0,
        );
        game.advance(2);
        let golem_id = game.game.handle_of(0, golem).expect("Lycan sees Mud Golem");
        let dominator = game.give(0, "item_helm_of_the_dominator");
        game.use_item(0, dominator, Target::Unit(golem_id));
        game.advance(2);
        assert_eq!(
            game.game.world().owner.get(golem),
            Some(&SlotId(0)),
            "Lycan controls Mud Golem"
        );

        let golem_id = game.game.handle_of(1, golem).expect("Sven sees Mud Golem");
        game.cheat(
            1,
            Cheat::Destroy {
                target: Target::Unit(golem_id),
            },
        );
        game.advance(2);
        let world = game.game.world();
        let shards: Vec<_> = world
            .entities
            .iter()
            .filter(|shard| world.neutral.get(*shard) == Some(&NeutralKind::MudGolemSplit))
            .filter(|shard| world.owner.get(*shard) == Some(&SlotId(0)))
            .map(|shard| {
                game.game
                    .handle_of(0, shard)
                    .expect("Lycan sees owned Shard Golem")
            })
            .collect();
        let [first, second] = shards.as_slice() else {
            panic!("a level-one Mud Golem splits into two owned Shard Golems: {shards:?}");
        };
        let boulder = Order::Cast {
            slot: AbilitySlot(0),
            target: Target::Unit(game.handle(0, 1)),
        };
        let ability = NeutralAbility::HurlBoulder.id();
        let first_rejections = game.try_order_for(0, Some(*first), boulder);
        assert!(
            first_rejections.is_empty(),
            "the first Shard Golem can cast: {first_rejections:?}"
        );
        let mut first_released = false;
        for _ in 0..24 {
            if game.events[0].iter().any(|event| matches!(
                event, EventKind::AbilityCast { caster, ability: used, .. } if caster == first && *used == ability
            )) {
                first_released = true;
                break;
            }
            game.advance(1);
        }
        assert!(
            first_released,
            "the first Shard Golem released Hurl Boulder"
        );
        game.advance(6);
        let second_rejections = game.try_order_for(0, Some(*second), boulder);
        assert!(
            second_rejections.is_empty(),
            "the other player-controlled Shard Golem can cast without a shared cooldown: {second_rejections:?}"
        );
        for _ in 0..24 {
            if game.events[0].iter().any(|event| matches!(
                event, EventKind::AbilityCast { caster, ability: used, .. } if caster == second && *used == ability
            )) {
                return;
            }
            game.advance(1);
        }
        panic!("the second Shard Golem did not release Hurl Boulder in the next 24 ticks");
    }

    #[test]
    fn juggernaut_omnislash_jump_radius_ignores_shivas_guard_aoe_bonus() {
        let mut game = Match::new(&[
            (Team::Radiant, HeroId::JUGGERNAUT),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ]);
        game.place(0, ARENA);
        game.place(1, ARENA + Vec2::from_ints(250, 0));
        game.level_and_max(0);
        game.give(0, "item_shivas_guard");
        let axe = game.handle(0, 1);
        game.cast(0, AbilityId::OMNISLASH, Target::Unit(axe));
        for _ in 0..45 {
            if game
                .hero(0)
                .effects
                .iter()
                .any(|effect| effect.id == EffectId::OMNISLASH)
            {
                break;
            }
            game.advance(1);
        }
        assert!(
            game.hero(0)
                .effects
                .iter()
                .any(|effect| effect.id == EffectId::OMNISLASH),
            "setup: Omnislash started on Axe"
        );
        let position_after_first_slash = game.hero(0).pos;
        game.place(2, position_after_first_slash + Vec2::from_ints(0, 475));
        let sven = game.hero(2);
        let radius = Fixed::from_int(425) + sven.bound;
        assert!(
            !position_after_first_slash.within(sven.pos, radius)
                && position_after_first_slash.within(sven.pos, radius + Fixed::from_int(60)),
            "setup: Sven is outside ordinary jump radius and inside the item-expanded radius"
        );
        let hp_before = sven.hp;
        game.cheat(
            0,
            Cheat::Destroy {
                target: Target::Unit(axe),
            },
        );
        game.advance(40);
        assert_eq!(
            game.hero(2).hp,
            hp_before,
            "Omnislash must stop when the only other target is beyond its fixed jump radius"
        );
    }
}

mod shard_06 {
    use super::common;

    use bota_core::{DOTA_ID, item_by_key, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, HeroId, ItemId, ItemSlot,
        Order, OutgoingOrder, ServerMsg, Target, Team, UnitView, Vec2, WorldView,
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

        fn effect(&self, seat: usize, effect: EffectId) -> bool {
            self.hero(seat)
                .effects
                .iter()
                .any(|entry| entry.id == effect)
        }
    }

    #[test]
    fn lifestealer_scepter_infest_is_blocked_by_lotus_without_a_return_cast() {
        let mut scenario = Match::new(&[
            (Team::Radiant, HeroId::LIFE_STEALER),
            (Team::Dire, HeroId::LIFE_STEALER),
        ]);
        for seat in 0..2 {
            scenario.level(seat);
            scenario.place(
                seat,
                ARENA + Vec2::from_ints(if seat == 0 { 0 } else { 200 }, 0),
            );
            scenario.give(seat, "item_ultimate_scepter");
        }
        let lotus = scenario.give(1, "item_lotus_orb");
        scenario.use_item(1, lotus, scenario.target(1, 1));
        scenario.cast(0, AbilityId::INFEST, scenario.target(0, 1));
        scenario.advance(15);
        assert!(
            scenario.cast_occurred(0, AbilityId::INFEST),
            "setup: Infest resolved against Lotus"
        );
        assert!(
            !scenario.effect(0, EffectId::INFEST),
            "Lotus must block the original Infest"
        );
        assert!(
            !scenario.effect(1, EffectId::INFEST),
            "Lotus must block Scepter Infest without returning the spell to its original caster"
        );
    }

    #[test]
    fn lina_slow_burn_survives_manta_style_basic_dispel() {
        let mut scenario = Match::new(&[(Team::Radiant, HeroId::LINA), (Team::Dire, HeroId::AXE)]);
        scenario.level(0);
        scenario.level(1);
        scenario.place(0, ARENA);
        scenario.place(1, ARENA + Vec2::from_ints(300, 0));
        scenario.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 1);
        let manta = scenario.give(1, "item_manta");
        scenario.cast(
            0,
            AbilityId::DRAGON_SLAVE,
            Target::Pos(scenario.hero(1).pos),
        );
        scenario.advance(28);
        assert!(
            scenario.effect(1, EffectId::LINA_SLOW_BURN),
            "setup: Dragon Slave applied Slow Burn"
        );

        scenario.use_item(1, manta, Target::None);
        scenario.advance(8);
        assert!(
            scenario
                .hero(1)
                .items
                .iter()
                .flatten()
                .any(|i| i.id == manta && i.cooldown_left > 0),
            "setup: Manta Style took effect during Slow Burn"
        );
        assert!(
            scenario.effect(1, EffectId::LINA_SLOW_BURN),
            "Lina's undispellable Slow Burn must survive Manta Style's basic dispel"
        );
    }
}

mod shard_07 {
    use super::common;

    use bota_core::{DOTA_ID, item_by_key, rules};
    use bota_proto::{
        Cheat, EntityId, EventKind, HeroId, Inflictor, ItemId, Order, OutgoingOrder, RejectReason,
        ServerMsg, SlotId, Team, UnitView, Vec2, WorldView,
    };
    use bota_server::{
        game::{Entity, ItemStack, NeutralSlot, OrderDelay},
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

        fn equip_artifact(
            &mut self,
            seat: usize,
            artifact: &str,
            enchantment: &str,
            tier: u8,
        ) -> ItemId {
            let hero = self.entity(seat);
            let tick = self.game.tick();
            let owner = SlotId(seat as u8);
            let artifact = item_by_key(artifact).expect("catalogued artifact");
            let enchantment = item_by_key(enchantment).expect("catalogued enchantment");
            self.game
                .world_mut()
                .inventory
                .get_mut(hero)
                .expect("hero inventory")
                .neutral = Some(NeutralSlot {
                artifact: ItemStack::granted(artifact, owner, tick, 0),
                enchantment: ItemStack::granted(enchantment, owner, tick, 0),
                tier,
            });
            self.advance(2);
            artifact
        }
    }

    #[test]
    fn hivemind_publishes_assimilated_with_its_own_modifier_identity() {
        let mut game = Scenario::duel(HeroId::MEDUSA, HeroId::AXE);
        let artifact = game.equip_artifact(
            0,
            "item_helm_of_the_hivemind",
            "item_enhancement_timeless",
            5,
        );
        let keys: Vec<_> = game
            .hero(0)
            .effects
            .iter()
            .filter(|effect| effect.inflictor == Some(Inflictor::Item(artifact)))
            .map(|effect| {
                bota_core::effect_def(effect.id)
                    .expect("effect catalogue")
                    .key
            })
            .collect();
        assert!(!keys.is_empty(), "setup: equipped Helm produced an effect");
        assert!(
            keys.iter()
                .all(|&key| key == "modifier_item_helm_of_the_hivemind"),
            "Hivemind's Assimilated must use its own modifier identity; got {keys:?}"
        );
    }
}

mod shard_08 {
    use super::common;

    use bota_core::{DOTA_ID, NeutralKind, ability_def, effect_def, item_by_key, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, DamageKind, EffectId, EntityId, EventKind, HeroId,
        Inflictor, ItemId, ItemSlot, Order, OutgoingOrder, RejectReason, ServerMsg, SlotId, Target,
        Team, UnitView, Vec2, WorldView,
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
    fn night_stalker_shard_void_requires_a_unit_at_the_area_center() {
        let mut scenario = Match::new(
            &[
                (Team::Radiant, HeroId::NIGHT_STALKER),
                (Team::Dire, HeroId::AXE),
            ],
            true,
        );
        scenario.level(0);
        scenario.place(0, ARENA);
        scenario.place(1, ARENA + Vec2::from_ints(600, 0));
        let shard = scenario.give(0, "item_aghanims_shard_roshan");
        scenario.use_item(0, shard, Target::None);
        assert!(
            scenario.views[0]
                .player(SlotId(0))
                .expect("own player")
                .upgrades
                .expect("own upgrades")
                .shard
        );
        let slot = scenario.ability_slot(0, AbilityId::VOID);
        let rejected = scenario.submit_as(
            0,
            None,
            Order::Cast {
                slot,
                target: Target::Pos(ARENA + Vec2::from_ints(180, 0)),
            },
        );
        scenario.advance(18);
        let cooldown = scenario.hero(0).abilities[usize::from(slot.0)].cooldown_left;
        assert_eq!(
            cooldown, 0,
            "Shard Void must not consume cooldown for bare ground (order rejection: {rejected:?})"
        );
    }

    #[test]
    fn muerta_dead_shot_ricochets_along_the_selected_vector() {
        let mut scenario = Match::new(
            &[
                (Team::Radiant, HeroId::MUERTA),
                (Team::Dire, HeroId::AXE),
                (Team::Dire, HeroId::SVEN),
            ],
            true,
        );
        scenario.level(0);
        scenario.place(0, ARENA);
        scenario.place(1, ARENA + Vec2::from_ints(350, 0));
        scenario.place(2, ARENA + Vec2::from_ints(350, 400));
        scenario.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 1);
        let primary = scenario.hero(1).hp;
        let target = scenario.handle(0, scenario.hero_entity(1));
        let end = scenario.hero(2).pos;
        let slot = scenario.ability_slot(0, AbilityId::DEAD_SHOT);
        let rejected = scenario.submit_as(
            0,
            None,
            Order::Cast {
                slot,
                target: Target::VectorUnit { unit: target, end },
            },
        );
        assert_eq!(
            rejected, None,
            "Dead Shot must accept a hostile unit and a ricochet direction"
        );
        scenario.advance(35);
        assert!(scenario.hero(1).hp < primary, "setup: Dead Shot hit Axe");
        assert!(
            scenario.effect(2, EffectId::DEAD_SHOT_FEAR),
            "Dead Shot must fear Sven in the chosen ricochet direction from Axe"
        );
    }

    fn dominate_black_dragon(scenario: &mut Match) -> Entity {
        let overlord = scenario.give(0, "item_helm_of_the_overlord");
        let dragon = scenario.game.world_mut().spawn_neutral(
            NeutralKind::BlackDragon,
            ARENA + Vec2::from_ints(180, 0),
            0,
            0,
        );
        scenario.advance(2);
        let dragon_id = scenario.handle(0, dragon);
        scenario.use_item(0, overlord, Target::Unit(dragon_id));
        scenario.advance(10);
        assert_eq!(
            scenario.game.world().team.get(dragon),
            Some(&Team::Radiant),
            "setup: Helm of the Overlord captured the Black Dragon"
        );
        dragon
    }

    #[test]
    fn dominated_black_dragon_applies_the_searing_swoop_burn_to_an_enemy() {
        let mut scenario = Match::new(
            &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SVEN)],
            true,
        );
        scenario.place(0, ARENA);
        scenario.place(1, ARENA + Vec2::from_ints(420, 170));
        scenario.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 1);
        let dragon = dominate_black_dragon(&mut scenario);
        let dragon = scenario.handle(0, dragon);
        assert_eq!(
            scenario.submit_as(
                0,
                Some(dragon),
                Order::Cast {
                    slot: AbilitySlot(0),
                    target: Target::Pos(ARENA + Vec2::from_ints(850, 0)),
                },
            ),
            None,
            "setup: controlled dragon can cast Searing Swoop"
        );
        let sven = scenario.hero(1).id;
        let mut burned = false;
        for _ in 0..150 {
            scenario.events[1].clear();
            scenario.advance(1);
            if scenario.events[1].iter().any(|event| {
                matches!(event, EventKind::Damaged {
                    target,
                    kind: DamageKind::Magical,
                    inflictor: Some(Inflictor::Ability(ability)),
                    ..
                } if *target == sven && ability_def(*ability).is_some_and(|def| {
                    matches!(def.key, "black_dragon_fireball" | "bota_black_dragon_searing_swoop")
                }))
            }) {
                burned = true;
                break;
            }
        }
        assert!(burned, "setup: Sven took Searing Swoop fire damage");
        let effects: Vec<_> = scenario
            .hero(1)
            .effects
            .iter()
            .filter_map(|effect| effect_def(effect.id).map(|def| def.key))
            .collect();
        assert!(
            effects.contains(&"modifier_black_dragon_fireball_burn"),
            "Searing Swoop fire must apply a burn debuff to Sven: {effects:?}"
        );
    }

    fn equip_artifact(scenario: &mut Match, key: &str, tier: u8) -> ItemId {
        let hero = scenario.hero_entity(0);
        let item = item_by_key(key).expect("catalogued artifact");
        let enchantment = item_by_key("item_enhancement_brawny").expect("catalogued enchantment");
        let tick = scenario.game.tick();
        scenario
            .game
            .world_mut()
            .inventory
            .get_mut(hero)
            .expect("hero inventory")
            .neutral = Some(NeutralSlot {
            artifact: ItemStack::granted(item, SlotId(0), tick, 0),
            enchantment: ItemStack::granted(enchantment, SlotId(0), tick, 0),
            tier,
        });
        scenario.advance(1);
        item
    }

    #[test]
    fn jidi_pollen_bag_projects_its_own_modifier_after_using_the_artifact() {
        let mut scenario = Match::new(
            &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SVEN)],
            true,
        );
        scenario.place(0, ARENA);
        scenario.place(1, ARENA + Vec2::from_ints(160, 0));
        scenario.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 1);
        let bag = equip_artifact(&mut scenario, "item_jidi_pollen_bag", 3);
        scenario.order(
            0,
            Order::Use {
                slot: ItemSlot::NEUTRAL,
                target: Target::None,
            },
        );
        scenario.advance(12);
        let effect = scenario
            .hero(1)
            .effects
            .iter()
            .find(|effect| effect.inflictor == Some(Inflictor::Item(bag)))
            .expect("setup: Sven received a Pollen Bag modifier");
        assert_eq!(
            effect_def(effect.id).expect("catalogued modifier").key,
            "modifier_item_jidi_pollen_bag",
            "the affected player's snapshot must identify the Pollen Bag modifier"
        );
    }

    #[test]
    fn idol_of_screeauk_projects_its_own_false_flight_modifier() {
        let mut scenario = Match::new(
            &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SVEN)],
            true,
        );
        let idol = equip_artifact(&mut scenario, "item_idol_of_screeauk", 4);
        scenario.order(
            0,
            Order::Use {
                slot: ItemSlot::NEUTRAL,
                target: Target::None,
            },
        );
        scenario.advance(5);
        let effect = scenario
            .hero(0)
            .effects
            .iter()
            .find(|effect| effect.inflictor == Some(Inflictor::Item(idol)))
            .expect("setup: False Flight applied its active modifier");
        assert_eq!(
            effect_def(effect.id).expect("catalogued modifier").key,
            "modifier_idol_of_screeauk",
            "the user's snapshot must identify Idol of Scree'auk's False Flight modifier"
        );
    }

    #[test]
    fn stacked_ancient_camp_projects_the_stacked_neutral_modifier() {
        let mut scenario = Match::new(
            &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SVEN)],
            true,
        );
        scenario.cheat(0, Cheat::StartGame);
        scenario.cheat(0, Cheat::SpawnNeutrals);
        let world = scenario.game.world();
        let ancient = world.neutral.iter().find_map(|(entity, kind)| {
            matches!(
                kind,
                NeutralKind::BlackDragon
                    | NeutralKind::RockGolem
                    | NeutralKind::GraniteGolem
                    | NeutralKind::SmallThunderLizard
            )
            .then_some(())?;
            Some((entity, world.camp_home.get(entity)?.camp?))
        });
        let (_, camp) = ancient.expect("setup: an assigned ancient and its camp");
        let camp_box = bota_core::map_of(DOTA_ID).camps[usize::from(camp)].spawn_box;
        let outside = camp_box.max + Vec2::from_ints(240, 240);
        let original: Vec<_> = scenario
            .game
            .world()
            .camp_home
            .iter()
            .filter_map(|(entity, home)| (home.camp == Some(camp)).then_some(entity))
            .collect();
        for (index, &creep) in original.iter().enumerate() {
            scenario
                .game
                .world_mut()
                .transform
                .get_mut(creep)
                .expect("camp member position")
                .pos = outside
                + Vec2::from_ints(i32::try_from(index).expect("camp member index") * 100, 0);
        }
        scenario.cheat(0, Cheat::SpawnNeutrals);
        scenario.advance(2);

        let stacked = scenario
            .game
            .world()
            .camp_home
            .iter()
            .find_map(|(entity, home)| {
                (home.camp == Some(camp) && home.stacked && !original.contains(&entity))
                    .then_some(entity)
            })
            .expect("setup: a new stacked ancient spawned");
        scenario.place(0, bota_core::map_of(DOTA_ID).camps[usize::from(camp)].pos);
        let snapshot = scenario.views[0]
            .unit(scenario.handle(0, stacked))
            .expect("visible ancient");
        assert!(
            snapshot.effects.iter().any(|effect| effect_def(effect.id)
                .is_some_and(|def| def.key == "modifier_stacked_neutral")),
            "newly stacked Ancient creeps must disclose modifier_stacked_neutral in their visible effects"
        );
    }

    #[test]
    fn morphling_morph_consumes_linkens_spell_block_instead_of_copying_its_holder() {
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
        let sphere = scenario.give(1, "item_sphere");
        let slot = usize::from(scenario.item_slot(1, sphere).0);
        scenario.cast(0, AbilityId::MORPH, scenario.target(0, 1));
        scenario.advance(25);
        let item = scenario.hero(1).items[slot].expect("Linken's remains equipped");
        assert!(
            item.cooldown_left > 0 && !scenario.effect(0, EffectId::MORPH),
            "Linken's must block Morph before it copies Sven (cooldown: {}, Morph active: {})",
            item.cooldown_left,
            scenario.effect(0, EffectId::MORPH)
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
            let hero_at = self.hero(seat).pos;
            let position = hero_at + Vec2::from_ints(100, 0);
            let creep = self.game.world_mut().spawn_neutral(kind, position, 0, 0);
            common::face_toward(self.game.world_mut(), creep, hero_at);
            common::face_hero(&mut self.game, seat, position);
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
    fn thunderhide_frenzy_buffs_the_selected_allied_hero() {
        let mut game = Match::new(&[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)]);
        let thunderhide = game.dominate_ancient(0, NeutralKind::BigThunderLizard);
        let before = game.hero(0).attack_speed;
        let frenzy = NeutralAbility::Frenzy.id();

        game.cast(0, Some(thunderhide), frenzy, game.target(0, 0));
        game.advance(6);

        assert!(game.facts[0].iter().any(|event| {
            matches!(event, EventKind::AbilityCast { caster, ability, .. } if *caster == thunderhide && *ability == frenzy)
        }), "fixture: dominated Thunderhide completed the targeted Frenzy cast");
        assert_eq!(
            game.hero(0).attack_speed - before,
            75,
            "Thunderhide Frenzy must grant its 75 attack speed to the selected allied hero"
        );
    }

    #[test]
    fn thunderhide_slam_damages_an_enemy_at_the_center_on_three_pulses() {
        let mut game = Match::new(&[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)]);
        let thunderhide = game.dominate_ancient(0, NeutralKind::BigThunderLizard);
        let slam = NeutralAbility::Slam.id();
        let target = game.hero(1).id;

        game.cast(0, Some(thunderhide), slam, Target::None);
        game.advance(36);

        let pulses = game.facts[1]
            .iter()
            .filter(|event| {
                matches!(event, EventKind::Damaged {
                target: on,
                inflictor: Some(Inflictor::Ability(by)),
                ..
            } if *on == target && *by == slam)
            })
            .count();
        assert_eq!(
            pulses, 3,
            "Thunderhide Slam must produce three damage pulses against a stationary target inside 350 range"
        );
    }
}

mod shard_10 {
    use super::common;

    use bota_core::{NeutralKind, item_by_key, map_of, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, HeroId, ItemSlot, Order,
        OutgoingOrder, RejectReason, ServerMsg, Target, Team, UnitKind, UnitView, Vec2, WorldView,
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

        fn give(&mut self, seat: usize, key: &str) -> ItemSlot {
            let item = item_by_key(key).expect("item is in the catalogue");
            self.cheat(seat, Cheat::Item { item });
            let slot = self
                .hero(seat)
                .items
                .iter()
                .position(|held| held.is_some_and(|held| held.id == item));
            ItemSlot(slot.expect("item is in the inventory") as u8)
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

        fn use_item(&mut self, seat: usize, slot: ItemSlot, target: Target) {
            self.order(seat, Order::Use { slot, target });
        }

        fn cast(&mut self, seat: usize, slot: AbilitySlot, target: Target) {
            self.order(seat, Order::Cast { slot, target });
        }
    }

    fn has_effect(unit: &UnitView, effect: EffectId) -> bool {
        unit.effects.iter().any(|active| active.id == effect)
    }

    #[test]
    fn clockwerk_power_cogs_allow_a_flooded_camp_to_spawn() {
        let mut game = Match::new(
            &[
                (Team::Radiant, HeroId::RATTLETRAP),
                (Team::Dire, HeroId::AXE),
            ],
            false,
        );
        let camp = map_of(bota_core::DOTA_ID)
            .camps
            .iter()
            .find(|camp| camp.flooded && camp.kind == bota_core::CampKind::Small)
            .expect("small flooded camp");
        game.cheat(0, Cheat::AllVision { on: true });
        game.place(0, camp.pos);
        let slot = game.learn(0, AbilityId::POWER_COGS);
        game.cast(0, slot, Target::None);
        assert!(game.wait_for(SECOND, |game| {
            game.views[0].units.iter().any(|unit| {
                camp.spawn_box.contains(unit.pos) && has_effect(unit, EffectId::POWER_COG)
            })
        }));
        game.place(0, camp.pos + Vec2::from_ints(0, -800));
        game.cheat(0, Cheat::SpawnNeutrals);

        assert!(
            !camp.spawn_box.contains(game.hero(0).pos),
            "setup: Clockwerk left the spawn box"
        );
        let cogs = game.views[0]
            .units
            .iter()
            .filter(|unit| {
                camp.spawn_box.contains(unit.pos) && has_effect(unit, EffectId::POWER_COG)
            })
            .count();
        assert!(cogs > 0, "setup: active cogs remain inside the spawn box");
        let creeps = game.views[0]
            .units
            .iter()
            .filter(|unit| camp.spawn_box.contains(unit.pos) && unit.kind == UnitKind::CreepNeutral)
            .count();
        assert!(
            creeps > 0,
            "Power Cogs must allow a flooded camp to spawn: cogs={cogs}, creeps={creeps}"
        );
    }

    #[test]
    fn prowler_desecrate_armor_loss_is_removed_by_manta_basic_dispel() {
        let mut game = Match::new(
            &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::CHEN)],
            false,
        );
        game.place(1, ARENA + Vec2::from_ints(450, 0));
        let helm = game.give(1, "item_helm_of_the_overlord");
        let manta = game.give(0, "item_manta");
        let prowler = game.game.world_mut().spawn_neutral(
            NeutralKind::ProwlerShaman,
            ARENA + Vec2::from_ints(220, 0),
            0,
            0,
        );
        game.advance(1);
        let prowler_dire = game
            .game
            .handle_of(1, prowler)
            .expect("Chen sees the Prowler");
        game.use_item(1, helm, Target::Unit(prowler_dire));
        assert!(game.wait_for(SECOND, |game| game.unit(1, prowler_dire).team == Team::Dire));
        let desecrate = bota_core::NeutralAbility::Desecrate.id();
        let slot = game
            .unit(1, prowler_dire)
            .abilities
            .iter()
            .position(|ability| ability.id == desecrate)
            .expect("Prowler has Desecrate");
        let order = Order::Cast {
            slot: AbilitySlot(slot as u8),
            target: Target::None,
        };
        assert!(game.send(1, Some(prowler_dire), order).is_empty());
        let effect = EffectId(49);
        assert!(game.wait_for(SECOND, |game| has_effect(game.hero(0), effect)));
        game.use_item(0, manta, Target::None);
        game.advance(4);
        assert!(
            !has_effect(game.hero(0), effect),
            "Manta's basic dispel should remove Desecrate's base armor debuff"
        );
    }
}

mod shard_11 {
    use super::common;

    use bota_client_core::order_legality::{OrderContext, Verdict};
    use bota_core::{Catalogue, DOTA_ID, item_by_key, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, HeroId, ItemId, ItemSlot,
        Order, OutgoingOrder, RejectReason, RulePreset, ServerMsg, SlotId, TalentSlot, Target,
        Team, UnitView, Vec2, WorldView,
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
                // Prevent ordinary melee attacks while setting up spell-shield interactions.
                self.order(
                    seat,
                    None,
                    Order::Attack {
                        target: Target::None,
                    },
                );
            }
            self.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
        }

        fn level_up(&mut self, seat: usize, count: u8) {
            self.cheat(seat, Cheat::Levels { count });
        }

        fn learn(&mut self, seat: usize, ability: AbilityId) {
            let slot = Self::slot(self.hero(seat), ability);
            self.cheat(seat, Cheat::LearnAbility { slot: slot.0 });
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
            let slot = Self::slot(self.hero(seat), ability);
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

        fn use_item(&mut self, seat: usize, slot: ItemSlot, target: Target) {
            self.order(seat, None, Order::Use { slot, target });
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

        fn spawn_dominated_courier(&mut self, seat: usize, at: Vec2) -> EntityId {
            let side = self.hero(seat).team;
            let raw = self.game.world_mut().spawn_courier(
                side,
                at,
                SlotId(seat as u8),
                bota_server::game::Inventory::empty(6),
            );
            self.advance(1);
            self.game.handle_of(seat, raw).expect("courier is visible")
        }
    }

    #[test]
    fn ringmaster_souvenir_client_legality_matches_server_rejection_while_muted() {
        let mut battle = Match::new(
            &[
                (Team::Radiant, HeroId::RINGMASTER),
                (Team::Dire, HeroId::DISRUPTOR),
                (Team::Dire, HeroId::LINA),
            ],
            true,
            false,
        );
        battle.place(&[(0, 0), (200, 0), (160, 0)]);
        battle.level_up(1, 5);
        battle.learn(1, AbilityId::STATIC_STORM);
        battle.give_key(1, "item_ultimate_scepter");
        battle.advance(2);

        // Kill Dire Lina near Ringmaster so Dark Carnival Barker grants a Souvenir charge.
        battle.cheat(2, Cheat::Suicide);
        battle.advance(4);

        let souvenir_slot = battle
            .hero(0)
            .abilities
            .iter()
            .enumerate()
            .find_map(|(idx, held)| {
                matches!(
                    held.id,
                    AbilityId::FUNHOUSE_MIRROR
                        | AbilityId::STRONGMAN_TONIC
                        | AbilityId::WHOOPEE_CUSHION
                        | AbilityId::SUMMON_UNICYCLE
                )
                .then_some((AbilitySlot(idx as u8), held.id))
            })
            .expect("setup: Ringmaster received a Souvenir charge after nearby enemy hero death");

        // Scepter Static Storm applies ModFlags::SILENCED | ModFlags::MUTED on Ringmaster.
        battle.cast(1, AbilityId::STATIC_STORM, Target::Pos(ARENA));
        battle.advance(10);
        assert!(
            battle
                .hero(0)
                .effects
                .iter()
                .any(|e| e.id == EffectId::STATIC_STORM),
            "setup: Ringmaster is standing inside Scepter Static Storm (muted)"
        );

        let target = match souvenir_slot.1 {
            AbilityId::STRONGMAN_TONIC => Target::Unit(battle.handle(0, 0)),
            _ => Target::None,
        };
        let order = Order::Cast {
            slot: souvenir_slot.0,
            target,
        };

        let view = battle.view(0);
        let player = view.player(SlotId(0)).expect("Ringmaster player view");
        let context = OrderContext::new(
            view,
            player,
            battle.game.world().map,
            battle.game.world().rules,
            Catalogue::FULL,
            true,
        );
        let client_verdict = context.check(None, order, false);
        let server_rejects = battle.send(0, None, order);

        assert_eq!(
            server_rejects,
            vec![RejectReason::Disabled],
            "setup: server rejects casting muted Ringmaster Souvenir ({:?}) with Disabled",
            souvenir_slot.1
        );
        assert_eq!(
            client_verdict,
            Verdict::Illegal(RejectReason::Disabled),
            "client order legality must also reject muted Ringmaster Souvenir ({:?}) as Disabled, got {client_verdict:?}",
            souvenir_slot.1
        );
    }

    #[test]
    fn psychic_headband_cannot_push_allied_courier() {
        let mut battle = Match::new(
            &[(Team::Radiant, HeroId::LINA), (Team::Dire, HeroId::PUDGE)],
            true,
            false,
        );
        battle.place(&[(0, 0), (900, 0)]);
        battle.equip_artifact(0, "item_psychic_headband");
        let courier = battle.spawn_dominated_courier(0, ARENA + Vec2::from_ints(180, 0));
        let before_pos = battle.view(0).unit(courier).expect("courier visible").pos;

        let rejected = battle.send(
            0,
            None,
            Order::Use {
                slot: ItemSlot::NEUTRAL,
                target: Target::Unit(courier),
            },
        );
        battle.advance(20);
        let after_pos = battle.view(0).unit(courier).expect("courier visible").pos;

        assert_eq!(
            after_pos, before_pos,
            "Psychic Headband must not target or push allied couriers (rejected={rejected:?}, before={before_pos:?}, after={after_pos:?})"
        );
    }

    #[test]
    fn sand_king_burrowstrike_ignores_linkens_sphere() {
        let mut battle = Match::new(
            &[
                (Team::Radiant, HeroId::SAND_KING),
                (Team::Dire, HeroId::AXE),
            ],
            true,
            false,
        );
        battle.place(&[(0, 0), (350, 0)]);
        battle.learn(0, AbilityId::BURROWSTRIKE);
        let linkens = battle.give_key(1, "item_sphere");
        battle.advance(2);

        let slot = Match::slot(battle.hero(0), AbilityId::BURROWSTRIKE);
        let axe_hp_before = battle.hero(1).hp;
        let axe_pos = battle.hero(1).pos;
        let axe_handle = battle.handle(0, 1);
        let rejected = battle.send(
            0,
            None,
            Order::Cast {
                slot,
                target: Target::Unit(axe_handle),
            },
        );
        if rejected == [RejectReason::WrongTargetKind] {
            // Strict 7.42a POINT-only Burrowstrike: unit-target rejected without popping Linken's,
            // and ground-targeted Burrowstrike at Axe's position hits through Linken's.
            battle.cast(0, AbilityId::BURROWSTRIKE, Target::Pos(axe_pos));
        } else {
            assert!(
                rejected.is_empty(),
                "unexpected Burrowstrike rejection: {rejected:?}"
            );
        }
        battle.advance(20);

        let stunned = battle
            .hero(1)
            .effects
            .iter()
            .any(|e| e.id == EffectId::BURROWSTRIKE_STUN);
        let axe_hp_after = battle.hero(1).hp;
        let linkens_cd = battle
            .hero(1)
            .items
            .get(usize::from(linkens.0))
            .and_then(|slot| *slot)
            .expect("Axe carries Linken's Sphere")
            .cooldown_left;
        assert!(
            stunned && axe_hp_after < axe_hp_before && linkens_cd == 0,
            "Sand King's Burrowstrike must not be blocked by Linken's Sphere (stunned={stunned}, hp {axe_hp_before} -> {axe_hp_after}, linkens_cd={linkens_cd})"
        );
    }

    #[test]
    fn sand_king_burrowstrike_ignores_lotus_orb() {
        let mut battle = Match::new(
            &[
                (Team::Radiant, HeroId::SAND_KING),
                (Team::Dire, HeroId::AXE),
            ],
            true,
            false,
        );
        battle.place(&[(0, 0), (350, 0)]);
        battle.learn(0, AbilityId::BURROWSTRIKE);
        let lotus = battle.give_key(1, "item_lotus_orb");
        let axe_self = battle.handle(1, 1);
        battle.use_item(1, lotus, Target::Unit(axe_self));
        battle.advance(2);

        let slot = Match::slot(battle.hero(0), AbilityId::BURROWSTRIKE);
        let sk_hp_before = battle.hero(0).hp;
        let axe_pos = battle.hero(1).pos;
        let axe_handle = battle.handle(0, 1);
        let rejected = battle.send(
            0,
            None,
            Order::Cast {
                slot,
                target: Target::Unit(axe_handle),
            },
        );
        if rejected == [RejectReason::WrongTargetKind] {
            // Strict 7.42a POINT-only Burrowstrike: unit-target rejected without reflecting,
            // and ground-targeted Burrowstrike at Axe's position hits without Lotus reflection.
            battle.cast(0, AbilityId::BURROWSTRIKE, Target::Pos(axe_pos));
        } else {
            assert!(
                rejected.is_empty(),
                "unexpected Burrowstrike rejection: {rejected:?}"
            );
        }
        battle.advance(20);

        let axe_stunned = battle
            .hero(1)
            .effects
            .iter()
            .any(|e| e.id == EffectId::BURROWSTRIKE_STUN);
        let sk_stunned = battle
            .hero(0)
            .effects
            .iter()
            .any(|e| e.id == EffectId::BURROWSTRIKE_STUN);
        let sk_hp_after = battle.hero(0).hp;
        assert!(
            axe_stunned && !sk_stunned && sk_hp_after == sk_hp_before,
            "Sand King's Burrowstrike must not be reflected by Lotus Orb (axe_stunned={axe_stunned}, sk_stunned={sk_stunned}, sk_hp {sk_hp_before} -> {sk_hp_after})"
        );
    }

    #[test]
    fn shadow_shaman_scepter_shackles_can_target_allied_hero() {
        let mut battle = Match::new(
            &[
                (Team::Radiant, HeroId::SHADOW_SHAMAN),
                (Team::Radiant, HeroId::AXE),
                (Team::Dire, HeroId::LINA),
            ],
            true,
            false,
        );
        battle.place(&[(0, 0), (250, 0), (900, 0)]);
        battle.learn(0, AbilityId::SHACKLES);
        battle.give_key(0, "item_ultimate_scepter");
        battle.advance(2);

        let ally_axe = battle.handle(0, 1);
        let slot = Match::slot(battle.hero(0), AbilityId::SHACKLES);
        let rejected = battle.send(
            0,
            None,
            Order::Cast {
                slot,
                target: Target::Unit(ally_axe),
            },
        );
        battle.advance(18);

        let shackling = battle
            .hero(1)
            .effects
            .iter()
            .any(|e| e.id == EffectId::SHADOW_SHAMAN_SHACKLES);
        assert!(
            rejected.is_empty() && shackling,
            "Scepter Shackles must be castable on allied heroes (rejected={rejected:?}, ally_shackled={shackling})"
        );
    }

    #[test]
    fn silencer_aoe_last_word_talent_casts_on_ground_and_ignores_linkens() {
        let mut battle = Match::new(
            &[(Team::Radiant, HeroId::SILENCER), (Team::Dire, HeroId::AXE)],
            true,
            false,
        );
        battle.place(&[(0, 0), (400, 0)]);
        battle.level_up(0, 19);
        battle.learn(0, AbilityId::LAST_WORD);
        // TalentSlot(4) is Silencer's level 20 +250 AoE Last Word talent.
        battle.order(
            0,
            None,
            Order::LearnTalent {
                talent: TalentSlot(4),
            },
        );
        battle.give_key(1, "item_sphere");
        battle.advance(2);

        let slot = Match::slot(battle.hero(0), AbilityId::LAST_WORD);
        let ground = ARENA + Vec2::from_ints(420, 0);
        let rejected = battle.send(
            0,
            None,
            Order::Cast {
                slot,
                target: Target::Pos(ground),
            },
        );
        battle.advance(20);

        let afflicted = battle
            .hero(1)
            .effects
            .iter()
            .any(|e| e.id == EffectId::LAST_WORD);
        assert!(
            rejected.is_empty() && afflicted,
            "L20 +250 AoE Last Word talent must be ground-targeted and ignore Linken's Sphere (rejected={rejected:?}, afflicted={afflicted})"
        );
    }
}

mod shard_12 {
    use super::common;

    use bota_core::{DOTA_ID, NeutralAbility, NeutralKind, item_by_key};
    use bota_proto::{
        AbilitySlot, Cheat, EntityId, EventKind, HeroId, ItemId, ItemSlot, Order, OutgoingOrder,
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
    fn wildkin_tornado_accepts_an_enemy_hero_as_the_cast_target() {
        let mut game = Match::new(&[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SVEN)]);
        game.place(0, ARENA);
        game.place(1, east(550));
        let wildkin = capture_neutral(&mut game, NeutralKind::Wildkin, east(250));

        let sven = game.target(0, 1);
        cast_neutral(&mut game, wildkin, NeutralAbility::Tornado, sven);
        game.advance(32);
        let world = game.game.world();
        assert!(
            world
                .entities
                .iter()
                .any(|entity| world.neutral.get(entity) == Some(&NeutralKind::WildkinTornado)),
            "Wildkin must be able to cast Tornado on an enemy hero and summon the Tornado"
        );
    }
}

mod shard_13 {
    use super::common;

    use bota_core::{DOTA_ID, NeutralAbility, NeutralKind, item_by_key, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EntityId, EventKind, HeroId, Inflictor, ItemSlot, Order,
        OutgoingOrder, RejectReason, RuneKind, ServerMsg, StatusFlags, Target, Team, UnitView,
        Vec2, WorldView,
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

        fn train(&mut self, seat: usize, id: AbilityId) -> AbilitySlot {
            let slot = ability_slot(self.hero(seat), id);
            self.cheat(seat, Cheat::LearnAbility { slot: slot.0 });
            slot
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

    #[test]
    fn tiny_toss_can_land_an_allied_hero_at_a_visible_bounty_rune() {
        let mut scenario = Match::start(&[
            (Team::Radiant, HeroId::TINY),
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ]);
        let toss = scenario.train(0, AbilityId::TINY_TOSS);
        scenario.cheat(
            0,
            Cheat::SpawnRune {
                kind: RuneKind::Bounty,
                at: ARENA,
            },
        );
        let pos = scenario
            .game
            .world()
            .view_full()
            .runes
            .iter()
            .find(|rune| rune.kind == RuneKind::Bounty)
            .expect("spawned bounty rune")
            .pos;
        scenario.place(0, pos - Vec2::from_ints(430, 0));
        scenario.place(1, scenario.hero(0).pos + Vec2::from_ints(0, 90));
        scenario.advance(2);
        let rune = *scenario.views[0]
            .runes
            .iter()
            .find(|rune| rune.pos == pos)
            .expect("Tiny can see bounty rune");
        let before = scenario.hero(1).pos;
        assert!(before.within(scenario.hero(0).pos, rules::units(300)));
        assert!(!before.within(rune.pos, rules::units(300)));

        let rejected = scenario.order_for(
            0,
            None,
            Order::Cast {
                slot: toss,
                target: Target::Unit(rune.id),
            },
        );
        scenario.advance(50);
        let landed = scenario.hero(1).pos.within(rune.pos, rules::units(100));
        let cast = scenario.events.iter().any(|event| {
            matches!(
                event,
                EventKind::AbilityCast {
                    ability: AbilityId::TINY_TOSS,
                    ..
                }
            )
        });
        assert!(
            landed && cast,
            "Toss must carry Axe to the selected bounty rune: rejected={rejected:?}, cast={cast}, landed={landed}"
        );
        assert!(
            scenario.views[0]
                .runes
                .iter()
                .any(|held| held.id == rune.id),
            "Toss leaves the rune on the ground"
        );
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
    fn rooted_dominated_ogre_seal_cannot_cast_seal_flop() {
        let mut scenario = Match::start(&[
            (Team::Radiant, HeroId::TIDEHUNTER),
            (Team::Dire, HeroId::CRYSTAL_MAIDEN),
        ]);
        scenario.place(0, ARENA);
        scenario.place(1, ARENA + Vec2::from_ints(390, 0));
        let seal = dominate(&mut scenario, NeutralKind::OgreSeal, Vec2::from_ints(90, 0));
        let atos = scenario.give(1, "item_rod_of_atos");
        let entity = scenario
            .game
            .entity_named(0, seal)
            .expect("controlled seal entity");
        let to_root = scenario
            .game
            .handle_of(1, entity)
            .expect("Crystal Maiden sees seal");
        scenario.order(
            1,
            Order::Use {
                slot: atos,
                target: Target::Unit(to_root),
            },
        );
        scenario.advance(20);
        let unit = scenario.views[0]
            .unit(seal)
            .expect("controlled seal in snapshot");
        assert_ne!(
            unit.statuses.bits & StatusFlags::ROOTED,
            0,
            "Rod of Atos roots the seal"
        );
        let slot = ability_slot(unit, NeutralAbility::SealFlop.id());
        let before = unit.pos;
        let rejected = scenario.order_for(
            0,
            Some(seal),
            Order::Cast {
                slot,
                target: Target::None,
            },
        );
        scenario.advance(30);
        let cast = scenario.events.iter().any(|event| matches!(event, EventKind::AbilityCast { caster, ability, .. } if *caster == seal && *ability == NeutralAbility::SealFlop.id()));
        let moved = scenario.views[0]
            .unit(seal)
            .expect("seal remains alive")
            .pos
            != before;
        assert!(
            !cast && !moved,
            "Rod of Atos root must prevent Seal Flop: rejected={rejected:?}, cast={cast}, moved={moved}"
        );
    }

    #[test]
    fn skypiercer_disarm_publishes_its_own_modifier_identity_on_kez() {
        let mut scenario =
            Match::start(&[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::KEZ)]);
        scenario.place(0, ARENA);
        scenario.place(1, ARENA + Vec2::from_ints(250, 0));
        let slot = scenario.give(0, "item_skypiercer");
        scenario.order(
            0,
            Order::Use {
                slot,
                target: scenario.target(0, 1),
            },
        );
        scenario.advance(12);
        assert_ne!(
            scenario.hero(1).statuses.bits & StatusFlags::DISARMED,
            0,
            "Skypiercer disarmed Kez"
        );
        let item = item_by_key("item_skypiercer").expect("Skypiercer item ID");
        let effect = scenario
            .hero(1)
            .effects
            .iter()
            .find(|effect| effect.inflictor == Some(Inflictor::Item(item)))
            .expect("Kez's view attributes Disarm to Skypiercer");
        let name = bota_core::effect_def(effect.id)
            .expect("effect has a registered identity")
            .key;
        assert_eq!(
            name, "modifier_skypiercer_debuff",
            "Skypiercer's active disarm must have its own modifier identity"
        );
    }
}

mod shard_14 {
    use super::common;

    use bota_core::{DOTA_ID, item_by_key};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EntityId, EventKind, HeroId, ItemId, ItemSlot, MatchInfo,
        Order, OutgoingOrder, RejectReason, ServerMsg, SlotId, Target, Team, UnitView, Vec2,
        WorldView,
    };
    use bota_server::{
        game::{Entity, OrderDelay},
        local::LocalMatch,
    };

    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    struct Match {
        game: LocalMatch,
        info: MatchInfo,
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
                info: config.info(),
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

        fn cast_occurred(&self, seat: usize, ability: AbilityId) -> bool {
            let caster = self.hero(seat).id;
            self.events[seat].iter().any(|event| {
                matches!(event, EventKind::AbilityCast { caster: who, ability: what, .. }
                    if *who == caster && *what == ability)
            })
        }
    }

    fn east(distance: i32) -> Vec2 {
        ARENA + Vec2::from_ints(distance, 0)
    }

    #[test]
    fn walrus_kick_accepts_vector_target_with_scepter() {
        let mut game = Match::duel(HeroId::TUSK, HeroId::AXE);
        game.place(1, east(150));
        game.level(0);
        game.cheat(0, Cheat::ToggleUpgrade { scepter: true });
        let first_position = game.hero(1).pos;
        let Target::Unit(unit) = game.target(0, 1) else {
            unreachable!()
        };
        let vector = Target::VectorUnit {
            unit,
            end: first_position + Vec2::from_ints(0, 400),
        };
        let order = game.cast_order(0, AbilityId::WALRUS_KICK, vector);
        let rejection = game.submit(0, None, order);
        game.advance(55);
        assert_eq!(
            (rejection, game.cast_occurred(0, AbilityId::WALRUS_KICK)),
            (None, true),
            "Scepter Walrus Kick must accept a unit and a drawn kick direction"
        );
    }

    #[test]
    fn double_tapping_swift_blink_moves_toward_the_teams_fountain() {
        use bota_client_core::ui::{App, Press, Slot, press};

        let mut game = Match::duel(HeroId::AXE, HeroId::VIPER);
        let swift_blink = game.give(0, "item_swift_blink");
        let Order::Use { slot, .. } = game.item_order(0, swift_blink, Target::None) else {
            unreachable!();
        };
        let slot = Slot::Item(slot.0);
        let player = bota_client_core::ReplayPlayer::from_reader(std::io::Cursor::new(Vec::new()));
        let source = bota_client_core::Source::Replay(Box::new(player));
        let mut app = App::new(source);
        app.my_slot = Some(SlotId(0));
        app.handle(ServerMsg::MatchStart {
            info: game.info.clone(),
        });
        app.handle(ServerMsg::Snapshot {
            view: game.views[0].clone(),
        });
        assert_eq!(
            press(&app, slot, false),
            Press::Aim(slot),
            "setup: the first press aims Swift Blink"
        );
        app.aiming = Some(slot);

        let from = game.hero(0).pos;
        let home = bota_core::fountain_pos(bota_core::map_of(DOTA_ID), Team::Radiant);
        let second_press = press(&app, slot, false);
        if let Press::Send(order) = second_press.clone() {
            game.submit(0, None, order);
            game.advance(12);
        }
        let advanced = home.distance_squared(game.hero(0).pos) < home.distance_squared(from);
        assert!(
            advanced,
            "Double-tapping Swift Blink must blink toward the Radiant fountain, second press {second_press:?}"
        );
    }
}

mod shard_15 {
    use super::common;

    use bota_core::NeutralKind;
    use bota_core::rules;
    use bota_proto::{
        Cheat, EntityId, EventKind, HeroId, Order, OutgoingOrder, Pick, RejectReason, RulePreset,
        ServerMsg, SlotId, Target, Team, Vec2, WorldView,
    };
    use bota_server::{
        game::{MatchConfig, OrderDelay},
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
    fn gold_creep_intrinsic_multiplies_its_spawned_stats_and_kill_bounties() {
        let mut game = ParityHarness::duel(HeroId::SVEN, HeroId::AXE);
        game.teleport(0, Vec2::from_ints(8000, 5000));
        game.teleport(1, Vec2::from_ints(8000, 2000));
        let mut actual = Vec::new();
        let profiles = [
            (NeutralKind::MudGolemGold, 38..=42),
            (NeutralKind::EnragedWildkinGold, 116..=128),
            (NeutralKind::PolarFurbolgChampionGold, 60..=76),
        ];
        for (kind, gold_range) in &profiles {
            let world = game.game.world_mut();
            let neutral = world.spawn_neutral(*kind, Vec2::from_ints(8150, 5000), 0, 0);
            world.settle();
            game.advance(1);
            let handle = game
                .game
                .handle_of(0, neutral)
                .expect("gold neutral is in the viewing side's sight");
            let neutral_view = game.views[0]
                .unit(handle)
                .expect("gold neutral in snapshot");
            let (max_hp, damage_min, damage_max) = (
                neutral_view.max_hp,
                neutral_view.attack_damage_min,
                neutral_view.attack_damage_max,
            );
            let xp_before = game.views[0].players[0].xp;
            let gold_before = game.views[0].players[0].gold.expect("own balance");
            game.cheat(
                0,
                Cheat::Destroy {
                    target: Target::Unit(handle),
                },
            );
            game.advance(1);
            assert!(game.views[0].unit(handle).is_none(), "gold neutral died");
            let xp = game.views[0].players[0].xp - xp_before;
            let gold = game.views[0].players[0].gold.expect("own balance") - gold_before;
            actual.push((
                *kind,
                max_hp,
                damage_min,
                damage_max,
                xp,
                gold_range.contains(&gold) && gold % 2 == 0,
            ));
        }
        assert_eq!(
            actual,
            [
                (NeutralKind::MudGolemGold, 2250, 72, 78, 64, true),
                (NeutralKind::EnragedWildkinGold, 2850, 150, 168, 180, true),
                (
                    NeutralKind::PolarFurbolgChampionGold,
                    2100,
                    117,
                    132,
                    132,
                    true
                ),
            ],
            "the gold intrinsic must be applied when these explicitly spawned variant units enter the match"
        );
    }
}
