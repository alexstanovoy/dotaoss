//! Migrated end-to-end tests for base exit blockers, same-tick glyph/queue limits,
//! Twin Gate warps & fog isolation, uphill/evasion misses & replay/spectator parity,
//! and Dota cheat commands & replay recording.

use std::cell::RefCell;

use bota_client_core::{CommandContext, IssuedOrder, Plain, is_chat_command, parse_command};
use bota_core::{DOTA_ID, DOTA_TWIN_GATES, map_of, rules, segment_distance_squared};
use bota_proto::{
    AbilityId, Cheat, DamageKind, EffectId, EntityId, EventKind, Fixed, HeroId, ItemId, MapId,
    ModifierSpec, Order, RejectReason, ReplayRecord, ServerMsg, SlotId, StatusFlags, Target, Team,
    UnitKind, UnitView, Vec2, WorldView,
};
use bota_testkit::{SeatHandle, SeatSpec, TestServer, ms, secs};

// ============================================================================
// Base exit blockers (migrated from world_mechanics/base_blockers.rs)
// ============================================================================

const BASE_GATES: [(Vec2, bool, Team); 4] = [
    (Vec2::from_ints(1523, 6287), false, Team::Radiant),
    (Vec2::from_ints(16576, 11648), false, Team::Dire),
    (Vec2::from_ints(5771, 1741), true, Team::Radiant),
    (Vec2::from_ints(12160, 16512), true, Team::Dire),
];

fn assert_outside_enemy_field(centre: Vec2, vertical: bool, previous: Vec2, next: Vec2) {
    for index in -7..=7 {
        let offset = if vertical {
            Vec2::from_ints(0, index * 25)
        } else {
            Vec2::from_ints(index * 25, 0)
        };
        assert!(
            segment_distance_squared(centre + offset, previous, next)
                >= rules::units(rules::HERO_COLLISION + 24).squared_raw(),
            "enemy crossed field {centre:?}: {previous:?} -> {next:?}"
        );
    }
}

#[test]
fn real_seats_walk_allied_base_exits_and_never_walk_through_enemy_fields() {
    let (mut s, [rad, dire]) = TestServer::builder()
        .no_creeps()
        .immortal_structures(true)
        .immortal_heroes(true)
        .day()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    s.start_game();

    let map = map_of(DOTA_ID);
    let rad_home = bota_core::fountain_landing_aim(map, Team::Radiant);
    let dire_home = bota_core::fountain_landing_aim(map, Team::Dire);

    for (centre, vertical, owner) in BASE_GATES {
        let across = if vertical {
            Vec2::from_ints(70, 0)
        } else {
            Vec2::from_ints(0, 70)
        };
        let (start, finish) = (centre - across, centre + across);

        for (seat, team) in [(rad, Team::Radiant), (dire, Team::Dire)] {
            s.hero(rad).at(rad_home);
            s.hero(dire).at(dire_home);
            s.hero(seat).at(start);
            assert!(
                s.view(seat).pos.within(start, rules::units(2)),
                "teleport did not land at {start:?}: {:?}",
                s.view(seat).pos
            );

            let prev = RefCell::new(s.view(seat).pos);
            let reached = RefCell::new(false);
            s.hero(seat).move_to(finish);
            let _ = s.wait_until_opt(secs(6.0), |s| {
                let at = s.view(seat).pos;
                if team != owner {
                    assert_outside_enemy_field(centre, vertical, *prev.borrow(), at);
                }
                *prev.borrow_mut() = at;
                if at.within(finish, rules::units(10)) {
                    *reached.borrow_mut() = true;
                }
                team == owner && *reached.borrow()
            });

            if team == owner {
                assert!(
                    *reached.borrow(),
                    "allied {team:?} never walked through {centre:?}"
                );
            }
        }
    }
}

// ============================================================================
// Same-tick glyph cooldown & order queue capacity (world_mechanics/orders_and_glyph.rs)
// ============================================================================

#[test]
fn a_second_glyph_in_one_tick_is_refused_against_the_first_glyphs_cooldown() {
    // Dota 7.42+: 2 charges with a 6 minute replenish time and a 7s cooldown between uses.
    let (mut s, [rad]) = TestServer::builder()
        .map(MapId(1))
        .no_creeps()
        .rule(|r| r.pregame_ticks = 0)
        .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND)])
        .build();

    // Advance until Radiant legitimately holds 2 Glyph charges (first at 3:00, second at 9:00).
    s.wait_until(secs(550.0), "Radiant accumulates 2 Glyph charges", |s| {
        s.view_of(rad)
            .glyphs
            .iter()
            .any(|g| g.team == Team::Radiant && g.charges == Some(2))
    });

    // Request Glyph twice in the exact same frame: first spends 1 charge and starts the 7s lock,
    // second is refused with OnCooldown.
    let rejected = s.step_seat_orders_raw(&[
        (rad, IssuedOrder::hero(Order::Glyph)),
        (rad, IssuedOrder::hero(Order::Glyph)),
    ]);
    assert_eq!(rejected[0], vec![RejectReason::OnCooldown]);

    let glyph = s
        .view_of(rad)
        .glyphs
        .iter()
        .find(|g| g.team == Team::Radiant)
        .copied()
        .expect("Radiant glyph view");
    assert_eq!(
        glyph.charges,
        Some(1),
        "first Glyph spent 1 charge, second spent none"
    );

    // Still locked just before 7 seconds, usable right after 7 seconds.
    s.advance(secs(6.5));
    let too_early = s.step_seat_orders_raw(&[(rad, IssuedOrder::hero(Order::Glyph))]);
    assert_eq!(
        too_early[0],
        vec![RejectReason::OnCooldown],
        "7s cooldown between Glyph uses still active at 6.5s"
    );

    s.advance(secs(0.6));
    let second_use = s.step_seat_orders_raw(&[(rad, IssuedOrder::hero(Order::Glyph))]);
    assert!(
        second_use[0].is_empty(),
        "second Glyph charge accepted once 7s cooldown elapses: {second_use:?}"
    );
    let glyph_after = s
        .view_of(rad)
        .glyphs
        .iter()
        .find(|g| g.team == Team::Radiant)
        .copied()
        .expect("Radiant glyph view");
    assert_eq!(glyph_after.charges, Some(0));
}

