//! Wave 3C of the canonical Dota 7.42a build 6997 parity corpus.

mod common;

mod shard_01 {
    use super::common;

    use bota_core::{DOTA_ID, item_by_key, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EffectView, EntityId, EventKind, Fixed, HeroId,
        Inflictor, ItemSlot, Order, OutgoingOrder, RejectReason, RulePreset, RuneKind, ServerMsg,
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

    fn sabatons_speed_under_frost_blast(health: u8) -> Fixed {
        let mut m = Scenario::duel(HeroId::LINA, HeroId::LICH);
        let sabatons = m.item(0, "item_berserkers_sabatons");
        m.learn(1, AbilityId::FROST_BLAST);
        m.use_item(0, sabatons, Target::None);
        assert_ne!(m.hero(0).statuses.bits & StatusFlags::PHASED, 0);
        m.cheat(0, Cheat::SetPools { health, mana: 100 });
        m.cast_at_hero(1, AbilityId::FROST_BLAST, 0);
        m.until(30, |m| m.hero(0).statuses.bits & StatusFlags::SLOWED != 0);
        m.hero(0).move_speed
    }

    #[test]
    fn axe_one_man_army_strength_fades_while_allied_hero_is_nearby() {
        let mut m = Scenario::new(&[
            (Team::Radiant, HeroId::AXE),
            (Team::Radiant, HeroId::LINA),
            (Team::Dire, HeroId::SVEN),
        ]);
        m.item(0, "item_platemail");
        m.place(1, Vec2::from_ints(6500, 5000));
        m.advance(5);
        let alone = m.hero(0).attributes.strength;
        m.place(1, Vec2::from_ints(7840, 5000));
        m.advance(45);
        let halfway = m.hero(0).attributes.strength;
        m.advance(60);
        let with_ally = m.hero(0).attributes.strength;
        // npc_dota_hero_axe AttributeBaseStrength: the whole bonus is gone.
        assert_eq!(
            with_ally,
            Fixed::from_int(25),
            "setup: nearby ally eventually removes bonus"
        );
        assert!(alone > with_ally, "setup: Axe alone has the bonus");
        assert!(
            with_ally < halfway && halfway < alone,
            "One Man Army strength halfway through fade: {halfway:?}, alone: {alone:?}, nearby: {with_ally:?}"
        );
    }

    #[test]
    fn bane_fiends_grip_first_damage_occurs_on_cast_tick() {
        let mut m = Scenario::duel(HeroId::BANE, HeroId::LINA);
        m.level(0);
        m.cast_at_hero(0, AbilityId::FIENDS_GRIP, 1);
        m.until(30, |m| m.effect(1, EffectId::BANE_FIENDS_GRIP).is_some());
        let events = &m.events[1];
        assert!(
            events.iter().any(|event| matches!(
                event,
                EventKind::Damaged {
                    inflictor: Some(Inflictor::Ability(AbilityId::FIENDS_GRIP)),
                    ..
                }
            )),
            "Fiend's Grip cast completed without its first damage tick"
        );
    }

    #[test]
    fn ancient_apparition_bone_chill_stacks_expire_independently() {
        let mut m = Scenario::duel(HeroId::ANCIENT_APPARITION, HeroId::AXE);
        m.learn(0, AbilityId::CHILLING_TOUCH);
        m.cheat(0, Cheat::Wtf { on: true });
        m.cast_at_hero(0, AbilityId::CHILLING_TOUCH, 1);
        m.until(45, |m| m.effect(1, EffectId::BONE_CHILL_DEBUFF).is_some());
        m.stop(0);
        let first_at = m.game.tick();
        m.advance(60);
        m.cast_at_hero(0, AbilityId::CHILLING_TOUCH, 1);
        m.until(45, |m| {
            m.effect(1, EffectId::BONE_CHILL_DEBUFF)
                .and_then(|e| e.stacks)
                == Some(2)
        });
        m.stop(0);
        m.advance(first_at.saturating_add(125).saturating_sub(m.game.tick()));
        let count = m
            .effect(1, EffectId::BONE_CHILL_DEBUFF)
            .and_then(|e| e.stacks);
        assert_eq!(
            count,
            Some(1),
            "first Bone Chill stack expired while the second still has time"
        );
    }

    #[test]
    fn arc_warden_runic_infusion_retains_half_attribute_after_rune_pickup() {
        let mut m = Scenario::duel(HeroId::ARC_WARDEN, HeroId::LINA);
        let spot = bota_core::map_of(DOTA_ID).rune_spots[0].at;
        m.place(0, spot);
        m.cheat(
            0,
            Cheat::SpawnRune {
                kind: RuneKind::Haste,
                at: spot,
            },
        );
        let rune = m
            .view(0)
            .runes
            .iter()
            .find(|rune| rune.kind == RuneKind::Haste)
            .expect("spawned Haste rune")
            .id;
        let strength = m.hero(0).attributes.strength;
        m.order(
            0,
            Order::Take {
                target: Target::Unit(rune),
            },
        );
        m.until(40, |m| {
            m.events[0].iter().any(|event| {
                matches!(
                    event,
                    EventKind::RuneActivated {
                        kind: RuneKind::Haste,
                        ..
                    }
                )
            })
        });
        let gained = m.hero(0).attributes.strength - strength;
        assert_eq!(
            gained,
            Fixed::from_ratio(3, 2),
            "one Runic Infusion stack grants 1.5 strength"
        );
    }

    #[test]
    fn berserkers_sabatons_slow_resistance_decreases_at_low_health() {
        let high_health_speed = sabatons_speed_under_frost_blast(100);
        let low_health_speed = sabatons_speed_under_frost_blast(40);
        assert!(
            low_health_speed < high_health_speed,
            "Sabatons wearer under Frost Blast moved at {high_health_speed:?} with high health and {low_health_speed:?} with low health"
        );
    }

    #[test]
    fn bane_nightmare_keeps_affecting_target_after_caster_death() {
        let mut m = Scenario::duel(HeroId::BANE, HeroId::LINA);
        m.learn(0, AbilityId::NIGHTMARE);
        let bane_id = m.hero(0).id;
        m.cast_at_hero(0, AbilityId::NIGHTMARE, 1);
        m.until(30, |m| m.effect(1, EffectId::BANE_NIGHTMARE).is_some());
        m.cheat(0, Cheat::Suicide);
        assert!(
            m.view(0).player(bota_proto::SlotId(0)).unwrap().deaths == 1
                && m.view(0).unit(bane_id).is_none(),
            "Bane died"
        );
        assert!(
            m.effect(1, EffectId::BANE_NIGHTMARE).is_some(),
            "Bane's death ended Nightmare on the enemy"
        );
    }

    #[test]
    fn abaddon_withering_mist_tracks_target_current_health_for_healing() {
        fn salve_regen(health: u8) -> Fixed {
            let mut m = Scenario::duel(HeroId::ABADDON, HeroId::LINA);
            let salve = m.item(1, "item_flask");
            m.place(0, Vec2::from_ints(8150, 5000));
            m.attack(0, 1);
            m.until(45, |m| m.effect(1, EffectId::WITHERING_MIST).is_some());
            m.stop(0);
            m.cheat(1, Cheat::SetPools { health, mana: 100 });
            m.use_item(1, salve, Target::Unit(m.hero(1).id));
            m.advance(2);
            assert!(m.effect(1, EffectId::WITHERING_MIST).is_some());
            m.hero(1).hp_regen
        }
        let high = salve_regen(80);
        let low = salve_regen(25);
        assert!(
            high > low,
            "Withering Mist left Salve regeneration at {high:?} with 80% HP and {low:?} with 25% HP"
        );
    }

    #[test]
    fn kobold_foreman_prospecting_stops_granting_gold_while_broken() {
        let mut m = Scenario::duel(HeroId::LINA, HeroId::DROW_RANGER);
        m.cheat(0, Cheat::StartGame);
        let helm = m.item(0, "item_helm_of_the_dominator");
        let silver_edge = m.item(1, "item_silver_edge");
        let kind = bota_core::NEUTRALS
            .iter()
            .find(|neutral| neutral.unit == "npc_dota_neutral_kobold")
            .expect("Kobold Foreman")
            .kind;
        let entity = m
            .game
            .world_mut()
            .spawn_neutral(kind, WEST + Vec2::from_ints(150, 0), 0, 0);
        m.advance(2);
        let foreman = m.game.handle_of(0, entity).expect("Foreman visible");
        m.use_item(0, helm, Target::Unit(foreman));
        m.advance(10);
        assert_eq!(m.view(0).unit(foreman).unwrap().team, Team::Radiant);
        let dire_foreman = m
            .game
            .handle_of(1, entity)
            .expect("Foreman visible to Drow");
        m.use_item(1, silver_edge, Target::None);
        m.until(35, |m| {
            m.hero(1).statuses.bits & StatusFlags::INVISIBLE != 0
        });
        m.order(
            1,
            Order::Attack {
                target: Target::Unit(dire_foreman),
            },
        );
        m.until(50, |m| {
            m.view(0).unit(foreman).unwrap().statuses.bits & StatusFlags::BROKEN != 0
        });
        m.stop(1);
        let player = bota_proto::SlotId(0);
        let before = m.view(0).player(player).unwrap().gold.unwrap();
        let since_horn = m.game.world().clock() - m.game.world().schedule().horn;
        m.advance(90);
        assert_ne!(
            m.view(0).unit(foreman).unwrap().statuses.bits & StatusFlags::BROKEN,
            0
        );
        let after = m.view(0).player(player).unwrap().gold.unwrap();
        let ordinary = (since_horn + 1..=since_horn + 90)
            .map(bota_core::passive_gold_at)
            .sum::<i32>();
        assert_eq!(
            after - before,
            ordinary,
            "broken Kobold Foreman granted Prospecting income"
        );
    }

    #[test]
    fn berserkers_sabatons_mordiggians_oath_speeds_turning() {
        fn turn_angle(active: bool) -> u16 {
            let mut m = Scenario::duel(HeroId::SVEN, HeroId::LINA);
            let boots = m.item(0, "item_berserkers_sabatons");
            m.order(
                0,
                Order::Move {
                    target: Target::Pos(WEST + Vec2::from_ints(700, 0)),
                },
            );
            m.advance(15);
            m.stop(0);
            if active {
                m.use_item(0, boots, Target::None);
                assert_ne!(m.hero(0).statuses.bits & StatusFlags::PHASED, 0);
            }
            let start = m.hero(0).facing;
            let behind = m.hero(0).pos + Vec2::from_ints(-400, 0);
            m.order(
                0,
                Order::Move {
                    target: Target::Pos(behind),
                },
            );
            m.advance(1);
            bota_core::facing_gap(start, m.hero(0).facing)
        }
        let active = turn_angle(true);
        let inactive = turn_angle(false);
        assert!(
            active > inactive,
            "Mordiggian's Oath turned {active} brads compared with {inactive} while inactive"
        );
    }
}

mod shard_02 {
    use super::common;

