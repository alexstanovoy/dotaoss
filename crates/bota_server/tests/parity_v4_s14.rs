//! Gameplay and infrastructure parity witnesses for Dota 7.42a build 6997 (part 14).
//!
//! Every test in this file is a deterministic RED reproducer for a verified defect in
//! heroes, items, neutral units, replay projection, or client UI handling.

#![allow(clippy::too_many_lines)]

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use bota_client_core::{
    LiveLink, Source,
    ui::{App, Intent, Slot},
};
use bota_core::{DOTA_ID, NeutralAbility, NeutralKind, item_by_key, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Audience, Body, Cheat, ClientMsg, DamageKind, EffectId, EntityId,
    EventKind, Fixed, Heard, HeroId, Inflictor, ItemSlot, Line, Order, OutgoingOrder, Ping, PingAt,
    PingKind, PlayerId, RejectReason, ReplayRecord, ServerMsg, SlotId, Speaker, StatusFlags,
    Target, Team, TickMode, UnitKind, UnitView, Vec2, WorldView,
};
use bota_replay::project::TeamProjector;
use bota_server::{game::OrderDelay, local::LocalMatch};

const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

struct Match {
    game: LocalMatch,
    match_start: Option<ServerMsg>,
    views: Vec<Option<WorldView>>,
    events: Vec<Vec<(u32, EventKind)>>,
    heard: Vec<Vec<Heard>>,
}

impl Match {
    fn new(picks: &[(Team, HeroId)]) -> Self {
        let delays = vec![OrderDelay::NONE; picks.len()];
        Self::start(picks, &delays, false)
    }

    fn duel(radiant: HeroId, dire: HeroId) -> Self {
        Self::new(&[(Team::Radiant, radiant), (Team::Dire, dire)])
    }

