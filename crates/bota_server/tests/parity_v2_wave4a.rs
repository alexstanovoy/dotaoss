//! Wave 4A of the canonical Dota 7.42a build 6997 parity corpus.

mod common;

mod shard_01 {
    use super::common;

    use bota_core::{DOTA_ID, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, DamageKind, EffectId, EffectView, EntityId, EventKind,
        Fixed, HeroId, Inflictor, Order, OutgoingOrder, RejectReason, RulePreset, RuneKind,
        ServerMsg, Target, Team, UnitView, Vec2, WorldView,
    };
    use bota_server::{
        game::{OrderDelay, UnitOrder},
        local::LocalMatch,
    };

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
                scenario.stop(seat);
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
            // Aimed casts clear the standing order. Keep incidental attacks out of spell checks.
            let caster = self.game.hero_of(seat).expect("seat hero");
            self.game.world_mut().set_order(caster, UnitOrder::Stand);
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
    fn alchemist_concoction_applies_corrosive_weaponry_to_enemy() {
        let mut m = Scenario::duel(HeroId::ALCHEMIST, HeroId::LINA);
        m.level(0);
        m.cast(0, AbilityId::UNSTABLE_CONCOCTION, Target::None);
        m.advance(75);
        m.cast_at_hero(0, AbilityId::UNSTABLE_CONCOCTION_THROW, 1);
        m.until(45, |m| {
            m.events[1].iter().any(|event| {
                matches!(
                    event,
                    EventKind::Damaged {
                        inflictor: Some(Inflictor::Ability(
                            AbilityId::UNSTABLE_CONCOCTION_THROW | AbilityId::UNSTABLE_CONCOCTION
                        )),
                        ..
                    }
                )
            })
        });
        let stacks = m
            .effect(1, EffectId::CORROSIVE_WEAPONRY)
            .and_then(|effect| effect.stacks);
        // "1 stack per second of brew time": the data does not say how a part second rounds, so
        // the 2.7 s brew is held to at least its 2 whole seconds.
        assert!(
            stacks.is_some_and(|count| count >= 2),
            "Concoction brewed for over two seconds applied {stacks:?} Corrosive Weaponry stacks"
        );
    }

    #[test]
    fn arc_warden_magnetic_field_activates_power_rune_without_pickup_order() {
        let mut m = Scenario::duel(HeroId::ARC_WARDEN, HeroId::LINA);
        m.learn(0, AbilityId::MAGNETIC_FIELD);
        let spot = bota_core::map_of(DOTA_ID)
            .rune_spots
            .iter()
            .min_by_key(|spot| spot.at.distance_squared(WEST))
            .expect("map rune spot")
            .at;
        m.place(
            0,
            Vec2 {
                x: spot.x + Fixed::from_int(350),
                y: spot.y,
            },
        );
        m.cheat(
            0,
            Cheat::SpawnRune {
                kind: RuneKind::Haste,
                at: spot,
            },
        );
        let rune = *m
            .view(0)
            .runes
            .iter()
            .find(|rune| rune.kind == RuneKind::Haste)
            .expect("spawned Haste rune");
        m.cast(0, AbilityId::MAGNETIC_FIELD, Target::Pos(rune.pos));
        m.advance(75);
        assert!(m.events[0].iter().any(|event| matches!(
            event,
            EventKind::AbilityCast {
                ability: AbilityId::MAGNETIC_FIELD,
                ..
            }
        )));
        assert!(
            !m.view(0).runes.iter().any(|held| held.id == rune.id),
            "Haste rune remained on the ground inside Magnetic Field"
        );
    }

    #[test]
    fn batrider_smoldering_resin_deals_physical_damage_after_attack() {
        let mut m = Scenario::duel(HeroId::BATRIDER, HeroId::LINA);
        m.attack(0, 1);
        m.until(120, |m| m.effect(1, EffectId::SMOLDERING_RESIN).is_some());
        m.stop(0);
        m.until(60, |m| {
            m.events[1].iter().any(|event| {
                matches!(
                    event,
                    EventKind::Damaged {
                        inflictor: Some(Inflictor::Ability(AbilityId::SMOLDERING_RESIN)),
                        ..
                    }
                )
            })
        });
        let kind = m.events[1].iter().find_map(|event| match event {
            EventKind::Damaged {
                kind,
                inflictor: Some(Inflictor::Ability(AbilityId::SMOLDERING_RESIN)),
                ..
            } => Some(*kind),
            _ => None,
        });
        assert_eq!(
            kind,
            Some(DamageKind::Physical),
            "Smoldering Resin tick damage type"
        );
    }

    #[test]
    fn batrider_sticky_napalm_first_cast_deals_only_application_damage() {
        let mut m = Scenario::duel(HeroId::BATRIDER, HeroId::LINA);
        m.learn(0, AbilityId::STICKY_NAPALM);
        m.cast(0, AbilityId::STICKY_NAPALM, Target::Pos(m.hero(1).pos));
        m.advance(30);
        let packets: Vec<_> = m.events[1]
            .iter()
            .filter_map(|event| match event {
                EventKind::Damaged {
                    amount,
                    inflictor: Some(Inflictor::Ability(ability)),
                    ..
                } => Some((*ability, *amount)),
                _ => None,
            })
            .collect();
        assert!(
            packets.iter().any(|(ability, amount)| *ability
                == AbilityId::STICKY_NAPALM_APPLICATION_DAMAGE
                && *amount > 0),
            "setup: Sticky Napalm application must hit"
        );
        assert!(
            packets
                .iter()
                .all(|(ability, _)| *ability != AbilityId::STICKY_NAPALM),
            "first Sticky Napalm cast gained bonus damage from its new stack: {packets:?}"
        );
    }

