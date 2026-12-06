//! Wave 3D of the canonical Dota 7.42a build 6997 parity corpus.

mod common;

mod shard_01 {
    use super::common;

    use bota_core::{DOTA_ID, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EffectView, EntityId, EventKind, HeroId,
        Inflictor, Order, OutgoingOrder, RejectReason, RulePreset, ServerMsg, Target, Team,
        UnitView, Vec2, WorldView,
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

        fn effect(&self, seat: usize, effect: EffectId) -> Option<EffectView> {
            self.hero(seat)
                .effects
                .iter()
                .find(|entry| entry.id == effect)
                .copied()
        }
    }

    #[test]
    fn underlord_invading_force_applies_after_natures_prophet_teleportation() {
        let mut m = Scenario::new(&[
            (Team::Radiant, HeroId::ABYSSAL_UNDERLORD),
            (Team::Radiant, HeroId::FURION),
            (Team::Dire, HeroId::LINA),
        ]);
        m.level(1);
        let destination = Vec2::from_ints(7600, 5000);
        m.cast(1, AbilityId::TELEPORTATION, Target::Pos(destination));
        m.until(150, |m| m.hero(1).pos == destination);
        assert!(
            m.effect(1, EffectId::RAID_BOSS_BARRIER).is_some(),
            "completed allied Teleportation granted no Invading Force barrier"
        );
    }

    #[test]
    fn alchemist_chemical_rage_disjoints_magic_missile() {
        let mut m = Scenario::duel(HeroId::ALCHEMIST, HeroId::VENGEFUL_SPIRIT);
        m.level(0);
        m.learn(1, AbilityId::MAGIC_MISSILE);
        m.place(1, Vec2::from_ints(8550, 5000));
        m.cast_at_hero(1, AbilityId::MAGIC_MISSILE, 0);
        m.until(30, |m| {
            m.view(0)
                .projectiles
                .iter()
                .any(|projectile| projectile.target == Some(m.hero(0).id))
        });
        m.cast(0, AbilityId::CHEMICAL_RAGE, Target::None);
        m.advance(40);
        assert!(
            m.effect(0, EffectId::CHEMICAL_RAGE).is_some(),
            "Chemical Rage completed"
        );
        assert!(
            !m.events[0].iter().any(|event| matches!(
                event,
                EventKind::Damaged {
                    inflictor: Some(Inflictor::Ability(AbilityId::MAGIC_MISSILE)),
                    ..
                }
            )),
            "Magic Missile hit after Chemical Rage started"
        );
    }
}

mod shard_03 {
    use super::common;

    use bota_core::{DOTA_ID, NeutralKind, rules};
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

        fn neutral(&mut self, kind: NeutralKind, at: Vec2) -> Entity {
            let unit = self.game.world_mut().spawn_neutral(kind, at, 0, 0);
            self.wait(1);
            unit
        }
    }

    #[test]
    fn crystal_clone_does_not_apply_unlearned_frostbite_when_enemy_destroys_it() {
        let mut m = Match::duel(HeroId::CRYSTAL_MAIDEN, HeroId::LINA);
        m.cheat(0, Cheat::ToggleUpgrade { scepter: false });
        let frostbite = m.slot(0, AbilityId::FROSTBITE);
        assert_eq!(m.hero(0).abilities[usize::from(frostbite.0)].level, Some(0));
        let dagon = m.give(1, ItemId::DAGON_2);
        m.cast(
            0,
            AbilityId::CRYSTAL_CLONE,
            Target::Pos(ARENA - Vec2::from_ints(240, 0)),
        );
        m.wait(15);
        let clone = m.views[1]
            .units
            .iter()
            .find(|unit| {
                unit.effects
                    .iter()
                    .any(|effect| effect.id == EffectId::CRYSTAL_CLONE_STATUE)
            })
            .expect("enemy can see the Crystal Clone")
            .id;
        m.use_item(1, dagon, Target::Unit(clone));
        m.wait(10);
        assert!(
            m.views[1].unit(clone).is_none_or(|unit| unit.hp == 0),
            "Dagon destroyed the clone"
        );
        assert!(
            !m.has_effect(1, EffectId::FROSTBITE),
            "Crystal Clone must honor Frostbite rank zero"
        );
    }

    #[test]
    fn clinkz_death_pact_rejects_a_level_six_ancient_within_the_rank_cap() {
        let mut m = Match::duel(HeroId::CLINKZ, HeroId::AXE);
        m.cheat(0, Cheat::Levels { count: 12 });
        m.cheat(0, Cheat::MaxAbilities);
        let slot = m.slot(0, AbilityId::DEATH_PACT);
        assert_eq!(m.hero(0).abilities[usize::from(slot.0)].level, Some(3));
        let dragon = m.neutral(NeutralKind::BlackDragon, ARENA + Vec2::from_ints(250, 90));
        let target = Target::Unit(m.handle(0, dragon));
        let reasons = m.try_order(0, Order::Cast { slot, target });
        m.wait(20);
        assert!(
            m.game.world().alive(dragon),
            "rank-three Death Pact must leave the Ancient Black Dragon alive; rejections={reasons:?}"
        );
    }

    #[rustfmt::skip]
    #[test]
    fn disruptor_glimpse_destroys_a_manta_illusion() {
        let mut m = Match::duel(HeroId::DISRUPTOR, HeroId::AXE);
        m.learn(0, AbilityId::GLIMPSE);
        let manta = m.give(1, ItemId::MANTA);
        let axe = m.hero(1).id;
        m.use_item(1, manta, Target::None);
        m.wait(6);
        let illusion = m.views[0]
            .units
            .iter()
            .find(|unit| {
                unit.hero == Some(HeroId::AXE)
                    && m.game
                        .entity_named(0, unit.id)
                        .is_some_and(|entity| m.game.handle_of(1, entity).is_some_and(|own| own != axe))
            })
            .expect("enemy Manta Axe illusion")
            .id;
        let body = m.game.entity_named(0, illusion).expect("illusion entity");
        m.cast(0, AbilityId::GLIMPSE, Target::Unit(illusion));
        m.wait(28);
        assert!(
            m.hero(0).abilities[usize::from(m.slot(0, AbilityId::GLIMPSE).0)].cooldown_left > 0,
            "Glimpse went on cooldown"
        );
        assert!(
            !m.game.world().alive(body),
            "Glimpse must destroy the targeted Manta illusion"
        );
    }

    #[test]
    fn clinkz_death_pact_rejects_a_helm_dominated_harpy_creep_hero() {
        let mut m = Match::duel(HeroId::CLINKZ, HeroId::AXE);
        m.learn(0, AbilityId::DEATH_PACT);
        let helm = m.give(1, ItemId::HELM_OF_THE_DOMINATOR);
        let harpy = m.neutral(NeutralKind::HarpyStorm, ARENA + Vec2::from_ints(180, 100));
        m.use_item(1, helm, Target::Unit(m.handle(1, harpy)));
        m.wait(10);
        assert!(
            m.game.world().is_creep_hero(harpy),
            "Helm upgraded the Harpy to a creep-hero"
        );
        let slot = m.slot(0, AbilityId::DEATH_PACT);
        let target = Target::Unit(m.handle(0, harpy));
        let reasons = m.try_order(0, Order::Cast { slot, target });
        m.wait(15);
        assert!(
            m.game.world().alive(harpy),
            "Death Pact must reject a Helm-dominated Harpy even below the level cap; rejections={reasons:?}"
        );
    }
}

mod shard_04 {
    use super::common;

    use bota_core::{item_by_key, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, HeroId, Inflictor, ItemSlot,
        Order, OutgoingOrder, RejectReason, ServerMsg, StatusFlags, Target, Team, UnitView, Vec2,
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
            // These scenarios exercise casts while the heroes hold their positions.
            let caster = self.game.hero_of(seat).expect("seat has a hero");
            self.game
                .world_mut()
                .set_order(caster, bota_server::game::UnitOrder::Stand);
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
    fn echo_slam_counts_manta_illusions_as_one_echo_each() {
        let mut game = Match::new(&[HeroId::EARTHSHAKER, HeroId::AXE], false);
        let echo = game.learn(0, AbilityId::ECHO_SLAM);
        let manta = game.give(1, "item_manta");
        game.order(
            1,
            Order::Use {
                slot: manta,
                target: Target::None,
            },
        );
        assert!(
            game.wait_for(SECOND, |game| {
                game.views[1]
                    .units
                    .iter()
                    .filter(|unit| unit.hero == Some(HeroId::AXE))
                    .count()
                    == 3
            }),
            "setup: Axe and both Manta illusions are present"
        );
        game.events[1].clear();
        game.cast(0, echo, Target::None);
        game.advance(2 * SECOND);
        let ability = Some(Inflictor::Ability(AbilityId::ECHO_SLAM));
        let instances = game.events[1]
            .iter()
            .filter(|event| damaged(event, game.hero(1).id, ability))
            .count();
        assert_eq!(
            instances, 3,
            "Axe should take the initial impact and one echo from each Manta illusion"
        );
    }

    #[test]
    fn elder_titan_shard_echo_stomp_does_not_swap_while_frostbitten() {
        let mut game = Match::new(&[HeroId::ELDER_TITAN, HeroId::CRYSTAL_MAIDEN], false);
        let spirit = game.learn(0, AbilityId::ANCESTRAL_SPIRIT);
        let stomp = game.learn(0, AbilityId::ECHO_STOMP);
        let frostbite = game.learn(1, AbilityId::FROSTBITE);
        for _ in 0..3 {
            game.learn(1, AbilityId::FROSTBITE);
        }
        game.cheat(0, Cheat::ToggleUpgrade { scepter: false });
        game.order(0, Order::ToggleAuto { slot: stomp });
        let origin = game.hero(0).pos;
        let spirit_position = ARENA + Vec2::from_ints(480, 0);
        game.cast(0, spirit, Target::Pos(spirit_position));
        let cast_spirit = |event: &EventKind| {
            matches!(
                event,
                EventKind::AbilityCast {
                    ability: AbilityId::ANCESTRAL_SPIRIT,
                    ..
                }
            )
        };
        assert!(
            game.wait_for(SECOND, |game| game.events[0].iter().any(cast_spirit)),
            "setup: Astral Spirit deployed"
        );
        game.cast(1, frostbite, game.target(1, 0));
        let rooted = |game: &Match| game.hero(0).statuses.bits & StatusFlags::ROOTED != 0;
        assert!(
            game.wait_for(SECOND, rooted),
            "setup: Frostbite rooted Elder Titan"
        );
        game.cast(0, stomp, Target::None);
        assert!(
            game.wait_for(2 * SECOND, |game| has_effect(
                game.hero(1),
                EffectId::ECHO_STOMP_SLEEP
            )),
            "setup: Echo Stomp completed and put Crystal Maiden to sleep"
        );
        assert!(
            rooted(&game),
            "setup: Frostbite is active at Echo Stomp completion"
        );
        assert_eq!(
            game.hero(0).pos,
            origin,
            "Aghanim's Shard Echo Stomp should finish without moving a rooted Elder Titan"
        );
    }
}

mod shard_05 {
    use super::common;

