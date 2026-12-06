//! Dota 7.42a parity and simulation/replay contract RED E2E tests (part s06).

#![allow(clippy::too_many_lines, clippy::float_arithmetic)]

mod common;

use bota_core::{
    DOTA_ID, NeutralAbility, NeutralKind, WATER_BUBBLE_EFFECT, item_by_key, map_of, rosters_of,
};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, Fixed, HeroId, Inflictor, ItemId,
    ItemSlot, Order, OutgoingOrder, ReplayRecord, ServerMsg, SlotId, StatusFlags, TalentSlot,
    Target, Team, UnitKind, UnitView, Vec2, WorldView,
};
use bota_replay::project::TeamProjector;
use bota_server::{game::OrderDelay, local::LocalMatch};

const ARENA: Vec2 = Vec2::from_ints(8000, 5000);
const OPEN_MID: Vec2 = Vec2::from_ints(8400, 8400);

fn item(key: &str) -> ItemId {
    item_by_key(key).unwrap_or_else(|| panic!("fixture: unknown item key {key}"))
}

fn has_effect(unit: &UnitView, id: EffectId) -> bool {
    unit.effects.iter().any(|effect| effect.id == id)
}

fn has_status(unit: &UnitView, flag: u32) -> bool {
    unit.statuses.bits & flag != 0
}

struct Match {
    game: LocalMatch,
    views: Vec<WorldView>,
    events: Vec<Vec<EventKind>>,
    start: Option<ServerMsg>,
}

impl Match {
    fn new(picks: &[(Team, HeroId)], seed: u8) -> Self {
        Self::start(picks, seed, false, false)
    }

    fn with_neutrals(picks: &[(Team, HeroId)], seed: u8) -> Self {
        Self::start(picks, seed, true, false)
    }

    fn recorded(picks: &[(Team, HeroId)], seed: u8) -> Self {
        Self::start(picks, seed, false, true)
    }

    fn start(picks: &[(Team, HeroId)], seed: u8, neutral_items: bool, recorded: bool) -> Self {
        let teams: Vec<_> = picks.iter().map(|&(team, _)| team).collect();
        let mut config = common::match_config(DOTA_ID, &teams);
        for (pick, &(_, hero)) in config.picks.iter_mut().zip(picks) {
            pick.hero = hero;
        }
        config.master_key = [seed; 32];
        config.immortal_heroes = false;
        config.neutral_items = neutral_items;
        let delays = vec![OrderDelay::NONE; picks.len()];
        let start = Some(ServerMsg::MatchStart {
            info: config.info(),
        });
        let (game, streams) = if recorded {
            LocalMatch::new_recorded(&config, &delays)
        } else {
            LocalMatch::new(&config, &delays)
        }
        .expect("fixture: match starts");
        let mut fixture = Self {
            game,
            views: vec![WorldView::default(); picks.len()],
            events: vec![Vec::new(); picks.len()],
            start,
        };
        fixture.record(streams);
        fixture.cheat(0, Cheat::CreepSpawning { on: false });
        fixture
    }

    fn record(&mut self, streams: Vec<Vec<ServerMsg>>) {
        for (seat, stream) in streams.into_iter().enumerate() {
            for message in stream {
                match message {
                    ServerMsg::Snapshot { view } => self.views[seat] = view,
                    ServerMsg::Events { events, .. } => self.events[seat].extend(events),
                    ServerMsg::OrderRejected { reason, .. } => {
                        panic!("fixture: seat {seat} order rejected with {reason:?}");
                    }
                    _ => {}
                }
            }
        }
    }

    fn issue(&mut self, seat: usize, unit: Option<EntityId>, order: Order) {
        self.issue_together(&[(seat, unit, order)]);
    }

    fn try_issue(&mut self, seat: usize, unit: Option<EntityId>, order: Order) -> bool {
        let tick = self.game.tick();
        let outgoing = OutgoingOrder {
            seq: tick,
            seen: tick,
            unit,
            order,
            queue: false,
        };
        let mut orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
        orders[seat] = std::slice::from_ref(&outgoing);
        let streams = self.game.step(&orders).expect("order steps the match");
        let rejected = streams[seat]
            .iter()
            .any(|msg| matches!(msg, ServerMsg::OrderRejected { .. }));
        if !rejected {
            self.record(streams);
        } else {
            for (s, stream) in streams.into_iter().enumerate() {
                for msg in stream {
                    match msg {
                        ServerMsg::Snapshot { view } => self.views[s] = view,
                        ServerMsg::Events { events, .. } => self.events[s].extend(events),
                        _ => {}
                    }
                }
            }
        }
        !rejected
    }

    fn issue_together(&mut self, commands: &[(usize, Option<EntityId>, Order)]) {
        let tick = self.game.tick();
        let outgoing: Vec<_> = commands
            .iter()
            .map(|&(_, unit, order)| OutgoingOrder {
                seq: tick,
                seen: tick,
                unit,
                order,
                queue: false,
            })
            .collect();
        let mut orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
        for (&(seat, _, _), order) in commands.iter().zip(&outgoing) {
            orders[seat] = std::slice::from_ref(order);
        }
        let streams = self.game.step(&orders).expect("order steps the match");
        for &(seat, unit, order) in commands {
            let refusal = streams[seat].iter().find_map(|msg| match msg {
                ServerMsg::OrderRejected { reason, .. } => Some(reason),
                _ => None,
            });
            assert_eq!(
                refusal, None,
                "fixture rejected {order:?} from seat {seat}, unit {unit:?}"
            );
        }
        self.record(streams);
    }

    fn cheat(&mut self, seat: usize, cheat: Cheat) {
        self.issue(seat, None, Order::Cheat { cheat });
    }

    fn place(&mut self, seat: usize, at: Vec2) {
        self.cheat(seat, Cheat::Teleport { at });
        self.issue(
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
            let streams = self.game.step(&orders).expect("idle step");
            self.record(streams);
        }
    }

    fn until(&mut self, ticks: u32, ready: impl Fn(&Self) -> bool) {
        for _ in 0..ticks {
            if ready(self) {
                return;
            }
            self.advance(1);
        }
        assert!(
            ready(self),
            "fixture condition did not occur within {ticks} ticks"
        );
    }

    fn clear_events(&mut self) {
        for list in &mut self.events {
            list.clear();
        }
    }

    fn hero_as_seen_by(&self, viewer: usize, owner: usize) -> Option<&UnitView> {
        let owner = SlotId(u8::try_from(owner).expect("seat slot"));
        self.views[viewer]
            .units
            .iter()
            .find(|u| u.kind == UnitKind::Hero && !u.is_illusion && u.owner == Some(owner))
    }

    fn hero(&self, seat: usize) -> &UnitView {
        self.hero_as_seen_by(seat, seat).expect("own hero in view")
    }

    fn player(&self, viewer: usize, slot: usize) -> &bota_proto::PlayerView {
        let slot = SlotId(u8::try_from(slot).expect("seat slot"));
        self.views[viewer]
            .players
            .iter()
            .find(|p| p.slot == slot)
            .expect("player in view")
    }

    fn ability_slot(&self, seat: usize, ability: AbilityId) -> AbilitySlot {
        let slot = self
            .hero(seat)
            .abilities
            .iter()
            .position(|known| known.id == ability)
            .unwrap_or_else(|| panic!("fixture: seat {seat} has no {ability:?}"));
        AbilitySlot(u8::try_from(slot).expect("ability slot"))
    }

    fn unit_ability_slot(&self, viewer: usize, unit: EntityId, ability: AbilityId) -> AbilitySlot {
        let u = self.views[viewer]
            .unit(unit)
            .expect("fixture: unit in viewer snapshot");
        let slot = u
            .abilities
            .iter()
            .position(|known| known.id == ability)
            .unwrap_or_else(|| panic!("fixture: unit {unit:?} has no {ability:?}"));
        AbilitySlot(u8::try_from(slot).expect("ability slot"))
    }

    fn learn(&mut self, seat: usize, ability: AbilityId) {
        let slot = self.ability_slot(seat, ability);
        self.cheat(seat, Cheat::LearnAbility { slot: slot.0 });
    }

    fn cast(&mut self, seat: usize, ability: AbilityId, target: Target) {
        let slot = self.ability_slot(seat, ability);
        self.issue(seat, None, Order::Cast { slot, target });
    }

    fn give(&mut self, seat: usize, item_id: ItemId) -> ItemSlot {
        self.cheat(seat, Cheat::Item { item: item_id });
        let slot = self
            .hero(seat)
            .items
            .iter()
            .position(|held| held.is_some_and(|it| it.id == item_id))
            .unwrap_or_else(|| panic!("fixture: seat {seat} did not receive {item_id:?}"));
        ItemSlot(u8::try_from(slot).expect("item slot"))
    }

    fn item_slot(&self, seat: usize, item_id: ItemId) -> ItemSlot {
        let slot = self
            .hero(seat)
            .items
            .iter()
            .position(|held| held.is_some_and(|it| it.id == item_id))
            .unwrap_or_else(|| panic!("fixture: seat {seat} has no {item_id:?}"));
        ItemSlot(u8::try_from(slot).expect("item slot"))
    }

    fn use_item(&mut self, seat: usize, item_id: ItemId, target: Target) {
        let slot = self.item_slot(seat, item_id);
        self.issue(seat, None, Order::Use { slot, target });
    }

