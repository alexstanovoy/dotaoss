//! Gameplay review witnesses for Dota 7.42a build 6997.

mod common;
mod pv3_w3;

use bota_core::{DOTA_ID, item_by_key, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, HeroId, Inflictor, ItemSlot,
    Order, OutgoingOrder, RejectReason, ServerMsg, SlotId, Target, Team, UnitView, Vec2, WorldView,
};
use bota_proto::{FrameReader, ReplayRecord, encode_frame_to_vec};
use bota_replay::project::TeamProjector;
use bota_server::{game::OrderDelay, local::LocalMatch};

const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

struct Match {
    game: LocalMatch,
    match_start: Option<ServerMsg>,
    views: Vec<Option<WorldView>>,
    events: Vec<Vec<(u32, EventKind)>>,
    /// Every snapshot each seat was sent, oldest first, when the match is recorded.
    history: Vec<Vec<WorldView>>,
}

impl Match {
    fn new(picks: &[(Team, HeroId)]) -> Self {
        Self::start(picks, false)
    }

    fn start(picks: &[(Team, HeroId)], recorded: bool) -> Self {
        let teams: Vec<_> = picks.iter().map(|&(team, _)| team).collect();
        let mut config = common::match_config(DOTA_ID, &teams);
        config.immortal_heroes = false;
        config.neutral_items = true;
        for (pick, &(_, hero)) in config.picks.iter_mut().zip(picks) {
            pick.hero = hero;
        }
        let start = if recorded {
            LocalMatch::new_recorded
        } else {
            LocalMatch::new
        };
        let (game, opening) =
            start(&config, &vec![OrderDelay::NONE; picks.len()]).expect("match starts");
        let match_start = recorded.then(|| {
            opening[0]
                .iter()
                .find(|message| matches!(message, ServerMsg::MatchStart { .. }))
                .expect("match start message")
                .clone()
        });
        let mut scenario = Self {
            game,
            match_start,
            views: vec![None; picks.len()],
            events: vec![Vec::new(); picks.len()],
            history: vec![Vec::new(); picks.len()],
        };
        scenario.receive(opening);
        scenario.cheat(0, Cheat::CreepSpawning { on: false });
        for (seat, _) in picks.iter().enumerate() {
            scenario.place(seat, east(200 * seat as i32));
        }
        scenario.wait(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
        scenario
    }

    fn duel(radiant: HeroId, dire: HeroId) -> Self {
        Self::new(&[(Team::Radiant, radiant), (Team::Dire, dire)])
    }

    fn receive(&mut self, streams: Vec<Vec<ServerMsg>>) -> Vec<RejectReason> {
        let mut rejected = Vec::new();
        for (seat, messages) in streams.into_iter().enumerate() {
            for message in messages {
                match message {
                    ServerMsg::Snapshot { view } => {
                        if self.match_start.is_some() {
                            self.history[seat].push(view.clone());
                        }
                        self.views[seat] = Some(view);
                    }
                    ServerMsg::Events { tick, events } => {
                        self.events[seat].extend(events.into_iter().map(|event| (tick, event)));
                    }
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

    /// Steps idle ticks and returns every rejection that arrived meanwhile.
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

    fn cast(&mut self, seat: usize, ability: AbilityId, target: Target) {
        let slot = self.slot(seat, ability);
        self.order(seat, Order::Cast { slot, target });
    }

    /// The first unit the seat drives that carries `ability`.
    fn controlled_with(&self, seat: usize, ability: AbilityId) -> EntityId {
        self.view(seat)
            .units
            .iter()
            .find(|unit| {
                unit.owner == Some(SlotId(seat as u8))
                    && unit.abilities.iter().any(|row| row.id == ability)
            })
            .unwrap_or_else(|| panic!("seat {seat} drives no unit with {ability:?}"))
            .id
    }

    fn damage_ticks(&self, viewer: usize, target: EntityId, inflictor: Inflictor) -> Vec<u32> {
        self.events[viewer]
            .iter()
            .filter_map(|(tick, event)| match event {
                EventKind::Damaged {
                    target: hit,
                    inflictor: Some(by),
                    ..
                } if *hit == target && *by == inflictor => Some(*tick),
                _ => None,
            })
            .collect()
    }
}

fn east(distance: i32) -> Vec2 {
    ARENA + Vec2::from_ints(distance, 0)
}

/// Brewmaster split at rank one beside Dire Axe; returns the Fire Brewling.
fn split_brewmaster_beside_axe() -> (Match, EntityId) {
    let mut game = Match::duel(HeroId::BREWMASTER, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 5 });
    game.learn(0, AbilityId::PRIMAL_SPLIT);
    game.cast(0, AbilityId::PRIMAL_SPLIT, Target::None);
    game.wait(45);
    let fire = game.controlled_with(0, AbilityId::CINDER_DASH);
    let at = game.unit(0, fire).pos;
    game.place(1, at + Vec2::from_ints(120, 0));
    game.wait(2);
    (game, fire)
}

#[test]
fn cinder_dash_pulls_target_and_fire_brewling_along_the_aimed_vector() {
    let (mut game, fire) = split_brewmaster_beside_axe();
    let pull = Vec2::from_ints(0, 400);
    let offset = Vec2::from_ints(120, 0);
    // Both routes must be open. A forced landing that ends inside terrain
    // resolves to clear ground, which would confound the vector-distance check.
    let clear = &game.game.world().clearance;
    let radius = rules::units(rules::HERO_COLLISION);
    let start = (-6..=6)
        .flat_map(|y| (-6..=6).map(move |x| ARENA + Vec2::from_ints(x * 128, y * 128)))
        .find(|&at| {
            [at, at + offset].into_iter().all(|from| {
                clear.point_clear(from, radius) && clear.capsule_clear(from, from + pull, radius)
            })
        })
        .expect("two open northbound Cinder Dash lanes near the arena");
    let setup = game.issue(
        0,
        Some(fire),
        Order::Cheat {
            cheat: Cheat::Teleport { at: start },
        },
    );
    assert!(setup.is_empty());
    game.place(1, start + offset);
    let axe = game.handle(0, 1);
    let fire_start = game.unit(0, fire).pos;
    let axe_start = game.unit(0, axe).pos;
    let slot = game.slot_of(0, fire, AbilityId::CINDER_DASH);
    let since = game.game.tick();
    let mut rejected = game.issue(
        0,
        Some(fire),
        Order::Cast {
            slot,
            target: Target::VectorUnit {
                unit: axe,
                end: axe_start + Vec2::from_ints(0, 600),
            },
        },
    );
    let mut committed = None;
    for _ in 0..30 {
        committed = game.events[0].iter().find_map(|(tick, event)| {
            (*tick >= since
                && matches!(
                    event,
                    EventKind::AbilityCast {
                        ability: AbilityId::CINDER_DASH,
                        ..
                    }
                ))
            .then_some(*tick)
        });
        if committed.is_some() {
            break;
        }
        rejected.extend(game.idle(1));
    }
    let committed = committed.expect("Cinder Dash committed");
    // `pull_duration` is 0.5 s. Sample the landing tick before either body
    // has taken up a new walk or attack.
    let lands = committed + rules::TICKS_PER_SECOND / 2;
    rejected.extend(game.idle(lands - game.game.tick()));
    let axe_end = game.unit(0, axe).pos;
    let fire_end = game.unit(0, fire).pos;
    // Rule (KV `brewmaster_fire_pull`, VECTOR_TARGETING; L: "Pulls the target and the Fire
    // Brewling in the target direction"): both move the rank-one `pull_distance`, 400, along the
    // aimed direction, here due north. Only float rounding is tolerated.
    let epsilon = bota_proto::Fixed::from_ratio(1, 100);
    let off = |actual: Vec2, expected: Vec2| {
        (actual.x - expected.x).abs() >= epsilon || (actual.y - expected.y).abs() >= epsilon
    };
    assert!(
        rejected.is_empty() && !off(axe_end, axe_start + pull) && !off(fire_end, fire_start + pull),
        "expected the rank-one Cinder Dash aimed north to be accepted and carry Axe from \
         {axe_start:?} to {:?} and the Fire Brewling from {fire_start:?} to {:?}, got rejections \
         {rejected:?}, Axe at {axe_end:?}, Fire Brewling at {fire_end:?}",
        axe_start + pull,
        fire_start + pull
    );
}

#[test]
fn cinder_dash_damages_the_enemy_on_arrival_after_the_half_second_pull() {
    let (mut game, fire) = split_brewmaster_beside_axe();
    let axe = game.handle(0, 1);
    let slot = game.slot_of(0, fire, AbilityId::CINDER_DASH);
    let since = game.game.tick();
    let rejected = game.issue(
        0,
        Some(fire),
        Order::Cast {
            slot,
            target: Target::Unit(axe),
        },
    );
    assert!(rejected.is_empty(), "setup: Cinder Dash cast: {rejected:?}");
    game.wait(45);
    let cast = game.events[0]
        .iter()
        .find(|(tick, event)| {
            *tick >= since
                && matches!(event, EventKind::AbilityCast { ability, .. }
                    if *ability == AbilityId::CINDER_DASH)
        })
        .map(|&(tick, _)| tick)
        .expect("setup: Cinder Dash resolved");
    let hits = game.damage_ticks(0, axe, Inflictor::Ability(AbilityId::CINDER_DASH));
    let delays: Vec<u32> = hits.iter().map(|tick| tick - cast).collect();
    // Rule: the hit lands on arrival, `pull_duration` 0.5 s = 15 ticks after the cast (KV,
    // exact). Real 7.42a combat logs show 14 or 16 ticks, the network tick quantisation of 15.
    assert_eq!(
        delays,
        [15],
        "expected one Cinder Dash hit 15 ticks (pull_duration 0.5 s) after the cast resolved at \
         tick {cast}"
    );
}

impl Match {
    /// Every snapshot the recorded replay shows `team` once projected, by tick.
    fn replay_views(&mut self, team: Team) -> std::collections::BTreeMap<u32, WorldView> {
        let records = self.game.take_records();
        self.project_records(&records, team)
    }

    /// The tape's records read back as a replay file's reader gives them, projected for `team`.
    fn project_records(
        &self,
        records: &[ReplayRecord],
        team: Team,
    ) -> std::collections::BTreeMap<u32, WorldView> {
        let mut projector = TeamProjector::new(team);
        let match_start = self.match_start.clone().expect("recorded match");
        let _ = projector.project_record(&ReplayRecord::Msg(match_start));
        let mut reader = FrameReader::new();
        let mut views = std::collections::BTreeMap::new();
        for record in records {
            reader.push(&encode_frame_to_vec(record).expect("encode replay record"));
            let record: ReplayRecord = reader
                .next_message()
                .expect("decode replay record")
                .expect("whole replay record");
            if let Some(ServerMsg::Snapshot { view }) = projector.project_record(&record) {
                views.insert(view.tick, view);
            }
        }
        views
    }
}

fn hero_abilities(view: &WorldView, hero: HeroId) -> Option<Vec<AbilityId>> {
    view.units
        .iter()
        .find(|unit| unit.hero == Some(hero))
        .map(|unit| unit.abilities.iter().map(|row| row.id).collect())
}

#[test]
fn enemy_largo_ability_bar_during_amphibian_rhapsody_matches_live_and_team_replay() {
    let mut game = Match::start(
        &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::LARGO)],
        true,
    );
    game.cheat(1, Cheat::Levels { count: 11 });
    game.cheat(1, Cheat::MaxAbilities);
    game.cast(1, AbilityId::AMPHIBIAN_RHAPSODY, Target::None);
    game.wait(10);
    let live = game.view(0).clone();
    let live_bar = hero_abilities(&live, HeroId::LARGO).expect("setup: Axe sees Largo live");
    let own_bar = hero_abilities(game.view(1), HeroId::LARGO).expect("setup: Largo's own view");
    assert!(
        own_bar.contains(&AbilityId::LARGO_SONG_FIGHT_SONG),
        "setup: Largo is in Amphibian Rhapsody, own bar {own_bar:?}"
    );
    let replay = game.replay_views(Team::Radiant);
    let replay_bar = replay
        .get(&live.tick)
        .and_then(|view| hero_abilities(view, HeroId::LARGO));
    assert_eq!(
        replay_bar,
        Some(live_bar.clone()),
        "expected Radiant's team replay at tick {} to show enemy Largo's ability bar as Radiant \
         saw it live ({live_bar:?})",
        live.tick
    );
}

/// What a view tells once no handle is read off it: live and replay each name units by handles
/// of their own, so the two are compared by what the units are and show.
fn without_handles(view: &WorldView) -> (Vec<String>, Vec<(SlotId, bool)>) {
    let nameless = EntityId {
        idx: 0,
        generation: 0,
    };
    let mut units: Vec<String> = view
        .units
        .iter()
        .map(|unit| {
            let mut unit = unit.clone();
            unit.id = nameless;
            for effect in &mut unit.effects {
                effect.caster = effect.caster.map(|_| nameless);
            }
            format!("{unit:?}")
        })
        .collect();
    units.sort_unstable();
    let seats = view
        .players
        .iter()
        .map(|player| (player.slot, player.unit.is_some()))
        .collect();
    (units, seats)
}

#[test]
fn largo_in_amphibian_rhapsody_reads_the_same_live_and_in_both_team_replays_on_every_tick() {
    let mut game = Match::start(
        &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::LARGO)],
        true,
    );
    game.cheat(1, Cheat::Levels { count: 11 });
    game.cheat(1, Cheat::MaxAbilities);
    let from = game.history[0].len();
    game.cast(1, AbilityId::AMPHIBIAN_RHAPSODY, Target::None);
    game.wait(45);
    let records = game.game.take_records();
    for (seat, team) in [(0, Team::Radiant), (1, Team::Dire)] {
        let replay = game.project_records(&records, team);
        let live = &game.history[seat][from..];
        assert!(live.len() > 45, "setup: the Rhapsody spans many ticks");
        for view in live {
            let replayed = replay.get(&view.tick).expect("recorded snapshot");
            assert_eq!(
                without_handles(replayed),
                without_handles(view),
                "{team:?} view at tick {}",
                view.tick
            );
        }
    }
}