    use bota_core::{DOTA_ID, NeutralAbility, NeutralKind, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, HeroId, Inflictor, Order,
        OutgoingOrder, ServerMsg, StatusFlags, Target, Team, UnitView, Vec2, WorldView,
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
    fn chen_persuaded_harpy_scout_take_off_grants_flying_movement() {
        let mut duel = Duel::new(HeroId::CHEN, HeroId::SVEN);
        let creep = duel.persuade(NeutralKind::HarpyScout);
        let take_off = NeutralAbility::TakeOff.id();
        duel.cast(Some(creep), take_off, Target::None);
        duel.advance(50);
        duel.assert_cast(creep, take_off);

        let scout = duel.views[0]
            .unit(creep)
            .expect("the Scout is still controlled");
        assert_eq!(
            scout.statuses.bits & StatusFlags::FLYING_MOVEMENT,
            StatusFlags::FLYING_MOVEMENT,
            "Take Off grants flying movement for the controlled Scout"
        );
    }

    #[test]
    fn chen_persuaded_harpy_scout_take_off_spends_mana_over_time() {
        let mut duel = Duel::new(HeroId::CHEN, HeroId::SVEN);
        let creep = duel.persuade(NeutralKind::HarpyScout);
        let take_off = NeutralAbility::TakeOff.id();
        duel.cast(Some(creep), take_off, Target::None);
        duel.advance(50);
        duel.assert_cast(creep, take_off);
        let mana_after_cast = duel.views[0].unit(creep).expect("Scout after cast").mana;
        duel.advance(2 * rules::TICKS_PER_SECOND);

        let mana_after_flight = duel.views[0].unit(creep).expect("Scout after flight").mana;
        assert!(
            mana_after_flight < mana_after_cast,
            "Take Off drains mana after takeoff (cast: {mana_after_cast}, two seconds later: {mana_after_flight})"
        );
    }

    #[test]
    #[rustfmt::skip]
    fn brewmaster_late_ignited_cinder_brew_compresses_all_eight_burn_ticks_into_remaining_duration() {
        let mut duel = Duel::new(HeroId::BREWMASTER, HeroId::SVEN);
        duel.teleport(1, Vec2::from_ints(9500, 5000));
        duel.learn(AbilityId::CINDER_BREW);
        duel.learn(AbilityId::THUNDER_CLAP);
        let at = RADIANT_POSITION + Vec2::from_ints(220, 0);
        let creep = duel
            .game
            .world_mut()
            .spawn_neutral(NeutralKind::EnragedWildkin, at, 0, 0);
        duel.advance(1);
        let wildkin = duel
            .game
            .handle_of(0, creep)
            .expect("the Wildkin is visible");
        assert_eq!(
            duel.views[0]
                .unit(wildkin)
                .expect("Wildkin snapshot")
                .magic_resist,
            bota_proto::Fixed::ZERO,
            "setup: the Enraged Wildkin has zero magic resistance"
        );

        duel.cast(None, AbilityId::CINDER_BREW, Target::Pos(at));
        for _ in 0..30 {
            duel.advance(1);
            if duel.views[0]
                .unit(wildkin)
                .expect("the Wildkin is visible")
                .effects
                .iter()
                .any(|effect| effect.id == EffectId::CINDER_BREW)
            {
                break;
            }
        }
        assert!(
            duel.views[0]
                .unit(wildkin)
                .expect("the doused Wildkin is visible")
                .effects
                .iter()
                .any(|effect| effect.id == EffectId::CINDER_BREW),
            "setup: Cinder Brew doused the Wildkin"
        );
        // Wait 2.5s before igniting so remaining ignited duration is ~5.1s (~153 ticks), compressing
        // all 8 burn ticks to ~0.64s (~19 ticks) instead of a fixed 1.0s interval.
        duel.advance(75);
        duel.cast(None, AbilityId::THUNDER_CLAP, Target::None);
        let mut burn_ticks = Vec::new();
        let mut burn_reports = Vec::new();
        for _ in 0..200 {
            let before = duel.events[0].len();
            duel.advance(1);
            for event in &duel.events[0][before..] {
                if let EventKind::Damaged {
                    target,
                    amount,
                    kind: bota_proto::DamageKind::Magical,
                    inflictor: Some(Inflictor::Ability(AbilityId::CINDER_BREW)),
                    ..
                } = event
                    && *target == wildkin
                {
                    burn_ticks.push(duel.views[0].tick);
                    burn_reports.push(*amount);
                }
            }
        }
        duel.assert_cast(duel.hero_handle(0, 0), AbilityId::THUNDER_CLAP);

        assert!(
            burn_ticks.len() >= 2,
            "setup: Thunder Clap ignited the doused Wildkin"
        );
        let intervals: Vec<_> = burn_ticks
            .windows(2)
            .map(|pair| pair[1] - pair[0])
            .collect();
        assert!(
            burn_ticks.len() == 8
                && intervals
                    .iter()
                    .all(|interval| (16..=23).contains(interval))
            , "Cinder Brew compresses eight pulses into the remaining duration"
        );
        // Rank-one Cinder Brew splits 75 Magical damage across eight pulses.
        assert_eq!(burn_reports, [10; 8]);
    }
}

mod shard_03 {
    use super::common;

    use bota_core::{DOTA_ID, item_by_key, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, DamageKind, EffectId, EntityId, EventKind, HeroId,
        Inflictor, ItemId, ItemSlot, Order, OutgoingOrder, RejectReason, ReplayRecord, ServerMsg,
        SlotId, Target, Team, UnitView, Vec2, WorldView,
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
    fn death_prophet_spirit_siphon_resumes_damage_after_self_cyclone() {
        let mut m = Match::duel(HeroId::DEATH_PROPHET, HeroId::AXE);
        m.learn(0, AbilityId::SPIRIT_SIPHON);
        let eul = m.give(1, ItemId::CYCLONE);
        m.cast(0, AbilityId::SPIRIT_SIPHON, m.target(0, 1));
        m.wait(24);
        assert!(
            m.events[1].iter().any(|event| matches!(
                event,
                EventKind::Damaged {
                    inflictor: Some(Inflictor::Ability(AbilityId::SPIRIT_SIPHON)),
                    ..
                }
            )),
            "Spirit Siphon damaged Axe before Cyclone"
        );
        m.use_item(1, eul, m.target(1, 1));
        m.wait(76);
        m.events[1].clear();
        m.wait(16);
        assert!(
            m.events[1].iter().any(|event| matches!(
                event,
                EventKind::Damaged {
                    inflictor: Some(Inflictor::Ability(AbilityId::SPIRIT_SIPHON)),
                    ..
                }
            )),
            "an in-range Spirit Siphon must resume damage after the target lands"
        );
    }

    #[test]
    #[rustfmt::skip]
    fn dark_willow_terrorize_already_in_flight_survives_caster_death() {
        let mut m = Match::duel(HeroId::DARK_WILLOW, HeroId::AXE);
        m.cheat(0, Cheat::Levels { count: 5 });
        m.learn(0, AbilityId::TERRORIZE);
        m.teleport(1, ARENA + Vec2::from_ints(750, 0));
        let position = m.hero(1).pos;
        m.cast(0, AbilityId::TERRORIZE, Target::Pos(position));
        for _ in 0..38 {
            if m.hero(0).abilities[usize::from(m.slot(0, AbilityId::TERRORIZE).0)].cooldown_left > 0 {
                break;
            }
            m.wait(1);
        }
        assert!(
            m.hero(0).abilities[usize::from(m.slot(0, AbilityId::TERRORIZE).0)].cooldown_left > 0,
            "Terrorize was released"
        );
        assert!(
            !m.has_effect(1, EffectId::DARK_WILLOW_FEAR),
            "wisp is still travelling"
        );
        m.cheat(0, Cheat::Suicide);
        m.wait(40);
        assert!(m.views[0].players[0].respawn_left > 0, "Dark Willow died");
        assert!(
            m.has_effect(1, EffectId::DARK_WILLOW_FEAR),
            "an already released Terrorize wisp must still fear Axe after Willow dies"
        );
    }

    #[test]
    fn caduceus_does_not_damage_a_target_that_disjoints_magic_missile() {
        let mut m = Match::duel(HeroId::VENGEFUL_SPIRIT, HeroId::JUGGERNAUT);
        m.learn(0, AbilityId::MAGIC_MISSILE);
        m.teleport(1, ARENA + Vec2::from_ints(500, 0));
        m.give(0, ItemId::CADUCEUS);
        let manta = m.give(1, ItemId::MANTA);
        m.cast(0, AbilityId::MAGIC_MISSILE, m.target(0, 1));
        for _ in 0..25 {
            if m.views[0].projectiles.iter().any(|projectile| {
                projectile.inflictor == Some(Inflictor::Ability(AbilityId::MAGIC_MISSILE))
            }) {
                break;
            }
            m.wait(1);
        }
        assert!(
            m.views[0].projectiles.iter().any(|projectile| {
                projectile.inflictor == Some(Inflictor::Ability(AbilityId::MAGIC_MISSILE))
            }),
            "Magic Missile was in flight before Manta"
        );
        m.use_item(1, manta, Target::None);
        m.wait(30);
        let missile_hits = m.events[1]
            .iter()
            .filter(|event| {
                matches!(
                    event,
                    EventKind::Damaged {
                        inflictor: Some(Inflictor::Ability(AbilityId::MAGIC_MISSILE)),
                        ..
                    }
                )
            })
            .count();
        assert_eq!(
            missile_hits, 0,
            "Manta successfully disjointed Magic Missile"
        );
        let proc_damage: i32 = m.events[1]
            .iter()
            .filter_map(|event| match event {
                EventKind::Damaged {
                    inflictor: Some(Inflictor::Item(ItemId::CADUCEUS)),
                    amount,
                    ..
                } => Some(*amount),
                _ => None,
            })
            .sum();
        assert_eq!(
            proc_damage, 0,
            "Caduceus must wait for a successful spell impact"
        );
    }

    #[test]
    fn doom_lvl_pain_still_detonates_after_doom_dies() {
        let mut m = Match::duel(HeroId::DOOM_BRINGER, HeroId::AXE);
        m.teleport(1, ARENA + Vec2::from_ints(90, 0));
        m.order(
            0,
            Order::Attack {
                target: m.target(0, 1),
            },
        );
        for _ in 0..26 {
            if m.has_effect(1, EffectId::LVL_PAIN_DEBUFF) {
                break;
            }
            m.wait(1);
        }
        assert!(
            m.has_effect(1, EffectId::LVL_PAIN_DEBUFF),
            "Doom applied Lvl? Pain by attacking"
        );
        let _ = m.game.take_records();
        m.cheat(0, Cheat::Suicide);
        m.wait(100);
        let detonation = m.game.take_records().into_iter().any(|record| {
            matches!(record, ReplayRecord::Msg(ServerMsg::Events { events, .. })
            if events.iter().any(|event| matches!(event,
                EventKind::Damaged {
                    inflictor: Some(Inflictor::Ability(AbilityId::LVL_PAIN)), ..
                }
            )))
        });
        assert!(
            detonation,
            "Lvl? Pain must detonate on the living cursed Axe after Doom dies"
        );
    }

    #[test]
    fn crippling_crossbow_slow_fades_before_the_debuff_expires() {
        let mut m = Match::duel(HeroId::AXE, HeroId::SVEN);
        let crossbow = m.equip_neutral(0, "item_crippling_crossbow", 2);
        let inflictor = Some(Inflictor::Item(crossbow));
        let has_hobble = |m: &Match| {
            m.hero(1)
                .effects
                .iter()
                .any(|effect| effect.inflictor == inflictor)
        };
        let normal = m.hero(1).move_speed;
        m.use_item(0, ItemSlot::NEUTRAL, m.target(0, 1));
        m.wait(12);
        assert!(has_hobble(&m), "Hobble landed on Sven");
        let early = m.hero(1).move_speed;
        assert!(early < normal, "Hobble slowed Sven");
        m.wait(65);
        assert!(has_hobble(&m), "Hobble remains active after 65 ticks");
        let later = m.hero(1).move_speed;
        assert!(
            later > early,
            "Hobble's slow must fade while the debuff holds; early={early:?}, later={later:?}"
        );
    }

    #[test]
    fn crellas_crozier_accumulates_movement_speed_stolen_from_sven() {
        let mut m = Match::duel(HeroId::AXE, HeroId::SVEN);
        let crozier = item_by_key("item_crellas_crozier").expect("Crozier ID");
        let slot = m.give(0, crozier);
        let normal = m.hero(0).move_speed;
        assert_eq!(
            normal,
            bota_proto::Fixed::from_int(315),
            "setup: Axe's base speed"
        );
        m.use_item(0, slot, Target::None);
        m.wait(5);
        let first = m.hero(0).move_speed;
        // movespeed_steal_pct 6 of the 315 base speed per stack.
        assert!(
            (first - bota_proto::Fixed::from_ratio(3339, 10)).abs()
                < bota_proto::Fixed::from_ratio(1, 1000),
            "first pulse transfers 6% movement speed from Sven: {first:?}"
        );
        m.wait(30);
        let second = m.hero(0).move_speed;
        assert!(
            (second - bota_proto::Fixed::from_ratio(3528, 10)).abs()
                < bota_proto::Fixed::from_ratio(1, 1000),
            "the second movement steal must stack on the caster; first={first:?}, second={second:?}"
        );
    }

    #[test]
    fn crimson_guard_block_tracks_the_casters_max_health_after_activation() {
        let opening_hit = |gain_health| {
            let mut m = Match::new(
                &[HeroId::LINA, HeroId::AXE, HeroId::SVEN],
                &[Team::Radiant, Team::Radiant, Team::Dire],
            );
            m.teleport(2, m.hero(1).pos + Vec2::from_ints(0, 75));
            let crimson = item_by_key("item_crimson_guard").expect("Crimson Guard ID");
            let guard = m.give(0, crimson);
            m.give(2, ItemId::RAPIER);
            m.use_item(0, guard, Target::None);
            m.wait(2);
            assert!(
                m.hero(1)
                    .effects
                    .iter()
                    .any(|e| e.inflictor == Some(Inflictor::Item(crimson))),
                "Axe received Guard"
            );
            let before = m.hero(0).max_hp;
            if gain_health {
                m.give(0, ItemId::HEART);
                assert!(
                    m.hero(0).max_hp > before,
                    "Heart increased Lina's max health"
                );
            } else {
                m.wait(1);
            }
            let axe = m.hero(1).id;
            let sven = m.handle(1, m.game.hero_of(2).expect("Sven"));
            m.events[1].clear();
            m.order(
                2,
                Order::Attack {
                    target: m.target(2, 1),
                },
            );
            m.wait(70);
            m.events[1]
                .iter()
                .find_map(|event| match event {
                    EventKind::Damaged {
                        source: Some(source),
                        target,
                        amount,
                        kind: DamageKind::Physical,
                        ..
                    } if *source == sven && *target == axe => Some(*amount),
                    _ => None,
                })
                .unwrap_or_else(|| {
                    panic!(
                        "Sven's Rapier attack dealt damage to Axe; events={:?}",
                        m.events[1]
                    )
                })
        };
        let baseline = opening_hit(false);
        let heart = opening_hit(true);
        assert!(
            heart < baseline,
            "Guard must block more damage after its caster gains max health; without Heart={baseline}, with Heart={heart}"
        );
    }
}

mod shard_04 {
    use super::common;