    use bota_core::{NeutralKind, item_by_key, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EntityId, EventKind, Fixed, HeroId, ItemId, ItemSlot, Order,
        OutgoingOrder, RejectReason, ServerMsg, StatusFlags, Target, Team, UnitKind, UnitView,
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
    fn invoker_forged_spirit_does_not_melt_neutral_ogre_armor() {
        let mut game = Match::new(&[(Team::Radiant, HeroId::INVOKER), (Team::Dire, HeroId::AXE)]);
        let arena = Vec2::from_ints(8000, 5000);
        game.place(0, arena);
        game.level_and_max(0);
        invoke(
            &mut game,
            [AbilityId::EXORT, AbilityId::EXORT, AbilityId::QUAS],
        );
        game.cast(0, AbilityId::FORGE_SPIRIT, Target::None);
        game.advance(4);

        let hero = game.game.hero_of(0).expect("Invoker entity");
        let spirit = game
            .game
            .world()
            .timed_summons
            .iter()
            .find(|summon| summon.owner == hero && summon.ability == AbilityId::FORGE_SPIRIT)
            .map(|summon| summon.entity)
            .expect("Forge Spirit summoned a controllable unit");
        let ogre = game.game.world_mut().spawn_neutral(
            NeutralKind::OgreMauler,
            arena + Vec2::from_ints(250, 0),
            0,
            0,
        );
        game.advance(1);
        let spirit_id = game
            .game
            .handle_of(0, spirit)
            .expect("owned Forged Spirit is projected");
        let ogre_id = game
            .game
            .handle_of(0, ogre)
            .expect("Ogre Mauler is projected");
        let ogre_before = game.views[0]
            .unit(ogre_id)
            .expect("Ogre Mauler before the attack");
        let (hp, armor) = (ogre_before.hp, ogre_before.armor);

        let rejected = game.try_order_for(
            0,
            Some(spirit_id),
            Order::Attack {
                target: Target::Unit(ogre_id),
            },
        );
        assert!(
            rejected.is_empty(),
            "setup: Forged Spirit attack order rejected: {rejected:?}"
        );
        for _ in 0..60 {
            game.advance(1);
            let victim = game.views[0]
                .unit(ogre_id)
                .expect("Ogre Mauler stays visible and alive");
            if victim.hp < hp {
                assert_eq!(
                    victim.armor, armor,
                    "Melting Strike reduced a neutral Ogre Mauler's armor"
                );
                return;
            }
        }
        panic!("the Forged Spirit must land an attack on the Ogre Mauler");
    }

    #[test]
    fn hoodwink_bushwhack_ignores_enemies_invisible_from_shadow_blade() {
        let mut m = Match::new(&[(Team::Radiant, HeroId::HOODWINK), (Team::Dire, HeroId::AXE)]);
        let center = Vec2::from_ints(8250, 5000);
        m.place(0, center + Vec2::from_ints(0, -230));
        m.place(1, center + Vec2::from_ints(0, -100));
        m.level_and_max(0);
        plant_tree(&mut m, center);
        let blade = m.give(1, "item_invis_sword");
        m.use_item(1, blade, Target::None);
        m.advance(20);
        assert!(
            m.hero(1).statuses.bits & StatusFlags::INVISIBLE != 0,
            "fixture: Shadow Blade invisibility must be active"
        );
        m.cast(0, AbilityId::HOODWINK_BUSHWHACK, Target::Pos(center));
        m.advance(27);
        assert!(
            m.hero(1).statuses.bits & StatusFlags::INVISIBLE != 0,
            "fixture: Axe must still be invisible"
        );
        assert!(
            m.hero(1).statuses.bits & StatusFlags::STUNNED == 0,
            "Bushwhack must leave an invisible Axe untrapped"
        );
    }

    #[test]
    fn huskar_inner_fire_knocks_nearby_enemies_to_four_hundred_units() {
        let mut m = Match::new(&[(Team::Radiant, HeroId::HUSKAR), (Team::Dire, HeroId::AXE)]);
        m.place(0, Vec2::from_ints(8000, 5000));
        m.place(1, Vec2::from_ints(8200, 5000));
        m.level_and_max(0);
        let origin = m.hero(0).pos;
        m.cast(0, AbilityId::INNER_FIRE, Target::None);
        m.advance(43);
        let enemy = m.hero(1);
        assert!(
            enemy.statuses.bits & StatusFlags::SILENCED != 0,
            "fixture: Inner Fire must hit Axe"
        );
        let distance_squared = origin.distance_squared(enemy.pos);
        assert!(
            !origin.within(enemy.pos, Fixed::from_int(390))
                && origin.within(enemy.pos, Fixed::from_int(410)),
            "Inner Fire must knock the target to 400 units from Huskar: caster={origin:?}, target={:?}, distance squared={distance_squared}",
            enemy.pos
        );
    }

    #[test]
    fn keeper_of_the_light_will_o_wisp_damages_enemy_lane_creeps() {
        let mut game = Match::new(&[
            (Team::Radiant, HeroId::KEEPER_OF_THE_LIGHT),
            (Team::Dire, HeroId::AXE),
        ]);
        game.level_and_max(0);
        game.give(0, "item_ultimate_scepter");
        game.place(0, ARENA);
        game.place(1, ARENA + Vec2::from_ints(250, 0));
        game.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
        let aim = game.hero(1).pos;
        game.cheat(
            0,
            Cheat::CreateCreeps {
                enemy: true,
                at: aim,
            },
        );
        let lane_creeps: Vec<_> = game.views[0]
            .units
            .iter()
            .filter(|unit| unit.team == Team::Dire && unit.kind == UnitKind::CreepMelee)
            .map(|unit| unit.id)
            .collect();
        assert!(
            !lane_creeps.is_empty(),
            "enemy melee creeps are visible in the Will-O-Wisp radius"
        );

        let axe = game.handle(0, 1);
        game.cast(0, AbilityId::WILL_O_WISP, Target::Pos(aim));
        let mut hit_axe = false;
        let mut hit_creep = false;
        for _ in 0..75 {
            game.advance(1);
            for event in &game.events[0] {
                if let EventKind::Damaged {
                    target,
                    inflictor: Some(bota_proto::Inflictor::Ability(AbilityId::WILL_O_WISP)),
                    ..
                } = event
                {
                    hit_axe |= *target == axe;
                    hit_creep |= lane_creeps.contains(target);
                }
            }
        }
        assert!(hit_axe, "Will-O-Wisp pulsed and damaged the enemy Axe");
        assert!(
            hit_creep,
            "the same Will-O-Wisp pulse should also damage enemy melee lane creeps"
        );
    }
}

mod shard_06 {
    use super::common;

    use bota_core::{DOTA_ID, item_by_key};
    use bota_proto::{
        AbilityId, AbilitySlot, Angle, Cheat, EntityId, EventKind, HeroId, ItemId, ItemSlot, Order,
        OutgoingOrder, ServerMsg, Target, Team, UnitView, Vec2, WorldView,
    };
    use bota_server::{
        game::{Entity, MatchConfig, OrderDelay},
        local::LocalMatch,
    };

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
    }

    fn plant_iron_branch(scenario: &mut Match, at: Vec2) {
        let branch = scenario.give(0, "item_branches");
        scenario.place(0, at + Vec2::from_ints(-120, 68));
        scenario.advance(2);
        scenario.use_item(0, branch, Target::Pos(at));
        scenario.advance(3);
    }

