//! Gameplay parity review witnesses for Dota 7.42a build 6997.

#![allow(clippy::too_many_lines)]

mod common;

use bota_core::{DOTA_ID, NEUTRAL_CRAFTING, NeutralKind, isqrt64, item_by_key, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, CreepSide, EffectId, EntityId, EventKind, Fixed, FrameReader,
    HeroId, Inflictor, ItemId, ItemSlot, NeutralCraftingView, Order, OutgoingOrder, RejectReason,
    ReplayRecord, RulePreset, ServerMsg, Target, Team, UnitKind, UnitView, Vec2, WorldView,
};
use bota_replay::{project::TeamProjector, reader::UnpackedReplay, writer::ReplayWriter};
use bota_server::{game::OrderDelay, local::LocalMatch};
use std::io::{Cursor, Read};

const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

fn east(distance: i32) -> Vec2 {
    ARENA + Vec2::from_ints(distance, 0)
}

/// Euclidean distance between `a` and `b` in whole world units (rounded down).
fn dist_units(a: Vec2, b: Vec2) -> i32 {
    (isqrt64(a.distance_squared(b).max(0)) / i64::from(Fixed::ONE.raw)) as i32
}

struct Match {
    game: LocalMatch,
    match_start: ServerMsg,
    views: Vec<Option<WorldView>>,
    events: Vec<Vec<(u32, EventKind)>>,
    neutral_offers: Vec<Option<NeutralCraftingView>>,
}

impl Match {
    fn new(picks: &[(Team, HeroId)]) -> Self {
        Self::start(picks, false, 0)
    }