    use bota_core::rules;
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, HeroId, Order, OutgoingOrder,
        RejectReason, ServerMsg, Target, Team, UnitKind, UnitView, Vec2, WorldView,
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
    fn enigma_malefice_shard_summons_an_eidolon_when_afflicted_hero_dies() {
        let mut game = Match::new(&[HeroId::ENIGMA, HeroId::AXE], false);
        let malefice = game.learn(0, AbilityId::MALEFICE);
        game.cheat(0, Cheat::ToggleUpgrade { scepter: false });
        game.cast(0, malefice, game.target(0, 1));
        let summons = |game: &Match| {
            game.views[0]
                .units
                .iter()
                .filter(|unit| {
                    unit.kind == UnitKind::Summon && unit.team == Team::Radiant && unit.hp > 0
                })
                .count()
        };
        assert!(
            game.wait_for(SECOND, |game| summons(game) > 0),
            "setup: Shard spawned the first Eidolon"
        );
        assert!(
            has_effect(game.hero(1), EffectId::ENIGMA_MALEFICE),
            "setup: the target is still afflicted by Malefice"
        );
        let before = summons(&game);
        game.cheat(
            0,
            Cheat::Destroy {
                target: game.target(0, 1),
            },
        );
        game.advance(2);
        let after = summons(&game);
        assert_eq!(
            after,
            before + 1,
            "Shard Malefice should spawn one additional Eidolon on victim death"
        );
    }
}

mod shard_05 {
    use super::common;

    use bota_core::{item_by_key, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, Fixed, HeroId, ItemId,
        ItemSlot, Order, OutgoingOrder, RejectReason, ServerMsg, SlotId, StatusFlags, Target, Team,
        UnitView, Vec2, WorldView,
    };
    use bota_server::{
        game::{ItemStack, NeutralSlot, OrderDelay, wire_id},
        local::LocalMatch,
    };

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

        fn equip_enchantment(&mut self, seat: usize, key: &str, level: u8, tier: u8) {
            let hero = self.game.hero_of(seat).expect("seat has a hero");
            let owner = SlotId(u8::try_from(seat).unwrap());
            let tick = self.game.tick();
            let artifact = ItemStack::granted(item("item_enchanters_bauble"), owner, tick, 0);
            let mut enchantment = ItemStack::granted(item(key), owner, tick, 0);
            enchantment.level = level;
            self.game
                .world_mut()
                .inventory
                .get_mut(hero)
                .expect("hero inventory")
                .neutral = Some(NeutralSlot {
                artifact,
                enchantment,
                tier,
            });
            self.advance(1);
        }
    }

    fn item(key: &str) -> ItemId {
        item_by_key(key).unwrap_or_else(|| panic!("unknown item {key}"))
    }

    #[test]
    fn mystical_reduces_diffusal_blade_mana_burn() {
        // Build 6997 Mystical's tooltip names both mana cost and mana loss reduction.
        // The first Enchanter's Bauble amplifies that 15% by 10%, to 16.5%.
        let mut game = Match::new(&[
            (Team::Radiant, HeroId::SVEN),
            (Team::Dire, HeroId::GYROCOPTER),
        ]);
        game.place(0, ARENA);
        game.place(1, ARENA + Vec2::from_ints(100, 0));
        game.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
        game.equip_enchantment(1, "item_enhancement_mystical", 3, 3);
        game.give(0, "item_diffusal_blade");
        game.cheat(1, Cheat::Refresh);
        let before = game.hero(1).mana;
        assert_eq!(before, game.hero(1).max_mana, "setup: full target mana");
        let victim = game.handle(0, 1);
        let source_for_victim = game.handle(1, 0);
        let victim_for_self = game.handle(1, 1);
        game.order(
            0,
            Order::Attack {
                target: Target::Unit(victim),
            },
        );
        let victim_entity = game.game.hero_of(1).expect("Gyrocopter");
        let mana_exact = |game: &Match| {
            game.game
                .world()
                .mana
                .get(victim_entity)
                .expect("mana pool")
                .mana
        };
        let before_exact = mana_exact(&game);
        for _ in 0..45 {
            if game.events[1].iter().any(|event| {
                matches!(event, EventKind::Damaged {
                source: Some(source), target, kind: bota_proto::DamageKind::Physical, ..
            } if *source == source_for_victim && *target == victim_for_self)
            }) {
                // Diffusal feedback_mana_burn 40, less Mystical's 15% raised 10% by the first
                // Bauble to 16.5%. The target is at full mana, so nothing regenerates meanwhile.
                let spent = before_exact - mana_exact(&game);
                assert!(
                    (spent - Fixed::from_ratio(334, 10)).abs() < Fixed::from_ratio(1, 1000),
                    "Mystical with the first Bauble craft must leave 33.4 of 40 mana burn; observed {spent:?}"
                );
                return;
            }
            game.advance(1);
        }
        panic!("setup: Diffusal Blade attack did not land");
    }

    #[test]
    fn jakiro_ice_path_releases_late_arrivals_when_the_path_expires() {
        let mut game = Match::new(&[(Team::Radiant, HeroId::JAKIRO), (Team::Dire, HeroId::AXE)]);
        game.place(0, Vec2::from_ints(8000, 5000));
        game.place(1, Vec2::from_ints(11300, 11000));
        game.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
        let slot = game.ability_slot(0, AbilityId::ICE_PATH);
        game.cheat(0, Cheat::LearnAbility { slot: slot.0 });

        let caster_pos = game.hero(0).pos;
        game.cast(
            0,
            AbilityId::ICE_PATH,
            Target::Pos(caster_pos + Vec2::from_ints(800, 0)),
        );
        for _ in 0..65 {
            if !game.game.world().jakiro.ice_paths.is_empty() {
                break;
            }
            game.advance(1);
        }
        let path = game
            .game
            .world()
            .jakiro
            .ice_paths
            .first()
            .expect("Jakiro formed Ice Path");
        assert_eq!(path.remaining_ticks, 90, "rank-one path lasts 3 seconds");
        let enter_at = bota_core::point_along(path.start, path.end, Fixed::from_int(240));
        let ticks_until_enter = u32::from(path.delay_ticks + path.remaining_ticks - 15);
        game.advance(ticks_until_enter);
        assert!(
            game.game.world().jakiro.ice_paths[0].hit.is_empty(),
            "setup: Axe has not touched the path"
        );
        game.place(1, enter_at);
        game.advance(2);
        assert!(
            game.hero(1)
                .effects
                .iter()
                .any(|effect| effect.id == EffectId::ICE_PATH_STUN),
            "setup: Axe entered the path before it expired and got stunned"
        );
        game.advance(14);
        assert!(
            game.game.world().jakiro.ice_paths.is_empty(),
            "Ice Path expired"
        );
        assert!(
            game.hero(1)
                .effects
                .iter()
                .all(|effect| effect.id != EffectId::ICE_PATH_STUN),
            "Ice Path's stun must end when the path expires, even on a late-arriving Axe"
        );
    }

    #[test]
    fn hoodwink_decoy_does_not_counter_trigger_on_shivas_guard_area_damage() {
        let mut game = Match::new(&[
            (Team::Radiant, HeroId::HOODWINK),
            (Team::Dire, HeroId::LINA),
        ]);
        game.place(0, ARENA);
        game.place(1, ARENA + Vec2::from_ints(450, 0));
        game.level_and_max(0);
        game.give(0, "item_ultimate_scepter");
        let halberd = game.give(0, "item_heavens_halberd");
        let shivas = game.give(1, "item_shivas_guard");
        game.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
        let lina = game.handle(0, 1);
        game.use_item(0, halberd, Target::Unit(lina));
        assert_ne!(
            game.hero(1).statuses.bits & StatusFlags::DISARMED,
            0,
            "setup: Lina cannot attack the Decoy"
        );
        game.cast(0, AbilityId::HOODWINK_DECOY, Target::None);
        game.advance(20);
        let illusion = game
            .game
            .world()
            .hoodwink
            .decoys
            .first()
            .expect("Scepter spawned a Decoy")
            .illusion;
        let raw_id = wire_id(illusion);
        let projected_id = game.game.handle_of(0, illusion).expect("own Decoy in view");
        let health_before = game.views[0].unit(projected_id).expect("Decoy snapshot").hp;
        game.use_item(1, shivas, Target::None);
        let shivas_id = item("item_shivas_guard");
        for _ in 0..55 {
            let step = game.game.step_with_facts(&[&[], &[]]).expect("match ticks");
            if let Some(damage) = step.events.iter().find_map(|event| match event.kind() {
                EventKind::Damaged {
                    target,
                    inflictor: Some(bota_proto::Inflictor::Item(id)),
                    amount,
                    ..
                } if target == raw_id && id == shivas_id && amount > 0 => Some(amount),
                _ => None,
            }) {
                assert!(
                    damage < health_before,
                    "setup: Shiva's Guard damage must be nonlethal"
                );
                assert!(
                    game.game.world().alive(illusion),
                    "Shiva's Guard area damage should leave the Decoy alive without triggering counter-Bushwhack"
                );
                return;
            }
        }
        panic!("setup: Shiva's Guard did not damage the Decoy");
    }

