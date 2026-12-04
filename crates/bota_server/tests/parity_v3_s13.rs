//! Round v3 part 13 of the Dota 7.42a build 6997 parity corpus: Alchemist, Beastmaster, Jakiro,
//! Pangolier, Puck, Pugna, Tidehunter, Undying, their items and neutral camps.

mod common;

mod s13 {
    use super::common;

    use bota_core::{DOTA_ID, item_by_key, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Cheat, DamageKind, EntityId, EventKind, HeroId, Inflictor, ItemId,
        ItemSlot, Order, OutgoingOrder, RejectReason, ServerMsg, SlotId, Target, Team, UnitView,
        Vec2, WorldView,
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

        fn charges(&self, seat: usize, item: ItemId) -> u8 {
            self.hero(seat)
                .items
                .iter()
                .flatten()
                .find(|entry| entry.id == item)
                .unwrap_or_else(|| panic!("seat {seat} lacks {item:?}"))
                .charges
                .unwrap_or(0)
        }

        fn kill(&mut self, seat: usize) {
            self.cheat(
                seat,
                Cheat::SetPools {
                    health: 1,
                    mana: 100,
                },
            );
            self.cheat(
                seat,
                Cheat::Damage {
                    target: Target::None,
                    amount: 1000,
                    kind: DamageKind::Pure,
                },
            );
            self.wait(1);
            assert!(
                self.views[seat].players[seat].respawn_left > 0,
                "setup: seat {seat} died"
            );
        }
    }

    /// 7.40b: a hero that holds both Urn of Shadows and Spirit Vessel gains the Soul Release
    /// charge only on the Spirit Vessel.
    #[test]
    fn enemy_death_charges_only_the_spirit_vessel_of_a_hero_holding_both() {
        let mut m = Match::duel(HeroId::AXE, HeroId::LION);
        m.give(0, ItemId::URN_OF_SHADOWS);
        m.give(0, ItemId::SPIRIT_VESSEL);
        let (urn, vessel) = (
            m.charges(0, ItemId::URN_OF_SHADOWS),
            m.charges(0, ItemId::SPIRIT_VESSEL),
        );
        m.kill(1);
        let gained = (
            m.charges(0, ItemId::URN_OF_SHADOWS) - urn,
            m.charges(0, ItemId::SPIRIT_VESSEL) - vessel,
        );
        assert!(
            gained.1 > 0,
            "setup: Spirit Vessel gains from the death: {gained:?}"
        );
        assert_eq!(
            gained.0, 0,
            "Urn of Shadows should gain nothing beside the same hero's Spirit Vessel; \
             expected 0 Urn charges gained, got {} (Vessel gained {})",
            gained.0, gained.1
        );
    }

    /// 7.42: "Fish pickup radius increased from 220 to 275"; the fish is `item_tidehunter_fish`
    /// with `PickupRadius 275`.
    #[test]
    fn tidehunter_eats_a_leviathans_catch_fish_250_units_away() {
        let mut m = Match::duel(HeroId::TIDEHUNTER, HeroId::LION);
        m.teleport(1, ARENA + Vec2::from_ints(450, 0));
        m.wait(2);
        m.learn(0, AbilityId::GUSH);
        m.cast(0, AbilityId::GUSH, m.target(0, 1));
        m.wait(30);
        assert!(
            m.hero(1)
                .effects
                .iter()
                .any(|effect| effect.inflictor == Some(Inflictor::Ability(AbilityId::GUSH))),
            "setup: Gush landed on Lion"
        );
        // Tidehunter walked in to attack after the cast: put him back and keep him still.
        m.teleport(0, ARENA);
        m.order(
            0,
            Order::Move {
                target: Target::None,
            },
        );
        let before = m.hero(0).max_hp;
        m.kill(1);
        let tide = m.hero(0).pos;
        let fish: Vec<_> = m.views[0]
            .units
            .iter()
            .filter(|unit| {
                unit.kind == bota_proto::UnitKind::WardCombat && unit.team == Team::Radiant
            })
            .map(|unit| distance(unit.pos, tide))
            .collect();
        assert!(
            matches!(fish.as_slice(), [d] if (230.0..=270.0).contains(d)),
            "setup: one fish spawns about 250 units from Tidehunter: {fish:?} {:?} {:?}",
            m.views[0]
                .units
                .iter()
                .filter(|u| distance(u.pos, ARENA) < 1500.0)
                .map(|u| (u.kind, u.team, u.pos, u.hp))
                .collect::<Vec<_>>(),
            (before, m.hero(0).max_hp, m.hero(0).pos)
        );
        m.wait(5);
        let gained = m.hero(0).max_hp - before;
        assert_eq!(
            gained, 5,
            "Tidehunter within the 275 pickup radius should eat the fish (+5 max HP); \
             max HP went from {before} by {gained}, fish distance {fish:?}"
        );
    }