    #[test]
    fn kez_echo_slash_fells_iron_branch_tree_in_its_path() {
        let mut scenario = Match::new(&[(Team::Radiant, HeroId::KEZ), (Team::Dire, HeroId::AXE)]);
        scenario.level(0);
        let tree_at = Vec2::from_ints(8032, 5024);
        plant_iron_branch(&mut scenario, tree_at);
        scenario.place(0, tree_at + Vec2::from_ints(-550, 0));
        let kez = scenario.entity(0);
        scenario
            .game
            .world_mut()
            .transform
            .get_mut(kez)
            .expect("Kez transform")
            .facing = Angle { brads: 0 };

        let before = scenario.views[0].planted_trees.clone();
        assert_eq!(before.len(), 1, "setup: Iron Branch planted a visible tree");

        scenario.cast(0, AbilityId::ECHO_SLASH, Target::None);
        scenario.advance(30);
        assert!(
            scenario.cast_occurred(0, AbilityId::ECHO_SLASH),
            "setup: Echo Slash cast"
        );

        assert!(
            scenario.views[0].planted_trees.is_empty(),
            "Echo Slash must fell the planted tree in its line: {:?}",
            scenario.views[0].planted_trees
        );
    }

    #[test]
    fn kez_grappling_claw_destroys_the_targeted_iron_branch_tree() {
        let mut scenario = Match::new(&[(Team::Radiant, HeroId::KEZ), (Team::Dire, HeroId::AXE)]);
        scenario.level(0);
        let tree = Vec2::from_ints(8032, 5024);
        plant_iron_branch(&mut scenario, tree);
        scenario.place(0, tree + Vec2::from_ints(-500, 0));
        assert_eq!(
            scenario.views[0].planted_trees,
            [tree],
            "setup: target tree exists"
        );

        scenario.cast(0, AbilityId::GRAPPLING_CLAW, Target::Pos(tree));
        scenario.advance(45);
        assert!(
            scenario.cast_occurred(0, AbilityId::GRAPPLING_CLAW),
            "setup: Grappling Claw cast"
        );

        assert!(
            !scenario.views[0].planted_trees.contains(&tree),
            "Grappling Claw must destroy the targeted tree after the pull"
        );
    }
}

mod shard_07 {
    use super::common;

    use bota_core::{DOTA_ID, NeutralKind, item_by_key, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EntityId, EventKind, HeroId, Inflictor, ItemId, ItemSlot,
        Order, OutgoingOrder, RejectReason, ServerMsg, StatusFlags, Target, Team, UnitKind,
        UnitView, Vec2, WorldView,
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

        fn spawn_neutral(&mut self, kind: NeutralKind, at: Vec2) -> EntityId {
            let creature = self.game.world_mut().spawn_neutral(kind, at, 0, 0);
            self.advance(1);
            self.handle(0, creature)
        }
    }

    fn has_status(unit: &UnitView, bit: u32) -> bool {
        unit.statuses.bits & bit != 0
    }

    #[test]
    fn luna_eclipse_skips_invisible_bounty_hunter() {
        let mut game = Scenario::duel(HeroId::LUNA, HeroId::BOUNTY_HUNTER);
        game.max_abilities(0);
        game.max_abilities(1);
        game.cast_tick(1, AbilityId::SHADOW_WALK, Target::None);
        game.advance(35);
        let hidden = game.entity(1);
        assert!(
            has_status(game.hero(1), StatusFlags::INVISIBLE),
            "setup: Shadow Walk faded"
        );
        assert!(
            game.game
                .handle_of(0, hidden)
                .is_none_or(|id| game.views[0].unit(id).is_none()),
            "setup: Luna cannot see Bounty Hunter"
        );
        game.events[1].clear();
        game.cast_tick(0, AbilityId::ECLIPSE, Target::None);
        game.advance(75);

        let hits = game.events[1]
            .iter()
            .filter(|(_, event)| {
                matches!(event,
                    EventKind::Damaged {
                        target, inflictor: Some(Inflictor::Ability(AbilityId::ECLIPSE)), ..
                    } if *target == game.hero(1).id
                )
            })
            .count();
        assert_eq!(hits, 0, "Eclipse must skip a target hidden by Shadow Walk");
    }

    #[test]
    fn marci_dispose_fells_the_tree_at_the_thrown_enemy_landing() {
        let mut game = Scenario::duel(HeroId::MARCI, HeroId::AXE);
        game.place(1, ARENA + Vec2::from_ints(150, 0));
        game.max_abilities(0);
        let branch = game.give(0, "item_branches");
        let landing = Vec2::from_ints(8032, 5024);
        game.place(0, landing + Vec2::from_ints(-120, 68));
        game.advance(2);
        game.order(
            0,
            Order::Use {
                slot: branch,
                target: Target::Pos(landing),
            },
        );
        game.advance(2);
        let tree = *game.views[0]
            .planted_trees
            .last()
            .expect("setup: planted tree");
        game.place(0, tree + Vec2::from_ints(250, 0));
        game.place(1, tree + Vec2::from_ints(400, 0));
        let enemy = game.handle(0, game.entity(1));
        game.cast_tick(0, AbilityId::MARCI_DISPOSE, Target::Unit(enemy));
        game.advance(30);
        assert!(
            game.hero(1).pos.within(tree, bota_core::rules::units(128)),
            "setup: Axe landed near the planted tree at {tree:?}, actual {:?}",
            game.hero(1).pos
        );
        assert!(
            !game.views[0].planted_trees.contains(&tree),
            "Dispose must fell the Iron Branch tree beside Axe's landing"
        );
    }

    #[test]
    fn meepo_geomancy_slows_enemies_when_attacking_from_the_river() {
        let mut game = Scenario::duel(HeroId::MEEPO, HeroId::AXE);
        let river = Vec2::from_ints(8768, 9024);
        game.place(0, river);
        game.place(1, river + Vec2::from_ints(90, 0));
        assert!(
            game.game.world().ground.water(game.hero(0).pos),
            "setup: Meepo stands in the river"
        );
        let enemy = game.handle(0, game.entity(1));
        game.events[0].clear();
        game.order(
            0,
            Order::Attack {
                target: Target::Unit(enemy),
            },
        );
        for _ in 0..30 {
            if game.events[0].iter().any(|(_, event)| {
                matches!(event,
                    EventKind::Damaged { target, source: Some(source), inflictor: None, .. }
                        if *target == enemy && *source == game.hero(0).id
                )
            }) {
                // meepo_geomancy water_move_slow 2 (%) of Axe's 315.
                assert!(
                    (game.hero(1).move_speed - bota_proto::Fixed::from_ratio(3087, 10)).abs()
                        < bota_proto::Fixed::from_ratio(1, 1000),
                    "Geomancy must slow Axe by 2% after Meepo attacks from water; speed was {:?}",
                    game.hero(1).move_speed
                );
                return;
            }
            game.advance(1);
        }
        panic!("setup: Meepo landed an attack");
    }

    #[test]
    fn meepo_ransack_steals_only_sixty_percent_against_a_dark_troll() {
        let mut game = Scenario::duel(HeroId::MEEPO, HeroId::AXE);
        game.place(1, ARENA + Vec2::from_ints(1000, 0));
        for _ in 0..3 {
            game.learn(0, AbilityId::RANSACK);
        }
        let target = game.spawn_neutral(
            NeutralKind::DarkTroll,
            game.hero(0).pos + Vec2::from_ints(105, 0),
        );
        game.events[0].clear();
        game.order(
            0,
            Order::Attack {
                target: Target::Unit(target),
            },
        );
        game.advance(35);
        let damage = game.events[0]
            .iter()
            .find_map(|(_, event)| match event {
                EventKind::Damaged {
                    target: victim,
                    amount,
                    inflictor: Some(Inflictor::Ability(AbilityId::RANSACK)),
                    ..
                } if *victim == target => Some(*amount),
                _ => None,
            })
            .expect("setup: Meepo landed Ransack on Dark Troll");

        // meepo_ransack health_steal_heroes rank three is 13; the creep factor makes it 7. The
        // real server reports exactly 7 (oracle B2 TOL ransack dmg ... damage=7).
        assert_eq!(
            damage, 7,
            "rank-three Ransack against Dark Troll must apply the 60% creep factor"
        );
    }

    #[test]
    fn meepo_earthbind_roots_heroes_and_leaves_roshan_unbound() {
        let mut game = Scenario::duel(HeroId::MEEPO, HeroId::AXE);
        game.cheat(0, Cheat::StartGame);
        game.cheat(0, Cheat::AllVision { on: true });
        game.learn(0, AbilityId::EARTHBIND);
        let world = game.game.world();
        let boss = world
            .entities
            .iter()
            .find(|&entity| world.kind.get(entity) == Some(&UnitKind::Roshan))
            .expect("setup: Roshan spawned in his pit");
        let center = world.transform.get(boss).expect("Roshan position").pos;
        game.place(0, center + Vec2::from_ints(405, 0));
        game.place(1, center + Vec2::from_ints(120, 0));
        assert!(
            game.hero(1).pos.within(center, rules::units(175)),
            "setup: Axe is also within Earthbind's radius"
        );
        game.cast_tick(0, AbilityId::EARTHBIND, Target::Pos(center));
        game.advance(20);
        assert!(
            has_status(game.hero(1), StatusFlags::ROOTED),
            "setup: Earthbind rooted Axe in the pit next to Roshan"
        );
        let roshan = game.views[0]
            .unit(game.handle(0, boss))
            .expect("Roshan remains in the pit view");

        assert!(
            !has_status(roshan, StatusFlags::ROOTED),
            "Earthbind must leave Roshan unbound"
        );
    }

