//! Wave 3B of the canonical Dota 7.42a build 6997 parity corpus.

mod common;

mod shard_01 {
    use super::common;

    use bota_core::{DOTA_ID, item_by_key, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EffectView, EntityId, EventKind, Fixed, HeroId,
        ItemSlot, Order, OutgoingOrder, RejectReason, RulePreset, ServerMsg, Target, Team,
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
    fn antimage_empowered_mana_break_blocks_arcane_blink_mana_gain() {
        let mut m = Scenario::duel(HeroId::ANTIMAGE, HeroId::LINA);
        m.level(0);
        m.cheat(0, Cheat::ToggleUpgrade { scepter: true });
        m.cast(
            0,
            AbilityId::ANTIMAGE_BLINK,
            Target::Pos(Vec2::from_ints(8140, 5000)),
        );
        m.advance(20);
        m.attack(0, 1);
        m.until(30, |m| {
            m.effect(1, EffectId::EMPOWERED_MANA_BREAK_DEBUFF).is_some()
        });
        m.stop(0);
        let blink = m.item(1, "item_arcane_blink");
        let before = m.hero(1).mana;
        assert!(
            m.hero(1).max_mana - before > 20,
            "Mana Break left room to restore mana"
        );
        common::face_hero(&mut m.game, 1, Vec2::from_ints(8400, 5000));
        m.use_item(1, blink, Target::Pos(Vec2::from_ints(8400, 5000)));
        m.advance(4);
        assert_eq!(
            m.hero(1).pos,
            Vec2::from_ints(8400, 5000),
            "Arcane Blink completed"
        );
        assert_eq!(
            m.hero(1).mana,
            before,
            "Empowered Mana Break must prevent Arcane Blink mana gain"
        );
    }

    #[test]
    fn ancient_apparition_ice_blast_credits_ally_who_crosses_shatter_threshold() {
        let mut m = Scenario::new(&[
            (Team::Radiant, HeroId::ANCIENT_APPARITION),
            (Team::Radiant, HeroId::LINA),
            (Team::Dire, HeroId::AXE),
        ]);
        m.level(0);
        m.learn(1, AbilityId::DRAGON_SLAVE);
        m.place(1, Vec2::from_ints(8075, 5150));
        m.place(2, Vec2::from_ints(8550, 5000));
        common::face_hero(&mut m.game, 0, Vec2::from_ints(8550, 5000));
        m.cast(0, AbilityId::ICE_BLAST, Target::Pos(m.hero(2).pos));
        m.advance(14);
        m.cast(0, AbilityId::ICE_BLAST_RELEASE, Target::None);
        m.until(55, |m| m.effect(2, EffectId::ICE_BLAST).is_some());
        m.cheat(
            2,
            Cheat::SetPools {
                health: 20,
                mana: 100,
            },
        );
        let victim = m.handle(0, 2);
        let ally = m.handle(0, 1);
        m.events[0].clear();
        common::face_hero(&mut m.game, 1, Vec2::from_ints(8550, 5000));
        m.cast(1, AbilityId::DRAGON_SLAVE, Target::Pos(m.hero(2).pos));
        m.until(35, |m| {
            m.events[0].iter().any(|event| {
                matches!(event,
                    EventKind::Died { unit, .. } if *unit == victim
                )
            })
        });
        let shatter_credit = m.events[0].iter().find_map(|event| match event {
            EventKind::Died {
                unit,
                credited_hero,
                ..
            } if *unit == victim => credited_hero.as_deref().copied(),
            _ => None,
        });
        assert_eq!(
            shatter_credit,
            Some(ally),
            "Lina's Dragon Slave crossed Ice Blast's shatter threshold and should earn the kill"
        );
    }

    #[test]
    fn arc_warden_tempest_double_cannot_proc_skull_basher() {
        let mut m = Scenario::duel(HeroId::ARC_WARDEN, HeroId::AXE);
        m.level(0);
        m.item(0, "item_basher");
        // Axe must survive the full observation window.
        m.item(1, "item_heart");
        m.cheat(
            1,
            Cheat::ApplyModifier {
                target: Target::None,
                spec: bota_proto::ModifierSpec {
                    max_hp: 40_000,
                    ..bota_proto::ModifierSpec::NOMINAL
                },
                ticks: 900,
            },
        );
        m.cheat(
            1,
            Cheat::SetPools {
                health: 100,
                mana: 100,
            },
        );
        m.cast(
            0,
            AbilityId::TEMPEST_DOUBLE,
            Target::Pos(Vec2::from_ints(8100, 5000)),
        );
        m.until(45, |m| {
            m.view(0)
                .units
                .iter()
                .any(|unit| unit.hero == Some(HeroId::ARC_WARDEN) && unit.id != m.hero(0).id)
        });
        // The point-target cast ends the original's standing order.
        m.stop(0);
        let clone = m
            .view(0)
            .units
            .iter()
            .find(|unit| unit.hero == Some(HeroId::ARC_WARDEN) && unit.id != m.hero(0).id)
            .unwrap()
            .id;
        let rejected = m.issue(
            0,
            Some(clone),
            Order::Cheat {
                cheat: Cheat::ApplyModifier {
                    target: Target::None,
                    spec: bota_proto::ModifierSpec {
                        attack_speed: 600,
                        physical_damage: 2500,
                        ..bota_proto::ModifierSpec::NOMINAL
                    },
                    ticks: 720,
                },
            },
        );
        assert!(
            rejected.is_empty(),
            "setup: raise Double attack speed: {rejected:?}"
        );
        assert!(
            m.view(0)
                .unit(clone)
                .unwrap()
                .items
                .iter()
                .flatten()
                .any(|item| item.id == bota_proto::ItemId::SKULL_BASHER)
        );
        m.events[0].clear();
        let rejected = m.issue(
            0,
            Some(clone),
            Order::Attack {
                target: Target::Unit(m.handle(0, 1)),
            },
        );
        assert!(
            rejected.is_empty(),
            "setup: Double attack order: {rejected:?}"
        );
        let mut bash = false;
        for _ in 0..480 {
            m.advance(1);
            if m.effect(1, EffectId::BASHED).is_some() {
                bash = true;
                break;
            }
        }
        assert!(
            m.events[0].iter().any(|event| matches!(event,
                EventKind::Damaged { source: Some(source), .. } if *source == clone
            )),
            "setup: Tempest Double landed attacks"
        );
        assert!(!bash, "Tempest Double applied Skull Basher stun");
    }

    #[test]
    fn axe_counter_helix_scepter_keeps_enemy_attacks_against_other_heroes_intact() {
        let mut m = Scenario::new(&[
            (Team::Radiant, HeroId::AXE),
            (Team::Radiant, HeroId::TINY),
            (Team::Dire, HeroId::LINA),
        ]);
        m.level(0);
        m.cheat(0, Cheat::ToggleUpgrade { scepter: true });
        m.place(0, Vec2::from_ints(8130, 5000));
        m.place(1, Vec2::from_ints(8250, 5150));
        let debuff = bota_core::EFFECTS
            .iter()
            .find(|effect| effect.key == "modifier_axe_counter_helix_damage_reduction")
            .expect("Counter Helix damage reduction effect")
            .id;
        m.attack(0, 2);
        m.until(195, |m| m.effect(2, debuff).is_some());
        m.stop(0);
        let source = m.handle(0, 2);
        let first_attack_damage = |m: &mut Scenario, defender| {
            m.events[0].clear();
            let target = m.handle(0, defender);
            let damage = |m: &Scenario| {
                m.events[0].iter().find_map(|event| match event {
                    EventKind::Damaged {
                        source: Some(by),
                        target: on,
                        inflictor: None,
                        amount,
                        ..
                    } if *by == source && *on == target => Some(*amount),
                    _ => None,
                })
            };
            m.attack(2, defender);
            m.until(60, |m| damage(m).is_some());
            assert!(
                m.effect(2, debuff).is_some(),
                "setup: Lina is still debuffed"
            );
            damage(m).unwrap()
        };
        assert_eq!(m.hero(1).armor, Fixed::ZERO, "setup: Tiny has no armor");
        // This seed rolls 57 base attack damage and Tiny's 16-point innate block.
        const INNATE_BLOCK: i32 = 16;
        assert_eq!(first_attack_damage(&mut m, 1), 57 - INNATE_BLOCK);

        // With Rapier, even one Helix stack reduces damage more than any roll or innate block.
        m.item(2, "item_rapier");
        let full_damage_floor = bota_core::mitigate(
            m.hero(2).attack_damage_min - INNATE_BLOCK,
            bota_proto::DamageKind::Physical,
            m.hero(0).armor,
            0,
        );
        let axe_damage = first_attack_damage(&mut m, 0);
        assert!(
            axe_damage < full_damage_floor,
            "Lina dealt {axe_damage} to Axe despite Helix, with an unreduced minimum of {full_damage_floor}"
        );
    }
}

mod shard_02 {
    use super::common;

    use bota_core::{DOTA_ID, item_by_key, rules};
    use bota_proto::{
        Cheat, EntityId, EventKind, HeroId, Inflictor, ItemSlot, ModifierSpec, Order,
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
    }