    fn start(picks: &[(Team, HeroId)], delays: &[OrderDelay], recorded: bool) -> Self {
        let teams: Vec<_> = picks.iter().map(|&(team, _)| team).collect();
        let mut config = common::match_config(DOTA_ID, &teams);
        config.immortal_heroes = false;
        config.neutral_items = true;
        for (pick, &(_, hero)) in config.picks.iter_mut().zip(picks) {
            pick.hero = hero;
        }
        let opener = if recorded {
            LocalMatch::new_recorded
        } else {
            LocalMatch::new
        };
        let (game, opening) = opener(&config, delays).expect("match starts");
        let match_start = opening[0]
            .iter()
            .find(|msg| matches!(msg, ServerMsg::MatchStart { .. }))
            .cloned();
        let mut m = Self {
            game,
            match_start,
            views: vec![None; picks.len()],
            events: vec![Vec::new(); picks.len()],
            heard: vec![Vec::new(); picks.len()],
        };
        m.receive(opening);
        m.cheat(0, Cheat::CreepSpawning { on: false });
        for (seat, _) in picks.iter().enumerate() {
            m.place(seat, east(200 * seat as i32));
        }
        m.wait(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
        m
    }

    fn receive(&mut self, streams: Vec<Vec<ServerMsg>>) -> Vec<RejectReason> {
        let mut rejected = Vec::new();
        for (seat, messages) in streams.into_iter().enumerate() {
            for message in messages {
                match message {
                    ServerMsg::Snapshot { view } => self.views[seat] = Some(view),
                    ServerMsg::Events { tick, events } => {
                        self.events[seat].extend(events.into_iter().map(|e| (tick, e)));
                    }
                    ServerMsg::Heard(heard) => self.heard[seat].push(heard),
                    ServerMsg::OrderRejected { reason, .. } => rejected.push(reason),
                    _ => {}
                }
            }
        }
        rejected
    }

    fn issue(&mut self, seat: usize, unit: Option<EntityId>, order: Order) -> Vec<RejectReason> {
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
        self.receive(streams)
    }

    fn order(&mut self, seat: usize, order: Order) {
        let rejected = self.issue(seat, None, order);
        assert!(rejected.is_empty(), "{order:?} rejected with {rejected:?}");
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

    fn idle(&mut self, ticks: u32) -> Vec<RejectReason> {
        let orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
        let mut rejected = Vec::new();
        for _ in 0..ticks {
            let streams = self.game.step(&orders).expect("idle tick");
            rejected.extend(self.receive(streams));
        }
        rejected
    }

    fn wait(&mut self, ticks: u32) {
        let rejected = self.idle(ticks);
        assert!(rejected.is_empty(), "deferred rejections {rejected:?}");
    }

    fn view(&self, viewer: usize) -> &WorldView {
        self.views[viewer].as_ref().expect("seat snapshot")
    }

    fn unit(&self, viewer: usize, id: EntityId) -> &UnitView {
        self.view(viewer)
            .unit(id)
            .expect("standing unit in seat view")
    }

    fn hero_id(&self, seat: usize) -> EntityId {
        self.view(seat).players[seat].unit.expect("own hero handle")
    }

    fn hero(&self, seat: usize) -> &UnitView {
        self.unit(seat, self.hero_id(seat))
    }

    fn handle(&self, viewer: usize, seat: usize) -> EntityId {
        let hero = self.game.hero_of(seat).expect("seat hero");
        self.game.handle_of(viewer, hero).expect("visible hero")
    }

    fn target(&self, viewer: usize, seat: usize) -> Target {
        Target::Unit(self.handle(viewer, seat))
    }

    fn slot_of(&self, viewer: usize, unit: EntityId, ability: AbilityId) -> AbilitySlot {
        let slot = self
            .unit(viewer, unit)
            .abilities
            .iter()
            .position(|row| row.id == ability)
            .unwrap_or_else(|| panic!("unit {unit:?} lacks {ability:?}"));
        AbilitySlot(slot as u8)
    }

    fn slot(&self, seat: usize, ability: AbilityId) -> AbilitySlot {
        self.slot_of(seat, self.hero_id(seat), ability)
    }

    fn learn(&mut self, seat: usize, ability: AbilityId) {
        let slot = self.slot(seat, ability);
        self.cheat(seat, Cheat::LearnAbility { slot: slot.0 });
    }

    fn give(&mut self, seat: usize, key: &str) -> ItemSlot {
        let item = item_by_key(key).expect("catalogued item");
        self.cheat(seat, Cheat::Item { item });
        let slot = self
            .hero(seat)
            .items
            .iter()
            .position(|entry| entry.is_some_and(|entry| entry.id == item))
            .unwrap_or_else(|| panic!("seat {seat} lacks {key}"));
        ItemSlot(slot as u8)
    }

    fn give_shard(&mut self, seat: usize) {
        self.cheat(seat, Cheat::StartGame);
        self.cheat(seat, Cheat::SetGameTime { seconds: 905 });
        self.cheat(seat, Cheat::Gold { amount: 2000 });
        let shard = item_by_key("item_aghanims_shard").expect("catalogued shard");
        self.order(seat, Order::Buy { item: shard });
        self.wait(2);
    }

    fn cast(&mut self, seat: usize, ability: AbilityId, target: Target) {
        let slot = self.slot(seat, ability);
        self.order(seat, Order::Cast { slot, target });
    }

    fn use_item(&mut self, seat: usize, slot: ItemSlot, target: Target) {
        self.order(seat, Order::Use { slot, target });
    }

    fn has_effect(unit: &UnitView, effect: EffectId) -> bool {
        unit.effects.iter().any(|held| held.id == effect)
    }

    fn has_status(unit: &UnitView, flag: u32) -> bool {
        (unit.statuses.bits & flag) != 0
    }

    fn trees(&self) -> &[Vec2] {
        match self.match_start.as_ref().expect("match_start") {
            ServerMsg::MatchStart { info } => &info.trees,
            other => panic!("expected MatchStart, got {other:?}"),
        }
    }

    fn kill_seat(&mut self, seat: usize) {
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
    }
}

fn east(distance: i32) -> Vec2 {
    ARENA + Vec2::from_ints(distance, 0)
}

fn dist(a: Vec2, b: Vec2) -> i32 {
    let raw = bota_core::isqrt64(a.distance_squared(b));
    (raw / i64::from(Fixed::ONE.raw)) as i32
}

type ServerQueue = Rc<RefCell<Vec<ServerMsg>>>;
type ClientQueue = Rc<RefCell<Vec<ClientMsg>>>;

struct MemoryLink {
    inbox: ServerQueue,
    sent: ClientQueue,
}

impl LiveLink for MemoryLink {
    fn poll(&mut self) -> Vec<ServerMsg> {
        std::mem::take(&mut *self.inbox.borrow_mut())
    }

    fn send(&mut self, msg: &ClientMsg) -> std::io::Result<()> {
        self.sent.borrow_mut().push(msg.clone());
        Ok(())
    }

    fn is_closed(&self) -> bool {
        false
    }
}

fn build_client_app(
    match_start: ServerMsg,
    slot: SlotId,
    snapshot: WorldView,
) -> (App, ServerQueue, ClientQueue) {
    let inbox = Rc::new(RefCell::new(Vec::new()));
    let sent = Rc::new(RefCell::new(Vec::new()));
    let mut app = App::new(Source::Live(Box::new(MemoryLink {
        inbox: Rc::clone(&inbox),
        sent: Rc::clone(&sent),
    })));
    {
        let mut q = inbox.borrow_mut();
        q.push(ServerMsg::Welcome {
            player_id: PlayerId(1),
            slot: Some(slot),
            tick_rate: 30,
            mode: TickMode::Lockstep,
        });
        q.push(match_start);
        q.push(ServerMsg::Snapshot { view: snapshot });
    }
    app.pump(0.0);
    assert_eq!(app.my_slot, Some(slot), "setup: client seated");
    assert!(app.view().is_some(), "setup: client received snapshot");
    (app, inbox, sent)
}

// ---------------------------------------------------------------------------
// A1. Heroes
// ---------------------------------------------------------------------------

#[test]
fn s14_01_elder_titan_echo_stomp_spirit_damage_and_sleep_match_742a() {
    let mut game = Match::duel(HeroId::ELDER_TITAN, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 7 });
    for _ in 0..4 {
        game.learn(0, AbilityId::ECHO_STOMP);
    }
    game.place(0, ARENA);
    game.place(1, east(200));
    game.wait(2);

    // Without Astral Spirit out, Elder Titan performs both the Physical stomp (200 dmg, 4.4s)
    // and the Spirit's Magical stomp (stale 180 dmg, 5.0s instead of 200 dmg, 4.4s) at his own
    // position.
    let axe_id = game.hero_id(1);
    let mr = game.hero(1).magic_resist;
    let since = game.game.tick();

    game.cast(0, AbilityId::ECHO_STOMP, Target::None);
    let mut slept = false;
    for _ in 0..85 {
        game.wait(1);
        if game
            .hero(1)
            .effects
            .iter()
            .any(|e| e.id == EffectId::ECHO_STOMP_SLEEP)
        {
            slept = true;
            break;
        }
    }
    assert!(slept, "setup: Echo Stomp must put Axe to sleep");
    let sleep_total = game
        .hero(1)
        .effects
        .iter()
        .find(|e| e.id == EffectId::ECHO_STOMP_SLEEP)
        .and_then(|e| e.ticks_total)
        .expect("Echo Stomp sleep must report total duration");
    assert_eq!(
        sleep_total, 132,
        "Dota 7.42a: Rank 4 Echo Stomp sleep duration must be 4.4s (132 ticks, not stale 5.0s = 150 ticks), got {sleep_total}"
    );
    game.wait(2);

    let magic_dmg: i32 = game.events[1]
        .iter()
        .filter_map(|&(tick, ref ev)| match ev {
            EventKind::Damaged {
                target,
                amount,
                kind: DamageKind::Magical,
                inflictor: Some(Inflictor::Ability(AbilityId::ECHO_STOMP)),
                ..
            } if tick >= since && *target == axe_id => Some(*amount),
            _ => None,
        })
        .sum();
    assert!(
        magic_dmg > 0,
        "setup: Echo Stomp must deal magical spirit damage to Axe"
    );

    // Dota 7.41c / 7.42a: Rank 4 Echo Stomp deals 200 magical damage (not stale 180) and sleeps
    // for 4.4s = 132 ticks (not stale 5.0s = 150 ticks).
    let expected_200 = 200 * (Fixed::ONE.raw - mr.raw) / Fixed::ONE.raw;
    let expected_180 = 180 * (Fixed::ONE.raw - mr.raw) / Fixed::ONE.raw;
    assert!(
        (magic_dmg - expected_200).abs() <= 2,
        "Dota 7.42a: Rank 4 Echo Stomp spirit magical damage should be ~{expected_200} \
         (200 raw, MR {mr:?}), got {magic_dmg} (stale 180 raw would be ~{expected_180})"
    );
}

#[test]
fn s14_03_kotl_blinding_light_destroys_trees_in_150_radius_on_landing() {
    let mut game = Match::duel(HeroId::KEEPER_OF_THE_LIGHT, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 7 });
    for _ in 0..4 {
        game.learn(0, AbilityId::BLINDING_LIGHT);
    }