    fn start(picks: &[(Team, HeroId)], recorded: bool, seed: u64) -> Self {
        let teams: Vec<_> = picks.iter().map(|&(team, _)| team).collect();
        let mut config = common::match_config_preset(DOTA_ID, RulePreset::Default, &teams);
        config.immortal_heroes = false;
        config.neutral_items = true;
        config.master_key = [seed as u8; 32];
        config.match_id = seed;
        config.stream = seed;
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
        let match_start = opening[0]
            .iter()
            .find(|message| matches!(message, ServerMsg::MatchStart { .. }))
            .expect("match start message")
            .clone();
        let mut scenario = Self {
            game,
            match_start,
            views: vec![None; picks.len()],
            events: vec![Vec::new(); picks.len()],
            neutral_offers: vec![None; picks.len()],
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

    fn with_neutral_artifact(
        picks: &[(Team, HeroId)],
        seat: usize,
        target_tier: u8,
        artifact_key: &str,
    ) -> Self {
        let want = item_by_key(artifact_key).expect("catalogued neutral artifact");
        for seed in 0_u64..256 {
            let mut m = Self::start(picks, false, seed);
            m.cheat(seat, Cheat::StartGame);
            m.wait(1);
            for tier in 1..=target_tier {
                let secs = NEUTRAL_CRAFTING.tiers[usize::from(tier - 1)].start_seconds;
                if secs > 0 {
                    m.cheat(seat, Cheat::SetGameTime { seconds: secs + 1 });
                }
                m.cheat(seat, Cheat::Madstone { amount: 20 });
                m.wait(2);
                let Some(offer) = m.neutral_offers[seat].clone() else {
                    break;
                };
                if tier == target_tier {
                    if let Some(pos) = offer.artifacts.iter().position(|&id| id == want) {
                        m.order(
                            seat,
                            Order::CraftNeutral {
                                artifact: pos as u8,
                                enchantment: 0,
                            },
                        );
                        m.wait(2);
                        m.clear_events();
                        return m;
                    }
                    break;
                }
                m.order(
                    seat,
                    Order::CraftNeutral {
                        artifact: 0,
                        enchantment: 0,
                    },
                );
                m.wait(2);
            }
        }
        panic!("no seed in 0..256 offered {artifact_key} at tier {target_tier}");
    }

    fn clear_events(&mut self) {
        for log in &mut self.events {
            log.clear();
        }
    }

    fn receive(&mut self, streams: Vec<Vec<ServerMsg>>) -> Vec<RejectReason> {
        let mut rejected = Vec::new();
        for (seat, messages) in streams.into_iter().enumerate() {
            for message in messages {
                match message {
                    ServerMsg::Snapshot { view } => self.views[seat] = Some(view),
                    ServerMsg::Events { tick, events } => {
                        for event in events {
                            if let EventKind::NeutralCrafting(ref view) = event {
                                self.neutral_offers[seat] = Some((**view).clone());
                            }
                            self.events[seat].push((tick, event));
                        }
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

    fn order_unit(&mut self, seat: usize, unit: EntityId, order: Order) {
        let rejected = self.issue(seat, Some(unit), order);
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

    fn wait(&mut self, ticks: u32) {
        let orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
        for _ in 0..ticks {
            let streams = self.game.step(&orders).expect("idle tick");
            let rejected = self.receive(streams);
            assert!(rejected.is_empty(), "deferred rejections {rejected:?}");
        }
    }

    fn until(&mut self, max_ticks: u32, mut pred: impl FnMut(&Self) -> bool) -> bool {
        if pred(self) {
            return true;
        }
        for _ in 0..max_ticks {
            self.wait(1);
            if pred(self) {
                return true;
            }
        }
        false
    }

    fn view(&self, viewer: usize) -> &WorldView {
        self.views[viewer].as_ref().expect("seat snapshot")
    }

    fn unit(&self, viewer: usize, id: EntityId) -> &UnitView {
        self.view(viewer)
            .unit(id)
            .expect("standing unit in seat view")
    }

    fn hero(&self, seat: usize) -> &UnitView {
        self.unit(
            seat,
            self.view(seat).players[seat].unit.expect("own hero handle"),
        )
    }

    fn target_id(&self, viewer: usize, target: usize) -> EntityId {
        let hero = self.game.hero_of(target).expect("seat hero");
        self.game.handle_of(viewer, hero).expect("visible hero")
    }

    fn target(&self, viewer: usize, target: usize) -> Target {
        Target::Unit(self.target_id(viewer, target))
    }

    fn slot(&self, seat: usize, ability: AbilityId) -> AbilitySlot {
        let slot = self
            .hero(seat)
            .abilities
            .iter()
            .position(|row| row.id == ability)
            .unwrap_or_else(|| panic!("seat {seat} lacks {ability:?}"));
        AbilitySlot(slot as u8)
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

    fn cast(&mut self, seat: usize, ability: AbilityId, target: Target) -> u32 {
        let since = self.game.tick();
        let caster = self.hero(seat).id;
        let slot = self.slot(seat, ability);
        self.order(seat, Order::Cast { slot, target });
        for _ in 0..90 {
            if let Some(&(tick, _)) = self.events[seat].iter().rev().find(|(tick, event)| {
                *tick >= since
                    && matches!(event, EventKind::AbilityCast { caster: unit, ability: id, .. }
                    if *unit == caster && *id == ability)
            }) {
                return tick;
            }
            self.wait(1);
        }
        panic!("{ability:?} did not resolve within 90 ticks");
    }

    fn project_replay(&mut self, team: Team) -> (Vec<WorldView>, Vec<(u32, EventKind)>) {
        let mut writer = ReplayWriter::buffered(None, false).expect("replay writer");
        writer.record(&ReplayRecord::Msg(self.match_start.clone()));
        for record in self.game.take_records() {
            writer.record(&record);
        }
        let (stats, buffers) = writer.finish_buffered();
        assert!(!stats.truncated, "setup: recorded the whole scenario");
        let bytes = buffers.expect("replay bytes").replay;
        let mut expanded = Vec::new();
        UnpackedReplay::new(Cursor::new(bytes))
            .read_to_end(&mut expanded)
            .expect("unpack replay");
        let mut reader = FrameReader::new();
        reader.push(&expanded);
        let mut projector = TeamProjector::new(team);
        let mut views = Vec::new();
        let mut events = Vec::new();
        while let Some(record) = reader
            .next_message::<ReplayRecord>()
            .expect("decode replay record")
        {
            match projector.project_record(&record) {
                Some(ServerMsg::Snapshot { view }) => views.push(view),
                Some(ServerMsg::Events { tick, events: ev }) => {
                    events.extend(ev.into_iter().map(|e| (tick, e)));
                }
                _ => {}
            }
        }
        assert!(
            reader.is_empty(),
            "setup: the replay ended at a record boundary"
        );
        (views, events)
    }

    fn spawn_camp_neutral(&mut self, kind: NeutralKind) -> (bota_server::engine::Entity, Vec2) {
        self.cheat(0, Cheat::StartGame);
        self.wait(2);
        for _ in 0..8 {
            self.cheat(0, Cheat::SpawnNeutrals);
            self.wait(1);
            let found = {
                let world = self.game.world();
                world
                    .neutral
                    .iter()
                    .find(|(_, actual)| **actual == kind)
                    .map(|(entity, _)| {
                        (
                            entity,
                            world.transform.get(entity).expect("neutral position").pos,
                        )
                    })
            };
            if let Some(hit) = found {
                return hit;
            }
            self.cheat(
                0,
                Cheat::KillCreeps {
                    which: CreepSide::Neutral,
                },
            );
            self.wait(1);
        }
        panic!("no camp spawned {kind:?} in eight draws");
    }
}

// S15-01 · Huskar Inner Fire knockback at >= 375 units (Patch 7.41, min_knockback_distance = 25).
#[test]
fn huskar_inner_fire_knocks_back_enemies_beyond_375_units_by_25_units() {
    let mut game = Match::duel(HeroId::HUSKAR, HeroId::AXE);
    game.learn(0, AbilityId::INNER_FIRE);
    game.place(0, ARENA);
    game.place(1, east(450));
    let before = game.hero(1).pos;
    let initial_dist = dist_units(game.hero(0).pos, before);
    assert!(
        (440..=460).contains(&initial_dist),
        "setup: Axe stands ~450 units from Huskar, got {initial_dist}"
    );

    game.cast(0, AbilityId::INNER_FIRE, Target::None);
    game.wait(40);

    let after = game.hero(1).pos;
    let knocked = dist_units(before, after);
    assert!(
        game.hero(1)
            .effects
            .iter()
            .any(|e| e.id == EffectId::HUSKAR_INNER_FIRE_DISARM),
        "setup: Inner Fire hit Axe within 500 radius"
    );
    assert!(
        (24..=26).contains(&knocked),
        "Inner Fire must knock back enemies at >= 375 units by exact 25 units (min_knockback_distance=25), moved {knocked} units from {before:?} to {after:?}"
    );
}

// S15-02 · Huskar Life Break blocks Linken's Sphere on cast instead of after leaping (Patch 7.37).
#[test]
fn huskar_life_break_blocks_linkens_on_cast_without_leaping() {
    let mut game = Match::duel(HeroId::HUSKAR, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 5 });
    game.learn(0, AbilityId::LIFE_BREAK);
    let linkens_slot = game.give(1, "item_sphere");
    game.place(0, ARENA);
    game.place(1, east(500));
    let huskar_start = game.hero(0).pos;

    let target = game.target(0, 1);
    game.cast(0, AbilityId::LIFE_BREAK, target);
    let moved_at_cast = dist_units(huskar_start, game.hero(0).pos);
    let charging_at_cast = game
        .hero(0)
        .effects
        .iter()
        .any(|e| e.id == EffectId::HUSKAR_LIFE_BREAK_CHARGE);
    game.wait(2);

    let huskar_after = game.hero(0);
    let linkens_cd = game.hero(1).items[usize::from(linkens_slot.0)]
        .expect("Axe holds Linken's Sphere")
        .cooldown_left;
    let charging = huskar_after
        .effects
        .iter()
        .any(|e| e.id == EffectId::HUSKAR_LIFE_BREAK_CHARGE);
    assert!(
        linkens_cd > 0 && !charging_at_cast && !charging && moved_at_cast < 5,
        "Life Break must trigger Linken's Sphere on ability cast and cancel the leap; observed linkens_cd={linkens_cd}, charging_at_cast={charging_at_cast}, charging={charging}, moved_at_cast={moved_at_cast} units"
    );
}

// S15-03 · Huskar Life Break deals no damage to Roshan (Patch 7.27b).
#[test]
fn huskar_life_break_deals_no_damage_to_roshan() {
    let mut game = Match::duel(HeroId::HUSKAR, HeroId::AXE);
    game.cheat(0, Cheat::StartGame);
    game.cheat(0, Cheat::AllVision { on: true });
    game.cheat(0, Cheat::Levels { count: 5 });
    game.learn(0, AbilityId::LIFE_BREAK);
    let dagon = game.give(0, "item_dagon");
    game.wait(2);

    let (roshan_entity, roshan_pos) = {
        let world = game.game.world();
        let entity = world
            .entities
            .iter()
            .find(|&e| world.kind.get(e) == Some(&UnitKind::Roshan))
            .expect("setup: Roshan stands on the map");
        (
            entity,
            world.transform.get(entity).expect("Roshan position").pos,
        )
    };

    // Place Huskar inside Roshan's pit so Roshan is visible and targetable, then pop Spell Block with Dagon.
    game.place(0, roshan_pos + Vec2::from_ints(120, 0));
    game.wait(2);
    let roshan_id = game
        .game
        .handle_of(0, roshan_entity)
        .expect("setup: Roshan visible to Huskar inside pit");
    game.order(
        0,
        Order::Use {
            slot: dagon,
            target: Target::Unit(roshan_id),
        },
    );
    game.wait(5);
    game.cheat(0, Cheat::Refresh);
    game.wait(1);

    let since_cast = game.game.tick();
    let hp_before = game.unit(0, roshan_id).hp;
    game.cast(0, AbilityId::LIFE_BREAK, Target::Unit(roshan_id));
    assert!(
        game.until(45, |g| g
            .unit(0, roshan_id)
            .effects
            .iter()
            .any(|e| e.id == EffectId::HUSKAR_LIFE_BREAK_SLOW)),
        "setup: Life Break must land on Roshan after Spell Block is down"
    );
    let life_break_dmg: i32 = game.events[0]
        .iter()
        .filter_map(|&(tick, ref ev)| match ev {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(AbilityId::LIFE_BREAK)),
                ..
            } if tick >= since_cast && *target == roshan_id => Some(*amount),
            _ => None,
        })
        .sum();
    let hp_after = game.unit(0, roshan_id).hp;
    assert!(
        life_break_dmg == 0 && hp_after >= hp_before,
        "Life Break must deal exact 0 damage to Roshan (Patch 7.27b); damage={life_break_dmg}, Roshan HP {hp_before}->{hp_after}"
    );
}

// S15-04 · Batrider Flaming Lasso can grab an enemy currently in Force Staff horizontal motion.
#[test]
fn batrider_flaming_lasso_grabs_enemy_during_force_staff_push() {
    let mut game = Match::duel(HeroId::BATRIDER, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 5 });
    game.learn(0, AbilityId::FLAMING_LASSO);
    let force = game.give(1, "item_force_staff");
    game.place(0, ARENA);
    game.place(1, east(380));
    // Face Axe toward Batrider (West) and Batrider toward Axe (East) so Force Staff pushes Axe
    // straight West across Batrider inside Flaming Lasso's cast range during the 0.3s cast point.
    game.order(
        1,
        Order::Move {
            target: Target::Pos(ARENA),
        },
    );
    game.order(
        0,
        Order::Move {
            target: Target::Pos(east(380)),
        },
    );
    game.wait(6);
    game.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    let axe_self = game.hero(1).id;
    game.order(
        1,
        Order::Use {
            slot: force,
            target: Target::Unit(axe_self),
        },
    );
    game.wait(1);

    let axe_target = game.target(0, 1);
    let slot = game.slot(0, AbilityId::FLAMING_LASSO);
    let rejects = game.issue(
        0,
        None,
        Order::Cast {
            slot,
            target: axe_target,
        },
    );
    game.wait(12);

    let lassoed = game
        .hero(1)
        .effects
        .iter()
        .any(|e| e.id == EffectId::FLAMING_LASSO);
    assert!(
        rejects.is_empty() && lassoed,
        "Flaming Lasso must grab an enemy hero during Force Staff forced movement; rejects={rejects:?}, lassoed={lassoed}, bat={:?}, axe={:?}, cd={}",
        game.hero(0).pos,
        game.hero(1).pos,
        game.hero(0).abilities[usize::from(slot.0)].cooldown_left
    );
}

// S15-05 · Enigma rank-4 Eidolon matches KV magic resist (60%), armor (5), HP regen (4), damage (48-54), attack point (200ms).
#[test]
fn enigma_rank_four_eidolon_matches_kv_magic_resist_armor_regen_damage_and_attack_point() {
    let mut game = Match::duel(HeroId::ENIGMA, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 7 });
    for _ in 0..4 {
        game.learn(0, AbilityId::DEMONIC_CONVERSION);
    }
    game.place(0, ARENA);
    game.place(1, east(800));
    game.cast(0, AbilityId::DEMONIC_CONVERSION, Target::Pos(east(120)));
    game.wait(2);

    let eidolon = game
        .view(0)
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Summon)
        .expect("setup: Dire Eidolon spawned");

    let mr_bp = (i64::from(eidolon.magic_resist.raw) * 10_000 / i64::from(Fixed::ONE.raw)) as i32;
    let armor_tenths = (i64::from(eidolon.armor.raw) * 10 / i64::from(Fixed::ONE.raw)) as i32;
    let regen_tenths = (i64::from(eidolon.hp_regen.raw) * 10 / i64::from(Fixed::ONE.raw)) as i32;
    let mut mismatches = Vec::new();
    if (mr_bp - 6000).abs() > 50 {
        mismatches.push(format!("magic_resist={mr_bp}bp (expected 6000bp / 60%)"));
    }
    if armor_tenths != 50 {
        mismatches.push(format!(
            "armor={}.{} (expected 5.0)",
            armor_tenths / 10,
            (armor_tenths % 10).abs()
        ));
    }
    if regen_tenths != 40 {
        mismatches.push(format!(
            "hp_regen={}.{}/s (expected 4.0/s)",
            regen_tenths / 10,
            (regen_tenths % 10).abs()
        ));
    }
    if eidolon.attack_damage_min != 48 || eidolon.attack_damage_max != 54 {
        mismatches.push(format!(
            "damage={}..={} (expected 48..=54)",
            eidolon.attack_damage_min, eidolon.attack_damage_max
        ));
    }
    if eidolon.attack_point != 200 {
        mismatches.push(format!(
            "attack_point={}ms (expected 200ms)",
            eidolon.attack_point
        ));
    }
    assert!(
        mismatches.is_empty(),
        "Rank-4 Dire Eidolon stats diverge from build-6997 KV: {}",
        mismatches.join(", ")
    );
}

// S15-06 · Enigma Eidolon still splits on its 6th attack while Enigma is dead.
#[test]
fn enigma_eidolon_splits_on_sixth_attack_while_enigma_is_dead() {
    let mut game = Match::duel(HeroId::ENIGMA, HeroId::AXE);
    game.cheat(0, Cheat::AllVision { on: true });
    // Level Enigma up so his respawn timer outlasts the 6 Eidolon attacks (~9s).
    game.cheat(0, Cheat::Levels { count: 14 });
    game.learn(0, AbilityId::DEMONIC_CONVERSION);
    game.give(1, "item_heart");
    game.give(1, "item_heart");
    game.place(0, ARENA);
    game.place(1, east(250));
    game.cast(0, AbilityId::DEMONIC_CONVERSION, Target::Pos(east(120)));
    game.wait(2);

    let eidolons: Vec<EntityId> = game
        .view(0)
        .units
        .iter()
        .filter(|u| u.team == Team::Radiant && u.kind == UnitKind::Summon)
        .map(|u| u.id)
        .collect();
    assert_eq!(eidolons.len(), 3, "setup: 3 Eidolons summoned");
    let first = eidolons[0];

    // Park the other two Eidolons away so only `first` attacks Axe.
    for &other in &eidolons[1..] {
        game.order_unit(
            0,
            other,
            Order::Move {
                target: Target::Pos(east(-1200)),
            },
        );
    }
    // Kill Enigma before the Eidolon completes 6 attacks.
    game.cheat(0, Cheat::Suicide);
    game.wait(2);
    assert!(
        game.view(0).players[0].respawn_left > 0,
        "setup: Enigma is dead"
    );

    let axe = game.target(0, 1);
    game.order_unit(0, first, Order::Attack { target: axe });
    // Wait long enough for 6 Eidolon attacks (~1.5s BAT -> 6 attacks ~270 ticks) while Enigma stays dead.
    let split_while_dead = game.until(360, |g| {
        g.view(0).players[0].respawn_left > 0
            && g.view(0)
                .units
                .iter()
                .filter(|u| u.team == Team::Radiant && u.kind == UnitKind::Summon)
                .count()
                == 4
    });
    let count = game
        .view(0)
        .units
        .iter()
        .filter(|u| u.team == Team::Radiant && u.kind == UnitKind::Summon)
        .count();
    assert!(
        split_while_dead,
        "An Eidolon must split into a 4th Eidolon on its 6th attack while Enigma is dead; observed {count} Eidolons (respawn_left={})",
        game.view(0).players[0].respawn_left
    );
}

// S15-07 · Phantom Assassin Blur renders PA visible (but untargetable) during 0.8s vanish buffer (Patch 7.42).
#[test]
fn phantom_assassin_blur_is_visible_but_untargetable_during_vanish_buffer() {
    let mut game = Match::duel(HeroId::PHANTOM_ASSASSIN, HeroId::AXE);
    game.place(0, ARENA);
    game.place(1, east(900));

    game.cast(0, AbilityId::BLUR, Target::None);
    game.wait(2);
    let pa_wire_for_dire = |g: &Match| {
        g.view(1)
            .units
            .iter()
            .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Hero)
            .cloned()
    };
    assert!(
        pa_wire_for_dire(&game).is_none(),
        "setup: PA is invisible outside the 600-unit vanish radius"
    );

    // Move PA within 300 units of Axe (inside 600-unit vanish_radius) to start the 0.8s (24-tick) vanish buffer.
    game.place(0, east(600));
    game.wait(5);
    assert!(
        game.hero(0)
            .effects
            .iter()
            .any(|e| e.id == EffectId::BLUR_ACTIVE),
        "setup: Blur is still in its 0.8s vanish buffer after 5 ticks"
    );
    let seen_during_buffer = pa_wire_for_dire(&game);
    assert!(
        seen_during_buffer.is_some(),
        "Patch 7.42 Blur must render PA visible (but untargetable) to nearby enemy heroes during the 0.8s vanish buffer; Dire WorldView hid PA completely"
    );
}

// S15-08 · Phantom Assassin Fan of Knives (Scepter) travels as a 1000-speed expanding ring, not instant hit.
#[test]
fn phantom_assassin_fan_of_knives_travels_as_expanding_ring_instead_of_instant_hit() {
    let mut game = Match::duel(HeroId::PHANTOM_ASSASSIN, HeroId::AXE);
    game.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    game.wait(1);
    game.place(0, ARENA);
    game.place(1, east(500));

    let hp_before = game.hero(1).hp;
    game.cast(0, AbilityId::FAN_OF_KNIVES, Target::None);
    // On the cast tick (distance 500, projectile_speed 1000 -> impact around tick 15), Axe must not yet be hit.
    let hp_on_cast = game.hero(1).hp;
    let debuff_on_cast = game
        .hero(1)
        .effects
        .iter()
        .any(|e| e.id == EffectId::FAN_OF_KNIVES);
    assert!(
        hp_on_cast == hp_before && !debuff_on_cast,
        "Fan of Knives has projectile_speed=1000 (15 ticks at 500 distance) and must not hit instantaneously on cast tick; hp {hp_before}->{hp_on_cast}, debuff_on_cast={debuff_on_cast}"
    );
}

// S15-09 · Queen of Pain Scepter Shadow Strike emitted Scream of Pain reflects 25% damage to QoP (Patch 7.41).
#[test]
fn queen_of_pain_scepter_shadow_strike_scream_reflects_damage_to_self() {
    let mut game = Match::duel(HeroId::QUEEN_OF_PAIN, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 7 });
    game.learn(0, AbilityId::SHADOW_STRIKE);
    for _ in 0..4 {
        game.learn(0, AbilityId::SCREAM_OF_PAIN);
    }
    game.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    game.place(0, ARENA);
    game.place(1, east(350));

    let axe = game.target(0, 1);
    game.cast(0, AbilityId::SHADOW_STRIKE, axe);
    assert!(
        game.until(30, |g| g
            .hero(1)
            .effects
            .iter()
            .any(|e| e.id == EffectId::QOP_SHADOW_STRIKE)),
        "setup: first Shadow Strike landed on Axe"
    );

    // Refresh cooldowns and re-apply Shadow Strike to trigger Scepter's emitted Scream of Pain.
    game.cheat(0, Cheat::Refresh);
    game.wait(1);
    game.clear_events();
    let qop_id = game.hero(0).id;
    let axe = game.target(0, 1);
    game.cast(0, AbilityId::SHADOW_STRIKE, axe);
    game.wait(30);

    let Target::Unit(axe_id) = game.target(0, 1) else {
        unreachable!("Axe must be visible to Queen of Pain");
    };
    let scream_on_axe: i32 = game.events[0]
        .iter()
        .filter_map(|(_, e)| match e {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(AbilityId::SCREAM_OF_PAIN)),
                ..
            } if *target == axe_id => Some(*amount),
            _ => None,
        })
        .sum();
    let reflected_to_qop: i32 = game.events[0]
        .iter()
        .filter_map(|(_, e)| match e {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(AbilityId::SCREAM_OF_PAIN)),
                ..
            } if *target == qop_id => Some(*amount),
            _ => None,
        })
        .sum();
    // L4 Scream of Pain = 300 Magical; 25% reflected = 75 raw Magical (~55-60 post-MR on QoP).
    assert!(
        scream_on_axe >= 200 && (45..=65).contains(&reflected_to_qop),
        "Scepter Shadow Strike's emitted Scream of Pain must reflect 25% damage (~55-60 post-MR) back to Queen of Pain (Patch 7.41), observed self={reflected_to_qop}, axe={scream_on_axe}"
    );
}