    fn find_neutral(&mut self, viewer: usize, kind: NeutralKind) -> EntityId {
        self.cheat(0, Cheat::StartGame);
        self.cheat(0, Cheat::SpawnNeutrals);
        let dry_match = |camp: &bota_core::CampDef| {
            rosters_of(camp).any(|(_, roster)| roster.creeps.contains(&kind))
        };
        let has_dry = map_of(DOTA_ID).camps.iter().any(dry_match);
        for camp in map_of(DOTA_ID).camps.iter().filter(|camp| {
            if has_dry {
                dry_match(camp)
            } else {
                camp.flooded
            }
        }) {
            self.place(viewer, camp.pos);
            let pos = self.hero(viewer).pos;
            if let Some(unit) = self.views[viewer]
                .units
                .iter()
                .filter(|u| u.neutral_creep == Some(kind.id()))
                .min_by_key(|u| u.pos.distance_squared(pos))
                .filter(|u| u.pos.within(pos, Fixed::from_int(600)))
            {
                return unit.id;
            }
        }
        panic!("fixture: did not find {kind:?} in any camp");
    }

    fn dominate_neutral(&mut self, seat: usize, kind: NeutralKind, at: Vec2) -> EntityId {
        let creep = self.find_neutral(seat, kind);
        let helm = item("item_helm_of_the_dominator");
        self.give(seat, helm);
        self.use_item(seat, helm, Target::Unit(creep));
        let team = self.hero(seat).team;
        self.until(35, |g| {
            g.views[seat].unit(creep).is_some_and(|u| u.team == team)
        });
        self.issue(
            seat,
            Some(creep),
            Order::Cheat {
                cheat: Cheat::Teleport { at },
            },
        );
        self.issue(
            seat,
            Some(creep),
            Order::Move {
                target: Target::None,
            },
        );
        creep
    }
}

// ---------------------------------------------------------------------------
// Underlord
// ---------------------------------------------------------------------------

#[test]
fn underlord_firestorm_burn_does_not_apply_to_roshan() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::ABYSSAL_UNDERLORD),
            (Team::Dire, HeroId::AXE),
        ],
        7,
    );
    let pit = map_of(DOTA_ID).lairs[0].day;
    game.place(0, pit + Vec2::from_ints(-200, 0));
    game.learn(0, AbilityId::FIRESTORM);
    let roshan = game.views[0]
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Roshan)
        .expect("fixture: Roshan stands in day pit");
    let (roshan_id, roshan_pos) = (roshan.id, roshan.pos);

    game.cast(0, AbilityId::FIRESTORM, Target::Pos(roshan_pos));
    game.advance(45);

    let roshan = game.views[0].unit(roshan_id).expect("Roshan alive");
    assert!(
        !has_effect(roshan, EffectId::FIRESTORM_BURN),
        "Firestorm max-HP% burn debuff must ignore Roshan (patch 7.14/7.27b)"
    );
}

#[test]
fn underlord_shard_firestorm_reduces_burn_duration_and_interval() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::ABYSSAL_UNDERLORD),
            (Team::Dire, HeroId::AXE),
        ],
        7,
    );
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(200, 0));
    game.learn(0, AbilityId::FIRESTORM);
    game.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    let axe_pos = game.hero(1).pos;

    game.cast(0, AbilityId::FIRESTORM, Target::Pos(axe_pos));
    game.until(30, |g| has_effect(g.hero(1), EffectId::FIRESTORM_BURN));

    let burn = game
        .hero(1)
        .effects
        .iter()
        .find(|e| e.id == EffectId::FIRESTORM_BURN)
        .expect("fixture: Firestorm burn applied");
    // Base burn_duration = 2.0s (60 ticks); Shard reduces burn interval & duration by 25% -> 1.5s (45 ticks).
    let total = burn.ticks_total.expect("burn has finite duration");
    assert_eq!(
        total, 45,
        "Shard Firestorm must reduce burn duration by 25% (2.0s -> 1.5s = 45 ticks), got {total} ticks"
    );
}

#[test]
fn underlord_death_keeps_fiends_gate_portals_and_ally_invading_force() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::ABYSSAL_UNDERLORD),
            (Team::Radiant, HeroId::SVEN),
            (Team::Dire, HeroId::AXE),
        ],
        7,
    );
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(80, 0));
    game.place(2, ARENA + Vec2::from_ints(250, 0));
    game.cheat(0, Cheat::Levels { count: 5 });
    game.learn(0, AbilityId::DARK_PORTAL);

    let dest = ARENA + Vec2::from_ints(2200, 0);
    game.cast(0, AbilityId::DARK_PORTAL, Target::Pos(dest));
    game.until(25, |g| {
        g.views[0]
            .units
            .iter()
            .any(|u| u.kind == UnitKind::TwinGate && u.pos.within(ARENA, Fixed::from_int(350)))
    });
    let portal_id = game.views[0]
        .units
        .iter()
        .find(|u| u.kind == UnitKind::TwinGate && u.pos.within(ARENA, Fixed::from_int(350)))
        .expect("fixture: Fiend's Gate entrance portal")
        .id;

    // Ally Sven warps through Fiend's Gate to receive Invading Force (`RAID_BOSS_BUFF`).
    game.issue(
        1,
        None,
        Order::Move {
            target: Target::Unit(portal_id),
        },
    );
    game.until(110, |g| has_effect(g.hero(1), EffectId::RAID_BOSS_BUFF));
    assert!(
        has_effect(game.hero(1), EffectId::RAID_BOSS_BUFF),
        "fixture: Sven received Invading Force buff from Fiend's Gate"
    );

    // Enemy Axe kills Underlord while portals (~16s left) and Sven's buff are still active.
    let ul = game.hero_as_seen_by(2, 0).expect("Underlord visible").id;
    game.cheat(
        2,
        Cheat::Destroy {
            target: Target::Unit(ul),
        },
    );
    game.advance(3);

    assert!(
        game.views[1].unit(portal_id).is_some(),
        "Fiend's Gate portals are indestructible and must survive Underlord's death"
    );
    assert!(
        has_effect(game.hero(1), EffectId::RAID_BOSS_BUFF),
        "allied Invading Force buff must not be stripped when Underlord dies"
    );
}

// ---------------------------------------------------------------------------
// Axe
// ---------------------------------------------------------------------------

#[test]
fn axe_scepter_counter_helix_does_not_reduce_physical_spell_damage() {
    let measure = |with_scepter_stack: bool| {
        let mut game = Match::new(
            &[
                (Team::Radiant, HeroId::AXE),
                (Team::Dire, HeroId::BRISTLEBACK),
            ],
            7,
        );
        game.place(0, ARENA);
        game.place(1, ARENA + Vec2::from_ints(120, 0));
        game.learn(0, AbilityId::COUNTER_HELIX);
        game.learn(1, AbilityId::QUILL_SPRAY);
        if with_scepter_stack {
            game.cheat(0, Cheat::ToggleUpgrade { scepter: true });
            // Bristleback attacks Axe until Counter Helix triggers and applies the Scepter debuff.
            let axe = game.hero_as_seen_by(1, 0).expect("Axe visible").id;
            game.issue(
                1,
                None,
                Order::Attack {
                    target: Target::Unit(axe),
                },
            );
            game.until(300, |g| {
                has_effect(g.hero(1), EffectId::COUNTER_HELIX_DAMAGE_REDUCTION)
            });
            game.issue(
                1,
                None,
                Order::Move {
                    target: Target::None,
                },
            );
            game.cheat(
                0,
                Cheat::SetPools {
                    health: 100,
                    mana: 100,
                },
            );
            game.advance(2);
        }
        game.clear_events();
        let axe_id = game.hero(0).id;
        game.cast(1, AbilityId::QUILL_SPRAY, Target::None);
        game.advance(10);
        game.events[0]
            .iter()
            .find_map(|e| match e {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: Some(Inflictor::Ability(AbilityId::QUILL_SPRAY)),
                    ..
                } if *target == axe_id => Some(*amount),
                _ => None,
            })
            .expect("fixture: Quill Spray damaged Axe")
    };

    let baseline = measure(false);
    let with_debuff = measure(true);
    assert_eq!(
        with_debuff, baseline,
        "Scepter Counter Helix reduces only total attack damage to Axe, not Physical spell damage (Quill Spray: baseline={baseline}, debuffed={with_debuff})"
    );
}

// ---------------------------------------------------------------------------
// Bounty Hunter
// ---------------------------------------------------------------------------

#[test]
fn bounty_hunter_track_debuff_is_hidden_from_enemies() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::BOUNTY_HUNTER),
            (Team::Dire, HeroId::AXE),
        ],
        7,
    );
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(350, 0));
    game.cheat(0, Cheat::Levels { count: 5 });
    game.learn(0, AbilityId::TRACK);

    let axe = game.hero_as_seen_by(0, 1).expect("Axe visible").id;
    game.cast(0, AbilityId::TRACK, Target::Unit(axe));
    game.until(20, |g| {
        g.hero_as_seen_by(0, 1)
            .is_some_and(|u| has_effect(u, EffectId::BOUNTY_HUNTER_TRACK))
    });

    assert!(
        !has_effect(game.hero(1), EffectId::BOUNTY_HUNTER_TRACK),
        "Track debuff must only be visible to Bounty Hunter's team, never to the tracked enemy's team"
    );
}

