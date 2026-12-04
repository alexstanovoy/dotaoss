//! Build 6997 gameplay and team replay regression witnesses.

mod common;

use bota_core::{
    DOTA_ID, DOTA_LOTUS_POOLS, DOTA_OUTPOSTS, DOTA_SHRINES, NeutralKind, item_by_key, map_of, rules,
};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, ControlKind, CreepSide, EffectId, EntityId, EventKind, HeroId,
    Inflictor, ItemSlot, ModifierSpec, Order, OutgoingOrder, RejectReason, ReplayRecord, ServerMsg,
    SlotId, TalentSlot, Target, Team, UnitKind, UnitView, Vec2, WorldView,
};
use bota_replay::{project::TeamProjector, reader::ReplayPlayer, writer::ReplayWriter};
use bota_server::{game::OrderDelay, local::LocalMatch};

const ARENA: Vec2 = Vec2::from_ints(8000, 5000);
const SECOND: u32 = rules::TICKS_PER_SECOND;

struct Match {
    game: LocalMatch,
    streams: Vec<Vec<ServerMsg>>,
    start: ServerMsg,
}

impl Match {
    fn new(picks: &[(Team, HeroId)], recorded: bool) -> Self {
        Self::seeded(picks, recorded, 3)
    }

    fn seeded(picks: &[(Team, HeroId)], recorded: bool, seed: u8) -> Self {
        let teams: Vec<_> = picks.iter().map(|&(side, _)| side).collect();
        let mut config = common::match_config(DOTA_ID, &teams);
        config.master_key = [seed; 32];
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
        .expect("start local match");
        let start = streams[0]
            .iter()
            .find(|message| matches!(message, ServerMsg::MatchStart { .. }))
            .expect("opening match info")
            .clone();
        let mut game = Self {
            game,
            streams,
            start,
        };
        game.cheat(0, Cheat::CreepSpawning { on: false });
        game
    }

    fn step(&mut self, issued: Option<(usize, Option<EntityId>, Order)>) -> Vec<RejectReason> {
        let mut by_seat: Vec<&[OutgoingOrder]> = vec![&[]; self.streams.len()];
        let outgoing;
        if let Some((seat, unit, order)) = issued {
            let tick = self.game.tick();
            outgoing = [OutgoingOrder {
                seq: tick,
                seen: tick,
                unit,
                order,
                queue: false,
            }];
            by_seat[seat] = &outgoing;
        }
        self.streams = self.game.step(&by_seat).expect("advance local match");
        self.streams
            .iter()
            .flatten()
            .filter_map(|message| match message {
                ServerMsg::OrderRejected { reason, .. } => Some(*reason),
                _ => None,
            })
            .collect()
    }

    fn order_for(&mut self, seat: usize, unit: Option<EntityId>, order: Order) {
        let rejected = self.step(Some((seat, unit, order)));
        assert!(
            rejected.is_empty(),
            "setup order {order:?} rejected: {rejected:?}"
        );
    }

    fn order(&mut self, seat: usize, order: Order) {
        self.order_for(seat, None, order);
    }

    fn cheat(&mut self, seat: usize, cheat: Cheat) {
        self.order(seat, Order::Cheat { cheat });
    }

    fn place(&mut self, seat: usize, at: Vec2) {
        self.cheat(seat, Cheat::Teleport { at });
    }