// S15-10 · Queen of Pain Blink enforces its 200-unit minimum blink range (min_blink_range = 200).
#[test]
fn queen_of_pain_blink_enforces_200_unit_minimum_blink_range() {
    let mut game = Match::duel(HeroId::QUEEN_OF_PAIN, HeroId::AXE);
    game.learn(0, AbilityId::QOP_BLINK);
    game.place(0, ARENA);
    game.place(1, east(1200));

    let start = game.hero(0).pos;
    game.cast(0, AbilityId::QOP_BLINK, Target::Pos(east(50)));
    game.wait(2);

    let end = game.hero(0).pos;
    let moved = dist_units(start, end);
    assert_eq!(
        moved, 200,
        "Queen of Pain Blink must project short casts (<200) out to exact min_blink_range=200 units, moved {moved} units from {start:?} to {end:?}"
    );
}

// S15-11 · Slardar Shard Slithereen Crush must not shorten an active 18s Corrosive Haze down to 5s.
#[test]
fn slardar_shard_slithereen_crush_does_not_shorten_active_corrosive_haze() {
    let mut game = Match::duel(HeroId::SLARDAR, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 5 });
    game.learn(0, AbilityId::SLITHEREEN_CRUSH);
    game.learn(0, AbilityId::CORROSIVE_HAZE);
    game.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    game.place(0, ARENA);
    game.place(1, east(150));

    let axe = game.target(0, 1);
    game.cast(0, AbilityId::CORROSIVE_HAZE, axe);
    game.wait(3);
    let ticks_before = game
        .hero(1)
        .effects
        .iter()
        .find(|e| e.id == EffectId::SLARDAR_AMPLIFY_DAMAGE)
        .and_then(|e| e.ticks_left)
        .expect("setup: 18s Corrosive Haze active on Axe");
    assert!(
        ticks_before > 450,
        "setup: full Corrosive Haze has >15s remaining, got {ticks_before} ticks"
    );

    game.cast(0, AbilityId::SLITHEREEN_CRUSH, Target::None);
    game.wait(2);
    let ticks_after = game
        .hero(1)
        .effects
        .iter()
        .find(|e| e.id == EffectId::SLARDAR_AMPLIFY_DAMAGE)
        .and_then(|e| e.ticks_left)
        .expect("Corrosive Haze still active after Shard Slithereen Crush");
    // Slithereen Crush has a 0.35s (11-tick) cast point + 2-tick wait -> exact original deadline
    // must remain intact (~524-526 ticks remaining, NOT overwritten down to 150 ticks).
    assert!(
        ticks_after >= ticks_before.saturating_sub(15),
        "Shard Slithereen Crush (5s = 150 ticks) must preserve the longer active Corrosive Haze deadline ({ticks_before} ticks remaining before crush, got {ticks_after} ticks)"
    );
}