#[test]
fn bounty_hunter_track_pays_bonus_gold_when_tracked_enemy_is_denied() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::BOUNTY_HUNTER),
            (Team::Radiant, HeroId::QUEEN_OF_PAIN),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ],
        7,
    );
    game.place(0, OPEN_MID);
    game.place(1, OPEN_MID + Vec2::from_ints(0, 250));
    game.place(2, OPEN_MID + Vec2::from_ints(350, 0));
    game.place(3, OPEN_MID + Vec2::from_ints(450, 0));
    game.cheat(0, Cheat::Levels { count: 5 });
    game.learn(0, AbilityId::TRACK);
    game.learn(1, AbilityId::SHADOW_STRIKE);

    let axe_for_bh = game.hero_as_seen_by(0, 2).expect("Axe visible to BH").id;
    game.cast(0, AbilityId::TRACK, Target::Unit(axe_for_bh));
    game.until(20, |g| {
        g.hero_as_seen_by(0, 2)
            .is_some_and(|u| has_effect(u, EffectId::BOUNTY_HUNTER_TRACK))
    });
    let axe_for_qop = game.hero_as_seen_by(1, 2).expect("Axe visible to QoP").id;
    game.cast(1, AbilityId::SHADOW_STRIKE, Target::Unit(axe_for_qop));
    game.until(30, |g| has_effect(g.hero(2), EffectId::QOP_SHADOW_STRIKE));

    // Park both Radiant heroes well west so neither finishes Axe, and place Dire Sven right next
    // to tracked Axe so Sven's first swing cleanly denies Axe.
    game.place(0, OPEN_MID + Vec2::from_ints(-400, 0));
    game.place(1, OPEN_MID + Vec2::from_ints(-400, 250));
    game.place(2, OPEN_MID + Vec2::from_ints(350, 0));
    game.place(3, OPEN_MID + Vec2::from_ints(430, 0));
    game.issue(
        2,
        None,
        Order::Move {
            target: Target::None,
        },
    );
    game.give(3, item("item_rapier"));
    // 15% HP (~108 HP) is strictly below Shadow Strike's 25% deny threshold (~180 HP), survives
    // any DoT tick before Sven swings, and is one-shot denied by Sven's Rapier attack.
    game.cheat(
        2,
        Cheat::SetPools {
            health: 15,
            mana: 100,
        },
    );
    game.clear_events();
    let gold_before = game.player(0, 0).gold.expect("BH gold");

    let axe_for_sven = game.hero_as_seen_by(3, 2).expect("Axe visible to Sven").id;
    game.issue(
        3,
        None,
        Order::Attack {
            target: Target::Unit(axe_for_sven),
        },
    );
    game.until(45, |g| {
        g.events[3]
            .iter()
            .any(|e| matches!(e, EventKind::Died { denied: true, .. }))
    });

    let gold_after = game.player(0, 0).gold.expect("BH gold");
    // Rank-1 Track self bonus (build 6997 KV bonus_gold_self: 80/160/240) is 80 gold regardless
    // of how the tracked hero died (even when denied).
    let expected_self_gold = bota_core::heroes::bounty_hunter::data::BOUNTY_HUNTER_TRACK_V
        .bonus_gold_self
        .first()
        .int();
    assert!(
        gold_after - gold_before >= expected_self_gold,
        "Bounty Hunter must receive Track bonus gold (+{expected_self_gold}) even when the Tracked enemy is denied (delta={})",
        gold_after - gold_before
    );
}

#[test]
fn bounty_hunter_shuriken_toss_is_disjointable_by_blink() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::BOUNTY_HUNTER),
            (Team::Dire, HeroId::AXE),
        ],
        7,
    );
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(360, 0));
    game.learn(0, AbilityId::SHURIKEN_TOSS);
    let blink = item("item_blink");
    game.give(1, blink);

    let axe = game.hero_as_seen_by(0, 1).expect("Axe visible").id;
    let shuriken = Some(Inflictor::Ability(AbilityId::SHURIKEN_TOSS));
    game.cast(0, AbilityId::SHURIKEN_TOSS, Target::Unit(axe));
    game.until(20, |g| {
        g.views[0]
            .projectiles
            .iter()
            .any(|p| p.inflictor == shuriken)
    });

    game.clear_events();
    let blink_to = game.hero(1).pos + Vec2::from_ints(700, 0);
    game.use_item(1, blink, Target::Pos(blink_to));
    game.advance(45);

    let hit = game.events[1].iter().any(|e| {
        matches!(e, EventKind::Damaged { inflictor, amount, .. } if *inflictor == shuriken && *amount > 0)
    });
    assert!(!hit, "Shuriken Toss must be disjointable by Blink Dagger");
}

// ---------------------------------------------------------------------------
// Death Prophet
// ---------------------------------------------------------------------------

#[test]
fn death_prophet_spirit_siphon_damage_pierces_debuff_immunity() {
    let measure = |bkb_active: bool| {
        let mut game = Match::new(
            &[
                (Team::Radiant, HeroId::DEATH_PROPHET),
                (Team::Dire, HeroId::AXE),
            ],
            7,
        );
        game.place(0, ARENA);
        game.place(1, ARENA + Vec2::from_ints(250, 0));
        game.learn(0, AbilityId::SPIRIT_SIPHON);
        if bkb_active {
            let bkb = item("item_black_king_bar");
            game.give(1, bkb);
            game.use_item(1, bkb, Target::None);
            game.until(10, |g| has_status(g.hero(1), StatusFlags::DEBUFF_IMMUNE));
        }
        game.clear_events();
        let axe = game.hero_as_seen_by(0, 1).expect("Axe visible").id;
        game.cast(0, AbilityId::SPIRIT_SIPHON, Target::Unit(axe));
        game.advance(40);
        game.events[0]
            .iter()
            .filter_map(|e| match e {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: Some(Inflictor::Ability(AbilityId::SPIRIT_SIPHON)),
                    ..
                } if *target == axe => Some(*amount),
                _ => None,
            })
            .sum::<i32>()
    };

    let normal = measure(false);
    let through_bkb = measure(true);
    // In Dota 7.42a (batch5 S06-10b), Spirit Siphon pierces Debuff Immunity
    // (SPELL_IMMUNITY_ENEMIES_YES) while still taking BKB's multiplicative +60% Magic Resistance
    // (base 25% -> 70% MR: 6.25 * 0.75 = 4.6875 -> 5/beat * 4 = 20 vs 6.25 * 0.30 = 1.875 -> 2/beat * 4 = 8).
    assert_eq!(
        normal, 20,
        "fixture: Spirit Siphon baseline damage on 25% MR Axe"
    );
    assert_eq!(
        through_bkb, 8,
        "Spirit Siphon pierces Debuff Immunity and deals Magical damage reduced by BKB's 60% Magic Resistance (normal={normal}, bkb={through_bkb})"
    );
}

#[test]
fn death_prophet_witchcraft_return_heal_scales_from_actual_damage_dealt() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::DEATH_PROPHET),
            (Team::Dire, HeroId::AXE),
        ],
        7,
    );
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(500, 0));
    game.cheat(0, Cheat::Levels { count: 14 });
    game.give(0, item("item_rapier"));
    let pavise = item("item_pavise");
    game.give(1, pavise);
    game.cheat(
        0,
        Cheat::SetPools {
            health: 30,
            mana: 100,
        },
    );

    let axe_for_dp = game.hero_as_seen_by(0, 1).expect("Axe visible").id;
    let axe_self = game.hero(1).id;
    game.issue(
        0,
        None,
        Order::Attack {
            target: Target::Unit(axe_for_dp),
        },
    );
    // Wait until DP's attack lands (spawning the Witchcraft ghost in flight toward Axe),
    // then immediately stop DP and pop Pavise (300 physical barrier) on Axe BEFORE the ghost hits.
    game.until(60, |g| {
        g.events[0].iter().any(|e| {
            matches!(
                e,
                EventKind::Damaged {
                    target,
                    inflictor: None,
                    ..
                } if *target == axe_for_dp
            )
        })
    });
    game.issue(
        0,
        None,
        Order::Move {
            target: Target::None,
        },
    );
    game.use_item(1, pavise, Target::Unit(axe_self));
    game.advance(1);
    let axe_hp_before_ghost = game.hero(1).hp;

    // Step tick-by-tick while the Witchcraft ghost strikes Axe's Pavise barrier (0 HP damage dealt)
    // and flies back to Death Prophet.
    let mut prev_dp_hp = game.hero(0).hp;
    let mut max_tick_heal = 0i32;
    let mut witchcraft_healed = 0i32;
    let mut ghost_hit_zero_damage = false;
    for _ in 0..90 {
        game.clear_events();
        game.advance(1);
        for ev in &game.events[0] {
            if let EventKind::Healed {
                inflictor: Some(Inflictor::Ability(AbilityId::WITCHCRAFT)),
                amount,
                ..
            } = *ev
            {
                witchcraft_healed += amount;
            }
        }
        let dp_hp = game.hero(0).hp;
        max_tick_heal = max_tick_heal.max(dp_hp - prev_dp_hp);
        prev_dp_hp = dp_hp;
        if game
            .hero(1)
            .barriers
            .iter()
            .any(|b| b.remaining < b.maximum)
        {
            ghost_hit_zero_damage = true;
        }
    }
    assert!(
        ghost_hit_zero_damage,
        "fixture: Witchcraft ghost struck Axe's Pavise barrier"
    );
    assert!(
        game.hero(1).hp >= axe_hp_before_ghost,
        "fixture: Pavise barrier absorbed 100% of Witchcraft ghost physical damage (0 HP dealt)"
    );
    assert_eq!(
        witchcraft_healed, 0,
        "Witchcraft return heal must be 0 when barrier absorbs 100% of ghost damage (got healed={witchcraft_healed}, max_tick_heal={max_tick_heal})"
    );
    // Passive HP regen is <= 2 HP/tick; pre-mitigation bug heals DP by +30..+80 HP in a single tick.
    assert!(
        max_tick_heal <= 3,
        "Witchcraft return heal must scale from actual damage dealt (0 through Pavise barrier), not pre-mitigation rolled damage (max single-tick DP HP jump={max_tick_heal})"
    );
}