    /// 7.38: "Aghanim's Scepter granting range increased from 600 to Global".
    #[test]
    fn alchemist_grants_aghanims_scepter_to_an_ally_across_the_map() {
        let mut m = Match::new(
            &[HeroId::ALCHEMIST, HeroId::AXE],
            &[Team::Radiant, Team::Radiant],
        );
        m.teleport(1, ARENA + Vec2::from_ints(-3000, 0));
        m.wait(2);
        let scepter = item_by_key("item_ultimate_scepter").expect("Aghanim's Scepter");
        let slot = m.give(0, scepter);
        let rejects = m.try_order(
            0,
            Order::Use {
                slot,
                target: m.target(0, 1),
            },
        );
        m.wait(3);
        let blessed = m.views[0].players[1]
            .upgrades
            .is_some_and(|upgrades| upgrades.scepter_blessing);
        let alchemist = m.hero(0).pos;
        assert!(
            blessed,
            "a 3000-unit Scepter gift should land at once (global range); blessed={blessed}, \
             rejects={rejects:?}, Alchemist now at {alchemist:?}"
        );
    }

    fn distance(a: Vec2, b: Vec2) -> f64 {
        let dx = f64::from(a.x.to_int() - b.x.to_int());
        let dy = f64::from(a.y.to_int() - b.y.to_int());
        dx.hypot(dy)
    }

    fn tombstone(m: &mut Match, near: Vec2) {
        m.learn(0, AbilityId::TOMBSTONE);
        let slot = m.slot(0, AbilityId::TOMBSTONE);
        m.order(
            0,
            Order::Cast {
                slot,
                target: Target::Pos(near),
            },
        );
        m.wait(30);
        assert!(
            !undying_units(m, bota_proto::UnitKind::WardCombat).is_empty(),
            "setup: a Tombstone stands; Undying at {:?} {:?} {:?}",
            m.hero(0).pos,
            m.hero(0).cast,
            m.views[0]
                .units
                .iter()
                .filter(|u| u.owner == Some(SlotId(0)))
                .map(|u| (u.kind, u.pos))
                .collect::<Vec<_>>()
        );
    }

    fn undying_units(m: &Match, kind: bota_proto::UnitKind) -> Vec<&UnitView> {
        m.views[0]
            .units
            .iter()
            .filter(|unit| unit.owner == Some(SlotId(0)) && unit.kind == kind)
            .collect()
    }

    /// `npc_dota_unit_tombstone1`: `BountyXP 0`.
    #[test]
    fn destroying_a_tombstone_gives_no_experience() {
        let mut m = Match::duel(HeroId::UNDYING, HeroId::SVEN);
        m.teleport(1, ARENA + Vec2::from_ints(900, 0));
        m.wait(2);
        tombstone(&mut m, ARENA + Vec2::from_ints(500, 0));
        let stone = undying_units(&m, bota_proto::UnitKind::WardCombat)
            .first()
            .map(|unit| unit.pos)
            .expect("a Tombstone stands");
        let handle = m.views[1]
            .units
            .iter()
            .find(|unit| unit.kind == bota_proto::UnitKind::WardCombat && unit.pos == stone)
            .map(|unit| unit.id)
            .expect("setup: Sven sees the Tombstone");
        let xp = m.views[1].players[1].xp;
        m.order(
            1,
            Order::Attack {
                target: Target::Unit(handle),
            },
        );
        for _ in 0..40 {
            m.wait(15);
            if undying_units(&m, bota_proto::UnitKind::WardCombat).is_empty() {
                break;
            }
        }
        assert!(
            undying_units(&m, bota_proto::UnitKind::WardCombat).is_empty(),
            "setup: Sven destroys the Tombstone"
        );
        let gained = m.views[1].players[1].xp - xp;
        assert_eq!(
            gained, 0,
            "a Tombstone is worth 0 XP; Sven gained {gained} XP for destroying it"
        );
    }