// S15-12 · Terrorblade Dark Unity innate is disabled when Terrorblade is Broken (Patch 7.42).
#[test]
fn terrorblade_dark_unity_is_disabled_when_terrorblade_is_broken() {
    let mut game = Match::duel(HeroId::TERRORBLADE, HeroId::PHANTOM_ASSASSIN);
    game.learn(0, AbilityId::CONJURE_IMAGE);
    game.cheat(1, Cheat::ToggleUpgrade { scepter: true });
    game.place(0, ARENA);
    game.place(1, east(250));

    game.cast(0, AbilityId::CONJURE_IMAGE, Target::None);
    game.wait(3);
    let illusion_has_dark_unity = |g: &Match| {
        g.view(0)
            .units
            .iter()
            .find(|u| u.team == Team::Radiant && u.id != g.hero(0).id && u.kind == UnitKind::Hero)
            .expect("setup: Conjure Image illusion alive")
            .effects
            .iter()
            .any(|e| e.id == EffectId::DARK_UNITY)
    };
    assert!(
        illusion_has_dark_unity(&game),
        "setup: Conjure Image receives Dark Unity aura near Terrorblade"
    );

    // Apply Break to Terrorblade via PA's Fan of Knives (3s Break).
    game.cast(1, AbilityId::FAN_OF_KNIVES, Target::None);
    game.wait(25);
    assert!(
        game.hero(0)
            .effects
            .iter()
            .any(|e| e.id == EffectId::FAN_OF_KNIVES)
            && (game.hero(0).statuses.bits & bota_proto::StatusFlags::BROKEN) != 0,
        "setup: Terrorblade is Broken (StatusFlags::BROKEN) by Fan of Knives"
    );
    assert!(
        !illusion_has_dark_unity(&game),
        "Patch 7.42 Dark Unity (IsBreakable=1) must be disabled while Terrorblade is Broken, but illusion still holds EffectId::DARK_UNITY"
    );
}

