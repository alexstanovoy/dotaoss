//! End-to-end tests for base exit blockers, same-tick glyph/queue limits,
//! Twin Gate warps & fog isolation, uphill/evasion misses & replay/spectator parity,
//! Dota cheat commands & replay recording, and fountain invulnerability/aura.

use std::cell::RefCell;

use dotaoss_client::{CommandContext, IssuedOrder, Plain, is_chat_command, parse_command};
use dotaoss_core::{DOTA_ID, DOTA_TWIN_GATES, map_of, rules, segment_distance_squared};
use dotaoss_proto::{
    AbilityId, AbilitySlot, Cheat, DamageKind, EffectId, EntityId, EventKind, Fixed, HeroId,
    ItemId, ItemSlot, MapId, ModifierSpec, Order, PlayerView, RejectReason, ReplayRecord,
    ServerMsg, SlotId, StatusFlags, Target, Team, UnitKind, UnitView, Vec2, WorldView,
};
use dotaoss_testkit::{
    ARENA_EAST, Checkpoint, DurationExt, Seat, SeatHandle, SeatSpec, TestServer,
};

use dotaoss_scenarios::helpers::{is_lane_creep, pt};

use CheatAsk::{AtCreated, Button, Typed};

fn map1_solo(cheats: bool) -> (TestServer, SeatHandle) {
    let mut b = TestServer::builder().map(MapId(1)).cheats(cheats);
    if cheats {
        b = b.no_creeps();
    }
    let (s, [rad]) = b.seats([Seat::rad(HeroId::SHADOW_FIEND)]).build();
    (s, rad)
}

