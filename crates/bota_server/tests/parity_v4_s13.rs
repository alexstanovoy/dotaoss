//! Round v4 part 13 parity tests for Dota 7.42a (build 6997) heroes, items, neutral units,
//! and whole-engine infrastructure contracts.
//!
//! Covered entities:
//! - Heroes: Alchemist, Bane, Hoodwink, Marci, Mars, Monkey King, Pudge, Techies
//! - Items: Belt of Strength, Band of Elvenskin, Ceremonial Robe, Greater Healing Lotus,
//!   Guardian Greaves, Heaven's Halberd, Helm of the Dominator, Kaya, Maelstrom, Mantle of
//!   Intelligence, Radiance, Rattlecage, Red Ledger, Shadow Amulet, Skypiercer, Swift Blink,
//!   Boots of Travel 2, Observer Ward
//! - Neutrals: Ancient Frog Mage, Giant Wolf, Ancient Ogre Seal Pup, Satyr Mindstealer
//! - Infrastructure: Fog of War & Mischief privacy, live-vs-replay `TeamProjector` parity,
//!   channel turning, standing-order clearing, modifier replacement lifecycle, Spirit Bear
//!   talent order wiring, and reflected-damage pipeline invariants.

mod common;

mod s13 {
    use super::common;

    use bota_core::{DOTA_ID, NeutralKind, item_by_key, rules};
    use bota_proto::{
        AbilityId, AbilitySlot, Angle, Cheat, DamageKind, DemoUnit, EffectId, EntityId, EventKind,
        Fixed, HeroId, Inflictor, ItemId, ItemSlot, Order, OutgoingOrder, RejectReason, ServerMsg,
        SlotId, Target, Team, UnitKind, UnitView, Vec2, WorldView,
    };
    use bota_replay::project::TeamProjector;
    use bota_server::{
        game::{Entity, OrderDelay},
        local::LocalMatch,
    };