// S15-13 · Terrorblade Reflection and Sunder affect Lone Druid's Spirit Bear (Patch 7.40).
#[test]
fn terrorblade_reflection_and_sunder_affect_lone_druids_spirit_bear() {
    let mut game = Match::duel(HeroId::TERRORBLADE, HeroId::LONE_DRUID);
    game.cheat(0, Cheat::Levels { count: 5 });
    game.learn(0, AbilityId::REFLECTION);
    game.learn(0, AbilityId::SUNDER);
    game.cheat(0, Cheat::AllVision { on: true });
    game.cheat(1, Cheat::Levels { count: 1 });
    game.cheat(1, Cheat::Refresh);
    game.place(0, ARENA);
    game.place(1, east(150));

    let summon_slot = game.slot(1, AbilityId::SPIRIT_BEAR);
    game.order(
        1,
        Order::Cast {
            slot: summon_slot,
            target: Target::None,
        },
    );
    game.wait(30);
    let bear_id = game
        .view(0)
        .units
        .iter()
        .find(|u| {
            u.team == Team::Dire && u.id != game.target_id(0, 1) && u.kind == UnitKind::CreepHero
        })
        .unwrap_or_else(|| {
            panic!(
                "setup: Spirit Bear visible to Terrorblade; dire units={:?}",
                game.view(0)
                    .units
                    .iter()
                    .filter(|u| u.team == Team::Dire)
                    .map(|u| (u.id, u.kind))
                    .collect::<Vec<_>>()
            )
        })
        .id;
    let bear_pos = game.unit(0, bear_id).pos;
    // Move Lone Druid far away so Reflection covers only the Spirit Bear.
    game.place(1, east(1500));
    game.wait(1);

    game.cast(0, AbilityId::REFLECTION, Target::Pos(bear_pos));
    game.wait(5);
    let bear_reflected = game
        .unit(0, bear_id)
        .effects
        .iter()
        .any(|e| e.id == EffectId::REFLECTION_SLOW);

    // Also test Sunder targeting Spirit Bear while Terrorblade is at 20% HP.
    game.cheat(
        0,
        Cheat::SetPools {
            health: 20,
            mana: 100,
        },
    );
    let sunder_slot = game.slot(0, AbilityId::SUNDER);
    let sunder_rejects = game.issue(
        0,
        None,
        Order::Cast {
            slot: sunder_slot,
            target: Target::Unit(bear_id),
        },
    );
    game.wait(20);
    let tb_hp_pct = game.hero(0).hp * 100 / game.hero(0).max_hp;

    assert!(
        bear_reflected && sunder_rejects.is_empty() && tb_hp_pct > 50,
        "Patch 7.40 requires Terrorblade's Reflection and Sunder to affect Spirit Bear as a hero; bear_reflected={bear_reflected}, sunder_rejects={sunder_rejects:?}, tb_hp_pct={tb_hp_pct}%"
    );
}