    let trees = game.trees().to_vec();
    let clear = &game.game.world().clearance;
    let radius = rules::units(rules::HERO_COLLISION);
    let dirs = [
        (1, 0),
        (-1, 0),
        (0, 1),
        (0, -1),
        (1, 1),
        (-1, 1),
        (1, -1),
        (-1, -1),
    ];

    // Pick a tree T and landing spot L 125u away from T (outside 100u, inside 150u),
    // with start S 400u back (Blinding Light knockback_distance = 400u) and cast center C 100u
    // further back so Axe is pushed straight toward L.
    let (tree_idx, tree_pos, cast_at, start_at, land_at) = trees
        .iter()
        .enumerate()
        .find_map(|(idx, &tpos)| {
            for (dx, dy) in dirs {
                let norm = if dx != 0 && dy != 0 { 1414 } else { 1000 };
                let step = |d: i32| Vec2::from_ints(dx * d * 1000 / norm, dy * d * 1000 / norm);
                let land = tpos - step(125);
                let start = land - step(400);
                let center = start - step(100);
                let d_land = dist(land, tpos);
                if (115..=135).contains(&d_land)
                    && clear.point_clear(start, radius)
                    && clear.point_clear(land, radius)
                    && clear.point_clear(center, radius)
                    && clear.capsule_clear(start, land, radius)
                    && trees
                        .iter()
                        .all(|&other| other == tpos || dist(other, land) > 170)
                {
                    return Some((idx as u32, tpos, center, start, land));
                }
            }
            None
        })
        .expect("setup: open Blinding Light knockback corridor ending 125u from a tree");

    game.place(0, cast_at);
    game.place(1, start_at);
    game.wait(2);

    game.cast(0, AbilityId::BLINDING_LIGHT, Target::Pos(cast_at));
    game.wait(35);

    let landed_dist = dist(game.hero(1).pos, tree_pos);
    assert!(
        (105..=145).contains(&landed_dist),
        "setup: expected Axe to land 105..=145u from tree (aim {land_at:?}, got {:?}, dist {landed_dist})",
        game.hero(1).pos
    );
    assert!(
        game.view(0).felled_trees.contains(&tree_idx),
        "Dota 7.42a: Blinding Light destroys trees within 150u of landing (Axe landed {landed_dist}u \
         from tree {tree_idx}, which was left standing)"
    );
    // Also verify trees outside 150u of the actual landing spot remain standing.
    let outside_felled: Vec<u32> = game
        .view(0)
        .felled_trees
        .iter()
        .copied()
        .filter(|&idx| dist(trees[idx as usize], game.hero(1).pos) > 160)
        .collect();
    assert!(
        outside_felled.is_empty(),
        "Blinding Light must not destroy trees outside 150u of landing (felled outside trees: {outside_felled:?})"
    );
}

#[test]
fn s14_04_kotl_spirit_form_illuminate_ghost_releases_wave_after_kotl_dies() {
    let mut game = Match::duel(HeroId::KEEPER_OF_THE_LIGHT, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 7 });
    for _ in 0..3 {
        game.learn(0, AbilityId::ILLUMINATE);
    }
    game.learn(0, AbilityId::SPIRIT_FORM);
    game.place(0, ARENA);
    // Place Axe 800u east: outside KotL's 575 attack range, inside Illuminate's 1550 range.
    game.place(1, east(800));
    game.wait(2);

    game.cast(0, AbilityId::SPIRIT_FORM, Target::None);
    game.wait(10);
    assert!(
        Match::has_effect(game.hero(0), EffectId::SPIRIT_FORM),
        "setup: KotL must be in Spirit Form"
    );

    let axe_id = game.hero_id(1);
    let since = game.game.tick();
    game.cast(0, AbilityId::ILLUMINATE, Target::Pos(east(800)));
    game.wait(15);

    // Kill KotL while the independent Spirit Form ghost is still channeling Illuminate.
    game.kill_seat(0);
    game.wait(120);

    let illuminate_dmg: i32 = game.events[1]
        .iter()
        .filter_map(|&(tick, ref ev)| match ev {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(AbilityId::ILLUMINATE)),
                ..
            } if tick >= since && *target == axe_id => Some(*amount),
            _ => None,
        })
        .sum();
    assert!(
        illuminate_dmg > 0,
        "Dota 7.42a: Spirit Form Illuminate ghost channels independently and must still release \
         its wave if KotL dies mid-channel (Illuminate dealt {illuminate_dmg} damage)"
    );
}

