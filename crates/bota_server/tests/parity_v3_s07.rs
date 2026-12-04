//! Gameplay regressions from the build 6997 parity review.

mod common;

use bota_core::{DOTA_ID, NeutralAbility, NeutralKind, item_by_key, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, Fixed, HeroId, Inflictor,
    ItemSlot, Order, OutgoingOrder, RejectReason, ServerMsg, Target, Team, UnitView, Vec2,
    WorldView,
};
use bota_server::{game::OrderDelay, local::LocalMatch};

const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

struct Match {
    game: LocalMatch,
    views: Vec<Option<WorldView>>,
    events: Vec<Vec<EventKind>>,
}

impl Match {
    fn new(picks: &[(Team, HeroId)]) -> Self {
        Self::start(picks, false)
    }

    fn start(picks: &[(Team, HeroId)], neutral_items: bool) -> Self {
        let teams: Vec<_> = picks.iter().map(|&(team, _)| team).collect();
        let mut config = common::match_config(DOTA_ID, &teams);
        config.immortal_heroes = false;
        config.neutral_items = neutral_items;
        for (pick, &(_, hero)) in config.picks.iter_mut().zip(picks) {
            pick.hero = hero;
        }
        let (game, initial) =
            LocalMatch::new(&config, &[OrderDelay::NONE]).expect("start the local match");
        let mut scenario = Self {
            game,
            views: vec![None; teams.len()],
            events: vec![Vec::new(); teams.len()],
        };
        assert!(
            scenario.record(initial).is_empty(),
            "opening stream rejected an order"
        );
        scenario.cheat(0, Cheat::CreepSpawning { on: false });
        scenario
    }

    fn record(&mut self, streams: Vec<Vec<ServerMsg>>) -> Vec<RejectReason> {
        let mut rejections = Vec::new();
        for (seat, stream) in streams.into_iter().enumerate() {
            for message in stream {
                match message {
                    ServerMsg::Snapshot { view } => self.views[seat] = Some(view),
                    ServerMsg::Events { events, .. } => self.events[seat].extend(events),
                    ServerMsg::OrderRejected { reason, .. } => rejections.push(reason),
                    _ => {}
                }
            }
        }
        rejections
    }

    fn submit(&mut self, seat: usize, unit: Option<EntityId>, order: Order) -> Vec<RejectReason> {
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
        let streams = self.game.step(&orders).expect("advance order tick");
        self.record(streams)
    }

    fn issue(&mut self, seat: usize, unit: Option<EntityId>, order: Order) {
        let rejections = self.submit(seat, unit, order);
        assert!(
            rejections.is_empty(),
            "seat {seat} order {order:?} rejected: {rejections:?}"
        );
    }