    /// Tooltip `undying_tombstone_Note2`: "If their initial target dies or goes out of vision,
    /// the Zombie will die."
    #[test]
    fn tombstone_zombies_die_with_their_target() {
        let mut m = Match::duel(HeroId::UNDYING, HeroId::LION);
        m.teleport(1, ARENA + Vec2::from_ints(500, 0));
        m.wait(2);
        tombstone(&mut m, ARENA + Vec2::from_ints(400, 0));
        let zombies = undying_units(&m, bota_proto::UnitKind::Summon).len();
        assert!(zombies > 0, "setup: a zombie spawns at Lion");
        m.kill(1);
        m.wait(3);
        let left = undying_units(&m, bota_proto::UnitKind::Summon).len();
        assert_eq!(
            left, 0,
            "every zombie should die with its only target; {left} of {zombies} still stand"
        );
    }

    /// 7.34c: "Trees created by Sprout now provide 1x healing when consumed with a Tango"; the
    /// Soothing Saplings facet that doubled it is deprecated in build 6997.
    #[test]
    fn a_tango_off_a_sprout_tree_lasts_the_ordinary_16_seconds() {
        let mut m = Match::duel(HeroId::FURION, HeroId::LION);
        m.teleport(1, ARENA + Vec2::from_ints(1500, 0));
        m.wait(2);
        m.learn(0, AbilityId::SPROUT);
        let center = ARENA + Vec2::from_ints(300, 0);
        m.cast(0, AbilityId::SPROUT, Target::Pos(center));
        m.wait(15);
        let tree = m
            .game
            .world_mut()
            .trees
            .planted()
            .iter()
            .min_by_key(|tree| distance(tree.at, ARENA) as i64)
            .map(|tree| tree.at)
            .expect("setup: Sprout planted trees");
        let tango = m.give(0, ItemId::TANGO);
        m.use_item(0, tango, Target::Pos(tree));
        m.wait(30);
        let total = m
            .hero(0)
            .effects
            .iter()
            .find(|effect| effect.inflictor == Some(Inflictor::Item(ItemId::TANGO)))
            .and_then(|effect| effect.ticks_total)
            .expect("setup: the Tango buff is on Nature's Prophet");
        assert_eq!(
            total,
            16 * rules::TICKS_PER_SECOND,
            "a Sprout tree feeds a Tango for 16 s (1x); got {total} ticks"
        );
    }

    /// Build 6997 combat logs show Liquid Frost hitting on impact and then every 0.5 s
    /// (`tick_rate`) for its 5 s, each instance dealing the same full `damage` (8/16/24/32).
    #[test]
    fn every_liquid_frost_instance_deals_its_full_damage() {
        let mut m = Match::duel(HeroId::JAKIRO, HeroId::LION);
        m.teleport(1, ARENA + Vec2::from_ints(400, 0));
        m.wait(2);
        // Liquid Fire and Liquid Frost share their level (7.38).
        m.learn(0, AbilityId::LIQUID_FIRE);
        let slot = m.slot(0, AbilityId::LIQUID_ICE);
        assert_eq!(
            m.hero(0).abilities[usize::from(slot.0)].level,
            Some(1),
            "setup: Liquid Frost is level 1"
        );
        m.order(0, Order::ToggleAuto { slot });
        m.order(
            0,
            Order::Attack {
                target: m.target(0, 1),
            },
        );
        let frosted = |m: &Match| {
            m.hero(1)
                .effects
                .iter()
                .any(|effect| effect.inflictor == Some(Inflictor::Ability(AbilityId::LIQUID_ICE)))
        };
        for _ in 0..90 {
            m.wait(1);
            if frosted(&m) {
                break;
            }
        }
        assert!(frosted(&m), "setup: the Liquid Frost attack landed");
        m.order(
            0,
            Order::Move {
                target: Target::None,
            },
        );
        m.wait(6 * rules::TICKS_PER_SECOND);
        let frost: Vec<i32> = m.events[0]
            .iter()
            .filter_map(|event| match event {
                EventKind::Damaged {
                    inflictor: Some(Inflictor::Ability(AbilityId::LIQUID_ICE)),
                    amount,
                    ..
                } => Some(*amount),
                _ => None,
            })
            .collect();
        assert!(
            frost.len() >= 10,
            "setup: Liquid Frost ticks every 0.5 s for 5 s; got {frost:?}"
        );
        // Rule (KV `damage`, exact): every instance deals the same full `damage` as the impact.
        let impact = frost[0];
        assert!(
            frost.iter().all(|&amount| amount == impact),
            "every Liquid Frost instance should deal the impact's full damage {impact}; got {frost:?}"
        );
    }