    #[test]
    fn mars_arena_spear_knockback_persists_after_contact() {
        let mut game = Scenario::duel(HeroId::MARS, HeroId::AXE);
        game.learn(0, AbilityId::ARENA_OF_BLOOD);
        let center = game.hero(0).pos;
        game.place(1, center + Vec2::from_ints(490, 120));
        let start = game.hero(1).pos;
        assert!(
            center.distance_squared(start) >= rules::units(400).squared_raw()
                && center.distance_squared(start) < rules::units(545).squared_raw(),
            "setup: Axe at {start:?} is in the spear band of Arena centered at {center:?}"
        );
        let victim = game.handle(0, game.entity(1));
        game.cast_tick(0, AbilityId::ARENA_OF_BLOOD, Target::Pos(center));

        for _ in 0..16 {
            let hit = game.events[0].iter().any(|(_, event)| matches!(event,
                EventKind::Damaged { target, inflictor: Some(Inflictor::Ability(AbilityId::ARENA_OF_BLOOD)), .. }
                    if *target == victim
            ));
            if hit {
                let axe = game.hero(1);
                assert!(
                    axe.forced
                        .is_some_and(|motion| motion.ability == AbilityId::ARENA_OF_BLOOD),
                    "Arena's spear must leave Axe in ongoing knockback after impact; moved {:?} to {:?}, forced {:?}",
                    start,
                    axe.pos,
                    axe.forced
                );
                return;
            }
            game.advance(1);
        }
        panic!("setup: Arena spears reached Axe at the wall");
    }
}

mod shard_08 {
    use super::common;

    use bota_core::DOTA_ID;
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, HeroId, Order, OutgoingOrder,
        RejectReason, ServerMsg, Target, Team, UnitKind, UnitView, Vec2, WorldView,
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

        fn enemy_tower(&self) -> (Entity, Vec2) {
            let tower = self
                .game
                .world()
                .entities
                .iter()
                .filter(|&entity| {
                    let world = self.game.world();
                    world.kind.get(entity) == Some(&UnitKind::Tower)
                        && world.team.get(entity) == Some(&Team::Dire)
                })
                .min_by_key(|&entity| {
                    self.game
                        .world()
                        .transform
                        .get(entity)
                        .expect("tower position")
                        .pos
                        .distance_squared(ARENA)
                })
                .expect("Dire tower");
            let tower_at = self
                .game
                .world()
                .transform
                .get(tower)
                .expect("tower position")
                .pos;
            (tower, tower_at)
        }

        fn effect(&self, seat: usize, effect: EffectId) -> bool {
            self.hero(seat)
                .effects
                .iter()
                .any(|entry| entry.id == effect)
        }
    }

    #[test]
    fn muerta_pierce_the_veil_prevents_attacks_on_buildings() {
        let mut scenario = Match::new(
            &[(Team::Radiant, HeroId::MUERTA), (Team::Dire, HeroId::AXE)],
            true,
        );
        scenario.level(0);
        let (tower, tower_at) = scenario.enemy_tower();
        scenario.place(0, tower_at - Vec2::from_ints(260, 0));
        scenario.cheat(0, Cheat::Invulnerable { on: true });
        scenario.cast(0, AbilityId::PIERCE_THE_VEIL, Target::None);
        scenario.advance(30);
        assert!(
            scenario.effect(0, EffectId::PIERCE_THE_VEIL),
            "setup: Muerta transformed"
        );
        let tower_id = scenario.handle(0, tower);
        let _ = scenario.submit_as(
            0,
            None,
            Order::Attack {
                target: Target::Unit(tower_id),
            },
        );
        scenario.advance(35);
        let attacks = scenario.events[0]
            .iter()
            .filter(|event| {
                matches!(event, EventKind::AttackLaunched { attacker, target: Some(target) }
                    if *attacker == scenario.hero(0).id && *target == tower_id)
            })
            .count();
        assert_eq!(
            attacks, 0,
            "Pierce the Veil must prevent Muerta from attacking a tower"
        );
    }
}

mod shard_09 {
    use super::common;

    use bota_core::{NeutralKind, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, HeroId, ItemId, Order,
        OutgoingOrder, ServerMsg, Target, Team, UnitView, Vec2, WorldView,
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
    fn madstone_bundle_is_collected_when_a_hero_walks_over_it() {
        let mut game = Match::seeded(
            &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
            3,
            true,
        );
        game.cheat(0, Cheat::StartGame);
        let creep = game.game.world_mut().spawn_neutral(
            NeutralKind::BigThunderLizard,
            ARENA + Vec2::from_ints(320, 0),
            0,
            0,
        );
        game.advance(1);
        let neutral = game.game.handle_of(0, creep).expect("neutral visible");
        let madstone_before = game.game.world().neutral_crafting.seats[0].madstone;
        game.cheat(
            0,
            Cheat::Destroy {
                target: Target::Unit(neutral),
            },
        );
        let bundle = game.views[0]
            .loot
            .iter()
            .find(|loot| loot.item == ItemId::MADSTONE_BUNDLE)
            .copied()
            .expect("fixture: contested clear drops a visible bundle");

        game.order(
            0,
            None,
            Order::Move {
                target: Target::Pos(bundle.pos),
            },
        );
        game.advance(75);
        assert!(
            game.hero(0).pos.within(bundle.pos, rules::units(100)),
            "fixture: hero walked within the bundle's 100-unit pickup range"
        );
        let madstone_after = game.game.world().neutral_crafting.seats[0].madstone;
        let bundle_present = game.views[0].loot.iter().any(|loot| loot.id == bundle.id);
        assert!(
            madstone_after == madstone_before + 2 && !bundle_present,
            "Walking over a Madstone Bundle must consume it and award Madstone: present={bundle_present}, before={madstone_before}, after={madstone_after}"
        );
    }

    #[test]
    fn phantom_assassin_blur_survives_a_regular_attack_on_a_neutral_creep() {
        let mut game = Match::new(&[
            (Team::Radiant, HeroId::PHANTOM_ASSASSIN),
            (Team::Dire, HeroId::AXE),
        ]);
        game.cheat(
            1,
            Cheat::Teleport {
                at: ARENA + Vec2::from_ints(1050, 0),
            },
        );
        let creep = game.game.world_mut().spawn_neutral(
            NeutralKind::FrostbittenGolem,
            ARENA + Vec2::from_ints(115, 0),
            0,
            0,
        );
        game.advance(1);
        let creep_id = game
            .game
            .handle_of(0, creep)
            .expect("golem visible before attack");
        game.cast(0, None, AbilityId::BLUR, Target::None);
        game.advance(15);
        assert!(
            game.effect_left(0, EffectId::BLUR_ACTIVE).is_some(),
            "fixture: Blur is active outside enemy hero and tower proximity"
        );
        let pa_id = game.hero(0).id;
        game.order(
            0,
            None,
            Order::Attack {
                target: Target::Unit(creep_id),
            },
        );
        game.advance(22);
        assert!(
            game.facts[0].iter().any(|event| {
                matches!(event, EventKind::Damaged {
                source: Some(source), target, inflictor: None, ..
            } if *source == pa_id && *target == creep_id)
            }),
            "fixture: Phantom Assassin landed a regular attack on the golem"
        );

        assert!(
            game.effect_left(0, EffectId::BLUR_ACTIVE).is_some(),
            "A normal attack on a neutral creep must preserve Phantom Assassin's Blur"
        );
    }
}

mod shard_10 {
    use super::common;

    use bota_core::{NeutralKind, rules};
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

        fn target(&self, viewer: usize, seat: usize) -> Target {
            let entity = self.game.hero_of(seat).expect("seat has a hero");
            Target::Unit(
                self.game
                    .handle_of(viewer, entity)
                    .expect("target hero is visible"),
            )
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

    #[test]
    fn razor_storm_surge_prioritizes_a_second_hero_over_nearer_creeps() {
        let mut game = Match::new(
            &[
                (Team::Radiant, HeroId::RAZOR),
                (Team::Dire, HeroId::LION),
                (Team::Dire, HeroId::SVEN),
            ],
            false,
        );
        game.place(1, ARENA + Vec2::from_ints(525, 0));
        game.place(2, ARENA + Vec2::from_ints(435, -250));
        let hex = game.learn(1, AbilityId::HEX);
        let surge = AbilityId::STORM_SURGE;
        game.learn(0, surge);
        for offset in [Vec2::from_ints(290, 75), Vec2::from_ints(290, -75)] {
            let tadpole =
                game.game
                    .world_mut()
                    .spawn_neutral(NeutralKind::Tadpole, ARENA + offset, 0, 0);
            assert!(game.game.world().entities.contains(tadpole));
        }
        game.advance(1);
        game.cast(1, hex, game.target(1, 0));
        game.advance(SECOND);

        assert!(
            damage_count(&game, 1, surge) > 0,
            "setup: Lion's Hex triggered Storm Surge"
        );
        let secondary_hero_hits = damage_count(&game, 2, surge);
        assert!(
            secondary_hero_hits > 0,
            "Storm Surge triggered by Lion should prioritize Sven over nearer Pollywogs: hits={secondary_hero_hits}"
        );
    }
}

mod shard_11 {
    use super::common;

