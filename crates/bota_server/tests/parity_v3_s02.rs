//! Gameplay parity witnesses for Dota 7.42a build 6997 and order admission.

mod common;

use bota_client_core::order_legality::{OrderContext, Verdict};
use bota_client_core::{ClientSession, IssuedOrder, MatchStatic, SessionOptions};
use bota_core::{
    Catalogue, DOTA_ID, NeutralAbility, NeutralKind, item_by_key, map_of, rules, rules_for,
};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, HeroId, ItemId, ItemSlot, Order,
    OutgoingOrder, RejectReason, RulePreset, ServerMsg, SlotId, StatusFlags, Target, Team,
    UnitKind, UnitView, Vec2, WorldView,
};
use bota_server::local::LocalMatch;

const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

#[test]
fn a_refused_shift_order_preserves_the_previous_move_on_client_resume() {
    let config = common::match_config(DOTA_ID, &[Team::Radiant, Team::Dire]);
    let (mut game, mut opening) = LocalMatch::new(&config, &[]).expect("start fixture match");
    let ServerMsg::MatchStart { info } = opening[0].remove(0) else {
        panic!("fixture stream begins with MatchStart");
    };
    let mut session = ClientSession::seat(
        MatchStatic::new(&info).expect("fixture match terms"),
        SlotId(0),
        Some(HeroId::SHADOW_FIEND),
        SessionOptions::default(),
    )
    .expect("fixture session");
    for message in opening.swap_remove(0) {
        session
            .ingest(message, &mut ())
            .expect("receive opening tick");
    }
    let walk = Order::Move {
        target: Target::Pos(ARENA),
    };
    let walking = session.issue(IssuedOrder::hero(walk)).expect("issue walk");
    let stream = game.step(&[&[walking], &[]]).expect("apply walk");
    for message in stream.into_iter().next().expect("own stream") {
        assert!(!matches!(message, ServerMsg::OrderRejected { .. }));
        session.ingest(message, &mut ()).expect("receive walk tick");
    }

    let raze = Order::Cast {
        slot: AbilitySlot(0),
        target: Target::None,
    };
    let queued = session
        .issue(IssuedOrder::hero(raze).queued())
        .expect("issue queued Raze");
    let mut stream = game.step(&[&[queued], &[]]).expect("validate queued Raze");
    assert!(stream[0].iter().any(|message| {
        matches!(message, ServerMsg::OrderRejected { seq, reason: RejectReason::NotLearned } if *seq == queued.seq)
    }), "fixture unlearned Raze was refused");
    for message in stream.swap_remove(0) {
        session
            .ingest(message, &mut ())
            .expect("receive refusal tick");
    }
    assert!(session.own_hero().expect("fixture hero").queue.is_empty());
    let resumed: Vec<_> = session
        .resume()
        .expect("resume the seat")
        .into_iter()
        .map(|order| order.order)
        .collect();
    assert_eq!(
        resumed,
        [walk],
        "expected the accepted move to be re-issued after the refused Shift order"
    );
}

struct Match {
    game: LocalMatch,
    views: Vec<WorldView>,
    events: Vec<Vec<EventKind>>,
    rejected: Vec<Vec<(u32, RejectReason)>>,
    sequence: u32,
}