impl Match {
    fn own_unit_with(&self, seat: usize, ability: AbilityId) -> &UnitView {
        let id = self.controlled_with(seat, ability);
        self.unit(seat, id)
    }

    fn hero_hp(&self, seat: usize) -> Option<i32> {
        let view = self.view(seat);
        view.players[seat]
            .unit
            .and_then(|id| view.unit(id))
            .map(|unit| unit.hp)
    }

    fn has_effect(unit: &UnitView, effect: EffectId) -> bool {
        unit.effects.iter().any(|held| held.id == effect)
    }
}

/// The Fire Brewling's attack speed after a rank-one split with Drunken Brawler at `brawler`.
fn fire_brewling_attack_speed(brawler: u8) -> i32 {
    let mut game = Match::duel(HeroId::BREWMASTER, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 11 });
    for _ in 0..brawler {
        game.learn(0, AbilityId::DRUNKEN_BRAWLER);
    }
    game.learn(0, AbilityId::PRIMAL_SPLIT);
    let slot = game.slot(0, AbilityId::DRUNKEN_BRAWLER);
    let rank = game.hero(0).abilities[slot.0 as usize].level;
    assert_eq!(rank.unwrap_or(0), brawler, "setup: Drunken Brawler rank");
    game.cast(0, AbilityId::PRIMAL_SPLIT, Target::None);
    game.wait(45);
    game.own_unit_with(0, AbilityId::CINDER_DASH).attack_speed
}