    fn advance(&mut self, ticks: u32) {
        for _ in 0..ticks {
            let rejected = self.step(None);
            assert!(rejected.is_empty(), "deferred order rejected: {rejected:?}");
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
            .expect("own hero in snapshot")
    }

    fn events(&self, seat: usize) -> impl Iterator<Item = &EventKind> {
        self.streams[seat]
            .iter()
            .filter_map(|message| match message {
                ServerMsg::Events { events, .. } => Some(events),
                _ => None,
            })
            .flatten()
    }

    fn slot(&self, seat: usize, ability: AbilityId) -> AbilitySlot {
        let slot = self
            .hero(seat)
            .abilities
            .iter()
            .position(|held| held.id == ability);
        AbilitySlot(slot.unwrap_or_else(|| panic!("seat {seat} lacks {ability:?}")) as u8)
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

    fn cast(&mut self, seat: usize, ability: AbilityId, target: Target) {
        let slot = self.slot(seat, ability);
        self.order(seat, Order::Cast { slot, target });
    }

    fn give(&mut self, seat: usize, key: &str) -> ItemSlot {
        let item = item_by_key(key).expect("item exists");
        self.cheat(seat, Cheat::Item { item });
        let slot = self
            .hero(seat)
            .items
            .iter()
            .position(|held| held.is_some_and(|held| held.id == item));
        ItemSlot(slot.unwrap_or_else(|| panic!("seat {seat} lacks {key}")) as u8)
    }

    fn disarm(&mut self, seat: usize) {
        self.cheat(
            seat,
            Cheat::Control {
                target: Target::None,
                control: ControlKind::Disarm,
                ticks: 300,
            },
        );
    }

    fn play_replay(&mut self, team: Team, mut observe: impl FnMut(ServerMsg)) {
        let mut writer = ReplayWriter::buffered(None, false).expect("start in-memory replay");
        writer.record(&ReplayRecord::Msg(self.start.clone()));
        for record in self.game.take_records() {
            writer.record(&record);
        }
        let (stats, bytes) = writer.finish_buffered();
        assert!(!stats.truncated, "fixture replay must be complete");
        let mut reader = ReplayPlayer::from_bytes(bytes.expect("recorded replay bytes").replay);
        reader.advance_ticks(f64::from(self.game.tick()));
        let mut projector = TeamProjector::new(team);
        for _ in 0..32 {
            for message in reader.poll(0.0) {
                if let Some(projected) = projector.project_msg(&message) {
                    observe(projected);
                }
            }
            if reader.finished() {
                break;
            }
        }
        assert!(
            reader.finished(),
            "read complete replay: {:?}",
            reader.error()
        );
    }
}

#[test]
fn dark_seer_wall_replica_burns_twenty_four_mana_with_copied_diffusal() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::DARK_SEER),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ],
        false,
    );
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(250, 0));
    game.place(2, ARENA + Vec2::from_ints(385, 0));
    game.disarm(0);
    game.disarm(1);
    game.disarm(2);
    game.give(1, "item_diffusal_blade");
    game.learn(0, AbilityId::WALL_OF_REPLICA);
    game.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
    let center = game.hero(1).pos;
    game.cast(
        0,
        AbilityId::WALL_OF_REPLICA,
        Target::Vector {
            start: center,
            end: center + Vec2::from_ints(0, 300),
        },
    );
    game.advance(20);
    let replica = game
        .view(0)
        .units
        .iter()
        .find(|unit| unit.team == Team::Radiant && unit.hero == Some(HeroId::AXE))
        .expect("Wall of Replica created an Axe illusion");
    let diffusal = item_by_key("item_diffusal_blade").expect("Diffusal Blade ID");
    assert!(
        replica
            .items
            .iter()
            .flatten()
            .any(|item| item.id == diffusal),
        "replica must carry Axe's Diffusal Blade"
    );
    let replica = replica.id;
    let target = game.handle(0, 2);
    let mut mana_before = game.hero(2).mana;
    game.order_for(
        0,
        Some(replica),
        Order::Attack {
            target: Target::Unit(target),
        },
    );
    let mut landed = false;
    for _ in 0..60 {
        if game.events(0).any(|event| matches!(event, EventKind::Damaged { source: Some(source), target: victim, inflictor: None, .. } if *source == replica && *victim == target)) {
            landed = true;
            break;
        }
        mana_before = game.hero(2).mana;
        game.advance(1);
    }
    assert!(landed, "replica's ordered attack must hit Sven");
    assert_eq!(
        mana_before,
        game.hero(2).max_mana,
        "setup: Sven is at full mana, so regeneration cannot hide part of the burn"
    );
    let burned = mana_before - game.hero(2).mana;
    // KV feedback_mana_burn 40 x Wall of Replica item potency 60% = 24.
    assert!(
        burned == 24,
        "Wall of Replica's 60% potency must burn 24 of Diffusal Blade's 40 mana, observed {burned}"
    );
}