    #[test]
    fn juggernaut_healing_ward_adds_percentage_health_regeneration_to_allied_heroes() {
        let mut game = Match::new(&[
            (Team::Radiant, HeroId::JUGGERNAUT),
            (Team::Radiant, HeroId::SVEN),
            (Team::Dire, HeroId::AXE),
        ]);
        game.place(0, ARENA);
        game.place(1, ARENA + Vec2::from_ints(220, 0));
        game.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
        let slot = game.ability_slot(0, AbilityId::HEALING_WARD);
        game.cheat(0, Cheat::LearnAbility { slot: slot.0 });
        let ally_pos = game.hero(1).pos;
        let regen_before = game.hero(1).hp_regen;
        let ward_regen = Fixed::from_ratio(game.hero(1).max_hp * 2, 100);

        game.cast(0, AbilityId::HEALING_WARD, Target::Pos(ally_pos));
        game.advance(20);
        let ally = game.hero(1);
        assert!(
            ally.effects
                .iter()
                .any(|effect| effect.id == EffectId::HEALING_WARD_HEAL),
            "the cast Healing Ward has applied its aura to allied Sven"
        );
        let gained = ally.hp_regen - regen_before;
        assert!(
            (gained - ward_regen).abs() < Fixed::from_ratio(1, 1000),
            "Healing Ward must grant 2% of Sven's maximum health as regeneration per second: expected {ward_regen:?}, got {gained:?}"
        );
    }
}

mod shard_08 {
    use super::common;

    use bota_core::{DOTA_ID, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, HeroId, Order, OutgoingOrder,
        RejectReason, ServerMsg, Target, Team, UnitView, Vec2, WorldView,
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

        fn effect(&self, seat: usize, effect: EffectId) -> bool {
            self.hero(seat)
                .effects
                .iter()
                .any(|entry| entry.id == effect)
        }
    }

    #[test]
    fn naga_song_of_the_siren_keeps_in_range_enemies_asleep_during_aura_linger() {
        let mut scenario = Match::new(
            &[
                (Team::Radiant, HeroId::NAGA_SIREN),
                (Team::Dire, HeroId::AXE),
            ],
            true,
        );
        scenario.level(0);
        scenario.place(0, ARENA);
        scenario.place(1, ARENA + Vec2::from_ints(320, 0));
        scenario.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 1);
        scenario.cast(0, AbilityId::SONG_OF_THE_SIREN, Target::None);
        scenario.advance(40);
        assert!(scenario.effect(0, EffectId::SONG_OF_THE_SIREN_AURA));
        assert!(scenario.effect(1, EffectId::SONG_OF_THE_SIREN));
        for _ in 0..240 {
            if !scenario.effect(0, EffectId::SONG_OF_THE_SIREN_AURA) {
                break;
            }
            scenario.advance(1);
        }
        assert!(
            !scenario.effect(0, EffectId::SONG_OF_THE_SIREN_AURA),
            "setup: Song ended naturally"
        );
        assert!(
            scenario.effect(1, EffectId::SONG_OF_THE_SIREN),
            "Axe must remain asleep when the Song aura ends and its 0.4-second linger begins"
        );
        scenario.advance(12);
        assert!(
            !scenario.effect(1, EffectId::SONG_OF_THE_SIREN),
            "the sleep linger must expire"
        );
    }

    #[test]
    fn muerta_supernatural_loses_half_its_stacks_on_death() {
        let mut scenario = Match::new(
            &[
                (Team::Radiant, HeroId::MUERTA),
                (Team::Dire, HeroId::AXE),
                (Team::Dire, HeroId::SVEN),
            ],
            true,
        );
        scenario.place(0, ARENA);
        scenario.place(1, ARENA + Vec2::from_ints(225, 0));
        scenario.place(2, ARENA + Vec2::from_ints(325, 0));
        scenario.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 1);
        scenario.cheat(1, Cheat::Suicide);
        scenario.cheat(2, Cheat::Suicide);
        let stacks = |scenario: &Match| {
            scenario
                .hero(0)
                .effects
                .iter()
                .find(|effect| effect.id == EffectId::SUPERNATURAL_STACKS)
                .and_then(|effect| effect.stacks)
        };
        assert_eq!(
            stacks(&scenario),
            Some(2),
            "setup: two nearby hostile hero deaths granted stacks"
        );
        scenario.cheat(0, Cheat::Suicide);
        scenario.cheat(0, Cheat::Respawn);
        assert_eq!(
            stacks(&scenario),
            Some(1),
            "Muerta must lose half of her Supernatural stacks on death"
        );
    }
}

mod shard_09 {
    use super::common;

    use bota_core::rules;
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, DamageKind, EffectId, EntityId, EventKind, HeroId, Order,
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
    fn oracle_false_promise_settles_damage_after_astral_imprisonment_ends() {
        let mut game = Match::new(&[
            (Team::Radiant, HeroId::ORACLE),
            (Team::Radiant, HeroId::OBSIDIAN_DESTROYER),
        ]);
        for seat in 0..2 {
            game.cheat(seat, Cheat::Levels { count: 12 });
            game.cheat(seat, Cheat::MaxAbilities);
            game.cheat(seat, Cheat::Refresh);
        }
        game.cast(0, None, AbilityId::FALSE_PROMISE, game.target(0, 1));
        game.advance(15);
        let hp = game.hero(1).hp;
        game.cheat(
            1,
            Cheat::Damage {
                target: Target::None,
                amount: 300,
                kind: DamageKind::Pure,
            },
        );
        assert_eq!(
            game.hero(1).hp,
            hp,
            "fixture: False Promise holds the incoming damage"
        );
        let promise_left = game
            .effect_left(1, EffectId::ORACLE_FALSE_PROMISE)
            .expect("active Promise");
        game.advance(promise_left - 28);
        game.cast(1, None, AbilityId::ASTRAL_IMPRISONMENT, game.target(1, 1));
        game.advance(32);
        assert!(
            game.effect_left(1, EffectId::ORACLE_FALSE_PROMISE)
                .is_none(),
            "fixture: Promise elapsed"
        );
        let prison_left = game
            .effect_left(1, EffectId::ASTRAL_IMPRISONMENT_PRISON)
            .expect("fixture: Astral is active at Promise expiry");
        let hp_while_banished = game.hero(1).hp;
        game.advance(prison_left + 3);
        let hp_after_release = game.hero(1).hp;

        assert!(
            hp_while_banished == hp && hp_after_release <= hp - 100,
            "False Promise must defer its damage until Astral ends: before={hp}, banished={hp_while_banished}, released={hp_after_release}"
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

    #[test]
    fn pugna_scepter_life_drain_keeps_both_enemy_links_active() {
        let mut game = Match::new(
            &[
                (Team::Radiant, HeroId::PUGNA),
                (Team::Dire, HeroId::AXE),
                (Team::Dire, HeroId::SVEN),
            ],
            false,
        );
        game.place(1, ARENA + Vec2::from_ints(310, 0));
        game.place(2, ARENA + Vec2::from_ints(310, 150));
        game.give(0, "item_ultimate_scepter");
        let drain = AbilityId::LIFE_DRAIN;
        let slot = game.learn(0, drain);
        game.cast(0, slot, game.target(0, 1));
        assert!(game.wait_for(SECOND, |game| damage_count(game, 1, drain) > 0));
        let first_target_before_recast = damage_count(&game, 1, drain);

        game.cast(0, slot, game.target(0, 2));
        game.advance(SECOND);
        let first = damage_count(&game, 1, drain) - first_target_before_recast;
        let second = damage_count(&game, 2, drain);
        assert!(
            second >= 2,
            "setup: the Scepter recast hit Sven {second} times"
        );
        assert!(
            first >= 2 && has_effect(game.hero(1), EffectId::PUGNA_LIFE_DRAIN),
            "Axe should keep taking Life Drain ticks after the Scepter recast on Sven: Axe={first}, Sven={second}"
        );
    }

    #[test]
    fn phase_boots_increase_melee_turn_rate_while_active() {
        let measure = |active: bool| {
            let mut game = Match::new(
                &[(Team::Radiant, HeroId::PUDGE), (Team::Dire, HeroId::AXE)],
                false,
            );
            game.place(1, ARENA + Vec2::from_ints(1600, 400));
            let phase = game.give(0, "item_phase_boots");
            game.order(
                0,
                Order::Move {
                    target: Target::Pos(ARENA + Vec2::from_ints(600, 0)),
                },
            );
            game.advance(SECOND / 2);
            game.order(
                0,
                Order::Move {
                    target: Target::None,
                },
            );
            if active {
                game.use_item(0, phase, Target::None);
                assert!(
                    has_effect(game.hero(0), EffectId::PHASED),
                    "setup: Phase Boots are active"
                );
            } else {
                game.advance(1);
            }
            let old = game.hero(0).facing;
            let destination = game.hero(0).pos + Vec2::from_ints(-600, 0);
            game.order(
                0,
                Order::Move {
                    target: Target::Pos(destination),
                },
            );
            game.advance(2);
            bota_core::facing_gap(game.hero(0).facing, old)
        };
        let normal = measure(false);
        let active = measure(true);
        assert!(
            normal > 0 && normal < 32_768,
            "setup: Pudge is mid-turn: {normal}"
        );
        assert!(
            active > normal,
            "melee Phase should turn Pudge faster: normal={normal}, phased={active} (brads)"
        );
    }

    #[test]
    fn dormant_curio_partisans_brand_preserves_fractional_spell_amplification() {
        use bota_proto::{SlotId, TalentSlot};
        use bota_server::game::{ItemStack, NeutralSlot};

        let mut game = Match::new(
            &[(Team::Radiant, HeroId::BANE), (Team::Dire, HeroId::AXE)],
            false,
        );
        game.place(1, ARENA + Vec2::from_ints(450, 0));
        let caster = game.game.hero_of(0).expect("Bane");
        game.cheat(0, Cheat::Levels { count: 24 });
        game.cheat(0, Cheat::MaxAbilities);
        game.order(
            0,
            Order::LearnTalent {
                talent: TalentSlot(7),
            },
        );
        let slot = game.ability_slot(0, AbilityId::BRAIN_SAP);
        {
            let world = game.game.world_mut();
            let owner = SlotId(0);
            let stack = |key| {
                ItemStack::granted(
                    item_by_key(key).expect("neutral item"),
                    owner,
                    world.tick,
                    0,
                )
            };
            let artifact = stack("item_partisans_brand");
            let enchantment = stack("item_enhancement_vital");
            world.inventory.get_mut(caster).expect("Bane's bag").neutral = Some(NeutralSlot {
                artifact,
                enchantment,
                tier: 2,
            });
            // Result of crafting the Brand after a tier-one Dormant Curio.
            world.neutral_items_rt.curio_boost.push((owner, 30));
        }
        game.advance(1);
        assert_eq!(
            game.hero(0)
                .neutral
                .as_ref()
                .map(|neutral| neutral.artifact),
            item_by_key("item_partisans_brand")
        );
        game.cast(0, slot, game.target(0, 1));
        assert!(
            game.wait_for(SECOND, |game| damage_count(game, 1, AbilityId::BRAIN_SAP)
                > 0)
        );
        let axe = game.hero(1).id;
        let damage = game.events[1]
            .iter()
            .find_map(|event| match event {
                EventKind::Damaged {
                    target,
                    inflictor: Some(Inflictor::Ability(AbilityId::BRAIN_SAP)),
                    amount,
                    ..
                } if *target == axe => Some(*amount),
                _ => None,
            })
            .expect("Brain Sap damage event");
        // Brain Sap's 575 pure damage reaches 627.325 at 9.1% amp, reported as 628.
        // At 9%, 626.75 would report as 627.
        assert_eq!(
            damage, 628,
            "Dormant Curio should raise Partisan's Brand to 9.1% on talented Brain Sap"
        );
    }

    #[test]
    #[rustfmt::skip]
    fn lotus_orb_reflects_life_drain_as_a_sustained_link() {
        let mut game = Match::new(
            &[(Team::Radiant, HeroId::PUGNA), (Team::Dire, HeroId::AXE)],
            false,
        );
        game.place(1, ARENA + Vec2::from_ints(330, 0));
        let lotus = game.give(1, "item_lotus_orb");
        let drain = game.learn(0, AbilityId::LIFE_DRAIN);
        game.use_item(1, lotus, game.target(1, 1));
        game.cast(0, drain, game.target(0, 1));
        let reflected_by = game.game.hero_of(1).expect("Axe");
        let named_axe = game
            .game
            .handle_of(0, reflected_by)
            .expect("Pugna sees Axe");
        game.advance(SECOND);
        let initial = damage_count(&game, 1, AbilityId::LIFE_DRAIN);
        assert!(
            initial >= 2,
            "setup: the original Life Drain is ticking on Axe"
        );
        let before_stop = damage_count(&game, 0, AbilityId::LIFE_DRAIN);
        game.order(
            0,
            Order::Move {
                target: Target::None,
            },
        );
        game.advance(SECOND / 2);
        let reflected =
            game.hero(0).effects.iter().any(|effect| {
                effect.id == EffectId::PUGNA_LIFE_DRAIN && effect.caster == Some(named_axe)
            });
        let extra_ticks = damage_count(&game, 0, AbilityId::LIFE_DRAIN) - before_stop;
        assert!(
            reflected && extra_ticks >= 1,
            "Lotus Life Drain should keep ticking after Pugna stops the original: link={reflected}, additional damage ticks={extra_ticks}"
        );
    }
}

mod shard_11 {
    use super::common;

    use bota_core::{
        DOTA_ID, NeutralAbility, NeutralKind, WATER_BUBBLE_EFFECT, item_by_key, rules,
    };
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, HeroId, ItemId, ItemSlot,
        Order, OutgoingOrder, RejectReason, RulePreset, ServerMsg, SlotId, Target, Team, UnitView,
        Vec2, WorldView,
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
            (raw, handle)
        }
    }