    #[test]
    fn bloodthorn_does_not_give_true_strike_to_another_players_hero() {
        fn allied_attack_misses(apply_soul_rend: bool) -> usize {
            let mut arena = Arena::with_picks([
                (Team::Radiant, HeroId::BOUNTY_HUNTER),
                (Team::Dire, HeroId::SVEN),
                (Team::Radiant, HeroId::JUGGERNAUT),
            ]);
            let bloodthorn = arena.give_item(0, "item_bloodthorn");
            for _ in 0..3 {
                arena.give_item(1, "item_butterfly");
            }
            arena.cheat(0, Cheat::Refresh);
            arena.cheat(
                2,
                Cheat::ApplyModifier {
                    target: Target::None,
                    spec: ModifierSpec {
                        attack_speed: 1000,
                        ..ModifierSpec::NOMINAL
                    },
                    ticks: 300,
                },
            );
            if apply_soul_rend {
                let target = arena.hero_handle(0, 1);
                arena.order(
                    0,
                    None,
                    Order::Use {
                        slot: bloodthorn,
                        target: Target::Unit(target),
                    },
                );
                arena.advance(4);
                assert!(
                    arena.hero(1).statuses.bits & StatusFlags::SILENCED != 0,
                    "Soul Rend is active on the Butterfly carrier"
                );
            } else {
                arena.advance(5);
            }

            let attacker = arena.hero_handle(2, 2);
            let target = arena.hero_handle(2, 1);
            arena.order(
                2,
                None,
                Order::Attack {
                    target: Target::Unit(target),
                },
            );
            arena.advance(110);
            let events = &arena.events[2];
            assert!(
                events
                    .iter()
                    .filter(|event| matches!(
                        event,
                        EventKind::AttackLaunched { attacker: source, target: Some(on) }
                            if (*source, *on) == (attacker, target)
                    ))
                    .count()
                    >= 6,
                "Juggernaut attempted several ordinary attacks"
            );
            events
                .iter()
                .filter(|event| {
                    matches!(
                        event,
                        EventKind::Missed { source: Some(by), target: on }
                            if (*by, *on) == (attacker, target)
                    )
                })
                .count()
        }

        let control_misses = allied_attack_misses(false);
        assert!(control_misses > 0, "Butterfly evades this attack sequence");
        let soul_rend_misses = allied_attack_misses(true);
        assert!(
            soul_rend_misses > 0,
            "Soul Rend preserves Butterfly evasion against another player's attacks (control misses: {control_misses}, Soul Rend misses: {soul_rend_misses})"
        );
    }

    #[test]
    fn bloodslinger_records_its_health_cost_as_self_hp_removal() {
        let mut duel = Duel::new(HeroId::CHEN, HeroId::SVEN);
        let item = item_by_key("item_bloodslinger").expect("Bloodslinger is in the catalogue");
        let slot = duel.give_item(0, "item_bloodslinger");
        duel.order(
            0,
            None,
            Order::Use {
                slot,
                target: Target::Pos(duel.hero(1).pos),
            },
        );
        duel.advance(9);

        let cost = |event: &EventKind| {
            matches!(
                event,
                EventKind::Damaged {
                    source: Some(source),
                    target,
                    amount: 100,
                    kind: bota_proto::DamageKind::Pure,
                    inflictor: Some(Inflictor::Item(used)),
                    removal: true,
                    ..
                } if source == target && *used == item
            )
        };
        let live = duel.events[0].iter().any(cost);
        let recorded = duel.game.take_records().iter().any(|record| {
            matches!(
                record,
                ReplayRecord::Msg(ServerMsg::Events { events, .. }) if events.iter().any(cost)
            )
        });
        assert_eq!(
            (live, recorded),
            (true, true),
            "Sling Grenade's 100 HP cost is a self HP-removal event in the team stream and full replay"
        );
    }
}

mod shard_03 {
    use super::common;

    use bota_core::{DOTA_ID, item_by_key, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, DamageKind, EffectId, EntityId, EventKind, HeroId,
        Inflictor, ItemId, Order, OutgoingOrder, RejectReason, ServerMsg, SlotId, Target, Team,
        UnitView, Vec2, WorldView,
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
    fn chipped_vest_returns_muertas_magical_attack_as_magical_damage() {
        let mut m = Match::duel(HeroId::MUERTA, HeroId::AXE);
        let vest = m.equip_neutral(1, "item_chipped_vest", 1);
        m.cheat(0, Cheat::Levels { count: 5 });
        m.learn(0, AbilityId::PIERCE_THE_VEIL);
        m.cast(0, AbilityId::PIERCE_THE_VEIL, Target::None);
        m.wait(25);
        assert!(
            m.has_effect(0, EffectId::PIERCE_THE_VEIL),
            "Muerta is in Pierce the Veil"
        );
        m.order(
            0,
            Order::Attack {
                target: m.target(0, 1),
            },
        );
        m.wait(38);
        let reflected: Vec<_> = m.events[0]
            .iter()
            .filter_map(|event| match event {
                EventKind::Damaged {
                    kind,
                    inflictor: Some(Inflictor::Item(id)),
                    ..
                } if *id == vest => Some(*kind),
                _ => None,
            })
            .collect();
        let axe = m.hero(1).id;
        assert!(
            m.events[1].iter().any(|event| matches!(event,
                EventKind::Damaged { target, kind: DamageKind::Magical, .. } if *target == axe
            )),
            "Muerta's magical attack connected with Axe"
        );
        assert!(
            !reflected.is_empty() && reflected.iter().all(|kind| *kind == DamageKind::Magical),
            "Chipped Vest must retain the triggering attack damage type; returned={reflected:?}"
        );
    }
}

mod shard_04 {
    use super::common;

    use bota_core::{item_by_key, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, DamageKind, EffectId, EntityId, EventKind, Fixed, HeroId,
        Inflictor, ItemSlot, Order, OutgoingOrder, RejectReason, ServerMsg, Target, Team, UnitKind,
        UnitView, Vec2, WorldView,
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

    fn damaged(event: &EventKind, unit: EntityId, source: Option<Inflictor>) -> bool {
        matches!(event, EventKind::Damaged { target, inflictor, amount, .. }
            if *target == unit && *inflictor == source && *amount > 0)
    }

    fn has_effect(unit: &UnitView, id: EffectId) -> bool {
        unit.effects.iter().any(|effect| effect.id == id)
    }

    fn devastator_tower_attack() -> (Match, EntityId, Fixed) {
        let mut game = Match::new(&[HeroId::DROW_RANGER, HeroId::AXE], false);
        let tower_pos = Vec2::from_ints(10048, 10064);
        let tower = game.views[1]
            .units
            .iter()
            .find(|unit| {
                unit.kind == UnitKind::Tower && unit.team == Team::Dire && unit.pos == tower_pos
            })
            .expect("Dire mid Tier 1 tower");
        let tower_dire = tower.id;
        let initial_resistance = tower.magic_resist;
        game.give(0, "item_devastator");
        game.place(0, tower_pos + Vec2::from_ints(-330, -220));
        let tower_radiant = game.views[0]
            .units
            .iter()
            .find(|unit| unit.kind == UnitKind::Tower && unit.pos == tower_pos)
            .expect("Radiant attacker sees the tower")
            .id;
        game.events[1].clear();
        game.order(
            0,
            Order::Attack {
                target: Target::Unit(tower_radiant),
            },
        );
        assert!(
            game.wait_for(3 * SECOND, |game| {
                game.events[1]
                    .iter()
                    .any(|event| damaged(event, tower_dire, None))
            }),
            "setup: a normal attack hit the unprotected Tier 1 tower"
        );
        game.order(
            0,
            Order::Move {
                target: Target::None,
            },
        );
        (game, tower_dire, initial_resistance)
    }

    #[test]
    fn devastator_witch_blade_deals_reduced_periodic_damage_to_towers() {
        let (mut game, tower, _) = devastator_tower_attack();
        let item = item_by_key("item_devastator").unwrap();
        game.advance(2 * SECOND);
        let beats: Vec<_> = game.events[1]
            .iter()
            .filter_map(|event| match event {
                EventKind::Damaged {
                    target,
                    kind: DamageKind::Magical,
                    inflictor: Some(Inflictor::Item(source)),
                    amount,
                    ..
                } if *target == tower && *source == item => Some(*amount),
                _ => None,
            })
            .collect();
        let tower_resistance = game.unit(1, tower).magic_resist;
        let raw_damage = game.hero(0).attributes.intelligence * Fixed::from_ratio(85 * 40, 10_000);
        let expected = (raw_damage * (Fixed::ONE - tower_resistance)).to_int();
        assert!(
            beats.iter().any(|&amount| amount > 0)
                && beats.iter().all(|&amount| (amount - expected).abs() <= 1),
            "Witch Blade should deal reduced magical poison damage to the tower: {beats:?}, expected about {expected} per beat"
        );
    }

    #[test]
    fn devastator_magic_corruption_reduces_tower_magic_resistance() {
        let (game, tower, initial_resistance) = devastator_tower_attack();
        let unit = game.unit(1, tower);
        assert!(
            has_effect(unit, EffectId::DEVASTATOR_MAGIC_RESIST)
                && unit.magic_resist < initial_resistance,
            "Magic Corruption should lower tower magic resistance after a landed attack: effects={:?}, before={}, after={} (Q16.16)",
            unit.effects,
            initial_resistance.raw,
            unit.magic_resist.raw
        );
    }

    #[test]
    fn ember_sleight_scales_devastator_magic_corruption() {
        let mut game = Match::new(&[HeroId::EMBER_SPIRIT, HeroId::AXE], false);
        let victim = game.hero(1).id;
        let origin = game.hero(1).pos;
        let baseline = game.hero(1).magic_resist;
        let sleight = game.learn(0, AbilityId::SLEIGHT_OF_FIST);
        game.give(0, "item_devastator");
        game.cast(0, sleight, Target::Pos(origin));
        assert!(
            game.wait_for(SECOND, |game| has_effect(
                game.hero(1),
                EffectId::DEVASTATOR_MAGIC_RESIST
            )),
            "setup: Sleight applies Magic Corruption to Axe {victim:?}"
        );
        game.advance(1);
        let resistance = game.hero(1).magic_resist;
        let expected = baseline - (Fixed::ONE - baseline) * Fixed::from_ratio(12, 100);
        assert!(
            (resistance.raw - expected.raw).abs() <= Fixed::from_ratio(1, 1_000).raw,
            "80% Item Potency should reduce Magic Corruption from 15% to 12%: base={}, current={}, expected={} (Q16.16)",
            baseline.raw,
            resistance.raw,
            expected.raw
        );
    }

    #[test]
    fn echo_sabre_second_strike_does_not_refresh_first_strike_slow() {
        let mut game = Match::new(&[HeroId::DRAGON_KNIGHT, HeroId::AXE], false);
        game.give(0, "item_echo_sabre");
        let target = game.hero(1).id;
        game.events[1].clear();
        game.order(
            0,
            Order::Attack {
                target: game.target(0, 1),
            },
        );
        let hits = |game: &Match| {
            game.events[1]
                .iter()
                .filter(|event| damaged(event, target, None))
                .count()
        };
        let slow_expiry = |game: &Match| {
            game.hero(1)
                .effects
                .iter()
                .find(|effect| effect.id == EffectId::ECHO_SABRE_SLOW)
                .and_then(|effect| effect.ticks_left)
                .map(|ticks| game.views[1].tick + ticks)
        };
        assert!(
            game.wait_for(3 * SECOND, |game| hits(game) >= 1),
            "setup: first attack lands"
        );
        let first_expiry = slow_expiry(&game).expect("setup: first attack applies the slow");
        assert!(
            game.wait_for(SECOND, |game| hits(game) >= 2),
            "setup: Echo Strike follow-up lands"
        );
        assert!(
            slow_expiry(&game).is_none_or(|expires| expires <= first_expiry),
            "the second Echo Strike hit must not extend the first hit's slow: first expiry={first_expiry}, after follow-up={:?}",
            slow_expiry(&game)
        );
    }
}

mod shard_05 {
    use super::common;