#[test]
fn s14_05_kotl_chakra_magic_reduces_charge_restore_time_of_basic_abilities() {
    let mut game = Match::new(&[
        (Team::Radiant, HeroId::KEEPER_OF_THE_LIGHT),
        (Team::Radiant, HeroId::SNIPER),
        (Team::Dire, HeroId::AXE),
    ]);
    game.cheat(0, Cheat::Levels { count: 7 });
    for _ in 0..4 {
        game.learn(0, AbilityId::CHAKRA_MAGIC);
    }
    game.learn(1, AbilityId::SHRAPNEL);
    game.place(0, ARENA);
    game.place(1, east(200));
    game.place(2, east(2000));
    game.wait(2);

    // Sniper spends 1 Shrapnel charge (35s = 1050 ticks restore time).
    game.cast(1, AbilityId::SHRAPNEL, Target::Pos(east(600)));
    game.wait(15);
    let shrapnel_slot = game.slot(1, AbilityId::SHRAPNEL);
    let restore_before = game.hero(1).abilities[usize::from(shrapnel_slot.0)].charge_restore_left;
    let t_before = game.game.tick();
    assert!(
        restore_before > 800,
        "setup: Shrapnel must be recharging a spent charge (got {restore_before})"
    );

    // KotL casts Rank 4 Chakra Magic (5.5s = 165 ticks CDR) on Sniper.
    let sniper_target = game.target(0, 1);
    game.cast(0, AbilityId::CHAKRA_MAGIC, sniper_target);
    game.wait(20);

    let restore_after = game.hero(1).abilities[usize::from(shrapnel_slot.0)].charge_restore_left;
    let elapsed = game.game.tick() - t_before;
    let reduced = restore_before.saturating_sub(restore_after);
    assert!(
        (elapsed + 164..=elapsed + 166).contains(&reduced),
        "Dota 7.42a: Chakra Magic must reduce charge restore time on basic charge-based abilities \
         by exact 5.5s (165 ticks); restore dropped by {reduced} ticks over {elapsed} elapsed ticks"
    );
}

#[test]
fn s14_06_kotl_will_o_wisp_hypnotizes_and_pulls_enemy_creeps() {
    let mut game = Match::duel(HeroId::KEEPER_OF_THE_LIGHT, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 6 });
    game.give(0, "item_ultimate_scepter");
    game.place(0, ARENA);
    game.place(1, east(3000));
    game.wait(2);

    let spawn_at = east(260);
    game.cheat(
        0,
        Cheat::CreateCreeps {
            enemy: true,
            at: spawn_at,
        },
    );
    game.wait(2);
    let creep_id = game
        .view(0)
        .units
        .iter()
        .find(|u| {
            u.team == Team::Dire
                && matches!(u.kind, UnitKind::CreepMelee | UnitKind::CreepRanged)
                && dist(u.pos, ARENA) < 500
        })
        .expect("setup: spawned enemy lane creep near arena")
        .id;

    game.cast(0, AbilityId::WILL_O_WISP, Target::Pos(ARENA));
    // Wait past initial off duration (1.0s = 30 ticks) into the first active flicker.
    let mut hypnotized = false;
    for _ in 0..55 {
        game.wait(1);
        if let Some(creep) = game.view(0).unit(creep_id)
            && Match::has_effect(creep, EffectId::WILL_O_WISP)
        {
            hypnotized = true;
            break;
        }
    }
    assert!(
        hypnotized,
        "Dota 7.42a: Will-O-Wisp must hypnotize and pull enemy creeps within its radius \
         (not only enemy heroes)"
    );
}

#[test]
fn s14_07_leshrac_split_earth_stuns_for_1_7s_51_ticks() {
    let mut game = Match::duel(HeroId::LESHRAC, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 7 });
    for _ in 0..4 {
        game.learn(0, AbilityId::SPLIT_EARTH);
    }
    game.place(0, ARENA);
    game.place(1, east(300));
    game.wait(2);

    game.cast(0, AbilityId::SPLIT_EARTH, Target::Pos(east(300)));
    let mut stunned_ticks = 0u32;
    for _ in 0..90 {
        game.wait(1);
        if Match::has_status(game.hero(1), StatusFlags::STUNNED) {
            stunned_ticks += 1;
        } else if stunned_ticks > 0 {
            break;
        }
    }
    assert_eq!(
        stunned_ticks, 51,
        "Dota 7.42a: Split Earth stun duration is 1.7s (51 ticks at 30 Hz), got {stunned_ticks} \
         (reads legacy AbilityDuration 1.6s = 48 ticks instead of AbilityValues.duration 1.7s)"
    );
}

#[test]
fn s14_08_leshrac_nihilism_does_not_dispel_invulnerable_cyclone() {
    let mut game = Match::duel(HeroId::LESHRAC, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 6 });
    game.give(0, "item_ultimate_scepter");
    let euls = game.give(1, "item_cyclone");
    game.place(0, ARENA);
    game.place(1, east(300));
    game.wait(2);

    game.cast(0, AbilityId::GREATER_LIGHTNING_STORM, Target::None);
    game.wait(4);
    assert!(
        Match::has_effect(game.hero(0), EffectId::LESHRAC_NIHILISM),
        "setup: Leshrac must have Nihilism active"
    );

    let leshrac_from_axe = game.target(1, 0);
    game.use_item(1, euls, leshrac_from_axe);
    game.wait(15);

    assert!(
        Match::has_status(game.hero(0), StatusFlags::INVULNERABLE),
        "Dota 7.42a: Nihilism does not work on invulnerable units and must not continuously \
         self-dispel an enemy Eul's Cyclone (Leshrac lost Cyclone invulnerability within 0.5s)"
    );
}