#[test]
fn same_tick_queued_orders_fill_the_remaining_space_then_report_queue_full() {
    let (mut s, [rad]) = TestServer::builder()
        .map(MapId(1))
        .no_creeps()
        .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND)])
        .build();

    // Start an ongoing action so queued moves remain buffered.
    s.step_seat_orders(&[(
        rad,
        IssuedOrder::hero(Order::Attack {
            target: Target::None,
        }),
    )]);

    let queued_move = IssuedOrder {
        queue: true,
        ..IssuedOrder::hero(Order::Move {
            target: Target::Pos(Vec2::from_ints(8000, 8000)),
        })
    };
    let mut remaining = rules::MAX_QUEUED_ORDERS - 1;
    while remaining > 0 {
        let count = remaining.min(rules::MAX_ORDERS_PER_TICK);
        let batch: Vec<_> = (0..count).map(|_| (rad, queued_move)).collect();
        s.step_seat_orders(&batch);
        remaining -= count;
    }

    // Two queued moves in one frame: the first takes the final slot, the second overflows.
    let rejected = s.step_seat_orders_raw(&[(rad, queued_move), (rad, queued_move)]);
    assert_eq!(rejected[0], vec![RejectReason::QueueFull]);
    assert_eq!(s.view(rad).queue.len(), rules::MAX_QUEUED_ORDERS);
}

// ============================================================================
// Twin Gates E2E & fog isolation (migrated from world_mechanics/twin_gates.rs)
// ============================================================================

fn twin_gate_index(unit: &UnitView) -> Option<usize> {
    (unit.kind == UnitKind::TwinGate)
        .then(|| DOTA_TWIN_GATES.iter().position(|gate| gate.at == unit.pos))
        .flatten()
}

fn gate_glows(unit: &UnitView) -> bool {
    unit.effects
        .iter()
        .any(|effect| effect.id == EffectId::TWIN_GATE_ACTIVE)
}

#[test]
fn a_hero_warps_from_the_south_east_gate_to_the_north_west_exit_in_four_seconds() {
    let (mut s, [rad]) = TestServer::builder()
        .no_creeps()
        .immortal_heroes(true)
        .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND)])
        .build();

    let from = 1usize;
    let to = 0usize;
    let before = DOTA_TWIN_GATES[from].at + Vec2::from_ints(0, -170);
    s.hero(rad).at(before);

    let gate_id = s
        .view_of(rad)
        .units
        .iter()
        .find(|u| twin_gate_index(u) == Some(from))
        .expect("south-east Twin Gate visible")
        .id;

    let mark = s.checkpoint();
    s.hero(rad).order(Order::Attack {
        target: Target::Unit(gate_id),
    });
    s.wait_for_status(rad, StatusFlags::CHANNELLING, secs(2.0));
    let began_at = s.game_time();

    let glowed = RefCell::new([false; 2]);
    let channels = RefCell::new(Vec::new());
    s.wait_until(secs(5.5), "Twin Gate warp completes", |s| {
        let hero = s.view(rad);
        if hero.has_status(StatusFlags::CHANNELLING) {
            channels.borrow_mut().push(hero.channel.map(|c| c.ability));
            for unit in &s.view_of(rad).units {
                if let Some(idx) = twin_gate_index(unit) {
                    glowed.borrow_mut()[idx] |= gate_glows(unit);
                }
            }
            false
        } else {
            true
        }
    });
    let elapsed = s.game_time() - began_at;
    let glowed = glowed.into_inner();
    let channels = channels.into_inner();

    assert!(
        (secs(3.9)..=secs(4.15)).contains(&elapsed),
        "Twin Gate channel must last ~4.0s, got {elapsed:?}"
    );
    assert_eq!(
        s.view(rad).pos,
        DOTA_TWIN_GATES[to].exit,
        "hero lands on north-western gate's exit"
    );
    assert_eq!(
        glowed,
        [false, true],
        "own gate glows during channel; far unseen gate does not"
    );
    assert!(
        !channels.is_empty()
            && channels
                .iter()
                .all(|ab| *ab == Some(AbilityId::TWIN_GATE_WARP)),
        "channel reports TWIN_GATE_WARP throughout: {channels:?}"
    );
    let warps: Vec<_> = s
        .events_for(rad)
        .since(mark)
        .all()
        .filter(|e| matches!(e.kind, EventKind::GateWarped { .. }))
        .collect();
    assert_eq!(warps.len(), 1, "told of warp once: {warps:?}");
}

