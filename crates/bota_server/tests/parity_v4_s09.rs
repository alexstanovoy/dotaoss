//! Gameplay and infrastructure parity witnesses for the Dota 7.42a build 6997 review (part 09).
//!
//! Every test in this file witnesses a concrete, reproducible defect across the assigned
//! heroes, items, neutral creeps, and server/replay/wire/client infrastructure.

#![allow(clippy::too_many_lines)]

mod common;

use std::io::Read;

use bota_client_core::{ClientSession, Inbox, MatchStatic, Observer, SessionOptions, Transport};
use bota_core::{DOTA_ID, NeutralAbility, NeutralKind, item_by_key, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, ClientMsg, ControlKind, DamageKind, EffectId, EntityId,
    EventKind, Fixed, FrameReader, HeroId, Inflictor, ItemId, ItemSlot, MAX_DECODED_BYTES,
    MAX_PAYLOAD_LEN, ObjectiveKind, ObjectiveSet, Order, OutgoingOrder, RejectReason, ReplayRecord,
    RuneKind, ServerMsg, SkippedTick, SlotId, StatusFlags, TalentSlot, Target, Team, TickMode,
    UnitKind, UnitView, Vec2, WorldView, decode_payload, encode_frame_to_vec,
};
use bota_replay::{project::TeamProjector, reader::UnpackedReplay, writer::ReplayWriter};
use bota_server::{
    game::{ItemStack, NeutralSlot, OrderDelay},
    game_loop::ServerOpts,
    local::LocalMatch,
};

const WEST: Vec2 = Vec2::from_ints(8000, 5000);
const EAST: Vec2 = Vec2::from_ints(8250, 5000);
const FAR_FOG: Vec2 = Vec2::from_ints(2000, 14000);
const SECOND: u32 = rules::TICKS_PER_SECOND;

struct Match {
    game: LocalMatch,
    match_start: Option<ServerMsg>,
    views: Vec<Option<WorldView>>,
    events: Vec<Vec<EventKind>>,
    history: Vec<Vec<WorldView>>,
}

impl Match {
    fn duel(radiant: HeroId, dire: HeroId) -> Self {
        Self::new(&[(Team::Radiant, radiant), (Team::Dire, dire)], false)
    }

    fn new(picks: &[(Team, HeroId)], record: bool) -> Self {
        Self::new_with_objectives(picks, record, None)
    }

    fn new_with_objectives(
        picks: &[(Team, HeroId)],
        record: bool,
        objectives: Option<ObjectiveSet>,
    ) -> Self {
        let teams: Vec<_> = picks.iter().map(|&(team, _)| team).collect();
        let mut config = common::match_config(DOTA_ID, &teams);
        config.master_key = [7; 32];
        config.immortal_heroes = false;
        config.neutral_items = true;
        if let Some(obj) = objectives {
            config.rules.objectives = obj;
        }
        for (pick, &(_, hero)) in config.picks.iter_mut().zip(picks) {
            pick.hero = hero;
        }
        let delays = vec![OrderDelay::NONE; picks.len()];
        let (game, streams) = if record {
            LocalMatch::new_recorded(&config, &delays)
        } else {
            LocalMatch::new(&config, &delays)
        }
        .expect("local match starts");
        let match_start = record.then(|| {
            streams[0]
                .iter()
                .find(|message| matches!(message, ServerMsg::MatchStart { .. }))
                .expect("match start message")
                .clone()
        });
        let mut game = Self {
            game,
            match_start,
            views: vec![None; picks.len()],
            events: vec![Vec::new(); picks.len()],
            history: vec![Vec::new(); picks.len()],
        };
        game.record(streams);
        game.cheat(0, Cheat::CreepSpawning { on: false });
        for (seat, &(team, _)) in picks.iter().enumerate() {
            game.place(seat, if team == Team::Radiant { WEST } else { EAST });
        }
        game.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
        game
    }

    fn record(&mut self, streams: Vec<Vec<ServerMsg>>) {
        for (seat, stream) in streams.into_iter().enumerate() {
            for message in stream {
                match message {
                    ServerMsg::Snapshot { view } => {
                        if self.match_start.is_some() {
                            self.history[seat].push(view.clone());
                        }
                        self.views[seat] = Some(view);
                    }
                    ServerMsg::Events { events, .. } => self.events[seat].extend(events),
                    _ => {}
                }
            }
        }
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
        let streams = self.game.step(&orders).expect("order advances match");
        let rejected = streams[seat]
            .iter()
            .filter_map(|msg| match msg {
                ServerMsg::OrderRejected { reason, .. } => Some(*reason),
                _ => None,
            })
            .collect();
        self.record(streams);
        rejected
    }

    fn order(&mut self, seat: usize, unit: Option<EntityId>, order: Order) {
        let rejected = self.issue(seat, unit, order);
        assert!(
            rejected.is_empty(),
            "setup precondition: order {order:?} was rejected: {rejected:?}"
        );
    }

    fn cheat(&mut self, seat: usize, cheat: Cheat) {
        self.order(seat, None, Order::Cheat { cheat });
    }

    fn place(&mut self, seat: usize, at: Vec2) {
        self.cheat(seat, Cheat::Teleport { at });
        self.order(
            seat,
            None,
            Order::Move {
                target: Target::None,
            },
        );
    }

    fn advance(&mut self, ticks: u32) {
        let orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
        for _ in 0..ticks {
            let streams = self.game.step(&orders).expect("idle tick advances match");
            self.record(streams);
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

    fn view(&self, seat: usize) -> &WorldView {
        self.views[seat].as_ref().expect("seat received a snapshot")
    }

    fn handle(&self, viewer: usize, owner: usize) -> EntityId {
        let hero = self.game.hero_of(owner).expect("seat has a hero");
        self.game
            .handle_of(viewer, hero)
            .expect("hero is visible to viewer")
    }

    fn hero(&self, seat: usize) -> &UnitView {
        self.view(seat)
            .unit(self.handle(seat, seat))
            .expect("own hero in snapshot")
    }

    fn slot(&self, seat: usize, ability: AbilityId) -> AbilitySlot {
        let index = self
            .hero(seat)
            .abilities
            .iter()
            .position(|slot| slot.id == ability)
            .unwrap_or_else(|| panic!("missing ability {ability:?} in seat {seat}"));
        AbilitySlot(index as u8)
    }

    fn learn(&mut self, seat: usize, ability: AbilityId) {
        self.cheat(
            seat,
            Cheat::LearnAbility {
                slot: self.slot(seat, ability).0,
            },
        );
    }

    fn cast(&mut self, seat: usize, ability: AbilityId, target: Target) {
        self.order(
            seat,
            None,
            Order::Cast {
                slot: self.slot(seat, ability),
                target,
            },
        );
    }

    fn give(&mut self, seat: usize, key: &str) -> ItemSlot {
        let item = item_by_key(key).unwrap_or_else(|| panic!("missing catalogued item {key}"));
        self.cheat(seat, Cheat::Item { item });
        let index = self
            .hero(seat)
            .items
            .iter()
            .rposition(|held| held.is_some_and(|it| it.id == item))
            .unwrap_or_else(|| panic!("missing item {key} in seat {seat}"));
        ItemSlot(index as u8)
    }

    fn use_item(&mut self, seat: usize, slot: ItemSlot, target: Target) {
        self.order(seat, None, Order::Use { slot, target });
    }
}

fn has_effect(unit: &UnitView, effect: EffectId) -> bool {
    unit.effects.iter().any(|entry| entry.id == effect)
}

fn effect_ticks(unit: &UnitView, effect: EffectId) -> Option<u32> {
    unit.effects
        .iter()
        .find(|entry| entry.id == effect)
        .and_then(|entry| entry.ticks_left)
}

fn replay_records(game: &mut Match) -> Vec<ReplayRecord> {
    let mut writer = ReplayWriter::buffered(None, false).expect("open buffered replay");
    for record in game.game.take_records() {
        writer.record(&record);
    }
    let (stats, buffers) = writer.finish_buffered();
    assert!(!stats.truncated, "fixture recording should be complete");
    let buffers = buffers.expect("buffered replay bytes");
    let mut bytes = Vec::new();
    UnpackedReplay::new(std::io::Cursor::new(buffers.replay))
        .read_to_end(&mut bytes)
        .expect("read recorded replay");
    let mut reader = FrameReader::new();
    reader.push(&bytes);
    let mut records = Vec::new();
    while let Some(record) = reader
        .next_message::<ReplayRecord>()
        .expect("decode replay record")
    {
        records.push(record);
    }
    records
}

// ============================================================================
// A. ASSIGNED HEROES (8 Heroes: Dazzle, Earth Spirit, Muerta, Ogre Magi,
//    Omniknight, Pangolier, Razor, Warlock)
// ============================================================================

/// S09-01: Dazzle Nothl Projection must preserve active body stuns/debuffs when projection ends
/// (7.41 removed hard dispel on end; 7.42 Through the Realm carries remaining stun onto Dazzle).
#[test]
fn s09_01_dazzle_nothl_projection_end_preserves_body_stun() {
    let mut game = Match::duel(HeroId::DAZZLE, HeroId::LION);
    game.cheat(0, Cheat::Levels { count: 6 });
    game.learn(0, AbilityId::NOTHL_PROJECTION);
    game.place(0, WEST);
    game.place(1, WEST + Vec2::from_ints(150, 0));

    game.cast(
        0,
        AbilityId::NOTHL_PROJECTION,
        Target::Pos(WEST + Vec2::from_ints(-450, 0)),
    );
    assert!(
        game.wait_for(SECOND, |g| has_effect(
            g.hero(0),
            EffectId::NOTHL_PROJECTION_SOUL
        )),
        "setup precondition: Dazzle must enter Nothl Projection"
    );

    // Wait past Nothl Projection's 1.0s min_duration before ending it, then stun the physical
    // body for 6 seconds so plenty of stun duration remains when End Projection completes (0.5s).
    game.advance(SECOND + 2);
    let body_id = game
        .view(1)
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && has_effect(u, EffectId::NOTHL_PROJECTION_BODY))
        .expect("setup precondition: Dazzle physical body visible to Dire")
        .id;
    game.cheat(
        1,
        Cheat::Control {
            target: Target::Unit(body_id),
            control: ControlKind::Stun,
            ticks: 6 * SECOND,
        },
    );
    assert!(
        game.view(1)
            .unit(body_id)
            .is_some_and(|u| u.statuses.bits & StatusFlags::STUNNED != 0),
        "setup precondition: physical body must be stunned"
    );

    // End projection via End Projection (0.5s soul return time = 15 ticks).
    game.cast(0, AbilityId::NOTHL_PROJECTION_END, Target::None);
    assert!(
        game.wait_for(2 * SECOND, |g| !has_effect(
            g.hero(0),
            EffectId::NOTHL_PROJECTION_SOUL
        )),
        "setup precondition: projection must end"
    );
    assert!(
        game.hero(0).statuses.bits & StatusFlags::STUNNED != 0,
        "Dazzle must inherit the physical body's remaining stun when Nothl Projection ends, got statuses={:#x}",
        game.hero(0).statuses.bits
    );
}

/// S09-02: Non-Dazzle ally heals targeted at Dazzle's Nothl Projection physical body must not be
/// erased by the soul-to-body HP sync on the next tick.
#[test]
fn s09_02_dazzle_nothl_projection_body_preserves_ally_heal() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::DAZZLE),
            (Team::Radiant, HeroId::OMNIKNIGHT),
            (Team::Dire, HeroId::AXE),
        ],
        false,
    );
    game.cheat(0, Cheat::Levels { count: 6 });
    game.learn(0, AbilityId::NOTHL_PROJECTION);
    for _ in 0..4 {
        game.learn(1, AbilityId::PURIFICATION);
    }
    game.place(0, WEST);
    game.place(1, WEST + Vec2::from_ints(120, 0));
    game.place(2, EAST + Vec2::from_ints(2000, 0));
    game.cheat(
        0,
        Cheat::SetPools {
            health: 40,
            mana: 100,
        },
    );
    let hp_before = game.hero(0).hp;

    game.cast(
        0,
        AbilityId::NOTHL_PROJECTION,
        Target::Pos(WEST + Vec2::from_ints(-450, 0)),
    );
    assert!(
        game.wait_for(SECOND, |g| has_effect(
            g.hero(0),
            EffectId::NOTHL_PROJECTION_SOUL
        )),
        "setup precondition: Dazzle enters Nothl Projection"
    );
    let body_id = game
        .view(1)
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && has_effect(u, EffectId::NOTHL_PROJECTION_BODY))
        .expect("setup precondition: physical body visible to ally Omniknight")
        .id;

    // Omniknight heals Dazzle's physical body with Level 4 Purification (+270 HP).
    game.cast(1, AbilityId::PURIFICATION, Target::Unit(body_id));
    game.advance(SECOND);

    let hp_after = game.hero(0).hp;
    let expected_hp = (hp_before + 270).min(game.hero(0).max_hp);
    assert!(
        hp_after >= expected_hp,
        "ally L4 Purification (+270 HP) on Dazzle's physical body must persist onto Dazzle's shared HP pool: before={hp_before}, after={hp_after}, expected>={expected_hp}"
    );
}