#[test]
fn s14_09_night_stalker_midnight_feast_cannot_target_creep_hero_spirit_bear() {
    let mut game = Match::duel(HeroId::NIGHT_STALKER, HeroId::LONE_DRUID);
    game.cheat(0, Cheat::Levels { count: 6 });
    game.cheat(0, Cheat::TimeOfDay { night: true });
    game.learn(0, AbilityId::MIDNIGHT_FEAST);
    game.place(0, ARENA);
    game.place(1, east(200));
    game.wait(2);

    game.cast(1, AbilityId::SPIRIT_BEAR, Target::None);
    game.wait(25);
    let bear_dire_id = game
        .view(1)
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepHero)
        .expect("setup: Dire Spirit Bear summoned")
        .id;
    let bear_rad_id = game
        .view(0)
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepHero)
        .expect("setup: Radiant sees Dire Spirit Bear")
        .id;

    let slot = game.slot(0, AbilityId::MIDNIGHT_FEAST);
    let rejected = game.issue(
        0,
        None,
        Order::Cast {
            slot,
            target: Target::Unit(bear_rad_id),
        },
    );
    game.wait(25);

    let bear_alive = game.view(1).unit(bear_dire_id).is_some_and(|u| u.hp > 0);
    assert!(
        !rejected.is_empty() && bear_alive,
        "Dota 7.42a: Midnight Feast must NOT target or instant-kill Creep-Heroes like Lone \
         Druid's Spirit Bear (rejected={rejected:?}, bear_alive={bear_alive})"
    );
}

#[test]
fn s14_10_sven_scepter_storm_hammer_blocked_by_linkens_on_cast_without_flying() {
    let mut game = Match::duel(HeroId::SVEN, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 7 });
    for _ in 0..4 {
        game.learn(0, AbilityId::STORM_BOLT);
    }
    game.give(0, "item_ultimate_scepter");
    let linkens = game.give(1, "item_sphere");
    game.place(0, ARENA);
    game.place(1, east(650));
    game.wait(2);

    let sven_start = game.hero(0).pos;
    let axe_from_sven = game.target(0, 1);
    game.cast(0, AbilityId::STORM_BOLT, axe_from_sven);
    game.wait(45);

    let linkens_cd = game.hero(1).items[usize::from(linkens.0)]
        .expect("Linken's still held")
        .cooldown_left;
    let moved = dist(sven_start, game.hero(0).pos);
    assert!(
        linkens_cd > 0,
        "setup: Linken's Sphere must trigger on Scepter Storm Hammer"
    );
    assert_eq!(
        moved, 0,
        "Dota 7.37+/7.42a: Scepter Storm Hammer must be blocked by Linken's Sphere on ability \
         cast with 0 travel (Sven flew {moved}u into the Linken's target)"
    );
}

#[test]
fn s14_11_wraith_king_wraithfire_blast_dot_and_slow_start_after_stun_ends() {
    let mut game = Match::duel(HeroId::WRAITH_KING, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 7 });
    for _ in 0..4 {
        game.learn(0, AbilityId::WRAITHFIRE_BLAST);
    }
    game.place(0, ARENA);
    game.place(1, east(250));
    game.wait(2);

    let axe_from_wk = game.target(0, 1);
    game.cast(0, AbilityId::WRAITHFIRE_BLAST, axe_from_wk);

    // Wait for projectile impact (stun starts).
    let mut saw_stun = false;
    for _ in 0..40 {
        game.wait(1);
        if Match::has_status(game.hero(1), StatusFlags::STUNNED) {
            saw_stun = true;
            break;
        }
    }
    assert!(saw_stun, "setup: Wraithfire Blast must stun Axe");

    // Advance until the 1.8s (54 tick) stun ends.
    for _ in 0..70 {
        game.wait(1);
        if !Match::has_status(game.hero(1), StatusFlags::STUNNED) {
            break;
        }
    }
    assert!(
        !Match::has_status(game.hero(1), StatusFlags::STUNNED),
        "setup: Wraithfire Blast stun must finish"
    );

    // Advance 55 ticks (1.83s) past stun end: the 2.0s (60-tick) DoT & slow must still be active,
    // and must expire within the next 10 ticks.
    game.wait(55);
    assert!(
        Match::has_effect(game.hero(1), EffectId::WRAITHFIRE_BLAST_DOT),
        "Dota 7.42a: Wraithfire Blast's 2.0s DoT and slow apply AFTER the stun ends, so it must still be active 55 ticks after stun expiry"
    );
    game.wait(10);
    assert!(
        !Match::has_effect(game.hero(1), EffectId::WRAITHFIRE_BLAST_DOT),
        "Dota 7.42a: Wraithfire Blast's 2.0s post-stun DoT must finish after 60 ticks"
    );
}

#[test]
fn s14_12_troll_warlord_battle_stance_grants_armor_per_bonus_attack_speed() {
    let mut game = Match::duel(HeroId::TROLL_WARLORD, HeroId::AXE);
    game.place(0, ARENA);
    game.place(1, east(2000));
    game.wait(2);

    // Switch Troll Warlord into Melee Battle Stance.
    game.cast(0, AbilityId::SWITCH_STANCE, Target::None);
    game.wait(3);
    let armor_before = game.hero(0).armor;

    // Hyperstone grants +60 bonus attack speed and 0 agility/armor -> +2 armor (+1 per 30 AS).
    game.give(0, "item_hyperstone");
    game.wait(2);
    let armor_after = game.hero(0).armor;
    assert_eq!(
        armor_after,
        armor_before + Fixed::from_int(2),
        "Dota 7.42a: Troll Warlord Battle Stance innate grants exact +1 armor per 30 bonus attack \
         speed (+2 armor from Hyperstone's +60 AS); armor was {armor_after:?} (before {armor_before:?})"
    );
}