    // =============================================================================
    // Cross-System, Client-Server Legality, and Systemic Water-Check Parity
    // =============================================================================

    #[test]
    fn water_bubble_still_heals_allies_when_dispelled_early() {
        let mut battle = Match::new(
            &[
                (Team::Radiant, HeroId::AXE),
                (Team::Dire, HeroId::SHADOW_DEMON),
            ],
            true,
            false,
        );
        battle.place(&[(0, 0), (400, 0)]);
        battle.level_up(1, 5);
        battle.learn(1, AbilityId::DEMONIC_PURGE);

        let (_raw, frog) = battle.dominate_neutral(
            0,
            NeutralKind::GrownFrogMage,
            ARENA + Vec2::from_ints(120, 0),
            false,
        );
        let unit = battle.view(0).unit(frog).expect("dominated Marshmage");
        let bubble_slot = Match::slot(unit, NeutralAbility::WaterBubbleMedium.entry().def.id);

        // Lower Axe's HP so the Water Bubble burst heal is clearly observable.
        battle.cheat(
            0,
            Cheat::SetPools {
                health: 40,
                mana: 100,
            },
        );
        let axe_handle = battle.handle(0, 0);
        battle.order(
            0,
            Some(frog),
            Order::Cast {
                slot: bubble_slot,
                target: Target::Unit(axe_handle),
            },
        );
        battle.advance(15);
        assert!(
            battle
                .hero(0)
                .effects
                .iter()
                .any(|e| e.id == WATER_BUBBLE_EFFECT),
            "setup: Axe is wearing Water Bubble"
        );

        let hp_before_dispel = battle.hero(0).hp;
        let axe_for_sd = battle.handle(1, 0);
        battle.cast(1, AbilityId::DEMONIC_PURGE, Target::Unit(axe_for_sd));
        battle.advance(18);

        assert!(
            !battle
                .hero(0)
                .effects
                .iter()
                .any(|e| e.id == WATER_BUBBLE_EFFECT),
            "setup: Demonic Purge dispelled Water Bubble"
        );
        // Water Bubble Medium absorbs 150 and heals 50% (75 HP) unconditionally on modifier destroy.
        let hp_after_dispel = battle.hero(0).hp;
        assert!(
            hp_after_dispel >= hp_before_dispel + 50,
            "dispelling Water Bubble early must still trigger its burst heal (before={hp_before_dispel}, after={hp_after_dispel})"
        );
    }

    #[test]
    fn rubick_telekinesis_still_lands_and_stuns_when_shortened_by_status_resistance() {
        let mut battle = Match::new(
            &[
                (Team::Radiant, HeroId::RUBICK),
                (Team::Dire, HeroId::AXE),
                (Team::Dire, HeroId::PUDGE),
            ],
            true,
            false,
        );
        battle.place(&[(0, 0), (300, 0), (380, 0)]);
        battle.learn(0, AbilityId::TELEKINESIS);
        // Give Axe Sange and Yasha (status resistance) so Telekinesis lift ends earlier than base duration.
        battle.give_key(1, "item_sange_and_yasha");
        battle.advance(2);

        let axe_start = battle.hero(1).pos;
        let axe_handle = battle.handle(0, 1);
        battle.cast(0, AbilityId::TELEKINESIS, Target::Unit(axe_handle));
        battle.advance(6);
        assert!(
            battle
                .hero(1)
                .effects
                .iter()
                .any(|e| e.id == EffectId::TELEKINESIS),
            "setup: Axe is lifted by Telekinesis"
        );

        // Choose a landing point near Pudge (+120 east of Axe).
        let land_pos = axe_start + Vec2::from_ints(120, 0);
        battle.cast(0, AbilityId::TELEKINESIS_LAND, Target::Pos(land_pos));

        // Step tick-by-tick through the shortened lift and observe whether Pudge ever gets AoE-stunned
        // and whether Axe actually moves to the landing spot.
        let mut pudge_stunned = false;
        for _ in 0..80 {
            battle.advance(1);
            if battle
                .hero(2)
                .effects
                .iter()
                .any(|e| e.id == EffectId::TELEKINESIS_STUN)
            {
                pudge_stunned = true;
                break;
            }
        }
        let axe_end = battle.hero(1).pos;
        assert!(
            pudge_stunned && axe_end != axe_start,
            "Status-resisted Telekinesis must still throw Axe and AoE-stun nearby Pudge (pudge_stunned={pudge_stunned}, axe_start={axe_start:?}, axe_end={axe_end:?})"
        );
    }

    #[test]
    fn shadow_demon_disseminate_duration_pauses_during_disruption() {
        let mut battle = Match::new(
            &[
                (Team::Radiant, HeroId::SHADOW_DEMON),
                (Team::Dire, HeroId::AXE),
            ],
            true,
            false,
        );
        battle.place(&[(0, 0), (300, 0)]);
        battle.learn(0, AbilityId::DISRUPTION);
        battle.learn(0, AbilityId::DISSEMINATE);

        let axe_handle = battle.handle(0, 1);
        battle.cast(0, AbilityId::DISSEMINATE, Target::Unit(axe_handle));
        battle.advance(18);
        assert!(
            battle
                .hero(1)
                .effects
                .iter()
                .any(|e| e.id == EffectId::SHADOW_DEMON_DISSEMINATE),
            "setup: Axe has Disseminate"
        );

        // Disrupt Axe for 2.75s (~82 ticks). Disseminate base duration is 6.0s (180 ticks);
        // paused during Disruption it must still be active at 6.5s (195 ticks) after cast.
        let axe_handle = battle.handle(0, 1);
        battle.cast(0, AbilityId::DISRUPTION, Target::Unit(axe_handle));
        battle.advance(195);

        let still_active = battle
            .hero(1)
            .effects
            .iter()
            .any(|e| e.id == EffectId::SHADOW_DEMON_DISSEMINATE);
        assert!(
            still_active,
            "Disseminate duration must pause while the target is hidden by Disruption"
        );
    }

    #[test]
    fn wraith_king_wraith_delay_reduces_respawn_timer_by_wraith_duration() {
        // Compare Wraith King's respawn timer after Wraith Delay expires against a plain hero
        // of the same level dying at the same time: Wraith Delay (4.25s + 0.25s per 6 levels,
        // i.e. 4.5s = 135 ticks at level 10) must reduce the remaining respawn time by its duration.
        let measure_respawn = |hero: HeroId| -> u32 {
            let mut battle = Match::new(
                &[(Team::Radiant, hero), (Team::Dire, HeroId::LINA)],
                true,
                false,
            );
            battle.place(&[(0, 0), (300, 0)]);
            battle.level_up(0, 9); // Level 10 so respawn timer is well above the 4.5s Wraith Delay
            battle.cheat(
                0,
                Cheat::SetPools {
                    health: 1,
                    mana: 100,
                },
            );
            battle.learn(1, AbilityId::LAGUNA_BLADE);
            let victim = battle.handle(1, 0);
            battle.cast(1, AbilityId::LAGUNA_BLADE, Target::Unit(victim));
            // Advance tick-by-tick until the hero actually enters death (respawn_left > 0).
            for _ in 0..180 {
                battle.advance(1);
                let left = battle.view(0).player(SlotId(0)).unwrap().respawn_left;
                if left > 0 {
                    return left;
                }
            }
            panic!("setup: {hero:?} never entered respawn after lethal Laguna Blade");
        };

        let plain_respawn = measure_respawn(HeroId::AXE);
        let wk_respawn = measure_respawn(HeroId::WRAITH_KING);

        // Vampiric Spirit Wraith Delay lasts 4.5s (135 ticks) at level 10 in 7.42a, so WK's remaining
        // respawn after Wraith Delay expires must be ~135 ticks shorter than Axe's at the same level.
        assert!(
            wk_respawn + 90 <= plain_respawn,
            "Wraith Delay must reduce Wraith King's respawn timer by its 4.5s Wraith duration (plain={plain_respawn} ticks, wk_after_wraith={wk_respawn} ticks)"
        );
    }
}

mod shard_12 {
    use super::common;