    #[test]
    fn bane_nightmare_transfers_full_duration_to_attacking_hero() {
        let mut m = Scenario::new(&[
            (Team::Radiant, HeroId::BANE),
            (Team::Radiant, HeroId::LINA),
            (Team::Dire, HeroId::SVEN),
        ]);
        m.learn(0, AbilityId::NIGHTMARE);
        m.place(1, Vec2::from_ints(8560, 5150));
        m.cast_at_hero(0, AbilityId::NIGHTMARE, 2);
        m.until(30, |m| m.effect(2, EffectId::BANE_NIGHTMARE).is_some());
        m.advance(33);
        m.attack(1, 2);
        m.until(45, |m| m.effect(1, EffectId::BANE_NIGHTMARE).is_some());
        let transferred = m.effect(1, EffectId::BANE_NIGHTMARE).unwrap();
        assert!(
            m.effect(2, EffectId::BANE_NIGHTMARE).is_none(),
            "Nightmare transferred to Lina"
        );
        assert_eq!(
            transferred.ticks_total,
            Some(90),
            "rank-one Nightmare transfers with a full three-second duration"
        );
    }
}

mod shard_02 {
    use super::common;

    use bota_core::{DOTA_ID, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EntityId, EventKind, HeroId, Order, OutgoingOrder,
        ServerMsg, Target, Team, UnitView, Vec2, WorldView,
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
    fn chaos_knight_reality_rift_turns_the_enemy_to_face_chaos_knight() {
        let mut duel = Duel::new(HeroId::CHAOS_KNIGHT, HeroId::SVEN);
        duel.learn(AbilityId::REALITY_RIFT);
        duel.order(
            1,
            None,
            Order::Move {
                target: Target::Pos(Vec2::from_ints(8600, 5000)),
            },
        );
        // A turn from the spawn's heading takes the first 14.81 degrees, then 21.6 a tick.
        duel.advance(12);
        duel.order(
            1,
            None,
            Order::Move {
                target: Target::None,
            },
        );
        let facing_away = duel.hero(1).facing;
        assert!(
            duel.hero(1).pos.x > duel.hero(0).pos.x && facing_away.brads.wrapping_add(512) <= 1024,
            "Sven starts east of Chaos Knight, facing away"
        );

        duel.cast(
            None,
            AbilityId::REALITY_RIFT,
            Target::Unit(duel.hero_handle(0, 1)),
        );
        duel.advance(20);
        duel.assert_cast(duel.hero_handle(0, 0), AbilityId::REALITY_RIFT);
        let gap = duel
            .hero(1)
            .facing
            .brads
            .wrapping_sub(duel.hero(0).facing.brads);
        assert_eq!(
            gap, 32768,
            "Reality Rift turns both heroes to face one another, Sven previously {facing_away:?}"
        );
    }
}

mod shard_03 {
    use super::common;

    use bota_core::{DOTA_ID, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, HeroId, Order, OutgoingOrder,
        RejectReason, ServerMsg, SlotId, Target, Team, UnitView, Vec2, WorldView,
    };
    use bota_server::{game::Entity, game::OrderDelay, local::LocalMatch};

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
            assert!(
                streams[0]
                    .iter()
                    .any(|message| matches!(message, ServerMsg::MatchStart { .. })),
                "match start message"
            );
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
    }

    #[test]
    fn dawnbreaker_celestial_hammer_leaves_a_fire_trail_on_automatic_return() {
        let mut m = Match::duel(HeroId::DAWNBREAKER, HeroId::AXE);
        m.learn(0, AbilityId::CELESTIAL_HAMMER);
        m.teleport(1, ARENA + Vec2::from_ints(750, 500));
        m.cast(
            0,
            AbilityId::CELESTIAL_HAMMER,
            Target::Pos(ARENA + Vec2::from_ints(650, 0)),
        );
        let mut saw_fire = false;
        for _ in 0..160 {
            m.wait(1);
            saw_fire |= m.views[0]
                .ground_zones
                .iter()
                .any(|zone| zone.ability == AbilityId::CELESTIAL_HAMMER);
        }
        assert!(
            saw_fire,
            "Celestial Hammer must leave fire on its automatic return without Converge"
        );
    }

    #[test]
    fn disruptor_thunder_strike_pulse_slows_attack_speed() {
        let mut m = Match::duel(HeroId::DISRUPTOR, HeroId::AXE);
        m.learn(0, AbilityId::THUNDER_STRIKE);
        let before = m.hero(1).attack_speed;
        m.cast(0, AbilityId::THUNDER_STRIKE, m.target(0, 1));
        for _ in 0..28 {
            if m.has_effect(1, EffectId::THUNDER_STRIKE_SLOW) {
                break;
            }
            m.wait(1);
        }
        assert!(
            m.has_effect(1, EffectId::THUNDER_STRIKE_SLOW),
            "Thunder Strike applied the pulse slow"
        );
        // Axe: 100 base + 18 agility. slow_amount 100 clamps at the floor 100 + max(18 - 100, -80) = 20.
        assert_eq!(before, 118, "setup: Axe attack speed before the pulse");
        assert_eq!(
            m.hero(1).attack_speed,
            20,
            "Thunder Strike must slow attack speed on each pulse; before={before}"
        );
    }
}