    use bota_core::{DOTA_ID, NeutralKind, item_by_key, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, DamageKind, EffectId, EntityId, EventKind, Fixed, HeroId,
        Inflictor, ItemId, ItemSlot, Order, OutgoingOrder, RejectReason, RulePreset, ServerMsg,
        SlotId, Target, Team, UnitKind, UnitView, Vec2, WorldView,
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
                // Hold the setup positions while fountain regeneration runs out.
                self.stand_still(seat);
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
            let slot = Self::slot(self.hero(seat), ability);
            self.order(seat, None, Order::Cast { slot, target });
            // These scenarios exercise casts while the heroes hold their positions.
            let caster = self.game.hero_of(seat).expect("seat has a hero");
            self.game
                .world_mut()
                .set_order(caster, bota_server::game::UnitOrder::Stand);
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
            (raw, handle)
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
    }

    #[test]
    fn polliwog_charm_grants_water_movespeed_inside_slardar_puddle() {
        let mut battle = Match::new(
            &[
                (Team::Radiant, HeroId::SLARDAR),
                (Team::Radiant, HeroId::AXE),
                (Team::Dire, HeroId::LINA),
            ],
            true,
            false,
        );
        battle.place(&[(0, 0), (80, 0), (1400, 0)]);
        battle.learn(0, AbilityId::SLITHEREEN_CRUSH);
        battle.equip_artifact(1, "item_polliwog_charm");

        // Cast Polliwog Charm on allied Axe (who has no Seaborn Sentinel passive) on dry land.
        let target = Target::Unit(battle.handle(1, 1));
        battle.use_artifact(1, target);
        battle.advance(3);
        let dry_speed = battle.hero(1).move_speed;

        // Slardar casts Slithereen Crush on dry ground, creating a water puddle beneath Axe.
        battle.cast(0, AbilityId::SLITHEREEN_CRUSH, Target::None);
        battle.advance(25);
        let puddle_speed = battle.hero(1).move_speed;

        // item_polliwog_charm water_movespeed 10 (%) of Axe's 315.
        assert!(
            (puddle_speed - bota_proto::Fixed::from_ratio(3465, 10)).abs()
                < bota_proto::Fixed::from_ratio(1, 1000),
            "Polliwog Charm water move speed bonus must activate inside Slardar's puddle (dry={dry_speed:?}, in_puddle={puddle_speed:?})"
        );
    }

    #[test]
    fn frogmen_riverborn_aura_activates_inside_slardar_puddle() {
        let mut battle = Match::new(
            &[(Team::Radiant, HeroId::SLARDAR), (Team::Dire, HeroId::LINA)],
            true,
            false,
        );
        battle.place(&[(0, 0), (1400, 0)]);
        battle.learn(0, AbilityId::SLITHEREEN_CRUSH);
        let (_raw, frog) = battle.dominate_neutral(
            0,
            NeutralKind::AncientFrog,
            ARENA + Vec2::from_ints(80, 0),
            true,
        );
        battle.advance(4);

        let dry_speed = battle.view(0).unit(frog).expect("frog visible").move_speed;
        assert_eq!(
            battle.hero(0).move_speed,
            Fixed::from_int(
                bota_core::hero_def(HeroId::SLARDAR)
                    .unwrap()
                    .unit
                    .move_speed
            ),
            "setup: Riverborn Aura is inactive on dry land"
        );

        // Spawn Slardar's water puddle directly under both Slardar and the dominated Ancient Frog.
        battle.cast(0, AbilityId::SLITHEREEN_CRUSH, Target::None);
        battle.advance(25);

        let puddle_speed = battle.view(0).unit(frog).expect("frog visible").move_speed;
        assert!(
            puddle_speed > dry_speed,
            "Riverborn Aura must activate inside Slardar's puddle (dry_frog_ms={dry_speed:?}, puddle_frog_ms={puddle_speed:?})"
        );
    }

    #[test]
    fn psychic_headband_breaks_slark_pounce_leash() {
        let mut battle = Match::new(
            &[
                (Team::Radiant, HeroId::LINA),
                (Team::Radiant, HeroId::AXE),
                (Team::Dire, HeroId::SLARK),
            ],
            true,
            false,
        );
        // Slark faces Axe across x-axis so Pounce latches immediately onto Axe.
        battle.place(&[(-200, 0), (0, 0), (220, 0)]);
        battle.learn(2, AbilityId::POUNCE);
        battle.equip_artifact(0, "item_psychic_headband");

        // Turn Slark toward Axe by issuing a brief move step toward Axe before Pouncing.
        battle.order(
            2,
            None,
            Order::Move {
                target: Target::Pos(ARENA + Vec2::from_ints(0, 0)),
            },
        );
        battle.advance(6);
        battle.cast(2, AbilityId::POUNCE, Target::None);
        battle.advance(15);

        assert!(
            battle
                .hero(1)
                .effects
                .iter()
                .any(|e| e.id == EffectId::POUNCE_LEASH),
            "setup: Axe is leashed by Slark's Pounce"
        );

        let axe_handle = battle.handle(0, 1);
        battle.use_artifact(0, Target::Unit(axe_handle));
        battle.advance(12);

        assert!(
            !battle
                .hero(1)
                .effects
                .iter()
                .any(|e| e.id == EffectId::POUNCE_LEASH),
            "Psychic Headband must break Slark's Pounce leash on the pushed unit"
        );
    }

    #[test]
    fn rattlecage_does_not_fire_at_invisible_enemies() {
        let mut battle = Match::new(
            &[
                (Team::Radiant, HeroId::AXE),
                (Team::Dire, HeroId::LINA),
                (Team::Dire, HeroId::PUDGE),
            ],
            false,
            false,
        );
        battle.cheat(0, Cheat::StartGame);
        // Axe has Rattlecage; Pudge stands nearby invisible (Shadow Blade); Lina damages Axe from afar.
        battle.place(&[(0, 0), (650, 0), (220, 0)]);
        battle.equip_artifact(0, "item_rattlecage");
        let sb = battle.give_key(2, "item_invis_sword");
        battle.use_item(2, sb, Target::None);
        battle.advance(15);
        assert!(
            battle.view(0).player(SlotId(2)).unwrap().unit.is_none(),
            "setup: Radiant cannot see invisible Pudge"
        );

        let pudge_hp_before = battle.hero(2).hp;
        // Deal 220 damage (> 180 threshold) to Axe to trigger Rattlecage Reverberate.
        battle.learn_n(1, AbilityId::LAGUNA_BLADE, 1);
        let axe_for_lina = battle.handle(1, 0);
        battle.cast(1, AbilityId::LAGUNA_BLADE, Target::Unit(axe_for_lina));
        battle.advance(30);

        let pudge_hp_after = battle.hero(2).hp;
        assert_eq!(
            pudge_hp_after, pudge_hp_before,
            "Rattlecage must not fire projectiles at invisible / unseen enemies (pudge hp {pudge_hp_before} -> {pudge_hp_after})"
        );
    }

    #[test]
    fn ringmaster_scepter_escape_act_skips_daggers_when_impalement_arts_is_unlearned() {
        let mut battle = Match::new(
            &[
                (Team::Radiant, HeroId::RINGMASTER),
                (Team::Dire, HeroId::AXE),
            ],
            true,
            false,
        );
        // Place Axe at 450 units east: outside Escape Act explosion (300) but inside Scepter dagger range (900).
        battle.place(&[(0, 0), (450, 0)]);
        battle.give_key(0, "item_ultimate_scepter");
        battle.learn(0, AbilityId::ESCAPE_ACT);
        // Crucially: do NOT learn Impalement Arts (level 0).

        let rm_self = battle.handle(0, 0);
        let axe_hp_before = battle.hero(1).hp;
        battle.cast(0, AbilityId::ESCAPE_ACT, Target::Unit(rm_self));
        // Wait for Escape Act (3.25s = ~98 ticks) to expire and pop + daggers to fly 450 units.
        battle.advance(145);

        let axe_hp_after = battle.hero(1).hp;
        let bleed = battle
            .hero(1)
            .effects
            .iter()
            .find(|e| e.id == EffectId::RINGMASTER_IMPALEMENT_BLEED);
        assert!(
            axe_hp_after == axe_hp_before && bleed.is_none(),
            "Scepter Escape Act must not launch Impalement Arts daggers when Impalement Arts is unlearned (hp {axe_hp_before} -> {axe_hp_after}, bleed={bleed:?})"
        );
    }

    #[test]
    fn sand_king_burrowstrike_does_not_apply_caustic_finale_to_creeps() {
        let mut battle = Match::new(
            &[
                (Team::Radiant, HeroId::SAND_KING),
                (Team::Dire, HeroId::AXE),
            ],
            true,
            false,
        );
        battle.place(&[(0, 0), (900, 0)]);
        battle.learn(0, AbilityId::BURROWSTRIKE);
        let creep_raw = battle.game.world_mut().spawn_neutral(
            NeutralKind::AncientFrog,
            ARENA + Vec2::from_ints(220, 0),
            0,
            0,
        );
        battle.advance(2);

        battle.cast(
            0,
            AbilityId::BURROWSTRIKE,
            Target::Pos(ARENA + Vec2::from_ints(320, 0)),
        );
        battle.advance(18);

        let creep_handle = battle
            .game
            .handle_of(0, creep_raw)
            .expect("neutral creep visible");
        let creep_view = battle.view(0).unit(creep_handle).expect("creep view");
        assert!(
            battle.events[0].iter().any(|event| matches!(event,
                EventKind::Damaged {
                    target, inflictor: Some(Inflictor::Ability(AbilityId::BURROWSTRIKE)), amount, ..
                } if *target == creep_handle && *amount > 0
            )),
            "setup: Burrowstrike hit the creep"
        );
        let has_caustic = creep_view
            .effects
            .iter()
            .any(|e| e.id == EffectId::CAUSTIC_FINALE_ORB);
        assert!(
            !has_caustic,
            "Burrowstrike only applies Caustic Finale to real enemy heroes, not creeps"
        );
    }