#[test]
fn dark_seer_shard_surge_accepts_alt_cast_to_disable_its_trail() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::DARK_SEER),
            (Team::Dire, HeroId::AXE),
        ],
        false,
    );
    game.place(0, ARENA);
    let slot = game.learn(0, AbilityId::SURGE);
    game.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    assert!(
        game.view(0)
            .player(SlotId(0))
            .and_then(|player| player.upgrades)
            .is_some_and(|upgrades| upgrades.shard),
        "Dark Seer holds Aghanim's Shard"
    );
    let rejected = game.step(Some((0, None, Order::ToggleAuto { slot })));
    assert!(
        rejected.is_empty(),
        "Shard Surge must accept alt-cast to turn off its trail, received {rejected:?}"
    );
}

fn pool_count_at(view: &WorldView, at: Vec2) -> u8 {
    let id = view
        .units
        .iter()
        .find(|unit| unit.kind == UnitKind::LotusPool && unit.pos == at)
        .expect("map pool is shown")
        .id;
    view.pools
        .iter()
        .find(|pool| pool.id == id)
        .expect("pool counter is shown")
        .lotuses
}

#[test]
fn team_replay_counts_a_scheduled_lotus_growth_while_the_pool_stays_in_fog() {
    let mut game = Match::new(
        &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SVEN)],
        true,
    );
    let pool = DOTA_LOTUS_POOLS[0];
    game.place(0, pool);
    game.advance(1);
    assert!(
        game.game.world().can_see_point(Team::Radiant, pool),
        "Radiant sees the pool during setup"
    );
    assert_eq!(
        pool_count_at(game.view(0), pool),
        0,
        "the team sees an empty pool before the horn"
    );
    game.place(0, ARENA);
    game.cheat(0, Cheat::SetGameTime { seconds: 179 });
    for _ in 0..SECOND + 2 {
        game.advance(1);
        assert!(
            !game.game.world().can_see_point(Team::Radiant, pool),
            "pool stays in Radiant fog throughout growth"
        );
    }
    let live = pool_count_at(game.view(0), pool);
    assert_eq!(live, 1, "live teams can infer the first scheduled bloom");
    let mut replay = None;
    game.play_replay(Team::Radiant, |message| {
        if let ServerMsg::Snapshot { view } = message {
            replay = Some(view);
        }
    });
    let replay = replay.expect("team replay snapshot");
    assert_eq!(
        replay.tick,
        game.view(0).tick,
        "compare the same match tick"
    );
    assert_eq!(
        pool_count_at(&replay, pool),
        live,
        "Radiant's replay should show the live estimate of one lotus after the scheduled bloom in fog"
    );
}

#[test]
fn team_replay_hides_the_shrine_gatherers_identity_from_the_opposing_team() {
    let mut game = Match::new(
        &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SVEN)],
        true,
    );
    let shrine = DOTA_SHRINES[0];
    game.place(0, shrine + Vec2::from_ints(180, 0));
    game.place(1, shrine + Vec2::from_ints(450, 0));
    game.disarm(0);
    game.disarm(1);
    game.cheat(0, Cheat::SetGameTime { seconds: 419 });
    let mut round = None;
    for _ in 0..(5 * SECOND) {
        game.advance(1);
        if let Some(EventKind::ShrineActivated {
            by,
            team: Team::Radiant,
            xp: 200,
            ..
        }) = game
            .events(1)
            .find(|event| matches!(event, EventKind::ShrineActivated { .. }))
        {
            round = Some((game.view(1).tick, *by));
            break;
        }
    }
    let (tick, live_by) = round.expect("Dire sees Radiant's shrine activation");
    assert!(
        game.view(1)
            .player(SlotId(0))
            .and_then(|player| player.unit)
            .is_some(),
        "Dire already has ordinary vision of the gatherer"
    );
    assert_eq!(
        live_by, None,
        "live Dire receives only the public shrine event"
    );
    let mut replay_by = None;
    game.play_replay(Team::Dire, |message| {
        if let ServerMsg::Events { tick: at, events } = message
            && at == tick
        {
            replay_by = events.iter().find_map(|event| match event {
                EventKind::ShrineActivated {
                    by,
                    team: Team::Radiant,
                    xp: 200,
                    ..
                } => Some(*by),
                _ => None,
            });
        }
    });
    assert_eq!(
        replay_by.expect("replay shows the same public shrine event"),
        live_by,
        "Dire's team replay must redact which Radiant hero gathered the shrine"
    );
}