    use bota_core::{NeutralAbility, NeutralKind, item_by_key, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EntityId, EventKind, Fixed, HeroId, Inflictor, ItemId,
        ItemSlot, Order, OutgoingOrder, RejectReason, ServerMsg, Target, Team, UnitView, Vec2,
        WorldView,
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
    fn ogre_frostmage_ice_armor_slows_enemy_melee_attackers() {
        use bota_proto::{AbilitySlot, EventKind, OutgoingOrder, ServerMsg};

        let mut game = Match::new(&[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SVEN)]);
        game.place(0, Vec2::from_ints(8000, 5000));
        game.place(1, Vec2::from_ints(8150, 5000));
        let ogre = game.game.world_mut().spawn_neutral(
            NeutralKind::OgreMagi,
            Vec2::from_ints(8000, 5120),
            0,
            0,
        );
        game.advance(2);
        let ogre_id = game
            .game
            .handle_of(0, ogre)
            .expect("the Ogre Frostmage is visible");
        let dominator = game.give(0, "item_helm_of_the_dominator");
        common::face_hero(&mut game.game, 0, Vec2::from_ints(8000, 5120));
        game.use_item(0, dominator, Target::Unit(ogre_id));
        game.advance(2);
        assert_eq!(
            game.game.world().team.get(ogre),
            Some(&Team::Radiant),
            "the Helm of the Dominator converted the Ogre Frostmage"
        );
        let ogre_id = game
            .game
            .handle_of(0, ogre)
            .expect("the converted Frostmage is visible");
        let protected_id = game.hero(0).id;
        let original_armor = game.hero(0).armor;
        let tick = game.game.tick();
        let orders = [OutgoingOrder {
            seq: tick,
            seen: tick,
            unit: Some(ogre_id),
            order: Order::Cast {
                slot: AbilitySlot(0),
                target: Target::Unit(protected_id),
            },
            queue: false,
        }];
        let streams = game
            .game
            .step(&[&orders, &[]])
            .expect("Frostmage's cast order processes");
        assert!(
            streams[0]
                .iter()
                .all(|message| !matches!(message, ServerMsg::OrderRejected { .. })),
            "the owned Frostmage accepted the Ice Armor order"
        );
        game.advance(24);
        assert!(
            game.hero(0).armor > original_armor,
            "Ice Armor took effect on Axe"
        );
        assert!(
            game.hero(0).effects.iter().any(|modifier| {
                modifier.inflictor
                    == Some(bota_proto::Inflictor::Ability(
                        NeutralAbility::IceArmor.id(),
                    ))
            }),
            "the armor bonus belongs to the Frostmage's ability"
        );

        let before = (game.hero(1).move_speed, game.hero(1).attack_speed);
        let protected_id = game
            .game
            .handle_of(1, game.game.hero_of(0).expect("Axe"))
            .expect("Sven sees Axe");
        let attacker_id = game.hero(1).id;
        game.order(
            1,
            Order::Attack {
                target: Target::Unit(protected_id),
            },
        );
        for _ in 0..60 {
            if game.events[1].iter().any(|event| {
                matches!(event, EventKind::Damaged {
                source: Some(source), target, inflictor: None, ..
            } if *source == attacker_id && *target == protected_id)
            }) {
                game.advance(1);
                let after = (game.hero(1).move_speed, game.hero(1).attack_speed);
                assert!(
                    after.0 < before.0 && after.1 < before.1,
                    "Ice Armor must reduce both movement and attack speed on a landed melee attack: before={before:?}, after={after:?}"
                );
                return;
            }
            game.advance(1);
        }
        panic!("Sven did not land a melee attack on the Ice Armor recipient");
    }

    #[test]
    fn gyrocopter_flak_cannon_scales_diffusal_mana_burn_on_secondary_attacks() {
        let mut m = Match::new(&[
            (Team::Radiant, HeroId::GYROCOPTER),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ]);
        m.place(0, Vec2::from_ints(8000, 5000));
        m.place(1, Vec2::from_ints(8175, 5000));
        m.place(2, Vec2::from_ints(8250, 5100));
        m.level_and_max(0);
        m.give(0, "item_diffusal_blade");
        m.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
        let primary = m.handle(0, 1);
        m.cast(0, AbilityId::FLAK_CANNON, Target::None);
        m.advance(2);
        m.cheat(1, Cheat::Refresh);
        m.cheat(2, Cheat::Refresh);
        let before = [m.hero(1).mana, m.hero(2).mana];
        m.order(
            0,
            Order::Attack {
                target: Target::Unit(primary),
            },
        );
        let secondary = m.handle(0, 2);
        let mut hit = [false; 2];
        let mut loss = [0; 2];
        let gyro = m.hero(0).id;
        for _ in 0..35 {
            for event in &m.events[0] {
                if let EventKind::Damaged {
                    source: Some(source),
                    target,
                    inflictor: None | Some(Inflictor::Ability(AbilityId::FLAK_CANNON)),
                    ..
                } = event
                    && *source == gyro
                {
                    hit[0] |= *target == primary;
                    hit[1] |= *target == secondary;
                }
            }
            // Read each pool on the tick its blow lands: from a full pool, the tick's
            // regeneration (under a point) cannot lift the shown whole points.
            for (seat, struck) in [(1, hit[0]), (2, hit[1])] {
                if struck && loss[seat - 1] == 0 {
                    loss[seat - 1] = before[seat - 1] - m.hero(seat).mana;
                }
            }
            if hit == [true, true] {
                break;
            }
            m.advance(1);
        }
        assert_eq!(
            hit,
            [true, true],
            "setup: primary and secondary attacks land"
        );
        m.order(
            0,
            Order::Move {
                target: Target::None,
            },
        );
        // Diffusal Blade's `feedback_mana_burn` 40 (ranged); the secondary at 50% item potency.
        assert_eq!(
            loss[0], 40,
            "fixture: primary attack must land and burn 40 mana"
        );
        assert_eq!(
            loss[1], 20,
            "Flak Cannon's secondary attack must burn 20 mana at 50% item potency"
        );
    }