#[test]
fn a_dire_hero_warps_north_west_to_south_east_and_radiant_at_its_fountain_learns_nothing() {
    let (mut s, [rad, dire]) = TestServer::builder()
        .no_creeps()
        .immortal_heroes(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();

    let from = 0usize;
    let to = 1usize;
    let before = DOTA_TWIN_GATES[from].at + Vec2::from_ints(0, -170);
    s.hero(dire).at(before);

    let gate_id = s
        .view_of(dire)
        .units
        .iter()
        .find(|u| twin_gate_index(u) == Some(from))
        .expect("north-west Twin Gate visible to Dire")
        .id;

    let mark = s.checkpoint();
    s.hero(dire).order(Order::Attack {
        target: Target::Unit(gate_id),
    });
    s.wait_for_status(dire, StatusFlags::CHANNELLING, secs(2.0));

    let rad_saw_glow = RefCell::new(false);
    s.wait_until(secs(5.5), "Dire finishes Twin Gate warp", |s| {
        if s.view_of(rad)
            .units
            .iter()
            .any(|u| u.kind == UnitKind::TwinGate && gate_glows(u))
        {
            *rad_saw_glow.borrow_mut() = true;
        }
        !s.view(dire).has_status(StatusFlags::CHANNELLING)
    });

    assert_eq!(s.view(dire).pos, DOTA_TWIN_GATES[to].exit);
    assert!(
        !*rad_saw_glow.borrow(),
        "no Twin Gate glowed in Radiant's fogged view"
    );
    let rad_warps = s
        .events_for(rad)
        .since(mark)
        .all()
        .filter(|e| matches!(e.kind, EventKind::GateWarped { .. }))
        .count();
    assert_eq!(rad_warps, 0, "Radiant learned nothing of the fogged warp");
}

// ============================================================================
// Uphill / Evasion misses, on-hit suppression, spectator & replay parity
// (migrated from world_mechanics/misses.rs)
// ============================================================================

const RIVER: Vec2 = Vec2::from_ints(8814, 9200);
const BANK: Vec2 = Vec2::from_ints(9214, 9470);
const RIVER_TOO: Vec2 = Vec2::from_ints(9014, 9400);
const MISS_BLOWS: usize = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Blow {
    Landed,
    Missed,
}

struct MissOutcome {
    attacker_blows: Vec<Blow>,
    target_blows: Vec<Blow>,
    miss_only_hp_drops: usize,
    spectator_misses: usize,
    replay_misses: usize,
}

fn blows_for(events: &[EventKind], source: EntityId, target: EntityId) -> Vec<Blow> {
    events
        .iter()
        .filter_map(|event| match event {
            EventKind::Damaged {
                source: Some(by),
                target: at,
                ..
            } if *by == source && *at == target => Some(Blow::Landed),
            EventKind::Missed {
                source: Some(by),
                target: at,
            } if *by == source && *at == target => Some(Blow::Missed),
            _ => None,
        })
        .collect()
}

fn play_miss_scene(attacker_at: Vec2, target_at: Vec2, target_items: &[ItemId]) -> MissOutcome {
    let mut target_spec = SeatSpec::dire(HeroId::SHADOW_FIEND).at(target_at);
    for &item in target_items {
        target_spec = target_spec.item(item);
    }
    let (mut s, [rad, dire]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .with_spectator()
        .with_replay_parity()
        .seed(5)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(attacker_at),
            target_spec,
        ])
        .build();

    s.hero(rad).invulnerable(true);
    let weak = ModifierSpec {
        physical_damage: ModifierSpec::MIN_SCALE,
        ..ModifierSpec::NOMINAL
    };
    s.hero(rad).cheat(Cheat::ApplyModifier {
        target: Target::None,
        spec: weak,
        ticks: bota_proto::MAX_MODIFIER_TICKS,
    });

    let rad_me = s.entity_of(rad, rad).expect("rad self");
    let rad_foe = s.entity_of(rad, dire).expect("dire in rad view");
    let dire_me = s.entity_of(dire, dire).expect("dire self");
    let dire_foe = s.entity_of(dire, rad).expect("rad in dire view");

    let attacker_blows = RefCell::new(Vec::new());
    let target_blows = RefCell::new(Vec::new());
    let miss_only_hp_drops = RefCell::new(0usize);
    let spectator_misses = RefCell::new(0usize);
    let last_target_hp = RefCell::new(s.view(dire).hp);
    let last_rad_seq = RefCell::new(s.checkpoint());
    let last_dire_seq = RefCell::new(s.checkpoint());

    s.hero(rad).attack(dire);
    s.wait_until(secs(60.0), "40 attack blows resolve", |s| {
        let cur_hp = s.view(dire).hp;
        let prev_hp = *last_target_hp.borrow();

        let rad_ev: Vec<_> = s
            .events_for(rad)
            .since(*last_rad_seq.borrow())
            .all()
            .map(|e| e.kind.clone())
            .collect();
        *last_rad_seq.borrow_mut() = s.checkpoint();
        let rad_step = blows_for(&rad_ev, rad_me, rad_foe);
        if !rad_step.is_empty() && rad_step.iter().all(|b| *b == Blow::Missed) && cur_hp < prev_hp {
            *miss_only_hp_drops.borrow_mut() += 1;
        }
        attacker_blows.borrow_mut().extend(rad_step);

        let dire_ev: Vec<_> = s
            .events_for(dire)
            .since(*last_dire_seq.borrow())
            .all()
            .map(|e| e.kind.clone())
            .collect();
        *last_dire_seq.borrow_mut() = s.checkpoint();
        target_blows
            .borrow_mut()
            .extend(blows_for(&dire_ev, dire_foe, dire_me));

        let spec_heroes: Vec<EntityId> = s
            .full_view()
            .units
            .iter()
            .filter(|u| u.kind == UnitKind::Hero)
            .map(|u| u.id)
            .collect();
        let spec_step_misses = s
            .spectator()
            .recent_events()
            .iter()
            .filter(|e| {
                matches!(
                    e.kind,
                    EventKind::Missed {
                        source: Some(_),
                        target
                    } if spec_heroes.contains(&target)
                )
            })
            .count();
        *spectator_misses.borrow_mut() += spec_step_misses;

        *last_target_hp.borrow_mut() = cur_hp;
        attacker_blows.borrow().len() >= MISS_BLOWS && target_blows.borrow().len() >= MISS_BLOWS
    });

    let mut att = attacker_blows.into_inner();
    let mut tgt = target_blows.into_inner();
    att.truncate(MISS_BLOWS);
    tgt.truncate(MISS_BLOWS);

    let mut replay_heroes = Vec::new();
    let mut replay_misses = 0usize;
    for record in s.replay_records() {
        match record {
            ReplayRecord::Msg(ServerMsg::Snapshot { view }) => {
                replay_heroes = view
                    .units
                    .iter()
                    .filter(|u| u.kind == UnitKind::Hero)
                    .map(|u| u.id)
                    .collect();
            }
            ReplayRecord::Msg(ServerMsg::Events { events, .. }) => {
                replay_misses += events
                    .iter()
                    .filter(|e| {
                        matches!(
                            e,
                            EventKind::Missed {
                                source: Some(_),
                                target
                            } if replay_heroes.contains(target)
                        )
                    })
                    .count();
            }
            _ => {}
        }
    }

    MissOutcome {
        attacker_blows: att,
        target_blows: tgt,
        miss_only_hp_drops: miss_only_hp_drops.into_inner(),
        spectator_misses: spectator_misses.into_inner(),
        replay_misses,
    }
}