/// S09-03: Nothl Projection must travel at initial_travel_speed (1700 u/s) instead of blinking
/// 450 units in a single tick (build 6997 KV `initial_travel_speed = 1700`).
#[test]
fn s09_03_dazzle_nothl_projection_travels_at_1700_speed_not_instant_blink() {
    let mut game = Match::duel(HeroId::DAZZLE, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 6 });
    game.learn(0, AbilityId::NOTHL_PROJECTION);
    game.place(0, WEST);
    let dest = WEST + Vec2::from_ints(450, 0);

    let start_pos = game.hero(0).pos;
    game.cast(0, AbilityId::NOTHL_PROJECTION, Target::Pos(dest));
    assert!(
        game.wait_for(SECOND, |g| has_effect(
            g.hero(0),
            EffectId::NOTHL_PROJECTION_SOUL
        )),
        "setup precondition: Dazzle must enter Nothl Projection"
    );
    // At 1700 u/s (56.67 u/tick), on the first tick of Nothl Projection Dazzle has travelled
    // at most ~115 units, NOT the full 450 units.
    let dist_sq = game.hero(0).pos.distance_squared(start_pos);
    let dist = Fixed {
        raw: bota_core::isqrt64(dist_sq) as i32,
    };
    assert!(
        dist > Fixed::ZERO && dist < Fixed::from_int(120),
        "Nothl Projection must travel at 1700 u/s (~57 u/tick) rather than instant-blinking 450u; first soul tick distance={dist:?}"
    );
    // After 10 ticks at 1700 u/s (~567u capacity), soul must have arrived at the 450u destination.
    game.advance(10);
    assert_eq!(
        game.hero(0).pos,
        dest,
        "Nothl Projection soul must finish arriving at 450u destination at 1700 u/s"
    );
}

/// S09-04: Earth Spirit Level 25 self-Magnetize aura must apply Earth Spirit's current remaining
/// duration (not reset enemy to full 6s every tick) and Stone Remnants must refresh self-Magnetize.
#[test]
fn s09_04_earth_spirit_self_magnetize_duration_and_stone_refresh() {
    let mut game = Match::duel(HeroId::EARTH_SPIRIT, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 25 });
    for _ in 0..3 {
        game.learn(0, AbilityId::MAGNETIZE);
    }
    // Level 25 Right talent (`special_bonus_unique_earth_spirit_2`): Earth Spirit Magnetizes himself.
    game.order(
        0,
        None,
        Order::LearnTalent {
            talent: TalentSlot(7),
        },
    );
    game.place(0, WEST);
    game.place(1, WEST + Vec2::from_ints(150, 0));

    game.cast(0, AbilityId::MAGNETIZE, Target::None);
    assert!(
        game.wait_for(SECOND, |g| has_effect(
            g.hero(0),
            EffectId::EARTH_SPIRIT_MAGNETIZE_SELF
        )),
        "setup precondition: Earth Spirit must gain self-Magnetize"
    );
    let initial_self = effect_ticks(game.hero(0), EffectId::EARTH_SPIRIT_MAGNETIZE_SELF)
        .expect("initial self-Magnetize duration");
    assert!(
        (175..=180).contains(&initial_self),
        "self-Magnetize must start with full 6.0s (180-tick) duration, got {initial_self}"
    );

    // Advance 4 seconds (120 ticks) with ZERO stones placed: self-Magnetize has ~2s left.
    game.advance(4 * SECOND);
    let self_left = effect_ticks(game.hero(0), EffectId::EARTH_SPIRIT_MAGNETIZE_SELF)
        .expect("setup precondition: self-Magnetize still active at 4s");
    let enemy_left = effect_ticks(game.hero(1), EffectId::EARTH_SPIRIT_MAGNETIZE)
        .expect("setup precondition: enemy Magnetize active at 4s");
    assert!(
        enemy_left <= self_left + 2,
        "self-Magnetize aura must apply Earth Spirit's remaining duration (~{self_left} ticks), not perpetually reset enemy to full 6s (got {enemy_left} ticks)"
    );

    // Placing a Stone Remnant next to self-Magnetized Earth Spirit must refresh self-Magnetize back to 6s.
    let before_stone = effect_ticks(game.hero(0), EffectId::EARTH_SPIRIT_MAGNETIZE_SELF).unwrap();
    let es_pos = game.hero(0).pos;
    game.cast(
        0,
        AbilityId::STONE_CALLER,
        Target::Pos(es_pos + Vec2::from_ints(50, 0)),
    );
    game.advance(SECOND / 2);
    let after_stone =
        effect_ticks(game.hero(0), EffectId::EARTH_SPIRIT_MAGNETIZE_SELF).unwrap_or(0);
    assert!(
        after_stone > before_stone && after_stone >= 160,
        "exploding a Stone Remnant near self-Magnetized Earth Spirit must refresh self-Magnetize to ~6s (180t - 15t): before={before_stone}, after={after_stone}"
    );
}

/// S09-05: Earth Spirit Rolling Boulder must stun enemy creeps it rolls through, not only heroes.
#[test]
fn s09_05_earth_spirit_rolling_boulder_stuns_enemy_creeps() {
    let mut game = Match::duel(HeroId::EARTH_SPIRIT, HeroId::AXE);
    game.learn(0, AbilityId::ROLLING_BOULDER);
    game.place(0, WEST);
    game.place(1, EAST + Vec2::from_ints(2000, 0));
    game.cheat(
        0,
        Cheat::CreateCreeps {
            enemy: true,
            at: WEST + Vec2::from_ints(300, 0),
        },
    );
    let creep = game
        .view(0)
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
        .expect("setup precondition: Dire melee creep spawned")
        .id;
    let creep_pos = game.view(0).unit(creep).unwrap().pos;

    game.cast(0, AbilityId::ROLLING_BOULDER, Target::Pos(creep_pos));
    let mut damaged = false;
    let mut stunned = false;
    for _ in 0..(2 * SECOND) {
        if game.events[0].iter().any(|e| {
            matches!(
                e,
                EventKind::Damaged {
                    target,
                    inflictor: Some(Inflictor::Ability(AbilityId::ROLLING_BOULDER)),
                    amount,
                    ..
                } if *target == creep && *amount > 0
            )
        }) {
            damaged = true;
        }
        if game
            .view(0)
            .unit(creep)
            .is_some_and(|u| u.statuses.bits & StatusFlags::STUNNED != 0)
        {
            stunned = true;
            break;
        }
        game.advance(1);
    }
    assert!(
        damaged,
        "setup precondition: Rolling Boulder must hit the enemy creep"
    );
    assert!(
        stunned,
        "Rolling Boulder must stun enemy creeps it hits (tooltip: 'dealing damage and stunning enemy units')"
    );
}

/// S09-06: Earth Spirit Rolling Boulder cooldown must begin when the roll completes, not at cast
/// start (Patch 7.34e).
#[test]
fn s09_06_earth_spirit_rolling_boulder_cooldown_starts_on_roll_completion() {
    let mut game = Match::duel(HeroId::EARTH_SPIRIT, HeroId::AXE);
    for _ in 0..4 {
        game.learn(0, AbilityId::ROLLING_BOULDER);
    }
    game.place(0, WEST);
    game.place(1, EAST + Vec2::from_ints(2000, 0));

    game.cast(
        0,
        AbilityId::ROLLING_BOULDER,
        Target::Pos(WEST + Vec2::from_ints(750, 0)),
    );
    assert!(
        game.wait_for(2 * SECOND, |g| has_effect(
            g.hero(0),
            EffectId::ROLLING_BOULDER_CASTER
        )),
        "setup precondition: Earth Spirit must enter rolling phase"
    );
    assert!(
        game.wait_for(3 * SECOND, |g| !has_effect(
            g.hero(0),
            EffectId::ROLLING_BOULDER_CASTER
        )),
        "setup precondition: roll must complete"
    );
    let rb_slot = game.slot(0, AbilityId::ROLLING_BOULDER).0 as usize;
    let cd_at_end = game.hero(0).abilities[rb_slot].cooldown_left;
    // Level 4 Rolling Boulder has a 4.0s (120-tick) cooldown. After 0.6s windup + ~0.9s roll
    // (~45 ticks), starting at cast leaves <= 80 ticks; starting on completion leaves 118..=120.
    assert!(
        (118..=120).contains(&cd_at_end),
        "Rolling Boulder cooldown (120 ticks) must start when the roll completes (118..=120), got {cd_at_end} ticks remaining at roll completion"
    );
}

/// S09-07: Earth Spirit Enchant Remnant (Petrify) must reveal invisible enemy units (Patch 7.31).
#[test]
fn s09_07_earth_spirit_enchant_remnant_reveals_invisibility() {
    let mut game = Match::duel(HeroId::EARTH_SPIRIT, HeroId::AXE);
    game.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    let dust = game.give(0, "item_dust");
    let sb = game.give(1, "item_invis_sword");
    game.place(0, WEST);
    game.place(1, WEST + Vec2::from_ints(120, 0));

    // Axe activates Shadow Blade; Earth Spirit uses Dust only long enough to target Petrify,
    // wait — instead use AllVision? No, Petrify itself must apply True Sight / Revealed so even
    // after Dust isn't on Axe (cast Petrify while Axe is visible, wait for Shadow Blade fade, or
    // check StatusFlags::REVEALED / invisible cleared on Petrified Axe).
    // Even cleaner: place a Sentry Ward to see invisible Axe, cast Petrify, then destroy the
    // Sentry Ward — Petrify alone must keep invisible Axe visible to Radiant!
    let _ = dust;
    let sentry = game.give(0, "item_ward_sentry");
    game.use_item(0, sentry, Target::Pos(WEST + Vec2::from_ints(60, 0)));
    game.use_item(1, sb, Target::None);
    assert!(
        game.wait_for(SECOND, |g| g.hero(1).statuses.bits & StatusFlags::INVISIBLE
            != 0),
        "setup precondition: Dire Axe must be invisible"
    );
    let axe_id = game.handle(0, 1);
    game.cast(0, AbilityId::PETRIFY, Target::Unit(axe_id));
    assert!(
        game.wait_for(SECOND, |g| has_effect(
            g.hero(1),
            EffectId::EARTH_SPIRIT_PETRIFIED_ENEMY
        )),
        "setup precondition: Axe must be petrified by Enchant Remnant"
    );
    let ward_id = game
        .view(0)
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::WardSentry)
        .expect("setup precondition: Sentry Ward present")
        .id;
    game.cheat(
        0,
        Cheat::Destroy {
            target: Target::Unit(ward_id),
        },
    );
    // Advance past Sentry Ward's 0.5s (15-tick) True Sight aura linger, still well within
    // Enchant Remnant's 3.0s (90-tick) duration.
    game.advance(SECOND);
    assert!(
        has_effect(game.hero(1), EffectId::EARTH_SPIRIT_PETRIFIED_ENEMY),
        "setup precondition: Axe must still be petrified after 1.0s"
    );

    assert!(
        game.view(0).unit(axe_id).is_some(),
        "Enchant Remnant must reveal invisible targets for its duration even without True Sight"
    );
}