    #[test]
    fn gyrocopter_flak_cannon_secondary_attacks_cannot_crit_with_daedalus() {
        let mut m = Match::new(&[
            (Team::Radiant, HeroId::GYROCOPTER),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ]);
        m.place(0, Vec2::from_ints(8000, 5000));
        m.place(1, Vec2::from_ints(8175, 5000));
        m.place(2, Vec2::from_ints(8250, 5100));
        m.level_and_max(0);
        m.give(0, "item_greater_crit");
        m.cheat(0, Cheat::Wtf { on: true });
        for seat in 1..=2 {
            m.level_and_max(seat);
            m.cheat(
                seat,
                Cheat::ApplyModifier {
                    target: Target::None,
                    spec: bota_proto::ModifierSpec {
                        max_hp: 40_000,
                        ..bota_proto::ModifierSpec::NOMINAL
                    },
                    ticks: 500,
                },
            );
            m.cheat(seat, Cheat::Refresh);
        }
        let primary = m.handle(0, 1);
        let secondary = m.handle(0, 2);
        let gyro = m.hero(0).id;
        m.cast(0, AbilityId::FLAK_CANNON, Target::None);
        m.order(
            0,
            Order::Attack {
                target: Target::Unit(primary),
            },
        );
        let mut primary_criticals = 0;
        let mut secondary_criticals = 0;
        let mut secondary_attacks = 0;
        for tick in 0..360 {
            if tick == 120 || tick == 240 {
                m.cast(0, AbilityId::FLAK_CANNON, Target::None);
                m.order(
                    0,
                    Order::Attack {
                        target: Target::Unit(primary),
                    },
                );
            }
            m.advance(1);
            for event in &m.events[0] {
                if let EventKind::Damaged {
                    source: Some(source),
                    target,
                    inflictor: None | Some(Inflictor::Ability(AbilityId::FLAK_CANNON)),
                    critical,
                    ..
                } = event
                    && *source == gyro
                {
                    if *target == primary {
                        primary_criticals += usize::from(*critical);
                    }
                    if *target == secondary {
                        secondary_attacks += 1;
                        secondary_criticals += usize::from(*critical);
                    }
                }
            }
        }
        assert!(
            primary_criticals > 0,
            "control: Daedalus crits on the primary target"
        );
        assert!(
            secondary_attacks >= 8,
            "control: multiple Flak Cannon attacks must land on Sven"
        );
        assert_eq!(
            secondary_criticals, 0,
            "Flak Cannon's secondary attacks must suppress critical strikes"
        );
    }

    #[test]
    fn grimstroke_dark_portrait_uses_half_potency_for_the_cloned_diffusal_blade() {
        let mut m = Match::new(&[
            (Team::Radiant, HeroId::GRIMSTROKE),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ]);
        m.place(0, Vec2::from_ints(8000, 5000));
        m.place(1, Vec2::from_ints(8250, 5000));
        m.place(2, Vec2::from_ints(8325, 5000));
        m.level_and_max(0);
        m.give(0, "item_ultimate_scepter");
        m.give(1, "item_diffusal_blade");
        m.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
        m.cheat(2, Cheat::Refresh);
        let axe = m.handle(0, 1);
        let sven = m.handle(0, 2);
        m.cast(0, AbilityId::DARK_PORTRAIT, Target::Unit(axe));
        m.advance(30);
        let illusion = m.views[0]
            .units
            .iter()
            .find(|u| u.team == Team::Radiant && u.hero == Some(HeroId::AXE))
            .expect("fixture: Dark Portrait must spawn a controlled Axe illusion")
            .id;
        let before = m.hero(2).mana;
        let rejected = m.try_order_for(
            0,
            Some(illusion),
            Order::Attack {
                target: Target::Unit(sven),
            },
        );
        assert!(
            rejected.is_empty(),
            "fixture: Dark Portrait's attack order was rejected: {rejected:?}"
        );
        let hp = m.hero(2).hp;
        for _ in 0..60 {
            m.advance(1);
            if m.hero(2).hp < hp {
                break;
            }
        }
        assert!(
            m.hero(2).hp < hp,
            "fixture: the controlled Portrait's attack must hit Sven"
        );
        // Read on the blow's tick, from a full pool: regeneration under a point a tick cannot lift
        // the shown whole points.
        let loss = before - m.hero(2).mana;
        assert_eq!(
            loss, 20,
            "Dark Portrait must burn 20 mana with a copied Diffusal Blade at 50% item potency"
        );
    }

    #[test]
    fn furion_treant_includes_hero_bonus_in_the_same_physical_attack() {
        let mut game = Match::new(&[(Team::Radiant, HeroId::FURION), (Team::Dire, HeroId::AXE)]);
        game.place(0, ARENA);
        game.place(1, ARENA + Vec2::from_ints(190, 0));
        game.level_and_max(0);
        let tree = ARENA + Vec2::from_ints(100, 0);
        plant_tree(&mut game, tree);
        game.cast(0, AbilityId::FORCE_OF_NATURE, Target::Pos(tree));
        game.advance(30);
        let treant = game
            .game
            .world()
            .timed_summons
            .iter()
            .find(|summon| summon.ability == AbilityId::FORCE_OF_NATURE)
            .expect("Nature's Call spawned a controlled Treant")
            .entity;
        let treant_in_radiant = game.game.handle_of(0, treant).expect("own Treant");
        let victim_in_radiant = game.handle(0, 1);
        let rejected = game.try_order_for(
            0,
            Some(treant_in_radiant),
            Order::Attack {
                target: Target::Unit(victim_in_radiant),
            },
        );
        assert!(
            rejected.is_empty(),
            "setup: Treant attack order was rejected: {rejected:?}"
        );

        let mut regular_hits = 0;
        let mut bonus_hits = 0;
        for _ in 0..70 {
            for event in &game.events[0] {
                if let EventKind::Damaged {
                    source: Some(source),
                    target,
                    kind: bota_proto::DamageKind::Physical,
                    inflictor,
                    ..
                } = event
                    && *source == treant_in_radiant
                    && *target == victim_in_radiant
                {
                    match inflictor {
                        None => regular_hits += 1,
                        Some(bota_proto::Inflictor::Ability(AbilityId::FORCE_OF_NATURE)) => {
                            bonus_hits += 1
                        }
                        _ => {}
                    }
                }
            }
            game.advance(1);
        }
        assert!(
            regular_hits > 0,
            "setup: the Treant landed a physical attack on Axe"
        );
        assert_eq!(
            bonus_hits, 0,
            "Nature's Call hero bonus belongs to the Treant's physical attack and must not produce a second damage event"
        );
    }

    #[test]
    fn gyrocopter_flak_cannon_attributes_secondary_damage_to_the_ability() {
        let mut m = Match::new(&[
            (Team::Radiant, HeroId::GYROCOPTER),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ]);
        m.place(0, Vec2::from_ints(8000, 5000));
        m.place(1, Vec2::from_ints(8175, 5000));
        m.place(2, Vec2::from_ints(8250, 5100));
        m.hold_all();
        m.level_and_max(0);
        let gyro = m.hero(0).id;
        let primary = m.handle(0, 1);
        let secondary = m.handle(0, 2);
        m.cast(0, AbilityId::FLAK_CANNON, Target::None);
        m.order(
            0,
            Order::Attack {
                target: Target::Unit(primary),
            },
        );
        for _ in 0..35 {
            if let Some(inflictor) = m.events[0].iter().find_map(|event| match *event {
                EventKind::Damaged {
                    source: Some(source),
                    target,
                    inflictor,
                    kind: bota_proto::DamageKind::Physical,
                    ..
                } if source == gyro && target == secondary => Some(inflictor),
                _ => None,
            }) {
                assert_eq!(
                    inflictor,
                    Some(bota_proto::Inflictor::Ability(AbilityId::FLAK_CANNON)),
                    "the secondary physical attack must carry Flak Cannon attribution on the wire"
                );
                return;
            }
            m.advance(1);
        }
        panic!("fixture: Flak Cannon's attack did not hit the secondary target");
    }
}

mod shard_06 {
    use super::common;

    use bota_core::{DOTA_ID, item_by_key, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, HeroId, Inflictor, ItemId,
        Order, OutgoingOrder, ServerMsg, Target, Team, UnitKind, UnitView, Vec2, WorldView,
    };
    use bota_server::{
        game::{Entity, Lane, MatchConfig, OrderDelay, Tier},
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

        fn effect(&self, seat: usize, effect: EffectId) -> bool {
            self.hero(seat)
                .effects
                .iter()
                .any(|entry| entry.id == effect)
        }
    }

    #[rustfmt::skip]
    #[test]
    fn kunkka_admirals_rum_triggers_when_a_tower_hit_crosses_the_threshold() {
        let mut scenario = Match::new(&[(Team::Radiant, HeroId::KUNKKA), (Team::Dire, HeroId::AXE)]);
        let world = scenario.game.world();
        let tower = world
            .entities
            .iter()
            .find(|&entity| {
                world.kind.get(entity) == Some(&UnitKind::Tower)
                    && world.team.get(entity) == Some(&Team::Dire)
                    && world.tier.get(entity) == Some(&Tier(1))
                    && world.lane.get(entity) == Some(&Lane(0))
            })
            .expect("Dire mid tier-one tower");
        let tower_at = world.transform.get(tower).expect("tower position").pos;
        scenario.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 1);
        scenario.place(0, tower_at + Vec2::from_ints(-220, 0));
        scenario.cheat(
            0,
            Cheat::SetPools {
                health: 66,
                mana: 100,
            },
        );
        let tower_id = scenario.handle(0, tower);
        let kunkka_id = scenario.hero(0).id;
        scenario.events[0].clear();
        for _ in 0..100 {
            scenario.advance(1);
            if scenario.events[0].iter().any(|event| {
                matches!(event,
                    EventKind::Damaged { source: Some(from), target, .. }
                        if *from == tower_id && *target == kunkka_id
                )
            }) {
                break;
            }
        }
        assert!(scenario.events[0].iter().any(|event| matches!(event,
            EventKind::Damaged { source: Some(from), target, .. } if *from == tower_id && *target == kunkka_id
        )), "setup: the hostile tower actually damaged Kunkka");
        let kunkka = scenario.hero(0);
        assert!(
            kunkka.hp * 100 < kunkka.max_hp * 65,
            "setup: a tower hit crossed 65% HP"
        );