#[test]
fn team_replay_hides_the_outpost_capturers_identity_from_the_opposing_team() {
    let mut game = Match::new(
        &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SVEN)],
        true,
    );
    game.cheat(0, Cheat::StartGame);
    let (_, _, tower) = *map_of(DOTA_ID)
        .radiant_towers
        .iter()
        .find(|(_, tier, _)| *tier == 2)
        .expect("a Radiant tier two tower");
    let tower = game
        .view(0)
        .units
        .iter()
        .find(|unit| unit.kind == UnitKind::Tower && unit.pos == tower)
        .expect("Radiant sees its tower")
        .id;
    game.cheat(
        0,
        Cheat::Destroy {
            target: Target::Unit(tower),
        },
    );
    let outpost = DOTA_OUTPOSTS
        .iter()
        .find(|outpost| outpost.home == Team::Radiant)
        .expect("a Radiant Outpost")
        .at;
    game.place(0, outpost + Vec2::from_ints(180, 0));
    game.place(1, outpost + Vec2::from_ints(0, 160));
    game.disarm(0);
    game.disarm(1);
    let outpost = game
        .view(1)
        .units
        .iter()
        .find(|unit| unit.kind == UnitKind::Outpost && unit.pos == outpost)
        .expect("Dire sees the Radiant Outpost")
        .id;
    game.order(
        1,
        Order::Attack {
            target: Target::Unit(outpost),
        },
    );
    let mut capture = None;
    for _ in 0..(8 * SECOND) {
        game.advance(1);
        if let Some(EventKind::Captured {
            by,
            team: Team::Dire,
            ..
        }) = game
            .events(0)
            .find(|event| matches!(event, EventKind::Captured { .. }))
        {
            capture = Some((game.view(0).tick, *by));
            break;
        }
    }
    let (tick, live_by) = capture.expect("Radiant receives Dire's successful Outpost capture");
    assert!(
        game.view(0)
            .player(SlotId(1))
            .and_then(|player| player.unit)
            .is_some(),
        "Radiant already has ordinary vision of the capturer"
    );
    assert_eq!(
        live_by, None,
        "live Radiant receives only the public capture event"
    );
    let mut replay_by = None;
    game.play_replay(Team::Radiant, |message| {
        if let ServerMsg::Events { tick: at, events } = message
            && at == tick
        {
            replay_by = events.iter().find_map(|event| match event {
                EventKind::Captured {
                    by,
                    team: Team::Dire,
                    ..
                } => Some(*by),
                _ => None,
            });
        }
    });
    assert_eq!(
        replay_by.expect("replay shows the same public Outpost capture"),
        live_by,
        "Radiant's team replay must redact which Dire hero captured the Outpost"
    );
}

#[test]
fn grimstroke_soulbind_applies_ink_trail_to_the_bound_enemy() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::GRIMSTROKE),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ],
        false,
    );
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(245, 0));
    game.place(2, ARENA + Vec2::from_ints(400, 0));
    for seat in 0..3 {
        game.disarm(seat);
    }
    game.learn(0, AbilityId::SOULBIND);
    game.cast(0, AbilityId::SOULBIND, Target::Unit(game.handle(0, 1)));
    game.advance(SECOND);
    let effects: Vec<EffectId> = game
        .hero(1)
        .effects
        .iter()
        .map(|effect| effect.id)
        .collect();
    assert!(
        effects.contains(&EffectId::SOULBIND),
        "Axe was successfully bound to Sven"
    );
    assert!(
        effects.contains(&EffectId::INK_TRAIL_DEBUFF),
        "Soulbind must apply Ink Trail to Axe, actual effects {effects:?}"
    );
}