mod shard_04 {
    use super::common;

    use bota_core::{item_by_key, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, Fixed, HeroId, Inflictor,
        ItemSlot, Order, OutgoingOrder, RejectReason, ServerMsg, Target, Team, UnitView, Vec2,
        WorldView,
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

    fn damaged(event: &EventKind, unit: EntityId, source: Option<Inflictor>) -> bool {
        matches!(event, EventKind::Damaged { target, inflictor, amount, .. }
            if *target == unit && *inflictor == source && *amount > 0)
    }

    fn has_effect(unit: &UnitView, id: EffectId) -> bool {
        unit.effects.iter().any(|effect| effect.id == id)
    }

    #[test]
    fn dragon_tail_has_base_splash_without_wyrms_wrath() {
        let mut game = Match::new(&[HeroId::DRAGON_KNIGHT, HeroId::AXE, HeroId::SVEN], false);
        let tail = game.learn(0, AbilityId::DRAGON_TAIL);
        game.place(0, ARENA + Vec2::from_ints(-105, 0));
        game.place(1, ARENA);
        let boots = game.give(2, "item_phase_boots");
        game.order(
            2,
            Order::Use {
                slot: boots,
                target: Target::None,
            },
        );
        game.place(2, ARENA + Vec2::from_ints(0, 40));
        assert!(
            game.hero(1)
                .pos
                .within(game.hero(2).pos, Fixed::from_int(50)),
            "setup: target and bystander within base radius: target={:?}, bystander={:?}",
            game.hero(1).pos,
            game.hero(2).pos
        );
        let source = Some(Inflictor::Ability(AbilityId::DRAGON_TAIL));
        game.cast(0, tail, game.target(0, 1));
        game.advance(SECOND);
        assert!(
            game.events[1]
                .iter()
                .any(|event| damaged(event, game.hero(1).id, source)),
            "setup: primary target took Dragon Tail damage"
        );
        assert!(
            game.events[2]
                .iter()
                .any(|event| damaged(event, game.hero(2).id, source)),
            "Dragon Tail should damage a second enemy inside its base 50 radius"
        );
    }

    #[test]
    fn drow_multishot_deals_learned_frost_arrows_bonus_damage() {
        fn first_arrow_damage(learn_frost: bool) -> i32 {
            let mut game = Match::new(&[HeroId::DROW_RANGER, HeroId::AXE], false);
            let multishot = game.learn(0, AbilityId::MULTISHOT);
            if learn_frost {
                game.learn(0, AbilityId::FROST_ARROWS);
            }
            let target = game.hero(1).id;
            game.cast(0, multishot, Target::Pos(game.hero(1).pos));
            game.advance(SECOND);
            if learn_frost {
                assert!(
                    has_effect(game.hero(1), EffectId::FROST_ARROWS_SLOW),
                    "setup: Multishot applied the learned Frost Arrows slow"
                );
            }
            game.events[1]
                .iter()
                .find_map(|event| match event {
                    EventKind::Damaged {
                        target: hit,
                        inflictor: Some(Inflictor::Ability(AbilityId::MULTISHOT)),
                        amount,
                        ..
                    } if *hit == target && *amount > 0 => Some(*amount),
                    _ => None,
                })
                .expect("setup: Multishot hits Axe")
        }

        let without_frost = first_arrow_damage(false);
        let with_frost = first_arrow_damage(true);
        assert!(
            with_frost > without_frost,
            "Multishot should deal learned Frost Arrows bonus damage to a target without debuff immunity: with={with_frost}, without={without_frost}"
        );
    }
}

mod shard_05 {
    use super::common;