#[test]
fn a_ranged_hero_swinging_up_from_the_river_misses_a_quarter_and_both_seats_are_told() {
    let played = play_miss_scene(RIVER, BANK, &[]);
    let misses = played
        .attacker_blows
        .iter()
        .filter(|b| **b == Blow::Missed)
        .count();
    assert!(
        (4..=18).contains(&misses),
        "25% uphill miss over {MISS_BLOWS} blows should miss several times, got {misses}: {:?}",
        played.attacker_blows
    );
    assert_eq!(
        played.target_blows, played.attacker_blows,
        "target seat is told of the exact same blows and misses in order"
    );
}

#[test]
fn a_miss_takes_no_health_and_lays_no_on_hit_debuff() {
    let played = play_miss_scene(RIVER, BANK, &[]);
    assert!(
        played.attacker_blows.contains(&Blow::Missed),
        "uphill scene produced misses"
    );
    assert_eq!(
        played.miss_only_hp_drops, 0,
        "a miss-only tick never reduces target HP"
    );

    // Verify Blight Stone's on-hit armor reduction does not apply on a missed attack,
    // and does apply once an attack lands.
    let (mut s, [rad, dire]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seed(5)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(RIVER)
                .item(ItemId::BLIGHT_STONE),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(BANK),
        ])
        .build();
    s.hero(rad).invulnerable(true);
    let weak = ModifierSpec {
        physical_damage: ModifierSpec::MIN_SCALE,
        ..ModifierSpec::NOMINAL
    };
    s.hero(rad).cheat(Cheat::ApplyModifier {
        target: Target::None,
        spec: weak,
        ticks: bota_proto::MAX_MODIFIER_TICKS,
    });

    let base_armor = s.view(dire).armor.to_int();
    let rad_me = s.entity_of(rad, rad).expect("rad self");
    let rad_foe = s.entity_of(rad, dire).expect("dire in rad view");

    let mut saw_clean_miss = false;
    let mut saw_landed_cut = false;
    s.hero(rad).attack(dire);

    for _ in 0..40 {
        let mark = s.checkpoint();
        s.wait_until(secs(3.0), "next uphill blow resolves", |s| {
            let ev: Vec<_> = s
                .events_for(rad)
                .since(mark)
                .all()
                .map(|e| e.kind.clone())
                .collect();
            !blows_for(&ev, rad_me, rad_foe).is_empty()
        });
        let ev: Vec<_> = s
            .events_for(rad)
            .since(mark)
            .all()
            .map(|e| e.kind.clone())
            .collect();
        let step_blows = blows_for(&ev, rad_me, rad_foe);
        if step_blows == [Blow::Missed] && s.view(dire).armor.to_int() == base_armor {
            saw_clean_miss = true;
        } else if step_blows.contains(&Blow::Landed) {
            assert!(
                s.view(dire).armor.to_int() < base_armor,
                "landed Blight Stone blow must cut target armor below {base_armor}"
            );
            if saw_clean_miss {
                saw_landed_cut = true;
                break;
            }
            // Reset debuff so we can still observe a clean miss leaving base armor intact.
            s.hero(dire).clear_modifiers(dire);
            assert_eq!(s.view(dire).armor.to_int(), base_armor);
        }
    }
    assert!(
        saw_clean_miss,
        "observed a missed uphill blow leaving armor intact without Blight Stone debuff"
    );
    assert!(
        saw_landed_cut,
        "subsequent landed blow applied Blight Stone armor reduction"
    );
}