#[test]
fn controlled_ghost_damage_locks_monkey_kings_tree_dance() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::MONKEY_KING),
        ],
        false,
    );
    let mut spawn = None;
    for _ in 0..6 {
        game.cheat(0, Cheat::SpawnNeutrals);
        spawn = game
            .game
            .world()
            .view_full()
            .units
            .iter()
            .find(|unit| unit.neutral_creep == Some(NeutralKind::Ghost.id()))
            .map(|unit| unit.pos);
        if spawn.is_some() {
            break;
        }
        game.cheat(
            0,
            Cheat::KillCreeps {
                which: CreepSide::Neutral,
            },
        );
    }
    let at = spawn.expect("a Ghost camp spawns for the seeded match");
    let helm = game.give(0, "item_helm_of_the_dominator");
    game.place(0, at + Vec2::from_ints(40, 0));
    let ghost = game
        .view(0)
        .units
        .iter()
        .filter(|unit| unit.neutral_creep == Some(NeutralKind::Ghost.id()))
        .min_by_key(|unit| unit.pos.distance_squared(at))
        .expect("Ghost visible next to the Helm carrier")
        .id;
    game.order(
        0,
        Order::Use {
            slot: helm,
            target: Target::Unit(ghost),
        },
    );
    game.advance(3);
    let ghost = game
        .view(0)
        .units
        .iter()
        .find(|unit| {
            unit.neutral_creep == Some(NeutralKind::Ghost.id()) && unit.team == Team::Radiant
        })
        .expect("Helm converted the Ghost");
    let at = ghost.pos;
    let ghost = ghost.id;
    game.disarm(0);
    let slot = game.learn(1, AbilityId::TREE_DANCE);
    game.place(1, at + Vec2::from_ints(220, 0));
    game.disarm(1);
    assert_eq!(
        game.hero(1).abilities[usize::from(slot.0)].cooldown_left,
        0,
        "Tree Dance starts ready"
    );
    let target = game.handle(0, 1);
    game.order_for(
        0,
        Some(ghost),
        Order::Attack {
            target: Target::Unit(target),
        },
    );
    let mut landed = false;
    for _ in 0..(3 * SECOND) {
        if game.events(0).any(|event| matches!(event, EventKind::Damaged { source: Some(source), target: victim, inflictor: None, amount, .. } if *source == ghost && *victim == target && *amount > 0)) {
            landed = true;
            break;
        }
        game.advance(1);
    }
    assert!(
        landed,
        "the player-controlled Ghost's attack damages Monkey King"
    );
    let cooldown = game.hero(1).abilities[usize::from(slot.0)].cooldown_left;
    // KV jump_damage_cooldown 3.0 s, read on the damage tick (a hero attacker shows exactly 90 there).
    assert_eq!(
        cooldown,
        3 * SECOND,
        "Tree Dance must wait 3 seconds after hostile controlled-creep damage, observed {cooldown} ticks"
    );
}

#[test]
fn ogre_magi_fire_shield_multicast_skips_an_already_shielded_ogre() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::OGRE_MAGI),
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ],
        false,
    );
    game.place(0, ARENA);
    game.cheat(0, Cheat::Levels { count: 29 });
    game.learn(0, AbilityId::MULTICAST);
    game.order(
        0,
        Order::LearnTalent {
            talent: TalentSlot(6),
        },
    );
    for _ in 0..3 {
        game.give(0, "item_heart");
    }
    assert!(
        game.hero(0).attributes.strength.to_int() >= 240,
        "with the level 25 talent, 240 Strength guarantees at least a double cast"
    );
    let refresher = game.give(0, "item_refresher");
    game.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    game.cheat(0, Cheat::Refresh);
    let shield_left = |hero: &UnitView| {
        hero.effects
            .iter()
            .find(|effect| effect.id == EffectId::FIRE_SHIELD)
            .and_then(|effect| effect.ticks_left)
    };
    game.cast(0, AbilityId::FIRE_SHIELD, Target::Unit(game.handle(0, 0)));
    game.advance(2 * SECOND);
    game.order(
        0,
        Order::Use {
            slot: refresher,
            target: Target::None,
        },
    );
    game.place(1, ARENA + Vec2::from_ints(220, 0));
    let tick = game.view(0).tick;
    let before =
        shield_left(game.hero(0)).expect("Ogre already has Fire Shield from the first cast");
    game.cast(0, AbilityId::FIRE_SHIELD, Target::Unit(game.handle(0, 1)));
    game.advance(SECOND);
    assert!(
        shield_left(game.hero(1)).is_some(),
        "the second cast gave Axe Fire Shield"
    );
    let after = shield_left(game.hero(0)).expect("the original Fire Shield still has time left");
    assert_eq!(
        after,
        before - (game.view(0).tick - tick),
        "Fire Shield Multicast must skip already-shielded Ogre and leave his first shield's expiry unchanged"
    );
}