    use bota_core::{NeutralKind, item_by_key, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, Fixed, HeroId, ItemId,
        ItemSlot, Order, OutgoingOrder, RejectReason, ServerMsg, StatusFlags, Target, Team,
        UnitView, Vec2, WorldView,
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
            if picks.first() == Some(&(Team::Radiant, HeroId::HOODWINK)) {
                // The reference scenarios supplied sight over the arena.
                let center = ARENA + Vec2::from_ints(250, 0);
                for side in [Team::Radiant, Team::Dire] {
                    game.game.world_mut().add_fow_viewer(
                        side,
                        center,
                        800,
                        8 * rules::TICKS_PER_SECOND,
                    );
                }
            }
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
    fn hoodwink_bushwhack_pulls_each_enemy_to_its_nearest_tree() {
        let mut m = Match::new(&[
            (Team::Radiant, HeroId::HOODWINK),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ]);
        let center = Vec2::from_ints(8250, 5000);
        let west = center + Vec2::from_ints(-95, 0);
        let east = center + Vec2::from_ints(175, 0);
        m.place(0, center + Vec2::from_ints(0, -230));
        m.place(1, west + Vec2::from_ints(0, -100));
        m.place(2, east + Vec2::from_ints(0, -100));
        m.level_and_max(0);
        plant_tree(&mut m, west);
        plant_tree(&mut m, east);
        m.cast(0, AbilityId::HOODWINK_BUSHWHACK, Target::Pos(center));
        m.advance(27);
        assert!(
            m.hero(1).statuses.bits & StatusFlags::STUNNED != 0,
            "fixture: Bushwhack must catch Axe"
        );
        assert!(
            m.hero(2).statuses.bits & StatusFlags::STUNNED != 0,
            "fixture: Bushwhack must catch Sven"
        );
        let sven = m.hero(2).pos;
        assert!(
            sven.distance_squared(east) < sven.distance_squared(west),
            "Bushwhack must pull Sven toward the nearer eastern tree at {east:?}; landed at {sven:?}"
        );
    }

    #[test]
    fn invoker_cold_snap_requires_damage_above_the_ten_point_threshold() {
        let mut game = Match::new(&[(Team::Radiant, HeroId::INVOKER), (Team::Dire, HeroId::AXE)]);
        game.level_and_max(0);
        game.place(0, ARENA);
        game.place(1, ARENA + Vec2::from_ints(250, 0));
        game.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
        invoke(&mut game, [AbilityId::QUAS; 3]);
        let axe = game.handle(0, 1);
        game.cast(0, AbilityId::COLD_SNAP, Target::Unit(axe));
        game.advance(35);
        assert!(
            game.hero(1)
                .effects
                .iter()
                .any(|effect| effect.id == EffectId::COLD_SNAP),
            "the original Cold Snap debuff is active"
        );
        assert_eq!(
            game.hero(1).statuses.bits & StatusFlags::STUNNED,
            0,
            "the initial freeze ended"
        );

        game.cheat(
            0,
            Cheat::Damage {
                target: Target::Unit(axe),
                amount: 10,
                kind: bota_proto::DamageKind::Pure,
            },
        );
        let extra_freeze = game.hero(1).statuses.bits & StatusFlags::STUNNED != 0;
        assert!(
            !extra_freeze,
            "exactly 10 post-mitigation damage must not trigger another Cold Snap freeze"
        );
    }

    #[test]
    fn invoker_sun_strike_grants_experience_for_remote_neutral_kills() {
        let mut game = Match::new(&[(Team::Radiant, HeroId::INVOKER), (Team::Dire, HeroId::AXE)]);
        game.level_and_max(0);
        invoke(&mut game, [AbilityId::EXORT; 3]);
        game.place(0, ARENA);

        let remote = Vec2::from_ints(11300, 11000);
        let kobold = game
            .game
            .world_mut()
            .spawn_neutral(NeutralKind::Kobold, remote, 0, 0);
        game.advance(1);
        let target = game
            .game
            .world()
            .transform
            .get(kobold)
            .expect("neutral Kobold's transform")
            .pos;
        assert!(
            !target.within(game.hero(0).pos, rules::units(rules::XP_RADIUS)),
            "the neutral victim starts outside normal XP range"
        );
        let xp = game.views[0].players[0].xp;
        game.cast(0, AbilityId::SUN_STRIKE, Target::Pos(target));
        game.advance(65);
        assert!(
            !game.game.world().alive(kobold),
            "Sun Strike killed the neutral Kobold"
        );
        // npc_dota_neutral_kobold BountyXP 18, all to the lone killer.
        assert_eq!(
            game.views[0].players[0].xp - xp,
            18,
            "Invoker must earn XP when Sun Strike kills a neutral outside normal XP range"
        );
    }

    #[test]
    #[rustfmt::skip]
    fn hoodwink_decoy_aims_and_fires_sharpshooter_without_player_input() {
        let mut m = Match::new(&[(Team::Radiant, HeroId::HOODWINK), (Team::Dire, HeroId::AXE)]);
        m.place(0, Vec2::from_ints(8000, 5000));
        m.place(1, Vec2::from_ints(8650, 5000));
        m.hold_all();
        m.level_and_max(0);
        m.give(0, "item_ultimate_scepter");
        m.cast(0, AbilityId::HOODWINK_DECOY, Target::None);
        m.advance(25);
        assert!(
            !m.game.world().hoodwink.decoys.is_empty(),
            "fixture: the Scepter cast must spawn a Decoy"
        );
        let axe = m.hero(1).id;
        for _ in 0..130 {
            if m.events[1].iter().any(|event| matches!(event,
                EventKind::Damaged { target, inflictor: Some(bota_proto::Inflictor::Ability(AbilityId::HOODWINK_SHARPSHOOTER)), .. }
                if *target == axe
            )) {
                return;
            }
            m.advance(1);
        }
        panic!("the Decoy must aim and fire a reduced-damage Sharpshooter at the nearest enemy hero");
    }
}

mod shard_06 {
    use super::common;

    use bota_core::{DOTA_ID, NeutralKind, item_by_key, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, Fixed, HeroId, Inflictor,
        ItemId, ItemSlot, Order, OutgoingOrder, ServerMsg, SlotId, Target, Team, UnitView, Vec2,
        WorldView,
    };
    use bota_server::{game::Entity, game::MatchConfig, game::OrderDelay, local::LocalMatch};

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