        assert!(
            scenario.effect(0, EffectId::GHOSTSHIP_RUM_ABSORB),
            "Admiral's Rum must trigger below its threshold from hostile tower damage (HP {}/{})",
            kunkka.hp,
            kunkka.max_hp
        );
    }

    #[test]
    fn kez_raptor_dance_does_not_cleave_through_battle_fury() {
        let mut scenario = Match::new(&[
            (Team::Radiant, HeroId::KEZ),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ]);
        scenario.level(0);
        scenario.place(0, ARENA);
        scenario.place(1, ARENA + Vec2::from_ints(325, 0));
        scenario.place(2, ARENA + Vec2::from_ints(550, 0));
        scenario.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 1);
        let fury = scenario.give(0, "item_bfury");
        let primary = scenario.handle(0, scenario.entity(1));
        let secondary = scenario.handle(0, scenario.entity(2));
        scenario.events[0].clear();

        scenario.cast(0, AbilityId::RAPTOR_DANCE, Target::None);
        scenario.advance(120);
        assert!(scenario.events[0].iter().any(|event| matches!(event,
            EventKind::Damaged { target, inflictor: Some(Inflictor::Ability(AbilityId::RAPTOR_DANCE)), .. }
                if *target == primary
        )), "setup: Raptor Dance hit Axe in its radius");

        let cleaves: Vec<_> = scenario.events[0]
            .iter()
            .filter(|event| {
                matches!(event,
                    EventKind::Damaged { target, inflictor: Some(Inflictor::Item(item)), .. }
                        if *target == secondary && *item == fury
                )
            })
            .collect();
        assert!(
            cleaves.is_empty(),
            "Raptor Dance must not cleave onto Sven outside its radius: {cleaves:?}"
        );
    }
}

mod shard_07 {
    use super::common;

    use bota_core::{DOTA_ID, NeutralKind, item_by_key, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, DamageKind, EntityId, EventKind, HeroId, Inflictor, ItemId,
        ItemSlot, Order, OutgoingOrder, RejectReason, ServerMsg, Target, Team, UnitView, Vec2,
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
        }

        fn learn(&mut self, seat: usize, ability: AbilityId) {
            let slot = self.slot(seat, ability);
            self.cheat(seat, Cheat::LearnAbility { slot: slot.0 });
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

    #[rustfmt::skip]
    #[test]
    fn hand_of_midas_reports_transmute_as_item_attributed_hp_removal() {
        let mut game = Scenario::duel(HeroId::FACELESS_VOID, HeroId::AXE);
        game.place(1, ARENA + Vec2::from_ints(1000, 0));
        let troll = game.spawn_neutral(NeutralKind::DarkTroll, ARENA + Vec2::from_ints(175, 0));
        let slot = game.give(0, "item_hand_of_midas");
        game.events[0].clear();
        game.order(
            0,
            Order::Use {
                slot,
                target: Target::Unit(troll),
            },
        );
        game.advance(2);
        assert!(
            game.events[0].iter().any(|(_, event)| matches!(event,
                EventKind::Died { unit, .. } if *unit == troll
            )),
            "setup: Transmute killed the Dark Troll"
        );

        let damage: Vec<_> = game.events[0]
            .iter()
            .take_while(|(_, event)| !matches!(event, EventKind::Died { unit, .. } if *unit == troll))
            .filter_map(|(_, event)| match event {
                EventKind::Damaged {
                    target,
                    inflictor,
                    removal,
                    ..
                } if *target == troll => Some((*inflictor, *removal)),
                _ => None,
            })
            .collect();
        assert_eq!(
            damage,
            [(Some(Inflictor::Item(ItemId::HAND_OF_MIDAS)), true)],
            "Transmute must publish the item-attributed HP removal before the Dark Troll dies"
        );
    }

    #[rustfmt::skip]
    #[test]
    fn black_drake_aura_amplifies_banes_pure_brain_sap() {
        fn sap_with_drake(drake_present: bool) -> i32 {
            let mut game = Scenario::duel(HeroId::BANE, HeroId::AXE);
            game.learn(0, AbilityId::BRAIN_SAP);
            game.cheat(0, Cheat::StartGame);
            if drake_present {
                let near = game.hero(1).pos + Vec2::from_ints(0, 165);
                let handle = game.spawn_neutral(NeutralKind::BlackDrake, near);
                game.advance(3);
                assert!(
                    game.hero(1)
                        .effects
                        .iter()
                        .any(|effect| bota_core::effect_def(effect.id)
                            .is_some_and(|def| def.key == "modifier_black_drake_magic_amplification")),
                    "setup: Axe at {:?} is affected by the Black Drake aura from {:?}",
                    game.hero(1).pos,
                    game.views[0].unit(handle).map(|unit| unit.pos)
                );
            }
            let target = game.handle(0, game.entity(1));
            game.cast_tick(0, AbilityId::BRAIN_SAP, Target::Unit(target));
            game.events[0]
                .iter()
                .find_map(|(_, event)| match event {
                    EventKind::Damaged {
                        target: victim,
                        amount,
                        kind: DamageKind::Pure,
                        inflictor: Some(Inflictor::Ability(AbilityId::BRAIN_SAP)),
                        ..
                    } if *victim == target => Some(*amount),
                    _ => None,
                })
                .expect("setup: Brain Sap dealt pure spell damage to Axe")
        }

        let base = sap_with_drake(false);
        let amplified = sap_with_drake(true);
        assert!(
            amplified > base,
            "Black Drake aura must amplify pure spell damage from Brain Sap; baseline {base}, with aura {amplified}"
        );
    }
}

mod shard_08 {
    use super::common;

    use bota_core::{DOTA_ID, effect_def, item_by_key, rules};
    use bota_proto::{
        Cheat, DamageKind, EffectId, EntityId, EventKind, HeroId, Inflictor, ItemId, ItemSlot,
        Order, OutgoingOrder, RejectReason, ServerMsg, SlotId, Target, Team, UnitKind, UnitView,
        Vec2, WorldView,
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
    fn hydras_breath_split_projectile_applies_miasma_to_the_secondary_target() {
        let mut scenario = Match::new(
            &[
                (Team::Radiant, HeroId::VIPER),
                (Team::Dire, HeroId::AXE),
                (Team::Dire, HeroId::SVEN),
            ],
            true,
        );
        scenario.place(0, ARENA);
        scenario.place(1, ARENA + Vec2::from_ints(220, 0));
        scenario.place(2, ARENA + Vec2::from_ints(330, 60));
        scenario.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 1);
        let hydra = scenario.give(0, "item_hydras_breath");
        scenario.order(
            0,
            Order::Attack {
                target: scenario.target(0, 1),
            },
        );
        let sven = scenario.hero(2).id;
        let mut split_landed = false;
        for _ in 0..360 {
            scenario.events[2].clear();
            scenario.advance(1);
            if scenario.events[2].iter().any(|event| {
                matches!(event, EventKind::Damaged {
                    target,
                    kind: DamageKind::Physical,
                    inflictor: Some(Inflictor::Item(item)),
                    ..
                } if *target == sven && *item == hydra)
            }) {
                split_landed = true;
                break;
            }
        }
        assert!(
            split_landed,
            "setup: Hydra's Breath split projectile hit Sven"
        );
        assert!(
            scenario.effect(2, EffectId::HYDRAS_BREATH_POISON),
            "Hydra's Breath split projectile must apply Miasma to Sven"
        );
    }