    use bota_core::{DOTA_ID, item_by_key, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, Fixed, HeroId, Inflictor,
        ItemId, ItemSlot, Order, OutgoingOrder, ServerMsg, StatusFlags, Target, Team, UnitView,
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

    mod sprint {
        use super::*;

        // The frozen fixture predates registry-owned dispel rules.
        mod bota_core {
            pub(super) use ::bota_core::{Dispel, ModFlags, StatDelta};

            pub(super) struct ModifierKind;

            impl ModifierKind {
                pub(super) fn stat_mod(
                    effect: bota_proto::EffectId,
                    dispel: Dispel,
                    delta: StatDelta,
                    flags: ModFlags,
                ) -> ::bota_core::ModifierKind {
                    assert_eq!(flags, ModFlags::NONE);
                    ::bota_core::ModifierKind::Stacks {
                        effect,
                        dispel,
                        stacks: 1,
                        max_stacks: 1,
                        per_stack: delta,
                    }
                }
            }
        }

        #[test]
        fn slardar_guardian_sprint_slow_resistance_fades_after_the_initial_burst() {
            let mut game = Match::new(&[
                (Team::Radiant, HeroId::SLARDAR),
                (Team::Dire, HeroId::SNIPER),
            ]);
            game.level(0);
            game.place(0, ARENA);
            game.place(1, east(250));
            let slardar = game.entity(0);
            let sniper = game.entity(1);
            let slow = bota_core::ModifierKind::stat_mod(
                EffectId::SHRAPNEL_SLOW,
                bota_core::Dispel::Basic,
                bota_core::StatDelta {
                    move_speed_pct: -40,
                    ..bota_core::StatDelta::ZERO
                },
                bota_core::ModFlags::NONE,
            );
            game.game.world_mut().put_modifier(
                slardar,
                bota_server::game::Modifier::new(
                    slow,
                    Some(sniper),
                    Some(Inflictor::Ability(AbilityId::SHRAPNEL)),
                    Some(300),
                ),
            );
            game.cast(0, AbilityId::GUARDIAN_SPRINT, Target::None);
            game.advance(50);
            let unslowed_speed = game.hero(0).move_speed;
            game.advance(40);
            assert!(
                game.effect(0, EffectId::SLARDAR_SPRINT) && game.effect(0, EffectId::SHRAPNEL_SLOW),
                "setup: Sprint overlaps the fixture slow at the first sample"
            );
            let midway = game.hero(0).move_speed;
            game.advance(50);
            assert!(
                game.effect(0, EffectId::SLARDAR_SPRINT) && game.effect(0, EffectId::SHRAPNEL_SLOW),
                "setup: Sprint overlaps the same slow at the second sample"
            );
            let later = game.hero(0).move_speed;

            assert!(
                midway > later && midway < unslowed_speed,
                "Guardian Sprint must decay its slow resistance across the remaining duration, speeds were {unslowed_speed:?}, {midway:?}, {later:?}"
            );
        }
    }

    #[test]
    fn sniper_assassinate_refreshes_after_dagon_kills_a_different_enemy_hero() {
        let mut game = Match::new(&[
            (Team::Radiant, HeroId::SNIPER),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ]);
        game.level(0);
        game.place(0, ARENA);
        game.place(1, east(550));
        game.place(2, east(280));
        let dagon = game.give(0, "item_dagon");
        game.cast(0, AbilityId::ASSASSINATE, game.target(0, 1));
        game.advance(100);
        assert!(
            game.hero(1).hp > 0,
            "setup: the Assassinate target survived"
        );
        assert!(
            game.cooldown(0, AbilityId::ASSASSINATE) > 0,
            "setup: Assassinate is on cooldown"
        );

        game.cheat(
            2,
            Cheat::SetPools {
                health: 10,
                mana: 100,
            },
        );
        let sven = game.handle(0, game.entity(2));
        let sniper = game.hero(0).id;
        game.use_item(0, dagon, game.target(0, 2));
        game.advance(20);
        assert!(
            game.events[0].iter().any(|event| matches!(event,
                EventKind::Died { unit, killer: Some(killer), .. } if *unit == sven && *killer == sniper
            )),
            "setup: Dagon killed Sven and credited Sniper"
        );

        assert_eq!(
            game.cooldown(0, AbilityId::ASSASSINATE),
            0,
            "Sniper's enemy hero kill with Dagon must refresh Assassinate"
        );
    }

    #[test]
    fn skywrath_shield_of_the_scion_keeps_each_arcane_bolt_barrier_on_its_own_timer() {
        let mut game = Match::new(&[
            (Team::Radiant, HeroId::SKYWRATH_MAGE),
            (Team::Dire, HeroId::AXE),
        ]);
        game.level(0);
        game.place(0, ARENA);
        game.place(1, east(250));
        let axe = game.handle(0, game.entity(1));
        let bolt = Inflictor::Ability(AbilityId::ARCANE_BOLT);
        game.cast(0, AbilityId::ARCANE_BOLT, Target::Unit(axe));
        game.advance(65);
        assert_eq!(
            damage_from(&game.events[0], axe, bolt).len(),
            1,
            "setup: first bolt landed"
        );
        let skywrath = game.entity(0);
        let shield = |game: &Match| {
            game.game
                .world()
                .modifiers
                .get(skywrath)
                .expect("modifier list")
                .active()
                .filter_map(|held| match held.kind {
                    bota_core::ModifierKind::Barrier {
                        effect: EffectId::SHIELD_OF_THE_SCION_BARRIER,
                        remaining,
                        ..
                    } => Some(remaining),
                    _ => None,
                })
                .sum::<i32>()
        };
        let one_stack = shield(&game);
        assert!(one_stack > 0, "setup: first bolt granted a barrier");
        game.advance(83);
        game.cheat(0, Cheat::Refresh);
        game.cast(0, AbilityId::ARCANE_BOLT, Target::Unit(axe));
        game.advance(185 + rules::TICKS_PER_SECOND);
        assert_eq!(
            damage_from(&game.events[0], axe, bolt).len(),
            2,
            "setup: second bolt landed"
        );

        assert_eq!(
            shield(&game),
            one_stack,
            "After the first Shield of the Scion barrier expires, only the second barrier should remain"
        );
    }

    #[test]
    fn spirit_breaker_empowering_haste_gains_a_stack_from_abyssal_blade_stun() {
        let mut game = Match::new(&[
            (Team::Radiant, HeroId::SPIRIT_BREAKER),
            (Team::Dire, HeroId::AXE),
        ]);
        game.place(0, ARENA);
        game.place(1, east(105));
        let abyssal = game.give(0, "item_abyssal_blade");

        game.use_item(0, abyssal, game.target(0, 1));
        game.advance(6);
        assert_ne!(
            game.hero(1).statuses.bits & StatusFlags::STUNNED,
            0,
            "setup: Abyssal stunned Axe"
        );

        assert!(
            game.effect(0, EffectId::BULL_RUSH),
            "Spirit Breaker must gain Empowering Haste from a successful Abyssal Blade stun"
        );
    }

    #[test]
    fn snapfire_mortimer_kisses_waits_half_a_second_before_its_first_burn_tick() {
        let mut game = Match::new(&[(Team::Radiant, HeroId::SNAPFIRE), (Team::Dire, HeroId::AXE)]);
        game.level(0);
        game.level(1);
        game.place(0, ARENA);
        game.place(1, east(850));
        let axe = game.handle(0, game.entity(1));
        let kiss = Inflictor::Ability(AbilityId::MORTIMER_KISSES);
        game.cast(0, AbilityId::MORTIMER_KISSES, Target::Pos(game.hero(1).pos));
        for _ in 0..95 {
            if !damage_from(&game.events[0], axe, kiss).is_empty() {
                break;
            }
            game.advance(1);
        }
        let first = damage_from(&game.events[0], axe, kiss);
        assert!(!first.is_empty(), "setup: Mortimer's first glob hit Axe");
        game.order(
            0,
            Order::Move {
                target: Target::None,
            },
        );
        game.advance(10);

        assert_eq!(
            damage_from(&game.events[0], axe, kiss),
            [*first.iter().max().expect("impact amount")],
            "Only the impact should deal damage before 15 ticks elapse after the first glob"
        );
    }

    #[test]
    fn storm_spirit_galvanized_keeps_earned_mana_regen_when_silver_edge_breaks_him() {
        let mut game = Match::new(&[
            (Team::Radiant, HeroId::STORM_SPIRIT),
            (Team::Dire, HeroId::AXE),
        ]);
        game.place(0, ARENA);
        game.place(1, east(110));
        let silver_edge = game.give(1, "item_silver_edge");

        let baseline = game.hero(0).mana_regen;
        game.cheat(0, Cheat::Levels { count: 2 });
        let earned = game.hero(0).mana_regen;
        assert!(
            earned > baseline,
            "setup: Storm gained regeneration by reaching level three"
        );

        game.use_item(1, silver_edge, Target::None);
        game.advance(14);
        game.order(
            1,
            Order::Attack {
                target: game.target(1, 0),
            },
        );
        for _ in 0..30 {
            if game.effect(0, EffectId::BROKEN) {
                break;
            }
            game.advance(1);
        }
        assert!(
            game.effect(0, EffectId::BROKEN),
            "setup: Silver Edge applied Break"
        );

        assert_eq!(
            game.hero(0).mana_regen,
            earned,
            "Galvanized must retain earned mana regeneration during Break"
        );
    }

    #[test]
    fn storm_spirit_galvanized_adds_exactly_point_three_five_mana_regen_for_one_kill() {
        let mut game = Match::new(&[
            (Team::Radiant, HeroId::STORM_SPIRIT),
            (Team::Dire, HeroId::AXE),
        ]);
        game.place(0, ARENA);
        game.place(1, east(250));
        let dagon = game.give(0, "item_dagon");
        game.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 1);
        game.cheat(
            1,
            Cheat::SetPools {
                health: 10,
                mana: 100,
            },
        );
        let old_level = game.hero(0).level;
        let baseline = game.hero(0).mana_regen;
        let storm = game.handle(0, game.entity(0));
        let axe = game.handle(0, game.entity(1));

        game.use_item(0, dagon, Target::Unit(axe));
        game.advance(12);
        assert!(
            game.events[0].iter().any(|event| matches!(event,
                EventKind::Died { unit, killer: Some(killer), .. } if *unit == axe && *killer == storm
            )),
            "setup: Dagon credited Storm with Axe's death"
        );
        assert_eq!(
            game.hero(0).level,
            old_level,
            "setup: Storm did not change level"
        );

        let delta = game.hero(0).mana_regen - baseline;
        let expected = Fixed::from_ratio(35, 100);
        assert!(
            (delta - expected).abs() < Fixed::from_ratio(1, 1000),
            "One Galvanized kill charge must add 0.35 mana per second including the permanent increment, got {delta:?}"
        );
    }
}

mod shard_13 {
    use super::common;

    use bota_core::{DOTA_ID, item_by_key, rules};
    use bota_proto::{
        Cheat, EntityId, EventKind, HeroId, ItemSlot, Order, OutgoingOrder, RejectReason,
        ServerMsg, StatusFlags, Target, Team, UnitView, Vec2, WorldView,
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

    #[test]
    #[rustfmt::skip]
    fn skypiercer_riposte_stops_accelerating_next_to_an_invisible_clinkz() {
        let mut scenario = Match::start(&[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::CLINKZ)]);
        scenario.place(0, ARENA);
        scenario.place(1, ARENA + Vec2::from_ints(250, 0));
        let disarm = scenario.give(0, "item_skypiercer");
        let shadow_blade = scenario.give(1, "item_invis_sword");
        let Target::Unit(clinkz_id) = scenario.target(0, 1) else {
            unreachable!()
        };
        scenario.order(
            0,
            Order::Use {
                slot: disarm,
                target: Target::Unit(clinkz_id),
            },
        );
        let cooldown = |scenario: &Match| {
            let sven = scenario.game.hero_of(0).expect("Sven");
            scenario
                .game
                .world()
                .inventory
                .get(sven)
                .expect("Sven inventory")
                .slots[usize::from(disarm.0)]
            .expect("Skypiercer")
            .cooldown
        };
        scenario.advance(12);
        let start = cooldown(&scenario);
        assert!(
            start > 100,
            "Skypiercer must be on cooldown after Disarm: {start}"
        );
        scenario.advance(16);
        let visible_delta = start - cooldown(&scenario);
        // buff_cooldown_acceleration_pct 125: the cooldown runs 2.25 times as fast.
        assert_eq!(visible_delta, 36, "visible Clinkz must activate Riposte");

        scenario.order(
            1,
            Order::Use {
                slot: shadow_blade,
                target: Target::None,
            },
        );
        scenario.advance(16);
        assert_ne!(scenario.hero(1).statuses.bits & StatusFlags::INVISIBLE, 0);
        assert!(
            scenario.views[0].unit(clinkz_id).is_none(),
            "Clinkz must be undetected"
        );
        let start = cooldown(&scenario);
        scenario.advance(32);
        let invisible_delta = start - cooldown(&scenario);
        assert_eq!(
            invisible_delta, 32,
            "Riposte must tick at normal speed with only undetected Clinkz nearby (visible 16 ticks reduced cooldown by {visible_delta})"
        );
    }