/// S09-08: Patch 7.41 moved passive ethereal attacking from Supernatural to Pierce the Veil, and
/// Muerta must be able to attack when she herself is ethereal once Pierce the Veil is learned.
#[test]
fn s09_08_muerta_ethereal_attack_requires_pierce_the_veil_and_works_while_ethereal() {
    let mut game = Match::duel(HeroId::MUERTA, HeroId::AXE);
    let ghost_enemy = game.give(1, "item_ghost");
    game.place(0, WEST);
    game.place(1, WEST + Vec2::from_ints(300, 0));

    // Level 1 Muerta (Pierce the Veil level 0): must NOT be able to attack ethereal Axe.
    game.use_item(1, ghost_enemy, Target::None);
    assert!(
        game.wait_for(SECOND, |g| has_effect(g.hero(1), EffectId::GHOST_FORM)),
        "setup precondition: Axe must be ethereal"
    );
    let axe_id = game.handle(0, 1);
    let start = game.events[0].len();
    let _ = game.issue(
        0,
        None,
        Order::Attack {
            target: Target::Unit(axe_id),
        },
    );
    game.advance(2 * SECOND);
    let lvl1_hits = game.events[0][start..]
        .iter()
        .filter(|e| {
            matches!(
                e,
                EventKind::Damaged {
                    target,
                    inflictor: None,
                    amount,
                    ..
                } if *target == axe_id && *amount > 0
            )
        })
        .count();
    assert_eq!(
        lvl1_hits, 0,
        "Level 1 Muerta without Pierce the Veil must NOT attack ethereal targets (7.41 moved passive ethereal attack to Pierce the Veil); got {lvl1_hits} hits"
    );

    // Level 6 Muerta (Pierce the Veil learned): using Ghost Scepter on herself must still allow
    // her to attack (tooltip: 'can attack when she is ethereal').
    game.advance(4 * SECOND);
    game.cheat(0, Cheat::Levels { count: 6 });
    game.learn(0, AbilityId::PIERCE_THE_VEIL);
    let ghost_self = game.give(0, "item_ghost");
    game.use_item(0, ghost_self, Target::None);
    assert!(
        game.wait_for(SECOND, |g| has_effect(g.hero(0), EffectId::GHOST_FORM)),
        "setup precondition: Muerta must be ethereal"
    );
    let start2 = game.events[0].len();
    let _ = game.issue(
        0,
        None,
        Order::Attack {
            target: Target::Unit(axe_id),
        },
    );
    game.advance(2 * SECOND);
    let lvl6_magic_hits = game.events[0][start2..]
        .iter()
        .filter(|e| {
            matches!(
                e,
                EventKind::Damaged {
                    target,
                    kind: DamageKind::Magical,
                    amount,
                    ..
                } if *target == axe_id && *amount > 0
            )
        })
        .count();
    assert!(
        lvl6_magic_hits > 0,
        "Muerta with Pierce the Veil learned must be able to attack with magical damage while herself ethereal"
    );
}

/// S09-09: Muerta's physical lifesteal must be treated as spell lifesteal when attacking during
/// Pierce the Veil (Patch 7.41 tooltip).
#[test]
fn s09_09_muerta_pierce_the_veil_converts_physical_lifesteal_to_spell_lifesteal() {
    let mut game = Match::duel(HeroId::MUERTA, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 6 });
    game.learn(0, AbilityId::PIERCE_THE_VEIL);
    let _ = game.give(0, "item_lifesteal");
    game.place(0, WEST);
    game.place(1, WEST + Vec2::from_ints(300, 0));
    game.cheat(
        0,
        Cheat::SetPools {
            health: 40,
            mana: 100,
        },
    );

    game.cast(0, AbilityId::PIERCE_THE_VEIL, Target::None);
    assert!(
        game.wait_for(SECOND, |g| has_effect(g.hero(0), EffectId::PIERCE_THE_VEIL)),
        "setup precondition: Pierce the Veil must be active"
    );
    let axe_id = game.handle(0, 1);
    let mut prev_hp = game.hero(0).hp;
    let mut hit_gain = None;
    game.order(
        0,
        None,
        Order::Attack {
            target: Target::Unit(axe_id),
        },
    );
    for _ in 0..(2 * SECOND) {
        let start = game.events[0].len();
        game.advance(1);
        let cur_hp = game.hero(0).hp;
        let landed_magic = game.events[0][start..].iter().find_map(|e| match e {
            EventKind::Damaged {
                target,
                kind: DamageKind::Magical,
                amount,
                ..
            } if *target == axe_id && *amount > 0 => Some(*amount),
            _ => None,
        });
        if let Some(dmg) = landed_magic {
            hit_gain = Some((cur_hp - prev_hp, dmg));
            break;
        }
        prev_hp = cur_hp;
    }
    let (hp_gain, dmg) =
        hit_gain.expect("setup precondition: Muerta must land a magical Pierce the Veil attack");
    // Morbid Mask gives 18% lifesteal (7.42a KV `item_lifesteal.lifesteal_percent = 18`);
    // natural HP regen in 1 single tick is <= 1 HP.
    let expected_ls = dmg * 18 / 100;
    assert!(
        (expected_ls..=expected_ls + 1).contains(&hp_gain),
        "Muerta with Morbid Mask during Pierce the Veil must lifesteal exact 18% ({expected_ls} HP on {dmg} magical attack damage; +0..1 tick regen), got 1-tick HP delta={hp_gain}"
    );
}

/// S09-10: Muerta's Supernatural loses half her stacks on death, rounded DOWN (Patch 7.41:
/// 5 stacks -> lose floor(5/2) = 2 -> keep 3; 1 stack -> lose 0 -> keep 1).
#[test]
fn s09_10_muerta_supernatural_death_loss_rounds_down() {
    let mut game = Match::duel(HeroId::MUERTA, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 6 });
    game.learn(0, AbilityId::PIERCE_THE_VEIL);
    game.place(0, WEST);
    game.place(1, WEST + Vec2::from_ints(150, 0));

    // Kill Axe 5 times while Pierce the Veil is active (or earn 5 Supernatural stacks).
    for _ in 0..5 {
        game.cheat(0, Cheat::Refresh);
        game.cheat(1, Cheat::Respawn);
        game.place(1, WEST + Vec2::from_ints(150, 0));
        game.cast(0, AbilityId::PIERCE_THE_VEIL, Target::None);
        assert!(game.wait_for(SECOND, |g| has_effect(g.hero(0), EffectId::PIERCE_THE_VEIL)));
        let axe_id = game.handle(0, 1);
        game.cheat(
            0,
            Cheat::Destroy {
                target: Target::Unit(axe_id),
            },
        );
        game.advance(2);
    }
    let before = game
        .hero(0)
        .effects
        .iter()
        .find(|e| e.id == EffectId::SUPERNATURAL_STACKS)
        .and_then(|e| e.stacks)
        .unwrap_or(0);
    assert_eq!(
        before, 5,
        "setup precondition: Muerta must hold 5 Supernatural stacks"
    );

    game.cheat(0, Cheat::Suicide);
    game.advance(2);
    game.cheat(0, Cheat::Respawn);
    game.advance(2);

    let after = game
        .hero(0)
        .effects
        .iter()
        .find(|e| e.id == EffectId::SUPERNATURAL_STACKS)
        .and_then(|e| e.stacks)
        .unwrap_or(0);
    assert_eq!(
        after, 3,
        "Supernatural must lose half stacks rounded down (5 - floor(5/2) = 3), got {after}"
    );
}

/// S09-11: Muerta's Pierce the Veil must disjoint incoming projectiles upon transformation
/// (tooltip Note0: 'Muerta will dodge projectiles upon transformation').
#[test]
fn s09_11_muerta_pierce_the_veil_disjoints_incoming_projectiles() {
    let mut game = Match::duel(HeroId::MUERTA, HeroId::SVEN);
    game.cheat(0, Cheat::Levels { count: 6 });
    game.learn(0, AbilityId::PIERCE_THE_VEIL);
    game.learn(1, AbilityId::STORM_BOLT);
    game.place(0, WEST);
    game.place(1, WEST + Vec2::from_ints(550, 0));

    let muerta_id = game.handle(1, 0);
    game.cast(1, AbilityId::STORM_BOLT, Target::Unit(muerta_id));
    assert!(
        game.wait_for(SECOND, |g| g.view(0).projectiles.iter().any(|p| p
            .inflictor
            == Some(Inflictor::Ability(AbilityId::STORM_BOLT)))),
        "setup precondition: Storm Hammer projectile must be in flight"
    );

    let start = game.events[0].len();
    game.cast(0, AbilityId::PIERCE_THE_VEIL, Target::None);
    game.advance(2 * SECOND);

    let hit = game.events[0][start..].iter().any(|e| {
        matches!(
            e,
            EventKind::Damaged {
                inflictor: Some(Inflictor::Ability(AbilityId::STORM_BOLT)),
                amount,
                ..
            } if *amount > 0
        )
    });
    assert!(
        !hit,
        "Pierce the Veil must disjoint incoming Storm Hammer projectile on transformation"
    );
}

/// S09-12: Muerta's Spectral Slug knockback must not push enemies out of Muerta's attack range
/// (tooltip: 'Enemies will not be knocked out of Muerta's attack range').
#[test]
fn s09_12_muerta_spectral_slug_knockback_clamps_to_attack_range() {
    let mut game = Match::duel(HeroId::MUERTA, HeroId::AXE);
    game.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    game.place(0, WEST);
    let muerta_pos = game.hero(0).pos;
    let atk_range = game.hero(0).attack_range.to_int();
    // Place Axe near the outer edge of Muerta's attack range (atk_range - 20).
    let near_edge = muerta_pos + Vec2::from_ints(atk_range - 20, 0);
    game.place(1, near_edge);

    let axe_id = game.handle(0, 1);
    game.cast(0, AbilityId::SPECTRAL_SLUG, Target::Unit(axe_id));
    assert!(
        game.wait_for(2 * SECOND, |g| has_effect(
            g.hero(1),
            EffectId::SPECTRAL_SLUG_ETHEREAL
        )),
        "setup precondition: Spectral Slug must hit Axe"
    );
    game.advance(10);

    let dist = Fixed {
        raw: bota_core::isqrt64(game.hero(1).pos.distance_squared(muerta_pos)) as i32,
    };
    let bound_sum = game.hero(0).bound + game.hero(1).bound;
    let edge_dist = dist - bound_sum;
    assert!(
        edge_dist <= Fixed::from_int(atk_range) && edge_dist >= Fixed::from_int(atk_range - 15),
        "Spectral Slug must clamp knockback right to Muerta's attack range ({atk_range}), ended at edge distance {edge_dist:?}"
    );
}

/// S09-13: Ogre Magi Bloodlust must not allow targeting invulnerable non-building units
/// (Patch 7.40: 'Can no longer target invulnerable units. Can still target invulnerable buildings').
#[test]
fn s09_13_ogre_magi_bloodlust_rejects_invulnerable_hero() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::OGRE_MAGI),
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::LION),
        ],
        false,
    );
    game.learn(0, AbilityId::BLOODLUST);
    let euls = game.give(1, "item_cyclone");
    game.place(0, WEST);
    game.place(1, WEST + Vec2::from_ints(150, 0));
    game.place(2, EAST + Vec2::from_ints(2000, 0));

    let axe_self = game.handle(1, 1);
    game.use_item(1, euls, Target::Unit(axe_self));
    assert!(
        game.wait_for(SECOND, |g| has_effect(g.hero(1), EffectId::CYCLONE)),
        "setup precondition: allied Axe must be Cycloned (invulnerable)"
    );

    let axe_id = game.handle(0, 1);
    let _ = game.issue(
        0,
        None,
        Order::Cast {
            slot: game.slot(0, AbilityId::BLOODLUST),
            target: Target::Unit(axe_id),
        },
    );
    game.advance(SECOND);
    assert!(
        !has_effect(game.hero(1), EffectId::BLOODLUST),
        "Bloodlust must NOT target an invulnerable Cycloned hero (Patch 7.40)"
    );
}