// ---------------------------------------------------------------------------
// Drow Ranger
// ---------------------------------------------------------------------------

#[test]
fn drow_ranger_multishot_scales_from_base_attack_damage_not_bonus_damage() {
    let measure = |with_relic: bool| {
        let mut game = Match::new(
            &[
                (Team::Radiant, HeroId::DROW_RANGER),
                (Team::Dire, HeroId::AXE),
            ],
            7,
        );
        game.place(0, ARENA);
        game.place(1, ARENA + Vec2::from_ints(350, 0));
        game.learn(0, AbilityId::MULTISHOT);
        if with_relic {
            game.give(0, item("item_relic"));
        }
        game.clear_events();
        let axe = game.hero_as_seen_by(0, 1).expect("Axe visible");
        let (axe_id, axe_pos) = (axe.id, axe.pos);
        game.cast(0, AbilityId::MULTISHOT, Target::Pos(axe_pos));
        game.advance(40);
        game.events[0]
            .iter()
            .find_map(|e| match e {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: Some(Inflictor::Ability(AbilityId::MULTISHOT)),
                    ..
                } if *target == axe_id => Some(*amount),
                _ => None,
            })
            .expect("fixture: Multishot arrow hit Axe")
    };

    let base_dmg = measure(false);
    let with_relic_dmg = measure(true);
    assert_eq!(
        with_relic_dmg, base_dmg,
        "Multishot scales from base attack damage only; Sacred Relic (+60 green bonus damage) must not increase arrow damage (base={base_dmg}, relic={with_relic_dmg})"
    );
}

#[test]
fn drow_ranger_glacier_blocks_movement_in_front_not_behind() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::DROW_RANGER),
            (Team::Dire, HeroId::AXE),
        ],
        7,
    );
    game.place(0, OPEN_MID);
    // Face Drow due East by stepping briefly East, then stopping.
    game.issue(
        0,
        None,
        Order::Move {
            target: Target::Pos(OPEN_MID + Vec2::from_ints(200, 0)),
        },
    );
    game.advance(6);
    game.issue(
        0,
        None,
        Order::Move {
            target: Target::None,
        },
    );
    let drow_pos = game.hero(0).pos;

    game.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    game.cast(0, AbilityId::GLACIER, Target::None);
    game.advance(3);

    // Place enemy Axe 260 units East (IN FRONT of Drow) and order him to walk straight West onto Drow.
    let front_start = drow_pos + Vec2::from_ints(260, 0);
    game.place(1, front_start);
    game.issue(
        1,
        None,
        Order::Move {
            target: Target::Pos(drow_pos),
        },
    );
    game.advance(35);
    let front_end = game.hero(1).pos;

    // The front wall of Glacier sits in front of Drow (~155u East) and must block Axe from reaching Drow.
    assert!(
        !front_end.within(drow_pos, Fixed::from_int(80)),
        "Glacier ice wall must stand IN FRONT of Drow (East) and block Axe from walking through from {front_start:?} to {drow_pos:?}, but Axe walked to {front_end:?}"
    );

    // Behind Drow (West) is open: Axe placed 260u West can walk straight up to Drow unobstructed.
    let back_start = drow_pos - Vec2::from_ints(260, 0);
    game.place(1, back_start);
    game.issue(
        1,
        None,
        Order::Move {
            target: Target::Pos(drow_pos),
        },
    );
    game.advance(35);
    let back_end = game.hero(1).pos;
    assert!(
        back_end.within(drow_pos, Fixed::from_int(80)),
        "Glacier must NOT block movement BEHIND Drow (West): started at {back_start:?}, ended at {back_end:?}, drow at {drow_pos:?}"
    );
}

#[test]
fn drow_ranger_glacier_high_ground_damage_bonus_requires_elevation_advantage() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::DROW_RANGER),
            (Team::Dire, HeroId::AXE),
        ],
        7,
    );
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(350, 0));
    game.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    let base_damage = game.hero(0).attack_damage;

    // Cast Glacier: both Drow and Axe stand on Glacier (same elevation) or Drow's raw attack damage
    // must NOT get an unconditional +25% stat buff against targets at equal/higher elevation.
    game.cast(0, AbilityId::GLACIER, Target::None);
    game.advance(3);
    // Place Axe directly onto Drow's Glacier hilltop (equal elevation).
    let drow_pos = game.hero(0).pos;
    game.place(1, drow_pos + Vec2::from_ints(60, 0));
    game.clear_events();
    let axe = game.hero_as_seen_by(0, 1).expect("Axe visible").id;
    game.issue(
        0,
        None,
        Order::Attack {
            target: Target::Unit(axe),
        },
    );
    game.until(45, |g| {
        g.events[0]
            .iter()
            .any(|e| matches!(e, EventKind::Damaged { target, .. } if *target == axe))
    });
    let hit = game.events[0]
        .iter()
        .find_map(|e| match e {
            EventKind::Damaged { target, amount, .. } if *target == axe => Some(*amount),
            _ => None,
        })
        .expect("fixture: Drow hit Axe");

    // Axe's armor mitigates Drow's base_damage; if Glacier gave +25% unconditional damage,
    // `game.hero(0).attack_damage` is inflated by 25% above `base_damage`.
    assert_eq!(
        game.hero(0).attack_damage,
        base_damage,
        "Glacier's +25% high-ground damage bonus must apply only when attacking targets below Drow, not unconditionally to sheet damage (base={base_damage}, sheet={}, hit={hit})",
        game.hero(0).attack_damage
    );

    // Move Axe OFF the Glacier onto lower ground (350u east): Drow now has elevation advantage and deals ~+25% more.
    game.place(1, drow_pos + Vec2::from_ints(350, 0));
    game.clear_events();
    let axe = game.hero_as_seen_by(0, 1).expect("Axe visible").id;
    game.issue(
        0,
        None,
        Order::Attack {
            target: Target::Unit(axe),
        },
    );
    game.until(45, |g| {
        g.events[0]
            .iter()
            .any(|e| matches!(e, EventKind::Damaged { target, .. } if *target == axe))
    });
    let low_ground_hit = game.events[0]
        .iter()
        .find_map(|e| match e {
            EventKind::Damaged { target, amount, .. } if *target == axe => Some(*amount),
            _ => None,
        })
        .expect("fixture: Drow hit lower-ground Axe");
    assert!(
        low_ground_hit > hit,
        "Glacier must grant +25% bonus damage when attacking a lower-ground target (same_elev_hit={hit}, low_ground_hit={low_ground_hit})"
    );
}

// Earthshaker
// ---------------------------------------------------------------------------

#[test]
fn earthshaker_enchant_totem_does_not_grant_true_strike() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::EARTHSHAKER),
            (Team::Dire, HeroId::WINDRUNNER),
        ],
        7,
    );
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(120, 0));
    game.learn(0, AbilityId::ENCHANT_TOTEM);
    game.learn(1, AbilityId::WINDRUN);

    game.cast(0, AbilityId::ENCHANT_TOTEM, Target::None);
    game.cast(1, AbilityId::WINDRUN, Target::None);
    game.until(20, |g| {
        has_effect(g.hero(0), EffectId::ENCHANT_TOTEM) && has_effect(g.hero(1), EffectId::WINDRUN)
    });

    game.clear_events();
    let wr = game.hero_as_seen_by(0, 1).expect("Windranger visible").id;
    game.issue(
        0,
        None,
        Order::Attack {
            target: Target::Unit(wr),
        },
    );
    game.until(60, |g| {
        g.events[0].iter().any(|e| {
            matches!(
                e,
                EventKind::Missed { target, .. } | EventKind::Damaged { target, .. }
                    if *target == wr
            )
        })
    });

    let missed = game.events[0]
        .iter()
        .any(|e| matches!(e, EventKind::Missed { target, .. } if *target == wr));
    assert!(
        missed,
        "Enchant Totem lost True Strike in 7.29 and must miss against 100% evasion (Windrun)"
    );
    assert!(
        has_effect(game.hero(0), EffectId::ENCHANT_TOTEM),
        "Enchant Totem must not be consumed when the attack misses"
    );
}

#[test]
fn earthshaker_slugger_does_not_trigger_on_plain_auto_attack_kills() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::EARTHSHAKER),
            (Team::Dire, HeroId::AXE),
        ],
        7,
    );
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(320, 0));
    game.cheat(
        0,
        Cheat::CreateCreeps {
            enemy: true,
            at: ARENA + Vec2::from_ints(120, 0),
        },
    );
    let creep = game.views[0]
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
        .expect("fixture: Dire melee creep")
        .id;
    // Lower creep HP so a single plain auto-attack kills it (no Enchant Totem, no spells learned).
    game.cheat(
        0,
        Cheat::Damage {
            target: Target::Unit(creep),
            amount: 500,
            kind: bota_proto::DamageKind::Pure,
        },
    );
    game.clear_events();
    let axe_id = game.hero(1).id;
    let axe_hp_before = game.hero(1).hp;

    game.issue(
        0,
        None,
        Order::Attack {
            target: Target::Unit(creep),
        },
    );
    game.until(60, |g| g.views[0].unit(creep).is_none());
    game.advance(30);

    assert_eq!(
        game.hero(1).hp,
        axe_hp_before,
        "Slugger triggers only on kills with Enchant Totem or Earthshaker's abilities, not plain auto-attack kills (Axe HP {axe_hp_before} -> {})",
        game.hero(1).hp
    );
    let slugger_hit = game.events[1]
        .iter()
        .any(|e| matches!(e, EventKind::Damaged { target, .. } if *target == axe_id));
    assert!(
        !slugger_hit,
        "plain auto-attack creep kill must deal zero Slugger damage to behind enemy hero"
    );
}