// S15-14 · Treant Protector Eyes in the Forest awards 50 gold bounty when destroyed (Patch 7.40c).
#[test]
fn treant_eyes_in_the_forest_awards_50_gold_bounty_when_destroyed() {
    let mut game = Match::duel(HeroId::TREANT, HeroId::AXE);
    game.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    game.give(1, "item_gem");
    game.give(1, "item_moon_shard");

    let tree_pos = *game
        .game
        .world()
        .trees
        .spots()
        .iter()
        .min_by_key(|pos| pos.distance_squared(ARENA))
        .expect("setup: tree near arena");
    game.place(0, tree_pos + Vec2::from_ints(120, 0));
    game.place(1, tree_pos + Vec2::from_ints(120, 120));
    game.wait(2);

    game.cast(0, AbilityId::EYES_IN_THE_FOREST, Target::Pos(tree_pos));
    game.wait(3);

    let eye = game
        .view(1)
        .units
        .iter()
        .find(|u| {
            u.team == Team::Radiant
                && matches!(
                    u.kind,
                    UnitKind::Ward | UnitKind::WardCombat | UnitKind::Summon
                )
        })
        .unwrap_or_else(|| {
            panic!(
                "setup: Dire sees enchanted tree Eye with Gem of True Sight; radiant units in dire view={:?}, radiant view={:?}",
                game.view(1)
                    .units
                    .iter()
                    .filter(|u| u.team == Team::Radiant)
                    .map(|u| (u.id, u.kind, u.pos))
                    .collect::<Vec<_>>(),
                game.view(0)
                    .units
                    .iter()
                    .filter(|u| u.team == Team::Radiant)
                    .map(|u| (u.id, u.kind, u.pos))
                    .collect::<Vec<_>>()
            )
        })
        .id;

    game.order(
        1,
        Order::Attack {
            target: Target::Unit(eye),
        },
    );
    let mut kill_gold_delta = None;
    for _ in 0..180 {
        let gold_tick_before = game.view(1).players[1].gold.expect("own gold");
        game.wait(1);
        if game.view(1).unit(eye).is_none() {
            let gold_tick_after = game.view(1).players[1].gold.expect("own gold");
            kill_gold_delta = Some(gold_tick_after - gold_tick_before);
            break;
        }
    }
    assert!(
        game.view(1).unit(eye).is_none(),
        "setup: Axe destroyed the Eyes in the Forest ward"
    );
    // Exact 50g bounty on the kill tick (pre-horn = 0 passive gold).
    let gained = kill_gold_delta.expect("Eyes in the Forest kill tick observed");
    assert_eq!(
        gained, 50,
        "Destroying Eyes in the Forest must award exact 50 gold bounty (KV BountyGoldMin/Max=50, Patch 7.40c); Axe gained {gained}g on kill tick"
    );
}