/// S09-15: Omniknight Hammer of Purity must use `bonus_damage` (25/45/65/85) as flat pure damage
/// and `base_damage` (30/50/70/90% + L25 +75%) as % of base attack damage (currently swapped).
#[test]
fn s09_15_omniknight_hammer_of_purity_flat_vs_base_damage_percent() {
    let mut game = Match::duel(HeroId::OMNIKNIGHT, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 25 });
    for _ in 0..4 {
        game.learn(0, AbilityId::HAMMER_OF_PURITY);
    }
    // Level 25 Left talent (`special_bonus_unique_omniknight_4`): +75% Hammer of Purity Base Damage.
    game.order(
        0,
        None,
        Order::LearnTalent {
            talent: TalentSlot(6),
        },
    );
    game.place(0, WEST);
    game.place(1, WEST + Vec2::from_ints(120, 0));

    let omni_ent = game.game.hero_of(0).expect("Omniknight entity");
    let base_dmg = game
        .game
        .world()
        .stats
        .get(omni_ent)
        .expect("Omniknight stats")
        .base_attack_damage;
    let axe_id = game.handle(0, 1);
    let start = game.events[0].len();
    game.cast(0, AbilityId::HAMMER_OF_PURITY, Target::Unit(axe_id));
    assert!(
        game.wait_for(2 * SECOND, |g| g.events[0][start..].iter().any(|e| {
            matches!(
                e,
                EventKind::Damaged {
                    target,
                    inflictor: Some(Inflictor::Ability(AbilityId::HAMMER_OF_PURITY)),
                    kind: DamageKind::Pure,
                    ..
                } if *target == axe_id
            )
        })),
        "setup precondition: Hammer of Purity must land Pure damage"
    );
    let actual_pure = game.events[0][start..]
        .iter()
        .find_map(|e| match e {
            EventKind::Damaged {
                target,
                inflictor: Some(Inflictor::Ability(AbilityId::HAMMER_OF_PURITY)),
                kind: DamageKind::Pure,
                amount,
                ..
            } if *target == axe_id => Some(*amount),
            _ => None,
        })
        .unwrap();
    // Level 4 KV: flat bonus_damage = 85, base_damage % = 90 + 75 (L25 talent) = 165%.
    let expected_pure = 85 + (base_dmg * 165) / 100;
    assert_eq!(
        actual_pure, expected_pure,
        "Hammer of Purity L4 + L25 talent with base_dmg={base_dmg} must deal exact {expected_pure} Pure damage (85 + 165% base), got {actual_pure}"
    );
}

/// S09-16: Pangolier Shield Crash barrier must grant a flat 60/120/180/240 if any enemy hero is
/// hit, NOT multiply by the number of enemy heroes hit (Patch 7.40).
#[test]
fn s09_16_pangolier_shield_crash_barrier_does_not_multiply_by_heroes_hit() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::PANGOLIER),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::LION),
        ],
        false,
    );
    for _ in 0..4 {
        game.learn(0, AbilityId::SHIELD_CRASH);
    }
    game.place(0, WEST);
    game.place(1, WEST + Vec2::from_ints(225, 0));
    game.place(2, WEST + Vec2::from_ints(225, 60));
    common::face_hero(&mut game.game, 0, WEST + Vec2::from_ints(400, 0));

    game.cast(0, AbilityId::SHIELD_CRASH, Target::None);
    assert!(
        game.wait_for(2 * SECOND, |g| has_effect(
            g.hero(0),
            EffectId::SHIELD_CRASH_BUFF
        )),
        "setup precondition: Shield Crash must land and grant barrier"
    );
    let barrier = game
        .hero(0)
        .barriers
        .iter()
        .find(|b| b.effect == Some(EffectId::SHIELD_CRASH_BUFF))
        .expect("setup precondition: Shield Crash barrier present")
        .maximum;
    // Patch 7.40 Level 4: flat 240 barrier when hitting >= 1 enemy hero (not 240 * 2 = 480).
    assert_eq!(
        barrier, 240,
        "Level 4 Shield Crash hitting 2 enemy heroes must grant flat 240 barrier (Patch 7.40), got {barrier}"
    );
}

/// S09-17: Pangolier must be disarmed while Rolling Thunder (Gyroshell) is active.
#[test]
fn s09_17_pangolier_rolling_thunder_disarms_caster() {
    let mut game = Match::duel(HeroId::PANGOLIER, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 6 });
    game.learn(0, AbilityId::GYROSHELL);
    game.place(0, WEST);
    game.place(1, WEST + Vec2::from_ints(120, 0));

    game.cast(0, AbilityId::GYROSHELL, Target::None);
    assert!(
        game.wait_for(2 * SECOND, |g| has_effect(g.hero(0), EffectId::GYROSHELL)),
        "setup precondition: Pangolier must enter Rolling Thunder"
    );
    assert!(
        game.hero(0).statuses.bits & StatusFlags::DISARMED != 0,
        "Pangolier must be disarmed while Rolling Thunder is active, got statuses={:#x}",
        game.hero(0).statuses.bits
    );
}

/// S09-20: Warlock Minor Imp (Eldritch Summoning) must explode when killed by non-hero units
/// (e.g. lane creeps or towers; tooltip Note1: 'Minor imps do not explode if killed by enemy heroes').
#[test]
fn s09_20_warlock_minor_imp_explodes_when_killed_by_creeps() {
    let mut game = Match::duel(HeroId::WARLOCK, HeroId::AXE);
    game.learn(0, AbilityId::FATAL_BONDS);
    game.place(0, WEST);
    game.place(1, WEST + Vec2::from_ints(150, 0));
    game.cheat(
        0,
        Cheat::CreateCreeps {
            enemy: true,
            at: WEST + Vec2::from_ints(180, 0),
        },
    );
    let creep_id = game
        .view(0)
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
        .expect("setup precondition: Dire lane creep spawned")
        .id;

    // Bond and kill one Dire creep to spawn a Radiant Minor Imp right next to Dire Axe + creeps.
    game.cast(0, AbilityId::FATAL_BONDS, Target::Unit(creep_id));
    assert!(game.wait_for(SECOND, |g| {
        g.view(0)
            .unit(creep_id)
            .is_some_and(|u| has_effect(u, EffectId::FATAL_BONDS))
    }));
    game.cheat(
        0,
        Cheat::Destroy {
            target: Target::Unit(creep_id),
        },
    );
    assert!(
        game.wait_for(SECOND, |g| g.view(0).units.iter().any(|u| u.team
            == Team::Radiant
            && has_effect(u, EffectId::WARLOCK_IMP_SPEED))),
        "setup precondition: Fatal Bonds kill must spawn a Warlock Minor Imp"
    );

    let imp_wire = game
        .view(0)
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && has_effect(u, EffectId::WARLOCK_IMP_SPEED))
        .unwrap()
        .id;
    let killer_creep_wire = game
        .view(0)
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
        .expect("setup precondition: another Dire creep present")
        .id;
    let imp_entity = game.game.entity_named(0, imp_wire).unwrap();
    let killer_creep = game.game.entity_named(0, killer_creep_wire).unwrap();

    // Have the Dire lane creep kill the imp (non-hero kill).
    let start = game.events[0].len();
    game.game.world_mut().push_hit(
        Some(killer_creep),
        imp_entity,
        500,
        DamageKind::Physical,
        None,
    );
    game.advance(3);
    assert!(
        game.view(0).unit(imp_wire).is_none(),
        "setup precondition: Dire creep must kill the Minor Imp"
    );

    let axe_id = game.handle(0, 1);
    let exploded = game.events[0][start..].iter().any(|e| {
        matches!(
            e,
            EventKind::Damaged {
                target,
                inflictor: Some(Inflictor::Ability(AbilityId::ELDRITCH_SUMMONING)),
                amount,
                ..
            } if *target == axe_id && *amount > 0
        )
    });
    assert!(
        exploded,
        "Warlock Minor Imp killed by an enemy lane creep must explode and damage nearby enemy Axe"
    );
}

// ============================================================================
// B. ASSIGNED ITEMS (Shiva's Guard, Witchbane / item_heavy_blade,
//    7.42 Spell Lifesteal Duplicate Stacking)
// ============================================================================

/// S09-21: Shiva's Guard Arctic Blast flying vision (800 radius) must follow its caster as the
/// wave expands, rather than staying frozen at the cast point for only 2.0s.
#[test]
fn s09_21_shivas_guard_arctic_blast_vision_follows_caster() {
    let mut game = Match::duel(HeroId::AXE, HeroId::LION);
    let shiva = game.give(0, "item_shivas_guard");
    let blink = game.give(0, "item_blink");
    // Place Axe at WEST, Lion 2600u east (deep fog from WEST), with a Blink destination
    // 1100u east of WEST? Better: place Lion 1700u north (beyond Axe's 800 night vision) and
    // set nighttime so Axe's own night vision is 800, then blink 1100u north (600u from Lion)
    // and check if Arctic Blast gives flying vision over an elevated cliff / fogged spot!
    // Even simpler: set night, place Axe at WEST, blink 1100u east to WEST + (1100, 0), and
    // place an enemy at WEST + (1100, 700) — wait: Axe's own night vision is 800!
    // Use Night Stalker / Blind OR check `view(0).vision_grants` directly? No, check actual
    // fogged unit sight across trees/highground, OR let Axe cast Shiva's and blink 1100u away
    // while checking whether a second tick refreshes vision or whether after 62 ticks (wave still
    // expanding to 900u at 400 u/s = 68 ticks!) vision is already gone!
    // Wait: at 65 ticks after cast, Shiva's wave is STILL expanding (65 * 400 / 30 = 866u < 900u)
    // and should still grant vision around the caster (plus 2s linger after blast ends!).
    // Test with Axe blinded (Night + Bane Nightmared/dark? No — give Axe `item_shivas_guard`,
    // cast it, kill Axe? No, blink Axe 1100u away from a fogged spot on the OTHER side of trees
    // where flying vision sees Lion but ground vision does not!).
    // Even cleaner: place Lion behind the Radiant mid trees / Dire highground where ground vision
    // is blocked, or check `world.fow_viewers`? Let's test via real `WorldView`: place Axe at
    // mid river `(8000, 8000)` (low ground) and Lion on Dire mid highground `(8550, 8550)`
    // (~778u away, < 800 flying vision radius, occluded by elevation from low ground!).
    // Use verified low-ground / high-ground coordinates (elevation blocks ground vision from
    // `low_near` to `high_target`, distance ~404u < 800u Shiva's flying vision radius).
    game.cheat(0, Cheat::TimeOfDay { night: true });
    let low_start = Vec2::from_ints(7906, 9400);
    let low_near = Vec2::from_ints(7906, 10338);
    let high_target = Vec2::from_ints(8192, 10624);
    game.place(0, low_start);
    game.place(1, high_target);
    game.advance(3);
    assert!(
        game.view(0)
            .units
            .iter()
            .all(|u| u.hero != Some(HeroId::LION)),
        "setup precondition: Lion on highground must start in fog"
    );

    // Cast Shiva's Guard at low_start, then immediately Blink to low_near (within ~404u < 800u
    // of Lion on highground, where only flying vision can see uphill!).
    common::face_hero(&mut game.game, 0, low_near);
    game.use_item(0, shiva, Target::None);
    game.use_item(0, blink, Target::Pos(low_near));
    game.advance(5);

    assert!(
        game.view(0)
            .units
            .iter()
            .any(|u| u.team == Team::Dire && u.hero == Some(HeroId::LION)),
        "Shiva's Guard Arctic Blast flying vision (800 radius) must follow the caster after Blink and reveal Lion on nearby high ground"
    );
}