#[test]
fn fire_brewling_gains_brewmasters_fire_stance_attack_speed() {
    let without = fire_brewling_attack_speed(0);
    let with = fire_brewling_attack_speed(4);
    // Rule: the Fire stance at Drunken Brawler rank 4 adds 40 attack speed (KV), exactly.
    assert!(
        with - without == 40,
        "expected Drunken Brawler rank 4 to give the Fire Brewling its Fire stance's +40 attack \
         speed, got {without} without and {with} with the stance"
    );
}

#[test]
fn earth_element_resists_eighty_percent_of_thunder_clap_slow() {
    let mut game = Match::duel(HeroId::BREWMASTER, HeroId::BREWMASTER);
    game.cheat(0, Cheat::Levels { count: 5 });
    game.learn(0, AbilityId::PRIMAL_SPLIT);
    game.cast(0, AbilityId::PRIMAL_SPLIT, Target::None);
    game.wait(45);
    let earth = game.controlled_with(0, AbilityId::EARTH_ELEMENT);
    let base = game.unit(0, earth).move_speed;
    let at = game.unit(0, earth).pos;
    game.cheat(1, Cheat::Levels { count: 11 });
    for _ in 0..4 {
        game.learn(1, AbilityId::THUNDER_CLAP);
    }
    game.place(1, at + Vec2::from_ints(150, 0));
    game.wait(2);
    game.cast(1, AbilityId::THUNDER_CLAP, Target::None);
    game.wait(10);
    let earth_view = game.unit(0, earth);
    assert!(
        Match::has_effect(earth_view, EffectId::THUNDER_CLAP),
        "setup: Thunder Clap slowed the Earth Brewling, effects {:?}",
        earth_view.effects
    );
    let slowed = earth_view.move_speed;
    // Rule (KV): rank-four Thunder Clap slows by 50%, and Earth Element's 80% slow resistance
    // leaves a fifth of it, 10%; the real build-6997 server takes 330 to 297. Only float
    // rounding is tolerated.
    let expected = base * bota_proto::Fixed::from_ratio(90, 100);
    assert!(
        (slowed - expected).abs() < bota_proto::Fixed::from_ratio(1, 100),
        "expected the Earth Brewling's 80% slow resistance to leave about {expected:?} of its {base:?} \
         speed under a 50% Thunder Clap, got {slowed:?}"
    );
}