// S15-15 · item_vile_phial Toxic Tincture scales heal_reduce by illusion ItemPotency (apply_effectiveness=1, Patch 7.42).
#[test]
fn vile_phial_toxic_tincture_scales_heal_reduction_by_illusion_item_potency() {
    let mut game = Match::with_neutral_artifact(
        &[
            (Team::Radiant, HeroId::TERRORBLADE),
            (Team::Dire, HeroId::AXE),
        ],
        0,
        3,
        "item_vile_phial",
    );
    game.learn(0, AbilityId::CONJURE_IMAGE);
    game.give(0, "item_moon_shard");
    // Give Axe Mekansm (KV heal_amount = 250) and wound Axe so heal reduction is directly measurable.
    let mek = game.give(1, "item_mekansm");
    game.give(1, "item_heart");
    game.place(0, ARENA);
    game.place(1, east(150));

    game.cast(0, AbilityId::CONJURE_IMAGE, Target::None);
    game.wait(2);
    let illusion = game
        .view(0)
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.id != game.hero(0).id && u.kind == UnitKind::Hero)
        .expect("setup: Conjure Image illusion alive")
        .id;
    // Move real Terrorblade far away so ONLY the 20%-potency illusion lands all 4 hits.
    game.place(0, east(-1500));
    game.wait(1);

    let axe_target = game.target(0, 1);
    game.order_unit(0, illusion, Order::Attack { target: axe_target });
    assert!(
        game.until(210, |g| g
            .hero(1)
            .effects
            .iter()
            .any(|e| e.id == EffectId::VILE_PHIAL_POISON)),
        "setup: Conjure Image illusion triggered Toxic Tincture after 4 hits"
    );

    // Stop the illusion from attacking and measure Axe's Mekansm heal under Toxic Tincture via EventKind::Healed.
    game.order_unit(
        0,
        illusion,
        Order::Move {
            target: Target::Pos(east(-1500)),
        },
    );
    game.cheat(
        1,
        Cheat::SetPools {
            health: 40,
            mana: 100,
        },
    );
    game.wait(1);
    game.clear_events();
    let axe_id = game.hero(1).id;
    game.order(
        1,
        Order::Use {
            slot: mek,
            target: Target::None,
        },
    );
    game.wait(1);
    let healed: i32 = game.events[1]
        .iter()
        .filter_map(|(_, e)| match e {
            EventKind::Healed { target, amount, .. } if *target == axe_id => Some(*amount),
            _ => None,
        })
        .sum();
    // Mekansm heals 250 base; with 7% reduction (35% * 20% illusion potency) -> floor(250 * 0.93) = 232 HP; with unscaled 35% -> 162 HP.
    assert_eq!(
        healed, 232,
        "Vile Phial heal_reduce (apply_effectiveness=1) on a 20%-potency illusion must reduce 250 Mekansm heal by 7% to exact 232 HP, not 35% (162 HP); observed EventKind::Healed sum={healed} HP"
    );
}

// S15-16 · Forest Troll High Priest Heal Amplification Aura amplifies outgoing heals (SOURCE), not passive HP regen.
#[test]
fn forest_troll_high_priest_heal_amp_aura_amplifies_outgoing_heals_not_passive_hp_regen() {
    let mut game = Match::new(&[
        (Team::Radiant, HeroId::CHEN),
        (Team::Radiant, HeroId::AXE),
        (Team::Dire, HeroId::SVEN),
    ]);
    game.cheat(0, Cheat::Levels { count: 5 });
    game.learn(0, AbilityId::HAND_OF_GOD);
    let helm = game.give(0, "item_helm_of_the_dominator");
    // Place allied Axe 3000 units away (far outside the 1200-unit Priest aura radius).
    game.place(1, Vec2::from_ints(11_000, 5000));
    game.place(2, Vec2::from_ints(12_000, 9000));

    let (priest_entity, priest_pos) = game.spawn_camp_neutral(NeutralKind::ForestTrollHighPriest);
    // Keep Chen outside Priest's aura first to record Chen's baseline HP regen.
    game.place(0, priest_pos + Vec2::from_ints(1800, 0));
    game.wait(20);
    let regen_without_aura = game.hero(0).hp_regen;

    // Move Chen next to Hill Troll Priest and dominate it so Chen wears Heal Amplification Aura.
    game.place(0, priest_pos + Vec2::from_ints(120, 0));
    game.wait(2);
    let priest_id = game
        .game
        .handle_of(0, priest_entity)
        .expect("setup: nearby Hill Troll Priest visible to Chen");
    game.order(
        0,
        Order::Use {
            slot: helm,
            target: Target::Unit(priest_id),
        },
    );
    assert!(
        game.until(45, |g| g
            .view(0)
            .unit(priest_id)
            .is_some_and(|u| u.team == Team::Radiant)),
        "setup: Chen dominated Hill Troll Priest"
    );
    game.wait(20);
    let regen_with_aura = game.hero(0).hp_regen;

    // Wound distant Axe (well outside 1200 aura radius) and cast Chen's global Hand of God (rank 1 = 200 instant heal).
    game.cheat(
        1,
        Cheat::SetPools {
            health: 20,
            mana: 100,
        },
    );
    game.wait(1);
    game.clear_events();
    let axe_id = game.hero(1).id;
    game.cast(0, AbilityId::HAND_OF_GOD, Target::None);
    game.wait(3);

    let healed: i32 = game.events[1]
        .iter()
        .filter_map(|(_, e)| match e {
            EventKind::Healed { target, amount, .. } if *target == axe_id => Some(*amount),
            _ => None,
        })
        .sum();
    // MODIFIER_PROPERTY_HEAL_AMPLIFY_PERCENTAGE_SOURCE (+15%):
    // 1) Outgoing Hand of God (200 base) onto distant Axe must be amplified to 230 (+15%).
    // 2) Chen's own passive hp_regen must NOT be amplified by +15%.
    assert_eq!(
        healed, 230,
        "Heal Amplification Aura is outgoing heal amp (SOURCE +15%): distant Hand of God (200 base) must heal exact 230 HP, got {healed}"
    );
    assert_eq!(
        regen_with_aura, regen_without_aura,
        "Heal Amplification Aura must not amplify Chen's own passive hp_regen ({regen_without_aura:?} -> {regen_with_aura:?})"
    );
}

// S15-17 · Stormcrafter Bottled Lightning emits ItemProc { item: STORMCRAFTER }, not RATTLECAGE.
#[test]
fn stormcrafter_bottled_lightning_emits_stormcrafter_item_proc_not_rattlecage() {
    let mut game = Match::with_neutral_artifact(
        &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SVEN)],
        0,
        3,
        "item_stormcrafter",
    );
    game.place(0, ARENA);
    game.place(1, east(300));
    game.clear_events();

    assert!(
        game.until(210, |g| g.events[0]
            .iter()
            .any(|(_, e)| matches!(e, EventKind::ItemProc { .. }))),
        "setup: Stormcrafter zapped nearby Sven and emitted an ItemProc event"
    );

    let stormcrafter = item_by_key("item_stormcrafter").expect("Stormcrafter id");
    let proc_items: Vec<ItemId> = game.events[0]
        .iter()
        .filter_map(|(_, e)| match e {
            EventKind::ItemProc { item, .. } => Some(*item),
            _ => None,
        })
        .collect();
    assert!(
        proc_items.contains(&stormcrafter),
        "Stormcrafter's zap must emit EventKind::ItemProc with item={stormcrafter:?}, got {proc_items:?}"
    );
}