/// S09-22: Witchbane (`item_heavy_blade`) Subjugate with Dormant Curio (+30% potency) must deal
/// 5.2% of target's max mana as magical damage, not truncate to 5% (Patch 7.41).
#[test]
fn s09_22_witchbane_dormant_curio_preserves_5_2_percent_max_mana_damage() {
    let mut game = Match::duel(HeroId::AXE, HeroId::LION);
    // Give Lion high mana (e.g. 5x Energy Booster + Mystic Staff -> >= 2000 max mana).
    for _ in 0..6 {
        let _ = game.give(1, "item_energy_booster");
    }
    game.place(0, WEST);
    game.place(1, WEST + Vec2::from_ints(120, 0));

    let witchbane = item_by_key("item_heavy_blade").expect("item_heavy_blade");
    let enchant = item_by_key("item_enhancement_brawny").expect("brawny");
    let axe = game.game.hero_of(0).unwrap();
    {
        let world = game.game.world_mut();
        let tick = world.tick;
        world.neutral_items_rt.curio_boost.push((SlotId(0), 30));
        world.inventory.get_mut(axe).unwrap().neutral = Some(NeutralSlot {
            artifact: ItemStack::granted(witchbane, SlotId(0), tick, 0),
            enchantment: ItemStack::granted(enchant, SlotId(0), tick, 0),
            tier: 4,
        });
    }
    game.advance(2);

    let max_mana = game.hero(1).max_mana;
    let magic_resist = game.hero(1).magic_resist;
    assert!(
        max_mana >= 1800,
        "setup precondition: Lion must have >= 1800 max mana, got {max_mana}"
    );
    let lion_id = game.handle(0, 1);
    let start = game.events[0].len();
    game.order(
        0,
        None,
        Order::Attack {
            target: Target::Unit(lion_id),
        },
    );
    assert!(
        game.wait_for(2 * SECOND, |g| g.events[0][start..].iter().any(|e| {
            matches!(
                e,
                EventKind::Damaged {
                    target,
                    inflictor: Some(Inflictor::Item(id)),
                    ..
                } if *target == lion_id && *id == witchbane
            )
        })),
        "setup precondition: Witchbane Subjugate proc must damage Lion"
    );
    let actual = game.events[0][start..]
        .iter()
        .find_map(|e| match e {
            EventKind::Damaged {
                target,
                inflictor: Some(Inflictor::Item(id)),
                amount,
                ..
            } if *target == lion_id && *id == witchbane => Some(*amount),
            _ => None,
        })
        .unwrap();
    // Pre-mitigation 5.2% of max_mana, reduced by Lion's magic_resist (25% + int MR).
    let expected_pre = f64::from(max_mana) * 0.052;
    let mr = f64::from(magic_resist.raw) / f64::from(Fixed::ONE.raw);
    let expected = (expected_pre * (1.0 - mr)).ceil() as i32;
    let truncated_5pct = (f64::from(max_mana) * 0.05 * (1.0 - mr)).ceil() as i32;
    assert!(
        expected > truncated_5pct,
        "setup precondition: 5.2% ({expected}) must be distinguishable from 5% ({truncated_5pct})"
    );
    assert!(
        (expected - 1..=expected).contains(&actual),
        "Witchbane + Dormant Curio must deal exact 5.2% max mana ({expected} post-MR on {max_mana} mana), got {actual} (truncated to 5% = {truncated_5pct})"
    );
}

/// S09-23: Patch 7.42 Global Mechanics: Spell Lifesteal from multiple copies of the same item
/// must stack additively (e.g. two Bloodstones or two Veils of Discord, not only Voodoo Mask).
#[test]
fn s09_23_duplicate_spell_lifesteal_items_stack_additively() {
    let mut game = Match::duel(HeroId::LION, HeroId::AXE);
    let _ = game.give(0, "item_bloodstone");
    let _ = game.give(0, "item_bloodstone");
    let dagon = game.give(0, "item_dagon");
    game.place(0, WEST);
    game.place(1, WEST + Vec2::from_ints(300, 0));
    game.cheat(
        0,
        Cheat::SetPools {
            health: 30,
            mana: 100,
        },
    );

    let axe_id = game.handle(0, 1);
    let hp_before = game.hero(0).hp;
    let start = game.events[0].len();
    game.use_item(0, dagon, Target::Unit(axe_id));
    game.advance(3);
    let hp_gain = game.hero(0).hp - hp_before;

    let dealt = game.events[0][start..]
        .iter()
        .find_map(|e| match e {
            EventKind::Damaged {
                target,
                inflictor: Some(Inflictor::Item(ItemId::DAGON)),
                amount,
                ..
            } if *target == axe_id => Some(*amount),
            _ => None,
        })
        .expect("setup precondition: Dagon must damage Axe");
    // One Bloodstone gives 20% spell lifesteal; two Bloodstones must stack additively to 40%.
    // Natural HP regen over 3 ticks is <= 1 HP.
    let expected_two = dealt * 40 / 100;
    assert!(
        (expected_two - 2..=expected_two + 3).contains(&hp_gain),
        "two Bloodstones must stack spell lifesteal additively to 40% ({expected_two} HP on {dealt} dealt), got {hp_gain} HP"
    );
}

// ============================================================================
// C. ASSIGNED NEUTRALS (Ogre Seal / ogre_seal_flop)
// ============================================================================

/// S09-25: Ogre Seal `ogre_seal_flop` slam radius (275, `affected_by_aoe_increase: 1`) must widen
/// with AoE bonuses (e.g. Doom Devour + Shiva's Guard +60 AoE).
#[test]
fn s09_25_ogre_seal_flop_radius_widens_with_aoe_bonus() {
    let mut game = Match::duel(HeroId::DOOM_BRINGER, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 10 });
    // Aghanim's Shard enables Devour to target Ancient creeps (Ogre Seal is Ancient).
    game.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    for _ in 0..4 {
        game.learn(0, AbilityId::DEVOUR);
    }
    // Give Doom Shiva's Guard (+60 AoE bonus) -> Seal Flop radius 275 + 60 = 335.
    let _ = game.give(0, "item_shivas_guard");
    game.place(0, WEST);
    let seal = game.game.world_mut().spawn_neutral(
        NeutralKind::OgreSeal,
        WEST + Vec2::from_ints(120, 0),
        0,
        0,
    );
    game.advance(2);

    let seal_id = game.game.handle_of(0, seal).unwrap();
    game.cast(0, AbilityId::DEVOUR, Target::Unit(seal_id));
    let flop_id = NeutralAbility::SealFlop.id();
    assert!(
        game.wait_for(SECOND, |g| g
            .hero(0)
            .abilities
            .iter()
            .any(|a| a.id == flop_id)),
        "setup precondition: Doom must acquire ogre_seal_flop via Devour"
    );

    // Re-place Doom at WEST facing East; Seal Flop bounce 1 lands 400u East at WEST + (400, 0).
    // Place Axe at WEST + (400, 310) and stun Axe so he cannot auto-walk inside the un-widened 275u radius:
    // distance 310 from landing > base 275, <= widened 335!
    game.place(0, WEST);
    common::face_hero(&mut game.game, 0, WEST + Vec2::from_ints(1000, 0));
    game.place(1, WEST + Vec2::from_ints(400, 310));
    let axe_id = game.handle(0, 1);
    game.cheat(
        0,
        Cheat::Control {
            target: Target::Unit(axe_id),
            control: ControlKind::Stun,
            ticks: 5 * SECOND,
        },
    );
    let start = game.events[0].len();
    game.cast(0, flop_id, Target::None);
    game.advance(3 * SECOND);

    let hit = game.events[0][start..].iter().any(|e| {
        matches!(
            e,
            EventKind::Damaged {
                target,
                inflictor: Some(Inflictor::Ability(id)),
                amount,
                ..
            } if *target == axe_id && *id == flop_id && *amount > 0
        )
    });
    assert!(
        hit,
        "ogre_seal_flop (`affected_by_aoe_increase: 1`) with Shiva's +60 AoE (275 -> 335) must hit Axe at 310u from landing"
    );
}

// ============================================================================
// D. CORE GAMEPLAY INFRASTRUCTURE (Modifier Panic, Channeling, Lifesteal,
//    Buyback, Disjoint, 7.42a Vector Reflection, 7.41 Restoration, Tormentor)
// ============================================================================

/// S09-26 [CRITICAL — SERVER PANIC]: Shadowraze with Aghanim's Shard + Debuff Amplification
/// (`Timeless` neutral enchantment) must NOT panic the server on `assert!(left <= RAZE_DEBUFF_TICKS)`.
#[test]
fn s09_26_shadowraze_shard_with_debuff_amp_does_not_panic_server() {
    let mut game = Match::duel(HeroId::SHADOW_FIEND, HeroId::AXE);
    game.learn(0, AbilityId::RAZE_NEAR);
    game.cheat(0, Cheat::ToggleUpgrade { scepter: false }); // Aghanim's Shard
    game.place(0, WEST);
    game.place(1, WEST + Vec2::from_ints(200, 0));
    common::face_hero_toward_hero(&mut game.game, 0, 1);

    let artifact = item_by_key("item_heavy_blade").expect("artifact");
    let timeless = item_by_key("item_enhancement_timeless").expect("timeless enchantment");
    let sf = game.game.hero_of(0).unwrap();
    {
        let world = game.game.world_mut();
        let tick = world.tick;
        world.inventory.get_mut(sf).unwrap().neutral = Some(NeutralSlot {
            artifact: ItemStack::granted(artifact, SlotId(0), tick, 0),
            enchantment: ItemStack::granted(timeless, SlotId(0), tick, 0),
            tier: 4,
        });
    }
    game.advance(2);

    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        game.cast(0, AbilityId::RAZE_NEAR, Target::None);
        game.advance(SECOND);
        assert!(
            has_effect(game.hero(1), EffectId::SHADOWRAZE),
            "Shadowraze must apply stack debuff to Axe"
        );
        // Base RAZE_DEBUFF_TICKS is 7s (210t); with Timeless (+10% debuff amp -> 231t),
        // the stack must still be active past the base 210t window (check at +215t total).
        game.advance(rules::RAZE_DEBUFF_TICKS.saturating_sub(SECOND) + 5);
        assert!(
            has_effect(game.hero(1), EffectId::SHADOWRAZE),
            "Timeless-amplified Shadowraze stack must outlast unamplified base duration"
        );
    }));
    assert!(
        outcome.is_ok(),
        "Shard Shadowraze with Timeless debuff amplification must extend stack duration without panicking the server"
    );
}

/// S09-27 [CRITICAL]: Silence must immediately interrupt channeled hero abilities (Black Hole).
#[test]
fn s09_27_silence_interrupts_channeled_hero_ability() {
    let mut game = Match::duel(HeroId::ENIGMA, HeroId::SILENCER);
    game.cheat(0, Cheat::Levels { count: 6 });
    game.cheat(1, Cheat::Levels { count: 6 });
    game.learn(0, AbilityId::BLACK_HOLE);
    game.learn(1, AbilityId::GLOBAL_SILENCE);
    game.place(0, WEST);
    game.place(1, WEST + Vec2::from_ints(800, 0));

    game.cast(
        0,
        AbilityId::BLACK_HOLE,
        Target::Pos(WEST + Vec2::from_ints(150, 0)),
    );
    assert!(
        game.wait_for(SECOND, |g| g.hero(0).channel.is_some()),
        "setup precondition: Enigma must be channeling Black Hole"
    );

    game.cast(1, AbilityId::GLOBAL_SILENCE, Target::None);
    assert!(
        game.wait_for(SECOND, |g| has_effect(g.hero(0), EffectId::GLOBAL_SILENCE)),
        "setup precondition: Enigma must be hit by Global Silence"
    );
    game.advance(2);

    assert!(
        game.hero(0).channel.is_none(),
        "Global Silence must immediately interrupt Enigma's channeled Black Hole, but channel remained active: {:?}",
        game.hero(0).channel
    );
}

/// S09-29: Activating an Illusion Rune must disjoint incoming disjointable projectiles.
#[test]
fn s09_29_illusion_rune_disjoints_incoming_projectiles() {
    let mut game = Match::duel(HeroId::AXE, HeroId::SVEN);
    game.learn(1, AbilityId::STORM_BOLT);
    let bottle = game.give(0, "item_bottle");
    game.place(0, WEST);
    game.place(1, WEST + Vec2::from_ints(550, 0));

    // Spawn an Illusion Rune right next to Axe and bottle it through normal gameplay orders.
    game.cheat(
        0,
        Cheat::DemoRune {
            kind: RuneKind::Illusion,
        },
    );
    let rune_id = game
        .view(0)
        .runes
        .first()
        .expect("setup precondition: Illusion Rune spawned")
        .id;
    game.order(
        0,
        None,
        Order::Take {
            target: Target::Unit(rune_id),
        },
    );
    assert!(
        game.wait_for(2 * SECOND, |g| g.hero(0).items[usize::from(bottle.0)]
            .is_some_and(|it| it.rune.is_some())),
        "setup precondition: Axe must bottle the Illusion Rune"
    );
    game.place(0, WEST);
    game.place(1, WEST + Vec2::from_ints(550, 0));

    let axe_id = game.handle(1, 0);
    game.cast(1, AbilityId::STORM_BOLT, Target::Unit(axe_id));
    assert!(
        game.wait_for(SECOND, |g| g.view(0).projectiles.iter().any(|p| p
            .inflictor
            == Some(Inflictor::Ability(AbilityId::STORM_BOLT)))),
        "setup precondition: Storm Hammer projectile must be in flight"
    );

    let start = game.events[0].len();
    game.use_item(0, bottle, Target::None);
    game.advance(2 * SECOND);

    let hit = game.events[0][start..].iter().any(|e| {
        matches!(
            e,
            EventKind::Damaged {
                inflictor: Some(Inflictor::Ability(AbilityId::STORM_BOLT)),
                amount,
                ..
            } if *amount > 0
        )
    });
    assert!(
        !hit,
        "activating an Illusion Rune must disjoint the incoming Storm Hammer projectile"
    );
}