#[test]
fn s14_13_troll_warlord_battle_trance_grants_phased_movement() {
    let mut game = Match::duel(HeroId::TROLL_WARLORD, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 6 });
    game.learn(0, AbilityId::BATTLE_TRANCE);
    game.place(0, ARENA);
    game.place(1, east(400));
    game.wait(2);

    game.cast(0, AbilityId::BATTLE_TRANCE, Target::None);
    game.wait(5);
    assert!(
        Match::has_effect(game.hero(0), EffectId::BATTLE_TRANCE),
        "setup: Battle Trance must be active"
    );
    assert!(
        Match::has_status(game.hero(0), StatusFlags::PHASED),
        "Dota 7.31+/7.42a: Battle Trance must grant phased movement (StatusFlags::PHASED)"
    );
}

#[test]
fn s14_14_troll_warlord_battle_trance_allows_move_orders_when_no_target_in_range() {
    let mut game = Match::duel(HeroId::TROLL_WARLORD, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 6 });
    game.learn(0, AbilityId::BATTLE_TRANCE);
    game.place(0, ARENA);
    game.place(1, east(3500));
    game.wait(2);

    game.cast(0, AbilityId::BATTLE_TRANCE, Target::None);
    game.wait(5);
    assert!(
        Match::has_effect(game.hero(0), EffectId::BATTLE_TRANCE),
        "setup: Battle Trance must be active"
    );

    let start = game.hero(0).pos;
    let rejected = game.issue(
        0,
        None,
        Order::Move {
            target: Target::Pos(east(500)),
        },
    );
    game.wait(20);
    let moved = dist(start, game.hero(0).pos);
    assert!(
        rejected.is_empty() && moved > 100,
        "Dota 7.35+/7.42a: Battle Trance must accept Move orders when no valid targets exist \
         within 900 range (rejected={rejected:?}, moved={moved}u)"
    );
    // Once an enemy enters Battle Trance's 900u search range, Move orders must be locked again.
    let troll_pos = game.hero(0).pos;
    game.place(1, troll_pos + Vec2::from_ints(500, 0));
    game.wait(2);
    let locked = game.issue(
        0,
        None,
        Order::Move {
            target: Target::Pos(troll_pos - Vec2::from_ints(400, 0)),
        },
    );
    assert!(
        !locked.is_empty(),
        "Battle Trance must lock Move orders once a valid enemy target is within 900u"
    );
}

#[test]
fn s14_15_vengeful_spirit_retribution_gains_melee_bonuses_on_power_treads() {
    let mut game = Match::duel(HeroId::VENGEFUL_SPIRIT, HeroId::AXE);
    game.place(0, ARENA);
    game.place(1, east(2000));
    game.wait(2);

    let ms_before = game.hero(0).move_speed;
    // Power Treads grants +55 MS to melee heroes and +45 MS to ranged heroes.
    // Retribution innate makes Vengeful Spirit count as both ranged and melee for bonuses.
    game.give(0, "item_power_treads");
    game.wait(2);
    let ms_gain = game.hero(0).move_speed - ms_before;
    assert_eq!(
        ms_gain,
        Fixed::from_int(55),
        "Dota 7.41+/7.42a: Vengeful Spirit's Retribution innate counts her as both ranged and \
         melee, so Power Treads must grant the melee +55 MS bonus (got +{ms_gain:?})"
    );
}

#[test]
fn s14_16_vengeful_spirit_scepter_strong_illusion_keeps_full_hero_vision() {
    let mut game = Match::duel(HeroId::VENGEFUL_SPIRIT, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 6 });
    game.learn(0, AbilityId::VENGEANCE_AURA);
    game.cheat(0, Cheat::TimeOfDay { night: false });
    game.give(0, "item_ultimate_scepter");
    game.place(0, ARENA);
    game.place(1, east(2500));
    game.wait(2);

    game.kill_seat(0);
    game.wait(5);

    let illusion = game
        .view(0)
        .units
        .iter()
        .find(|u| Match::has_effect(u, EffectId::VENGEANCE_HYBRID))
        .expect("setup: Scepter death spawns VENGEANCE_HYBRID strong illusion");
    assert_eq!(
        illusion.vision_radius,
        Some(Fixed::from_int(1800)),
        "Dota 7.41e+/7.42a: Vengeful Spirit Aghanim's Scepter strong illusion no longer suffers \
         the 800/400 illusion vision penalty (expected 1800 daytime vision, got {:?})",
        illusion.vision_radius
    );
}

// ---------------------------------------------------------------------------
// A2. Items
// ---------------------------------------------------------------------------

#[test]
fn s14_17a_force_staff_pushes_rooted_target() {
    let mut game = Match::duel(HeroId::AXE, HeroId::AXE);
    let force = game.give(0, "item_force_staff");
    let atos = game.give(1, "item_rod_of_atos");
    game.place(0, ARENA);
    game.place(1, east(400));
    game.wait(2);

    let rad_from_dire = game.target(1, 0);
    game.use_item(1, atos, rad_from_dire);
    game.wait(20);
    assert!(
        Match::has_status(game.hero(0), StatusFlags::ROOTED),
        "setup: Radiant Axe must be rooted by Rod of Atos"
    );

    let start = game.hero(0).pos;
    let self_target = Target::Unit(game.hero_id(0));
    let _ = game.issue(
        0,
        None,
        Order::Use {
            slot: force,
            target: self_target,
        },
    );
    game.wait(25);

    let moved = dist(start, game.hero(0).pos);
    assert!(
        (moved - 600).abs() <= 5,
        "Dota 7.42a: Force Staff must push Rooted targets full 600u (moved {moved}u)"
    );
}