#[test]
fn liquid_courage_alternates_faster_and_slower_after_four_hundred_damage() {
    let mut game = Match::duel(HeroId::BREWMASTER, HeroId::AXE);
    assert_eq!(game.hero(0).move_speed, bota_proto::Fixed::from_int(310));
    game.cheat(1, Cheat::Levels { count: 11 });
    let dagon = game.give(1, "item_dagon_5");
    let brewmaster = game.target(1, 0);
    game.order(
        1,
        Order::Use {
            slot: dagon,
            target: brewmaster,
        },
    );
    let active = |game: &Match| Match::has_effect(game.hero(0), EffectId::LIQUID_COURAGE);
    for _ in 0..30 {
        if active(&game) {
            break;
        }
        game.wait(1);
    }
    assert!(active(&game), "setup: Dagon 5 set off Liquid Courage");

    // Build 6997: 310 base speed, +30% and -10% toggle every 1 second (30 ticks).
    // Check both ends of the first two phases and the return to the fast phase.
    for (advance, expected) in [(0, 403), (29, 403), (1, 279), (29, 279), (1, 403)] {
        game.wait(advance);
        assert!(active(&game));
        let speed = game.hero(0).move_speed;
        assert!(
            (speed - bota_proto::Fixed::from_int(expected)).abs()
                < bota_proto::Fixed::from_ratio(1, 100),
            "expected Liquid Courage to give {expected} movement speed, got {speed:?}"
        );
    }
}