/// S09-30: Patch 7.42a vector-targeted reflection for Bane's Nightmare must reflect in the
/// opposite direction of the initial cast vector (North -> South), not away from the reflector.
#[test]
fn s09_30_reflected_bane_nightmare_reverses_initial_cast_vector() {
    let mut game = Match::duel(HeroId::BANE, HeroId::AXE);
    for _ in 0..4 {
        game.learn(0, AbilityId::NIGHTMARE);
    }
    let lotus = game.give(1, "item_lotus_orb");
    // Open mid-river ground clear in all cardinal directions (N/S/E/W).
    let bane_spot = Vec2::from_ints(8000, 8000);
    let axe_spot = Vec2::from_ints(8300, 8000);
    game.place(0, bane_spot);
    game.place(1, axe_spot);

    let axe_self = game.handle(1, 1);
    game.use_item(1, lotus, Target::Unit(axe_self));
    assert!(game.wait_for(SECOND, |g| has_effect(g.hero(1), EffectId(210))));

    let bane_start = game.hero(0).pos;
    let axe_id = game.handle(0, 1);
    let axe_pos = game.hero(1).pos;
    // Cast Nightmare with vector pointing strictly NORTH (+Y).
    game.cast(
        0,
        AbilityId::NIGHTMARE,
        Target::VectorUnit {
            unit: axe_id,
            end: axe_pos + Vec2::from_ints(0, 200),
        },
    );
    assert!(
        game.wait_for(SECOND, |g| has_effect(g.hero(0), EffectId::BANE_NIGHTMARE)),
        "setup precondition: Lotus Orb must reflect Nightmare onto Bane"
    );
    game.advance(2 * SECOND);

    let delta = game.hero(0).pos - bane_start;
    // Opposite of North (+Y) is strictly antiparallel South (-Y): >200u South with <5% lateral drift.
    assert!(
        delta.y < Fixed::from_int(-200) && delta.x.abs() < Fixed::from_int(10),
        "reflected vector-targeted Nightmare (cast North) must sleepwalk Bane strictly South (-Y), got delta={delta:?}"
    );
}

/// S09-31: Patch 7.41 Restoration Manipulation: Incoming Heal Amp (Holy Locket active +15%)
/// must stack diminishingly with Health Restoration (Sange +16%), not multiplicatively.
#[test]
fn s09_31_incoming_heal_amp_stacks_diminishingly_with_health_restoration() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::OMNIKNIGHT),
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::LION),
        ],
        false,
    );
    for _ in 0..4 {
        game.learn(0, AbilityId::PURIFICATION);
    }
    let locket = game.give(0, "item_holy_locket");
    let _ = game.give(1, "item_sange");
    game.place(0, WEST);
    game.place(1, WEST + Vec2::from_ints(150, 0));
    game.place(2, FAR_FOG);
    // Give Holy Locket 1 charge so it can apply its +15% Incoming Heal Amp buff on Axe.
    let omni = game.game.hero_of(0).unwrap();
    {
        let world = game.game.world_mut();
        world.inventory.get_mut(omni).unwrap().slots[usize::from(locket.0)]
            .as_mut()
            .unwrap()
            .charges = 1;
    }
    game.cheat(
        1,
        Cheat::SetPools {
            health: 20,
            mana: 100,
        },
    );
    let axe_id = game.handle(0, 1);
    game.use_item(0, locket, Target::Unit(axe_id));
    assert!(
        game.wait_for(SECOND, |g| has_effect(
            g.hero(1),
            EffectId::HOLY_LOCKET_BUFF
        )),
        "setup precondition: Axe must have Holy Locket incoming heal amp buff (+15%)"
    );

    let start = game.events[0].len();
    // Omniknight casts Level 4 Purification (base 300 heal, with Holy Locket passive +10%
    // outgoing heal amp -> 330).
    // Incoming on Axe: Sange (+16% Health Restoration) + Holy Locket buff (+15% Incoming Heal Amp).
    // Diminishing (Patch 7.41): 1 + (1 - 0.84 * 0.85) = 1.286 -> 330 * 1.286 = 424.38 (~424).
    // Buggy multiplicative: 1.16 * 1.15 = 1.334 -> 330 * 1.334 = 440.22 (~440).
    game.cast(0, AbilityId::PURIFICATION, Target::Unit(axe_id));
    game.advance(SECOND);
    let healed = game.events[0][start..]
        .iter()
        .find_map(|e| match e {
            EventKind::Healed {
                target,
                inflictor: Some(Inflictor::Ability(AbilityId::PURIFICATION)),
                amount,
                ..
            } if *target == axe_id => Some(*amount),
            _ => None,
        })
        .expect("setup precondition: Purification must heal Axe");
    assert_eq!(
        healed, 424,
        "Incoming Heal Amp (+15%) + Sange (+16%) must stack diminishingly (exact 424 HP from 330 * 1.286, not multiplicative 440 HP), got {healed}"
    );
}

/// S09-32: Tormentor Reflect must instantly kill a non-hero summon that damages Tormentor when no
/// heroes stand within the 1200-unit reflect radius.
#[test]
fn s09_32_tormentor_reflect_kills_isolated_summon_with_no_hero_nearby() {
    let mut game = Match::new_with_objectives(
        &[(Team::Radiant, HeroId::LYCAN), (Team::Dire, HeroId::AXE)],
        false,
        Some(ObjectiveSet::of(ObjectiveKind::Tormentor)),
    );
    game.cheat(
        0,
        Cheat::SetGameTime {
            seconds: 15 * 60 + 5,
        },
    );
    game.learn(0, AbilityId::SUMMON_WOLVES);
    game.advance(5);

    // Move Lycan next to the spawned Tormentor chasm so Radiant has vision on it.
    let torm_entity = game
        .game
        .world()
        .tormentor
        .unit
        .expect("setup precondition: Tormentor spawned after 15:00");
    let torm_pos = game
        .game
        .world()
        .transform
        .get(torm_entity)
        .expect("setup precondition: Tormentor has position")
        .pos;
    game.place(0, torm_pos + Vec2::from_ints(-250, 0));
    game.place(1, FAR_FOG);
    game.advance(2);

    let tormentor = game
        .view(0)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Tormentor)
        .expect("setup precondition: Tormentor visible to Lycan");
    let torm_id = tormentor.id;
    let torm_pos = tormentor.pos;

    // Summon Wolves right next to Tormentor (no tree required).
    game.cast(0, AbilityId::SUMMON_WOLVES, Target::None);
    assert!(
        game.wait_for(2 * SECOND, |g| g
            .view(0)
            .units
            .iter()
            .any(|u| u.team == Team::Radiant && u.kind == UnitKind::Summon)),
        "setup precondition: Lycan must summon a Wolf"
    );
    let wolf_id = game
        .view(0)
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Summon)
        .unwrap()
        .id;

    // Move Lycan >2000u away from Tormentor so ZERO heroes are within 1200u of Tormentor.
    game.place(0, WEST);
    assert!(
        !game.hero(0).pos.within(torm_pos, rules::units(1200)),
        "setup precondition: Lycan must stand >1200u away from Tormentor"
    );

    let start = game.events[0].len();
    game.order(
        0,
        Some(wolf_id),
        Order::Attack {
            target: Target::Unit(torm_id),
        },
    );
    assert!(
        game.wait_for(4 * SECOND, |g| g.events[0][start..].iter().any(|e| {
            matches!(
                e,
                EventKind::Damaged {
                    source: Some(src),
                    target,
                    ..
                } if *src == wolf_id && *target == torm_id
            )
        })),
        "setup precondition: Wolf must attack Tormentor"
    );
    game.advance(3);
    assert!(
        game.view(0).unit(wolf_id).is_none(),
        "Tormentor Reflect must instantly kill a non-hero summon damaging it when no hero is within 1200u"
    );
}

// ============================================================================
// E. INFRASTRUCTURE: SERVER LIFECYCLE / PANICS / WIRE DoS / DETERMINISM /
//    LIVE FoW / REPLAY TeamProjector / PAUSE POLICY / CLIENT INBOX
// ============================================================================

/// S09-33 [CRITICAL — SERVER PANIC]: Unclamped late-pick gold penalty (> STARTING_GOLD) produces
/// negative starting gold and panics inside `Seat::earn_gold` on the first passive gold tick.
#[test]
fn s09_33_late_pick_gold_penalty_clamps_to_zero_without_panicking() {
    let mut cfg = common::match_config(DOTA_ID, &[Team::Radiant, Team::Dire]);
    // 301s late penalty = 602 gold lost (> STARTING_GOLD = 600).
    cfg.starting_gold_lost = vec![(SlotId(0), 602)];
    let (mut local, _) = LocalMatch::new(&cfg, &[OrderDelay::NONE, OrderDelay::NONE])
        .expect("starting_gold_lost > STARTING_GOLD must clamp to 0 without failing or panicking");
    assert_eq!(
        local.world().seats[0].gold,
        0,
        "late-pick gold penalty exceeding STARTING_GOLD must clamp seat 0 gold to exact 0"
    );
    assert_eq!(
        local.world().seats[0].net_worth,
        0,
        "clamped starting gold must also initialize net_worth to exact 0"
    );
    assert_eq!(
        local.world().seats[1].gold,
        rules::STARTING_GOLD,
        "unpenalized seat 1 must retain full STARTING_GOLD"
    );
    let cheat = [OutgoingOrder {
        seq: 1,
        seen: 0,
        unit: None,
        order: Order::Cheat {
            cheat: Cheat::StartGame,
        },
        queue: false,
    }];
    let _ = local.step(&[&cheat, &[]]).expect("start game");
    // Advance past the first passive gold tick after the horn without panicking Seat::earn_gold.
    for _ in 0..(2 * SECOND) {
        let _ = local.step(&[&[], &[]]).expect("step passive gold");
    }
    assert!(
        local.world().seats[0].gold > 0,
        "seat 0 must earn passive gold cleanly from clamped 0 starting gold, got {}",
        local.world().seats[0].gold
    );
}

/// S09-34 [HIGH — WIRE PROTOCOL DoS]: A single valid `<= MAX_PAYLOAD_LEN` `ServerMsg::Snapshot`
/// carrying `WorldView::skipped_ticks` must NOT allocate more than `MAX_DECODED_BYTES` (80 MiB).
#[test]
fn s09_34_snapshot_skipped_ticks_respects_max_decoded_bytes_cap() {
    let game = Match::duel(HeroId::AXE, HeroId::LION);
    let mut view = game.view(0).clone();
    view.skipped_ticks.clear();
    // 28 skipped ticks * 74_753 two-byte events (~4.186 MiB wire < 4 MiB? Use 2 ticks of 1_048_000
    // -> ~4_192_000 B < MAX_PAYLOAD_LEN = 4_194_304 B, live memory alone = 2_096_000 * 56 B = 111.9 MiB!).
    let per_tick = 1_045_000;
    let payload_events = vec![EventKind::BoughtBack { slot: SlotId(0) }; per_tick];
    view.skipped_ticks = vec![
        SkippedTick {
            tick: view.tick.saturating_sub(2),
            events: payload_events.clone(),
        },
        SkippedTick {
            tick: view.tick.saturating_sub(1),
            events: payload_events,
        },
    ];
    let msg = ServerMsg::Snapshot { view };
    let frame = encode_frame_to_vec(&msg).expect("encode crafted snapshot");
    let wire = &frame[4..];
    assert!(
        wire.len() <= MAX_PAYLOAD_LEN,
        "setup precondition: wire frame must fit within MAX_PAYLOAD_LEN ({MAX_PAYLOAD_LEN}), got {}",
        wire.len()
    );

    if let Ok(ServerMsg::Snapshot { view: decoded }) = decode_payload::<ServerMsg>(wire) {
        let live_bytes: usize = decoded
            .skipped_ticks
            .iter()
            .map(|st| st.events.len() * std::mem::size_of::<EventKind>())
            .sum();
        assert!(
            live_bytes <= MAX_DECODED_BYTES,
            "single valid <= 4 MiB Snapshot decoded {live_bytes} live bytes of skipped_ticks events, exceeding MAX_DECODED_BYTES ({MAX_DECODED_BYTES})"
        );
    }
}