#[test]
fn a_spectator_and_the_replay_are_told_of_every_miss() {
    let played = play_miss_scene(RIVER, BANK, &[]);
    let misses = played
        .attacker_blows
        .iter()
        .filter(|b| **b == Blow::Missed)
        .count();
    assert!(misses > 0, "the attacker missed uphill");
    assert!(
        played.spectator_misses >= misses,
        "spectator saw {} of {misses} misses",
        played.spectator_misses
    );
    assert!(
        played.replay_misses >= misses,
        "replay holds {} of {misses} misses",
        played.replay_misses
    );
}

#[test]
fn the_same_swings_across_level_river_ground_never_miss() {
    let played = play_miss_scene(RIVER, RIVER_TOO, &[]);
    assert!(
        !played.attacker_blows.contains(&Blow::Missed),
        "level ground swings must never miss: {:?}",
        played.attacker_blows
    );
    assert!(!played.target_blows.contains(&Blow::Missed));
}

#[test]
fn a_butterfly_on_the_target_makes_level_swings_miss_and_both_seats_are_told() {
    let played = play_miss_scene(RIVER, RIVER_TOO, &[ItemId::BUTTERFLY]);
    let misses = played
        .attacker_blows
        .iter()
        .filter(|b| **b == Blow::Missed)
        .count();
    assert!(
        (5..=20).contains(&misses),
        "Butterfly 30% evasion should cause misses over {MISS_BLOWS} blows, got {misses}: {:?}",
        played.attacker_blows
    );
    assert_eq!(played.target_blows, played.attacker_blows);
}

// ============================================================================
// Dota cheat commands & replay recording (migrated from world_mechanics/cheats.rs)
// ============================================================================

struct CursorAt(Vec2);

impl CommandContext for CursorAt {
    fn item(&self, word: &str) -> Option<ItemId> {
        Plain.item(word)
    }

    fn hero(&self, word: &str) -> Option<HeroId> {
        Plain.hero(word)
    }

    fn cursor(&self) -> Option<Vec2> {
        Some(self.0)
    }
}