fn dota_immortal<const N: usize>(seats: [SeatSpec; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::builder()
        .no_creeps()
        .immortal_heroes(true)
        .seats(seats)
        .build()
}

// ============================================================================
// Base exit blockers
// ============================================================================

const BASE_GATES: [(Vec2, bool, Team); 4] = [
    (Vec2::from_ints(1523, 6287), false, Team::Radiant),
    (Vec2::from_ints(16576, 11648), false, Team::Dire),
    (Vec2::from_ints(5771, 1741), true, Team::Radiant),
    (Vec2::from_ints(12160, 16512), true, Team::Dire),
];

fn assert_outside_enemy_field(centre: Vec2, vertical: bool, previous: Vec2, next: Vec2) {
    for i in -7..=7 {
        let off = if vertical {
            pt(0, i * 25)
        } else {
            pt(i * 25, 0)
        };
        assert!(
            segment_distance_squared(centre + off, previous, next)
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
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    s.start_game();

    let map = map_of(DOTA_ID);
    let homes = [
        dotaoss_core::fountain_landing_aim(map, Team::Radiant),
        dotaoss_core::fountain_landing_aim(map, Team::Dire),
    ];

    for (centre, vertical, owner) in BASE_GATES {
        let across = if vertical { pt(70, 0) } else { pt(0, 70) };
        let (start, finish) = (centre - across, centre + across);

        for (seat, team) in [(rad, Team::Radiant), (dire, Team::Dire)] {
            s.hero(rad).at(homes[0]);
            s.hero(dire).at(homes[1]);
            s.hero(seat).at(start);
            assert!(s.view(seat).pos.within(start, rules::units(2)));

            let (prev, reached) = (RefCell::new(s.view(seat).pos), RefCell::new(false));
            s.hero(seat).move_to(finish);
            let _ = s.wait_until_opt(6.s(), |s| {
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
                assert!(*reached.borrow(), "allied {team:?} crossed {centre:?}");
            }
        }
    }
}

// ============================================================================
// Same-tick glyph cooldown & order queue capacity
// ============================================================================

#[test]
fn a_second_glyph_in_one_tick_is_refused_against_the_first_glyphs_cooldown() {
    let (mut s, [rad]) = TestServer::builder()
        .map(MapId(1))
        .no_creeps()
        .rule(|r| r.pregame_ticks = dotaoss_proto::Ticks::ZERO)
        .seats([Seat::rad(HeroId::SHADOW_FIEND)])
        .build();
    let rad_charges = |s: &TestServer| {
        s.view_of(rad)
            .glyphs
            .iter()
            .find(|g| g.team == Team::Radiant)
            .unwrap()
            .charges
    };
    s.wait_until(550.s(), "2 Glyph charges", |s| rad_charges(s) == Some(2));

    let glyph = IssuedOrder::hero(Order::Glyph);
    assert_eq!(
        s.step_seat_orders_raw(&[(rad, glyph), (rad, glyph)])[0],
        [RejectReason::OnCooldown]
    );
    assert_eq!(rad_charges(&s), Some(1));

    s.advance(6.5.s());
    assert_eq!(
        s.step_seat_orders_raw(&[(rad, glyph)])[0],
        [RejectReason::OnCooldown]
    );
    s.advance(0.6.s());
    assert!(s.step_seat_orders_raw(&[(rad, glyph)])[0].is_empty());
    assert_eq!(rad_charges(&s), Some(0));
}

#[test]
fn same_tick_queued_orders_fill_the_remaining_space_then_report_queue_full() {
    let (mut s, rad) = map1_solo(true);
    s.step_seat_orders(&[(
        rad,
        IssuedOrder::hero(Order::Attack {
            target: Target::None,
        }),
    )]);
    let queued_move = IssuedOrder {
        queue: true,
        ..IssuedOrder::hero(Order::Move {
            target: Target::Pos(pt(8000, 8000)),
        })
    };
    let mut rem = rules::MAX_QUEUED_ORDERS - 1;
    while rem > 0 {
        let n = rem.min(rules::MAX_ORDERS_PER_TICK);
        s.step_seat_orders(&vec![(rad, queued_move); n]);
        rem -= n;
    }
    assert_eq!(
        s.step_seat_orders_raw(&[(rad, queued_move), (rad, queued_move)])[0],
        [RejectReason::QueueFull]
    );
    assert_eq!(s.view(rad).queue.len(), rules::MAX_QUEUED_ORDERS);
}

// ============================================================================
// Twin Gates E2E & fog isolation
// ============================================================================

fn twin_gate_index(unit: &UnitView) -> Option<usize> {
    (unit.kind == UnitKind::TwinGate)
        .then(|| DOTA_TWIN_GATES.iter().position(|g| g.at == unit.pos))
        .flatten()
}

fn gate_glows(unit: &UnitView) -> bool {
    unit.effects
        .iter()
        .any(|e| e.id == EffectId::TWIN_GATE_ACTIVE)
}

fn gate_id_at(s: &TestServer, seat: SeatHandle, idx: usize) -> EntityId {
    s.view_of(seat)
        .units
        .iter()
        .find(|u| twin_gate_index(u) == Some(idx))
        .unwrap()
        .id
}

fn gate_warped_count(s: &TestServer, seat: SeatHandle, mark: Checkpoint) -> usize {
    s.events_for(seat)
        .since(mark)
        .all()
        .filter(|e| matches!(e.kind, EventKind::GateWarped { .. }))
        .count()
}

#[test]
fn a_hero_warps_from_the_south_east_gate_to_the_north_west_exit_in_four_seconds() {
    let (mut s, [rad]) =
        dota_immortal([Seat::rad(HeroId::SHADOW_FIEND).at(DOTA_TWIN_GATES[1].at + pt(0, -170))]);
    let gate_id = gate_id_at(&s, rad, 1);

    let mark = s.checkpoint();
    s.hero(rad).order(Order::Attack {
        target: Target::Unit(gate_id),
    });
    s.wait_for_status(rad, StatusFlags::CHANNELLING, 2.s());
    let began_at = s.game_time();

    let (glowed, channels) = (RefCell::new([false; 2]), RefCell::new(Vec::new()));
    s.wait_until(5.5.s(), "Twin Gate warp completes", |s| {
        let hero = s.view(rad);
        if hero.has_status(StatusFlags::CHANNELLING) {
            channels.borrow_mut().push(hero.channel.map(|c| c.ability));
            for u in &s.view_of(rad).units {
                if let Some(idx) = twin_gate_index(u) {
                    glowed.borrow_mut()[idx] |= gate_glows(u);
                }
            }
            false
        } else {
            true
        }
    });
    assert!((3.9.s()..=4.15.s()).contains(&(s.game_time() - began_at)));
    assert_eq!(s.view(rad).pos, DOTA_TWIN_GATES[0].exit);
    assert_eq!(glowed.into_inner(), [false, true]);
    let channels = channels.into_inner();
    assert!(
        !channels.is_empty()
            && channels
                .iter()
                .all(|ab| *ab == Some(AbilityId::TWIN_GATE_WARP))
    );
    assert_eq!(gate_warped_count(&s, rad, mark), 1);
}

#[test]
fn a_dire_hero_warps_north_west_to_south_east_and_radiant_at_its_fountain_learns_nothing() {
    let (mut s, [rad, dire]) = dota_immortal([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND).at(DOTA_TWIN_GATES[0].at + pt(0, -170)),
    ]);
    let gate_id = gate_id_at(&s, dire, 0);
    let mark = s.checkpoint();
    s.hero(dire).order(Order::Attack {
        target: Target::Unit(gate_id),
    });
    s.wait_for_status(dire, StatusFlags::CHANNELLING, 2.s());

    let rad_saw_glow = RefCell::new(false);
    s.wait_until(5.5.s(), "Dire finishes Twin Gate warp", |s| {
        if s.view_of(rad)
            .units
            .iter()
            .any(|u| u.kind == UnitKind::TwinGate && gate_glows(u))
        {
            *rad_saw_glow.borrow_mut() = true;
        }
        !s.view(dire).has_status(StatusFlags::CHANNELLING)
    });
    assert_eq!(s.view(dire).pos, DOTA_TWIN_GATES[1].exit);
    assert!(!*rad_saw_glow.borrow());
    assert_eq!(gate_warped_count(&s, rad, mark), 0);
}

// ============================================================================
// Uphill / Evasion misses, on-hit suppression, spectator & replay parity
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
        .filter_map(|e| match e {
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

fn min_phys_damage(s: &mut TestServer, seat: SeatHandle) {
    s.hero(seat).invulnerable(true).cheat(Cheat::ApplyModifier {
        target: Target::None,
        spec: ModifierSpec {
            physical_damage: ModifierSpec::MIN_SCALE,
            ..ModifierSpec::NOMINAL
        },
        ticks: dotaoss_proto::Ticks::new(dotaoss_proto::MAX_MODIFIER_TICKS),
    });
}

fn play_miss_scene(attacker_at: Vec2, target_at: Vec2, target_items: &[ItemId]) -> MissOutcome {
    let target_spec = target_items
        .iter()
        .fold(Seat::dire(HeroId::SHADOW_FIEND).at(target_at), |sp, &it| {
            sp.item(it)
        });
    let (mut s, [rad, dire]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .with_spectator()
        .with_replay_parity()
        .seed(5)
        .seats([Seat::rad(HeroId::SHADOW_FIEND).at(attacker_at), target_spec])
        .build();
    min_phys_damage(&mut s, rad);

    let (rad_me, rad_foe) = (
        s.entity_of(rad, rad).unwrap(),
        s.entity_of(rad, dire).unwrap(),
    );
    let (dire_me, dire_foe) = (
        s.entity_of(dire, dire).unwrap(),
        s.entity_of(dire, rad).unwrap(),
    );
    let (att_b, tgt_b) = (RefCell::new(Vec::new()), RefCell::new(Vec::new()));
    let (miss_hp, spec_m) = (RefCell::new(0usize), RefCell::new(0usize));
    let last_hp = RefCell::new(s.view(dire).hp);
    let (r_seq, d_seq) = (RefCell::new(s.checkpoint()), RefCell::new(s.checkpoint()));

    s.hero(rad).attack(dire);
    s.wait_until(60.s(), "40 attack blows resolve", |s| {
        let (cur_hp, prev_hp) = (s.view(dire).hp, *last_hp.borrow());
        let r_ev: Vec<_> = s.events_for(rad).since(*r_seq.borrow()).all().map(|e| e.kind.clone()).collect();
        *r_seq.borrow_mut() = s.checkpoint();
        let r_step = blows_for(&r_ev, rad_me, rad_foe);
        if !r_step.is_empty() && r_step.iter().all(|b| *b == Blow::Missed) && cur_hp < prev_hp {
            *miss_hp.borrow_mut() += 1;
        }
        att_b.borrow_mut().extend(r_step);

        let d_ev: Vec<_> = s.events_for(dire).since(*d_seq.borrow()).all().map(|e| e.kind.clone()).collect();
        *d_seq.borrow_mut() = s.checkpoint();
        tgt_b.borrow_mut().extend(blows_for(&d_ev, dire_foe, dire_me));

        let heroes: Vec<EntityId> =
            s.full_view().units.iter().filter(|u| u.kind == UnitKind::Hero).map(|u| u.id).collect();
        *spec_m.borrow_mut() += s
            .spectator()
            .recent_events()
            .iter()
            .filter(|e| matches!(e.kind, EventKind::Missed { source: Some(_), target } if heroes.contains(&target)))
            .count();
        *last_hp.borrow_mut() = cur_hp;
        att_b.borrow().len() >= MISS_BLOWS && tgt_b.borrow().len() >= MISS_BLOWS
    });

    let (mut att, mut tgt) = (att_b.into_inner(), tgt_b.into_inner());
    att.truncate(MISS_BLOWS);
    tgt.truncate(MISS_BLOWS);

    let mut replay_misses = 0usize;
    for rec in s.replay_records() {
        if let ReplayRecord::Msg(ServerMsg::Spectate(full)) = rec {
            let r_heroes: Vec<_> = full
                .view
                .units
                .iter()
                .filter(|u| u.kind == UnitKind::Hero)
                .map(|u| u.id)
                .collect();
            replay_misses += full
                .events
                .iter()
                .filter(|e| matches!(e, EventKind::Missed { source: Some(_), target } if r_heroes.contains(target)))
                .count();
        }
    }
    MissOutcome {
        attacker_blows: att,
        target_blows: tgt,
        miss_only_hp_drops: miss_hp.into_inner(),
        spectator_misses: spec_m.into_inner(),
        replay_misses,
    }
}

fn count_misses(o: &MissOutcome) -> usize {
    o.attacker_blows
        .iter()
        .filter(|b| **b == Blow::Missed)
        .count()
}

#[test]
fn a_ranged_hero_swinging_up_from_the_river_misses_a_quarter_and_both_seats_are_told() {
    let played = play_miss_scene(RIVER, BANK, &[]);
    let misses = count_misses(&played);
    // Central 99% of Binomial(40, 1/4). Uphill misses are independent.
    assert!((4..=17).contains(&misses), "misses={misses}");
    assert_eq!(played.target_blows, played.attacker_blows);
}

#[test]
fn a_miss_takes_no_health_and_lays_no_on_hit_debuff() {
    let played = play_miss_scene(RIVER, BANK, &[]);
    assert!(played.attacker_blows.contains(&Blow::Missed) && played.miss_only_hp_drops == 0);

    let (mut s, [rad, dire]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seed(5)
        .seats([
            Seat::rad(HeroId::SHADOW_FIEND)
                .at(RIVER)
                .item(ItemId::BLIGHT_STONE),
            Seat::dire(HeroId::SHADOW_FIEND).at(BANK),
        ])
        .build();
    min_phys_damage(&mut s, rad);

    let base_armor = s.view(dire).armor.to_int();
    let (rad_me, rad_foe) = (
        s.entity_of(rad, rad).unwrap(),
        s.entity_of(rad, dire).unwrap(),
    );
    let (mut saw_clean_miss, mut saw_landed_cut) = (false, false);
    s.hero(rad).attack(dire);

    for _ in 0..40 {
        let mark = s.checkpoint();
        let blows = |s: &TestServer| {
            let ev: Vec<_> = s
                .events_for(rad)
                .since(mark)
                .all()
                .map(|e| e.kind.clone())
                .collect();
            blows_for(&ev, rad_me, rad_foe)
        };
        s.wait_until(3.s(), "next uphill blow resolves", |s| !blows(s).is_empty());
        let step_blows = blows(&s);
        if step_blows == [Blow::Missed] && s.view(dire).armor.to_int() == base_armor {
            saw_clean_miss = true;
        } else if step_blows.contains(&Blow::Landed) {
            assert!(s.view(dire).armor.to_int() < base_armor);
            if saw_clean_miss {
                saw_landed_cut = true;
                break;
            }
            s.hero(dire).clear_modifiers(dire);
            assert_eq!(s.view(dire).armor.to_int(), base_armor);
        }
    }
    assert!(saw_clean_miss && saw_landed_cut);
}

#[test]
fn a_spectator_and_the_replay_are_told_of_every_miss() {
    let played = play_miss_scene(RIVER, BANK, &[]);
    let misses = count_misses(&played);
    assert!(misses > 0 && played.spectator_misses >= misses && played.replay_misses >= misses);
}

#[test]
fn the_same_swings_across_level_river_ground_never_miss() {
    let played = play_miss_scene(RIVER, RIVER_TOO, &[]);
    assert!(!played.attacker_blows.contains(&Blow::Missed));
    assert!(!played.target_blows.contains(&Blow::Missed));
}

#[test]
fn a_butterfly_on_the_target_makes_level_swings_miss_and_both_seats_are_told() {
    let played = play_miss_scene(RIVER, RIVER_TOO, &[ItemId::BUTTERFLY]);
    let misses = count_misses(&played);
    // Butterfly has 30% evasion. Central 99% of 40 PRD attempts, starting
    // at n=1 with P(evade) = min(1, n * 0.118949193). Each evade resets
    // n to one and each hit advances it.
    assert!((8..=16).contains(&misses), "misses={misses}");
    assert_eq!(played.target_blows, played.attacker_blows);
}

// ============================================================================
// Dota cheat commands & replay recording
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

type CheatStep = (CheatAsk, fn(&WorldView, dotaoss_proto::Tick) -> bool);

fn demo_spot() -> Vec2 {
    dotaoss_core::fountain_landing_aim(map_of(MapId(1)), Team::Radiant) + pt(1200, 1200)
}

fn cheat_from_ask(asked: &CheatAsk) -> Cheat {
    match asked {
        Typed(line) => {
            assert!(!line.starts_with('-') || is_chat_command(line));
            parse_command(line, &CursorAt(demo_spot())).expect("valid cheat")
        }
        Button(c) | AtCreated(c) => *c,
    }
}

fn p0(v: &WorldView) -> &PlayerView {
    v.player(SlotId(0)).unwrap()
}
fn h0(v: &WorldView) -> Option<&UnitView> {
    v.unit(p0(v).unit?)
}
fn h1(v: &WorldView) -> Option<&UnitView> {
    v.unit(v.player(SlotId(1))?.unit?)
}

fn created_ability_levels(v: &WorldView) -> Option<Vec<(Option<u8>, u8)>> {
    Some(
        h1(v)?
            .abilities
            .iter()
            .filter(|a| a.max_level > 1)
            .map(|a| (a.level, a.max_level))
            .collect(),
    )
}

fn count_lane_creeps(v: &WorldView) -> usize {
    v.units.iter().filter(|u| is_lane_creep(u.kind)).count()
}

fn count_neutrals(v: &WorldView) -> usize {
    v.units
        .iter()
        .filter(|u| u.team == Team::Neutral && dotaoss_core::kind_def(u.kind).creep)
        .count()
}

fn has_item(u: Option<&UnitView>, item: ItemId) -> bool {
    u.is_some_and(|h| h.items.iter().flatten().any(|i| i.id == item))
}

fn all_cheat_steps() -> Vec<CheatStep> {
    vec![
        (Typed("-gold 5000"), |v, _| {
            p0(v).gold.is_some_and(|g| g >= 5000)
        }),
        (Typed("dota_dev hero_level 3"), |v, _| p0(v).level == 4),
        (Button(Cheat::Experience { amount: 1_000 }), |v, _| {
            p0(v).xp == rules::XP_THRESHOLDS[3] + 1_000
        }),
        (Typed("-item item_blink"), |v, _| {
            has_item(h0(v), ItemId::BLINK_DAGGER)
        }),
        (Typed("dota_create_item item_flask"), |v, _| {
            has_item(h0(v), ItemId::HEALING_SALVE)
        }),
        (Typed("-startgame"), |v, _| {
            v.game_tick().index()
                >= dotaoss_core::default_rules(map_of(MapId(1)))
                    .pregame_ticks
                    .count()
        }),
        (Typed("-createhero pudge enemy"), |v, _| {
            v.player(SlotId(1))
                .is_some_and(|p| p.hero == HeroId::PUDGE && p.team == Team::Dire)
        }),
        (Typed("-levelbots 2"), |v, _| {
            v.player(SlotId(1)).is_some_and(|p| p.level == 3)
        }),
        (Typed("-allvision"), |v, _| h1(v).is_some()),
        (AtCreated(Cheat::Levels { count: 30 }), |v, _| {
            v.player(SlotId(1)).is_some_and(|p| p.level == 30)
        }),
        (AtCreated(Cheat::MaxAbilities), |v, _| {
            created_ability_levels(v).is_some_and(|ls| ls.iter().all(|(l, cap)| *l == Some(*cap)))
        }),
        (AtCreated(Cheat::UnlearnAbilities), |v, _| {
            created_ability_levels(v).is_some_and(|ls| ls.iter().all(|(l, _)| *l == Some(0)))
        }),
        (
            AtCreated(Cheat::Item {
                item: ItemId::BLINK_DAGGER,
            }),
            |v, _| has_item(h1(v), ItemId::BLINK_DAGGER),
        ),
        (AtCreated(Cheat::RemoveHero), |v, _| {
            v.player(SlotId(1)).is_none()
        }),
        (Typed("-spawncreeps"), |v, _| count_lane_creeps(v) > 0),
        (Typed("-killcreeps"), |v, _| count_lane_creeps(v) == 0),
        (Typed("-disablecreepspawn"), |v, sent| {
            assert_eq!(count_lane_creeps(v), 0);
            v.game_tick().index() >= sent.index() + rules::WAVE_PERIOD_TICKS + 5
        }),
        (Typed("-enablecreepspawn"), |v, _| count_lane_creeps(v) > 0),
        (Typed("-killcreeps"), |v, _| {
            count_lane_creeps(v) == 0 && count_neutrals(v) == 0
        }),
        (Typed("-spawnneutrals"), |v, _| count_neutrals(v) > 0),
        (Typed("-wtf"), |v, _| {
            h0(v).is_some_and(|h| h.abilities.iter().all(|a| a.mana_cost == Some(0)))
        }),
        (Typed("-unwtf"), |v, _| {
            h0(v).is_some_and(|h| {
                h.abilities
                    .iter()
                    .any(|a| a.mana_cost.is_some_and(|c| c > 0))
            })
        }),
        (
            Button(Cheat::SetPools {
                health: 40,
                mana: 40,
            }),
            |v, _| h0(v).is_some_and(|h| h.hp * 100 <= h.max_hp * 41),
        ),
        (
            Button(Cheat::Restore {
                health_bp: 3_500,
                mana_bp: 3_500,
                ticks: dotaoss_proto::Ticks::new(30),
            }),
            |v, _| {
                h0(v)
                    .is_some_and(|h| h.hp * 100 >= h.max_hp * 74 && h.mana * 100 >= h.max_mana * 74)
            },
        ),
        (Typed("-refresh"), |v, _| {
            h0(v).is_some_and(|h| h.hp == h.max_hp)
        }),
        (Typed("-teleport"), |v, _| {
            h0(v).is_some_and(|h| h.pos.within(demo_spot(), Fixed::from_int(400)))
        }),
        (Typed("-respawn"), |v, _| {
            let home = dotaoss_core::fountain_landing_aim(map_of(MapId(1)), Team::Radiant);
            h0(v).is_some_and(|h| h.pos.within(home, Fixed::from_int(400)))
        }),
        (Typed("-invulnerable"), |v, _| {
            h0(v).is_some_and(|h| h.statuses.bits & StatusFlags::INVULNERABLE != 0)
        }),
        (
            Button(Cheat::Stun {
                target: Target::None,
                ticks: dotaoss_proto::Ticks::new(60),
            }),
            |v, _| h0(v).is_some_and(|h| h.statuses.bits & StatusFlags::STUNNED != 0),
        ),
        (Button(Cheat::TimeOfDay { night: true }), |v, _| {
            v.clock.is_some_and(|c| !c.day.is_zero())
        }),
        (
            Button(Cheat::CreateCreeps {
                enemy: true,
                at: demo_spot(),
            }),
            |v, _| count_lane_creeps(v) > 0,
        ),
        (Typed("-suicide"), |v, _| {
            !p0(v).respawn_left.is_zero() && p0(v).deaths == 1
        }),
        (Typed("-resetbuyback"), |v, _| {
            p0(v)
                .buyback
                .is_some_and(|b| b.ready_at > dotaoss_proto::Tick::ZERO)
        }),
        (Button(Cheat::ResetHero), |v, _| {
            p0(v).level == 1
                && p0(v)
                    .gold
                    .is_some_and(|g| (rules::STARTING_GOLD..=rules::STARTING_GOLD + 1).contains(&g))
        }),
        (
            Button(Cheat::Destroy {
                target: Target::None,
            }),
            |v, _| !p0(v).respawn_left.is_zero(),
        ),
    ]
}

#[test]
fn every_command_does_what_dotas_does_and_the_replay_keeps_them() {
    let (mut s, [rad]) = TestServer::builder()
        .map(MapId(1))
        .with_replay_parity()
        .seats([Seat::rad(HeroId::SHADOW_FIEND)])
        .build();

    let steps = all_cheat_steps();
    for (idx, (asked, holds)) in steps.iter().enumerate() {
        let cheat = cheat_from_ask(asked);
        let aimed = matches!(asked, AtCreated(_))
            .then(|| s.view_of(rad).player(SlotId(1)).and_then(|p| p.unit))
            .flatten();
        let sent_tick = s.view_of(rad).game_tick();
        s.step_seat_orders(&[(
            rad,
            IssuedOrder {
                unit: aimed,
                ..IssuedOrder::hero(Order::Cheat { cheat })
            },
        )]);
        s.wait_until(45.s(), &format!("cheat step #{idx} holds"), |s| {
            holds(s.session(rad).current().unwrap(), sent_tick)
        });
    }

    let records = s.replay_records();
    let started = records.iter().find_map(|r| match r {
        ReplayRecord::Msg(ServerMsg::MatchStart { info }) => Some(info.cheats),
        _ => None,
    });
    assert_eq!(started, Some(true));

    let recorded: Vec<Cheat> = records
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
    let expected: Vec<Cheat> = steps.iter().map(|(ask, _)| cheat_from_ask(ask)).collect();
    assert_eq!(recorded, expected);

    let seen_levels: Vec<_> = records
        .iter()
        .filter_map(|r| match r {
            ReplayRecord::Msg(ServerMsg::Spectate(full)) => created_ability_levels(&full.view),
            _ => None,
        })
        .collect();
    assert!(
        seen_levels
            .iter()
            .any(|book| book.iter().all(|(l, cap)| *l == Some(*cap)))
    );
    assert!(
        seen_levels
            .iter()
            .any(|book| book.iter().all(|(l, _)| *l == Some(0)))
    );
}

#[test]
fn a_match_without_cheats_refuses_every_command() {
    let (mut s, rad) = map1_solo(false);
    for (idx, (asked, _)) in all_cheat_steps().iter().enumerate() {
        let cheat = cheat_from_ask(asked);
        assert_eq!(
            s.step_seat_orders_raw(&[(rad, IssuedOrder::hero(Order::Cheat { cheat }))])[0],
            [RejectReason::NoCheats],
            "step #{idx}"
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
                Seat::rad(HeroId::SHADOW_FIEND),
                Seat::dire(HeroId::SHADOW_FIEND),
            ])
            .build();
        s.hero(rad).move_to(mid);
        s.hero(dire).move_to(mid);
        s.wait_until(30.s(), "Radiant sees Dire at mid", |s| {
            s.entity_of(rad, dire).is_some()
        });
        let dire_id = s.entity_of(rad, dire).unwrap();
        for order in orders {
            assert_eq!(
                s.step_seat_orders_raw(&[(
                    rad,
                    IssuedOrder {
                        unit: Some(dire_id),
                        ..IssuedOrder::hero(order)
                    }
                )])[0],
                [RejectReason::NotYourUnit],
                "cheats={cheats}, {order:?}"
            );
        }
    }
}

#[test]
fn setup_cheats_reject_out_of_range_values() {
    let dmg = |amount| Cheat::Damage {
        target: Target::None,
        amount,
        kind: DamageKind::Pure,
    };
    let bkb = |ticks| Cheat::SpellImmunity {
        target: Target::None,
        ticks,
    };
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
        dmg(0),
        dmg(1001),
        dmg(u16::MAX),
        bkb(dotaoss_proto::Ticks::ZERO),
        bkb(dotaoss_proto::Ticks::new(u32::MAX)),
    ];
    let (mut s, rad) = map1_solo(true);
    for cheat in bad_cheats {
        assert_eq!(
            s.step_seat_orders_raw(&[(rad, IssuedOrder::hero(Order::Cheat { cheat }))])[0],
            [RejectReason::BadCheat],
            "{cheat:?}"
        );
    }
}

#[test]
fn setup_cheats_rejected_when_cheats_disabled() {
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
            ticks: dotaoss_proto::Ticks::new(1),
        },
    ];
    let (mut s, rad) = map1_solo(false);
    let (init_effects, init_statuses) = (s.view(rad).effects.clone(), s.view(rad).statuses);
    for cheat in valid_cheats {
        assert_eq!(
            s.step_seat_orders_raw(&[(rad, IssuedOrder::hero(Order::Cheat { cheat }))])[0],
            [RejectReason::NoCheats],
            "{cheat:?}"
        );
    }
    let hero = s.view(rad);
    assert_eq!((hero.hp, hero.mana), (hero.max_hp, hero.max_mana));
    assert_eq!(
        (&hero.effects, hero.statuses),
        (&init_effects, init_statuses)
    );
}

#[test]
fn fountain_invulnerable_persists_across_buy_learn_swap_and_glyph() {
    let (mut s, [axe, sven]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([Seat::rad(HeroId::AXE).gold(2000), Seat::dire(HeroId::SVEN)])
        .build();
    s.advance(271.s());
    s.hero(sven).destroy(axe);
    s.wait_for_death(axe, 1.s());
    s.hero(axe).respawn();
    s.wait_for_respawn(axe, 1.s());
    s.expect_status(axe, StatusFlags::INVULNERABLE);
    s.hero(axe).buy(ItemId::IRON_BRANCH).order(Order::Learn {
        slot: AbilitySlot(0),
    });
    let br = s.view(axe).slot_of(ItemId::IRON_BRANCH).unwrap();
    s.hero(axe)
        .order(Order::Swap {
            from: br,
            to: ItemSlot(4),
        })
        .order(Order::Glyph);
    s.expect_status(axe, StatusFlags::INVULNERABLE);
}

#[test]
fn dire_fountain_rejuvenation_aura_reaches_1340u() {
    let (mut s, [_, sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST),
    ])
    .build();
    let df = s.unit_view(s.fountain(sven, Team::Dire)).pos;
    s.hero(sven).at(df + pt(-947, -947));
    s.advance(400.ms());
    s.expect_effect(sven, EffectId::FOUNTAIN);
}