    /// 7.29: "The following abilities no longer destroy trees: ... Macropyre."
    #[test]
    fn macropyre_leaves_trees_on_its_line_standing() {
        let mut m = Match::duel(HeroId::JAKIRO, HeroId::LION);
        m.teleport(1, ARENA + Vec2::from_ints(3000, 0));
        m.wait(2);
        let branch = m.give(0, ItemId::IRON_BRANCH);
        m.use_item(0, branch, Target::Pos(ARENA + Vec2::from_ints(400, 0)));
        m.wait(5);
        let planted = m.game.world_mut().trees.planted().len();
        assert_eq!(
            planted, 1,
            "setup: the Iron Branch planted a tree on the line"
        );
        m.cheat(0, Cheat::Levels { count: 5 });
        m.learn(0, AbilityId::MACROPYRE);
        m.cast(
            0,
            AbilityId::MACROPYRE,
            Target::Pos(ARENA + Vec2::from_ints(800, 0)),
        );
        m.wait(30);
        let standing = m.game.world_mut().trees.planted().len();
        let felled = m.game.world_mut().trees.felled().count();
        assert_eq!(
            (standing, felled),
            (1, 0),
            "the tree on Macropyre's line should still stand; (planted standing, felled) = \
             ({standing}, {felled})"
        );
    }

    /// 7.41: "Hawks are now invisible whenever Beastmaster is invisible or affected by Smoke of
    /// Deceit"; `beastmaster_hawk_invisibility` fades in 1.0 s.
    #[test]
    fn raptors_turn_invisible_with_a_shadow_bladed_beastmaster() {
        let mut m = Match::duel(HeroId::BEASTMASTER, HeroId::LION);
        m.teleport(1, ARENA + Vec2::from_ints(-500, 0));
        m.wait(2);
        m.learn(0, AbilityId::SUMMON_RAPTOR);
        m.cast(0, AbilityId::SUMMON_RAPTOR, Target::None);
        m.wait(60);
        let raptors = |m: &Match, seat: usize| {
            m.views[seat]
                .units
                .iter()
                .filter(|unit| {
                    unit.team == Team::Radiant && unit.kind == bota_proto::UnitKind::Summon
                })
                .count()
        };
        let seen = raptors(&m, 1);
        assert!(
            seen > 0,
            "setup: Lion sees the raptors before the fade; Lion sees: {:?}",
            m.views[1]
                .units
                .iter()
                .filter(|unit| distance(unit.pos, ARENA) < 2500.0)
                .map(|unit| (unit.kind, unit.pos))
                .collect::<Vec<_>>()
        );
        let blade = m.give(0, ItemId::SHADOW_BLADE);
        m.use_item(0, blade, Target::None);
        m.wait(3 * rules::TICKS_PER_SECOND);
        assert!(
            !m.views[1]
                .units
                .iter()
                .any(|unit| unit.hero == Some(HeroId::BEASTMASTER)),
            "setup: Beastmaster is invisible to Lion"
        );
        let still = raptors(&m, 1);
        assert_eq!(
            still, 0,
            "with Beastmaster invisible his raptors should be invisible too; Lion still sees \
             {still} of {seen}"
        );
    }
}