    #[test]
    #[rustfmt::skip]
    fn skypiercer_can_disarm_again_after_its_accelerated_cooldown() {
        let mut scenario = Match::start(&[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)]);
        scenario.place(0, ARENA);
        scenario.place(1, ARENA + Vec2::from_ints(250, 0));
        let slot = scenario.give(0, "item_skypiercer");
        let target = scenario.target(0, 1);
        scenario.order(0, Order::Use { slot, target });
        scenario.advance(12);
        assert_ne!(
            scenario.hero(1).statuses.bits & StatusFlags::DISARMED,
            0,
            "first Disarm landed"
        );
        // 15 seconds at 225% speed is under seven seconds, well before the nominal wait.
        scenario.advance(7 * rules::TICKS_PER_SECOND);
        let shown = scenario.hero(0).items[usize::from(slot.0)]
            .expect("Skypiercer")
            .cooldown_left;
        let rejected = scenario.order_for(0, None, Order::Use { slot, target });
        scenario.advance(10);
        let disarmed = scenario.hero(1).statuses.bits & StatusFlags::DISARMED != 0;
        assert!(
            shown == 0 && disarmed,
            "Riposte must make Disarm ready again after seven seconds by Axe: shown cooldown={shown}, rejected={rejected:?}, disarmed={disarmed}"
        );
    }
}

mod shard_14 {
    use super::common;