#[test]
fn s14_17b_force_staff_does_not_push_or_break_non_bkb_pounce_leash() {
    let mut game = Match::duel(HeroId::AXE, HeroId::SLARK);
    let force = game.give(0, "item_force_staff");
    game.learn(1, AbilityId::POUNCE);
    game.place(0, ARENA);
    game.place(1, east(180));
    game.wait(2);

    common::face_hero_toward_hero(&mut game.game, 1, 0);
    game.cast(1, AbilityId::POUNCE, Target::None);
    game.wait(15);
    assert!(
        Match::has_status(game.hero(0), StatusFlags::LEASHED),
        "setup: Radiant Axe must be Leashed by Slark Pounce"
    );

    let self_target = Target::Unit(game.hero_id(0));
    let _ = game.issue(
        0,
        None,
        Order::Use {
            slot: force,
            target: self_target,
        },
    );
    game.wait(25);

    assert!(
        Match::has_status(game.hero(0), StatusFlags::LEASHED),
        "Dota 7.36a+/7.42a: Force Staff cannot be used to move or break Pounce Leash on a \
         non-Debuff-Immune target (Leash was broken)"
    );
}

#[test]
fn s14_18_harpoon_tree_pull_does_not_move_rooted_caster() {
    let mut game = Match::duel(HeroId::SVEN, HeroId::AXE);
    let harpoon = game.give(0, "item_harpoon");
    let atos = game.give(1, "item_rod_of_atos");

    let trees = game.trees().to_vec();
    let clear = &game.game.world().clearance;
    let radius = rules::units(rules::HERO_COLLISION);
    let (tree_pos, sven_at, axe_at) = trees
        .iter()
        .find_map(|&tpos| {
            for d in [380, 440, 500] {
                for (dx, dy) in [(d, 0), (-d, 0), (0, d), (0, -d)] {
                    let sven = tpos + Vec2::from_ints(dx, dy);
                    let axe = sven + Vec2::from_ints(0, 200);
                    if clear.point_clear(sven, radius) && clear.point_clear(axe, radius) {
                        return Some((tpos, sven, axe));
                    }
                }
            }
            None
        })
        .expect("setup: open ground 380..=500u from a standing tree");

    game.place(0, sven_at);
    game.place(1, axe_at);
    game.wait(2);

    let sven_from_axe = game.target(1, 0);
    game.use_item(1, atos, sven_from_axe);
    game.wait(20);
    assert!(
        Match::has_status(game.hero(0), StatusFlags::ROOTED),
        "setup: Sven must be Rooted by Rod of Atos"
    );

    let start = game.hero(0).pos;
    let _ = game.issue(
        0,
        None,
        Order::Use {
            slot: harpoon,
            target: Target::Pos(tree_pos),
        },
    );
    game.wait(25);

    let moved = dist(start, game.hero(0).pos);
    let harpoon_cd = game.hero(0).items[usize::from(harpoon.0)]
        .expect("Harpoon still equipped")
        .cooldown_left;
    assert_eq!(
        moved, 0,
        "Dota 7.41c+/7.42a: Harpoon Draw Forth targeting a tree must NOT pull the caster while \
         Rooted (Sven moved {moved}u toward the tree)"
    );
    assert!(
        harpoon_cd > 0,
        "Harpoon tree cast while Rooted must still spend cooldown without moving caster"
    );
}

// ---------------------------------------------------------------------------
// A3. Neutral Units
// ---------------------------------------------------------------------------

#[test]
fn s14_21_ice_shaman_icefire_bomb_can_target_and_damage_enemy_tower() {
    let mut game = Match::duel(HeroId::CHEN, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 7 });
    for _ in 0..4 {
        game.learn(0, AbilityId::HOLY_PERSUASION);
    }
    game.learn(0, AbilityId::HAND_OF_GOD);
    game.give_shard(0);
    game.cheat(0, Cheat::Invulnerable { on: true });

    // Locate Dire mid Tier 1 tower and position Chen + spawned Ice Shaman in 500u range.
    let tower_pos = game
        .view(0)
        .units
        .iter()
        .filter(|u| u.team == Team::Dire && u.kind == UnitKind::Tower)
        .min_by_key(|u| dist(u.pos, ARENA))
        .expect("setup: Dire tower exists")
        .pos;
    let tower_id = game
        .view(0)
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::Tower && u.pos == tower_pos)
        .expect("setup: Dire tower id")
        .id;

    let stand = tower_pos + Vec2::from_ints(-420, -420);
    game.place(0, stand);
    game.place(1, east(3500));
    game.wait(2);

    let creep = game.game.world_mut().spawn_neutral(
        NeutralKind::IceShaman,
        stand + Vec2::from_ints(80, 0),
        0,
        0,
    );
    game.wait(2);
    let shaman_id = game
        .game
        .handle_of(0, creep)
        .expect("setup: visible shaman");
    game.cast(0, AbilityId::HOLY_PERSUASION, Target::Unit(shaman_id));
    game.wait(15);
    assert_eq!(
        game.unit(0, shaman_id).team,
        Team::Radiant,
        "setup: Chen dominated Ancient Ice Shaman"
    );

    let since = game.game.tick();
    let bomb = NeutralAbility::IcefireBomb.id();
    let bomb_slot = game.slot_of(0, shaman_id, bomb);
    let _ = game.issue(
        0,
        Some(shaman_id),
        Order::Cast {
            slot: bomb_slot,
            target: Target::Unit(tower_id),
        },
    );
    game.wait(70);

    let bomb_dmg: i32 = game.events[0]
        .iter()
        .filter_map(|&(tick, ref ev)| match ev {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(ability)),
                ..
            } if tick >= since && *target == tower_id && *ability == bomb => Some(*amount),
            _ => None,
        })
        .sum();
    assert!(
        bomb_dmg > 0,
        "Dota 7.42a: Ice Shaman Icefire Bomb has DOTA_UNIT_TARGET_BUILDING and \
         building_damage_pct=25; enemy tower took zero Icefire Bomb damage (got {bomb_dmg})"
    );
}

// ---------------------------------------------------------------------------
// B. Infrastructure (Economy, Replay Projection, Client UI)
// ---------------------------------------------------------------------------