        fn cooldown(&self, seat: usize, ability: AbilityId) -> u32 {
            self.hero(seat)
                .abilities
                .iter()
                .find(|entry| entry.id == ability)
                .expect("ability in HUD")
                .cooldown_left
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

    fn leave_allied_hero_with_shard() -> Match {
        let mut scenario = Match::new(&[
            (Team::Radiant, HeroId::LIFE_STEALER),
            (Team::Radiant, HeroId::SVEN),
            (Team::Dire, HeroId::AXE),
        ]);
        scenario.level(0);
        scenario.place(0, ARENA);
        scenario.place(1, ARENA + Vec2::from_ints(100, 0));
        scenario.place(2, ARENA + Vec2::from_ints(250, 0));
        scenario.cheat(0, Cheat::ToggleUpgrade { scepter: false });
        assert!(
            scenario.views[0]
                .player(SlotId(0))
                .and_then(|player| player.upgrades)
                .is_some_and(|upgrades| upgrades.shard),
            "setup: Lifestealer has Shard"
        );
        scenario.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 1);
        scenario.cast(0, AbilityId::INFEST, scenario.target(0, 1));
        scenario.advance(15);
        assert!(
            scenario.effect(0, EffectId::INFEST),
            "setup: inside allied Sven"
        );
        scenario.cast(0, AbilityId::CONSUME, Target::None);
        scenario.advance(5);
        assert!(
            !scenario.effect(0, EffectId::INFEST),
            "setup: left the allied host"
        );
        let target = scenario.hero(2).id;
        assert!(scenario.events[2].iter().any(|event| matches!(event,
            EventKind::Damaged { target: hit, inflictor: Some(Inflictor::Ability(AbilityId::INFEST)), .. }
                if *hit == target
        )), "setup: the Infest explosion hit Axe");
        scenario
    }

    #[test]
    fn kez_scepter_resets_switch_and_spares_the_alternate_cooldown() {
        let mut scenario = Match::new(&[(Team::Radiant, HeroId::KEZ), (Team::Dire, HeroId::AXE)]);
        scenario.level(0);
        scenario.place(0, ARENA);
        scenario.give(0, "item_ultimate_scepter");

        scenario.cast(0, AbilityId::SWITCH_DISCIPLINE, Target::None);
        assert!(
            scenario.cooldown(0, AbilityId::SWITCH_DISCIPLINE) > 0,
            "setup: switched to Sai"
        );
        scenario.cast(0, AbilityId::FALCON_RUSH, Target::None);
        scenario.advance(2);
        assert!(
            scenario.cast_occurred(0, AbilityId::FALCON_RUSH),
            "setup: Falcon Rush cast"
        );

        let echo = scenario
            .game
            .world()
            .abilities
            .get(scenario.entity(0))
            .expect("Kez ability book")
            .slots
            .iter()
            .find(|entry| entry.id == AbilityId::ECHO_SLASH)
            .expect("Katana counterpart");
        let observed = (
            scenario.cooldown(0, AbilityId::SWITCH_DISCIPLINE),
            echo.cooldown,
        );
        assert_eq!(
            observed,
            (0, 0),
            "Scepter must refresh Switch Discipline and keep Echo Slash ready after the first Sai cast"
        );
    }

    #[test]
    fn lich_chain_frost_bounces_to_a_new_target_during_its_linger_window() {
        let mut scenario = Match::new(&[
            (Team::Radiant, HeroId::LICH),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ]);
        scenario.level(0);
        scenario.place(0, ARENA);
        scenario.place(1, ARENA + Vec2::from_ints(250, 0));
        scenario.place(2, Vec2::from_ints(15000, 15000));
        scenario.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 1);
        let chain = Inflictor::Ability(AbilityId::CHAIN_FROST);
        let first = scenario.handle(0, scenario.entity(1));
        let hit = |event: &EventKind, expected| {
            matches!(event,
                EventKind::Damaged { target, inflictor: Some(inflictor), .. }
                    if *target == expected && *inflictor == chain
            )
        };
        scenario.cast(0, AbilityId::CHAIN_FROST, Target::Unit(first));
        for _ in 0..45 {
            scenario.advance(1);
            if scenario.events[0].iter().any(|event| hit(event, first)) {
                break;
            }
        }
        assert!(
            scenario.events[0].iter().any(|event| hit(event, first)),
            "setup: Chain Frost hit the only target in bounce range"
        );
        scenario.place(2, ARENA + Vec2::from_ints(480, 0));
        let second = scenario.handle(0, scenario.entity(2));
        scenario.advance(40);

        assert!(
            scenario.events[0].iter().any(|event| hit(event, second)),
            "Chain Frost must resume bouncing when a new enemy enters range within two seconds"
        );
    }

    #[test]
    fn lifestealer_shard_applies_open_wounds_on_exit_from_an_allied_hero() {
        let scenario = leave_allied_hero_with_shard();
        assert!(
            scenario.effect(2, EffectId::OPEN_WOUNDS),
            "Shard Infest explosion must apply Open Wounds to Axe when exiting allied Sven"
        );
    }

    #[test]
    fn lifestealer_shard_reserves_infest_burn_for_consumed_creeps() {
        let scenario = leave_allied_hero_with_shard();
        assert!(
            !scenario.effect(2, EffectId::INFEST_DOT),
            "Shard Infest must not burn Axe when the exit consumed no creep"
        );
    }