impl Match {
    fn new(picks: &[(Team, HeroId)]) -> Self {
        let teams: Vec<_> = picks.iter().map(|&(team, _)| team).collect();
        let mut config = common::match_config(DOTA_ID, &teams);
        config.immortal_heroes = false;
        config.neutral_items = true;
        for (pick, &(_, hero)) in config.picks.iter_mut().zip(picks) {
            pick.hero = hero;
        }
        let (game, opening) = LocalMatch::new(&config, &[]).expect("start fixture match");
        let mut scenario = Self {
            game,
            views: vec![WorldView::default(); picks.len()],
            events: vec![Vec::new(); picks.len()],
            rejected: vec![Vec::new(); picks.len()],
            sequence: 0,
        };
        scenario.record(opening);
        scenario.cheat(0, Cheat::CreepSpawning { on: false });
        for seat in 0..picks.len() {
            scenario.cheat(
                seat,
                Cheat::Teleport {
                    at: ARENA + Vec2::from_ints(160 * seat as i32, 0),
                },
            );
        }
        scenario.wait(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
        scenario
    }

    fn duel(radiant: HeroId, dire: HeroId) -> Self {
        Self::new(&[(Team::Radiant, radiant), (Team::Dire, dire)])
    }

    fn record(&mut self, streams: Vec<Vec<ServerMsg>>) {
        for (seat, stream) in streams.into_iter().enumerate() {
            for message in stream {
                match message {
                    ServerMsg::Snapshot { view } => self.views[seat] = view,
                    ServerMsg::Events { events, .. } => self.events[seat].extend(events),
                    ServerMsg::OrderRejected { seq, reason } => {
                        self.rejected[seat].push((seq, reason));
                    }
                    _ => {}
                }
            }
        }
    }

    fn send(&mut self, seat: usize, order: IssuedOrder) -> u32 {
        self.send_batch(seat, &[order]);
        self.sequence
    }

    fn send_batch(&mut self, seat: usize, batch: &[IssuedOrder]) {
        let seen = self.views[seat].tick;
        let outgoing: Vec<_> = batch
            .iter()
            .map(|order| {
                self.sequence += 1;
                OutgoingOrder {
                    seq: self.sequence,
                    seen,
                    unit: order.unit,
                    order: order.order,
                    queue: order.queue,
                }
            })
            .collect();
        let mut orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
        orders[seat] = &outgoing;
        let streams = self.game.step(&orders).expect("apply fixture order");
        self.record(streams);
    }

    fn order(&mut self, seat: usize, order: Order) {
        self.accept(seat, IssuedOrder::hero(order));
    }

    fn accept(&mut self, seat: usize, order: IssuedOrder) {
        let seq = self.send(seat, order);
        assert!(
            self.rejected[seat].iter().all(|(id, _)| *id != seq),
            "fixture order {order:?} was refused: {:?}",
            self.rejected[seat]
        );
    }

    fn wait(&mut self, ticks: u32) {
        let orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
        for _ in 0..ticks {
            let streams = self.game.step(&orders).expect("advance fixture tick");
            self.record(streams);
        }
    }

    fn cheat(&mut self, seat: usize, cheat: Cheat) {
        self.order(seat, Order::Cheat { cheat });
    }

    fn hero(&self, seat: usize) -> &UnitView {
        let view = &self.views[seat];
        let handle = view.players[seat].unit.expect("fixture hero handle");
        view.unit(handle).expect("fixture hero view")
    }

    fn target(&self, seat: usize, other: usize) -> Target {
        let hero = self.game.hero_of(other).expect("fixture target hero");
        Target::Unit(
            self.game
                .handle_of(seat, hero)
                .expect("fixture target is shown"),
        )
    }

    fn slot(&self, seat: usize, ability: AbilityId) -> AbilitySlot {
        let index = self
            .hero(seat)
            .abilities
            .iter()
            .position(|a| a.id == ability)
            .unwrap_or_else(|| panic!("fixture hero lacks {ability:?}"));
        AbilitySlot(index as u8)
    }

    fn learn(&mut self, seat: usize, ability: AbilityId) -> AbilitySlot {
        let slot = self.slot(seat, ability);
        self.cheat(seat, Cheat::LearnAbility { slot: slot.0 });
        assert_eq!(
            self.hero(seat).abilities[usize::from(slot.0)].level,
            Some(1)
        );
        slot
    }

    fn give(&mut self, seat: usize, item: ItemId) -> ItemSlot {
        self.cheat(seat, Cheat::Item { item });
        let index = self
            .hero(seat)
            .items
            .iter()
            .position(|slot| slot.is_some_and(|held| held.id == item))
            .unwrap_or_else(|| panic!("fixture hero lacks {item:?}"));
        ItemSlot(index as u8)
    }

    fn dominate(&mut self, kind: NeutralKind) -> EntityId {
        let dominator = self.give(0, ItemId::HELM_OF_THE_DOMINATOR);
        self.cheat(0, Cheat::SpawnNeutrals);
        let world = self.game.world();
        let creep = world
            .entities
            .iter()
            .find(|&unit| world.neutral.get(unit) == Some(&kind))
            .unwrap_or_else(|| panic!("fixture camp did not spawn {kind:?}"));
        let at = world.transform.get(creep).expect("neutral position").pos;
        self.cheat(
            0,
            Cheat::Teleport {
                at: at + Vec2::from_ints(180, 0),
            },
        );
        let mark = self.game.handle_of(0, creep).expect("neutral is visible");
        self.order(
            0,
            Order::Use {
                slot: dominator,
                target: Target::Unit(mark),
            },
        );
        self.wait(20);
        assert_eq!(
            self.views[0].unit(mark).expect("controlled neutral").owner,
            Some(SlotId(0))
        );
        mark
    }

    fn neutral_cast(&self, mark: EntityId, ability: NeutralAbility, target: Target) -> IssuedOrder {
        let index = self.views[0]
            .unit(mark)
            .expect("controlled neutral")
            .abilities
            .iter()
            .position(|a| a.id == ability.id())
            .expect("neutral ability slot");
        IssuedOrder {
            unit: Some(mark),
            ..IssuedOrder::hero(Order::Cast {
                slot: AbilitySlot(index as u8),
                target,
            })
        }
    }

    fn check(&self, seat: usize, order: Order) -> Verdict {
        let view = &self.views[seat];
        OrderContext::new(
            view,
            &view.players[seat],
            map_of(DOTA_ID),
            rules_for(DOTA_ID, RulePreset::Default),
            Catalogue::FULL,
            true,
        )
        .check(None, order, false)
    }
}

#[test]
fn a_stun_that_interrupts_epicenter_preserves_the_queued_burrowstrike() {
    let mut game = Match::duel(HeroId::SAND_KING, HeroId::AXE);
    let epicenter = game.learn(0, AbilityId::EPICENTER);
    let burrowstrike = game.learn(0, AbilityId::BURROWSTRIKE);
    game.order(
        0,
        Order::Cast {
            slot: epicenter,
            target: Target::None,
        },
    );
    assert_ne!(game.hero(0).statuses.bits & StatusFlags::CASTING, 0);
    let target = Target::Pos(game.hero(0).pos + Vec2::from_ints(300, 0));
    let seq = game.send(
        0,
        IssuedOrder::hero(Order::Cast {
            slot: burrowstrike,
            target,
        })
        .queued(),
    );
    assert_eq!(
        game.hero(0).queue.len(),
        1,
        "fixture queued Burrowstrike during cast point"
    );

    game.cheat(
        0,
        Cheat::Stun {
            target: Target::None,
            ticks: 30,
        },
    );
    game.wait(4);
    assert_ne!(game.hero(0).statuses.bits & StatusFlags::STUNNED, 0);
    assert_eq!(game.hero(0).statuses.bits & StatusFlags::CASTING, 0);
    assert_eq!(
        game.hero(0).queue.len(),
        1,
        "expected Burrowstrike to remain queued during stun, refusals for {seq}: {:?}",
        game.rejected[0]
    );
    // In the 7.42a server the queued Burrowstrike goes off once the stun ends (after Epicenter
    // is cast again), so give it four seconds.
    game.wait(4 * rules::TICKS_PER_SECOND);
    assert!(game.hero(0).abilities[usize::from(burrowstrike.0)].cooldown_left > 0);
}

#[test]
fn client_legality_cannot_certify_an_attack_on_a_teammates_dropped_item() {
    let mut game = Match::new(&[
        (Team::Radiant, HeroId::AXE),
        (Team::Radiant, HeroId::ANTIMAGE),
        (Team::Dire, HeroId::SVEN),
    ]);
    let diadem = item_by_key("item_diadem").expect("Diadem item ID");
    let slot = game.give(0, diadem);
    let at = game.hero(0).pos;
    game.order(
        0,
        Order::Put {
            slot,
            target: Target::Pos(at),
        },
    );
    game.wait(12);
    let loot = game.views[1]
        .loot
        .iter()
        .find(|loot| loot.item == diadem)
        .expect("fixture dropped Diadem is visible to the teammate");
    let order = Order::Attack {
        target: Target::Unit(loot.id),
    };
    let verdict = game.check(1, order);
    let seq = game.send(1, IssuedOrder::hero(order));
    assert_eq!(game.rejected[1], [(seq, RejectReason::WrongTargetKind)]);
    assert!(
        !verdict.is_legal(),
        "expected client legality to account for hidden loot ownership, got {verdict:?} while the server refused WrongTargetKind"
    );
}

#[test]
fn client_legality_refuses_patrol_while_axe_has_taunted_the_unit() {
    let mut game = Match::duel(HeroId::DRAGON_KNIGHT, HeroId::AXE);
    let call = game.learn(1, AbilityId::BERSERKERS_CALL);
    game.order(
        1,
        Order::Cast {
            slot: call,
            target: Target::None,
        },
    );
    game.wait(18);
    assert_ne!(game.hero(0).statuses.bits & StatusFlags::TAUNTED, 0);
    let order = Order::Patrol {
        to: game.hero(0).pos + Vec2::from_ints(400, 0),
    };
    let verdict = game.check(0, order);
    let seq = game.send(0, IssuedOrder::hero(order));
    assert_eq!(game.rejected[0], [(seq, RejectReason::Disabled)]);
    assert_eq!(
        verdict,
        Verdict::Illegal(RejectReason::Disabled),
        "expected the visible taunt to disable Patrol in client legality"
    );
}

#[test]
fn galvanized_gains_its_level_three_charge_while_storm_spirit_is_broken() {
    let measure = |break_before_level| {
        let mut game = Match::duel(HeroId::STORM_SPIRIT, HeroId::AXE);
        game.cheat(
            1,
            Cheat::Teleport {
                at: ARENA + Vec2::from_ints(110, 0),
            },
        );
        if break_before_level {
            let silver_edge = game.give(1, ItemId::SILVER_EDGE);
            game.order(
                1,
                Order::Use {
                    slot: silver_edge,
                    target: Target::None,
                },
            );
            game.wait(14);
            game.order(
                1,
                Order::Attack {
                    target: game.target(1, 0),
                },
            );
            for _ in 0..45 {
                if game.hero(0).statuses.bits & StatusFlags::BROKEN != 0 {
                    break;
                }
                game.wait(1);
            }
            assert_ne!(game.hero(0).statuses.bits & StatusFlags::BROKEN, 0);
        }
        game.cheat(0, Cheat::Levels { count: 2 });
        assert_eq!(game.hero(0).level, 3);
        assert_eq!(
            game.hero(0).statuses.bits & StatusFlags::BROKEN != 0,
            break_before_level
        );
        game.hero(0).mana_regen
    };
    let regular = measure(false);
    let broken = measure(true);
    assert_eq!(
        broken, regular,
        "expected level-three Galvanized regeneration {regular:?} during Break, got {broken:?}"
    );
}

#[test]
fn helm_of_the_hivemind_counts_the_spirit_bear_that_wears_its_copy() {
    let mut game = Match::duel(HeroId::LONE_DRUID, HeroId::AXE);
    let summon = game.slot(0, AbilityId::SPIRIT_BEAR);
    assert_eq!(game.hero(0).abilities[usize::from(summon.0)].level, Some(1));
    let helm = item_by_key("item_helm_of_the_hivemind").expect("Hivemind item ID");
    game.cheat(0, Cheat::SetGameTime { seconds: 3600 });
    game.cheat(0, Cheat::Madstone { amount: 1000 });
    for _ in 0..8 {
        let offer = game.events[0]
            .iter()
            .rev()
            .find_map(|event| match event {
                EventKind::NeutralCrafting(offer) if offer.slot == SlotId(0) => Some(offer),
                _ => None,
            })
            .expect("fixture crafting offer");
        let selection = offer.artifacts.iter().position(|&item| item == helm);
        game.order(
            0,
            Order::CraftNeutral {
                artifact: selection.unwrap_or(0) as u8,
                enchantment: 0,
            },
        );
        if selection.is_some() {
            break;
        }
    }
    assert_eq!(
        game.hero(0).neutral.expect("fixture neutral slot").artifact,
        helm
    );
    let before = game.hero(0).max_hp;
    game.order(
        0,
        Order::Cast {
            slot: summon,
            target: Target::None,
        },
    );
    game.wait(35);
    assert!(
        game.views[0].units.iter().any(|unit| {
            unit.kind == UnitKind::CreepHero
                && unit.owner == Some(SlotId(0))
                && unit.neutral.is_some_and(|slot| slot.artifact == helm)
        }),
        "fixture Spirit Bear received the copied Helm"
    );
    let after = game.hero(0).max_hp;
    // KV: 8% max health per wearer; one wearer shows 92%, two show 84% (nearest HP).
    let expected = (before * 84 * 2 + 92) / (92 * 2);
    assert!(
        after == expected,
        "expected about {expected} max HP with two Helm wearers, got {after} HP ({before} with only the druid)"
    );
}

#[test]
fn wildkin_tornado_channels_then_expires_five_seconds_after_stop() {
    let mut game = Match::duel(HeroId::AXE, HeroId::SVEN);
    let mark = game.dominate(NeutralKind::Wildkin);
    let at = game.views[0].unit(mark).expect("caster in view").pos;
    let cast = game.neutral_cast(mark, NeutralAbility::Tornado, Target::Pos(at));
    game.accept(0, cast);
    game.wait(32);
    let world = game.game.world();
    let tornado = world
        .entities
        .iter()
        .find(|&unit| world.neutral.get(unit) == Some(&NeutralKind::WildkinTornado))
        .expect("fixture channel summoned a Tornado");
    let tornado = game
        .game
        .handle_of(0, tornado)
        .expect("controlled Tornado in view");

    let channelling = game.views[0]
        .unit(mark)
        .expect("caster in view")
        .statuses
        .bits
        & StatusFlags::CHANNELLING
        != 0;
    game.accept(
        0,
        IssuedOrder {
            unit: Some(mark),
            ..IssuedOrder::hero(Order::Move {
                target: Target::None,
            })
        },
    );
    assert_eq!(
        game.views[0]
            .unit(mark)
            .expect("caster in view")
            .statuses
            .bits
            & StatusFlags::CHANNELLING,
        0
    );
    let stopped_at = game.views[0].tick;
    // KV linger_duration 5 s: present through tick 149 after Stop, gone at tick 150.
    let linger = 5 * rules::TICKS_PER_SECOND;
    game.wait(linger - 1);
    let lingering = game.views[0].unit(tornado).is_some();
    game.wait(1);
    let present_at_linger = game.views[0].unit(tornado).is_some();
    assert_eq!(
        (channelling, lingering, present_at_linger),
        (true, true, false),
        "expected (channelling before Stop, present {} ticks after Stop, present {} ticks after Stop) = (true, true, false)",
        linger - 1,
        game.views[0].tick - stopped_at
    );
}

#[test]
fn controlled_wildkin_hurricane_accepts_an_allied_hero() {
    let mut game = Match::duel(HeroId::AXE, HeroId::SVEN);
    let wildkin = game.dominate(NeutralKind::EnragedWildkin);
    let hero = game.hero(0).id;
    let end = game.hero(0).pos + Vec2::from_ints(0, 400);
    let cast = game.neutral_cast(
        wildkin,
        NeutralAbility::Hurricane,
        Target::VectorUnit { unit: hero, end },
    );
    let seq = game.send(0, cast);
    game.wait(15);
    let refusal = game.rejected[0].iter().find(|(id, _)| *id == seq);
    assert_eq!(
        refusal, None,
        "expected Hurricane to accept the allied hero as its vector target"
    );
    let caster = game.views[0].unit(wildkin).expect("controlled Wildkin");
    assert!(
        caster
            .abilities
            .iter()
            .any(|a| { a.id == NeutralAbility::Hurricane.id() && a.cooldown_left > 0 }),
        "the accepted Hurricane should go off"
    );
}

#[test]
fn controlled_wildkin_hurricane_pushes_an_enemy_along_the_requested_vector() {
    let mut game = Match::duel(HeroId::AXE, HeroId::SVEN);
    let wildkin = game.dominate(NeutralKind::EnragedWildkin);
    let origin = game.views[0].unit(wildkin).expect("controlled Wildkin").pos;
    game.cheat(
        1,
        Cheat::Teleport {
            at: origin + Vec2::from_ints(230, 0),
        },
    );
    game.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    let Target::Unit(hero) = game.target(0, 1) else {
        unreachable!()
    };
    let start = game.hero(1).pos;
    let radial = start - origin;
    assert_ne!(
        radial,
        Vec2::ZERO,
        "fixture target stands beside the caster"
    );
    let perpendicular = Vec2 {
        x: -radial.y,
        y: radial.x,
    };
    let end = bota_core::point_along(start, start + perpendicular, rules::units(400));
    let cast = game.neutral_cast(
        wildkin,
        NeutralAbility::Hurricane,
        Target::VectorUnit { unit: hero, end },
    );
    game.accept(0, cast);
    game.wait(30);
    let landed = game.hero(1).pos;
    assert!(
        landed.within(end, bota_proto::Fixed::from_ratio(1, 10)),
        "expected Hurricane to move {start:?} toward {end:?}, got {landed:?}"
    );
}

#[test]
fn a_new_plague_ward_attacks_the_nearest_hero_before_a_nearer_lane_creep() {
    let mut game = Match::duel(HeroId::VENOMANCER, HeroId::AXE);
    let plague_ward = game.learn(0, AbilityId::PLAGUE_WARD);
    game.cheat(0, Cheat::StartGame);
    game.cheat(
        1,
        Cheat::Teleport {
            at: ARENA + Vec2::from_ints(450, 0),
        },
    );
    game.cheat(
        0,
        Cheat::CreateCreeps {
            enemy: true,
            at: ARENA + Vec2::from_ints(140, 0),
        },
    );
    let Target::Unit(hero) = game.target(0, 1) else {
        unreachable!()
    };
    let cast_at = game.hero(0).pos;
    game.order(
        0,
        Order::Cast {
            slot: plague_ward,
            target: Target::Pos(cast_at),
        },
    );
    game.wait(25);
    let ward = game.views[0]
        .units
        .iter()
        .find(|unit| {
            unit.effects
                .iter()
                .any(|effect| effect.id == EffectId::VENOMANCER_PLAGUE_WARD)
        })
        .expect("fixture ward deployed");
    let opponent = game.views[0]
        .unit(hero)
        .expect("enemy hero in ward's sight");
    assert!(ward.pos.within(opponent.pos, rules::units(600)));
    assert!(
        game.views[0].units.iter().any(|unit| {
            unit.team == Team::Dire
                && matches!(unit.kind, UnitKind::CreepMelee | UnitKind::CreepRanged)
                && unit.pos.distance_squared(ward.pos) < opponent.pos.distance_squared(ward.pos)
        }),
        "fixture places a hostile lane creep closer to the ward than the hero"
    );
    let first_victim = game.events[0]
        .iter()
        .find_map(|event| match event {
            EventKind::Damaged {
                source: Some(source),
                target,
                inflictor: None,
                ..
            } if *source == ward.id => Some(*target),
            _ => None,
        })
        .expect("fixture ward landed an attack");
    assert_eq!(
        first_victim, hero,
        "expected the new ward's first attack to land on the nearby enemy hero"
    );
}