    fn order(&mut self, seat: usize, order: Order) {
        self.issue(seat, None, order);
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

    fn advance_collecting_rejections(&mut self, ticks: u32) -> Vec<RejectReason> {
        let orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
        let mut rejections = Vec::new();
        for _ in 0..ticks {
            let streams = self.game.step(&orders).expect("advance idle tick");
            rejections.extend(self.record(streams));
        }
        rejections
    }

    fn advance(&mut self, ticks: u32) {
        let rejections = self.advance_collecting_rejections(ticks);
        assert!(
            rejections.is_empty(),
            "deferred orders rejected: {rejections:?}"
        );
    }

    fn view(&self, seat: usize) -> &WorldView {
        self.views[seat].as_ref().expect("seat snapshot")
    }

    fn hero(&self, seat: usize) -> &UnitView {
        let hero = self.view(seat).players[seat]
            .unit
            .expect("seat hero handle");
        self.view(seat).unit(hero).expect("own hero view")
    }

    fn target(&self, viewer: usize, owner: usize) -> Target {
        let hero = self.game.hero_of(owner).expect("seat hero");
        Target::Unit(self.game.handle_of(viewer, hero).expect("visible target"))
    }

    fn ability_slot(&self, seat: usize, ability: AbilityId) -> AbilitySlot {
        let position = self
            .hero(seat)
            .abilities
            .iter()
            .position(|entry| entry.id == ability)
            .unwrap_or_else(|| panic!("seat {seat} ability {ability:?} absent"));
        AbilitySlot(u8::try_from(position).expect("ability slot index"))
    }

    fn learn(&mut self, seat: usize, ability: AbilityId) {
        let slot = self.ability_slot(seat, ability);
        self.cheat(seat, Cheat::LearnAbility { slot: slot.0 });
    }

    fn cast(&mut self, seat: usize, ability: AbilityId, target: Target) {
        let slot = self.ability_slot(seat, ability);
        self.order(seat, Order::Cast { slot, target });
    }

    fn has_effect(&self, seat: usize, effect: EffectId) -> bool {
        self.hero(seat)
            .effects
            .iter()
            .any(|entry| entry.id == effect)
    }

    fn give(&mut self, seat: usize, key: &str) -> ItemSlot {
        let item = item_by_key(key).expect("item key in catalogue");
        self.cheat(seat, Cheat::Item { item });
        let slot = self
            .hero(seat)
            .items
            .iter()
            .position(|entry| entry.is_some_and(|entry| entry.id == item))
            .expect("given item in inventory");
        ItemSlot(u8::try_from(slot).expect("inventory slot"))
    }
}

fn east(distance: i32) -> Vec2 {
    ARENA + Vec2::from_ints(distance, 0)
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn tusk_can_pick_up_a_nearby_ally_after_snowball_starts_rolling() {
    let mut scenario = Match::new(&[
        (Team::Radiant, HeroId::TUSK),
        (Team::Radiant, HeroId::SVEN),
        (Team::Dire, HeroId::AXE),
    ]);
    scenario.place(0, ARENA);
    scenario.place(1, east(120));
    scenario.place(2, east(600));
    scenario.learn(0, AbilityId::SNOWBALL);
    scenario.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
    scenario.cast(0, AbilityId::SNOWBALL, scenario.target(0, 2));
    scenario.advance(10);
    assert!(scenario.has_effect(0, EffectId::TUSK_SNOWBALL_MOVEMENT));
    let start = scenario.hero(0).pos;
    scenario.cast(0, AbilityId::LAUNCH_SNOWBALL, Target::None);
    scenario.advance(2);
    assert_ne!(scenario.hero(0).pos, start, "Snowball has started rolling");
    assert!(scenario.has_effect(0, EffectId::TUSK_SNOWBALL_MOVEMENT));
    assert!(!scenario.has_effect(1, EffectId::TUSK_SNOWBALL_MOVEMENT));

    scenario.order(
        0,
        Order::Move {
            target: scenario.target(0, 1),
        },
    );
    assert!(
        scenario.has_effect(1, EffectId::TUSK_SNOWBALL_MOVEMENT),
        "expected Tusk's right-click to board nearby Sven during the roll. Sven remained outside Snowball"
    );
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn tusk_drinking_buddies_increases_the_allied_heros_movement_speed_by_thirty_percent() {
    let mut scenario = Match::new(&[
        (Team::Radiant, HeroId::TUSK),
        (Team::Radiant, HeroId::SVEN),
        (Team::Dire, HeroId::AXE),
    ]);
    scenario.place(0, ARENA);
    scenario.place(1, east(140));
    scenario.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    scenario.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
    let base = scenario.hero(1).move_speed;

    scenario.cast(0, AbilityId::DRINKING_BUDDIES, scenario.target(0, 1));
    scenario.advance(20);
    assert!(scenario.has_effect(1, EffectId::TUSK_DRINKING_BUDDIES_BUFF));
    // KV `movespeed_bonus` = 30 (%) on Sven's KV `MovementSpeed` 325: 422.5 exactly; only fixed-point rounding is tolerated.
    let expected = base.mul_ratio(130, 100);
    let actual = scenario.hero(1).move_speed;
    assert!(
        (actual - expected).abs() <= Fixed::from_ratio(1, 100),
        "Drinking Buddies should raise Sven's movement speed by 30% from {base:?} to {expected:?}. Got {actual:?}"
    );
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn tusk_tag_team_does_not_proc_on_another_heros_summoned_wolf_attack() {
    let mut scenario = Match::new(&[
        (Team::Radiant, HeroId::TUSK),
        (Team::Radiant, HeroId::LYCAN),
        (Team::Dire, HeroId::AXE),
    ]);
    scenario.place(0, ARENA);
    scenario.place(1, east(220));
    scenario.place(2, east(130));
    scenario.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
    scenario.learn(0, AbilityId::TAG_TEAM);
    scenario.learn(1, AbilityId::SUMMON_WOLVES);
    scenario.cast(1, AbilityId::SUMMON_WOLVES, Target::None);
    scenario.advance(20);
    let wolf = scenario
        .view(1)
        .units
        .iter()
        .find(|unit| {
            unit.effects
                .iter()
                .any(|effect| effect.id == EffectId::LYCAN_WOLF)
        })
        .expect("Lycan's summoned wolf")
        .id;

    scenario.cast(0, AbilityId::TAG_TEAM, Target::None);
    scenario.advance(4);
    let Target::Unit(axe) = scenario.target(1, 2) else {
        unreachable!()
    };
    assert!(
        scenario
            .view(1)
            .unit(axe)
            .expect("target in view")
            .effects
            .iter()
            .any(|effect| { effect.id == EffectId::TUSK_TAG_TEAM })
    );
    scenario.events[1].clear();
    scenario.issue(
        1,
        Some(wolf),
        Order::Attack {
            target: Target::Unit(axe),
        },
    );
    scenario.advance(65);
    let hits: Vec<_> = scenario.events[1]
        .iter()
        .filter_map(|event| match event {
            EventKind::Damaged {
                source: Some(source),
                target,
                inflictor,
                ..
            } if *source == wolf && *target == axe => Some(*inflictor),
            _ => None,
        })
        .collect();
    assert!(
        hits.contains(&None),
        "the ordered wolf must land an ordinary hit: {hits:?}"
    );
    let procs = hits
        .iter()
        .filter(|&&inflictor| inflictor == Some(Inflictor::Ability(AbilityId::TAG_TEAM)))
        .count();
    assert_eq!(
        procs, 0,
        "expected zero Tag Team damage packets from Lycan's wolf. Got {procs}"
    );
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn dominated_enraged_wildkin_pushes_allies_and_enemies_along_the_cast_vector() {
    let results = [0, 1].map(|seat| {
        let mut scenario = Match::new(&[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SVEN)]);
        scenario.cheat(0, Cheat::SpawnNeutrals);
        let world = scenario.game.world();
        let (wildkin, _) = world
            .neutral
            .iter()
            .find(|&(_, kind)| *kind == NeutralKind::EnragedWildkin)
            .expect("a camp spawned an Enraged Wildkin");
        let camp = world.transform.get(wildkin).expect("Wildkin position").pos;
        scenario.place(0, camp + Vec2::from_ints(-120, 0));
        let wildkin_id = scenario
            .game
            .handle_of(0, wildkin)
            .expect("Wildkin visible from its camp");
        let helm = scenario.give(0, "item_helm_of_the_dominator");
        scenario.order(
            0,
            Order::Use {
                slot: helm,
                target: Target::Unit(wildkin_id),
            },
        );
        scenario.advance(10);
        let wildkin = scenario
            .view(0)
            .unit(wildkin_id)
            .expect("the controlled Wildkin is visible");
        assert_eq!(
            wildkin.team,
            Team::Radiant,
            "Helm of the Dominator took control of the Wildkin"
        );
        let hurricane = NeutralAbility::Hurricane.id();
        let position = wildkin
            .abilities
            .iter()
            .position(|entry| entry.id == hurricane)
            .expect("the Enraged Wildkin has Hurricane");
        let slot = AbilitySlot(u8::try_from(position).expect("Hurricane slot"));
        scenario.issue(
            0,
            Some(wildkin_id),
            Order::Cheat {
                cheat: Cheat::Teleport { at: ARENA },
            },
        );
        scenario.place(seat, east(180));
        let Target::Unit(target) = scenario.target(0, seat) else {
            unreachable!()
        };
        let start = scenario.hero(seat).pos;
        let end = start + Vec2::from_ints(0, 400);
        let order = Order::Cast {
            slot,
            target: Target::VectorUnit { unit: target, end },
        };
        let mut rejections = scenario.submit(0, Some(wildkin_id), order);
        rejections.extend(scenario.advance_collecting_rejections(60));
        (rejections, scenario.hero(seat).pos - start)
    });
    assert!(
        results.iter().all(|(rejections, _)| rejections.is_empty()),
        "both allied and enemy vector orders must be accepted: {results:?}"
    );
    assert!(
        results.iter().all(|(_, displacement)| displacement
            .within(Vec2::from_ints(0, 400), Fixed::from_ratio(1, 100))),
        "both targets must move 400 units north: {results:?}"
    );
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn brick_drains_marcis_shared_bodyguard_barrier_before_dealing_its_physical_damage() {
    let mut scenario = Match::start(
        &[
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::MARCI),
            (Team::Dire, HeroId::SVEN),
        ],
        true,
    );
    scenario.place(0, ARENA);
    scenario.place(1, east(340));
    scenario.place(2, east(250));
    scenario.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
    scenario.learn(1, AbilityId::MARCI_BODYGUARD);
    scenario.learn(1, AbilityId::MARCI_BODYGUARD);
    let brick = item_by_key("item_brick").expect("Brick item ID");
    scenario.cheat(0, Cheat::SetGameTime { seconds: 900 });
    scenario.cheat(0, Cheat::Madstone { amount: 16 });
    scenario.order(
        0,
        Order::CraftNeutral {
            artifact: 0,
            enchantment: 0,
        },
    );
    let offer = scenario.events[0]
        .iter()
        .rev()
        .find_map(|event| match event {
            EventKind::NeutralCrafting(offer) if offer.offer_tier == Some(2) => Some(offer),
            _ => None,
        })
        .expect("seat has a tier-two offer");
    let artifact = offer
        .artifacts
        .iter()
        .position(|&item| item == brick)
        .unwrap_or_else(|| panic!("tier-two offer includes Brick: {:?}", offer.artifacts));
    scenario.order(
        0,
        Order::CraftNeutral {
            artifact: u8::try_from(artifact).expect("artifact index"),
            enchantment: 0,
        },
    );
    assert_eq!(
        scenario.hero(0).neutral.as_ref().map(|held| held.artifact),
        Some(brick)
    );
    scenario.cast(1, AbilityId::MARCI_BODYGUARD, scenario.target(1, 2));
    scenario.advance(20);
    assert!(scenario.has_effect(2, EffectId::MARCI_BODYGUARD_BARRIER));
    let sven = scenario.hero(2).id;
    let armor = f64::from(scenario.hero(2).armor.to_f32());

    scenario.order(
        0,
        Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: scenario.target(0, 2),
        },
    );
    scenario.advance(30);
    assert!(
        scenario.events[2].iter().any(|event| matches!(event,
            EventKind::ItemUsed { item, .. } if *item == brick
        )),
        "the enemy threw the Brick in Sven's view"
    );
    let damage: i32 = scenario.events[2]
        .iter()
        .filter_map(|event| match event {
            EventKind::Damaged {
                target,
                inflictor: Some(Inflictor::Item(item)),
                amount,
                ..
            } if *target == sven && *item == brick => Some(*amount),
            _ => None,
        })
        .sum();
    // KV: `barrier_damage` 200 removes the whole 180-point shared barrier (Marci KV `shared_barrier` rank 2) and the
    // leftover is lost; `damage` 150 physical then meets Sven's armor (1 / (1 + 0.06 a)), and the damage event reports
    // the exact damage rounded up, as the 7.42a server does (82 for 150 / (1 + 0.06 x 14.13) = 81.96).
    let expected = (150.0 / (1.0 + 0.06 * armor)).ceil() as i32;
    assert_eq!(
        damage, expected,
        "Brick should drain the full 180-point shared barrier before its physical hit: expected {expected} Brick damage to Sven (armor {armor:.2}), got {damage}"
    );
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn bounty_hunter_shuriken_toss_is_projected_while_flying_to_a_visible_enemy() {
    let mut scenario = Match::new(&[
        (Team::Radiant, HeroId::BOUNTY_HUNTER),
        (Team::Dire, HeroId::AXE),
    ]);
    scenario.place(0, ARENA);
    scenario.place(1, east(340));
    scenario.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
    scenario.learn(0, AbilityId::SHURIKEN_TOSS);
    scenario.cast(0, AbilityId::SHURIKEN_TOSS, scenario.target(0, 1));
    let shuriken = Some(Inflictor::Ability(AbilityId::SHURIKEN_TOSS));
    let mut in_flight = 0;
    for _ in 0..30 {
        in_flight = in_flight.max(
            scenario
                .view(0)
                .projectiles
                .iter()
                .filter(|projectile| projectile.inflictor == shuriken)
                .count(),
        );
        scenario.advance(1);
    }
    assert!(
        scenario.events[0].iter().any(|event| matches!(event,
            EventKind::Damaged { inflictor, amount, .. } if *inflictor == shuriken && *amount > 0
        )),
        "the thrown Shuriken struck Axe"
    );
    assert_eq!(
        in_flight, 1,
        "expected one visible Shuriken Toss missile in flight before it hit Axe. The caster saw at most {in_flight}"
    );
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn slardar_slithereen_crush_publishes_the_active_water_puddle_to_its_team() {
    let mut scenario = Match::new(&[(Team::Radiant, HeroId::SLARDAR), (Team::Dire, HeroId::AXE)]);
    scenario.place(0, ARENA);
    scenario.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
    scenario.learn(0, AbilityId::SLITHEREEN_CRUSH);
    let center = scenario.hero(0).pos;
    assert!(
        !scenario.has_effect(0, EffectId::SLARDAR_SEABORN_SENTINEL_RIVER),
        "Slardar starts on dry land"
    );

    scenario.cast(0, AbilityId::SLITHEREEN_CRUSH, Target::None);
    scenario.advance(20);
    assert!(
        scenario.has_effect(0, EffectId::SLARDAR_SEABORN_SENTINEL_RIVER),
        "the active puddle activates Seaborn Sentinel"
    );
    let puddles = scenario
        .view(0)
        .ground_zones
        .iter()
        .filter(|zone| zone.ability == AbilityId::SLITHEREEN_CRUSH && zone.team == Team::Radiant)
        .collect::<Vec<_>>();
    assert!(
        matches!(puddles.as_slice(), [puddle] if puddle.center == center && puddle.radius == 325 && puddle.remaining_ticks > 0),
        "expected one active 325-unit Slithereen Crush puddle at {center:?} in the owning team's ground zones. Got {puddles:?}"
    );
}

mod lifecycle {
    use std::io::{self, Read, Write};
    use std::net::{Shutdown, TcpListener, TcpStream};
    use std::thread;
    use std::time::Duration;

    use bota_client_core::{IssuedOrder, Link, Redial, Transport, greet, play};
    use bota_proto::{ClientMsg, FrameReader, Role, UnitKind, encode_frame_to_vec};
    use bota_server::game_loop::{MatchEnd, ServerOpts, run_with};
    use bota_server::outside::{LimitClock, ManualClock, Outside, StopRequest};
    use bota_server::spectators::Spectators;

    use super::{Cheat, HeroId, Order, ServerMsg, Target, Team, common};

    const IO_TIMEOUT: Duration = Duration::from_secs(10);
    const LINGER: Duration = Duration::from_secs(60);

    struct TcpPeer {
        stream: TcpStream,
        frames: FrameReader,
    }

    impl Transport for TcpPeer {
        fn send(&mut self, message: &ClientMsg) -> io::Result<()> {
            self.stream
                .write_all(&encode_frame_to_vec(message).map_err(io::Error::other)?)
        }

        fn recv(&mut self) -> io::Result<Option<ServerMsg>> {
            let mut buffer = [0; 8192];
            loop {
                if let Some(message) = self.frames.next_message().map_err(io::Error::other)? {
                    return Ok(Some(message));
                }
                let read = self.stream.read(&mut buffer)?;
                if read == 0 {
                    return Ok(None);
                }
                self.frames.push(&buffer[..read]);
            }
        }
    }

    fn receive_match_over(peer: &mut impl Transport) -> Team {
        for _ in 0..64 {
            match peer.recv().expect("read the match stream") {
                Some(ServerMsg::MatchOver { winner, .. }) => return winner,
                Some(_) => {}
                None => panic!("the server closed before MatchOver"),
            }
        }
        panic!("the server did not send MatchOver within 64 messages");
    }

    #[test]
    #[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
    fn match_over_stays_terminal_when_another_spectator_disconnects_during_linger() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let address = listener.local_addr().expect("loopback address");
        let clock = ManualClock::new();
        let outside =
            Outside::on_clock(None, StopRequest::NEVER, LimitClock::Manual(clock.clone()))
                .lingering(LINGER);
        let options = ServerOpts {
            players: 1,
            cheats: true,
            spectators: Spectators::Open,
            ..common::server_opts()
        };
        let server = thread::spawn(move || run_with(listener, options, outside));
        let mut staying = Link::connect(&address.to_string(), IO_TIMEOUT)
            .expect("watcher connects")
            .with_redial(Redial::OFF);
        greet(&mut staying, Role::Spectator, "staying", None).expect("watcher admitted");
        let stream =
            TcpStream::connect_timeout(&address, IO_TIMEOUT).expect("second watcher connects");
        stream
            .set_read_timeout(Some(IO_TIMEOUT))
            .expect("bound socket read");
        stream
            .set_write_timeout(Some(IO_TIMEOUT))
            .expect("bound socket write");
        let mut departing = TcpPeer {
            stream,
            frames: FrameReader::new(),
        };
        greet(&mut departing, Role::Spectator, "departing", None).expect("second watcher admitted");

        let (mut player, seated) = Link::join_with_redial(
            &address.to_string(),
            "player",
            HeroId::SVEN,
            None,
            IO_TIMEOUT,
            Redial::OFF,
        )
        .expect("player joins the Solo Mid match");
        let mut decision = 0;
        let outcome = play(&mut player, seated, &mut (), |session| {
            decision += 1;
            let cheat = match decision {
                1 => Cheat::AllVision { on: true },
                2 => Cheat::StartGame,
                _ => {
                    let tower = session
                        .current()
                        .and_then(|view| {
                            view.units.iter().find(|unit| {
                                unit.kind == UnitKind::Tower && unit.team == Team::Dire
                            })
                        })
                        .expect("enemy Solo Mid tower in view");
                    Cheat::Destroy {
                        target: Target::Unit(tower.id),
                    }
                }
            };
            vec![IssuedOrder::hero(Order::Cheat { cheat })]
        })
        .expect("play to the result");
        assert_eq!(outcome.winner, Team::Radiant);
        assert_eq!(receive_match_over(&mut staying), Team::Radiant);
        assert_eq!(receive_match_over(&mut departing), Team::Radiant);

        departing
            .stream
            .shutdown(Shutdown::Write)
            .expect("watcher disconnects");
        let departing_closed = (0..16).any(|_| match departing.recv() {
            Ok(None) => true,
            Err(error) if error.kind() == io::ErrorKind::ConnectionReset => true,
            Ok(Some(ServerMsg::Ping)) => false,
            other => {
                panic!("expected the server to close the departing watcher's socket: {other:?}")
            }
        });
        assert!(
            departing_closed,
            "the server closes the departing watcher's socket"
        );
        clock.set(LINGER);
        let after_match = std::iter::from_fn(|| staying.recv().expect("read through clean close"))
            .take(16)
            .collect::<Vec<_>>();
        let end = server
            .join()
            .expect("server thread joins")
            .expect("server completes");
        assert!(matches!(
            end,
            MatchEnd::Over {
                winner: Team::Radiant,
                ..
            }
        ));
        assert!(
            after_match.is_empty(),
            "expected MatchOver to be the last match message during linger. Got {after_match:?} after it"
        );
    }
}