    /// Dry, open ground well away from towers, fountain, and natural trees.
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);
    /// Wide-open flat mid river area >1400u from every tower, with zero natural trees or cliffs.
    const MID_OPEN: Vec2 = Vec2::from_ints(9000, 9000);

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

        fn try_unit_order(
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
            let streams = self.game.step(&orders).expect("order tick");
            self.record(streams).swap_remove(seat)
        }

        fn try_order(&mut self, seat: usize, order: Order) -> Vec<RejectReason> {
            self.try_unit_order(seat, None, order)
        }

        fn order(&mut self, seat: usize, order: Order) {
            let rejects = self.try_order(seat, order);
            assert!(
                rejects.is_empty(),
                "setup: seat {seat} rejected {order:?}: {rejects:?}"
            );
        }

        fn unit_order(&mut self, seat: usize, unit: EntityId, order: Order) {
            let rejects = self.try_unit_order(seat, Some(unit), order);
            assert!(
                rejects.is_empty(),
                "setup: seat {seat} unit {unit:?} rejected {order:?}: {rejects:?}"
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
                    "setup: deferred rejection: {rejects:?}"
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

        fn hero_entity(&self, seat: usize) -> Entity {
            self.game.hero_of(seat).expect("seat hero entity")
        }

        fn handle(&self, seat: usize, target: Entity) -> EntityId {
            self.game.handle_of(seat, target).expect("visible target")
        }

        fn target(&self, seat: usize, target_seat: usize) -> Target {
            Target::Unit(self.handle(seat, self.hero_entity(target_seat)))
        }

        fn slot(&self, seat: usize, ability: AbilityId) -> AbilitySlot {
            let slot = self
                .hero(seat)
                .abilities
                .iter()
                .position(|entry| entry.id == ability)
                .unwrap_or_else(|| panic!("setup: seat {seat} lacks {ability:?}"));
            AbilitySlot(slot as u8)
        }

        fn unit_slot(&self, seat: usize, unit: EntityId, ability: AbilityId) -> AbilitySlot {
            let view = self.views[seat].unit(unit).expect("setup: unit view");
            let slot = view
                .abilities
                .iter()
                .position(|entry| entry.id == ability)
                .unwrap_or_else(|| panic!("setup: unit {unit:?} lacks {ability:?}"));
            AbilitySlot(slot as u8)
        }

        fn learn(&mut self, seat: usize, ability: AbilityId) {
            let slot = self.slot(seat, ability);
            self.cheat(seat, Cheat::LearnAbility { slot: slot.0 });
            assert!(
                self.hero(seat).abilities[usize::from(slot.0)]
                    .level
                    .is_some_and(|lvl| lvl >= 1),
                "setup: failed to learn {ability:?}"
            );
        }

        fn cast(&mut self, seat: usize, ability: AbilityId, target: Target) {
            let slot = self.slot(seat, ability);
            self.order(seat, Order::Cast { slot, target });
        }

        fn give_key(&mut self, seat: usize, key: &str) -> ItemSlot {
            let item = item_by_key(key).unwrap_or_else(|| panic!("setup: unknown item key {key}"));
            self.give(seat, item)
        }

        fn give(&mut self, seat: usize, item: ItemId) -> ItemSlot {
            self.cheat(seat, Cheat::Item { item });
            let slot = self
                .hero(seat)
                .items
                .iter()
                .position(|entry| entry.is_some_and(|entry| entry.id == item))
                .unwrap_or_else(|| panic!("setup: seat {seat} lacks {item:?}"));
            ItemSlot(slot as u8)
        }

        fn use_item(&mut self, seat: usize, slot: ItemSlot, target: Target) {
            self.order(seat, Order::Use { slot, target });
        }

        fn has_effect(&self, seat: usize, effect: EffectId) -> bool {
            self.hero(seat).effects.iter().any(|e| e.id == effect)
        }

        fn unit_has_effect(&self, seat: usize, unit: EntityId, effect: EffectId) -> bool {
            self.views[seat]
                .unit(unit)
                .is_some_and(|u| u.effects.iter().any(|e| e.id == effect))
        }

        fn clear_events(&mut self) {
            for log in &mut self.events {
                log.clear();
            }
        }
    }

    fn angle_diff_brads(a: Angle, b: Angle) -> u32 {
        let diff = (i32::from(a.brads) - i32::from(b.brads)).rem_euclid(65536);
        diff.min(65536 - diff) as u32
    }

    // -------------------------------------------------------------------------
    // S13-01: Alchemist — Acid Spray fails to apply Corrosive Weaponry stacks
    // -------------------------------------------------------------------------
    #[test]
    fn s13_01_alchemist_acid_spray_applies_corrosive_weaponry_stacks() {
        let mut m = Match::duel(HeroId::ALCHEMIST, HeroId::AXE);
        m.learn(0, AbilityId::ACID_SPRAY);
        m.learn(0, AbilityId::CORROSIVE_WEAPONRY);
        // Keep Alchemist 750u away (outside 600u auto-acquire range, inside 900u Acid Spray cast range).
        m.teleport(0, ARENA);
        m.teleport(1, ARENA + Vec2::from_ints(750, 0));
        m.order(
            0,
            Order::Move {
                target: Target::None,
            },
        );
        m.order(
            1,
            Order::Move {
                target: Target::None,
            },
        );
        m.wait(5);

        let enemy_pos = m.hero(1).pos;
        let hp_before = m.hero(1).hp;
        let axe_id = m.hero(1).id;
        let events_before = m.events[1].len();
        m.cast(0, AbilityId::ACID_SPRAY, Target::Pos(enemy_pos));
        m.wait(10); // past 0.2s cast point
        // Move Alchemist far away after casting so zero melee attacks can ever land.
        m.teleport(0, ARENA + Vec2::from_ints(-1000, 0));
        m.wait(75); // 2.5s: Acid Spray ticks once per second

        assert!(
            m.hero(1).hp < hp_before,
            "setup: Acid Spray must have dealt damage to the enemy"
        );
        assert!(
            m.has_effect(1, EffectId::ACID_SPRAY),
            "setup: enemy must stand inside Acid Spray"
        );
        // Dota 7.38+: Acid Spray applies exactly 1 stack of Corrosive Weaponry per damage pulse.
        // (When Alchemist is in fog, Dire's view redacts the inflictor on subsequent ticks, so
        // count Physical Damaged events on Axe since no attacks can land from 1750u away.)
        let acid_pulses = m.events[1][events_before..]
            .iter()
            .filter(|e| {
                matches!(
                    e,
                    EventKind::Damaged {
                        target,
                        kind: DamageKind::Physical,
                        ..
                    } if *target == axe_id
                )
            })
            .count() as u32;
        assert!(
            acid_pulses >= 2,
            "setup: expected >= 2 Acid Spray pulses in 2.5s, got {acid_pulses}"
        );
        let stacks = m
            .hero(1)
            .effects
            .iter()
            .find(|e| e.id == EffectId::CORROSIVE_WEAPONRY)
            .and_then(|e| e.stacks)
            .unwrap_or(0);
        assert_eq!(
            stacks, acid_pulses,
            "Acid Spray must apply exactly 1 Corrosive Weaponry stack per pulse (pulses={acid_pulses}, stacks={stacks})"
        );
    }

    // -------------------------------------------------------------------------
    // S13-02: Alchemist — Corrosive Weaponry wrongly applies to Roshan
    // -------------------------------------------------------------------------
    #[test]
    fn s13_02_alchemist_corrosive_weaponry_does_not_apply_to_roshan() {
        let mut m = Match::duel(HeroId::ALCHEMIST, HeroId::AXE);
        m.learn(0, AbilityId::CORROSIVE_WEAPONRY);
        m.cheat(0, Cheat::Invulnerable { on: true });
        m.teleport(0, bota_core::ROSHAN_DAY_PIT + Vec2::from_ints(120, 0));
        m.wait(5);

        let roshan = m.views[0]
            .units
            .iter()
            .find(|u| u.kind == UnitKind::Roshan)
            .expect("setup: Roshan present in day pit")
            .id;
        let hp_before = m.views[0].unit(roshan).expect("roshan").hp;
        m.order(
            0,
            Order::Attack {
                target: Target::Unit(roshan),
            },
        );
        m.wait(45);

        let rosh_view = m.views[0].unit(roshan).expect("setup: Roshan still alive");
        assert!(
            rosh_view.hp < hp_before,
            "setup: Alchemist must have landed at least one attack on Roshan"
        );
        // Dota 7.33+: Corrosive Weaponry has no effect on buildings or Roshan.
        assert!(
            !rosh_view
                .effects
                .iter()
                .any(|e| e.id == EffectId::CORROSIVE_WEAPONRY),
            "Corrosive Weaponry must not apply to Roshan (found effects: {:?})",
            rosh_view.effects
        );
    }

    // -------------------------------------------------------------------------
    // S13-03: Bane — Nightmare does not disable target's vision
    // -------------------------------------------------------------------------
    #[test]
    fn s13_03_bane_nightmare_disables_target_vision() {
        let mut m = Match::duel(HeroId::BANE, HeroId::AXE);
        m.learn(0, AbilityId::NIGHTMARE);
        let bane_pos = m.hero(0).pos;
        m.teleport(1, bane_pos + Vec2::from_ints(300, 0));
        m.wait(5);

        assert!(
            m.views[1]
                .units
                .iter()
                .any(|u| u.hero == Some(HeroId::BANE)),
            "setup: Dire hero must see Bane in WorldView before Nightmare"
        );

        let target = m.target(0, 1);
        m.cast(0, AbilityId::NIGHTMARE, target);
        m.wait(20); // past 0.4s cast point
        // Walk Bane slightly away so Bane does not auto-attack his Nightmared target and re-trigger strike reveal.
        m.order(
            0,
            Order::Move {
                target: Target::Pos(bane_pos + Vec2::from_ints(-200, 0)),
            },
        );
        // Wait past any pre-cast strike-reveal window (2.0s = 60 ticks) while level-1 Nightmare (3.0s = 90 ticks) is active.
        m.wait(55);

        assert!(
            m.has_effect(1, EffectId::BANE_NIGHTMARE),
            "setup: Dire hero must be afflicted by Nightmare"
        );
        assert_eq!(
            m.hero(1).vision_radius,
            Some(Fixed::ZERO),
            "Nightmared hero's vision radius must be zero"
        );
        // Dota 7.41e+: Nightmare completely disables the target's sight.
        assert!(
            !m.views[1]
                .units
                .iter()
                .any(|u| u.hero == Some(HeroId::BANE)),
            "Nightmared hero's vision must be completely disabled so Bane is no longer visible to Dire"
        );
    }

    // -------------------------------------------------------------------------
    // S13-04: Bane — Scepter Fiend's Grip illusions ignore Silence
    // -------------------------------------------------------------------------
    #[test]
    fn s13_04_bane_scepter_fiends_grip_illusions_interrupted_by_silence() {
        let mut m = Match::new(
            &[HeroId::BANE, HeroId::AXE, HeroId::SILENCER],
            &[Team::Radiant, Team::Dire, Team::Dire],
        );
        m.cheat(0, Cheat::ToggleUpgrade { scepter: true });
        m.learn(0, AbilityId::FIENDS_GRIP);
        m.learn(2, AbilityId::GLOBAL_SILENCE);
        m.teleport(1, ARENA + Vec2::from_ints(250, 0));
        m.teleport(2, ARENA + Vec2::from_ints(500, 0));
        m.wait(5);

        let target = m.target(0, 1);
        m.cast(0, AbilityId::FIENDS_GRIP, target);
        m.wait(20); // cast point 0.2s -> channeling + 2 Scepter illusions spawned
        assert!(
            m.has_effect(1, EffectId::BANE_FIENDS_GRIP),
            "setup: Axe must be held by Fiend's Grip"
        );
        let grip_illusions = m.views[0]
            .units
            .iter()
            .filter(|u| {
                u.team == Team::Radiant
                    && u.hero == Some(HeroId::BANE)
                    && u.effects.iter().any(|e| e.id == EffectId::ILLUSION)
            })
            .count();
        assert_eq!(
            grip_illusions, 2,
            "setup: Scepter Fiend's Grip must spawn 2 Bane illusions"
        );

        // Bane stops channeling his own Fiend's Grip; only the two Scepter illusions hold Axe.
        m.order(
            0,
            Order::Move {
                target: Target::None,
            },
        );
        m.wait(5);
        assert!(
            m.has_effect(1, EffectId::BANE_FIENDS_GRIP),
            "setup: Scepter illusions must keep Fiend's Grip active after Bane stops"
        );

        // Dire Silencer casts Global Silence: silences both channeling illusions.
        m.cast(2, AbilityId::GLOBAL_SILENCE, Target::None);
        m.wait(20);

        // Channeled spells (including Scepter Fiend's Grip illusions) must break on Silence.
        assert!(
            !m.has_effect(1, EffectId::BANE_FIENDS_GRIP),
            "Silencing Bane's Scepter Fiend's Grip illusions must interrupt their channeled Grip"
        );
    }

    // -------------------------------------------------------------------------
    // S13-05: Mars — Spear of Mars must impale Lone Druid's Spirit Bear (7.40+)
    // -------------------------------------------------------------------------
    #[test]
    fn s13_05_mars_spear_of_mars_impales_spirit_bear() {
        let mut m = Match::duel(HeroId::MARS, HeroId::LONE_DRUID);
        m.learn(0, AbilityId::MARS_SPEAR);
        let branch = m.give_key(0, "item_branches");
        // Spawn Spirit Bear at ARENA + (300, 0) by summoning while Lone Druid stands there,
        // then teleport Lone Druid out of the spear path.
        m.teleport(0, ARENA);
        m.teleport(1, ARENA + Vec2::from_ints(300, 0));
        m.wait(5);

        m.cast(1, AbilityId::SPIRIT_BEAR, Target::None);
        m.wait(25); // past 0.5s Summon Spirit Bear cast point
        let bear = m.views[1]
            .units
            .iter()
            .find(|u| {
                u.owner == Some(SlotId(1))
                    && Some(u.id) != m.views[1].players[1].unit
                    && u.kind != UnitKind::Courier
            })
            .expect("setup: Spirit Bear summoned")
            .id;
        let bear_pos = m.views[1].unit(bear).expect("bear").pos;
        m.teleport(1, ARENA + Vec2::from_ints(0, 800));
        // Plant a tree directly behind Spirit Bear along the Mars -> Bear line.
        let dir = Vec2::from_ints(
            bear_pos.x.to_int() - ARENA.x.to_int(),
            bear_pos.y.to_int() - ARENA.y.to_int(),
        );
        let tree_spot = Vec2::from_ints(
            bear_pos.x.to_int() + dir.x.to_int() / 2,
            bear_pos.y.to_int() + dir.y.to_int() / 2,
        );
        m.teleport(0, bear_pos);
        m.use_item(0, branch, Target::Pos(tree_spot));
        m.wait(5);
        m.teleport(0, ARENA);
        m.unit_order(
            1,
            bear,
            Order::Move {
                target: Target::None,
            },
        );
        m.wait(5);

        let bear_pos = m.views[1].unit(bear).expect("bear").pos;
        let bear_hp_before = m.views[1].unit(bear).expect("bear").hp;
        m.cast(0, AbilityId::MARS_SPEAR, Target::Pos(bear_pos));
        m.wait(35);

        let bear_after = m.views[1].unit(bear).expect("bear alive");
        assert!(
            bear_after.hp < bear_hp_before,
            "setup: Spear of Mars must hit and damage Spirit Bear"
        );
        // Dota 7.40+: Spirit Bear is treated as a hero by Mars' Spear of Mars (must skewer & impale).
        assert!(
            m.unit_has_effect(1, bear, EffectId::MARS_SPEAR_STUN),
            "Mars Spear of Mars must skewer and impale Lone Druid's Spirit Bear onto the tree behind it (bear effects: {:?})",
            bear_after.effects
        );
    }

    // -------------------------------------------------------------------------
    // S13-06: Hoodwink — Mistwoods Wayfarer must not fell Acorn/Bushwhack trees
    // -------------------------------------------------------------------------
    #[test]
    fn s13_06_hoodwink_mistwoods_wayfarer_does_not_target_acorn_or_bushwhack_tree() {
        let mut m = Match::duel(HeroId::HOODWINK, HeroId::AXE);
        m.cheat(0, Cheat::Levels { count: 29 }); // Level 30 -> 40% Mistwoods Wayfarer redirect
        m.learn(0, AbilityId::HOODWINK_ACORN_SHOT);
        for _ in 0..5 {
            m.give_key(0, "item_heart");
        }
        for _ in 0..4 {
            m.give_key(1, "item_moon_shard");
        }
        // Keep Axe far away while Acorn Shot plants the tree so he does not fell it during setup.
        m.teleport(0, ARENA);
        m.teleport(1, ARENA + Vec2::from_ints(900, 0));
        m.wait(5);

        // Plant an Acorn Shot tree right beside Hoodwink (no natural trees exist at ARENA).
        let tree_spot = ARENA + Vec2::from_ints(0, 120);
        m.cast(0, AbilityId::HOODWINK_ACORN_SHOT, Target::Pos(tree_spot));
        m.wait(25);
        assert!(
            !m.views[0].planted_trees.is_empty(),
            "setup: Acorn Shot must plant a temporary tree near Hoodwink"
        );

        // Now bring Axe in to attack Hoodwink repeatedly.
        m.teleport(1, ARENA + Vec2::from_ints(120, 0));
        m.wait(2);
        let hood = m.target(1, 0);
        m.order(1, Order::Attack { target: hood });
        m.wait(300); // 10s (< 20s Acorn tree lifetime; ~25-40 attacks at 40% redirect chance)

        // Dota 7.40+: Mistwoods Wayfarer can no longer target trees affecting Acorn Shot or Bushwhack.
        assert!(
            !m.views[0].planted_trees.is_empty(),
            "Mistwoods Wayfarer must not redirect attacks onto and fell an Acorn Shot tree"
        );
    }

    // -------------------------------------------------------------------------
    // S13-07: Pudge Meat Hook + Helm of the Dominator — must not execute creep-hero
    // -------------------------------------------------------------------------
    #[test]
    fn s13_07_pudge_meat_hook_does_not_instantly_execute_dominated_creep() {
        let mut m = Match::duel(HeroId::PUDGE, HeroId::AXE);
        m.learn(0, AbilityId::MEAT_HOOK); // Level 1: 150 Pure damage
        let helm = m.give_key(1, "item_helm_of_the_dominator");
        m.teleport(0, ARENA);
        m.teleport(1, ARENA + Vec2::from_ints(500, 0));
        m.wait(5);

        // Spawn a Giant Wolf near Axe and dominate it with Helm of the Dominator (min 1000 HP).
        m.cheat(
            1,
            Cheat::DemoSpawnUnit {
                unit: DemoUnit::Neutral {
                    id: NeutralKind::GiantWolf.id(),
                },
            },
        );
        m.wait(3);
        let wolf = m.views[1]
            .units
            .iter()
            .find(|u| u.neutral_creep == Some(NeutralKind::GiantWolf.id()))
            .expect("setup: spawned Giant Wolf")
            .id;
        m.use_item(1, helm, Target::Unit(wolf));
        m.wait(5);

        // Move Axe out of the hook line and place the dominated wolf directly in front of Pudge.
        m.teleport(1, ARENA + Vec2::from_ints(0, 700));
        let wolf_pos = ARENA + Vec2::from_ints(450, 0);
        m.unit_order(
            1,
            wolf,
            Order::Cheat {
                cheat: Cheat::Teleport { at: wolf_pos },
            },
        );
        m.wait(5);

        let dom_wolf = m.views[1].unit(wolf).expect("setup: dominated wolf exists");
        assert_eq!(
            dom_wolf.team,
            Team::Dire,
            "setup: wolf must be dominated onto Dire"
        );
        assert!(
            dom_wolf.max_hp >= 1000,
            "setup: Helm of the Dominator sets min HP to 1000 (got {})",
            dom_wolf.max_hp
        );
        let wolf_pos = dom_wolf.pos;
        m.clear_events();

        // Pudge hooks the dominated creep (150 Pure damage, well below 1000 HP).
        m.cast(0, AbilityId::MEAT_HOOK, Target::Pos(wolf_pos));
        m.wait(45);

        // Dota 7.38c+: Dominated creep is a creep-hero and cannot be instantly killed by creep-kill spells.
        let after = m.views[1].unit(wolf);
        let hook_pure_dmg: i32 = m.events[0]
            .iter()
            .filter_map(|ev| match ev {
                EventKind::Damaged {
                    target,
                    amount,
                    kind: DamageKind::Pure,
                    inflictor: Some(Inflictor::Ability(AbilityId::MEAT_HOOK)),
                    ..
                } if *target == wolf => Some(*amount),
                _ => None,
            })
            .sum();
        assert!(
            after.is_some_and(|u| u.hp > 500) && hook_pure_dmg == 150,
            "Pudge Meat Hook must pull and deal exact 150 Pure damage to a Helm-dominated creep, \
             not instantly execute it (hp={:?}, hook_pure_dmg={hook_pure_dmg})",
            after.map(|u| u.hp)
        );
    }

    // -------------------------------------------------------------------------
    // S13-08: Systemic Spirit Bear class — Hoodwink Sharpshooter must stop on Bear
    // -------------------------------------------------------------------------
    #[test]
    fn s13_08_hoodwink_sharpshooter_stops_on_spirit_bear_for_full_damage() {
        let mut m = Match::duel(HeroId::HOODWINK, HeroId::LONE_DRUID);
        m.learn(0, AbilityId::HOODWINK_SHARPSHOOTER);
        // Summon Spirit Bear at ARENA + (350, 0), then place Lone Druid behind it along the same ray.
        m.teleport(0, ARENA);
        m.teleport(1, ARENA + Vec2::from_ints(350, 0));
        m.wait(5);

        m.cast(1, AbilityId::SPIRIT_BEAR, Target::None);
        m.wait(25); // past 0.5s Summon Spirit Bear cast point
        let bear = m.views[1]
            .units
            .iter()
            .find(|u| {
                u.owner == Some(SlotId(1))
                    && Some(u.id) != m.views[1].players[1].unit
                    && u.kind != UnitKind::Courier
            })
            .expect("setup: Spirit Bear summoned")
            .id;
        let bear_pos = m.views[1].unit(bear).expect("bear").pos;
        let dx = bear_pos.x.to_int() - ARENA.x.to_int();
        let dy = bear_pos.y.to_int() - ARENA.y.to_int();
        // Place Lone Druid directly behind Spirit Bear along the Hoodwink -> Bear line.
        let druid_pos = Vec2::from_ints(bear_pos.x.to_int() + dx, bear_pos.y.to_int() + dy);
        m.teleport(1, druid_pos);
        m.unit_order(
            1,
            bear,
            Order::Move {
                target: Target::None,
            },
        );
        m.order(
            1,
            Order::Move {
                target: Target::None,
            },
        );
        m.wait(5);

        m.clear_events();
        let druid_id = m.hero(1).id;
        let druid_hp_before = m.hero(1).hp;
        let bear_hp_before = m.views[1].unit(bear).expect("bear").hp;
        m.cast(0, AbilityId::HOODWINK_SHARPSHOOTER, Target::Pos(druid_pos));
        m.wait(180); // full charge (5s max) + bolt flight

        let bear_hp_after = m.views[1].unit(bear).expect("bear").hp;
        let druid_hp_after = m.hero(1).hp;
        let bear_hp_lost = bear_hp_before - bear_hp_after;
        let druid_dmg: i32 = m.events[1]
            .iter()
            .filter_map(|e| match e {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: Some(Inflictor::Ability(AbilityId::HOODWINK_SHARPSHOOTER)),
                    ..
                } if *target == druid_id => Some(*amount),
                _ => None,
            })
            .sum();
        assert!(
            bear_hp_lost >= 350,
            "setup: Sharpshooter bolt must hit Spirit Bear for full hero damage (hp {bear_hp_before} -> {bear_hp_after}, lost={bear_hp_lost})"
        );
        // Dota 7.41+: "Since Spirit Bear is considered a true hero, the projectile will stop on impact with it."
        assert!(
            druid_dmg == 0 && druid_hp_after >= druid_hp_before,
            "Sharpshooter must stop upon hitting Spirit Bear instead of piercing through to hit Lone Druid behind it (druid_dmg={druid_dmg}, druid HP {druid_hp_before} -> {druid_hp_after})"
        );
    }

    // -------------------------------------------------------------------------
    // S13-09: Marci — Rebound initial dash can be disjointed
    // -------------------------------------------------------------------------
    #[test]
    fn s13_09_marci_rebound_initial_dash_can_be_disjointed() {
        let mut m = Match::duel(HeroId::MARCI, HeroId::AXE);
        m.cheat(0, Cheat::ToggleUpgrade { scepter: false }); // Shard allows enemy Rebound
        m.learn(0, AbilityId::MARCI_REBOUND);
        let blink = m.give_key(1, "item_blink");
        m.teleport(0, ARENA);
        // Place Axe at 450u (inside L1 Rebound cast range) and hold both heroes so neither
        // auto-walks before or after the Blink disjoint.
        m.teleport(1, ARENA + Vec2::from_ints(450, 0));
        let blink_dest = ARENA + Vec2::from_ints(450, 350);
        // Pre-face Axe toward blink_dest so Blink fires immediately without multi-tick turning.
        m.order(
            1,
            Order::Move {
                target: Target::Pos(ARENA + Vec2::from_ints(450, 30)),
            },
        );
        m.order(
            0,
            Order::Move {
                target: Target::None,
            },
        );
        m.wait(5);
        m.order(
            1,
            Order::Move {
                target: Target::None,
            },
        );
        m.wait(1);

        let target = m.target(0, 1);
        let landing = ARENA + Vec2::from_ints(750, 0);
        m.cast(
            0,
            AbilityId::MARCI_REBOUND,
            Target::VectorUnit {
                unit: match target {
                    Target::Unit(id) => id,
                    _ => unreachable!(),
                },
                end: landing,
            },
        );
        // Cast point is 0.1s (3 ticks); after 5 ticks Marci is mid-ReboundDash at 1700 u/s (~113u)
        // and still ~330u away from Axe.
        m.wait(5);
        let marci_mid = m.hero(0).pos;
        assert!(
            marci_mid.x > ARENA.x + Fixed::from_int(50)
                && marci_mid.x < ARENA.x + Fixed::from_int(300),
            "setup: Marci must be mid-Rebound dash before Blink disjoint (marci_mid={marci_mid:?})"
        );

        // Axe blinks 350u sideways (well inside the 700u target_abort_distance!) to disjoint.
        let axe_hp_before = m.hero(1).hp;
        m.clear_events();
        m.use_item(1, blink, Target::Pos(blink_dest));
        m.wait(2);
        assert!(
            m.hero(1).pos.within(blink_dest, rules::units(32)),
            "setup: Axe must Blink to {blink_dest:?} (at {:?})",
            m.hero(1).pos
        );
        // Hold both heroes after Blink so post-disjoint auto-aggro cannot confound HP/position checks.
        m.order(
            0,
            Order::Move {
                target: Target::None,
            },
        );
        m.order(
            1,
            Order::Move {
                target: Target::None,
            },
        );
        m.wait(45);

        let rebound_dmg: i32 = m.events[0]
            .iter()
            .filter_map(|ev| match ev {
                EventKind::Damaged {
                    inflictor: Some(Inflictor::Ability(AbilityId::MARCI_REBOUND)),
                    amount,
                    ..
                } => Some(*amount),
                _ => None,
            })
            .sum();
        // Dota: "Marci's initial run to her target unit can be disjointed."
        assert_eq!(
            rebound_dmg, 0,
            "Blinking during Marci's Rebound initial dash must disjoint it (rebound_dmg={rebound_dmg})"
        );
        assert!(
            m.hero(1).hp >= axe_hp_before,
            "Blinking during Marci's Rebound initial dash must disjoint it (Axe HP {axe_hp_before} -> {})",
            m.hero(1).hp
        );
        assert!(
            m.hero(0).pos.within(marci_mid, rules::units(120))
                && !m.hero(0).pos.within(blink_dest, rules::units(250))
                && !m.hero(0).pos.within(landing, rules::units(250)),
            "Disjointed Rebound must abort mid-dash instead of chasing to Axe or landing (mid={marci_mid:?}, marci={:?}, axe={:?})",
            m.hero(0).pos,
            m.hero(1).pos
        );
    }

    // -------------------------------------------------------------------------
    // S13-10: Mars — Spear of Mars impale stun must reveal invisible targets
    // -------------------------------------------------------------------------
    #[test]
    fn s13_10_mars_spear_stun_reveals_invisible_targets() {
        let mut m = Match::duel(HeroId::MARS, HeroId::BOUNTY_HUNTER);
        m.learn(0, AbilityId::MARS_SPEAR);
        m.learn(1, AbilityId::SHADOW_WALK);
        let branch = m.give_key(0, "item_branches");
        m.teleport(0, MID_OPEN + Vec2::from_ints(200, 0));
        m.wait(3);
        // Plant a tree at MID_OPEN + (360, 0) behind Bounty Hunter so Spear impales him onto it.
        m.use_item(0, branch, Target::Pos(MID_OPEN + Vec2::from_ints(360, 0)));
        m.wait(10);
        assert!(
            !m.views[0].planted_trees.is_empty(),
            "setup: Iron Branch tree planted behind Bounty Hunter"
        );
        m.teleport(0, MID_OPEN + Vec2::from_ints(-700, 0));
        m.teleport(1, MID_OPEN + Vec2::from_ints(200, 0));
        m.order(
            0,
            Order::Move {
                target: Target::None,
            },
        );
        m.order(
            1,
            Order::Move {
                target: Target::None,
            },
        );
        m.wait(3);

        // Bounty Hunter turns invisible via Shadow Walk (1.0s fade -> 30 ticks; lasts 20s).
        m.cast(1, AbilityId::SHADOW_WALK, Target::None);
        m.wait(45);
        m.teleport(0, MID_OPEN);
        m.wait(3);
        assert!(
            !m.views[0]
                .units
                .iter()
                .any(|u| u.hero == Some(HeroId::BOUNTY_HUNTER)),
            "setup: Bounty Hunter must be invisible to Mars in WorldView before Spear hits"
        );

        m.cast(
            0,
            AbilityId::MARS_SPEAR,
            Target::Pos(MID_OPEN + Vec2::from_ints(400, 0)),
        );
        for _ in 0..35 {
            if m.has_effect(1, EffectId::MARS_SPEAR_STUN) {
                break;
            }
            m.wait(1);
        }
        assert!(
            m.has_effect(1, EffectId::MARS_SPEAR_STUN),
            "setup: invisible Bounty Hunter must be impaled and stunned by Spear of Mars"
        );

        // Dota: "Spear of Mars can hit invisible units and reveals them if they are stunned."
        assert!(
            m.views[0]
                .units
                .iter()
                .any(|u| u.hero == Some(HeroId::BOUNTY_HUNTER)),
            "Spear of Mars impale stun must reveal the invisible victim in Mars's WorldView"
        );
    }

    // -------------------------------------------------------------------------
    // S13-11: Mars — Shard Spear burning trail must linger DoT after leaving the trail
    // -------------------------------------------------------------------------
    #[test]
    fn s13_11_mars_shard_spear_trail_does_not_stack_and_lingers_dot() {
        let mut m = Match::duel(HeroId::MARS, HeroId::AXE);
        m.cheat(0, Cheat::ToggleUpgrade { scepter: false }); // Aghanim's Shard
        m.learn(0, AbilityId::MARS_SPEAR);
        m.teleport(0, ARENA);
        // Place Axe 160u off the spear's center line (> 125 width + 24 hull = 149u) so the spear
        // misses Axe while Axe stands inside overlapping 200u Shard burning trail zones.
        m.teleport(1, ARENA + Vec2::from_ints(300, 160));
        m.order(
            0,
            Order::Move {
                target: Target::None,
            },
        );
        m.order(
            1,
            Order::Move {
                target: Target::None,
            },
        );
        m.wait(5);

        m.cast(
            0,
            AbilityId::MARS_SPEAR,
            Target::Pos(ARENA + Vec2::from_ints(900, 0)),
        );
        m.wait(25); // Spear passes and lays Shard trail zones
        assert!(
            !m.has_effect(1, EffectId::MARS_SPEAR_IMPALE),
            "setup: Spear must miss Axe at 160u lateral offset"
        );
        assert!(
            m.has_effect(1, EffectId::MARS_SPEAR_BURN),
            "setup: Axe must stand in Mars Shard burning trail"
        );

        // Move Axe out of the trail (550u off-line: outside 224u trail reach, inside Mars vision so
        // MARS_SPEAR inflictor is not fog-redacted), then measure the full 2.0s (60-tick) linger.
        m.teleport(1, ARENA + Vec2::from_ints(300, 550));
        m.order(
            1,
            Order::Move {
                target: Target::None,
            },
        );
        m.clear_events();
        m.wait(65); // full 2.0s linger (60t) + 5t post-expiry -> exact 4 half-second pulses

        let linger_pulses: Vec<i32> = m.events[1]
            .iter()
            .filter_map(|ev| match ev {
                EventKind::Damaged {
                    inflictor: Some(Inflictor::Ability(AbilityId::MARS_SPEAR)),
                    amount,
                    ..
                } if *amount > 0 => Some(*amount),
                _ => None,
            })
            .collect();
        assert_eq!(
            linger_pulses.len(),
            4,
            "Mars Shard burning trail DoT must linger for exact 2.0s (4 half-second pulses) after leaving the trail, got {linger_pulses:?}"
        );
        assert!(
            !m.has_effect(1, EffectId::MARS_SPEAR_BURN),
            "Mars Shard burning trail debuff must expire after the 2.0s linger window"
        );
    }

    // -------------------------------------------------------------------------
    // S13-12: Mars — Bulwark active must not redirect attacks aimed at allies in front of Mars
    // -------------------------------------------------------------------------
    #[test]
    fn s13_12_mars_bulwark_active_does_not_redirect_attacks_at_allies_in_front() {
        let mut m = Match::new(
            &[HeroId::MARS, HeroId::AXE, HeroId::DROW_RANGER],
            &[Team::Radiant, Team::Radiant, Team::Dire],
        );
        m.learn(0, AbilityId::BULWARK);
        // Mars at 0 facing East; allied Axe stands 300u IN FRONT (East) of Mars (>100u close range);
        // enemy Drow Ranger stands 650u East shooting allied Axe.
        m.teleport(0, ARENA);
        m.teleport(1, ARENA + Vec2::from_ints(300, 0));
        m.teleport(2, ARENA + Vec2::from_ints(650, 0));
        m.order(
            0,
            Order::Move {
                target: Target::Pos(ARENA + Vec2::from_ints(50, 0)),
            },
        );
        m.wait(10);
        m.order(
            0,
            Order::Move {
                target: Target::None,
            },
        );
        m.cast(0, AbilityId::BULWARK, Target::None);
        m.wait(3);
        assert!(
            m.has_effect(0, EffectId::MARS_BULWARK_ACTIVE),
            "setup: Mars Bulwark active must be toggled on"
        );

        let axe_hp_before = m.hero(1).hp;
        let mars_hp_before = m.hero(0).hp;
        let axe_target = m.target(2, 1);
        m.order(2, Order::Attack { target: axe_target });
        m.wait(90);

        // Dota: "Redirect only works if the projectile targets are in a cone behind Mars or within 100 range of him."
        assert_eq!(
            m.hero(0).hp,
            mars_hp_before,
            "Bulwark active must not redirect projectiles aimed at an ally standing 300u in front of Mars (Mars HP {mars_hp_before} -> {})",
            m.hero(0).hp
        );
        assert!(
            m.hero(1).hp < axe_hp_before,
            "Enemy attacks must land on the allied hero standing in front of Mars"
        );
    }

    // -------------------------------------------------------------------------
    // S13-13: Monkey King — Boundless Strike ignores UnitKind::Tormentor
    // -------------------------------------------------------------------------
    #[test]
    fn s13_13_monkey_king_boundless_strike_hits_tormentor() {
        let mut m = Match::duel(HeroId::MONKEY_KING, HeroId::AXE);
        m.learn(0, AbilityId::BOUNDLESS_STRIKE);
        m.give_key(0, "item_rapier"); // large physical strike so shield damage is unmistakable
        // Re-enable spawns and jump to 15:00 so Tormentor spawns at TORMENTOR_DAY_CHASM, then
        // wait past its 102-tick relocation (or check whichever chasm it stands at).
        m.cheat(0, Cheat::CreepSpawning { on: true });
        m.cheat(0, Cheat::StartGame);
        m.cheat(0, Cheat::SetGameTime { seconds: 900 });
        m.wait(5);
        m.teleport(0, bota_core::TORMENTOR_DAY_CHASM + Vec2::from_ints(-250, 0));
        m.order(
            0,
            Order::Move {
                target: Target::None,
            },
        );
        m.wait(5);
        if !m.views[0]
            .units
            .iter()
            .any(|u| u.kind == UnitKind::Tormentor)
        {
            m.teleport(
                0,
                bota_core::TORMENTOR_NIGHT_CHASM + Vec2::from_ints(250, 0),
            );
            m.order(
                0,
                Order::Move {
                    target: Target::None,
                },
            );
            m.wait(5);
        }

        let tormentor = m.views[0]
            .units
            .iter()
            .find(|u| u.kind == UnitKind::Tormentor)
            .expect("setup: Tormentor spawned at 15:00")
            .id;
        let tpos = m.views[0].unit(tormentor).expect("tormentor").pos;
        m.clear_events();

        m.cast(0, AbilityId::BOUNDLESS_STRIKE, Target::Pos(tpos));
        m.wait(30);

        // Boundless Strike must hit Tormentor (dealing attack damage to its shield/HP and triggering Reflect).
        let hit_tormentor = m.events[0].iter().any(|ev| {
            matches!(
                ev,
                EventKind::Damaged {
                    target,
                    inflictor: Some(Inflictor::Ability(AbilityId::BOUNDLESS_STRIKE)),
                    ..
                } if *target == tormentor
            )
        });
        assert!(
            hit_tormentor,
            "Monkey King Boundless Strike must hit UnitKind::Tormentor (received 0 Boundless Strike damage events on Tormentor)"
        );
    }

    // -------------------------------------------------------------------------
    // S13-14: Monkey King — Changing of the Guard (Transfiguration) disjoints projectiles
    // -------------------------------------------------------------------------
    #[test]
    fn s13_14_monkey_king_transfiguration_disjoints_projectiles() {
        let mut m = Match::duel(HeroId::MONKEY_KING, HeroId::VENGEFUL_SPIRIT);
        m.learn(0, AbilityId::WUKONGS_COMMAND);
        m.learn(1, AbilityId::MAGIC_MISSILE);
        m.teleport(0, ARENA);
        // Place Vengeful Spirit at 600u (inside 650 Magic Missile cast range; 1350 u/s flight =
        // ~13 ticks > Transfiguration's 0.3s = 9-tick cast point) and hold both heroes.
        m.teleport(1, ARENA + Vec2::from_ints(600, 0));
        m.order(
            0,
            Order::Move {
                target: Target::None,
            },
        );
        m.order(
            1,
            Order::Move {
                target: Target::None,
            },
        );
        m.wait(5);

        // Cast Wukong's Command centered on Monkey King so soldiers spawn around ARENA.
        m.cast(0, AbilityId::WUKONGS_COMMAND, Target::Pos(ARENA));
        m.wait(65); // past 1.0s cast point (30t) + 1.0s initial Transfiguration cooldown (30t)

        // Reset positions (casting clears hold/auto-aggro) so Vengeful Spirit fires Magic Missile
        // from 620u (1350 u/s -> ~14 ticks flight > Transfiguration's 0.3s = 9-tick cast point).
        m.teleport(0, ARENA);
        m.teleport(1, ARENA + Vec2::from_ints(620, 0));
        m.order(
            0,
            Order::Move {
                target: Target::None,
            },
        );
        m.order(
            1,
            Order::Move {
                target: Target::None,
            },
        );
        m.wait(2);

        // Vengeful Spirit fires Magic Missile (disjointable tracking projectile, 1350 speed).
        let mk_target = m.target(1, 0);
        let mk_hp_before = m.hero(0).hp;
        m.clear_events();
        m.cast(1, AbilityId::MAGIC_MISSILE, mk_target);
        // Wait until the exact tick Magic Missile launches so full ~14-tick flight remains.
        let mut missile_launched = false;
        for _ in 0..20 {
            m.wait(1);
            if m.views[0]
                .projectiles
                .iter()
                .any(|p| p.inflictor == Some(Inflictor::Ability(AbilityId::MAGIC_MISSILE)))
            {
                missile_launched = true;
                break;
            }
        }
        assert!(
            missile_launched,
            "setup: Magic Missile projectile must be mid-flight before Transfiguration"
        );

        // Monkey King uses Changing of the Guard to swap with the inner-ring soldier straight
        // ahead at (300, 0) while Magic Missile is still ~13 ticks from impact.
        m.cast(
            0,
            AbilityId::TRANSFIGURATION,
            Target::Pos(ARENA + Vec2::from_ints(300, 0)),
        );
        m.wait(12); // past 0.3s Transfiguration cast point (9t)
        assert!(
            m.has_effect(0, EffectId::WUKONGS_COMMAND_SOLDIER),
            "setup: Transfiguration must execute and swap Monkey King into a soldier"
        );
        assert!(
            !m.views[0]
                .projectiles
                .iter()
                .any(|p| p.inflictor == Some(Inflictor::Ability(AbilityId::MAGIC_MISSILE))),
            "Changing of the Guard (Transfiguration) must disjoint Magic Missile immediately on swap"
        );
        m.wait(45); // wait past both missile arrival and 1.5s transfiguration duration

        let missile_dmg: i32 = m.events[0]
            .iter()
            .filter_map(|ev| match ev {
                EventKind::Damaged {
                    inflictor: Some(Inflictor::Ability(AbilityId::MAGIC_MISSILE)),
                    amount,
                    ..
                } => Some(*amount),
                _ => None,
            })
            .sum();
        // Dota 7.41+: "Monkey King disjoints projectiles upon transformation."
        assert_eq!(
            missile_dmg, 0,
            "Changing of the Guard (Transfiguration) must disjoint Magic Missile (missile_dmg={missile_dmg})"
        );
        assert!(
            m.hero(0).hp >= mk_hp_before,
            "Changing of the Guard (Transfiguration) must disjoint incoming tracking projectiles (MK HP {mk_hp_before} -> {})",
            m.hero(0).hp
        );
    }

    // -------------------------------------------------------------------------
    // S13-15: Monkey King — Tree Dance leap must be interrupted by Root
    // -------------------------------------------------------------------------
    #[test]
    fn s13_15_monkey_king_tree_dance_leap_interrupted_by_root() {
        let mut m = Match::duel(HeroId::MONKEY_KING, HeroId::CRYSTAL_MAIDEN);
        m.learn(0, AbilityId::TREE_DANCE);
        m.learn(1, AbilityId::FROSTBITE);
        let branch1 = m.give_key(0, "item_branches");
        // Keep Crystal Maiden far away during Tree A perch so her attacks do not trigger
        // Tree Dance's 3.0s player-damage cooldown.
        m.teleport(0, MID_OPEN);
        m.teleport(1, MID_OPEN + Vec2::from_ints(1200, 0));
        m.wait(5);

        let tree_a = MID_OPEN + Vec2::from_ints(-180, 0);
        let tree_b = MID_OPEN + Vec2::from_ints(320, 0);
        m.teleport(0, MID_OPEN);
        m.wait(2);
        m.use_item(0, branch1, Target::Pos(tree_a));
        m.wait(15);
        m.teleport(0, MID_OPEN + Vec2::from_ints(180, 0));
        m.wait(2);
        let branch2 = m.give_key(0, "item_branches");
        m.use_item(0, branch2, Target::Pos(tree_b));
        m.wait(20);
        assert_eq!(
            m.views[0].planted_trees.len(),
            2,
            "setup: both Iron Branch trees must be planted in open mid"
        );
        m.teleport(0, MID_OPEN + Vec2::from_ints(-300, 0));
        m.wait(3);

        // Perch on Tree A first and wait past Tree Dance's cooldown.
        m.cast(0, AbilityId::TREE_DANCE, Target::Pos(tree_a));
        m.wait(80);
        assert!(
            m.has_effect(0, EffectId::TREE_DANCE_PERCH),
            "setup: Monkey King must be perched on Tree A"
        );

        // Bring Crystal Maiden into Frostbite range right as Monkey King leaps to Tree B.
        m.cast(0, AbilityId::TREE_DANCE, Target::Pos(tree_b));
        m.teleport(1, MID_OPEN + Vec2::from_ints(100, 150));
        m.wait(3);
        let mk_target = m.target(1, 0);
        m.cast(1, AbilityId::FROSTBITE, mk_target);
        m.wait(35);

        // Dota 7.41+: "Leaping between trees can now be interrupted by Roots and Leashes."
        assert!(
            !m.has_effect(0, EffectId::TREE_DANCE_PERCH),
            "Rooting Monkey King mid-Tree Dance leap must interrupt the leap instead of landing perched on Tree B"
        );
    }

    // -------------------------------------------------------------------------
    // S13-16: Techies — Blast Off! leap applies Root+Disarm, NOT self-stun (can cast spells mid-leap)
    // -------------------------------------------------------------------------
    #[test]
    fn s13_16_techies_blast_off_leap_allows_casting_spells_instead_of_self_stun() {
        let mut m = Match::duel(HeroId::TECHIES, HeroId::AXE);
        m.learn(0, AbilityId::BLAST_OFF);
        m.learn(0, AbilityId::REACTIVE_TAZER);
        m.teleport(0, ARENA);
        m.wait(5);

        m.cast(
            0,
            AbilityId::BLAST_OFF,
            Target::Pos(ARENA + Vec2::from_ints(800, 0)),
        );
        m.wait(35); // past 1.0s cast point -> mid 0.75s leap (22 ticks)
        assert!(
            m.has_effect(0, EffectId::BLAST_OFF_LEAP),
            "setup: Techies must be mid-Blast Off! leap"
        );

        // Dota 7.41+: "Techies are now rooted and disarmed instead of self-stunned during Blast Off's leap animation"
        let tazer_slot = m.slot(0, AbilityId::REACTIVE_TAZER);
        let techies_id = m.hero(0).id;
        let rejects = m.try_order(
            0,
            Order::Cast {
                slot: tazer_slot,
                target: Target::Unit(techies_id),
            },
        );
        m.wait(3);
        assert!(
            rejects.is_empty() && m.has_effect(0, EffectId::REACTIVE_TAZER),
            "Techies must be able to cast Reactive Tazer while leaping with Blast Off! (rejects: {rejects:?}, active: {})",
            m.has_effect(0, EffectId::REACTIVE_TAZER)
        );
    }

    // -------------------------------------------------------------------------
    // S13-17: Techies — Proximity Mine gold bounty is 15 (not pre-7.31d 25)
    // -------------------------------------------------------------------------
    #[test]
    fn s13_17_techies_proximity_mine_bounty_is_15_gold() {
        let mut m = Match::duel(HeroId::TECHIES, HeroId::DROW_RANGER);
        m.learn(0, AbilityId::PROXIMITY_MINES);
        m.cheat(
            0,
            Cheat::RefreshHero {
                spells: true,
                health: true,
            },
        );
        // Give Drow high attack speed and pre-face her West so she destroys the 1-pip mine
        // before its 1.0s priming fuse can detonate.
        for _ in 0..3 {
            m.give_key(1, "item_moon_shard");
        }
        m.teleport(0, ARENA);
        // Keep Drow outside mine radius while Techies plants and arms it.
        m.teleport(1, ARENA + Vec2::from_ints(900, 0));
        m.wait(5);

        let mine_pos = ARENA + Vec2::from_ints(200, 0);
        m.cast(0, AbilityId::PROXIMITY_MINES, Target::Pos(mine_pos));
        m.wait(5);
        // Move Techies far away so his 700-range attacks never touch Drow.
        m.teleport(0, ARENA + Vec2::from_ints(-1200, 0));
        m.wait(40); // finish 1.0s arming delay
        assert!(
            m.views[0]
                .units
                .iter()
                .any(|u| u.team == Team::Radiant && u.kind == UnitKind::WardCombat),
            "setup: Radiant must see its own planted Proximity Mine"
        );

        // Move Drow within 500u mine trigger radius facing West so the armed mine reveals itself.
        m.teleport(1, ARENA + Vec2::from_ints(320, 0));
        m.order(
            1,
            Order::Move {
                target: Target::Pos(ARENA + Vec2::from_ints(310, 0)),
            },
        );
        m.wait(3);
        let mine = m.views[1]
            .units
            .iter()
            .find(|u| u.team == Team::Radiant && u.kind == UnitKind::WardCombat)
            .expect("setup: priming Proximity Mine visible to Dire")
            .id;

        let drow_hp_before = m.hero(1).hp;
        m.order(
            1,
            Order::Attack {
                target: Target::Unit(mine),
            },
        );
        let mut kill_gold_delta = None;
        for _ in 0..20 {
            let gold_tick_before = m.views[1].players[1].gold.expect("setup: Dire gold");
            m.wait(1);
            if m.views[1].unit(mine).is_none() {
                let gold_tick_after = m.views[1].players[1].gold.expect("Dire gold");
                kill_gold_delta = Some(gold_tick_after - gold_tick_before);
                break;
            }
        }

        assert!(
            m.views[1].unit(mine).is_none(),
            "setup: Drow Ranger must have destroyed the Proximity Mine"
        );
        assert!(
            m.hero(1).hp >= drow_hp_before,
            "setup: mine must be destroyed by Drow's attack, not detonate on her (hp {} -> {})",
            drow_hp_before,
            m.hero(1).hp
        );
        // Dota 7.31d..7.42a (`npc_dota_techies_land_mine` BountyGoldMin/Max = 15): exact 15g on kill tick (pre-horn = 0 passive gold).
        let gained = kill_gold_delta.expect("mine kill tick observed");
        assert_eq!(
            gained, 15,
            "Destroying a Techies Proximity Mine must award exact 15 gold (gained {gained})"
        );
    }

    // -------------------------------------------------------------------------
    // S13-18: Skypiercer — Riposte must accelerate Disarm cooldown for enemy hero in Fog of War
    // -------------------------------------------------------------------------
    #[test]
    fn s13_18_skypiercer_riposte_activates_from_enemy_hero_in_fog_of_war() {
        let mut m = Match::duel(HeroId::AXE, HeroId::PUDGE);
        let skypiercer = m.give_key(0, "item_skypiercer");
        m.teleport(0, MID_OPEN + Vec2::from_ints(-110, 0));
        m.teleport(1, MID_OPEN + Vec2::from_ints(150, 0));
        m.order(
            0,
            Order::Move {
                target: Target::None,
            },
        );
        m.order(
            1,
            Order::Move {
                target: Target::None,
            },
        );
        m.wait(5);

        // Cast Skypiercer Disarm (15s = 450 ticks CD) on Pudge while visible.
        let pudge_target = m.target(0, 1);
        m.use_item(0, skypiercer, pudge_target);
        m.wait(2);
        let cd_start = m.hero(0).items[usize::from(skypiercer.0)]
            .expect("skypiercer")
            .cooldown_left;
        assert!(
            cd_start >= 400,
            "setup: Skypiercer Disarm must be on ~15s cooldown (got {cd_start} ticks)"
        );

        // Plant a tree screen along X = MID_OPEN.x between Axe (-110, 0) and Pudge (+150, 0):
        // 260u apart (< 500u Riposte radius), with the trees occluding Pudge into Fog of War!
        for dy in [-128, 0, 128] {
            let b = m.give_key(0, "item_branches");
            m.use_item(0, b, Target::Pos(MID_OPEN + Vec2::from_ints(0, dy)));
            m.wait(15);
        }
        m.teleport(0, MID_OPEN + Vec2::from_ints(-110, 0));
        m.teleport(1, MID_OPEN + Vec2::from_ints(150, 0));
        m.order(
            0,
            Order::Move {
                target: Target::None,
            },
        );
        m.order(
            1,
            Order::Move {
                target: Target::None,
            },
        );
        m.wait(5);

        let pudge_visible = m.views[0]
            .units
            .iter()
            .any(|u| u.hero == Some(HeroId::PUDGE));
        assert!(
            !pudge_visible && m.hero(0).pos.within(m.hero(1).pos, rules::units(500)),
            "setup: Pudge must be within 500u of Axe in tree-occluded Fog of War (visible={pudge_visible}, dist_ok={}, trees={})",
            m.hero(0).pos.within(m.hero(1).pos, rules::units(500)),
            m.views[0].planted_trees.len()
        );

        let cd_before = m.hero(0).items[usize::from(skypiercer.0)]
            .expect("skypiercer")
            .cooldown_left;
        m.wait(120); // 4.0s elapsed
        let cd_after = m.hero(0).items[usize::from(skypiercer.0)]
            .expect("skypiercer")
            .cooldown_left;
        let ticked = cd_before.saturating_sub(cd_after);

        // Dota 7.42a: Riposte (+125% cooldown acceleration -> 2.25x = 270 ticks in 4s) activates for
        // enemy heroes in Fog of War within 500 range.
        assert!(
            (268..=272).contains(&ticked),
            "Skypiercer Riposte must accelerate Disarm cooldown at 2.25x for enemy hero in Fog of War (expected 270 ticks elapsed in 4s, got {ticked})"
        );
    }

    // -------------------------------------------------------------------------
    // S13-20: Giant Wolf — Intimidate reduces TOTAL attack damage (including bonus green damage)
    // -------------------------------------------------------------------------
    #[test]
    fn s13_20_giant_wolf_intimidate_reduces_total_attack_damage_including_bonus() {
        let mut m = Match::duel(HeroId::AXE, HeroId::PUDGE);
        let helm = m.give_key(0, "item_helm_of_the_dominator");
        // Give Pudge Divine Rapier (+350 bonus green attack damage).
        m.give_key(1, "item_rapier");
        m.teleport(0, ARENA);
        m.teleport(1, ARENA + Vec2::from_ints(120, 0));
        m.wait(5);

        let rapier_dmg_before = m.hero(1).attack_damage;
        assert!(
            rapier_dmg_before >= 380,
            "setup: Pudge with Divine Rapier must have >= 380 total attack damage (got {rapier_dmg_before})"
        );

        m.cheat(
            0,
            Cheat::DemoSpawnUnit {
                unit: DemoUnit::Neutral {
                    id: NeutralKind::GiantWolf.id(),
                },
            },
        );
        m.wait(3);
        let wolf = m.views[0]
            .units
            .iter()
            .find(|u| u.neutral_creep == Some(NeutralKind::GiantWolf.id()))
            .expect("setup: Giant Wolf spawned")
            .id;
        m.use_item(0, helm, Target::Unit(wolf));
        m.wait(5);

        let intimidate_slot = m.unit_slot(0, wolf, AbilityId(32));
        m.unit_order(
            0,
            wolf,
            Order::Cast {
                slot: intimidate_slot,
                target: Target::None,
            },
        );
        m.wait(15);
        assert!(
            m.has_effect(1, EffectId(30)),
            "setup: Pudge must have Intimidate debuff"
        );

        // Dota 7.42a: Intimidate reduces TOTAL attack damage by 60% -> remaining == 40% (±2 rounding),
        // NOT ~360+ (only cutting base ~60 damage and leaving +350 Rapier untouched).
        let dmg_after = m.hero(1).attack_damage;
        let expected = rapier_dmg_before * 40 / 100;
        assert!(
            (expected - 1..=expected + 1).contains(&dmg_after),
            "Giant Wolf Intimidate must reduce total attack damage (base + bonus) by 60%: before={rapier_dmg_before}, expected {expected}±1, got {dmg_after}"
        );
    }

    // -------------------------------------------------------------------------
    // S13-21: Ancient Frog Mage — Water Bubble (Large) burst heal radius scales with AoE bonuses
    // -------------------------------------------------------------------------
    #[test]
    fn s13_21_ancient_frog_mage_water_bubble_large_heal_radius_scales_with_aoe() {
        let mut m = Match::new(
            &[HeroId::DOOM_BRINGER, HeroId::AXE, HeroId::PUDGE],
            &[Team::Radiant, Team::Radiant, Team::Dire],
        );
        m.cheat(0, Cheat::ToggleUpgrade { scepter: false }); // Shard -> Devour targets Ancients
        m.learn(0, AbilityId::DEVOUR);
        m.give_key(0, "item_gungir"); // Gleipnir: +75 AoE bonus -> 675 + 75 = 750u radius
        m.teleport(0, ARENA);
        // Wounded ally Axe stands 710u away: outside base 675u, inside boosted 750u.
        m.teleport(1, ARENA + Vec2::from_ints(710, 0));
        m.teleport(2, ARENA + Vec2::from_ints(2000, 0));
        m.wait(5);

        m.cheat(
            0,
            Cheat::DemoSpawnUnit {
                unit: DemoUnit::Neutral {
                    id: NeutralKind::AncientFrogMage.id(),
                },
            },
        );
        m.wait(3);
        let frog = m.views[0]
            .units
            .iter()
            .find(|u| u.neutral_creep == Some(NeutralKind::AncientFrogMage.id()))
            .expect("setup: Ancient Frog Mage spawned")
            .id;
        m.cast(0, AbilityId::DEVOUR, Target::Unit(frog));
        m.wait(15);

        // Place wounded ally Axe exactly 710u from Doom's actual post-Devour position:
        // outside base 675u, inside Gleipnir-boosted 750u.
        let doom_pos = m.hero(0).pos;
        m.teleport(1, doom_pos + Vec2::from_ints(710, 0));
        m.order(
            0,
            Order::Move {
                target: Target::None,
            },
        );
        m.order(
            1,
            Order::Move {
                target: Target::None,
            },
        );
        m.wait(3);

        let bubble_slot = m.slot(0, AbilityId(74)); // frogmen_water_bubble_large
        let doom_handle = m.hero(0).id;
        m.order(
            0,
            Order::Cast {
                slot: bubble_slot,
                target: Target::Unit(doom_handle),
            },
        );
        m.wait(15); // 0.3s cast point
        assert!(
            m.has_effect(0, EffectId(54)),
            "setup: Doom must wear Water Bubble (Large)"
        );

        // Wound Axe to 50% HP and break Doom's 210-HP magic bubble with 300 magical damage.
        m.cheat(
            1,
            Cheat::SetPools {
                health: 50,
                mana: 100,
            },
        );
        let axe_hp_before = m.hero(1).hp;
        m.cheat(
            0,
            Cheat::Damage {
                target: Target::Unit(doom_handle),
                amount: 400,
                kind: DamageKind::Magical,
            },
        );
        m.wait(5);
        assert!(
            !m.has_effect(0, EffectId(54)),
            "setup: Water Bubble must have burst from magic damage"
        );

        // Dota 7.41+: Water Bubble (Large) radius (675) is affected by AoE bonuses (+75 Gleipnir = 750).
        let healed = m.hero(1).hp - axe_hp_before;
        assert!(
            healed >= 80,
            "Water Bubble (Large) burst heal must reach an ally at 710u with +75 AoE bonus (healed={healed})"
        );
    }

    // -------------------------------------------------------------------------
    // S13-23: Live-vs-Replay Parity — EventKind::Died::assists mismatch for disguised killer
    // -------------------------------------------------------------------------
    #[test]
    fn s13_23_replay_team_projector_matches_live_died_assists_for_disguised_killer() {
        let mut m = Match::new(
            &[HeroId::MONKEY_KING, HeroId::AXE, HeroId::PUDGE],
            &[Team::Radiant, Team::Radiant, Team::Dire],
        );
        let manta = m.give_key(0, "item_manta");
        m.teleport(0, ARENA);
        m.teleport(1, ARENA + Vec2::from_ints(120, 0));
        m.teleport(2, ARENA + Vec2::from_ints(240, 0));
        m.wait(5);

        // Give Radiant Seat 0 illusions (making MK a disguised body), have Axe assist, then MK kills Pudge.
        m.use_item(0, manta, Target::None);
        m.wait(10);
        m.cheat(
            2,
            Cheat::SetPools {
                health: 10,
                mana: 100,
            },
        );
        let pudge_from_axe = m.target(1, 2);
        m.order(
            1,
            Order::Attack {
                target: pudge_from_axe,
            },
        );
        m.wait(20);
        m.order(
            1,
            Order::Move {
                target: Target::None,
            },
        );
        m.cheat(
            2,
            Cheat::SetPools {
                health: 1,
                mana: 100,
            },
        );
        m.clear_events();
        let pudge_from_mk = m.target(0, 2);
        m.order(
            0,
            Order::Attack {
                target: pudge_from_mk,
            },
        );
        m.wait(45);

        let live_died = m.events[2]
            .iter()
            .find_map(|ev| match *ev {
                EventKind::Died {
                    killer, assists, ..
                } => Some((killer, assists)),
                _ => None,
            })
            .expect("setup: Dire must observe Pudge's death event");

        let records = m.game.take_records();
        let mut projector = TeamProjector::new(Team::Dire);
        let mut replay_died = None;
        for rec in &records {
            if let Some(ServerMsg::Events { events, .. }) = projector.project_record(rec) {
                for ev in events {
                    if let EventKind::Died {
                        killer, assists, ..
                    } = ev
                    {
                        replay_died = Some((killer, assists));
                    }
                }
            }
        }
        let replay_died = replay_died.expect("setup: replay must contain Pudge's death event");
        assert_eq!(
            live_died.0, None,
            "setup: killer must be masked when Radiant hero has active illusions"
        );
        assert_eq!(
            live_died, replay_died,
            "Live Dire EventKind::Died (killer, assists) must match TeamProjector replay (live={live_died:?}, replay={replay_died:?})"
        );
    }

    // -------------------------------------------------------------------------
    // S13-26: Orders/Movement — Unit-targeted channels freeze sideways instead of finishing turn
    // -------------------------------------------------------------------------
    #[test]
    fn s13_26_unit_targeted_channel_finishes_turning_toward_target() {
        let mut m = Match::duel(HeroId::BANE, HeroId::AXE);
        m.learn(0, AbilityId::FIENDS_GRIP);
        // Face Bane strictly East first, then cast unit-targeted Fiend's Grip on Axe directly West (180 deg behind).
        m.teleport(0, MID_OPEN);
        m.teleport(1, MID_OPEN + Vec2::from_ints(-250, 0));
        m.order(
            1,
            Order::Move {
                target: Target::None,
            },
        );
        m.order(
            0,
            Order::Move {
                target: Target::Pos(MID_OPEN + Vec2::from_ints(200, 0)),
            },
        );
        m.wait(10);
        m.order(
            0,
            Order::Move {
                target: Target::None,
            },
        );
        m.wait(2);

        let axe_target = m.target(0, 1);
        let west = bota_core::facing_towards(m.hero(0).pos, m.hero(1).pos);
        assert!(
            angle_diff_brads(m.hero(0).facing, west) > 25_000,
            "setup: Bane must start facing roughly opposite Axe (facing={:?}, west={west:?})",
            m.hero(0).facing
        );

        m.cast(0, AbilityId::FIENDS_GRIP, axe_target);
        // Wait 1.5s into the 4.5s channel — plenty of time to finish turning at Bane's turn rate.
        m.wait(45);
        assert!(
            m.has_effect(1, EffectId::BANE_FIENDS_GRIP),
            "setup: Bane must still be channeling Fiend's Grip on Axe"
        );

        let remaining_err = angle_diff_brads(m.hero(0).facing, west);
        assert!(
            remaining_err < 1_000,
            "Unit-targeted channel must continue turning to face its target instead of freezing sideways (facing={:?}, target_angle={west:?}, diff_brads={remaining_err})",
            m.hero(0).facing
        );

        // Relocate the gripped target 250u North while Bane is mid-channel; Bane must turn
        // during the channel itself to converge within < 1,000 brads of the new angle.
        let north_pos = m.hero(0).pos + Vec2::from_ints(0, 250);
        m.teleport(1, north_pos);
        m.wait(20);
        assert!(
            m.has_effect(1, EffectId::BANE_FIENDS_GRIP),
            "setup: Bane must still be channeling Fiend's Grip after target relocation"
        );
        let north = bota_core::facing_towards(m.hero(0).pos, m.hero(1).pos);
        let north_err = angle_diff_brads(m.hero(0).facing, north);
        assert!(
            north_err < 1_000,
            "Unit-targeted channel must keep turning toward its target mid-channel (facing={:?}, north={north:?}, diff_brads={north_err})",
            m.hero(0).facing
        );
    }

    // -------------------------------------------------------------------------
    // S13-27: Orders — Order::Use (TP Scroll) bypasses ends_standing_order when interrupted
    // -------------------------------------------------------------------------
    #[test]
    fn s13_27_interrupted_tp_scroll_clears_prior_standing_move_order() {
        let mut m = Match::duel(HeroId::AXE, HeroId::PUDGE);
        m.teleport(0, ARENA);
        m.teleport(1, ARENA + Vec2::from_ints(300, 0));
        m.cheat(
            0,
            Cheat::RefreshHero {
                spells: true,
                health: false,
            },
        );
        m.wait(5);

        // Give Axe a standing Move order far East.
        let far_east = ARENA + Vec2::from_ints(1500, 0);
        m.order(
            0,
            Order::Move {
                target: Target::Pos(far_east),
            },
        );
        m.wait(3);

        // Axe begins channeling Town Portal Scroll to Radiant Fountain (Target::None).
        m.use_item(0, ItemSlot::TOWN_PORTAL, Target::None);
        m.wait(10);
        let pos_during_tp = m.hero(0).pos;

        // Interrupt Axe's TP channel with a brief 0.5s stun, then wait 1.5s after stun expires.
        let axe_handle = m.hero(0).id;
        m.cheat(
            0,
            Cheat::Stun {
                target: Target::Unit(axe_handle),
                ticks: 15,
            },
        );
        m.wait(60);

        // `bota_core::ends_standing_order` requires TP Scroll (`Order::Use`) to clear the prior Move order.
        let moved = m.hero(0).pos.x.to_int() - pos_during_tp.x.to_int();
        assert!(
            moved.abs() < 20,
            "Interrupted TP Scroll must have cleared the prior Move order so Axe stays put instead of resuming walking East (moved {moved}u)"
        );
    }

    // -------------------------------------------------------------------------
    // S13-28: Modifier Lifecycle — Replacing Soul Ring buff bypasses on_modifier_removed & leaks mana
    // -------------------------------------------------------------------------
    #[test]
    fn s13_28_soul_ring_replacement_deducts_previous_temporary_mana() {
        let mut m = Match::duel(HeroId::AXE, HeroId::PUDGE);
        m.cheat(0, Cheat::Levels { count: 15 }); // large mana pool so +340 temp mana doesn't cap
        let soul_ring = m.give_key(0, "item_soul_ring");
        m.wait(5);

        m.cheat(
            0,
            Cheat::SetPools {
                health: 100,
                mana: 20,
            },
        );
        let mana_baseline = m.hero(0).mana;

        // First Soul Ring (+170 temp mana for 10s), immediately clear cooldowns, second Soul Ring (+170 temp mana).
        m.use_item(0, soul_ring, Target::None);
        m.wait(2);
        let mana_after_first = m.hero(0).mana;
        assert!(
            mana_after_first >= mana_baseline + 165,
            "setup: first Soul Ring must grant +170 temporary mana (baseline={mana_baseline}, after_first={mana_after_first})"
        );
        m.cheat(
            0,
            Cheat::RefreshHero {
                spells: true,
                health: false,
            },
        );
        m.use_item(0, soul_ring, Target::None);
        m.wait(2);
        let mana_after_replace = m.hero(0).mana;
        // Replacing Soul Ring must deduct the first +170 before granting the second +170 (no +340 stack).
        assert!(
            mana_after_replace <= mana_baseline + 180,
            "Replacing active Soul Ring buff must deduct the first +170 immediately rather than stacking to +340 (baseline={mana_baseline}, after_replace={mana_after_replace})"
        );
        m.wait(330); // 11s: well past 10s Soul Ring expiry (normal Axe mana regen adds ~20-35 mana over 11s)

        // Expected: first +170 deducted on replacement and second +170 deducted on expiry -> only ~11s of natural regen.
        let mana_after = m.hero(0).mana;
        let max_expected_with_regen = mana_baseline + 50;
        assert!(
            mana_after <= max_expected_with_regen,
            "Replacing active Soul Ring buff must deduct both temporary mana grants by expiry (baseline={mana_baseline}, after_11s={mana_after}, expected <= {max_expected_with_regen})"
        );
    }
}