enum CheatAsk {
    Typed(&'static str),
    Button(Cheat),
    AtCreated(Cheat),
}

struct CheatStep {
    asked: CheatAsk,
    holds: fn(&WorldView, u32) -> bool,
}

fn demo_spot() -> Vec2 {
    let map = map_of(MapId(1));
    bota_core::fountain_landing_aim(map, Team::Radiant) + Vec2::from_ints(1200, 1200)
}

fn cheat_from_ask(asked: &CheatAsk) -> Cheat {
    match asked {
        CheatAsk::Typed(line) => {
            assert!(
                !line.starts_with('-') || is_chat_command(line),
                "{line} must be recognized as a chat command"
            );
            parse_command(line, &CursorAt(demo_spot())).expect("valid cheat command")
        }
        CheatAsk::Button(cheat) | CheatAsk::AtCreated(cheat) => *cheat,
    }
}

fn seat0_player(view: &WorldView) -> &bota_proto::PlayerView {
    view.player(SlotId(0)).expect("own player row")
}

fn seat0_hero(view: &WorldView) -> Option<&UnitView> {
    view.unit(seat0_player(view).unit?)
}

fn created_hero(view: &WorldView) -> Option<&UnitView> {
    view.unit(view.player(SlotId(1))?.unit?)
}

fn created_ability_levels(view: &WorldView) -> Option<Vec<(Option<u8>, u8)>> {
    let hero = created_hero(view)?;
    Some(
        hero.abilities
            .iter()
            .filter(|a| a.max_level > 1)
            .map(|a| (a.level, a.max_level))
            .collect(),
    )
}

fn count_lane_creeps(view: &WorldView) -> usize {
    view.units
        .iter()
        .filter(|u| {
            matches!(
                u.kind,
                UnitKind::CreepMelee
                    | UnitKind::CreepFlagbearer
                    | UnitKind::CreepRanged
                    | UnitKind::CreepSiege
            )
        })
        .count()
}

fn count_neutrals(view: &WorldView) -> usize {
    view.units
        .iter()
        .filter(|u| u.team == Team::Neutral && bota_core::kind_def(u.kind).creep)
        .count()
}

fn carries_item(view: &WorldView, item: ItemId) -> bool {
    seat0_hero(view).is_some_and(|h| h.items.iter().flatten().any(|held| held.id == item))
}

fn all_cheat_steps() -> Vec<CheatStep> {
    use CheatAsk::{AtCreated, Button, Typed};
    vec![
        CheatStep {
            asked: Typed("-gold 5000"),
            holds: |v, _| seat0_player(v).gold.is_some_and(|g| g >= 5000),
        },
        CheatStep {
            asked: Typed("dota_dev hero_level 3"),
            holds: |v, _| seat0_player(v).level == 4,
        },
        CheatStep {
            asked: Button(Cheat::Experience { amount: 1_000 }),
            holds: |v, _| seat0_player(v).xp == rules::XP_THRESHOLDS[3] + 1_000,
        },
        CheatStep {
            asked: Typed("-item item_blink"),
            holds: |v, _| carries_item(v, ItemId::BLINK_DAGGER),
        },
        CheatStep {
            asked: Typed("dota_create_item item_flask"),
            holds: |v, _| carries_item(v, ItemId::HEALING_SALVE),
        },
        CheatStep {
            asked: Typed("-startgame"),
            holds: |v, _| v.game_tick() >= bota_core::default_rules(map_of(MapId(1))).pregame_ticks,
        },
        CheatStep {
            asked: Typed("-createhero pudge enemy"),
            holds: |v, _| {
                v.player(SlotId(1))
                    .is_some_and(|p| p.hero == HeroId::PUDGE && p.team == Team::Dire)
            },
        },
        CheatStep {
            asked: Typed("-levelbots 2"),
            holds: |v, _| v.player(SlotId(1)).is_some_and(|p| p.level == 3),
        },
        CheatStep {
            asked: Typed("-allvision"),
            holds: |v, _| {
                v.player(SlotId(1))
                    .and_then(|p| p.unit)
                    .is_some_and(|id| v.unit(id).is_some())
            },
        },
        CheatStep {
            asked: AtCreated(Cheat::Levels { count: 30 }),
            holds: |v, _| v.player(SlotId(1)).is_some_and(|p| p.level == 30),
        },
        CheatStep {
            asked: AtCreated(Cheat::MaxAbilities),
            holds: |v, _| {
                created_ability_levels(v)
                    .is_some_and(|lvls| lvls.iter().all(|(l, cap)| *l == Some(*cap)))
            },
        },
        CheatStep {
            asked: AtCreated(Cheat::UnlearnAbilities),
            holds: |v, _| {
                created_ability_levels(v)
                    .is_some_and(|lvls| lvls.iter().all(|(l, _)| *l == Some(0)))
            },
        },
        CheatStep {
            asked: AtCreated(Cheat::Item {
                item: ItemId::BLINK_DAGGER,
            }),
            holds: |v, _| {
                created_hero(v).is_some_and(|h| {
                    h.items
                        .iter()
                        .flatten()
                        .any(|i| i.id == ItemId::BLINK_DAGGER)
                })
            },
        },
        CheatStep {
            asked: AtCreated(Cheat::RemoveHero),
            holds: |v, _| v.player(SlotId(1)).is_none(),
        },
        CheatStep {
            asked: Typed("-spawncreeps"),
            holds: |v, _| count_lane_creeps(v) > 0,
        },
        CheatStep {
            asked: Typed("-killcreeps"),
            holds: |v, _| count_lane_creeps(v) == 0,
        },
        CheatStep {
            asked: Typed("-disablecreepspawn"),
            holds: |v, sent| {
                assert_eq!(
                    count_lane_creeps(v),
                    0,
                    "no lane wave spawns while creep spawning is disabled"
                );
                v.game_tick() >= sent + rules::WAVE_PERIOD_TICKS + 5
            },
        },
        CheatStep {
            asked: Typed("-enablecreepspawn"),
            holds: |v, _| count_lane_creeps(v) > 0,
        },
        CheatStep {
            asked: Typed("-killcreeps"),
            holds: |v, _| count_lane_creeps(v) == 0 && count_neutrals(v) == 0,
        },
        CheatStep {
            asked: Typed("-spawnneutrals"),
            holds: |v, _| count_neutrals(v) > 0,
        },
        CheatStep {
            asked: Typed("-wtf"),
            holds: |v, _| {
                seat0_hero(v).is_some_and(|h| h.abilities.iter().all(|a| a.mana_cost == Some(0)))
            },
        },
        CheatStep {
            asked: Typed("-unwtf"),
            holds: |v, _| {
                seat0_hero(v).is_some_and(|h| {
                    h.abilities
                        .iter()
                        .any(|a| a.mana_cost.is_some_and(|c| c > 0))
                })
            },
        },
        CheatStep {
            asked: Button(Cheat::SetPools {
                health: 40,
                mana: 40,
            }),
            holds: |v, _| seat0_hero(v).is_some_and(|h| h.hp * 100 <= h.max_hp * 41),
        },
        CheatStep {
            asked: Button(Cheat::Restore {
                health_bp: 3_500,
                mana_bp: 3_500,
                ticks: 30,
            }),
            holds: |v, _| {
                seat0_hero(v)
                    .is_some_and(|h| h.hp * 100 >= h.max_hp * 74 && h.mana * 100 >= h.max_mana * 74)
            },
        },
        CheatStep {
            asked: Typed("-refresh"),
            holds: |v, _| seat0_hero(v).is_some_and(|h| h.hp == h.max_hp),
        },
        CheatStep {
            asked: Typed("-teleport"),
            holds: |v, _| {
                seat0_hero(v).is_some_and(|h| h.pos.within(demo_spot(), Fixed::from_int(400)))
            },
        },
        CheatStep {
            asked: Typed("-respawn"),
            holds: |v, _| {
                let home = bota_core::fountain_landing_aim(map_of(MapId(1)), Team::Radiant);
                seat0_hero(v).is_some_and(|h| h.pos.within(home, Fixed::from_int(400)))
            },
        },
        CheatStep {
            asked: Typed("-invulnerable"),
            holds: |v, _| {
                seat0_hero(v).is_some_and(|h| h.statuses.bits & StatusFlags::INVULNERABLE != 0)
            },
        },
        CheatStep {
            asked: Button(Cheat::Stun {
                target: Target::None,
                ticks: 60,
            }),
            holds: |v, _| {
                seat0_hero(v).is_some_and(|h| h.statuses.bits & StatusFlags::STUNNED != 0)
            },
        },
        CheatStep {
            asked: Button(Cheat::TimeOfDay { night: true }),
            holds: |v, _| v.clock.is_some_and(|c| c.day > 0),
        },
        CheatStep {
            asked: Button(Cheat::CreateCreeps {
                enemy: true,
                at: demo_spot(),
            }),
            holds: |v, _| count_lane_creeps(v) > 0,
        },
        CheatStep {
            asked: Typed("-suicide"),
            holds: |v, _| seat0_player(v).respawn_left > 0 && seat0_player(v).deaths == 1,
        },
        CheatStep {
            asked: Typed("-resetbuyback"),
            holds: |v, _| seat0_player(v).buyback.is_some_and(|b| b.ready_at > 0),
        },
        CheatStep {
            asked: Button(Cheat::ResetHero),
            holds: |v, _| {
                seat0_player(v).level == 1
                    && seat0_player(v).gold.is_some_and(|g| {
                        (rules::STARTING_GOLD..=rules::STARTING_GOLD + 1).contains(&g)
                    })
            },
        },
        CheatStep {
            asked: Button(Cheat::Destroy {
                target: Target::None,
            }),
            holds: |v, _| seat0_player(v).respawn_left > 0,
        },
    ]
}

#[test]
fn every_command_does_what_dotas_does_and_the_replay_keeps_them() {
    let (mut s, [rad]) = TestServer::builder()
        .map(MapId(1))
        .with_replay_parity()
        .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND)])
        .build();

    let steps = all_cheat_steps();
    for (idx, step) in steps.iter().enumerate() {
        let cheat = cheat_from_ask(&step.asked);
        let aimed = matches!(step.asked, CheatAsk::AtCreated(_))
            .then(|| s.view_of(rad).player(SlotId(1)).and_then(|p| p.unit))
            .flatten();
        let sent_game_tick = s.view_of(rad).game_tick();
        s.step_seat_orders(&[(
            rad,
            IssuedOrder {
                unit: aimed,
                ..IssuedOrder::hero(Order::Cheat { cheat })
            },
        )]);
        s.wait_until(secs(45.0), &format!("cheat step #{idx} holds"), |s| {
            let view = s.session(rad).current().expect("current view");
            (step.holds)(view, sent_game_tick)
        });
    }

    let records = s.replay_records();
    let started = records.iter().find_map(|r| match r {
        ReplayRecord::Msg(ServerMsg::MatchStart { info }) => Some(info.cheats),
        _ => None,
    });
    assert_eq!(
        started,
        Some(true),
        "replay records that cheats were enabled"
    );

    let recorded_cheats: Vec<Cheat> = records
        .iter()
        .flat_map(|r| match r {
            ReplayRecord::Orders { orders, .. } => orders.clone(),
            _ => Vec::new(),
        })
        .filter_map(|o| match o.order {
            Order::Cheat { cheat } => Some(cheat),
            _ => None,
        })
        .collect();
    let expected_cheats: Vec<Cheat> = steps.iter().map(|st| cheat_from_ask(&st.asked)).collect();
    assert_eq!(
        recorded_cheats, expected_cheats,
        "every cheat recorded in exact order"
    );

    let seen_levels: Vec<_> = records
        .iter()
        .filter_map(|r| match r {
            ReplayRecord::Msg(ServerMsg::Snapshot { view }) => created_ability_levels(view),
            _ => None,
        })
        .collect();
    assert!(
        seen_levels
            .iter()
            .any(|book| book.iter().all(|(l, cap)| *l == Some(*cap))),
        "replay captured MaxAbilities on created hero"
    );
    assert!(
        seen_levels
            .iter()
            .any(|book| book.iter().all(|(l, _)| *l == Some(0))),
        "replay captured UnlearnAbilities on created hero"
    );
}