#[test]
fn lifestealer_open_wounds_uses_his_restoration_amplification_for_an_ally() {
    let measure = |with_sange| {
        let mut game = Match::new(
            &[
                (Team::Radiant, HeroId::LIFE_STEALER),
                (Team::Radiant, HeroId::LINA),
                (Team::Dire, HeroId::AXE),
            ],
            false,
        );
        game.place(0, ARENA);
        game.place(1, ARENA + Vec2::from_ints(0, 120));
        game.place(2, ARENA + Vec2::from_ints(240, 0));
        for seat in 0..3 {
            game.disarm(seat);
        }
        game.learn(0, AbilityId::OPEN_WOUNDS);
        let dragon_slave = game.learn(1, AbilityId::DRAGON_SLAVE);
        for _ in 0..3 {
            game.cheat(
                1,
                Cheat::LearnAbility {
                    slot: dragon_slave.0,
                },
            );
        }
        if with_sange {
            game.give(0, "item_sange");
        }
        game.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
        game.cheat(
            1,
            Cheat::SetPools {
                health: 35,
                mana: 100,
            },
        );
        game.cast(0, AbilityId::OPEN_WOUNDS, Target::Unit(game.handle(0, 2)));
        game.advance(SECOND);
        assert!(
            game.hero(2)
                .effects
                .iter()
                .any(|effect| effect.inflictor == Some(Inflictor::Ability(AbilityId::OPEN_WOUNDS))),
            "Axe is affected by Open Wounds"
        );
        game.cast(1, AbilityId::DRAGON_SLAVE, Target::Pos(game.hero(2).pos));
        let mut before = game.hero(1).hp;
        for _ in 0..(2 * SECOND) {
            game.advance(1);
            let dealt = game.events(1).find_map(|event| match event {
                EventKind::Damaged {
                    amount,
                    inflictor: Some(Inflictor::Ability(AbilityId::DRAGON_SLAVE)),
                    ..
                } => Some(*amount),
                _ => None,
            });
            if let Some(dealt) = dealt {
                return (game.hero(1).hp - before, dealt);
            }
            before = game.hero(1).hp;
        }
        panic!("Lina's Dragon Slave must hit the wounded Axe");
    };
    let (ordinary, _) = measure(false);
    assert!(
        ordinary >= 10,
        "Lina receives the ordinary Open Wounds heal: {ordinary}"
    );
    let (amplified, dealt) = measure(true);
    // KV heal_percent 20 at rank one, Sange hp_regen_amp 16: dealt x 0.20 x 1.16, nearest HP.
    let expected = (dealt * 232 * 2 + 1000) / 2000;
    assert!(
        amplified == expected,
        "Lifestealer's +16% Health Restoration Amplification must make Lina's Open Wounds heal {expected}, observed {amplified} with Sange and {ordinary} without"
    );
}

#[test]
fn disruptor_shares_the_three_second_repulsion_lockout_between_field_and_fence() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::DISRUPTOR),
            (Team::Dire, HeroId::AXE),
        ],
        false,
    );
    game.place(0, ARENA + Vec2::from_ints(200, -240));
    game.place(1, ARENA + Vec2::from_ints(280, 0));
    game.disarm(0);
    game.disarm(1);
    game.learn(0, AbilityId::KINETIC_FIELD);
    game.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    let fence = ARENA + Vec2::from_ints(550, 0);
    game.advance(SECOND + 2);
    game.cast(0, AbilityId::KINETIC_FIELD, Target::Pos(ARENA));
    game.advance(2 * SECOND);
    game.cast(
        0,
        AbilityId::KINETIC_FENCE,
        Target::Vector {
            start: fence,
            end: fence + Vec2::from_ints(300, 0),
        },
    );
    game.advance(SECOND / 2 + 8);
    let repulsions = |game: &Match| {
        game.events(1).filter(|event| matches!(event,
            EventKind::Damaged { target, inflictor: Some(Inflictor::Ability(AbilityId::ELECTROMAGNETIC_REPULSION)), .. }
            if *target == game.handle(1, 1)
        )).count()
    };
    let beyond_fence = fence + Vec2::from_ints(180, 0);
    game.order(
        1,
        Order::Move {
            target: Target::Pos(beyond_fence),
        },
    );
    let mut first = None;
    for _ in 0..SECOND {
        if repulsions(&game) == 1 {
            first = Some(game.view(1).tick);
            break;
        }
        game.advance(1);
    }
    let first = first.unwrap_or_else(|| {
        panic!(
            "Axe touches Kinetic Field and takes one repulsion hit, stopped at {:?}",
            game.hero(1).pos
        )
    });
    let mut extra = 0;
    for _ in 0..(2 * SECOND + 15) {
        game.advance(1);
        extra += repulsions(&game);
    }
    assert!(
        game.view(1).tick - first < 3 * SECOND,
        "Axe reaches the fence less than 3 seconds after touching the field"
    );
    assert!(
        game.hero(1).pos.x > fence.x - rules::units(150) && game.hero(1).pos.x < fence.x,
        "after the field expired Axe was stopped at the fence, position {:?}",
        game.hero(1).pos
    );
    assert_eq!(
        extra, 0,
        "Kinetic Fence must respect the three-second repulsion lockout already set by Kinetic Field"
    );
}