    #[test]
    fn lion_finger_punch_does_not_credit_an_unmarked_dagon_kill() {
        let mut scenario = Match::new(&[
            (Team::Radiant, HeroId::LION),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ]);
        scenario.level(0);
        scenario.level(1);
        scenario.place(0, ARENA);
        scenario.place(1, ARENA + Vec2::from_ints(420, 0));
        scenario.place(2, ARENA + Vec2::from_ints(0, -320));
        scenario.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 1);
        let dagon = scenario.give(0, "item_dagon");
        scenario.cast(0, AbilityId::FINGER_OF_DEATH, scenario.target(0, 1));
        scenario.advance(24);
        assert_eq!(
            scenario.hero(0).attack_range.to_int(),
            250,
            "setup: melee fist is active"
        );
        assert!(
            !scenario.effect(0, EffectId::LION_FINGER_OF_DEATH_KILL_COUNTER),
            "setup: Axe survived Finger of Death"
        );
        scenario.cheat(
            2,
            Cheat::SetPools {
                health: 10,
                mana: 100,
            },
        );
        let sven = scenario.handle(0, scenario.entity(2));
        scenario.use_item(0, dagon, Target::Unit(sven));
        scenario.advance(15);
        assert!(
            scenario.events[0].iter().any(|event| matches!(event,
                EventKind::Damaged { target, inflictor: Some(Inflictor::Item(i)), .. }
                    if *target == sven && *i == dagon
            )),
            "setup: Dagon hit Sven"
        );
        assert!(
            scenario.events[0].iter().any(|event| matches!(event,
                EventKind::Died { unit, .. } if *unit == sven
            )),
            "setup: Sven died from Dagon"
        );

        assert!(
            !scenario.effect(0, EffectId::LION_FINGER_OF_DEATH_KILL_COUNTER),
            "Finger of Death must grant no stack for Dagon killing an enemy untouched by Finger or its fist"
        );
    }

    #[test]
    fn lifestealer_shard_infest_burn_scales_with_the_consumed_wildkins_health() {
        let burn = |host_hp| {
            let mut scenario = Match::new(&[
                (Team::Radiant, HeroId::LIFE_STEALER),
                (Team::Dire, HeroId::AXE),
            ]);
            scenario.level(0);
            scenario.level(1);
            scenario.place(0, ARENA);
            scenario.place(1, ARENA + Vec2::from_ints(380, 0));
            scenario.cheat(0, Cheat::ToggleUpgrade { scepter: false });
            scenario.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 1);
            let wildkin = scenario.game.world_mut().spawn_neutral(
                NeutralKind::Wildkin,
                ARENA + Vec2::from_ints(120, 0),
                1,
                0,
            );
            scenario.advance(1);
            let host = scenario.handle(0, wildkin);
            scenario.cast(0, AbilityId::INFEST, Target::Unit(host));
            scenario.advance(12);
            assert!(
                scenario.effect(0, EffectId::INFEST),
                "setup: entered neutral Wildkin"
            );
            scenario
                .game
                .world_mut()
                .health
                .get_mut(wildkin)
                .expect("Wildkin health")
                .hp = Fixed::from_int(host_hp);

            scenario.cast(0, AbilityId::CONSUME, Target::None);
            scenario.advance(5);
            assert!(
                scenario.events[0].iter().any(|event| matches!(event,
                    EventKind::Died { unit, .. } if *unit == host
                )),
                "setup: Wildkin was consumed"
            );
            assert!(
                scenario.effect(1, EffectId::INFEST_DOT),
                "setup: consuming Wildkin applied Gorestorm"
            );
            scenario.events[1].clear();
            let axe = scenario.hero(1).id;
            scenario.advance(90);
            scenario.events[1]
                .iter()
                .filter_map(|event| match event {
                    EventKind::Damaged {
                        target,
                        amount,
                        inflictor: Some(Inflictor::Ability(AbilityId::INFEST)),
                        ..
                    } if *target == axe => Some(*amount),
                    _ => None,
                })
                .sum::<i32>()
        };

        let full = burn(300);
        let wounded = burn(100);
        assert!(
            full > wounded && wounded > 0,
            "Gorestorm must burn for more when the consumed Wildkin has more remaining HP (300 HP: {full}, 100 HP: {wounded})"
        );
    }
}

mod shard_07 {
    use super::common;

    use bota_core::{DOTA_ID, item_by_key, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EntityId, EventKind, HeroId, ItemId, Order, OutgoingOrder,
        RejectReason, ServerMsg, SlotId, StatusFlags, Target, Team, UnitView, Vec2, WorldView,
    };
    use bota_server::{
        game::Entity, game::ItemStack, game::NeutralSlot, game::OrderDelay, local::LocalMatch,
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

        fn spirit_bear(&self) -> Entity {
            let world = self.game.world();
            world
                .entities
                .iter()
                .find(|&entity| {
                    world.is_creep_hero(entity) && world.owner.get(entity) == Some(&SlotId(0))
                })
                .expect("setup: Lone Druid summoned Spirit Bear")
        }
    }

    fn has_status(unit: &UnitView, bit: u32) -> bool {
        unit.statuses.bits & bit != 0
    }