// S15-18 · Live vs Replay: Terrorblade public Conjure Image illusions must not be disguised in live Handles.
#[test]
fn live_and_replay_match_for_terrorblade_public_conjure_image_illusions() {
    let mut game = Match::start(
        &[
            (Team::Radiant, HeroId::TERRORBLADE),
            (Team::Dire, HeroId::AXE),
        ],
        true,
        0,
    );
    game.learn(0, AbilityId::CONJURE_IMAGE);
    game.place(0, ARENA);
    game.place(1, east(300));

    game.cast(0, AbilityId::CONJURE_IMAGE, Target::None);
    game.wait(3);

    // Clear prior events and trigger a LevelUp on Terrorblade while Conjure Image stands in Dire vision.
    let level_tick_start = game.game.tick();
    game.cheat(0, Cheat::Levels { count: 1 });
    game.wait(2);

    let live_level_ups: usize = game.events[1]
        .iter()
        .filter(|(tick, e)| *tick >= level_tick_start && matches!(e, EventKind::LevelUp { .. }))
        .count();

    let (_, replay_events) = game.project_replay(Team::Dire);
    let replay_level_ups: usize = replay_events
        .iter()
        .filter(|(tick, e)| *tick >= level_tick_start && matches!(e, EventKind::LevelUp { .. }))
        .count();

    assert_eq!(
        live_level_ups, 1,
        "Live Dire view must receive exactly 1 real-hero LevelUp for Terrorblade with public Conjure Image illusions; live={live_level_ups}"
    );
    assert_eq!(
        live_level_ups, replay_level_ups,
        "Live and replay Dire views must agree on LevelUp events for public Conjure Image illusions (no disguise duplication); live={live_level_ups}, replay={replay_level_ups}"
    );
}

// S15-19 · Live vs Replay: CasterSide Homing Missile mark stays visible to Radiant in replay after Gyrocopter dies.
#[test]
fn live_and_replay_retain_caster_side_homing_missile_mark_after_gyrocopter_dies() {
    let mut game = Match::start(
        &[
            (Team::Radiant, HeroId::GYROCOPTER),
            (Team::Dire, HeroId::AXE),
        ],
        true,
        0,
    );
    game.learn(0, AbilityId::HOMING_MISSILE);
    game.place(0, ARENA);
    game.place(1, east(900));

    let axe = game.target(0, 1);
    game.cast(0, AbilityId::HOMING_MISSILE, axe);
    game.wait(3);

    // Kill Gyrocopter while Homing Missile is still arming/chasing Axe.
    game.cheat(0, Cheat::Suicide);
    // Keep Radiant vision on Axe via an Observer Ward planted earlier? Place a ward first?
    // Wait: Gyrocopter's Homing Missile itself provides flying vision around Axe/missile, so Axe stays visible to Radiant.
    game.wait(2);
    let check_tick = game.view(0).tick;
    let live_mark = game
        .view(0)
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::Hero)
        .expect("setup: Axe visible to Radiant via Homing Missile")
        .effects
        .iter()
        .find(|e| e.id == EffectId::HOMING_MISSILE)
        .copied();
    let live_mark = live_mark.expect(
        "setup: live Radiant still sees CasterSide HOMING_MISSILE mark on Axe after Gyrocopter died",
    );
    assert_eq!(
        live_mark.caster, None,
        "live HOMING_MISSILE mark after Gyrocopter death must clear dangling caster EntityId"
    );

    let (replay_views, _) = game.project_replay(Team::Radiant);
    let replay_view = replay_views
        .iter()
        .find(|v| v.tick == check_tick)
        .expect("setup: replay snapshot at check_tick");
    let replay_mark = replay_view
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::Hero)
        .expect("setup: Axe visible in Radiant replay")
        .effects
        .iter()
        .find(|e| e.id == EffectId::HOMING_MISSILE)
        .copied();
    let replay_mark = replay_mark.expect(
        "TeamProjector must retain CasterSide EffectId::HOMING_MISSILE after caster Gyrocopter dies",
    );
    assert_eq!(
        replay_mark.caster, None,
        "replay HOMING_MISSILE mark after Gyrocopter death must have caster: None (no dangling dead EntityId)"
    );
}

// S15-20 · Aeon Disk partial threshold clamp (> 0 damage dealt) still grants physical attack lifesteal (Patch 7.41).
#[test]
fn aeon_disk_partial_clamp_still_grants_attack_lifesteal_on_dealt_damage() {
    let mut game = Match::duel(HeroId::SVEN, HeroId::AXE);
    game.give(0, "item_satanic");
    game.give(0, "item_rapier");
    game.give(0, "item_rapier");
    game.give(1, "item_aeon_disk");
    // Wait past Aeon Disk's 6s initial cooldown on acquisition.
    game.wait(7 * rules::TICKS_PER_SECOND);
    game.place(0, ARENA);
    game.place(1, east(120));

    // Wound Sven to 50% HP so lifesteal is observable, while Axe is at 100% HP (> 70% threshold).
    game.cheat(
        0,
        Cheat::SetPools {
            health: 50,
            mana: 100,
        },
    );
    game.wait(1);
    let sven_hp_before = game.hero(0).hp;
    let axe_hp_before = game.hero(1).hp;

    let axe_target = game.target(0, 1);
    game.clear_events();
    game.order(0, Order::Attack { target: axe_target });
    assert!(
        game.until(45, |g| g
            .hero(1)
            .effects
            .iter()
            .any(|e| e.id == EffectId::AEON_DISK_BUFF)),
        "setup: Sven's heavy attack triggered Axe's Aeon Disk"
    );
    let axe_hp_after = game.hero(1).hp;
    let damage_dealt = axe_hp_before - axe_hp_after;
    assert!(
        damage_dealt >= 150,
        "setup: triggering attack dealt significant clamped damage ({damage_dealt} HP) bringing Axe from 100% to 70%"
    );
    let sven_hp_after = game.hero(0).hp;
    let sven_gained = sven_hp_after - sven_hp_before;
    // Satanic passive gives 25% lifesteal on the clamped damage actually dealt to Axe, plus minor passive regen during the swing.
    let expected_lifesteal = damage_dealt * 25 / 100;
    assert!(
        (expected_lifesteal..=expected_lifesteal + 10).contains(&sven_gained),
        "Aeon Disk partial clamp dealt {damage_dealt} real HP damage and must grant exact 25% Satanic lifesteal ({expected_lifesteal} HP + minor regen); Sven HP changed {sven_hp_before} -> {sven_hp_after} (delta {sven_gained})"
    );
}