// ---------------------------------------------------------------------------
// Kunkka
// ---------------------------------------------------------------------------

#[test]
fn kunkka_scepter_ghostship_fires_two_forward_cannonballs() {
    let mut game = Match::new(
        &[(Team::Radiant, HeroId::KUNKKA), (Team::Dire, HeroId::AXE)],
        7,
    );
    game.place(0, ARENA);
    // Give Dire sight of Kunkka via an Observer Ward so fog-of-war does not redact the damage inflictor.
    game.place(1, ARENA + Vec2::from_ints(150, 0));
    let ward = item("item_ward_observer");
    game.give(1, ward);
    game.use_item(1, ward, Target::Pos(ARENA + Vec2::from_ints(100, 0)));
    game.advance(5);
    // Crash point is 600u East of Kunkka; place Axe straight ahead at 1300u East (700u past crash,
    // outside ship crash radius 450 and outside port/starboard broadside arcs, right in path of forward cannons).
    let crash = ARENA + Vec2::from_ints(600, 0);
    let forward_spot = ARENA + Vec2::from_ints(1300, 0);
    game.place(1, forward_spot);
    game.cheat(0, Cheat::Levels { count: 5 });
    game.learn(0, AbilityId::GHOSTSHIP);
    game.cheat(0, Cheat::ToggleUpgrade { scepter: true });

    game.clear_events();
    let axe_id = game.hero(1).id;
    game.cast(0, AbilityId::GHOSTSHIP, Target::Pos(crash));
    // Wait long enough for both fleet ships + forward cannonballs to cross 1300u East.
    game.advance(180);

    let hits = game.events[1]
        .iter()
        .filter(|e| {
            matches!(
                e,
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: Some(Inflictor::Ability(AbilityId::GHOSTSHIP)),
                    ..
                } if *target == axe_id && *amount > 0
            )
        })
        .count();
    assert_eq!(
        hits, 4,
        "Aghanim's Scepter Ghostship fleet (2 ships) must fire 2 forward cannonballs each (patch 7.42), hitting enemy ahead of crash point 4 times (saw {hits} hits)"
    );
}

#[test]
fn kunkka_tidal_wave_disarms_without_stunning_spell_or_item_casts() {
    let mut game = Match::new(
        &[(Team::Radiant, HeroId::KUNKKA), (Team::Dire, HeroId::AXE)],
        7,
    );
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(250, 0));
    game.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    let bkb = item("item_black_king_bar");
    game.give(1, bkb);

    let axe_pos = game.hero(1).pos;
    game.cast(0, AbilityId::TIDAL_WAVE, Target::Pos(axe_pos));
    game.until(45, |g| {
        has_effect(g.hero(1), EffectId::TIDAL_WAVE_KNOCKBACK)
    });

    // While dragged by Tidal Wave, enemy must be disarmed (unable to attack) yet NOT stunned,
    // so activating BKB must succeed instead of being rejected as Disabled.
    let bkb_slot = game.item_slot(1, bkb);
    let accepted = game.try_issue(
        1,
        None,
        Order::Use {
            slot: bkb_slot,
            target: Target::None,
        },
    );
    game.advance(3);
    assert!(
        accepted && has_status(game.hero(1), StatusFlags::DEBUFF_IMMUNE),
        "Tidal Wave disarms dragged enemies without stunning them; activating BKB mid-drag must succeed (accepted={accepted})"
    );
}

// ---------------------------------------------------------------------------
// Snapfire
// ---------------------------------------------------------------------------

#[test]
fn snapfire_boomstick_amplifies_abilities_and_ignores_buildings() {
    let scatterblast_dmg_at = |dist: i32| -> i32 {
        let mut game = Match::new(
            &[(Team::Radiant, HeroId::SNAPFIRE), (Team::Dire, HeroId::AXE)],
            7,
        );
        // Level 25 Snapfire: Boomstick threshold_min = 175u (35%), threshold_max = 620u (0%).
        game.cheat(0, Cheat::Levels { count: 24 });
        for _ in 0..4 {
            game.learn(0, AbilityId::SCATTERBLAST);
        }
        game.place(0, ARENA);
        game.place(1, ARENA + Vec2::from_ints(dist, 0));
        let axe = game.hero_as_seen_by(0, 1).expect("Axe visible");
        let (axe_id, axe_pos) = (axe.id, axe.pos);

        game.clear_events();
        game.cast(0, AbilityId::SCATTERBLAST, Target::Pos(axe_pos));
        game.advance(30);
        game.events[0]
            .iter()
            .find_map(|e| match e {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: Some(Inflictor::Ability(AbilityId::SCATTERBLAST)),
                    ..
                } if *target == axe_id => Some(*amount),
                _ => None,
            })
            .expect("fixture: Scatterblast hit Axe")
    };

    // Both 480u and 680u are beyond Scatterblast's 450u point-blank range, but 480u is inside
    // Level 25 Boomstick's 620u threshold (+(620-480)*3500/(620-175) = +1101 bp) while 680u is 0%.
    let dmg_480 = scatterblast_dmg_at(480);
    let dmg_680 = scatterblast_dmg_at(680);
    let expected_480 = (i64::from(dmg_680) * 11_101 / 10_000) as i32;
    assert!(
        (dmg_480 - expected_480).abs() <= 2,
        "Boomstick must amplify Snapfire's abilities by exact linear interpolation inside threshold_max \
         (at 480u got {dmg_480}, expected {expected_480}±2 from 680u base {dmg_680})"
    );

    // Patch 7.41d: Boomstick must not amplify attack damage against enemy buildings.
    let tower_attack_at = |dist: i32| -> i32 {
        let mut game = Match::new(
            &[(Team::Radiant, HeroId::SNAPFIRE), (Team::Dire, HeroId::AXE)],
            7,
        );
        game.cheat(0, Cheat::Levels { count: 24 });
        game.give(0, item("item_dragon_lance"));
        game.give(0, item("item_dragon_lance"));
        game.place(1, ARENA + Vec2::from_ints(2500, 0));
        let tower = game.views[0]
            .units
            .iter()
            .filter(|u| u.team == Team::Dire && u.kind == UnitKind::Tower)
            .min_by_key(|u| (u.pos - ARENA).length_squared())
            .expect("fixture: Dire tower");
        let (tower_id, tower_pos) = (tower.id, tower.pos);
        game.place(0, tower_pos - Vec2::from_ints(dist, 0));
        game.clear_events();
        game.issue(
            0,
            None,
            Order::Attack {
                target: Target::Unit(tower_id),
            },
        );
        for _ in 0..45 {
            game.advance(1);
            if let Some(amount) = game.events[0].iter().find_map(|e| match e {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: None,
                    ..
                } if *target == tower_id && *amount > 0 => Some(*amount),
                _ => None,
            }) {
                return amount;
            }
        }
        panic!("fixture: Snapfire must hit Dire tower from {dist}u");
    };

    let tower_close = tower_attack_at(200);
    let tower_far = tower_attack_at(650);
    assert_eq!(
        tower_close, tower_far,
        "Boomstick must not apply to buildings on matched roll (tower_close={tower_close}, tower_far={tower_far})"
    );
}

#[test]
fn snapfire_scatterblast_initial_width_is_not_widened_by_chasm_stone() {
    let mut game = Match::new(
        &[(Team::Radiant, HeroId::SNAPFIRE), (Team::Dire, HeroId::AXE)],
        7,
    );
    game.place(0, ARENA);
    // Aim due East; stand Axe strictly perpendicular (North) at origin (fwd = 0) at 295u.
    // blast_width_initial = 250 + Axe bound hull (24) = 274 < 295 (must MISS).
    // With Chasm Stone (+40 AoE) wrongly widening initial width -> 290 + 24 = 314 >= 295 (wrongly HITS).
    game.place(1, ARENA + Vec2::from_ints(0, 295));
    game.learn(0, AbilityId::SCATTERBLAST);
    game.give(0, item("item_chasm_stone"));

    game.clear_events();
    let axe_id = game.hero_as_seen_by(0, 1).expect("Axe visible").id;
    game.cast(
        0,
        AbilityId::SCATTERBLAST,
        Target::Pos(ARENA + Vec2::from_ints(600, 0)),
    );
    game.advance(30);

    let hit = game.events[0].iter().any(|e| {
        matches!(
            e,
            EventKind::Damaged {
                target,
                inflictor: Some(Inflictor::Ability(AbilityId::SCATTERBLAST)),
                ..
            } if *target == axe_id
        )
    });
    assert!(
        !hit,
        "Scatterblast blast_width_initial (250) must NOT be widened by Chasm Stone (patch 7.41e)"
    );
}

#[test]
fn snapfire_spit_out_kills_gobbled_creep() {
    let mut game = Match::new(
        &[(Team::Radiant, HeroId::SNAPFIRE), (Team::Dire, HeroId::AXE)],
        7,
    );
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(500, 0));
    game.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    game.cheat(
        0,
        Cheat::CreateCreeps {
            enemy: true,
            at: ARENA + Vec2::from_ints(100, 0),
        },
    );
    let creep = game.views[0]
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
        .expect("fixture: Dire melee creep")
        .id;

    game.cast(0, AbilityId::GOBBLE_UP, Target::Unit(creep));
    game.until(25, |g| {
        g.hero(0)
            .abilities
            .iter()
            .any(|a| a.id == AbilityId::SPIT_CREEP)
    });
    let axe_pos = game.hero(1).pos;
    game.cast(0, AbilityId::SPIT_CREEP, Target::Pos(axe_pos));
    game.advance(90);

    assert!(
        game.views[0].unit(creep).is_none(),
        "Spit Out must kill the gobbled creep on landing, not release it alive"
    );
}