#[test]
fn enigma_eidolon_child_inherits_its_parents_ordered_attack_target() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::ENIGMA),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ],
        false,
    );
    game.place(0, ARENA);
    game.learn(0, AbilityId::DEMONIC_CONVERSION);
    game.cast(
        0,
        AbilityId::DEMONIC_CONVERSION,
        Target::Pos(ARENA + Vec2::from_ints(110, 0)),
    );
    game.advance(20);
    let eidolons = |game: &Match| {
        game.view(0)
            .units
            .iter()
            .filter(|unit| {
                unit.team == Team::Radiant
                    && unit.kind == UnitKind::Summon
                    && unit.effects.iter().any(|effect| {
                        effect.inflictor == Some(Inflictor::Ability(AbilityId::DEMONIC_CONVERSION))
                    })
            })
            .map(|unit| unit.id)
            .collect::<Vec<_>>()
    };
    let originals = eidolons(&game);
    assert_eq!(
        originals.len(),
        3,
        "Demonic Conversion summons three Eidolons"
    );
    for &idle in &originals[1..] {
        game.cheat(
            0,
            Cheat::Control {
                target: Target::Unit(idle),
                control: ControlKind::Disarm,
                ticks: 300,
            },
        );
    }
    let parent = originals[0];
    game.cheat(
        0,
        Cheat::ApplyModifier {
            target: Target::Unit(parent),
            spec: ModifierSpec {
                attack_speed: 500,
                ..ModifierSpec::NOMINAL
            },
            ticks: 300,
        },
    );
    game.disarm(0);
    game.disarm(1);
    game.disarm(2);
    let at = game
        .view(0)
        .unit(parent)
        .expect("parent remains visible")
        .pos;
    game.place(1, at + Vec2::from_ints(100, 130));
    game.place(2, at + Vec2::from_ints(290, 75));
    let ordered_target = game.handle(0, 2);
    game.order_for(
        0,
        Some(parent),
        Order::Attack {
            target: Target::Unit(ordered_target),
        },
    );
    let mut child = None;
    for _ in 0..(5 * SECOND) {
        game.advance(1);
        child = eidolons(&game)
            .into_iter()
            .find(|id| !originals.contains(id));
        if child.is_some() {
            break;
        }
    }
    let child = child.expect("the attacking Eidolon splits after six landed attacks");
    let mut victim = None;
    for _ in 0..(3 * SECOND) {
        game.advance(1);
        victim = game.events(0).find_map(|event| match event {
            EventKind::Damaged {
                source: Some(source),
                target,
                inflictor: None,
                ..
            } if *source == child => Some(*target),
            _ => None,
        });
        if victim.is_some() {
            break;
        }
    }
    assert_eq!(
        victim,
        Some(ordered_target),
        "the split Eidolon must automatically attack Sven, the parent's commanded target; nearby Axe is {:?}",
        game.handle(0, 1)
    );
}