    #[test]
    fn shadow_shaman_fowl_play_disjoints_incoming_projectiles() {
        let mut battle = Match::new(
            &[
                (Team::Radiant, HeroId::SHADOW_SHAMAN),
                (Team::Dire, HeroId::WRAITH_KING),
            ],
            true,
            false,
        );
        battle.place(&[(0, 0), (500, 0)]);
        battle.stand_still(0);
        battle.stand_still(1);
        battle.learn(1, AbilityId::WRAITHFIRE_BLAST);

        // Cast Wraithfire Blast (cast point 0.35s = 11 ticks, speed 1000 -> 15 ticks flight).
        let ss_handle = battle.handle(1, 0);
        battle.cast(1, AbilityId::WRAITHFIRE_BLAST, Target::Unit(ss_handle));
        // Wait just past cast point so the projectile has launched with ~14 ticks of flight remaining
        // (arriving well AFTER Fowl Play's 3-tick 0.1s invulnerability window ends).
        battle.advance(12);
        battle.cheat(
            0,
            Cheat::Damage {
                target: Target::Unit(battle.handle(0, 0)),
                amount: 1000,
                kind: DamageKind::Pure,
            },
        );
        battle.advance(2);
        assert!(
            battle
                .hero(0)
                .effects
                .iter()
                .any(|e| e.id == EffectId::FOWL_PLAY_CHICKEN),
            "setup: Fowl Play triggered while Wraithfire Blast was mid-flight"
        );

        // Let the projectile reach Shadow Shaman's position; if disjointed, it must NOT apply Wraithfire Blast DoT/stun.
        battle.advance(25);
        let hit_by_blast = battle
            .hero(0)
            .effects
            .iter()
            .any(|e| e.id == EffectId::WRAITHFIRE_BLAST_DOT);
        assert!(
            !hit_by_blast,
            "Fowl Play must disjoint incoming disjointable projectiles such as Wraithfire Blast"
        );
    }

    #[test]
    fn shredder_stationary_chakram_cuts_trees_planted_inside_its_radius() {
        let mut battle = Match::new(
            &[(Team::Radiant, HeroId::SHREDDER), (Team::Dire, HeroId::AXE)],
            true,
            false,
        );
        // Place Axe at (450, 0): outside Chakram's 200 radius at (300, 0), within Iron Branch 200 cast range of (340, 0).
        battle.place(&[(0, 0), (450, 0)]);
        battle.stand_still(0);
        battle.stand_still(1);
        battle.level_up(0, 5);
        battle.learn(0, AbilityId::CHAKRAM);
        let branch = battle.give_key(1, "item_branches");

        let saw_spot = ARENA + Vec2::from_ints(300, 0);
        battle.cast(0, AbilityId::CHAKRAM, Target::Pos(saw_spot));
        // Wait until Chakram arrives and is spinning stationary at saw_spot.
        battle.advance(30);

        // Plant an Iron Branch tree directly inside the spinning Chakram radius.
        let tree_spot = ARENA + Vec2::from_ints(340, 0);
        battle.use_item(1, branch, Target::Pos(tree_spot));
        battle.advance(4);
        assert!(
            !battle.view(0).planted_trees.is_empty(),
            "setup: Iron Branch planted a tree inside spinning Chakram"
        );

        // Wait >1.0s (Chakram thinker destroys trees inside its radius every 0.5s in 7.42a).
        battle.advance(45);
        assert!(
            battle.view(0).planted_trees.is_empty(),
            "Stationary spinning Chakram must cut trees planted inside its radius, left {:?}",
            battle.view(0).planted_trees
        );
    }

    #[test]
    fn wraith_king_shard_reincarnation_skips_skeletons_when_bone_guard_is_unlearned() {
        let mut battle = Match::new(
            &[
                (Team::Radiant, HeroId::WRAITH_KING),
                (Team::Dire, HeroId::AXE),
            ],
            true,
            false,
        );
        battle.place(&[(0, 0), (300, 0)]);
        battle.level_up(0, 5);
        battle.learn(0, AbilityId::REINCARNATION);
        // Crucially: do NOT learn Bone Guard (level 0), and grant Aghanim's Shard.
        battle.give_key(0, "item_aghanims_shard");
        battle.advance(2);

        let count_radiant_units = |b: &Match| {
            b.view(0)
                .units
                .iter()
                .filter(|u| {
                    u.team == Team::Radiant && !matches!(u.kind, UnitKind::Hero | UnitKind::Courier)
                })
                .count()
        };
        let before = count_radiant_units(&battle);

        // Trigger Reincarnation via active self-cast (or lethal damage).
        battle.cast(0, AbilityId::REINCARNATION, Target::None);
        battle.advance(25);

        let spawned_skeletons = count_radiant_units(&battle).saturating_sub(before);
        assert_eq!(
            spawned_skeletons, 0,
            "Shard Reincarnation must not spawn Skeleton Warriors when Bone Guard is unlearned (level 0), spawned {spawned_skeletons}"
        );
    }
}

mod shard_12 {
    use super::common;

    use bota_core::{DOTA_ID, NeutralKind, item_by_key};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, Fixed, HeroId, Inflictor,
        ItemId, ItemSlot, Order, OutgoingOrder, ServerMsg, TalentSlot, Target, Team, UnitView,
        Vec2, WorldView,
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
    }

    fn east(distance: i32) -> Vec2 {
        ARENA + Vec2::from_ints(distance, 0)
    }