#[test]
fn a_match_without_cheats_refuses_every_command() {
    let (mut s, [rad]) = TestServer::builder()
        .map(MapId(1))
        .cheats(false)
        .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND)])
        .build();

    let steps = all_cheat_steps();
    for (idx, step) in steps.iter().enumerate() {
        let cheat = cheat_from_ask(&step.asked);
        let rejected = s.step_seat_orders_raw(&[(rad, IssuedOrder::hero(Order::Cheat { cheat }))]);
        assert_eq!(
            rejected[0],
            vec![RejectReason::NoCheats],
            "cheat step #{idx} must be refused with NoCheats when cheats are off"
        );
    }
}

fn map_midpoint(map: MapId) -> Vec2 {
    let f = map_of(map).fountains;
    Vec2 {
        x: Fixed {
            raw: (f[0].x.raw + f[1].x.raw) / 2,
        },
        y: Fixed {
            raw: (f[0].y.raw + f[1].y.raw) / 2,
        },
    }
}

#[test]
fn a_player_cannot_order_or_cheat_another_players_hero_with_cheats_off_or_on() {
    let mid = map_midpoint(MapId(1));
    let orders = [
        Order::Move {
            target: Target::None,
        },
        Order::Cheat {
            cheat: Cheat::RemoveHero,
        },
        Order::Cheat {
            cheat: Cheat::Suicide,
        },
    ];

    for cheats in [false, true] {
        let (mut s, [rad, dire]) = TestServer::builder()
            .map(MapId(1))
            .cheats(cheats)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND),
                SeatSpec::dire(HeroId::SHADOW_FIEND),
            ])
            .build();

        // Both heroes walk to mid until Radiant sees Dire's hero handle.
        s.hero(rad).move_to(mid);
        s.hero(dire).move_to(mid);
        s.wait_until(secs(30.0), "Radiant sees Dire's hero at mid", |s| {
            s.entity_of(rad, dire).is_some()
        });

        let dire_id = s.entity_of(rad, dire).expect("visible enemy hero");
        for order in orders {
            let rejected = s.step_seat_orders_raw(&[(
                rad,
                IssuedOrder {
                    unit: Some(dire_id),
                    ..IssuedOrder::hero(order)
                },
            )]);
            assert_eq!(
                rejected[0],
                vec![RejectReason::NotYourUnit],
                "cheats={cheats}: order {order:?} targeting another player's hero must be refused"
            );
        }
    }
}