#[test]
fn s14_24_replay_team_projector_preserves_team_ping_on_visible_dropped_loot() {
    let picks = [(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::AXE)];
    let delays = [OrderDelay::NONE, OrderDelay::NONE];
    let mut game = Match::start(&picks, &delays, true);
    let branch = game.give(0, "item_branches");
    game.place(0, ARENA);
    game.place(1, east(2500));
    game.wait(2);

    game.order(
        0,
        Order::Put {
            slot: branch,
            target: Target::Pos(east(50)),
        },
    );
    game.wait(10);
    let loot_id = game
        .view(0)
        .loot
        .first()
        .expect("setup: dropped Iron Branch visible in Radiant view.loot")
        .id;

    let ping_line = Line {
        to: Audience::Team,
        body: Body::Ping(Ping {
            kind: PingKind::Regular,
            at: PingAt::Unit(loot_id),
        }),
    };
    let step = game
        .game
        .step_with_lines(&[&[], &[]], &[&[ping_line], &[]])
        .expect("step with loot ping");
    game.receive(step.streams);
    assert!(
        game.heard[0].iter().any(|h| matches!(
            h.line.body,
            Body::Ping(Ping {
                at: PingAt::Unit(_),
                ..
            })
        )),
        "setup: live Radiant stream received the dropped-loot entity ping"
    );

    let mut projector = TeamProjector::new(Team::Radiant);
    if let Some(start) = &game.match_start {
        let _ = projector.project_record(&ReplayRecord::Msg(start.clone()));
    }
    let mut replayed_ping = false;
    for rec in game.game.take_records() {
        if let Some(ServerMsg::Heard(heard)) = projector.project_record(&rec)
            && matches!(
                heard.line.body,
                Body::Ping(Ping {
                    at: PingAt::Unit(_),
                    ..
                })
            )
        {
            replayed_ping = true;
        }
    }
    assert!(
        replayed_ping,
        "Replay parity: TeamProjector dropped Radiant's team ping on visible dropped loot \
         (checks only curr_visible_units, omitting curr_order_objects)"
    );
}

#[test]
fn s14_25_client_ui_chat_dead_flag_matches_respawn_state_not_unit_visibility() {
    let mut game = Match::duel(HeroId::AXE, HeroId::AXE);
    game.place(0, ARENA);
    game.place(1, east(4000)); // Dire Axe alive in Radiant's fog
    game.wait(2);
    game.kill_seat(0); // Radiant Axe dead
    game.wait(3);

    let snap = game.view(0).clone();
    assert!(
        snap.players[0].respawn_left > 0 && snap.players[0].unit.is_some(),
        "setup: dead Radiant seat has respawn_left > 0 and keeps own unit handle"
    );
    assert!(
        snap.players[1].respawn_left == 0 && snap.players[1].unit.is_none(),
        "setup: alive fogged Dire seat has respawn_left == 0 and unit == None"
    );

    let (mut app, inbox, _) =
        build_client_app(game.match_start.clone().expect("start"), SlotId(0), snap);
    {
        let mut q = inbox.borrow_mut();
        q.push(ServerMsg::Heard(Heard {
            tick: Some(game.game.tick()),
            from: Speaker::Seat(SlotId(0)),
            line: Line {
                to: Audience::Team,
                body: Body::Text("dead ally".to_string()),
            },
        }));
        q.push(ServerMsg::Heard(Heard {
            tick: Some(game.game.tick()),
            from: Speaker::Seat(SlotId(1)),
            line: Line {
                to: Audience::All,
                body: Body::Text("alive fogged enemy".to_string()),
            },
        }));
    }
    app.pump(0.0);

    let lines: Vec<_> = app.chat.lines().collect();
    assert_eq!(lines.len(), 2, "setup: two chat lines recorded");
    assert!(
        lines[0].dead,
        "Client UI: dead teammate (respawn_left > 0) must be marked dead=true in chat"
    );
    assert!(
        !lines[1].dead,
        "Client UI: alive fogged enemy (respawn_left == 0, unit == None) must be marked dead=false in chat"
    );
}

#[test]
fn s14_26_client_ui_pressing_passive_ability_does_not_emit_cast_or_clear_aim() {
    let mut game = Match::duel(HeroId::SVEN, HeroId::AXE);
    game.learn(0, AbilityId::STORM_BOLT);
    game.learn(0, AbilityId::GREAT_CLEAVE);
    game.wait(2);

    let snap = game.view(0).clone();
    let storm_slot = game.slot(0, AbilityId::STORM_BOLT).0;
    let cleave_slot = game.slot(0, AbilityId::GREAT_CLEAVE).0;
    assert!(
        snap.unit(game.hero_id(0)).expect("sven").abilities[usize::from(cleave_slot)].passive,
        "setup: Great Cleave slot must be passive"
    );

    let (mut app, _, sent) =
        build_client_app(game.match_start.clone().expect("start"), SlotId(0), snap);

    // Arm Storm Hammer, then press passive Great Cleave.
    app.act(Intent::Press {
        slot: Slot::Ability(storm_slot),
        ctrl: false,
    });
    assert_eq!(
        app.aiming,
        Some(Slot::Ability(storm_slot)),
        "setup: Storm Hammer is armed"
    );
    sent.borrow_mut().clear();

    app.act(Intent::Press {
        slot: Slot::Ability(cleave_slot),
        ctrl: false,
    });
    let emitted_orders: Vec<_> = sent
        .borrow()
        .iter()
        .filter(|msg| matches!(msg, ClientMsg::Order { .. }))
        .cloned()
        .collect();
    assert!(
        emitted_orders.is_empty() && app.aiming == Some(Slot::Ability(storm_slot)),
        "Client UI: pressing a passive ability slot must do nothing (emitted={emitted_orders:?}, \
         aiming={:?})",
        app.aiming
    );
}