/// S09-35 [HIGH — DETERMINISM / StateHash COLLISION]: `Stream::state_hash` omits ChaCha
/// `stream_id`, so swapping a Crystalys between slots after vs before its first roll produces
/// identical `World::hash()` states that diverge under identical subsequent `Attack` orders.
#[test]
fn s09_35_state_hash_distinguishes_relocated_item_prd_streams() {
    // Find a deterministic seed where the first attack misses crit on BOTH slot 0 and slot 1.
    let mut found = None;
    for seed_byte in 1u8..32 {
        let make_world = || {
            let mut cfg = common::match_config(DOTA_ID, &[Team::Radiant, Team::Dire]);
            cfg.master_key = [seed_byte; 32];
            cfg.immortal_heroes = true;
            let (mut local, _) =
                LocalMatch::new(&cfg, &[OrderDelay::NONE, OrderDelay::NONE]).expect("match");
            let setup = [
                OutgoingOrder {
                    seq: 1,
                    seen: 0,
                    unit: None,
                    order: Order::Cheat {
                        cheat: Cheat::CreepSpawning { on: false },
                    },
                    queue: false,
                },
                OutgoingOrder {
                    seq: 2,
                    seen: 0,
                    unit: None,
                    order: Order::Cheat {
                        cheat: Cheat::Teleport { at: WEST },
                    },
                    queue: false,
                },
                OutgoingOrder {
                    seq: 3,
                    seen: 0,
                    unit: None,
                    order: Order::Cheat {
                        cheat: Cheat::Item {
                            item: ItemId::CRYSTALYS,
                        },
                    },
                    queue: false,
                },
            ];
            let dire_tp = [OutgoingOrder {
                seq: 1,
                seen: 0,
                unit: None,
                order: Order::Cheat {
                    cheat: Cheat::Teleport { at: FAR_FOG },
                },
                queue: false,
            }];
            let _ = local.step(&[&setup, &dire_tp]).unwrap();
            for _ in 0..(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2) {
                let _ = local.step(&[&[], &[]]).unwrap();
            }
            local
        };

        let mut a = make_world();
        let mut a_ctrl = make_world();
        let mut b = make_world();

        let bring_dire_in = |m: &mut LocalMatch| {
            let tp = [OutgoingOrder {
                seq: m.tick(),
                seen: m.tick(),
                unit: None,
                order: Order::Cheat {
                    cheat: Cheat::Teleport {
                        at: WEST + Vec2::from_ints(120, 0),
                    },
                },
                queue: false,
            }];
            let _ = m.step(&[&[], &tp]).unwrap();
        };

        let step_attack_until_hit = |m: &mut LocalMatch| -> bool {
            let dire_h = m.handle_of(0, m.hero_of(1).unwrap()).unwrap();
            let atk = [OutgoingOrder {
                seq: m.tick(),
                seen: m.tick(),
                unit: None,
                order: Order::Attack {
                    target: Target::Unit(dire_h),
                },
                queue: false,
            }];
            let mut streams = m.step(&[&atk, &[]]).unwrap();
            for _ in 0..(3 * SECOND) {
                let landed = streams[0].iter().any(|msg| {
                    matches!(msg, ServerMsg::Events { events, .. } if events.iter().any(|e| matches!(e, EventKind::Damaged { target, inflictor: None, .. } if *target == dire_h)))
                });
                if landed {
                    let crit = streams[0].iter().any(|msg| {
                        matches!(msg, ServerMsg::Events { events, .. } if events.iter().any(|e| matches!(e, EventKind::Damaged { target, critical: true, .. } if *target == dire_h)))
                    });
                    let stop = [OutgoingOrder {
                        seq: m.tick(),
                        seen: m.tick(),
                        unit: None,
                        order: Order::Move {
                            target: Target::None,
                        },
                        queue: false,
                    }];
                    let _ = m.step(&[&stop, &[]]).unwrap();
                    return !crit;
                }
                streams = m.step(&[&[], &[]]).unwrap();
            }
            false
        };

        let swap01 = |m: &mut LocalMatch| {
            let sw = [OutgoingOrder {
                seq: m.tick(),
                seen: m.tick(),
                unit: None,
                order: Order::Swap {
                    from: ItemSlot(0),
                    to: ItemSlot(1),
                },
                queue: false,
            }];
            let _ = m.step(&[&sw, &[]]).unwrap();
        };

        // World A & identical control A_ctrl: idle 1 tick -> bring Lion in -> hit 1 in slot 0
        // (binds ChaCha stream_id(slot 0)) -> swap 0->1 -> hit 2 (triggers sync_item_prd,
        // relocating stream_id(slot 0) into slot 1).
        let _ = a.step(&[&[], &[]]).unwrap();
        bring_dire_in(&mut a);
        let a_miss1 = step_attack_until_hit(&mut a);
        swap01(&mut a);
        let a_miss2 = step_attack_until_hit(&mut a);

        let _ = a_ctrl.step(&[&[], &[]]).unwrap();
        bring_dire_in(&mut a_ctrl);
        let ctrl_miss1 = step_attack_until_hit(&mut a_ctrl);
        swap01(&mut a_ctrl);
        let ctrl_miss2 = step_attack_until_hit(&mut a_ctrl);

        // World B: swap 0->1 BEFORE first attack -> bring Lion in -> hit 1 in slot 1 (binds ChaCha
        // stream_id(slot 1)) -> idle 1 tick -> hit 2 in slot 1.
        swap01(&mut b);
        bring_dire_in(&mut b);
        let b_miss1 = step_attack_until_hit(&mut b);
        let _ = b.step(&[&[], &[]]).unwrap();
        let b_miss2 = step_attack_until_hit(&mut b);

        // Let attack cooldown & any transient order timing settle identically on all worlds.
        for _ in 0..(2 * SECOND) {
            let _ = a.step(&[&[], &[]]).unwrap();
            let _ = a_ctrl.step(&[&[], &[]]).unwrap();
            let _ = b.step(&[&[], &[]]).unwrap();
        }

        if a_miss1
            && a_miss2
            && ctrl_miss1
            && ctrl_miss2
            && b_miss1
            && b_miss2
            && a.tick() == b.tick()
        {
            found = Some((a, a_ctrl, b));
            break;
        }
    }

    let (mut a, mut a_ctrl, mut b) = found.expect(
        "setup precondition: must reach matching post-swap draw/miss counts across worlds A and B",
    );
    assert_eq!(
        a.world().hash(),
        a_ctrl.world().hash(),
        "identical-seed control world must produce byte-identical StateHash"
    );
    assert_ne!(
        a.world().hash(),
        b.world().hash(),
        "relocated item PRD stream (slot 0 -> slot 1) must hash distinctly from a stream opened in slot 1"
    );

    // Feed identical Attack orders to A, A_ctrl, and B: A and A_ctrl MUST stay hash-identical on
    // every tick while A and B genuinely diverge on future crit outcomes (proving the hash
    // distinction reflects real future trajectory divergence).
    let dire_a = a.handle_of(0, a.hero_of(1).unwrap()).unwrap();
    let dire_ctrl = a_ctrl.handle_of(0, a_ctrl.hero_of(1).unwrap()).unwrap();
    let dire_b = b.handle_of(0, b.hero_of(1).unwrap()).unwrap();
    let issue_attack = |m: &mut LocalMatch, target: EntityId| {
        let atk = [OutgoingOrder {
            seq: m.tick(),
            seen: m.tick(),
            unit: None,
            order: Order::Attack {
                target: Target::Unit(target),
            },
            queue: false,
        }];
        let _ = m.step(&[&atk, &[]]).unwrap();
    };
    issue_attack(&mut a, dire_a);
    issue_attack(&mut a_ctrl, dire_ctrl);
    issue_attack(&mut b, dire_b);

    let mut post_hits_a = 0u32;
    let mut crit_diverged = false;
    for step in 0..(30 * SECOND) {
        let sa = a.step(&[&[], &[]]).unwrap();
        let _ = a_ctrl.step(&[&[], &[]]).unwrap();
        let sb = b.step(&[&[], &[]]).unwrap();
        assert_eq!(
            a.world().hash(),
            a_ctrl.world().hash(),
            "identical-seed control diverged from world A at tick +{step}"
        );
        let crit_in = |stream: &[ServerMsg], target_h: EntityId| -> Option<bool> {
            stream.iter().find_map(|msg| match msg {
                ServerMsg::Events { events, .. } => events.iter().find_map(|e| match e {
                    EventKind::Damaged {
                        target,
                        inflictor: None,
                        critical,
                        ..
                    } if *target == target_h => Some(*critical),
                    _ => None,
                }),
                _ => None,
            })
        };
        if let Some(crit_a) = crit_in(&sa[0], dire_a) {
            post_hits_a += 1;
            if crit_in(&sb[0], dire_b) != Some(crit_a) {
                crit_diverged = true;
            }
        }
    }
    assert!(
        post_hits_a >= 10,
        "setup precondition: expected >= 10 post-swap attacks to exercise PRD streams, got {post_hits_a}"
    );
    assert!(
        crit_diverged,
        "setup precondition: worlds A and B must diverge on post-swap crit outcomes, confirming distinct streams"
    );
}

/// S09-36 [HIGH — LIVE FoW LEAK + LIVE-VS-REPLAY DRIFT]: `EventKind::LevelUp` for a visible
/// enemy hero leaks the existence & count of fogged illusions (allocating phantom EntityIds).
#[test]
fn s09_36_level_up_does_not_leak_fogged_enemy_illusions() {
    let mut game = Match::new(
        &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::LION)],
        true,
    );
    let manta = game.give(1, "item_manta");
    game.place(0, WEST);
    // Dire Lion uses Manta in deep fog, then teleports only the real hero into Radiant vision.
    game.place(1, FAR_FOG);
    game.use_item(1, manta, Target::None);
    assert!(
        game.wait_for(SECOND, |g| g
            .view(1)
            .units
            .iter()
            .filter(|u| u.team == Team::Dire && has_effect(u, EffectId::ILLUSION))
            .count()
            >= 2),
        "setup precondition: Manta must spawn 2 fogged Dire illusions"
    );
    game.place(1, WEST + Vec2::from_ints(200, 0));
    game.advance(2);

    // Radiant sees ONLY 1 Dire unit (Lion); the 2 illusions remain in deep fog.
    let visible_dire = game
        .view(0)
        .units
        .iter()
        .filter(|u| u.team == Team::Dire && u.hero.is_some())
        .count();
    assert_eq!(
        visible_dire, 1,
        "setup precondition: only real Dire Lion should be visible to Radiant"
    );

    let start = game.events[0].len();
    game.cheat(1, Cheat::Experience { amount: 500 });
    game.advance(2);

    let level_ups: Vec<EntityId> = game.events[0][start..]
        .iter()
        .filter_map(|e| match e {
            EventKind::LevelUp { unit, .. } => Some(*unit),
            _ => None,
        })
        .collect();
    assert_eq!(
        level_ups.len(),
        1,
        "Radiant must receive exactly 1 LevelUp for the 1 visible enemy hero, not leak fogged illusions via phantom EntityIds: got {level_ups:?}"
    );
}