    #[test]
    fn lone_druid_true_form_stuns_during_transformation() {
        let mut game = Scenario::duel(HeroId::LONE_DRUID, HeroId::AXE);
        game.max_abilities(0);
        game.cast_tick(0, AbilityId::LONE_DRUID_TRUE_FORM, Target::None);

        assert!(
            has_status(game.hero(0), StatusFlags::STUNNED),
            "True Form must stun Lone Druid during the transformation before melee stats take effect"
        );
    }

    #[test]
    fn lone_druid_savage_roar_fears_enemies_near_the_distant_bear() {
        let mut game = Scenario::duel(HeroId::LONE_DRUID, HeroId::AXE);
        game.max_abilities(0);
        game.cast_tick(0, AbilityId::SPIRIT_BEAR, Target::None);
        game.advance(15);
        let bear = game
            .game
            .world()
            .transform
            .get(game.spirit_bear())
            .expect("Spirit Bear position")
            .pos;
        game.place(0, bear + Vec2::from_ints(800, 0));
        game.place(1, bear + Vec2::from_ints(0, 100));
        game.cast_tick(0, AbilityId::LONE_DRUID_SAVAGE_ROAR, Target::None);

        assert!(
            has_status(game.hero(1), StatusFlags::FEARED),
            "Lone Druid's cast must also roar from his Spirit Bear and fear Axe beside the bear"
        );
    }

    #[test]
    fn spirit_bear_receives_a_copy_of_lone_druids_neutral_artifact() {
        let mut game = Scenario::duel(HeroId::LONE_DRUID, HeroId::AXE);
        game.cheat(0, Cheat::StartGame);
        game.max_abilities(0);
        let artifact = game.equip_artifact(
            0,
            "item_gunpowder_gauntlets",
            "item_enhancement_mystical",
            2,
        );
        assert_eq!(
            game.hero(0).neutral.as_ref().map(|item| item.artifact),
            Some(artifact),
            "setup: Lone Druid has Gunpowder Gauntlets"
        );
        game.cast_tick(0, AbilityId::SPIRIT_BEAR, Target::None);
        game.advance(2);
        let bear = game.views[0]
            .unit(game.handle(0, game.spirit_bear()))
            .expect("owned bear in view");

        assert_eq!(
            bear.neutral.as_ref().map(|item| item.artifact),
            Some(artifact),
            "Spirit Bear must receive a copy of Lone Druid's Gunpowder Gauntlets"
        );
    }

    #[test]
    fn lycan_wolf_bite_uses_rank_three_shapeshift_cooldown() {
        let mut game = Scenario::new(&[
            (Team::Radiant, HeroId::LYCAN),
            (Team::Radiant, HeroId::SVEN),
            (Team::Dire, HeroId::AXE),
        ]);
        game.place(0, ARENA);
        game.place(1, ARENA + Vec2::from_ints(150, 0));
        game.max_abilities(0);
        game.cheat(0, Cheat::ToggleUpgrade { scepter: true });
        let target = game.hero(1).id;

        game.cast_tick(0, AbilityId::WOLF_BITE, Target::Unit(target));
        let slot = game.slot(0, AbilityId::WOLF_BITE);
        let remaining = game.hero(0).abilities[usize::from(slot.0)].cooldown_left;
        let shapeshift = game.slot(0, AbilityId::SHAPESHIFT);
        assert_eq!(
            game.hero(0).abilities[usize::from(shapeshift.0)].level,
            Some(3)
        );
        let expected = 85 * rules::TICKS_PER_SECOND;
        assert_eq!(
            remaining, expected,
            "rank-three Wolf Bite cooldown must match Shapeshift (85s), whole on its cast's tick"
        );
    }
}

mod shard_08 {
    use super::common;

    use bota_core::{DOTA_ID, NeutralKind, item_by_key};
    use bota_proto::{
        Cheat, EntityId, EventKind, HeroId, ItemId, ItemSlot, Order, OutgoingOrder, RejectReason,
        ServerMsg, Target, Team, UnitKind, UnitView, Vec2, WorldView,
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
    fn greater_horn_of_battle_spawns_super_creeps_with_enemy_barracks_intact() {
        let mut scenario = Match::new(
            &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SVEN)],
            true,
        );
        scenario.cheat(0, Cheat::StartGame);
        let horn = scenario.give(0, "item_horn_of_battle_greater");
        let existing: Vec<_> = scenario.views[0].units.iter().map(|unit| unit.id).collect();
        scenario.use_item(0, horn, Target::None);
        scenario.advance(2);
        let max_health = scenario.views[0]
            .units
            .iter()
            .filter(|unit| {
                unit.kind == UnitKind::CreepMelee
                    && unit.team == Team::Radiant
                    && !existing.contains(&unit.id)
            })
            .map(|unit| unit.max_hp)
            .max()
            .expect("setup: Greater Horn produced a Radiant melee creep");
        assert_eq!(
            max_health, 700,
            "Greater Horn must spawn Super melee creeps while enemy barracks stand"
        );
    }

    #[test]
    fn helm_of_the_overlord_keeps_a_dominated_black_dragons_fixed_bounty_at_neutral_growth() {
        let mut scenario = Match::new(
            &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SVEN)],
            true,
        );
        scenario.cheat(0, Cheat::StartGame);
        scenario.place(0, ARENA);
        let dragon = dominate_black_dragon(&mut scenario);
        let bounty = |scenario: &Match| {
            let gold = scenario
                .game
                .world()
                .bounty
                .get(dragon)
                .expect("dragon bounty")
                .gold;
            (gold.min, gold.max)
        };
        assert_eq!(
            bounty(&scenario),
            (250, 250),
            "setup: Overlord set the capture bounty"
        );
        scenario.cheat(0, Cheat::SetGameTime { seconds: 450 });
        scenario.advance(2);
        assert_eq!(
            bounty(&scenario),
            (250, 250),
            "the jungle growth clock must preserve an Overlord-controlled Black Dragon's death bounty"
        );
    }
}