    use bota_core::{DOTA_ID, item_by_key};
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
    fn noxious_plague_slows_the_host_without_slowing_nearby_enemies() {
        let mut game = Match::new(&[
            (Team::Radiant, HeroId::VENOMANCER),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::PUDGE),
        ]);
        game.place(0, ARENA);
        game.place(1, east(200));
        game.place(2, east(420));
        game.level(0);
        let host_speed = game.hero(1).move_speed;
        let neighbor_speed = game.hero(2).move_speed;
        game.cast(0, AbilityId::NOXIOUS_PLAGUE, game.target(0, 1));
        game.advance(27);
        assert!(
            game.has_effect(1, EffectId::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY),
            "setup: Axe is the initial Plague host"
        );
        assert_eq!(
            (
                game.hero(1).move_speed < host_speed,
                game.hero(2).move_speed == neighbor_speed
            ),
            (true, true),
            "Active Noxious Plague must slow the host only until it spreads"
        );
    }

    #[test]
    fn noxious_plague_basic_dispel_triggers_spread_without_ending_the_original_damage() {
        let mut game = Match::new(&[
            (Team::Radiant, HeroId::VENOMANCER),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::PUDGE),
        ]);
        game.place(0, ARENA);
        game.place(1, east(200));
        game.place(2, east(420));
        game.level(0);
        let lotus = game.give(1, "item_lotus_orb");
        game.cast(0, AbilityId::NOXIOUS_PLAGUE, game.target(0, 1));
        game.advance(27);
        assert!(
            game.has_effect(1, EffectId::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY),
            "setup: Axe is infected"
        );
        game.events[1].clear();
        game.use_item(1, lotus, game.target(1, 1));
        game.advance(37);
        let host_damage = damage_to(&game.events[1], game.hero(1).id, AbilityId::NOXIOUS_PLAGUE);
        let neighbor_infected = game.has_effect(2, EffectId::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS);
        assert_eq!(
            (!host_damage.is_empty(), neighbor_infected),
            (true, true),
            "Lotus dispelling the spread marker must infect nearby Pudge while Axe keeps taking Plague damage"
        );
    }

    #[test]
    fn noxious_plague_spreads_the_casters_snakebite_on_natural_expiration() {
        let mut game = Match::new(&[
            (Team::Radiant, HeroId::VENOMANCER),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::PUDGE),
        ]);
        game.place(0, ARENA);
        game.place(1, east(200));
        game.place(2, east(420));
        game.level(0);
        game.level(1);
        game.level(2);
        game.cast(0, AbilityId::NOXIOUS_PLAGUE, game.target(0, 1));
        game.advance(25);
        game.cast(0, AbilityId::SNAKEBITE, game.target(0, 1));
        game.advance(130);
        assert!(
            game.has_effect(2, EffectId::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS),
            "setup: Plague spread to Pudge"
        );
        assert!(
            !damage_to(&game.events[1], game.hero(1).id, AbilityId::SNAKEBITE).is_empty(),
            "setup: Axe was bitten"
        );
        game.advance(36);
        assert!(
            !damage_to(&game.events[2], game.hero(2).id, AbilityId::SNAKEBITE).is_empty(),
            "Plague spreading to Pudge must transfer Venomancer's Snakebite debuff"
        );
    }

    #[test]
    fn spread_noxious_plague_has_fixed_duration_through_status_resistance() {
        let mut game = Match::new(&[
            (Team::Radiant, HeroId::VENOMANCER),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::PUDGE),
            (Team::Dire, HeroId::SAND_KING),
        ]);
        for (seat, distance) in [0, 200, 430, 630].into_iter().enumerate() {
            game.place(seat, east(distance));
            game.level(seat);
        }
        game.cheat(
            3,
            Cheat::ApplyModifier {
                target: Target::None,
                spec: bota_proto::ModifierSpec {
                    status_resist: 5_000,
                    ..bota_proto::ModifierSpec::NOMINAL
                },
                ticks: 300,
            },
        );
        assert!(
            game.hero(3).status_resist > game.hero(2).status_resist,
            "setup: Sand King has additional status resistance"
        );
        game.cast(0, AbilityId::NOXIOUS_PLAGUE, game.target(0, 1));
        let spread_started = (0..160).any(|_| {
            game.advance(1);
            game.has_effect(2, EffectId::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS)
        });
        assert!(spread_started, "setup: Plague reached Pudge");
        let duration = |seat| {
            game.hero(seat)
                .effects
                .iter()
                .find(|effect| effect.id == EffectId::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS)
                .and_then(|effect| effect.ticks_total)
                .expect("setup: spread infection has a duration")
        };
        let ordinary = duration(2);
        let resistant = duration(3);
        assert_eq!(
            resistant, ordinary,
            "Spread Noxious Plague must last equally long on Sand King and Pudge"
        );
    }

    #[test]
    fn plague_ward_poison_sting_stacks_with_venomancers_poison_sting() {
        let mut game = Match::duel(HeroId::VENOMANCER, HeroId::AXE);
        game.level(0);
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
            "setup: Venomancer applied his Sting"
        );
        game.cast(0, AbilityId::PLAGUE_WARD, Target::Pos(east(360)));
        game.advance(38);
        assert!(
            game.has_effect(1, EffectId::VENOMANCER_POISON_STING),
            "setup: hero Sting still active"
        );
        assert!(
            game.has_effect(1, EffectId::VENOMANCER_POISON_STING_WARD),
            "The ward's Poison Sting must coexist with its owner's Poison Sting"
        );
    }

    #[test]
    fn noxious_plague_deals_its_first_health_based_tick_at_impact() {
        let mut game = Match::duel(HeroId::VENOMANCER, HeroId::AXE);
        game.level(0);
        game.level(1);
        let axe = game.handle(0, game.entity(1));
        game.cast(0, AbilityId::NOXIOUS_PLAGUE, Target::Unit(axe));
        let observed = (0..45)
            .find_map(|_| {
                game.events[0].clear();
                game.advance(1);
                let damage = damage_to(&game.events[0], axe, AbilityId::NOXIOUS_PLAGUE);
                (!damage.is_empty()).then_some(damage)
            })
            .expect("setup: Noxious Plague hits Axe");
        assert_eq!(
            observed.len(),
            2,
            "Plague's impact tick must include its burst and its first max-HP damage beat"
        );
    }

    #[test]
    fn starforge_burn_starts_when_its_owners_hex_ends_during_an_allied_shackle() {
        let mut game = Match::new(&[
            (Team::Radiant, HeroId::LION),
            (Team::Radiant, HeroId::SHADOW_SHAMAN),
            (Team::Dire, HeroId::AXE),
        ]);
        game.place(0, ARENA);
        game.place(1, east(-100));
        game.place(2, east(160));
        game.level(1);
        game.level(2);
        game.give(0, "item_starforge");
        let sheepstick = game.give(0, "item_sheepstick");
        common::face_hero(&mut game.game, 0, east(160));
        common::face_hero(&mut game.game, 1, east(160));
        game.use_item(0, sheepstick, game.target(0, 2));
        assert_ne!(
            game.hero(2).statuses.bits & StatusFlags::HEXED,
            0,
            "setup: Lion hexed Axe"
        );
        game.advance(36);
        game.cast(1, AbilityId::SHACKLES, game.target(1, 2));
        game.advance(55);
        let statuses = game.hero(2).statuses.bits;
        assert!(
            statuses & StatusFlags::HEXED == 0 && statuses & StatusFlags::STUNNED != 0,
            "setup: Lion's Hex has ended while Shaman still shackles Axe"
        );
        assert!(
            game.has_effect(2, EffectId::STARFORGE_FROSTFIRE_BURN),
            "Celestial Flare must trigger for Lion's expired Hex while Shaman's stun is still active"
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

    mod heroes_a {
        use super::*;
        use bota_proto::{AbilityId, Inflictor};

        #[test]
        fn shadow_word_applies_its_first_damage_tick_in_half_a_second() {
            let mut h = ParityHarness::duel(HeroId::WARLOCK, HeroId::AXE);
            h.level_and_max(0, 5);
            let target = h.hero_id_as_seen_by(0, 1);
            h.clear_facts();
            h.cast(0, "warlock_shadow_word", Target::Unit(target));
            for _ in 0..12 {
                if h.has_effect(1, EffectId::SHADOW_WORD) {
                    break;
                }
                h.advance(1);
            }
            assert!(
                h.has_effect(1, EffectId::SHADOW_WORD),
                "Shadow Word completed its cast"
            );
            h.advance(16);
            assert!(
            h.all_facts[0].iter().any(|event| matches!(event,
                EventKind::Damaged { target: hit, inflictor: Some(Inflictor::Ability(AbilityId::SHADOW_WORD)), .. }
                if *hit == target)),
            "Shadow Word dealt no damage in the first 16 ticks after applying its modifier"
        );
        }

        #[test]
        fn tailwind_fades_before_its_stack_expires() {
            let mut h = ParityHarness::duel(HeroId::WINDRUNNER, HeroId::AXE);
            h.level_and_max(0, 5);
            let base = h.hero(0).move_speed;
            let enemy = h.hero_id_as_seen_by(0, 1);
            h.cast(0, "windrunner_shackleshot", Target::Unit(enemy));
            h.advance(16);
            assert!(h.has_effect(0, EffectId::TAILWIND));
            let peak = h.hero(0).move_speed;
            assert!(peak > base, "the cast granted a Tailwind speed bonus");
            h.advance(45);
            assert!(
                h.has_effect(0, EffectId::TAILWIND),
                "the stack is still active before 2.5 seconds"
            );
            let fading = h.hero(0).move_speed;
            assert!(
                fading < peak && fading > base,
                "Tailwind should be fading while its stack remains active: base={base:?}, peak={peak:?}, late={fading:?}"
            );
        }

        #[test]
        fn tailwind_raises_windrangers_movement_cap_even_without_a_stack() {
            let mut h = ParityHarness::new(
                &[
                    (Team::Radiant, HeroId::WINDRUNNER),
                    (Team::Radiant, HeroId::AXE),
                    (Team::Dire, HeroId::SVEN),
                ],
                false,
                17,
                true,
            );
            for key in [
                "item_travel_boots_2",
                "item_wind_lace",
                "item_wind_waker",
                "item_sange_and_yasha",
                "item_silver_edge",
                "item_mask_of_madness",
            ] {
                h.give(0, key);
            }
            h.give(1, "item_boots_of_bearing");
            h.use_item(0, "item_mask_of_madness", Target::None);
            h.use_item(0, "item_silver_edge", Target::None);
            h.use_item(1, "item_boots_of_bearing", Target::None);
            h.advance(12);
            assert!(!h.has_effect(0, EffectId::TAILWIND));
            assert_eq!(
                h.hero(0).move_speed.to_int(),
                600,
                "Tailwind's passive 600 movement cap should apply before Windranger casts any ability"
            );
        }

        #[test]
        fn threads_of_fate_lingers_when_an_enemy_dies_during_setup() {
            let mut h = ParityHarness::duel(HeroId::WEAVER, HeroId::AXE);
            h.level_and_max(0, 5);
            h.teleport(0, Vec2::from_ints(8110, 5000));
            h.give(0, "item_dagon");
            h.cheat(
                1,
                Cheat::SetPools {
                    health: 35,
                    mana: 100,
                },
            );
            let target = h.hero_id_as_seen_by(0, 1);
            let base = h.hero(0).attack_damage;
            h.clear_facts();
            h.cast(0, "weaver_shukuchi", Target::None);
            h.advance(6);
            assert!(
            h.all_facts[0].iter().any(|event| matches!(
                event, EventKind::Damaged { target: hit, inflictor: Some(Inflictor::Ability(AbilityId::SHUKUCHI)), .. }
                if *hit == target
            )),
            "Shukuchi damaged the target and started developing a thread"
        );
            assert!(!h.has_effect(1, EffectId::THREADS_OF_FATE_ESTABLISHED));
            h.use_item(0, "item_dagon", Target::Unit(target));
            h.advance(14);
            assert!(
                h.all_facts[0].iter().any(|event| matches!(
                    event, EventKind::Died { unit, .. } if *unit == target
                )),
                "Dagon killed the target before the 1.25-second setup completed"
            );
            let lingering = h.hero(0).attack_damage;
            assert!(
                lingering > base,
                "Threads of Fate should grant lingering damage after an enemy dies during setup: base={base}, after death={lingering}"
            );
        }

        #[test]
        fn shadow_word_follows_its_carrier_to_a_new_nearby_enemy() {
            let mut h = ParityHarness::new(
                &[
                    (Team::Radiant, HeroId::WARLOCK),
                    (Team::Dire, HeroId::AXE),
                    (Team::Dire, HeroId::SVEN),
                ],
                false,
                17,
                true,
            );
            h.level_and_max(0, 5);
            h.teleport(2, Vec2::from_ints(8650, 5000));
            let carrier = h.hero_id_as_seen_by(0, 1);
            let late_enemy = h.hero_id_as_seen_by(0, 2);
            h.cast(0, "warlock_shadow_word", Target::Unit(carrier));
            h.advance(15);
            assert!(h.has_effect(1, EffectId::SHADOW_WORD));
            assert!(!h.has_effect(2, EffectId::SHADOW_WORD));
            h.clear_facts();
            h.teleport(1, Vec2::from_ints(8520, 5000));
            h.advance(35);
            assert!(
            h.all_facts[0].iter().any(|event| matches!(
                event, EventKind::Damaged { target, inflictor: Some(Inflictor::Ability(AbilityId::SHADOW_WORD)), .. }
                if *target == late_enemy
            )),
            "Shadow Word should start damaging Sven when its afflicted carrier moves into range"
        );
        }

        #[test]
        fn fatal_bonds_casts_before_and_after_refresher_keep_separate_link_groups() {
            let mut h = ParityHarness::new(
                &[
                    (Team::Radiant, HeroId::WARLOCK),
                    (Team::Dire, HeroId::AXE),
                    (Team::Dire, HeroId::LINA),
                    (Team::Dire, HeroId::SVEN),
                    (Team::Dire, HeroId::ANTIMAGE),
                ],
                false,
                17,
                true,
            );
            h.level_and_max(0, 17);
            h.teleport(1, Vec2::from_ints(7550, 5000));
            h.teleport(2, Vec2::from_ints(7440, 5000));
            h.teleport(3, Vec2::from_ints(8450, 5000));
            h.teleport(4, Vec2::from_ints(8560, 5000));
            h.give(0, "item_refresher");
            let first = h.hero_id_as_seen_by(0, 1);
            let first_peer = h.hero_id_as_seen_by(0, 2);
            let second = h.hero_id_as_seen_by(0, 3);
            let second_peer = h.hero_id_as_seen_by(0, 4);

            h.cast(0, "warlock_fatal_bonds", Target::Unit(first));
            h.advance(17);
            assert!(h.has_effect(1, EffectId::FATAL_BONDS));
            assert!(h.has_effect(2, EffectId::FATAL_BONDS));
            assert!(!h.has_effect(3, EffectId::FATAL_BONDS));
            h.use_item(0, "item_refresher", Target::None);
            h.advance(5);
            h.cast(0, "warlock_fatal_bonds", Target::Unit(second));
            h.advance(17);
            assert!(h.has_effect(3, EffectId::FATAL_BONDS));
            assert!(h.has_effect(4, EffectId::FATAL_BONDS));

            h.clear_facts();
            h.cheat(
                0,
                Cheat::Damage {
                    target: Target::Unit(first),
                    amount: 300,
                    kind: bota_proto::DamageKind::Pure,
                },
            );
            h.advance(2);
            let shared_damage = |id| {
                h.all_facts[0].iter().any(|event| matches!(
                event, EventKind::Damaged { target, inflictor: Some(Inflictor::Ability(AbilityId::FATAL_BONDS)), .. }
                if *target == id
            ))
            };
            assert!(
                shared_damage(first_peer),
                "the original link peer should take shared damage"
            );
            assert_eq!(
                (shared_damage(second), shared_damage(second_peer)),
                (false, false),
                "a separately cast Fatal Bonds group should receive no damage from the first group"
            );
        }
    }

    mod neutrals {
        use super::*;

        use bota_proto::Inflictor;
        use bota_server::game::{ItemStack, NeutralSlot};

        #[test]
        fn vile_phial_four_hits_from_two_allies_trigger_poison_on_the_shared_target() {
            let mut game = ParityHarness::new(
                &[
                    (Team::Radiant, HeroId::SVEN),
                    (Team::Radiant, HeroId::LUNA),
                    (Team::Dire, HeroId::AXE),
                ],
                true,
                7,
                true,
            );
            game.teleport(0, Vec2::from_ints(8000, 5000));
            game.teleport(1, Vec2::from_ints(8020, 5100));
            game.teleport(2, Vec2::from_ints(8130, 5000));
            game.cheat(2, Cheat::Levels { count: 20 });
            game.cheat(2, Cheat::Refresh);
            equip_vile_phial(&mut game, 0);
            equip_vile_phial(&mut game, 1);
            game.advance(2);
            let item = item("item_vile_phial");
            for attacker in [0, 1, 0, 1] {
                land_one_attack(&mut game, attacker, 2);
            }
            game.advance(rules::TICKS_PER_SECOND + 1);
            let target = game.hero(2).id;
            let poison_damage = game.all_facts[2]
                .iter()
                .filter(|event| {
                    matches!(event, EventKind::Damaged {
                target: hit, inflictor: Some(Inflictor::Item(inflictor)), amount, ..
            } if *hit == target && *inflictor == item && *amount > 0)
                })
                .count();
            assert!(
                poison_damage > 0,
                "four Toxic Tincture hits from two Vile Phial owners must start damaging poison; packets={poison_damage}"
            );
        }

        #[test]
        #[rustfmt::skip]
        fn vile_phial_first_attack_projects_the_timed_counter_to_the_victim() {
            let mut game = ParityHarness::duel(HeroId::SVEN, HeroId::AXE);
            game.teleport(1, Vec2::from_ints(8130, 5000));
            equip_vile_phial(&mut game, 0);
            land_one_attack(&mut game, 0, 1);
            let counter = game
                .hero(1)
                .effects
                .iter()
                .find(|effect| effect.inflictor == Some(Inflictor::Item(item("item_vile_phial"))));
            assert_eq!(
                counter.and_then(|effect| effect.stacks),
                Some(1),
                "the first Toxic Tincture stack must be visible in the victim's snapshot"
            );
            assert_eq!(
                counter.and_then(|effect| effect.ticks_total),
                Some(10 * rules::TICKS_PER_SECOND),
                "the counter must publish its ten-second lifetime"
            );
        }

        #[test]
        fn vile_phial_with_dormant_curio_reduces_cheese_healing_by_forty_five_point_five_percent() {
            let mut game = ParityHarness::duel(HeroId::SVEN, HeroId::AXE);
            game.teleport(1, Vec2::from_ints(8130, 5000));
            game.cheat(1, Cheat::Levels { count: 29 });
            game.give(1, "item_heart");
            game.give(1, "item_cheese");
            game.cheat(1, Cheat::Refresh);
            equip_vile_phial(&mut game, 0);
            game.game
                .world_mut()
                .neutral_items_rt
                .curio_boost
                .push((SlotId(0), 30));
            for _ in 0..4 {
                land_one_attack(&mut game, 0, 1);
            }
            assert!(
                game.hero(1).effects.iter().any(|effect| {
                    effect.inflictor == Some(Inflictor::Item(item("item_vile_phial")))
                }),
                "the fourth attack applied Vile Phial poison"
            );
            game.cheat(
                1,
                Cheat::SetPools {
                    health: 20,
                    mana: 100,
                },
            );
            let target = game.hero(1).id;
            assert!(
                game.hero(1).max_hp - game.hero(1).hp >= 2500,
                "missing health does not cap the Cheese heal"
            );
            game.use_item(1, "item_cheese", Target::None);
            let cheese = item("item_cheese");
            let restored = game.all_facts[1]
                .iter()
                .find_map(|event| match event {
                    EventKind::Healed {
                        target: on,
                        inflictor: Some(Inflictor::Item(used)),
                        amount,
                        ..
                    } if *on == target && *used == cheese => Some(*amount),
                    _ => None,
                })
                .expect("Cheese issued a healing event");
            assert_eq!(
                restored, 1362,
                "Dormant Curio Vile Phial reduces the 2500 Cheese heal by 45.5 percent"
            );
        }

        fn equip_vile_phial(game: &mut ParityHarness, seat: usize) {
            let tick = game.game.tick();
            let hero = game.hero_entity(seat);
            let owner = SlotId(seat as u8);
            let world = game.game.world_mut();
            world
                .inventory
                .get_mut(hero)
                .expect("hero inventory")
                .neutral = Some(NeutralSlot {
                artifact: ItemStack::granted(item("item_vile_phial"), owner, tick, 1),
                enchantment: ItemStack::granted(item("item_enhancement_quickened"), owner, tick, 1),
                tier: 3,
            });
            world.settle();
        }

        fn land_one_attack(game: &mut ParityHarness, attacker: usize, victim: usize) {
            let source_id = game.hero(attacker).id;
            let target_id = game.hero_id_as_seen_by(attacker, victim);
            let start = game.all_facts[attacker].len();
            game.order(
                attacker,
                Order::Attack {
                    target: Target::Unit(target_id),
                },
            );
            for _ in 0..90 {
                if game.all_facts[attacker][start..].iter().any(|event| {
                    matches!(event, EventKind::Damaged {
                    source: Some(source), target, inflictor: None, amount, ..
                } if *source == source_id && *target == target_id && *amount > 0)
                }) {
                    game.order(
                        attacker,
                        Order::Move {
                            target: Target::None,
                        },
                    );
                    return;
                }
                game.advance(1);
            }
            panic!("seat {attacker} never landed its attack on seat {victim}");
        }
    }
}