/// S09-37 [HIGH — LIVE + REPLAY FoW LEAK]: Expiring/destroying fogged enemy illusions must NOT
/// rotate the wire `EntityId` of the continuously visible enemy hero.
#[test]
fn s09_37_fogged_illusion_expiry_does_not_rotate_visible_hero_handle() {
    let mut game = Match::new(
        &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::LION)],
        true,
    );
    let manta = game.give(1, "item_manta");
    game.place(0, WEST);
    // Dire Lion casts Manta in deep fog, then teleports only the real hero into Radiant vision.
    game.place(1, FAR_FOG);
    game.use_item(1, manta, Target::None);
    assert!(
        game.wait_for(SECOND, |g| g
            .view(1)
            .units
            .iter()
            .filter(|u| u.team == Team::Dire && has_effect(u, EffectId::ILLUSION))
            .count()
            >= 2),
        "setup precondition: Manta must spawn 2 fogged illusions"
    );
    game.place(1, WEST + Vec2::from_ints(200, 0));
    game.advance(2);

    // Radiant sees ONLY Lion (illusions stay in deep fog, never seen).
    let id_before = game.handle(0, 1);
    let fog_ills: Vec<EntityId> = game
        .view(1)
        .units
        .iter()
        .filter(|u| u.team == Team::Dire && has_effect(u, EffectId::ILLUSION))
        .map(|u| u.id)
        .collect();
    assert_eq!(fog_ills.len(), 2);

    // Destroy both fogged illusions while Lion stands continuously alone in Radiant vision.
    for ill in fog_ills {
        game.cheat(
            1,
            Cheat::Destroy {
                target: Target::Unit(ill),
            },
        );
    }
    game.advance(3);

    let id_after = game.handle(0, 1);
    assert_eq!(
        id_after, id_before,
        "destroying fogged enemy illusions must NOT rotate the continuously visible enemy hero's EntityId (leaks fogged illusion expiration): before={id_before:?}, after={id_after:?}"
    );
}

/// S09-38 [HIGH — LIVE + REPLAY FoW LEAK]: `AggroView::chasing` (`hunting_weak_hero`) must NOT
/// read a fogged enemy hero's hidden HP on the tick the target escapes into fog.
#[test]
fn s09_38_aggro_chasing_does_not_leak_fogged_target_low_hp() {
    // Compare two otherwise-identical matches where Dire Lion blinks into deep fog on tick T:
    // in Match Low, Lion is at 20% HP; in Match High, Lion uses Faerie Fire / starts at 80% HP.
    // On the escape tick T (when Lion is already absent from Radiant's WorldView), Radiant's
    // AggroView.chasing must NOT reveal whether fogged Lion is <= 25% HP!
    let run_escape = |dire_hp_pct: u8| -> (bool, Option<bota_proto::AggroView>) {
        let mut game = Match::duel(HeroId::AXE, HeroId::LION);
        let blink = game.give(1, "item_blink");
        // Verified low-ground / high-ground pair: Lion starts visible on low ground, then blinks
        // onto the elevated cliff `high_fog` (distance ~600u <= 1200 Blink range, occluded from low ground).
        let low_axe = Vec2::from_ints(7906, 10338);
        let low_lion = Vec2::from_ints(7906, 10050);
        let high_fog = Vec2::from_ints(8192, 10624);
        game.place(0, low_axe);
        game.place(1, low_lion);
        game.cheat(
            1,
            Cheat::SetPools {
                health: dire_hp_pct,
                mana: 100,
            },
        );
        let lion_id = game.handle(0, 1);
        game.order(
            0,
            None,
            Order::Attack {
                target: Target::Unit(lion_id),
            },
        );
        game.advance(2);

        // Dire Lion faces and blinks instantly up onto elevated high ground (fogged from low ground).
        common::face_hero(&mut game.game, 1, high_fog);
        game.use_item(1, blink, Target::Pos(high_fog));
        // On this exact tick, Lion has blinked into fog: check Radiant's WorldView.
        let lion_visible = game
            .view(0)
            .units
            .iter()
            .any(|u| u.team == Team::Dire && u.hero == Some(HeroId::LION));
        let axe_id = game.handle(0, 0);
        let aggro = game
            .view(0)
            .aggro
            .iter()
            .find(|a| a.unit == axe_id)
            .cloned();
        (lion_visible, aggro)
    };

    let (vis_low, aggro_low) = run_escape(20);
    let (vis_high, aggro_high) = run_escape(80);
    assert!(
        !vis_low && !vis_high,
        "setup precondition: Lion must be in fog on the Blink tick (vis_low={vis_low}, vis_high={vis_high})"
    );
    assert_eq!(
        aggro_low, aggro_high,
        "public AggroView must be identical across hidden-HP worlds once target is fogged (low={aggro_low:?}, high={aggro_high:?})"
    );
    assert_ne!(
        aggro_low.as_ref().map(|a| a.chasing),
        Some(true),
        "AggroView.chasing must not expose hidden target <=25% HP once target is fogged (low={aggro_low:?}, high={aggro_high:?})"
    );
}

/// S09-41 [MEDIUM — LIVE-VS-REPLAY DRIFT + DISGUISE LEAK]: `TeamProjector` fails to strip
/// `AggroView` for Mischief-disguised Monkey King, AND live server fails to suppress `LevelUp`
/// on Mischief-disguised Monkey King.
#[test]
fn s09_41_mischief_disguise_hides_aggro_in_replay_and_level_up_live() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::MONKEY_KING),
        ],
        true,
    );
    game.place(0, WEST);
    // Place Monkey King 450u away (> 200u Mischief reveal radius, well within vision).
    let mk_spot = WEST + Vec2::from_ints(450, 0);
    game.place(1, mk_spot);
    // Spawn a Radiant creep right next to Monkey King (creeps don't break Mischief, but trigger
    // Monkey King's aggressive stance -> AggroView).
    game.cheat(
        0,
        Cheat::CreateCreeps {
            enemy: false,
            at: mk_spot + Vec2::from_ints(-100, 0),
        },
    );
    game.cast(1, AbilityId::MISCHIEF, Target::None);
    assert!(
        game.wait_for(SECOND, |g| has_effect(
            g.hero(1),
            EffectId::MISCHIEF_TRANSFORM
        )),
        "setup precondition: Monkey King must be in Mischief"
    );
    game.advance(3);

    // Live Radiant view must see Monkey King disguised as CreepMelee with NO AggroView.
    let mk_rad_id = game.handle(0, 1);
    let live_mk = game
        .view(0)
        .unit(mk_rad_id)
        .expect("setup precondition: disguised Monkey King visible to Radiant");
    assert_eq!(
        live_mk.kind,
        UnitKind::CreepMelee,
        "setup precondition: Mischief must disguise Monkey King as CreepMelee"
    );
    assert!(
        game.view(0).aggro.iter().all(|a| a.unit != mk_rad_id),
        "setup precondition: live Radiant view strips AggroView from disguised Monkey King"
    );

    // Grant XP to disguised Monkey King while in Radiant vision: live view must NOT emit LevelUp
    // naming the disguised creep handle.
    let start = game.events[0].len();
    game.cheat(1, Cheat::Experience { amount: 500 });
    game.advance(2);
    let leaked_level_up = game.events[0][start..]
        .iter()
        .any(|e| matches!(e, EventKind::LevelUp { unit, .. } if *unit == mk_rad_id));
    assert!(
        !leaked_level_up,
        "live Radiant events must NOT emit EventKind::LevelUp naming Mischief-disguised Monkey King"
    );

    // Replay TeamProjector must also strip AggroView for the disguised Monkey King.
    let mut projector = TeamProjector::new(Team::Radiant);
    let mut leaked_aggro = false;
    for record in replay_records(&mut game) {
        if let Some(ServerMsg::Snapshot { view }) = projector.project_record(&record) {
            for agg in &view.aggro {
                if view
                    .unit(agg.unit)
                    .is_some_and(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
                {
                    leaked_aggro = true;
                }
            }
        }
    }
    assert!(
        !leaked_aggro,
        "TeamProjector must strip AggroView from Mischief-disguised Monkey King just like live views"
    );
}

/// S09-42 [MEDIUM — SERVER PAUSE POLICY]: `Server::has_disconnected` must NOT treat `dummy_seat`
/// as a disconnected player (currently bypasses the 3-minute early-pause ban).
#[test]
fn s09_42_dummy_seat_does_not_bypass_early_pause_ban() {
    let mut opts = ServerOpts {
        seed: Some(11),
        players: 2,
        dummy_seat: true,
        mode: TickMode::Realtime,
        empty_after: Some(std::time::Duration::from_millis(100)),
        ..common::server_opts()
    };
    opts.pick_time = std::time::Duration::from_secs(5);
    let (addr, server_handle) = common::serve(opts);

    let (mut client, _seated) =
        common::join_seat(&addr, "radiant", HeroId::AXE, None).expect("join seat");
    // Wait until the match starts (first Snapshot at tick 0, well before horn + 3:00).
    let mut started = false;
    for _ in 0..200 {
        match client.recv().expect("recv message") {
            Some(ServerMsg::Snapshot { .. }) => {
                started = true;
                break;
            }
            Some(_) => {}
            None => break,
        }
    }
    assert!(started, "setup precondition: match must enter live ticks");

    // Attempt to pause before 3:00 with all real players connected: must be refused!
    client.send(&ClientMsg::Pause).expect("send pause");
    let mut paused = false;
    let mut seen_snapshots = 0;
    while seen_snapshots < 10 {
        match client.recv().expect("recv after pause") {
            Some(ServerMsg::PauseChanged { .. }) => {
                paused = true;
                break;
            }
            Some(ServerMsg::Snapshot { .. }) => {
                seen_snapshots += 1;
            }
            Some(_) => {}
            None => break,
        }
    }
    drop(client);
    let _ = server_handle.join();

    assert!(
        !paused,
        "early pause before 3:00 must be refused when all real players are connected (dummy_seat must not count as a disconnected player)"
    );
}

/// S09-43 [HIGH — CLIENT CORE INBOX]: `Inbox::fold_previous_into` must NOT fold events across a
/// spectator `ViewAs` viewer switch into the new viewer's `skipped_ticks`.
#[test]
fn s09_43_client_inbox_does_not_fold_events_across_spectator_viewer_switch() {
    struct Idle;
    impl Observer for Idle {
        type Error = std::convert::Infallible;
    }

    let game = Match::new(
        &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::LION)],
        true,
    );
    let ServerMsg::MatchStart { info, .. } = game.match_start.clone().expect("MatchStart") else {
        panic!("expected MatchStart");
    };
    let statics = MatchStatic::new(&info).expect("MatchStatic");
    let mut session = ClientSession::spectator(statics, SessionOptions::default());

    let mut inbox = Inbox::default();
    let base_rad = game.view(0).clone();
    let base_dire = game.view(1).clone();
    let rad_hero = game.handle(0, 0);

    // Push 34 Radiant Snapshot+Events pairs (>= FOLD_FROM = 64 messages), with a Radiant-only
    // LevelUp event on tick 34 right before the spectator switches ViewAs to Dire.
    for step in 1u32..=34 {
        let mut rad = base_rad.clone();
        rad.tick = base_rad.tick + step;
        rad.viewer = Some(Team::Radiant);
        inbox
            .push(ServerMsg::Snapshot { view: rad.clone() })
            .expect("push radiant snapshot");
        let events = if step == 34 {
            vec![EventKind::LevelUp {
                unit: rad_hero,
                level: 2,
            }]
        } else {
            Vec::new()
        };
        inbox
            .push(ServerMsg::Events {
                tick: rad.tick,
                events,
            })
            .expect("push radiant events");
    }

    // Spectator switches ViewAs to Dire on tick 35 with NO Dire events.
    let mut dire = base_dire;
    dire.tick = base_rad.tick + 35;
    dire.viewer = Some(Team::Dire);
    inbox
        .push(ServerMsg::Snapshot { view: dire })
        .expect("push dire snapshot");
    inbox
        .push(ServerMsg::Events {
            tick: base_rad.tick + 35,
            events: Vec::new(),
        })
        .expect("push dire events");

    // Drain inbox into ClientSession: every message must ingest cleanly, and Dire's viewer caches
    // must NOT inherit Radiant's tick-34 LevelUp event via Dire's `skipped_ticks`!
    let mut obs = Idle;
    for msg in inbox.take_all() {
        session
            .ingest(msg, &mut obs)
            .expect("setup precondition: inbox messages must ingest cleanly into ClientSession");
    }
    let leaked_level_up = session.recent_events().iter().any(|ev| {
        matches!(
            ev.kind,
            EventKind::LevelUp { unit, level: 2 } if unit == rad_hero
        )
    });
    assert!(
        !leaked_level_up,
        "Inbox::fold_previous_into must NOT fold Radiant-only events across a ViewAs switch into Dire's skipped_ticks"
    );
}