    #[test]
    fn infused_raindrop_does_not_spend_charges_on_jidi_pollen_bag_hp_removal() {
        let mut scenario = Match::new(
            &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SVEN)],
            true,
        );
        scenario.place(0, ARENA);
        scenario.place(1, ARENA + Vec2::from_ints(160, 0));
        let sven = scenario.hero_entity(1);
        scenario.game.world_mut().stat_bonus.insert(
            sven,
            bota_server::game::StatBonus {
                max_hp: 9500,
                ..Default::default()
            },
        );
        scenario.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 1);
        let bag = equip_artifact(&mut scenario, "item_jidi_pollen_bag", 3);
        let drops = scenario.give(1, "item_infused_raindrop");
        let slot = usize::from(scenario.item_slot(1, drops).0);
        let charges = |scenario: &Match| {
            scenario.hero(1).items[slot]
                .expect("Raindrop in inventory")
                .charges
        };
        let before = charges(&scenario);
        scenario.order(
            0,
            Order::Use {
                slot: ItemSlot::NEUTRAL,
                target: Target::None,
            },
        );
        scenario.advance(70);
        assert!(
            scenario.hero(1).max_hp > 9000,
            "setup: one Pollen pulse exceeds the trigger threshold"
        );
        assert!(
            scenario.events[1].iter().any(|event| {
                matches!(event, EventKind::Damaged {
                target, inflictor: Some(Inflictor::Item(item)), removal: true, ..
            } if *target == scenario.hero(1).id && *item == bag)
            }),
            "setup: Sven received flagged HP removal damage from Pollen Bag"
        );
        assert_eq!(
            charges(&scenario),
            before,
            "Infused Raindrop must preserve charges against Pollen Bag HP removal"
        );
    }

    #[test]
    fn imp_claw_critical_multiplier_includes_dormant_curio_potency() {
        let critical_damage = |curio| {
            let mut scenario = Match::new(
                &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SVEN)],
                true,
            );
            scenario.place(0, ARENA);
            scenario.place(1, ARENA + Vec2::from_ints(110, 0));
            scenario.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 1);
            equip_artifact(&mut scenario, "item_imp_claw", 2);
            if curio {
                scenario
                    .game
                    .world_mut()
                    .neutral_items_rt
                    .curio_boost
                    .push((SlotId(0), 30));
            }
            scenario.advance(1);
            scenario.order(
                0,
                Order::Attack {
                    target: scenario.target(0, 1),
                },
            );
            scenario.advance(38);
            let sven = scenario.hero(1).id;
            scenario.events[1]
                .iter()
                .find_map(|event| match event {
                    EventKind::Damaged {
                        target,
                        amount,
                        critical: true,
                        ..
                    } if *target == sven => Some(*amount),
                    _ => None,
                })
                .expect("setup: Imp Claw delivered its guaranteed critical hit")
        };
        let base = critical_damage(false);
        let boosted = critical_damage(true);
        assert!(
            boosted >= base * 125 / 100,
            "Dormant Curio must raise Imp Claw's critical multiplier from 130% to 169% (damage {base} -> {boosted})"
        );
    }

    #[test]
    fn shadow_blade_backstab_does_not_add_damage_to_the_first_attack_on_a_tower() {
        let tower_damage = |shadow_walk| {
            let mut scenario = Match::new(
                &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SVEN)],
                true,
            );
            let (tower, tower_at) = scenario.enemy_tower();
            scenario.place(0, tower_at - Vec2::from_ints(175, 0));
            scenario.cheat(0, Cheat::Invulnerable { on: true });
            let blade = scenario.give(0, "item_invis_sword");
            if shadow_walk {
                scenario.use_item(0, blade, Target::None);
            }
            scenario.advance(30);
            assert_eq!(
                scenario.hero(0).effects.iter().any(|effect| {
                    effect_def(effect.id)
                        .is_some_and(|def| def.key == "modifier_item_invisibility_edge_windwalk")
                }),
                shadow_walk,
                "setup: only one arm attacks from Shadow Walk"
            );
            let attacker = scenario.hero(0).id;
            let target = scenario.handle(0, tower);
            scenario.order(
                0,
                Order::Attack {
                    target: Target::Unit(target),
                },
            );
            scenario.advance(45);
            scenario.events[0]
                .iter()
                .find_map(|event| match event {
                    EventKind::Damaged {
                        source: Some(source),
                        target: victim,
                        amount,
                        kind: DamageKind::Physical,
                        ..
                    } if *source == attacker && *victim == target => Some(*amount),
                    _ => None,
                })
                .expect("setup: Axe dealt physical damage to the tower")
        };
        let ordinary = tower_damage(false);
        let from_shadow_walk = tower_damage(true);
        assert!(
            from_shadow_walk <= ordinary + 6,
            "leaving Shadow Walk must not add backstab damage to a tower (ordinary {ordinary}, Shadow Walk {from_shadow_walk})"
        );
    }
}

mod shard_09 {
    use super::common;

    use bota_core::rules;
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EntityId, EventKind, HeroId, Order, OutgoingOrder,
        ServerMsg, Target, Team, UnitView, Vec2, WorldView,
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
    }

    #[rustfmt::skip]
    #[test]
    fn pangolier_fortune_reduces_brewmaster_fire_stance_crit_proc_chance() {
        fn critical_hits(defender: HeroId) -> usize {
            let mut game = Match::new(&[(Team::Radiant, HeroId::BREWMASTER), (Team::Dire, defender)]);
            game.cheat(0, Cheat::Levels { count: 7 });
            game.cheat(0, Cheat::MaxAbilities);
            game.cheat(0, Cheat::Wtf { on: true });
            let brawler = AbilityId::DRUNKEN_BRAWLER;
            game.cast(0, None, brawler, Target::None);
            game.advance(8);
            let storm_attack_speed = game.hero(0).attack_speed;
            game.cast(0, None, brawler, Target::None);
            game.advance(8);
            assert!(
                game.hero(0).attack_speed > storm_attack_speed,
                "fixture: Brewmaster switched from Storm into Fire stance"
            );

            let apply = |spec| Cheat::ApplyModifier {
                target: Target::None,
                spec,
                ticks: 1200,
            };
            game.cheat(
                0,
                apply(bota_proto::ModifierSpec {
                    physical_damage: 2500,
                    attack_speed: 600,
                    ..bota_proto::ModifierSpec::NOMINAL
                }),
            );
            game.cheat(
                1,
                apply(bota_proto::ModifierSpec {
                    max_hp: 40_000,
                    ..bota_proto::ModifierSpec::NOMINAL
                }),
            );
            game.cheat(
                1,
                Cheat::SetPools {
                    health: 100,
                    mana: 100,
                },
            );
            let from = game.hero(0).id;
            let Target::Unit(to) = game.target(0, 1) else {
                unreachable!()
            };
            game.order(
                0,
                None,
                Order::Attack {
                    target: Target::Unit(to),
                },
            );
            game.advance(830);
            let attacks: Vec<_> = game.facts[0]
                .iter()
                .filter_map(|event| match event {
                    EventKind::Damaged {
                        source: Some(source),
                        target,
                        critical,
                        inflictor: None,
                        ..
                    } if *source == from && *target == to => Some(*critical),
                    _ => None,
                })
                .take(60)
                .collect();
            assert_eq!(
                attacks.len(),
                60,
                "fixture: the same number of attacks landed in each match"
            );
            attacks.into_iter().filter(|&critical| critical).count()
        }

        let ordinary_target = critical_hits(HeroId::AXE);
        let pangolier = critical_hits(HeroId::PANGOLIER);
        assert!(
            pangolier < ordinary_target,
            "Fortune Favors the Bold must lower nearby Brewmaster's Fire stance crit chance: Axe={ordinary_target}/60, Pangolier={pangolier}/60"
        );
    }
}

mod shard_10 {
    use super::common;

    use bota_core::{item_by_key, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, HeroId, Inflictor, ItemSlot,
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

    #[rustfmt::skip]
    #[test]
    fn orb_of_corrosion_does_not_amplify_desolators_first_attack() {
        let strike = |with_corrosion: bool| {
            let mut game = Match::new(
                &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
                false,
            );
            game.place(1, ARENA + Vec2::from_ints(430, 0));
            game.give(0, "item_desolator");
            if with_corrosion {
                game.give(0, "item_orb_of_corrosion");
            } else {
                game.advance(1);
            }
            let attack = game.hero(0).attack_damage;
            let armor_before = game.hero(1).armor;
            game.order(
                0,
                Order::Attack {
                    target: game.target(0, 1),
                },
            );
            let damage = |game: &Match| {
                let axe = game.hero(1).id;
                game.events[1].iter().find_map(|event| match event {
                    EventKind::Damaged {
                        target,
                        amount,
                        inflictor: None,
                        ..
                    } if *target == axe && *amount > 0 => Some(*amount),
                    _ => None,
                })
            };
            assert!(game.wait_for(2 * SECOND, |game| damage(game).is_some()));
            let hit_armor_cut = armor_before - game.hero(1).armor;
            let first_damage = damage(&game).expect("Sven's first attack");
            game.advance(1);
            let settled_armor_cut = armor_before - game.hero(1).armor;
            (attack, hit_armor_cut, settled_armor_cut, first_damage)
        };
        let (desolator_attack, desolator_armor, desolator_settled, desolator_damage) = strike(false);
        let (both_attack, both_armor, both_settled, both_damage) = strike(true);
        assert_eq!(
            desolator_attack, both_attack,
            "setup: Sven's raw attack damage is the same"
        );
        assert_eq!(
            desolator_settled, both_settled,
            "setup: settled armor cuts agree"
        );
        assert!(
            both_damage == desolator_damage && both_armor == desolator_armor,
            "the first attack should use Desolator's armor cut alone: Desolator={desolator_damage} damage/{desolator_armor:?} armor cut, combined={both_damage}/{both_armor:?}"
        );
    }

    #[test]
    fn pugna_nether_ward_zaps_battery_assault_but_allows_pavise() {
        let mut game = Match::new(
            &[
                (Team::Radiant, HeroId::PUGNA),
                (Team::Dire, HeroId::RATTLETRAP),
                (Team::Dire, HeroId::SVEN),
            ],
            false,
        );
        game.place(1, ARENA + Vec2::from_ints(450, 0));
        game.place(2, ARENA + Vec2::from_ints(550, 150));
        let ward = AbilityId::NETHER_WARD;
        let ward_slot = game.learn(0, ward);
        let battery = AbilityId::BATTERY_ASSAULT;
        let battery_slot = game.learn(1, battery);
        let pavise = game.give(1, "item_pavise");
        game.cast(0, ward_slot, Target::Pos(ARENA + Vec2::from_ints(110, 0)));
        assert!(game.wait_for(SECOND, |game| {
            game.views[0]
                .units
                .iter()
                .any(|unit| has_effect(unit, EffectId::PUGNA_NETHER_WARD))
        }));

        game.use_item(1, pavise, game.target(1, 2));
        assert!(game.wait_for(SECOND, |game| has_effect(game.hero(2), EffectId(182))));
        let item_zaps = damage_count(&game, 1, ward);

        game.cast(1, battery_slot, Target::None);
        assert!(game.wait_for(SECOND, |game| damage_count(game, 1, ward) > item_zaps));
        assert_eq!(
            item_zaps, 0,
            "Nether Ward should zap Clockwerk for Battery Assault, but not for spending mana on Pavise"
        );
    }
}

mod shard_11 {
    use super::common;