#[test]
fn snapfire_mortimer_kisses_can_be_retargeted_while_channeling() {
    let mut game = Match::new(
        &[(Team::Radiant, HeroId::SNAPFIRE), (Team::Dire, HeroId::AXE)],
        7,
    );
    game.place(0, ARENA);
    game.cheat(0, Cheat::AllVision { on: true });
    let east_spot = ARENA + Vec2::from_ints(900, 0);
    let north_spot = ARENA + Vec2::from_ints(0, 900);
    // Stand Axe at north_spot while initially aiming east_spot.
    game.place(1, north_spot);
    game.cheat(0, Cheat::Levels { count: 5 });
    game.learn(0, AbilityId::MORTIMER_KISSES);

    game.clear_events();
    let axe_id = game.hero(1).id;
    game.cast(0, AbilityId::MORTIMER_KISSES, Target::Pos(east_spot));
    game.until(25, |g| {
        g.hero(0)
            .channel
            .is_some_and(|ch| ch.ability == AbilityId::MORTIMER_KISSES)
    });

    // Re-target Mortimer Kisses toward north_spot via right-click Move while channeling.
    game.issue(
        0,
        None,
        Order::Move {
            target: Target::Pos(north_spot),
        },
    );
    game.advance(180);

    let hit = game.events[1].iter().any(|e| {
        matches!(
            e,
            EventKind::Damaged {
                target,
                inflictor: Some(Inflictor::Ability(AbilityId::MORTIMER_KISSES)),
                ..
            } if *target == axe_id
        )
    });
    assert!(
        hit,
        "Mortimer Kisses must allow re-targeting globs mid-channel via right-click Move toward north_spot"
    );
}

// ---------------------------------------------------------------------------
// Systemic: Lone Druid Spirit Bear (`UnitKind::CreepHero`) hero-class & Reach
// ---------------------------------------------------------------------------

#[test]
fn bounty_hunter_track_can_target_spirit_bear() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::BOUNTY_HUNTER),
            (Team::Dire, HeroId::LONE_DRUID),
        ],
        7,
    );
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(300, 0));
    game.cheat(0, Cheat::Levels { count: 5 });
    game.learn(0, AbilityId::TRACK);
    game.cast(1, AbilityId::SPIRIT_BEAR, Target::None);
    game.until(30, |g| {
        g.views[0]
            .units
            .iter()
            .any(|u| u.kind == UnitKind::CreepHero)
    });
    let bear = game.views[0]
        .units
        .iter()
        .find(|u| u.kind == UnitKind::CreepHero)
        .expect("fixture: Spirit Bear visible")
        .id;

    let slot = game.ability_slot(0, AbilityId::TRACK);
    let _ = game.try_issue(
        0,
        None,
        Order::Cast {
            slot,
            target: Target::Unit(bear),
        },
    );
    game.advance(20);

    let bear_view = game.views[0].unit(bear).expect("Spirit Bear alive");
    assert!(
        has_effect(bear_view, EffectId::BOUNTY_HUNTER_TRACK),
        "Bounty Hunter's Track must be able to target Lone Druid's Spirit Bear as a hero (patch 7.40)"
    );
}

#[test]
fn axe_culling_blade_kill_on_spirit_bear_resets_cooldown_and_grants_buff() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::LONE_DRUID),
        ],
        7,
    );
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(200, 0));
    game.cheat(0, Cheat::Levels { count: 5 });
    game.learn(0, AbilityId::CULLING_BLADE);
    game.cast(1, AbilityId::SPIRIT_BEAR, Target::None);
    game.until(30, |g| {
        g.views[0]
            .units
            .iter()
            .any(|u| u.kind == UnitKind::CreepHero)
    });
    let bear_for_axe = game.views[0]
        .units
        .iter()
        .find(|u| u.kind == UnitKind::CreepHero)
        .expect("fixture: Spirit Bear visible to Axe")
        .id;
    let bear_for_ld = game.views[1]
        .units
        .iter()
        .find(|u| u.kind == UnitKind::CreepHero)
        .expect("fixture: Spirit Bear visible to Lone Druid")
        .id;
    // Place Spirit Bear right beside Axe and drop it below rank-1 Culling Blade threshold (275 HP).
    game.issue(
        1,
        Some(bear_for_ld),
        Order::Cheat {
            cheat: Cheat::Teleport {
                at: ARENA + Vec2::from_ints(120, 0),
            },
        },
    );
    game.issue(
        1,
        Some(bear_for_ld),
        Order::Cheat {
            cheat: Cheat::SetPools {
                health: 5,
                mana: 100,
            },
        },
    );
    game.advance(2);

    game.cast(0, AbilityId::CULLING_BLADE, Target::Unit(bear_for_axe));
    game.until(25, |g| g.views[0].unit(bear_for_axe).is_none());

    let slot = game.ability_slot(0, AbilityId::CULLING_BLADE);
    let cd = game.hero(0).abilities[usize::from(slot.0)].cooldown_left;
    assert_eq!(
        cd, 0,
        "executing Spirit Bear with Culling Blade must reset cooldown (patch 7.40), got cooldown_left={cd}"
    );
    assert!(
        has_effect(game.hero(0), EffectId::CULLING_BLADE_BOOST),
        "executing Spirit Bear with Culling Blade must grant Culling Blade war cry boost"
    );
}

#[test]
fn underlord_atrophy_aura_grants_hero_damage_when_spirit_bear_dies() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::ABYSSAL_UNDERLORD),
            (Team::Dire, HeroId::LONE_DRUID),
        ],
        7,
    );
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(250, 0));
    game.cheat(0, Cheat::Levels { count: 9 });
    game.learn(0, AbilityId::ATROPHY_AURA);
    let atrophy_rank = game
        .hero(0)
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::ATROPHY_AURA)
        .expect("Atrophy Aura slot")
        .level;
    assert_eq!(
        atrophy_rank,
        Some(1),
        "fixture: Atrophy Aura must be rank 1"
    );
    game.cast(1, AbilityId::SPIRIT_BEAR, Target::None);
    game.until(30, |g| {
        g.views[0]
            .units
            .iter()
            .any(|u| u.kind == UnitKind::CreepHero && has_effect(u, EffectId::ATROPHY_AURA_DEBUFF))
    });
    let bear = game.views[0]
        .units
        .iter()
        .find(|u| u.kind == UnitKind::CreepHero)
        .expect("fixture: Spirit Bear visible")
        .id;
    let dmg_before = game.hero(0).attack_damage;

    game.cheat(
        0,
        Cheat::Destroy {
            target: Target::Unit(bear),
        },
    );
    game.advance(3);

    let dmg_after = game.hero(0).attack_damage;
    assert!(
        has_effect(game.hero(0), EffectId::ATROPHY_AURA_DAMAGE),
        "Spirit Bear dying in Atrophy Aura must grant ATROPHY_AURA_DAMAGE buff"
    );
    assert_eq!(
        dmg_after - dmg_before,
        30,
        "Spirit Bear dying in Atrophy Aura must grant hero bonus damage (+30 at rank 1, patch 7.40), got delta={}",
        dmg_after - dmg_before
    );
}

// ---------------------------------------------------------------------------
// Systemic: `push_unit_away` double-scaling knockback_resist & pushing BKB
// ---------------------------------------------------------------------------

#[test]
fn enhancement_tough_knockback_resist_is_not_double_applied_on_gust() {
    let measure_gust_push = |with_tough: bool| -> f64 {
        let mut game = Match::with_neutrals(
            &[
                (Team::Radiant, HeroId::DROW_RANGER),
                (Team::Dire, HeroId::AXE),
            ],
            7,
        );
        if with_tough {
            // Craft Tier 3 with Tough enchantment (level 3 = 40% knockback resistance).
            let tough = item("item_enhancement_tough");
            game.cheat(1, Cheat::SetGameTime { seconds: 1800 });
            for tier in 1..=3u8 {
                game.cheat(1, Cheat::Madstone { amount: 30 });
                let offer = game.events[1]
                    .iter()
                    .rev()
                    .find_map(|e| match e {
                        EventKind::NeutralCrafting(offer) if offer.slot == SlotId(1) => Some(offer),
                        _ => None,
                    })
                    .expect("fixture: Dire neutral crafting offer");
                assert_eq!(offer.offer_tier, Some(tier));
                let ench = if tier == 3 {
                    offer
                        .enchantments
                        .iter()
                        .position(|e| e.item == tough)
                        .unwrap_or_else(|| {
                            panic!(
                                "fixture: tier 3 Tough missing from {:?}",
                                offer.enchantments
                            )
                        })
                } else {
                    0
                };
                game.issue(
                    1,
                    None,
                    Order::CraftNeutral {
                        artifact: 0,
                        enchantment: u8::try_from(ench).expect("enchantment index"),
                    },
                );
            }
            assert_eq!(
                game.hero(1)
                    .neutral
                    .as_ref()
                    .expect("neutral equipped")
                    .enchantment
                    .as_ref()
                    .expect("enchantment equipped")
                    .item,
                tough,
                "fixture: Axe equipped Tier 3 Tough (40% knockback resist)"
            );
        }

        game.place(0, ARENA);
        let start = ARENA + Vec2::from_ints(150, 0);
        game.place(1, start);
        game.learn(0, AbilityId::GUST);

        game.cast(0, AbilityId::GUST, Target::Pos(start));
        game.advance(45);

        ((game.hero(1).pos.x - start.x).raw as f64) / f64::from(Fixed::ONE.raw)
    };

    let clean = measure_gust_push(false);
    let with_tough = measure_gust_push(true);
    let expected = clean * 0.60;
    assert!(
        clean >= 200.0 && (with_tough - expected).abs() <= 2.0,
        "Tier 3 Tough (40% knockback resist) must reduce Gust push_unit_away knockback once to exact 60% \
         (expected {expected:.2}u from clean={clean:.2}u), not twice to 36% (pushed={with_tough:.2}u)"
    );
}