#[test]
fn catchy_lick_on_a_rune_refunds_its_mana() {
    let mut game = Match::duel(HeroId::LARGO, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 3 });
    game.learn(0, AbilityId::CATCHY_LICK);
    let spot = bota_core::DOTA_RUNE_SPOTS[0].at;
    game.place(0, spot + Vec2::from_ints(350, 0));
    game.place(1, east(3000));
    game.cheat(
        0,
        Cheat::SpawnRune {
            kind: bota_proto::RuneKind::Haste,
            at: spot,
        },
    );
    game.wait(2);
    let rune = game
        .view(0)
        .runes
        .first()
        .expect("setup: a visible rune")
        .id;
    game.cheat(0, Cheat::Refresh);
    let before = game.hero(0).mana;
    assert_eq!(before, game.hero(0).max_mana, "begin at full mana");
    let slot = game.slot(0, AbilityId::CATCHY_LICK);
    game.order(
        0,
        Order::Cast {
            slot,
            target: Target::Unit(rune),
        },
    );
    game.wait(20);
    let cast_tick = game.events[0]
        .iter()
        .find_map(|(tick, event)| {
            matches!(
                event,
                EventKind::AbilityCast {
                    ability: AbilityId::CATCHY_LICK,
                    ..
                }
            )
            .then_some(*tick)
        })
        .expect("the rune lick commits");
    // Build 6997 KV gives rank one a 15-second cooldown. The 7.41 refund
    // leaves the initially full pool full, so passive regeneration adds nothing.
    assert_eq!(
        game.hero(0).abilities[slot.0 as usize].cooldown_left,
        15 * rules::TICKS_PER_SECOND - (game.game.tick() - cast_tick)
    );
    assert_eq!(
        game.hero(0).mana,
        before,
        "refund the mana paid for the rune"
    );
}