#[test]
fn abaddon_rank_one_curse_grants_twenty_two_and_a_half_attack_speed() {
    let mut game = Match::new(
        &[(Team::Radiant, HeroId::ABADDON), (Team::Dire, HeroId::AXE)],
        false,
    );
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(150, 0));
    game.disarm(1);
    game.learn(0, AbilityId::CURSE_OF_AVERNUS);
    let base_speed = u32::try_from(game.hero(0).attack_speed).expect("positive attack speed");
    assert_eq!(
        base_speed, 122,
        "level-one Abaddon starts with 22 agility and 100 base attack speed"
    );
    game.order(
        0,
        Order::Attack {
            target: Target::Unit(game.handle(0, 1)),
        },
    );
    for _ in 0..(2 * SECOND) {
        if game
            .hero(0)
            .effects
            .iter()
            .any(|effect| effect.id == EffectId::CURSE_OF_AVERNUS_BUFF)
        {
            break;
        }
        game.advance(1);
    }
    assert!(
        game.hero(0)
            .effects
            .iter()
            .any(|effect| effect.id == EffectId::CURSE_OF_AVERNUS_BUFF),
        "a landed attack grants the rank-one Curse buff"
    );
    // KV curse_self_attack_speed 22.5: 1.5 s * 100 / (122 + 22.5), nearest millisecond.
    let denominator = base_speed * 2 + 45;
    let expected = (1500 * 200 * 2 + denominator) / (2 * denominator);
    let actual = game.hero(0).attack_time;
    assert!(
        actual == expected,
        "rank-one Curse of Avernus gives Abaddon +22.5 attack speed, so the 1.5s base interval becomes {expected}ms, observed {actual}ms"
    );
}

#[test]
fn jidi_pollen_bag_first_damage_pulse_lands_on_the_activation_tick() {
    let mut game = Match::seeded(
        &[(Team::Radiant, HeroId::KUNKKA), (Team::Dire, HeroId::LICH)],
        false,
        11,
    );
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(240, 0));
    game.disarm(0);
    game.disarm(1);
    game.cheat(0, Cheat::SetGameTime { seconds: 900 });
    game.cheat(0, Cheat::Madstone { amount: 16 });
    game.order(
        0,
        Order::CraftNeutral {
            artifact: 0,
            enchantment: 0,
        },
    );
    let pollen_bag = item_by_key("item_jidi_pollen_bag").expect("Pollen Bag ID");
    let offer = game
        .events(0)
        .find_map(|event| match event {
            EventKind::NeutralCrafting(offer)
                if offer.slot == SlotId(0) && offer.offer_tier == Some(2) =>
            {
                Some(offer)
            }
            _ => None,
        })
        .expect("crafting tier one opens a tier-two artifact offer");
    let artifact = offer
        .artifacts
        .iter()
        .position(|&item| item == pollen_bag)
        .unwrap_or_else(|| {
            panic!(
                "the seeded tier-two offer contains Jidi Pollen Bag, got {:?}",
                offer.artifacts
            )
        });
    game.order(
        0,
        Order::CraftNeutral {
            artifact: artifact as u8,
            enchantment: 0,
        },
    );
    assert!(
        game.hero(0)
            .neutral
            .is_some_and(|equipped| equipped.artifact == pollen_bag),
        "Kunkka has crafted Jidi Pollen Bag"
    );
    let target = game.handle(0, 1);
    game.order(
        0,
        Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::None,
        },
    );
    let mut activated_at = None;
    let mut first_damage = None;
    for _ in 0..(2 * SECOND) {
        let tick = game.view(0).tick;
        for event in game.events(0) {
            match event {
                EventKind::ItemUsed { item, .. } if *item == pollen_bag => {
                    activated_at = Some(tick)
                }
                EventKind::Damaged {
                    target: victim,
                    inflictor: Some(Inflictor::Item(item)),
                    ..
                } if *item == pollen_bag && *victim == target => {
                    first_damage.get_or_insert(tick);
                }
                _ => {}
            }
        }
        if first_damage.is_some() {
            break;
        }
        game.advance(1);
    }
    assert_eq!(
        first_damage.expect("Lich took a Pollen Bag tick")
            - activated_at.expect("Kunkka activated Pollen Bag"),
        0,
        "Jidi Pollen Bag's first damage pulse must land on its activation tick"
    );
}