#[test]
fn snapfire_talent_scatterblast_does_not_knock_back_debuff_immune_enemy() {
    let mut game = Match::new(
        &[(Team::Radiant, HeroId::SNAPFIRE), (Team::Dire, HeroId::AXE)],
        7,
    );
    game.place(0, ARENA);
    let start = ARENA + Vec2::from_ints(150, 0);
    game.place(1, start);
    game.cheat(0, Cheat::Levels { count: 19 });
    game.learn(0, AbilityId::SCATTERBLAST);
    game.issue(
        0,
        None,
        Order::LearnTalent {
            talent: TalentSlot(4),
        },
    );
    let bkb = item("item_black_king_bar");
    game.give(1, bkb);
    game.use_item(1, bkb, Target::None);
    game.until(10, |g| has_status(g.hero(1), StatusFlags::DEBUFF_IMMUNE));

    game.cast(0, AbilityId::SCATTERBLAST, Target::Pos(start));
    game.advance(35);

    assert_eq!(
        game.hero(1).pos,
        start,
        "L20 Talent Scatterblast knockback (SPELL_IMMUNITY_ENEMIES_NO) must not displace a Debuff-Immune enemy (start={start:?}, end={:?})",
        game.hero(1).pos
    );
}

// ---------------------------------------------------------------------------
// Items (Buckler, Stormcrafter, Manta Style)
// ---------------------------------------------------------------------------

#[test]
fn buckler_aura_does_not_buff_allied_lane_creeps() {
    let mut game = Match::new(
        &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SVEN)],
        7,
    );
    game.place(0, ARENA);
    game.give(0, item("item_buckler"));
    game.cheat(
        0,
        Cheat::CreateCreeps {
            enemy: false,
            at: ARENA + Vec2::from_ints(120, 0),
        },
    );
    game.advance(10);

    let creep = game.views[0]
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepMelee)
        .expect("fixture: allied melee creep");
    assert!(
        !has_effect(creep, EffectId::BUCKLER_EFFECT),
        "Buckler Aura grants +1 armor only to allied player units (matching Crimson Guard), not lane creeps"
    );
}

#[test]
fn manta_style_shuffles_real_hero_position_across_seeds() {
    let manta = item("item_manta");
    let mut stayed_at_origin = 0usize;
    let mut moved_from_origin = 0usize;
    let mut distinct_positions = std::collections::BTreeSet::new();
    for seed in 1..=24u8 {
        let mut game = Match::new(
            &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SVEN)],
            seed,
        );
        game.place(0, ARENA);
        game.give(0, manta);
        let origin = game.hero(0).pos;
        game.use_item(0, manta, Target::None);
        game.advance(10);
        let pos = game.hero(0).pos;
        distinct_positions.insert((pos.x.raw, pos.y.raw));
        if pos == origin {
            stayed_at_origin += 1;
        } else {
            moved_from_origin += 1;
        }
    }
    assert!(
        stayed_at_origin > 0 && moved_from_origin > 0 && distinct_positions.len() >= 3,
        "Manta Style must shuffle the real hero across all 3 formation spots across seeds (stayed={stayed_at_origin}, moved={moved_from_origin}, distinct={})",
        distinct_positions.len()
    );
}

// ---------------------------------------------------------------------------
// Neutral Units (Ogre Mauler, Satyr Hellcaller, Froglet Mage)
// ---------------------------------------------------------------------------

#[test]
fn ogre_bruiser_ogre_smash_radius_is_widened_by_chasm_stone() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::DOOM_BRINGER),
            (Team::Dire, HeroId::AXE),
        ],
        7,
    );
    game.learn(0, AbilityId::DEVOUR);
    let ogre = game.find_neutral(0, NeutralKind::OgreMauler);
    game.cast(0, AbilityId::DEVOUR, Target::Unit(ogre));
    game.until(30, |g| {
        g.hero(0)
            .abilities
            .iter()
            .any(|a| a.id == NeutralAbility::OgreSmash.id())
    });

    game.place(0, ARENA);
    game.give(0, item("item_chasm_stone"));
    // Ogre Smash hits 200u ahead of caster with base radius 200 (Chasm Stone +40 -> 240).
    // Place Axe 200 + 225 = 425u East of Doom (225u from smash center: outside base 200, inside widened 240).
    let axe_pos = game.hero(0).pos + Vec2::from_ints(425, 0);
    game.place(1, axe_pos);
    game.clear_events();

    let axe_id = game.hero(1).id;
    let smash_id = NeutralAbility::OgreSmash.id();
    game.cast(
        0,
        smash_id,
        Target::Pos(game.hero(0).pos + Vec2::from_ints(200, 0)),
    );
    game.advance(75);

    let hit = game.events[1].iter().any(|e| {
        matches!(
            e,
            EventKind::Damaged {
                target,
                inflictor: Some(Inflictor::Ability(id)),
                ..
            } if *target == axe_id && *id == smash_id
        )
    });
    assert!(
        hit,
        "Ogre Smash! radius has affected_by_aoe_increase=1 and must widen with Chasm Stone (+40)"
    );
}

#[test]
fn satyr_hellcaller_shockwave_accepts_unit_target_cast() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::DOOM_BRINGER),
            (Team::Dire, HeroId::AXE),
        ],
        7,
    );
    game.cheat(0, Cheat::Levels { count: 7 });
    for _ in 0..4 {
        game.learn(0, AbilityId::DEVOUR);
    }
    let satyr = game.find_neutral(0, NeutralKind::SatyrHellcaller);
    game.cast(0, AbilityId::DEVOUR, Target::Unit(satyr));
    game.until(30, |g| {
        g.hero(0)
            .abilities
            .iter()
            .any(|a| a.id == NeutralAbility::Shockwave.id())
    });

    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(350, 0));
    game.clear_events();

    let axe = game.hero_as_seen_by(0, 1).expect("Axe visible").id;
    let shockwave = NeutralAbility::Shockwave.id();
    let slot = game.ability_slot(0, shockwave);
    let accepted = game.try_issue(
        0,
        None,
        Order::Cast {
            slot,
            target: Target::Unit(axe),
        },
    );
    game.advance(45);

    let hit = game.events[0].iter().any(|e| {
        matches!(
            e,
            EventKind::Damaged {
                target,
                inflictor: Some(Inflictor::Ability(id)),
                ..
            } if *target == axe && *id == shockwave
        )
    });
    assert!(
        accepted && hit,
        "satyr_hellcaller_shockwave has DOTA_ABILITY_BEHAVIOR_UNIT_TARGET | POINT and must accept Target::Unit (accepted={accepted}, hit={hit})"
    );
}

#[test]
fn froglet_mage_water_bubble_cannot_target_debuff_immune_ally() {
    let mut game = Match::new(
        &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SVEN)],
        7,
    );
    // Froglet Mage spawns in flooded camps starting at minute 0..15; pick camp & dominate.
    let frog = game.dominate_neutral(0, NeutralKind::FrogletMage, ARENA + Vec2::from_ints(150, 0));
    game.place(0, ARENA);
    let bkb = item("item_black_king_bar");
    game.give(0, bkb);
    game.use_item(0, bkb, Target::None);
    game.until(10, |g| has_status(g.hero(0), StatusFlags::DEBUFF_IMMUNE));

    let bubble_id = NeutralAbility::WaterBubbleSmall.id();
    let slot = game.unit_ability_slot(0, frog, bubble_id);
    let axe_id = game.hero(0).id;
    let _ = game.try_issue(
        0,
        Some(frog),
        Order::Cast {
            slot,
            target: Target::Unit(axe_id),
        },
    );
    game.advance(20);

    assert!(
        !has_effect(game.hero(0), WATER_BUBBLE_EFFECT),
        "frogmen_water_bubble_small has NOT_MAGIC_IMMUNE_ALLIES / SPELL_IMMUNITY_ALLIES_NO and must reject Debuff-Immune allies"
    );
}

// ---------------------------------------------------------------------------
// Determinism & Fog / View Contracts
// ---------------------------------------------------------------------------