#[test]
fn objurgation_barriers_stack_instead_of_replacing() {
    let mut game = Match::duel(HeroId::OBSIDIAN_DESTROYER, HeroId::AXE);
    game.place(1, east(3000));
    game.cheat(0, Cheat::Levels { count: 29 });
    game.cheat(0, Cheat::MaxAbilities);
    game.cheat(0, Cheat::Wtf { on: true });
    game.cast(0, AbilityId::OBJURGATION, Target::None);
    game.wait(5);
    game.cast(0, AbilityId::OBJURGATION, Target::None);
    game.wait(5);
    // Rank-four KV grants 300 plus 12% max mana per cast. The capacity is expressed
    // in whole HP here, and the pure test hits spend it point for point.
    let barrier = 300 + game.hero(0).max_mana * 12 / 100;
    let target = game.hero(0).id;
    game.events[0].clear();
    for amount in [barrier + 1, barrier] {
        game.cheat(
            0,
            Cheat::Damage {
                target: Target::None,
                amount: u16::try_from(amount).expect("fixture damage fits a cheat hit"),
                kind: bota_proto::DamageKind::Pure,
            },
        );
    }
    let lost: Vec<_> = game.events[0]
        .iter()
        .filter_map(|(_, event)| match *event {
            EventKind::Damaged {
                target: hit,
                amount,
                ..
            } if hit == target => Some(amount),
            _ => None,
        })
        .collect();
    // A fully absorbed hit reports zero. It leaves one less than a full barrier,
    // so the second hit exceeds the remaining capacity by exactly one.
    assert_eq!(lost, [0, 1], "two independent {barrier}-point barriers");
}