    fn damage_from(events: &[EventKind], target_id: EntityId, with: Inflictor) -> Vec<i32> {
        events
            .iter()
            .filter_map(|event| match event {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor,
                    ..
                } if *target == target_id && *inflictor == Some(with) => Some(*amount),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn skywrath_mystic_flare_destroys_manta_illusions_even_beside_a_real_hero() {
        let mut game = Match::new(&[
            (Team::Radiant, HeroId::SKYWRATH_MAGE),
            (Team::Dire, HeroId::AXE),
        ]);
        game.level(0);
        game.place(0, ARENA);
        game.place(1, east(350));
        let manta = game.give(1, "item_manta");
        game.use_item(1, manta, Target::None);
        game.advance(12);
        let illusions: Vec<_> = game.views[1]
            .units
            .iter()
            .filter(|unit| {
                unit.effects
                    .iter()
                    .any(|effect| effect.id == EffectId::ILLUSION)
            })
            .map(|unit| unit.id)
            .collect();
        assert_eq!(illusions.len(), 2, "setup: Manta created two illusions");

        game.cast(0, AbilityId::MYSTIC_FLARE, Target::Pos(east(350)));
        game.advance(20);
        assert!(
            game.cast_occurred(0, AbilityId::MYSTIC_FLARE),
            "setup: Mystic Flare cast"
        );

        let surviving = illusions
            .iter()
            .filter(|id| game.views[1].unit(**id).is_some_and(|unit| unit.hp > 0))
            .count();
        assert_eq!(
            surviving, 0,
            "Mystic Flare must immediately destroy both Manta illusions within the flare"
        );
    }

    #[rustfmt::skip]
    #[test]
    fn snapfire_scatterblast_talent_pushes_only_point_blank_targets_to_the_boundary() {
        let mut game = Match::new(&[
            (Team::Radiant, HeroId::SNAPFIRE),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ]);
        game.cheat(0, Cheat::Levels { count: 19 });
        game.level(0);
        game.order(
            0,
            Order::LearnTalent {
                talent: TalentSlot(4),
            },
        );
        game.place(0, ARENA);
        game.place(1, east(300));
        game.place(2, east(510));

        let caster_at = game.hero(0).pos;
        let far_before = game.hero(2).pos;
        game.cast(0, AbilityId::SCATTERBLAST, Target::Pos(east(650)));
        game.advance(32);
        assert!(
            game.cast_occurred(0, AbilityId::SCATTERBLAST),
            "setup: Scatterblast cast"
        );

        let near = game.hero(1).pos;
        let far = game.hero(2).pos;
        assert!(
            near.within(caster_at + Vec2::from_ints(450, 0), Fixed::from_int(30)) && far == far_before,
            "Scatterblast talent must move the 300-range target to 450 and leave the 510-range target in place, got {near:?} and {far:?}"
        );
    }

    #[test]
    fn skywrath_ancient_seal_silences_a_centaur_without_amplifying_spell_damage() {
        let mut game = Match::new(&[
            (Team::Radiant, HeroId::SKYWRATH_MAGE),
            (Team::Dire, HeroId::AXE),
        ]);
        game.level(0);
        game.place(0, ARENA);
        let centaur =
            game.game
                .world_mut()
                .spawn_neutral(NeutralKind::CentaurKhan, east(250), u8::MAX, 0);
        game.advance(2);
        let id = game.handle(0, centaur);
        let dagon = game.give(0, "item_dagon");
        game.use_item(0, dagon, Target::Unit(id));
        game.advance(8);
        let before = damage_from(&game.events[0], id, Inflictor::Item(dagon));
        assert_eq!(before.len(), 1, "setup: Dagon hit Centaur before Seal");

        game.cheat(0, Cheat::Refresh);
        game.cast(0, AbilityId::ANCIENT_SEAL, Target::Unit(id));
        game.advance(10);
        assert!(
            game.views[0]
                .unit(id)
                .expect("Centaur")
                .effects
                .iter()
                .any(|it| it.id == EffectId::ANCIENT_SEAL),
            "setup: Ancient Seal applied to Centaur"
        );
        game.use_item(0, dagon, Target::Unit(id));
        game.advance(8);

        assert_eq!(
            damage_from(&game.events[0], id, Inflictor::Item(dagon)),
            [before[0], before[0]],
            "Ancient Seal must leave Dagon damage unchanged on a neutral creep"
        );
    }
}

mod shard_13 {
    use super::common;

    use bota_core::DOTA_ID;
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, HeroId, Order, OutgoingOrder,
        RejectReason, ServerMsg, Target, Team, UnitView, Vec2, WorldView,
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

        fn train(&mut self, seat: usize, id: AbilityId) -> AbilitySlot {
            let slot = ability_slot(self.hero(seat), id);
            self.cheat(seat, Cheat::LearnAbility { slot: slot.0 });
            slot
        }

        fn cast(&mut self, seat: usize, id: AbilityId, target: Target) {
            let slot = ability_slot(self.hero(seat), id);
            self.order(seat, Order::Cast { slot, target });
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
    fn sven_warcry_buffs_the_allied_hero_and_leaves_the_lane_creep_unchanged() {
        let mut scenario = Match::start(&[
            (Team::Radiant, HeroId::SVEN),
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::TIDEHUNTER),
        ]);
        scenario.place(0, ARENA);
        scenario.place(1, ARENA + Vec2::from_ints(140, 0));
        scenario.train(0, AbilityId::WARCRY);
        let creep = scenario.game.world_mut().spawn_creep(
            &bota_core::MELEE_CREEP,
            Team::Radiant,
            ARENA + Vec2::from_ints(0, 140),
            0,
            0,
        );
        scenario.advance(1);
        let id = scenario
            .game
            .handle_of(0, creep)
            .expect("allied lane creep in vision");
        let creep_view = |scenario: &Match| {
            let unit = scenario.views[0].unit(id).expect("lane creep in snapshot");
            (
                unit.armor,
                unit.effects
                    .iter()
                    .any(|effect| effect.id == EffectId::WARCRY),
            )
        };
        let (armor_before, _) = creep_view(&scenario);
        scenario.cast(0, AbilityId::WARCRY, Target::None);
        scenario.advance(2);
        assert!(
            scenario
                .hero(1)
                .effects
                .iter()
                .any(|effect| effect.id == EffectId::WARCRY),
            "nearby allied Axe received Warcry"
        );
        let (armor_after, buff) = creep_view(&scenario);
        assert!(
            !buff && armor_before == armor_after,
            "Warcry must leave the allied lane creep unbuffed: buff={buff}, armor {} -> {}",
            armor_before.to_int(),
            armor_after.to_int()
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
    fn snowball_windup_leaves_bystanding_allied_hero_outside() {
        let mut game = Match::new(&[
            (Team::Radiant, HeroId::TUSK),
            (Team::Radiant, HeroId::CRYSTAL_MAIDEN),
            (Team::Dire, HeroId::AXE),
        ]);
        game.place(0, ARENA);
        game.place(1, east(100));
        game.place(2, east(450));
        game.level(0);
        game.cast(0, AbilityId::SNOWBALL, game.target(0, 2));
        game.advance(18);
        assert!(
            game.has_effect(0, EffectId::TUSK_SNOWBALL_MOVEMENT),
            "setup: Tusk is in Snowball"
        );
        assert!(
            !game.has_effect(1, EffectId::TUSK_SNOWBALL_MOVEMENT),
            "A nearby ally must remain outside Snowball until somebody orders them to join"
        );
    }

    #[test]
    fn walrus_kick_damages_enemy_hero_at_landing() {
        let mut game = Match::new(&[
            (Team::Radiant, HeroId::TUSK),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::PUDGE),
        ]);
        game.place(0, ARENA);
        game.place(1, east(150));
        game.place(2, east(1300) + Vec2::from_ints(0, 100));
        game.level(0);
        game.cheat(0, Cheat::ToggleUpgrade { scepter: true });
        game.cast(0, AbilityId::WALRUS_KICK, game.target(0, 1));
        game.advance(54);
        let kicked = game.handle(0, game.entity(1));
        let landing_hero = game.handle(0, game.entity(2));
        assert!(
            !damage_to(&game.events[0], kicked, AbilityId::WALRUS_KICK).is_empty(),
            "setup: first hero took the kick"
        );
        assert!(
            game.hero(1)
                .pos
                .within(game.hero(2).pos, bota_core::rules::units(250)),
            "setup: second hero is within the landing radius"
        );
        assert!(
            !damage_to(&game.events[0], landing_hero, AbilityId::WALRUS_KICK).is_empty(),
            "Walrus Kick must damage an enemy hero in the landing area"
        );
    }

    #[test]
    fn bitter_chill_does_not_reduce_an_ogre_seal_pups_attack_speed() {
        let mut game = Match::new(&[
            (Team::Radiant, HeroId::TUSK),
            (Team::Radiant, HeroId::CRYSTAL_MAIDEN),
            (Team::Dire, HeroId::AXE),
        ]);
        game.place(0, ARENA);
        game.place(1, east(400));
        let pup = game.neutral(NeutralKind::OgreSealPup, east(240));
        game.advance(5);
        let near_tusk = game.views[0].unit(pup).expect("pup near Tusk").attack_speed;
        game.place(0, east(-450));
        game.advance(6);
        let away_from_tusk = game.views[0]
            .unit(pup)
            .expect("pup remains visible to Crystal Maiden")
            .attack_speed;
        assert_eq!(
            near_tusk, away_from_tusk,
            "Bitter Chill must limit its attack-speed slow to enemy heroes"
        );
    }

    #[test]
    fn soul_rip_does_not_drain_invisible_riki() {
        let mut game = Match::new(&[
            (Team::Radiant, HeroId::UNDYING),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::RIKI),
        ]);
        game.place(0, ARENA);
        game.place(1, east(200));
        game.place(2, east(350));
        game.level(0);
        let amulet = game.give(2, "item_shadow_amulet");
        game.use_item(2, amulet, game.target(2, 2));
        game.advance(55);
        assert_ne!(
            game.hero(2).statuses.bits & StatusFlags::INVISIBLE,
            0,
            "setup: Riki is invisible"
        );
        let riki = game.hero(2).id;
        game.cheat(0, Cheat::AllVision { on: false });
        assert!(
            game.views[0].unit(game.handle(0, game.entity(2))).is_none(),
            "setup: Undying cannot see Riki"
        );
        game.cast(0, AbilityId::SOUL_RIP, game.target(0, 1));
        game.advance(30);
        assert!(
            game.cast_occurred(0, AbilityId::SOUL_RIP),
            "setup: Soul Rip resolved"
        );
        assert_eq!(
            damage_to(&game.events[2], riki, AbilityId::SOUL_RIP),
            Vec::<i32>::new(),
            "Soul Rip must exclude invisible units from its health sources"
        );
    }

    #[test]
    fn nether_swap_interrupts_an_allied_town_portal_channel() {
        let mut game = Match::new(&[
            (Team::Radiant, HeroId::VENGEFUL_SPIRIT),
            (Team::Radiant, HeroId::CRYSTAL_MAIDEN),
            (Team::Dire, HeroId::AXE),
        ]);
        game.place(0, ARENA);
        game.place(1, east(250));
        game.level(0);
        game.order(
            1,
            Order::Use {
                slot: ItemSlot::TOWN_PORTAL,
                target: Target::None,
            },
        );
        // She comes round to the fountain before the channel starts: at most five ticks.
        game.advance(5);
        assert!(
            game.views[1].teleports.iter().any(|tp| tp.slot.0 == 1),
            "setup: Crystal Maiden channels her scroll"
        );
        game.cast(0, AbilityId::NETHER_SWAP, game.target(0, 1));
        game.advance(24);
        assert!(
            game.cast_occurred(0, AbilityId::NETHER_SWAP),
            "setup: Nether Swap resolved"
        );
        assert!(
            !game.views[1].teleports.iter().any(|tp| tp.slot.0 == 1),
            "Nether Swap must interrupt its allied target's Town Portal channel"
        );
    }

    #[test]
    fn predator_does_not_add_damage_against_a_wounded_neutral_creep() {
        let mut game = Match::duel(HeroId::VIPER, HeroId::AXE);
        game.place(1, east(1500));
        game.level(0);
        let creep = game.neutral(NeutralKind::CentaurKhan, east(330));
        game.cheat(
            0,
            Cheat::Damage {
                target: Target::Unit(creep),
                amount: 500,
                kind: bota_proto::DamageKind::Pure,
            },
        );
        game.events[0].clear();
        game.order(
            0,
            Order::Attack {
                target: Target::Unit(creep),
            },
        );
        game.advance(28);
        assert!(
            game.events[0]
                .iter()
                .any(|event| matches!(event, EventKind::Damaged {
            target, amount, inflictor: None, .. } if *target == creep && *amount > 0)),
            "setup: Viper's ordinary attack hit the creep"
        );
        assert_eq!(
            damage_to(&game.events[0], creep, AbilityId::PREDATOR),
            Vec::<i32>::new(),
            "Predator bonus physical damage must apply only to enemy heroes"
        );
    }
}

mod shard_15 {
    use super::common;

    use bota_core::{item_by_key, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, HeroId, Inflictor, ItemId,
        ItemSlot, Order, OutgoingOrder, Pick, RejectReason, RulePreset, ServerMsg, SlotId,
        StatusFlags, Target, Team, UnitKind, UnitView, Vec2, WorldView,
    };
    use bota_server::{
        game::{Entity, MatchConfig, OrderDelay},
        local::LocalMatch,
    };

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

    #[test]
    fn fatal_bonds_skips_an_invisible_secondary_target() {
        let mut h = ParityHarness::new(
            &[
                (Team::Radiant, HeroId::WARLOCK),
                (Team::Dire, HeroId::AXE),
                (Team::Dire, HeroId::BOUNTY_HUNTER),
            ],
            false,
            17,
            false,
        );
        h.level_and_max(0, 5);
        h.level_and_max(2, 5);
        let bounty_hunter = h.hero_id_as_seen_by(0, 2);
        h.cast(2, "bounty_hunter_wind_walk", Target::None);
        h.advance(35);
        assert_ne!(h.hero(2).statuses.bits & StatusFlags::INVISIBLE, 0);
        assert!(
            h.views[0].unit(bounty_hunter).is_none(),
            "Bounty Hunter setup must be hidden from Warlock"
        );
        let axe = h.hero_id_as_seen_by(0, 1);
        h.cast(0, "warlock_fatal_bonds", Target::Unit(axe));
        h.advance(14);
        assert!(h.has_effect(1, EffectId::FATAL_BONDS));
        assert!(
            !h.has_effect(2, EffectId::FATAL_BONDS),
            "Fatal Bonds attached to a secondary target outside the caster's team vision"
        );
    }

    #[test]
    fn maledict_curses_player_controlled_lycan_wolves() {
        let mut m = ParityHarness::duel(HeroId::WITCH_DOCTOR, HeroId::LYCAN);
        m.level_and_max(0, 18);
        let slot = m.ability_slot(1, "lycan_summon_wolves");
        m.order(1, Order::Learn { slot });
        m.cast(1, "lycan_summon_wolves", Target::None);
        m.advance(20);
        let wolf = m.views[0]
            .units
            .iter()
            .find(|unit| unit.team == Team::Dire && unit.kind == UnitKind::Summon)
            .expect("Lycan summons a visible wolf");
        let (wolf_id, position) = (wolf.id, wolf.pos);

        m.clear_facts();
        m.cast(0, "witch_doctor_maledict", Target::Pos(position));
        m.advance(30);

        assert!(
            m.views[0].unit(wolf_id).is_some_and(|wolf| wolf.hp > 0),
            "setup: the controlled creep is still alive after the cast"
        );
        assert!(
            has_ability_damage(&m.all_facts[0], AbilityId::MALEDICT, wolf_id),
            "Maledict should deal periodic damage to the player-controlled Lycan wolf"
        );
    }

    #[test]
    fn nimbus_strikes_the_nearer_enemy_creep_before_a_more_distant_enemy_hero() {
        let mut m = ParityHarness::duel(HeroId::ZEUS, HeroId::AXE);
        m.level_and_max(0, 18);
        m.give(0, "item_ultimate_scepter");
        m.teleport(1, Vec2::from_ints(8400, 5000));
        m.cheat(
            0,
            Cheat::CreateCreeps {
                enemy: true,
                at: HERO_ARENA,
            },
        );
        let axe_id = m.hero_id_as_seen_by(0, 1);
        let creep_ids: Vec<_> = m.views[0]
            .units
            .iter()
            .filter(|unit| {
                unit.team == Team::Dire
                    && matches!(unit.kind, UnitKind::CreepMelee | UnitKind::CreepRanged)
            })
            .map(|unit| unit.id)
            .collect();
        assert!(
            !creep_ids.is_empty(),
            "setup: the cloud is cast next to enemy lane creeps"
        );

        m.clear_facts();
        m.cast(0, "zuus_cloud", Target::Pos(HERO_ARENA));
        m.advance(20);

        let hit_creep = creep_ids
            .iter()
            .any(|&id| has_ability_damage(&m.all_facts[0], AbilityId::LIGHTNING_BOLT, id));
        let hit_axe = has_ability_damage(&m.all_facts[0], AbilityId::LIGHTNING_BOLT, axe_id);
        assert_eq!(
            (hit_creep, hit_axe),
            (true, false),
            "Nimbus should Bolt the nearest enemy unit even when an enemy hero is farther away"
        );
    }

    #[test]
    fn wisp_relocate_leaves_a_tethered_allied_lane_creep_behind() {
        let mut m = ParityHarness::duel(HeroId::WISP, HeroId::AXE);
        m.level_and_max(0, 18);
        m.teleport(1, Vec2::from_ints(10000, 5000));
        let destination = Vec2::from_ints(6200, 5000);
        let spawn = Vec2::from_ints(8200, 5000);
        m.cheat(
            0,
            Cheat::CreateCreeps {
                enemy: false,
                at: spawn,
            },
        );
        let creep = m.views[0]
            .units
            .iter()
            .filter(|unit| unit.team == Team::Radiant && unit.kind == UnitKind::CreepMelee)
            .min_by_key(|unit| unit.pos.distance_squared(spawn))
            .expect("setup: an allied lane creep was created")
            .id;
        m.cheat(
            0,
            Cheat::Stun {
                target: Target::Unit(creep),
                ticks: 180,
            },
        );

        m.cast(0, "wisp_tether", Target::Unit(creep));
        m.advance(10);
        assert!(
            m.views[0].unit(creep).is_some_and(|unit| unit
                .effects
                .iter()
                .any(|effect| effect.id == EffectId::WISP_TETHER_HASTE)),
            "setup: Io is tethered to the lane creep"
        );

        m.cast(0, "wisp_relocate", Target::Pos(destination));
        m.advance(65);
        assert!(
            m.views[0].unit(creep).is_some_and(|unit| unit
                .effects
                .iter()
                .any(|effect| effect.id == EffectId::WISP_TETHER_HASTE)),
            "setup: Tether still connects to the standing creep during the outbound delay"
        );
        m.advance(35);
        assert!(
            m.hero(0)
                .pos
                .within(destination, bota_proto::Fixed::from_int(150)),
            "setup: Io completed outbound Relocate"
        );
        let creep = m.views[0]
            .unit(creep)
            .expect("setup: allied lane creep survives");
        assert!(
            !creep
                .pos
                .within(destination, bota_proto::Fixed::from_int(650)),
            "Relocate should leave an ordinary allied lane creep behind despite Tether: {:?}",
            creep.pos
        );
    }

    #[test]
    fn death_ward_scepter_bounces_from_a_hero_to_enemy_lane_creeps() {
        let mut m = ParityHarness::duel(HeroId::WITCH_DOCTOR, HeroId::AXE);
        m.level_and_max(0, 18);
        m.give(0, "item_ultimate_scepter");
        let axe = m.hero_id_as_seen_by(0, 1);
        let spawn = Vec2::from_ints(8370, 5000);
        m.cheat(
            0,
            Cheat::CreateCreeps {
                enemy: true,
                at: spawn,
            },
        );
        let creeps: Vec<_> = m.views[0]
            .units
            .iter()
            .filter(|unit| {
                unit.team == Team::Dire
                    && matches!(unit.kind, UnitKind::CreepMelee | UnitKind::CreepRanged)
                    && unit.pos.within(spawn, bota_proto::Fixed::from_int(220))
            })
            .map(|unit| unit.id)
            .collect();
        assert!(!creeps.is_empty(), "setup: enemy lane creeps are near Axe");

        m.clear_facts();
        m.cast(0, "witch_doctor_death_ward", Target::Pos(HERO_ARENA));
        m.advance(42);
        assert!(
            has_ability_damage(&m.all_facts[0], AbilityId::DEATH_WARD, axe),
            "setup: the initial Death Ward shot reaches Axe"
        );

        assert!(
            creeps.iter().any(|&creep| has_ability_damage(
                &m.all_facts[0],
                AbilityId::DEATH_WARD,
                creep
            )),
            "Aghanim's Scepter Death Ward should bounce from Axe to at least one nearby enemy lane creep"
        );
    }

    #[test]
    fn veil_of_discord_applies_spell_weakness_to_cycloned_enemies() {
        let mut game = ParityHarness::duel(HeroId::WARLOCK, HeroId::AXE);
        game.give(0, "item_veil_of_discord");
        game.give(1, "item_wind_waker");
        game.cheat(1, Cheat::Refresh);
        game.use_item(1, "item_wind_waker", Target::Unit(game.hero(1).id));
        game.advance(4);
        assert!(
            game.has_effect(1, "modifier_wind_waker"),
            "setup: Wind Waker must be active"
        );

        game.use_item(0, "item_veil_of_discord", Target::None);
        game.advance(1);
        assert!(
            game.has_effect(1, "modifier_item_veil_of_discord_debuff"),
            "Veil's Spell Weakness should be present on the enemy during Wind Waker"
        );
    }
}