#[test]
fn setup_cheats_reject_out_of_range_values_and_disabled_matches() {
    let bad_cheats = [
        Cheat::SetPools {
            health: 0,
            mana: 50,
        },
        Cheat::SetPools {
            health: 101,
            mana: 50,
        },
        Cheat::SetPools {
            health: 50,
            mana: 101,
        },
        Cheat::SetPools {
            health: 255,
            mana: 255,
        },
        Cheat::Damage {
            target: Target::None,
            amount: 0,
            kind: DamageKind::Pure,
        },
        Cheat::Damage {
            target: Target::None,
            amount: 1001,
            kind: DamageKind::Pure,
        },
        Cheat::Damage {
            target: Target::None,
            amount: u16::MAX,
            kind: DamageKind::Pure,
        },
        Cheat::SpellImmunity {
            target: Target::None,
            ticks: 0,
        },
        Cheat::SpellImmunity {
            target: Target::None,
            ticks: u32::MAX,
        },
    ];
    let (mut s_on, [rad_on]) = TestServer::builder()
        .map(MapId(1))
        .no_creeps()
        .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND)])
        .build();
    for cheat in bad_cheats {
        let rejected =
            s_on.step_seat_orders_raw(&[(rad_on, IssuedOrder::hero(Order::Cheat { cheat }))]);
        assert_eq!(
            rejected[0],
            vec![RejectReason::BadCheat],
            "out-of-range cheat {cheat:?} must return BadCheat"
        );
    }

    let valid_cheats = [
        Cheat::SetPools {
            health: 25,
            mana: 10,
        },
        Cheat::Damage {
            target: Target::None,
            amount: 100,
            kind: DamageKind::Pure,
        },
        Cheat::SpellImmunity {
            target: Target::None,
            ticks: 1,
        },
    ];
    let (mut s_off, [rad_off]) = TestServer::builder()
        .map(MapId(1))
        .cheats(false)
        .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND)])
        .build();
    let initial_effects = s_off.view(rad_off).effects.clone();
    let initial_statuses = s_off.view(rad_off).statuses;
    for cheat in valid_cheats {
        let rejected =
            s_off.step_seat_orders_raw(&[(rad_off, IssuedOrder::hero(Order::Cheat { cheat }))]);
        assert_eq!(
            rejected[0],
            vec![RejectReason::NoCheats],
            "valid cheat {cheat:?} must return NoCheats when cheats are disabled"
        );
    }
    let hero = s_off.view(rad_off);
    assert_eq!(hero.hp, hero.max_hp);
    assert_eq!(hero.mana, hero.max_mana);
    assert_eq!(hero.effects, initial_effects);
    assert_eq!(hero.statuses, initial_statuses);
    let _ = (ms(1), SeatHandle::team);
}

#[test]
fn fountain_invulnerable_persists_across_buy_learn_swap_and_glyph() {
    use bota_core::DOTA_ID;
    use bota_proto::{HeroId, ItemId, Order, StatusFlags};
    use bota_testkit::{SeatSpec, TestServer, secs};
    // OBJ-11: Post-respawn FountainInvulnerable persists across Buy, Learn, Swap, and Glyph.
    let (mut srv11, [axe11, sven11]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE).gold(2000),
            SeatSpec::dire(HeroId::SVEN),
        ])
        .build();
    // Advance past the initial 270s Glyph lock (90s pregame + 180s post-horn) so Glyph is ready.
    srv11.advance(secs(271.0));
    srv11.hero(sven11).destroy(axe11);
    srv11.wait_for_death(axe11, secs(1.0));
    srv11.hero(axe11).respawn();
    srv11.wait_for_respawn(axe11, secs(1.0));
    assert!(srv11.view(axe11).statuses.bits & StatusFlags::INVULNERABLE != 0);
    srv11.hero(axe11).buy(ItemId::IRON_BRANCH);
    srv11.hero(axe11).order(Order::Learn {
        slot: bota_proto::AbilitySlot(0),
    });
    let br = srv11.view(axe11).slot_of(ItemId::IRON_BRANCH).unwrap();
    srv11.hero(axe11).order(Order::Swap {
        from: br,
        to: bota_proto::ItemSlot(4),
    });
    srv11.hero(axe11).order(Order::Glyph);
    assert!(
        srv11.view(axe11).statuses.bits & StatusFlags::INVULNERABLE != 0,
        "OBJ-11: Buy/Learn/Swap/Glyph must not strip FountainInvulnerable"
    );
}

#[test]
fn dire_fountain_rejuvenation_aura_reaches_1340u() {
    use bota_proto::{EffectId, HeroId, Team, Vec2};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, ms};
    // OBJ-12: Dire fountain Rejuvenation Aura reaches ~1340u (1400u radius).
    let (mut srv12, [_, sven12]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    let df = srv12.unit_view(srv12.fountain(sven12, Team::Dire)).pos;
    srv12.hero(sven12).at(df + Vec2::from_ints(-947, -947));
    srv12.advance(ms(400));
    assert!(
        srv12.view(sven12).has_effect(EffectId::FOUNTAIN),
        "OBJ-12: Dire hero at ~1340u from Dire fountain must receive Rejuvenation Aura"
    );
}