    use bota_core::{DOTA_ID, item_by_key, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, DamageKind, EntityId, EventKind, HeroId, Inflictor, ItemId,
        ItemSlot, Order, OutgoingOrder, RejectReason, RulePreset, ServerMsg, SlotId, Target, Team,
        UnitView, Vec2, WorldView,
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

        fn buy_shard(&mut self, seat: usize) {
            self.cheat(0, Cheat::StartGame);
            self.cheat(0, Cheat::SetGameTime { seconds: 905 });
            self.cheat(seat, Cheat::Gold { amount: 2000 });
            let shard = item_by_key("item_aghanims_shard").expect("known aghanims shard");
            self.order(seat, None, Order::Buy { item: shard });
            self.advance(2);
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
    fn shadow_demon_demonic_purge_end_damage_hits_disrupted_target() {
        let mut battle = Match::new(
            &[
                (Team::Radiant, HeroId::SHADOW_DEMON),
                (Team::Dire, HeroId::AXE),
            ],
            true,
            false,
        );
        // Isolate the spell from Menace stacks applied by ordinary attacks.
        battle.cheat(
            0,
            Cheat::Control {
                target: Target::None,
                control: bota_proto::ControlKind::Disarm,
                ticks: 10 * rules::TICKS_PER_SECOND,
            },
        );
        battle.place(&[(0, 0), (300, 0)]);
        battle.stand_still(0);
        battle.stand_still(1);
        battle.level_up(0, 5);
        battle.learn(0, AbilityId::DISRUPTION);
        battle.learn(0, AbilityId::DEMONIC_PURGE);

        let axe_handle = battle.handle(0, 1);
        let events_before = [battle.events[0].len(), battle.events[1].len()];

        // Cast Demonic Purge (5.0s = 150 ticks), then Disrupt Axe ~3.7s later so Purge ends while Disrupted.
        battle.cast(0, AbilityId::DEMONIC_PURGE, Target::Unit(axe_handle));
        battle.advance(110);
        let axe_handle = battle.handle(0, 1);
        battle.cast(0, AbilityId::DISRUPTION, Target::Unit(axe_handle));
        battle.advance(40);
        assert!(!battle.hero(1).has_world_body());
        assert!(battle.view(0).unit(axe_handle).is_none());
        battle.advance(70);

        let purge_damage = |seat: usize| {
            battle.events[seat][events_before[seat]..]
                .iter()
                .filter_map(|e| match e {
                    EventKind::Damaged {
                        amount,
                        inflictor: Some(Inflictor::Ability(AbilityId::DEMONIC_PURGE)),
                        ..
                    } => Some(*amount),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        // Rank one deals 300. Axe has 25% base resistance and 18 × 0.125% from
        // intelligence, so the defender receives 218.25 fixed-point damage and a 219 report.
        assert_eq!(purge_damage(1), [219]);
        assert!(
            purge_damage(0).is_empty(),
            "the hidden hit stays with the defender"
        );
    }

    #[test]
    fn shadow_demon_demonic_cleanse_heal_scales_with_holy_locket() {
        let run_cleanse = |with_locket: bool| {
            let mut battle = Match::new(
                &[
                    (Team::Radiant, HeroId::SHADOW_DEMON),
                    (Team::Radiant, HeroId::AXE),
                    (Team::Dire, HeroId::LINA),
                ],
                true,
                false,
            );
            battle.level_up(0, 5);
            battle.learn(0, AbilityId::DEMONIC_PURGE);
            // Buy Aghanim's Shard at fountain (unlocking Demonic Cleanse at 15:00+) before placing.
            battle.buy_shard(0);
            if with_locket {
                battle.give_key(0, "item_holy_locket");
            }
            battle.place(&[(0, 0), (200, 0), (1200, 0)]);

            battle.cheat(
                1,
                Cheat::SetPools {
                    health: 20,
                    mana: 100,
                },
            );
            battle.advance(1);
            let hp_before = battle.hero(1).hp;
            let axe_handle = battle.handle(0, 1);
            let caster = battle.handle(0, 0);
            let events_before = battle.events[0].len();
            battle.cast(0, AbilityId::DEMONIC_CLEANSE, Target::Unit(axe_handle));
            // Wait past the cast point and the 5-second Cleanse.
            battle.advance(230);
            let mut heals =
                battle.events[0][events_before..]
                    .iter()
                    .filter_map(|event| match event {
                        EventKind::Healed {
                            source: Some(source),
                            target,
                            amount,
                            inflictor: Some(Inflictor::Ability(AbilityId::DEMONIC_CLEANSE)),
                            ..
                        } if *source == caster && *target == axe_handle => Some(*amount),
                        _ => None,
                    });
            let heal = heals.next().expect("Demonic Cleanse healed Axe");
            assert!(heals.next().is_none(), "Cleanse heals once");
            (heal, battle.hero(1).hp - hp_before)
        };

        let (base_heal, base_gain) = run_cleanse(false);
        let (locket_heal, locket_gain) = run_cleanse(true);
        // Build 6997 heals 425 × 1.10 = 467.5 HP. The event truncates fractional HP.
        assert_eq!((base_heal, locket_heal), (425, 467));
        assert_eq!(locket_gain - base_gain, 43);
    }

    #[test]
    fn shadow_demon_disseminate_reflects_pre_mitigation_damage() {
        let mut battle = Match::new(
            &[
                (Team::Radiant, HeroId::SHADOW_DEMON),
                (Team::Dire, HeroId::AXE),
                (Team::Dire, HeroId::LINA),
            ],
            true,
            false,
        );
        battle.place(&[(0, 0), (250, 0), (350, 0)]);
        battle.level_up(0, 6);
        battle.learn_n(0, AbilityId::DISSEMINATE, 4); // 35% reflection
        // Stack magic resistance on Axe so post-mitigation magic damage is heavily reduced.
        battle.give_key(1, "item_cloak");
        battle.give_key(1, "item_pipe");
        battle.give_key(1, "item_glimmer_cape");
        battle.give_key(1, "item_mage_slayer");
        battle.advance(2);

        let axe_handle = battle.handle(0, 1);
        battle.cast(0, AbilityId::DISSEMINATE, Target::Unit(axe_handle));
        battle.advance(15);

        let lina_hp_before = battle.hero(2).hp;
        // Deal 1000 raw Magical damage to Axe:
        // Pre-mitigation reflection = 35% of 1000 = 350 raw Magical -> ~262 HP lost on Lina (25% MR).
        // Post-mitigation reflection (buggy) = 35% of (~350) = ~122 raw Magical -> ~91 HP lost on Lina.
        battle.cheat(
            0,
            Cheat::Damage {
                target: Target::Unit(axe_handle),
                amount: 1000,
                kind: DamageKind::Magical,
            },
        );
        battle.advance(5);

        let lina_loss = lina_hp_before - battle.hero(2).hp;
        assert!(
            lina_loss >= 220,
            "Disseminate must reflect 35% of pre-mitigation damage (~262 after Lina's 25% MR), got {lina_loss}"
        );
    }

    #[test]
    fn shadow_demon_disseminate_hp_removal_does_not_mute_blink_dagger() {
        let mut battle = Match::new(
            &[
                (Team::Radiant, HeroId::SHADOW_DEMON),
                (Team::Dire, HeroId::AXE),
                (Team::Dire, HeroId::LINA),
            ],
            true,
            false,
        );
        battle.place(&[(0, 0), (250, 0), (350, 0)]);
        battle.learn(0, AbilityId::DISSEMINATE);
        let blink = battle.give_key(2, "item_blink");
        battle.advance(2);

        let axe_handle = battle.handle(0, 1);
        battle.cast(0, AbilityId::DISSEMINATE, Target::Unit(axe_handle));
        battle.advance(15);

        // Damage Axe so Disseminate damages nearby Lina; in 7.42a Disseminate has DOTA_DAMAGE_FLAG_HPLOSS
        // and therefore must NOT put Lina's Blink Dagger on its 3.0s damage cooldown.
        battle.cheat(
            0,
            Cheat::Damage {
                target: Target::Unit(axe_handle),
                amount: 400,
                kind: DamageKind::Pure,
            },
        );
        battle.advance(3);

        let lina = battle.hero(2).id;
        let removal = battle.events[2].iter().find_map(|event| match event {
            EventKind::Damaged {
                target,
                inflictor: Some(Inflictor::Ability(AbilityId::DISSEMINATE)),
                amount,
                removal,
                ..
            } if *target == lina && *amount > 0 => Some(*removal),
            _ => None,
        });
        let item = battle.hero(2).items[usize::from(blink.0)].expect("Lina carries Blink Dagger");
        assert_eq!(
            (removal, item.cooldown_left, item.mute_left),
            (Some(true), 0, 0),
            "Disseminate must hit Lina as HP removal and leave both Blink timers ready"
        );
    }
}

mod shard_12 {
    use super::common;

    use bota_core::{DOTA_ID, item_by_key};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, Fixed, HeroId, Inflictor,
        ItemId, ItemSlot, ModifierSpec, Order, OutgoingOrder, ServerMsg, SlotId, Target, Team,
        UnitView, Vec2, WorldView,
    };
    use bota_server::{
        game::{Entity, ItemStack, MatchConfig, NeutralSlot, OrderDelay},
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
    fn sniper_assassinate_uses_bonus_potency_on_desolator_corruption() {
        let mut game = Match::new(&[(Team::Radiant, HeroId::SNIPER), (Team::Dire, HeroId::AXE)]);
        game.level(0);
        game.level(1);
        game.place(0, ARENA);
        game.place(1, east(1_350));
        game.give(0, "item_desolator");
        let armor_before = game.hero(1).armor;

        game.cast(0, AbilityId::ASSASSINATE, game.target(0, 1));
        for _ in 0..100 {
            if game.effect(1, EffectId::DESOLATOR_CORRUPTION) {
                break;
            }
            game.advance(1);
        }
        assert!(
            game.cast_occurred(0, AbilityId::ASSASSINATE),
            "setup: Assassinate cast"
        );
        assert!(
            game.effect(1, EffectId::DESOLATOR_CORRUPTION),
            "setup: Desolator Corruption applied"
        );

        assert_eq!(
            armor_before - game.hero(1).armor,
            Fixed::from_int(9),
            "Rank-three Assassinate must apply 150% of Desolator's six armor reduction"
        );
    }

    #[test]
    fn skywrath_shield_of_the_scion_does_not_trigger_from_dagon() {
        let mut game = Match::new(&[
            (Team::Radiant, HeroId::SKYWRATH_MAGE),
            (Team::Dire, HeroId::AXE),
        ]);
        game.level(0);
        game.place(0, ARENA);
        game.place(1, east(300));
        let dagon = game.give(0, "item_dagon");
        let axe = game.handle(0, game.entity(1));
        game.use_item(0, dagon, Target::Unit(axe));
        game.advance(10);
        assert!(
            !damage_from(&game.events[0], axe, Inflictor::Item(dagon)).is_empty(),
            "setup: Dagon damaged Axe"
        );

        assert!(
            !game.effect(0, EffectId::SHIELD_OF_THE_SCION_BARRIER),
            "Dagon must not grant Shield of the Scion's ability-damage barrier"
        );
    }

    #[test]
    fn serrated_shiv_procs_with_true_strike_through_tinker_laser_blind() {
        let mut game = Match::new(&[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::TINKER)]);
        game.level(1);
        game.place(0, ARENA);
        game.place(1, east(120));
        let item = item_by_key("item_serrated_shiv").expect("Serrated Shiv");
        let enchantment = item_by_key("item_enhancement_hulking").expect("Hulking");
        let axe = game.entity(0);
        game.game
            .world_mut()
            .inventory
            .get_mut(axe)
            .expect("inventory")
            .neutral = Some(NeutralSlot {
            artifact: ItemStack::granted(item, SlotId(0), 0, 1),
            enchantment: ItemStack::granted(enchantment, SlotId(0), 0, 1),
            tier: 3,
        });
        game.cheat(
            0,
            Cheat::ApplyModifier {
                target: Target::None,
                spec: ModifierSpec {
                    attack_speed: 500,
                    ..ModifierSpec::NOMINAL
                },
                ticks: 1500,
            },
        );
        let axe_id = game.handle(0, axe);
        let tinker_id = game.handle(0, game.entity(1));
        for _ in 0..6 {
            game.cheat(1, Cheat::Refresh);
            game.cast(1, AbilityId::LASER, game.target(1, 0));
            game.advance(24);
            assert!(game.cast_occurred(1, AbilityId::LASER), "setup: Laser cast");
            game.order(
                0,
                Order::Attack {
                    target: Target::Unit(tinker_id),
                },
            );
            game.advance(64);
            game.order(
                0,
                Order::Move {
                    target: Target::None,
                },
            );
            game.cheat(0, Cheat::Refresh);
        }
        let misses = game.events[0].iter().filter(|event| matches!(event,
            EventKind::Missed { source: Some(source), target } if *source == axe_id && *target == tinker_id
        )).count();
        assert!(
            misses >= 10,
            "setup: enough attacks under Laser blind, got {misses} misses"
        );

        assert!(
            !damage_from(&game.events[0], tinker_id, Inflictor::Item(item)).is_empty(),
            "Ready Serrated Shiv must sometimes proc True Strike through Laser's blind across six volleys ({misses} misses)"
        );
    }
}

mod shard_13 {
    use super::common;

    use bota_core::{DOTA_ID, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, DamageKind, EntityId, EventKind, HeroId, Inflictor, Order,
        OutgoingOrder, RejectReason, ServerMsg, Target, Team, UnitView, Vec2, WorldView,
    };
    use bota_replay::project::TeamProjector;
    use bota_server::{game::OrderDelay, local::LocalMatch};

    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    struct Match {
        game: LocalMatch,
        views: Vec<WorldView>,
        events: Vec<EventKind>,
    }

    impl Match {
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
    fn techies_blast_off_reports_its_nonlethal_pure_self_damage_live_and_in_team_replay() {
        let mut scenario = Match::start_with_recording(
            &[(Team::Radiant, HeroId::TECHIES), (Team::Dire, HeroId::AXE)],
            true,
        );
        scenario.place(0, ARENA);
        scenario.place(1, ARENA + Vec2::from_ints(450, 0));
        scenario.train(0, AbilityId::BLAST_OFF);
        scenario.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
        let before = scenario.hero(0).hp;
        scenario.cast(
            0,
            AbilityId::BLAST_OFF,
            Target::Pos(ARENA + Vec2::from_ints(350, 0)),
        );
        scenario.advance(60);
        let after = scenario.hero(0).hp;
        assert!(
            0 < after && after < before,
            "Blast Off must reduce Techies' health without killing him: {before} -> {after}"
        );
        let self_damage = |event: &EventKind| {
            matches!(event, EventKind::Damaged {
                source: Some(source), target, amount, kind: DamageKind::Pure,
                inflictor: Some(Inflictor::Ability(AbilityId::BLAST_OFF)), ..
            } if source == target && *amount > 0)
        };
        let live = scenario
            .events
            .iter()
            .filter(|event| self_damage(event))
            .count();
        let mut projector = TeamProjector::new(Team::Radiant);
        let mut replay = 0;
        for record in scenario.game.take_records() {
            if let Some(ServerMsg::Events { events, .. }) = projector.project_record(&record) {
                replay += events.iter().filter(|event| self_damage(event)).count();
            }
        }
        assert!(
            live == 1 && replay == 1,
            "Blast Off must emit one pure self-damage event in live and team replay streams: live={live}, replay={replay}, Techies HP {before} -> {after}"
        );
    }
}

mod shard_14 {
    use super::common;

    use bota_core::{DOTA_ID, item_by_key};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EntityId, EventKind, HeroId, Inflictor, ItemId, Order,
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
    fn swift_blink_uses_a_damage_mute_without_resetting_its_cooldown() {
        let mut game = Match::duel(HeroId::AXE, HeroId::LION);
        game.level(1);
        let swift = game.give(0, "item_swift_blink");
        game.cast(1, AbilityId::FINGER_OF_DEATH, game.target(1, 0));
        game.advance(30);
        let axe = game.handle(1, game.entity(0));
        assert!(
            !damage_to(&game.events[1], axe, AbilityId::FINGER_OF_DEATH).is_empty(),
            "setup: enemy hero damaged Axe"
        );
        let item = game
            .hero(0)
            .items
            .iter()
            .flatten()
            .find(|item| item.id == swift)
            .expect("Swift Blink in inventory");
        assert_eq!(
            (item.mute_left > 0, item.cooldown_left),
            (true, 0),
            "Enemy spell damage must mute Swift Blink without starting its normal cooldown"
        );
    }
}

mod shard_15 {
    use super::common;

    use bota_core::{item_by_key, rules};
    use bota_proto::Fixed;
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
    fn focus_fire_scales_desolator_corruption_to_seventy_five_percent() {
        let mut h = ParityHarness::duel(HeroId::WINDRUNNER, HeroId::AXE);
        h.level_and_max(0, 5);
        h.give(0, "item_desolator");
        let target = h.hero_id_as_seen_by(0, 1);
        let before = h.hero(1).armor;
        h.cast(0, "windrunner_focusfire", Target::Unit(target));
        h.advance(18);
        assert!(
            h.has_effect(1, EffectId::DESOLATOR_CORRUPTION),
            "Focus Fire landed an attack carrying Desolator"
        );
        assert_eq!(
            before - h.hero(1).armor,
            Fixed::from_ratio(9, 2),
            "Focus Fire's 75% item potency scales Desolator's six armor"
        );
    }
}