#[test]
fn shuriken_toss_equal_distance_bounce_breaks_ties_by_seed_not_slot() {
    let mut first_target_hits = 0usize;
    let mut second_target_hits = 0usize;
    for seed in 1..=20u8 {
        let mut game = Match::new(
            &[
                (Team::Radiant, HeroId::BOUNTY_HUNTER),
                (Team::Dire, HeroId::AXE),
                (Team::Dire, HeroId::SVEN),
                (Team::Dire, HeroId::VIPER),
            ],
            seed,
        );
        // Primary target Axe at OPEN_MID + (200, 0); Sven and Viper equidistant (650u North / 650u South of Axe,
        // >600u from Bounty Hunter so neither melee hero auto-acquires and drifts before impact, and <1200u bounce AoE).
        game.place(0, OPEN_MID);
        game.place(1, OPEN_MID + Vec2::from_ints(200, 0));
        game.place(2, OPEN_MID + Vec2::from_ints(200, 650));
        game.place(3, OPEN_MID + Vec2::from_ints(200, -650));
        game.cheat(0, Cheat::Levels { count: 5 });
        game.learn(0, AbilityId::SHURIKEN_TOSS);
        game.learn(0, AbilityId::TRACK);
        game.cheat(0, Cheat::Wtf { on: true });

        let sven = game.hero_as_seen_by(0, 2).expect("Sven visible").id;
        let viper = game.hero_as_seen_by(0, 3).expect("Viper visible").id;
        game.cast(0, AbilityId::TRACK, Target::Unit(sven));
        game.advance(12);
        game.cast(0, AbilityId::TRACK, Target::Unit(viper));
        game.advance(12);
        // Re-center Axe cleanly on the y-axis right before launching Shuriken Toss so Sven and Viper are strictly equidistant.
        game.place(1, OPEN_MID + Vec2::from_ints(200, 0));

        game.clear_events();
        let axe = game.hero_as_seen_by(0, 1).expect("Axe visible").id;
        game.cast(0, AbilityId::SHURIKEN_TOSS, Target::Unit(axe));
        game.advance(45);

        let first_bounce = game.events[0].iter().find_map(|e| match e {
            EventKind::Damaged {
                target,
                inflictor: Some(Inflictor::Ability(AbilityId::SHURIKEN_TOSS)),
                ..
            } if *target == sven || *target == viper => Some(*target),
            _ => None,
        });
        match first_bounce {
            Some(id) if id == sven => first_target_hits += 1,
            Some(id) if id == viper => second_target_hits += 1,
            other => panic!("fixture: expected Shuriken bounce to Sven or Viper, got {other:?}"),
        }
    }
    assert!(
        first_target_hits > 0 && second_target_hits > 0,
        "equal-distance Shuriken Toss bounce must use seeded World::tie_key rather than ECS slot order (slot2={first_target_hits}, slot3={second_target_hits})"
    );
}

#[test]
fn enemy_ability_bar_does_not_leak_hidden_shard_upgrade() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::DROW_RANGER),
        ],
        7,
    );
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(300, 0));

    let has_glacier = |g: &Match| {
        g.hero_as_seen_by(0, 1)
            .expect("Dire Drow visible")
            .abilities
            .iter()
            .any(|a| a.id == AbilityId::GLACIER)
    };
    assert!(
        !has_glacier(&game),
        "fixture: Dire Drow has no Glacier before Shard"
    );

    game.cheat(1, Cheat::ToggleUpgrade { scepter: false });
    game.advance(2);

    assert_eq!(
        game.player(0, 1).upgrades,
        None,
        "fixture: Dire upgrades are redacted in PlayerView for Radiant"
    );
    assert!(
        !has_glacier(&game),
        "visible enemy UnitView::abilities must emit static base slots only and not leak redacted Aghanim's Shard via Glacier"
    );
}

// ---------------------------------------------------------------------------
// Replay `TeamProjector` vs Live `World::view` Parity
// ---------------------------------------------------------------------------

fn project_all(records: &[ReplayRecord], start: &ServerMsg, team: Team) -> Vec<(u32, WorldView)> {
    let mut projector = TeamProjector::new(team);
    let _ = projector.project_record(&ReplayRecord::Msg(start.clone()));
    records
        .iter()
        .filter_map(|rec| match projector.project_record(rec) {
            Some(ServerMsg::Snapshot { view }) => Some((view.tick, view)),
            _ => None,
        })
        .collect()
}

#[test]
fn replay_planted_trees_preserve_live_sighting_order() {
    let mut game = Match::recorded(
        &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SVEN)],
        7,
    );
    game.place(0, OPEN_MID);
    let branch = item("item_branches");
    game.give(0, branch);
    game.give(0, branch);

    // Plant first tree at higher x (OPEN_MID + 150, 0), then second tree at lower x (OPEN_MID - 150, 0).
    let first = OPEN_MID + Vec2::from_ints(150, 0);
    let second = OPEN_MID + Vec2::from_ints(-150, 0);
    game.use_item(0, branch, Target::Pos(first));
    game.advance(15);
    game.use_item(0, branch, Target::Pos(second));
    game.advance(15);

    let tick = game.views[0].tick;
    let live_planted = game.views[0].planted_trees.clone();
    assert_eq!(
        live_planted.len(),
        2,
        "fixture: Radiant sees both planted Iron Branch trees"
    );
    assert!(
        live_planted[0].x > live_planted[1].x,
        "fixture: live planted_trees preserves sighting order [higher x, lower x]"
    );

    let start = game.start.clone().expect("start");
    let records = game.game.take_records();
    let projected = project_all(&records, &start, Team::Radiant);
    let (_, replay_view) = projected
        .into_iter()
        .find(|(t, _)| *t == tick)
        .expect("fixture: recorded tick");

    assert_eq!(
        replay_view.planted_trees, live_planted,
        "TeamProjector planted_trees must preserve live sighting order instead of sorting by (x, y)"
    );
}

#[test]
fn replay_disguised_illusion_matches_live_attack_action_phase() {
    let mut game = Match::recorded(
        &[
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::DROW_RANGER),
        ],
        7,
    );
    game.place(0, OPEN_MID);
    game.place(1, OPEN_MID + Vec2::from_ints(350, 0));
    let mom = item("item_mask_of_madness");
    let manta = item("item_manta");
    game.give(1, mom);
    game.give(1, manta);
    // Split into illusions first, then pop Mask of Madness (+110 AS) ONLY on the real hero so
    // real Drow's attack_speed diverges sharply from her illusions' actual attack_speed.
    game.use_item(1, manta, Target::None);
    game.advance(8);
    game.use_item(1, mom, Target::None);
    game.advance(1);

    let real_drow_for_radiant = game.hero_as_seen_by(0, 1).expect("real Drow visible").id;
    let dire_illusions: Vec<EntityId> = game.views[1]
        .units
        .iter()
        .filter(|u| u.team == Team::Dire && u.is_illusion)
        .map(|u| u.id)
        .collect();
    assert!(
        !dire_illusions.is_empty(),
        "fixture: Dire Manta illusions spawned"
    );
    let axe_for_dire = game.hero_as_seen_by(1, 0).expect("Axe visible").id;
    for &illu in &dire_illusions {
        game.issue(
            1,
            Some(illu),
            Order::Attack {
                target: Target::Unit(axe_for_dire),
            },
        );
    }

    let mut live_phases = Vec::new();
    for _ in 0..40 {
        game.advance(1);
        for u in game.views[0].units.iter().filter(|u| {
            u.team == Team::Dire
                && u.kind == UnitKind::Hero
                && u.id != real_drow_for_radiant
                && u.action_phase.is_some()
        }) {
            live_phases.push((game.views[0].tick, u.pos, u.action_phase));
        }
    }
    assert!(
        !live_phases.is_empty(),
        "fixture: Radiant observed disguised illusion attack action_phase"
    );

    let start = game.start.clone().expect("start");
    let records = game.game.take_records();
    let projected = project_all(&records, &start, Team::Radiant);
    for (tick, pos, live_phase) in live_phases {
        let replay_body = projected
            .iter()
            .find(|(t, _)| *t == tick)
            .and_then(|(_, view)| {
                view.units
                    .iter()
                    .find(|u| u.team == Team::Dire && u.kind == UnitKind::Hero && u.pos == pos)
            })
            .unwrap_or_else(|| {
                panic!("TeamProjector missing visible disguised attacking body at {pos:?} on tick {tick}")
            });
        assert_eq!(
            replay_body.action_phase, live_phase,
            "TeamProjector disguised illusion action_phase must match live worn_attack_phase scaling at tick {tick}"
        );
    }
}

#[test]
fn replay_events_preserve_dead_caster_source_and_inflictor_on_lingering_dot() {
    let mut game = Match::recorded(
        &[
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::VENOMANCER),
        ],
        7,
    );
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(300, 0));
    game.learn(1, AbilityId::VENOMOUS_GALE);

    let axe_pos = game.hero(0).pos;
    game.cast(1, AbilityId::VENOMOUS_GALE, Target::Pos(axe_pos));
    game.until(30, |g| {
        has_effect(g.hero(0), EffectId::VENOMANCER_VENOMOUS_GALE)
    });

    // Kill Venomancer while Venomous Gale DoT is still ticking on Radiant Axe.
    let veno = game.hero_as_seen_by(0, 1).expect("Venomancer visible").id;
    game.cheat(
        0,
        Cheat::Destroy {
            target: Target::Unit(veno),
        },
    );
    game.advance(3);
    game.clear_events();

    // Capture the first lingering DoT tick after Venomancer is dead.
    let mut dot_tick = None;
    let mut live_dot = None;
    for _ in 0..100 {
        game.advance(1);
        if let Some(ev) = game.events[0].iter().find(|e| {
            matches!(
                e,
                EventKind::Damaged {
                    source: Some(_),
                    inflictor: Some(Inflictor::Ability(AbilityId::VENOMOUS_GALE)),
                    ..
                }
            )
        }) {
            dot_tick = Some(game.views[0].tick);
            live_dot = Some(ev.clone());
            break;
        }
    }
    let (tick, live_event) = (
        dot_tick.expect("fixture: live Radiant received lingering Venomous Gale Damaged event"),
        live_dot.expect("fixture: live event"),
    );

    let start = game.start.clone().expect("start");
    let records = game.game.take_records();
    let mut projector = TeamProjector::new(Team::Radiant);
    let _ = projector.project_record(&ReplayRecord::Msg(start));
    let mut replay_events_at_tick = Vec::new();
    for rec in &records {
        if let Some(ServerMsg::Events {
            tick: ev_tick,
            events,
        }) = projector.project_record(rec)
            && ev_tick == tick
        {
            replay_events_at_tick.extend(events);
        }
    }

    assert!(
        replay_events_at_tick.contains(&live_event),
        "TeamProjector must preserve dead caster source/inflictor on lingering DoT at tick {tick}: live={live_event:?}, replay={replay_events_at_tick:?}"
    );
}