mod shard_12 {
    use super::common;

    use bota_core::{DOTA_ID, NeutralAbility, NeutralKind, item_by_key};
    use bota_proto::{
        AbilitySlot, Cheat, EntityId, EventKind, Fixed, HeroId, ItemId, ItemSlot, Order,
        OutgoingOrder, ServerMsg, Target, Team, UnitView, Vec2, WorldView,
    };
    use bota_server::{game::Entity, game::MatchConfig, game::OrderDelay, local::LocalMatch};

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
    fn wildkin_tornado_uses_the_casts_rank_for_its_flying_speed() {
        let mut game = Match::new(&[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SVEN)]);
        game.cheat(0, Cheat::StartGame);
        game.cheat(0, Cheat::SetGameTime { seconds: 3600 });
        let fountain = game.hero(0).pos;
        let wildkin = capture_neutral(
            &mut game,
            NeutralKind::Wildkin,
            fountain + Vec2::from_ints(150, 0),
        );
        let unit = game.handle(0, wildkin);
        let rank = game.views[0]
            .unit(unit)
            .expect("Wildkin")
            .abilities
            .iter()
            .find(|ability| ability.id == NeutralAbility::Tornado.id())
            .expect("Tornado ability")
            .level;
        assert_eq!(rank, Some(3), "setup: level-three Tornado from Wildkin");

        let dry_target = fountain + Vec2::from_ints(340, 0);
        assert!(
            !game.game.world().ground.water(dry_target),
            "setup: Tornado targeted beside Radiant fountain away from river currents"
        );
        cast_neutral(
            &mut game,
            wildkin,
            NeutralAbility::Tornado,
            Target::Pos(dry_target),
        );
        game.advance(32);
        let world = game.game.world();
        let tornado = world
            .entities
            .iter()
            .find(|&entity| world.neutral.get(entity) == Some(&NeutralKind::WildkinTornado))
            .expect("setup: the cast spawned a Tornado");
        let tornado_view = game.views[0]
            .unit(game.handle(0, tornado))
            .expect("Tornado in its owner's view");

        assert!(
            !world.ground.water(tornado_view.pos),
            "setup: movement speed measured away from river currents"
        );
        assert_eq!(
            tornado_view.move_speed,
            Fixed::from_int(155),
            "Wildkin Tornado must fly at 155 movement speed at rank three"
        );
    }
}

mod shard_15 {
    use super::common;

    use bota_core::{item_by_key, rules};
    use bota_proto::{
        Cheat, EntityId, EventKind, HeroId, ItemId, ItemSlot, Order, OutgoingOrder, Pick,
        RejectReason, RulePreset, ServerMsg, SlotId, Target, Team, UnitKind, UnitView, Vec2,
        WorldView,
    };
    use bota_server::{game::Entity, game::MatchConfig, game::OrderDelay, local::LocalMatch};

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
    }

    fn item(key: &str) -> ItemId {
        item_by_key(key).unwrap_or_else(|| panic!("unknown item key: {key}"))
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
    fn sentry_ward_blocks_a_second_allied_sentry_within_300_units_for_one_second() {
        let mut game = ParityHarness::new(
            &[
                (Team::Radiant, HeroId::SVEN),
                (Team::Radiant, HeroId::LUNA),
                (Team::Dire, HeroId::AXE),
            ],
            false,
            7,
            true,
        );
        let first_slot = game.give(0, "item_ward_sentry");
        let second_slot = game.give(1, "item_ward_sentry");
        let first_position = Vec2::from_ints(8150, 5000);
        let second_position = Vec2::from_ints(8020, 5000);
        let count = |game: &ParityHarness| {
            game.views[0]
                .units
                .iter()
                .filter(|unit| unit.team == Team::Radiant && unit.kind == UnitKind::WardSentry)
                .count()
        };
        game.order(
            0,
            Order::Use {
                slot: first_slot,
                target: Target::Pos(first_position),
            },
        );
        game.advance(3);
        assert_eq!(count(&game), 1, "the first sentry was placed");

        let _ = game.try_order_reasons(
            1,
            Order::Use {
                slot: second_slot,
                target: Target::Pos(second_position),
            },
        );
        game.advance(3);
        assert_eq!(
            count(&game),
            1,
            "the second ally placed a sentry within 300 units and one second"
        );
        assert_eq!(
            game.hero(1).items[usize::from(second_slot.0)].and_then(|ward| ward.charges),
            Some(1),
            "a rejected placement preserves its charge"
        );

        game.advance(rules::TICKS_PER_SECOND);
        game.order(
            1,
            Order::Use {
                slot: second_slot,
                target: Target::Pos(second_position),
            },
        );
        game.advance(3);
        assert_eq!(
            count(&game),
            2,
            "the same point is legal once the one-second guard expires"
        );
    }
}