#[test]
fn objurgation_scepter_trigger_refreshes_on_death() {
    let mut game = Match::duel(HeroId::OBSIDIAN_DESTROYER, HeroId::AXE);
    game.place(1, east(3000));
    game.cheat(0, Cheat::Levels { count: 29 });
    game.cheat(0, Cheat::MaxAbilities);
    game.give(0, "item_ultimate_scepter");
    let hit = Cheat::Damage {
        target: Target::None,
        amount: 1000,
        kind: bota_proto::DamageKind::Pure,
    };
    game.cheat(
        0,
        Cheat::SetPools {
            health: 30,
            mana: 100,
        },
    );
    let first = game.hero(0).hp;
    game.cheat(0, hit);
    game.wait(2);
    assert!(
        game.hero_hp(0).is_some_and(|hp| hp >= first),
        "setup: the Scepter trigger prevented the first blow, health {:?} from {first}",
        game.hero_hp(0)
    );
    game.cheat(0, Cheat::Suicide);
    game.wait(5);
    game.cheat(0, Cheat::Respawn);
    game.wait(5);
    game.place(0, ARENA);
    game.cheat(
        0,
        Cheat::SetPools {
            health: 30,
            mana: 100,
        },
    );
    let second = game.hero(0).hp;
    game.cheat(0, hit);
    game.wait(2);
    let after = game.hero_hp(0);
    assert!(
        after.is_some_and(|hp| hp >= second),
        "expected the Objurgation Scepter trigger, refreshed by death, to prevent the blow after \
         respawning at health {second}, got health {after:?} (None: dead)"
    );
}

#[test]
fn demon_zeal_reaches_a_conjure_image_made_after_the_cast() {
    let mut game = Match::duel(HeroId::TERRORBLADE, HeroId::AXE);
    game.place(1, east(3000));
    game.cheat(0, Cheat::Levels { count: 29 });
    game.cheat(0, Cheat::MaxAbilities);
    game.cheat(0, Cheat::Wtf { on: true });
    game.cheat(0, Cheat::StartGame);
    game.cheat(0, Cheat::SetGameTime { seconds: 905 });
    game.cheat(0, Cheat::Gold { amount: 2000 });
    let shard = item_by_key("item_aghanims_shard").expect("catalogued shard");
    game.order(0, Order::Buy { item: shard });
    game.wait(2);
    game.cast(0, AbilityId::DEMON_ZEAL, Target::None);
    game.wait(15);
    assert!(
        Match::has_effect(game.hero(0), EffectId::DEMON_ZEAL),
        "setup: Terrorblade has Demon Zeal, effects {:?} abilities {:?}",
        game.hero(0)
            .effects
            .iter()
            .map(|held| held.id)
            .collect::<Vec<_>>(),
        game.hero(0)
            .abilities
            .iter()
            .map(|row| (row.id, row.level))
            .collect::<Vec<_>>()
    );
    game.cast(0, AbilityId::CONJURE_IMAGE, Target::None);
    game.wait(15);
    let hero = game.hero_id(0);
    let image = game
        .view(0)
        .units
        .iter()
        .find(|unit| {
            unit.id != hero
                && unit.hero == Some(HeroId::TERRORBLADE)
                && Match::has_effect(unit, EffectId::ILLUSION)
        })
        .expect("setup: a Conjure Image illusion");
    assert!(
        Match::has_effect(image, EffectId::DEMON_ZEAL),
        "expected Demon Zeal's aura to reach the Conjure Image beside Terrorblade, its effects {:?}",
        image.effects.iter().map(|held| held.id).collect::<Vec<_>>()
    );
}

#[test]
fn enemy_terrorblade_seat_hero_handle_with_a_conjure_image_matches_live_and_team_replay() {
    let mut game = Match::start(
        &[
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::TERRORBLADE),
        ],
        true,
    );
    game.cheat(1, Cheat::Levels { count: 11 });
    game.cheat(1, Cheat::MaxAbilities);
    game.place(1, east(400));
    game.wait(3);
    common::face_hero_toward_hero(&mut game.game, 1, 0);
    game.cast(1, AbilityId::CONJURE_IMAGE, Target::None);
    game.wait(10);
    let live = game.view(0).clone();
    let bodies = live
        .units
        .iter()
        .filter(|unit| unit.hero == Some(HeroId::TERRORBLADE))
        .count();
    assert_eq!(bodies, 2, "setup: Axe sees Terrorblade and his image");
    let replay = game.replay_views(Team::Radiant);
    assert!(
        live.players[1].unit.is_none(),
        "a standing image hides the enemy hero link"
    );
    pv3_w3::assert_team_view(
        &live,
        replay.get(&live.tick).expect("recorded snapshot"),
        |view| view.players[1].unit.is_some(),
    );
}
