//! Dota 7.42a (build 6997) gameplay and contract parity RED E2E tests (part 10/15).

#![allow(clippy::too_many_lines, clippy::float_arithmetic)]

mod common;

use std::io::Read;

use bota_core::{
    DOTA_ID, NEUTRAL_CRAFTING, NeutralAbility, NeutralKind, item_by_key, map_of, rules,
};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, Fixed, FrameReader, HeroId,
    Inflictor, ItemSlot, Order, OutgoingOrder, RejectReason, ReplayRecord, ServerMsg, SlotId,
    StatusFlags, TalentSlot, Target, Team, UnitKind, UnitView, Vec2, WorldView,
};
use bota_replay::{project::TeamProjector, reader::UnpackedReplay, writer::ReplayWriter};
use bota_server::{game::OrderDelay, local::LocalMatch};

const ARENA: Vec2 = Vec2::from_ints(8000, 5000);
const SECOND: u32 = rules::TICKS_PER_SECOND;

struct Scenario {
    game: LocalMatch,
    match_start: Option<ServerMsg>,
    views: Vec<WorldView>,
    events: Vec<Vec<(u32, EventKind)>>,
    history: Vec<Vec<WorldView>>,
}

impl Scenario {
    fn new(picks: &[(Team, HeroId)]) -> Self {
        Self::start(picks, 3, false, false)
    }

    fn duel(radiant: HeroId, dire: HeroId) -> Self {
        Self::new(&[(Team::Radiant, radiant), (Team::Dire, dire)])
    }

    fn recorded(picks: &[(Team, HeroId)]) -> Self {
        Self::start(picks, 7, false, true)
    }

    fn start(picks: &[(Team, HeroId)], seed: u8, neutral_items: bool, record: bool) -> Self {
        let teams: Vec<_> = picks.iter().map(|&(team, _)| team).collect();
        let mut config = common::match_config(DOTA_ID, &teams);
        config.immortal_heroes = false;
        config.master_key = [seed; 32];
        config.neutral_items = neutral_items;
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
        let match_start = streams[0]
            .iter()
            .find(|message| matches!(message, ServerMsg::MatchStart { .. }))
            .cloned();
        let mut scenario = Self {
            game,
            match_start,
            views: vec![WorldView::default(); picks.len()],
            events: vec![Vec::new(); picks.len()],
            history: vec![Vec::new(); picks.len()],
        };
        assert!(
            scenario.record(streams).is_empty(),
            "opening stream has no rejections"
        );
        scenario.cheat(0, Cheat::CreepSpawning { on: false });
        scenario
    }

    fn with_neutral_artifact(
        picks: &[(Team, HeroId)],
        seat: usize,
        target_tier: u8,
        artifact_key: &str,
    ) -> Self {
        let want = item_by_key(artifact_key).expect("catalogued neutral artifact");
        for seed in 0u8..=255 {
            let mut m = Self::start(picks, seed, true, false);
            m.cheat(seat, Cheat::StartGame);
            m.advance(1);
            for tier in 1..=target_tier {
                let secs = NEUTRAL_CRAFTING.tiers[usize::from(tier - 1)].start_seconds;
                if secs > 0 {
                    m.cheat(seat, Cheat::SetGameTime { seconds: secs + 1 });
                }
                m.cheat(seat, Cheat::Madstone { amount: 25 });
                m.advance(1);
                let offer = m.events[seat]
                    .iter()
                    .rev()
                    .find_map(|(_, event)| match event {
                        EventKind::NeutralCrafting(offer) if offer.slot == SlotId(seat as u8) => {
                            Some(offer.clone())
                        }
                        _ => None,
                    });
                let Some(offer) = offer else {
                    break;
                };
                if tier < target_tier {
                    m.issue(
                        seat,
                        Order::CraftNeutral {
                            artifact: 0,
                            enchantment: 0,
                        },
                    );
                    m.advance(1);
                } else if let Some(idx) = offer.artifacts.iter().position(|&id| id == want) {
                    m.issue(
                        seat,
                        Order::CraftNeutral {
                            artifact: u8::try_from(idx).expect("artifact index fits in u8"),
                            enchantment: 0,
                        },
                    );
                    m.advance(1);
                    return m;
                } else {
                    break;
                }
            }
        }
        panic!("no seed in 0..=255 offered tier-{target_tier} artifact {artifact_key}");
    }

    fn record(&mut self, streams: Vec<Vec<ServerMsg>>) -> Vec<RejectReason> {
        let mut rejections = Vec::new();
        for (seat, messages) in streams.into_iter().enumerate() {
            for message in messages {
                match message {
                    ServerMsg::Snapshot { view } => {
                        if self.match_start.is_some() {
                            self.history[seat].push(view.clone());
                        }
                        self.views[seat] = view;
                    }
                    ServerMsg::Events { tick, events } => {
                        self.events[seat].extend(events.into_iter().map(|event| (tick, event)));
                    }
                    ServerMsg::OrderRejected { reason, .. } => rejections.push(reason),
                    _ => {}
                }
            }
        }
        rejections
    }

    fn issue(&mut self, seat: usize, order: Order) {
        let rejections = self.submit(seat, order);
        assert!(
            rejections.is_empty(),
            "{order:?} for seat {seat} was rejected: {rejections:?}"
        );
    }

    fn issue_as(&mut self, seat: usize, unit: EntityId, order: Order) {
        let rejections = self.submit_as(seat, Some(unit), order);
        assert!(
            rejections.is_empty(),
            "{order:?} for seat {seat} unit {unit:?} was rejected: {rejections:?}"
        );
    }

    fn submit(&mut self, seat: usize, order: Order) -> Vec<RejectReason> {
        self.submit_as(seat, None, order)
    }

    fn submit_as(
        &mut self,
        seat: usize,
        unit: Option<EntityId>,
        order: Order,
    ) -> Vec<RejectReason> {
        let tick = self.game.tick();
        let outgoing = [OutgoingOrder {
            seq: tick,
            seen: self.views[seat].tick,
            unit,
            order,
            queue: false,
        }];
        let mut orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
        orders[seat] = &outgoing;
        let streams = self.game.step(&orders).expect("order tick advances");
        self.record(streams)
    }

    fn cheat(&mut self, seat: usize, cheat: Cheat) {
        self.issue(seat, Order::Cheat { cheat });
    }

    fn advance(&mut self, ticks: u32) {
        let idle = vec![&[][..]; self.views.len()];
        for _ in 0..ticks {
            let streams = self.game.step(&idle).expect("idle tick advances");
            assert!(
                self.record(streams).is_empty(),
                "a standing order was rejected"
            );
        }
    }

    fn until(&mut self, limit: u32, ready: impl Fn(&Self) -> bool) -> bool {
        for _ in 0..limit {
            if ready(self) {
                return true;
            }
            self.advance(1);
        }
        ready(self)
    }

    fn stop(&mut self, seat: usize) {
        self.issue(
            seat,
            Order::Move {
                target: Target::None,
            },
        );
    }

    fn place(&mut self, seat: usize, at: Vec2) {
        self.cheat(seat, Cheat::Teleport { at });
        self.stop(seat);
    }

    fn settle_duel(&mut self, pos0: Vec2, pos1: Vec2) {
        self.place(0, pos0);
        self.place(1, pos1);
        self.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
    }

    fn handle(&self, viewer: usize, owner: usize) -> EntityId {
        let hero = self.game.hero_of(owner).expect("seat has a hero");
        self.game
            .handle_of(viewer, hero)
            .expect("hero has a handle")
    }

    fn hero(&self, seat: usize) -> &UnitView {
        self.views[seat]
            .unit(self.handle(seat, seat))
            .expect("own hero is visible")
    }

    fn ability_slot(&self, seat: usize, ability: AbilityId) -> AbilitySlot {
        let slot = self
            .hero(seat)
            .abilities
            .iter()
            .position(|slot| slot.id == ability)
            .unwrap_or_else(|| panic!("seat {seat} has no {ability:?}"));
        AbilitySlot(u8::try_from(slot).expect("ability slot fits in u8"))
    }

    fn learn(&mut self, seat: usize, ability: AbilityId) {
        self.cheat(
            seat,
            Cheat::LearnAbility {
                slot: self.ability_slot(seat, ability).0,
            },
        );
    }

    fn learn_to(&mut self, seat: usize, ability: AbilityId, rank: u8) {
        for _ in 0..rank {
            self.learn(seat, ability);
        }
    }

    fn cast(&mut self, seat: usize, ability: AbilityId, target: Target) {
        self.issue(
            seat,
            Order::Cast {
                slot: self.ability_slot(seat, ability),
                target,
            },
        );
    }

    fn item(&mut self, seat: usize, key: &str) -> ItemSlot {
        let item = item_by_key(key).expect("catalogued item");
        self.cheat(seat, Cheat::Item { item });
        let slot = self
            .hero(seat)
            .items
            .iter()
            .position(|held| held.is_some_and(|held| held.id == item))
            .unwrap_or_else(|| panic!("seat {seat} did not receive {key}"));
        ItemSlot(u8::try_from(slot).expect("item slot fits in u8"))
    }

    fn use_item(&mut self, seat: usize, slot: ItemSlot, target: Target) {
        self.issue(seat, Order::Use { slot, target });
    }

    fn clear_events(&mut self) {
        for ev in &mut self.events {
            ev.clear();
        }
    }

    fn trees(&self) -> &[Vec2] {
        match self.match_start.as_ref() {
            Some(ServerMsg::MatchStart { info }) => &info.trees,
            _ => &[],
        }
    }

    fn face(&mut self, seat: usize, at: Vec2) {
        common::face_hero(&mut self.game, seat, at);
    }

    fn replay_records(&mut self) -> Vec<ReplayRecord> {
        let mut writer = ReplayWriter::buffered(None, false).expect("buffered replay opens");
        for record in self.game.take_records() {
            writer.record(&record);
        }
        let (stats, buffers) = writer.finish_buffered();
        assert!(!stats.truncated, "recording should be complete");
        let buffers = buffers.expect("buffered replay bytes");
        let mut raw = Vec::new();
        UnpackedReplay::new(std::io::Cursor::new(buffers.replay))
            .read_to_end(&mut raw)
            .expect("replay decompresses");
        let mut reader = FrameReader::new();
        reader.push(&raw);
        let mut out = Vec::new();
        while let Some(record) = reader
            .next_message::<ReplayRecord>()
            .expect("replay record decodes")
        {
            out.push(record);
        }
        out
    }

    fn dominate_neutral(&mut self, seat: usize, kind: NeutralKind) -> EntityId {
        let helm = self.item(seat, "item_helm_of_the_dominator");
        self.cheat(seat, Cheat::SpawnNeutrals);
        let world = self.game.world();
        let (neutral, pos) = world
            .neutral
            .iter()
            .find_map(|(unit, &present)| {
                (present == kind).then_some(unit).and_then(|unit| {
                    world
                        .transform
                        .get(unit)
                        .map(|transform| (unit, transform.pos))
                })
            })
            .expect("seeded neutral camps contain requested kind");
        self.place(seat, pos + Vec2::from_ints(90, 0));
        let id = self
            .game
            .handle_of(seat, neutral)
            .expect("owner sees neutral after moving to camp");
        common::face_hero(&mut self.game, seat, pos);
        self.use_item(seat, helm, Target::Unit(id));
        assert!(
            self.until(35, |m| m.views[seat]
                .unit(id)
                .is_some_and(|u| u.owner == Some(SlotId(seat as u8)))),
            "Helm of the Dominator dominated {kind:?}"
        );
        id
    }

    fn cast_from_unit(&mut self, seat: usize, unit: EntityId, ability: AbilityId, target: Target) {
        let slot = self.views[seat]
            .unit(unit)
            .expect("controlled unit in owner view")
            .abilities
            .iter()
            .position(|slot| slot.id == ability)
            .unwrap_or_else(|| panic!("controlled unit lacks {ability:?}"));
        self.issue_as(
            seat,
            unit,
            Order::Cast {
                slot: AbilitySlot(u8::try_from(slot).expect("slot fits in u8")),
                target,
            },
        );
    }
}

fn has_effect(unit: &UnitView, effect: EffectId) -> bool {
    unit.effects.iter().any(|e| e.id == effect)
}

fn has_status(unit: &UnitView, flag: u32) -> bool {
    (unit.statuses.bits & flag) != 0
}

fn find_enemy_tower(m: &Scenario, viewer: usize, enemy_team: Team) -> (EntityId, Vec2) {
    m.views[viewer]
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Tower && u.team == enemy_team && u.hp > 0)
        .map(|u| (u.id, u.pos))
        .expect("enemy tower exists")
}

// ============================================================================
// ARCH-1: Modifier identity collision on shared EffectId (StackPolicy::Replace)
// ============================================================================

/// S10-01: Mana Draught reuses ModifierKind::Clarity (EffectId::CLARITY, Replace),
/// so activating Bottoms Up overwrites and deletes an active Clarity buff.
#[test]
fn mana_draught_does_not_overwrite_active_clarity_buff() {
    let picks = [(Team::Radiant, HeroId::LINA), (Team::Dire, HeroId::AXE)];
    let mut m = Scenario::with_neutral_artifact(&picks, 0, 2, "item_mana_draught");
    m.settle_duel(ARENA, ARENA + Vec2::from_ints(2000, 0));
    let clarity = m.item(0, "item_clarity");
    m.cheat(
        0,
        Cheat::SetPools {
            health: 100,
            mana: 10,
        },
    );
    let self_id = m.handle(0, 0);
    m.use_item(0, clarity, Target::Unit(self_id));
    assert!(
        m.until(5, |m| has_effect(m.hero(0), EffectId::CLARITY)),
        "Clarity buff must be active"
    );
    // Activate Mana Draught from neutral slot (slot 16).
    m.use_item(0, ItemSlot(bota_proto::NEUTRAL_SLOT as u8), Target::None);
    m.advance(2);
    // Wait 7 seconds (> Mana Draught's 6s duration, well inside Clarity's 25s duration).
    m.advance(7 * SECOND);
    assert!(
        has_effect(m.hero(0), EffectId::CLARITY),
        "S10-01: Clarity (25s) must remain active after 6s Mana Draught expires; Mana Draught overwrote Clarity via shared EffectId::CLARITY"
    );
}

/// S10-02: Harpy Scout's Take Off uses EffectId::SLOWED (bota_slowed, Replace);
/// an enemy slow using EffectId::SLOWED (Stormcrafter zap) deletes Take Off and grounds the Harpy.
#[test]
fn harpy_scout_take_off_survives_enemy_slow() {
    let mut m = Scenario::duel(HeroId::CHEN, HeroId::MEEPO);
    m.cheat(0, Cheat::AllVision { on: true });
    let harpy = m.dominate_neutral(0, NeutralKind::HarpyScout);
    // Find a river water spot (power rune spot) where Meepo Geomancy water slow triggers.
    let water = map_of(DOTA_ID)
        .rune_spots
        .iter()
        .map(|s| s.at)
        .find(|&p| m.game.world().in_water(p))
        .expect("a river rune spot in water");
    // Move Harpy Scout to the river water spot, toggle Take Off, then have Dire Meepo attack it.
    m.issue_as(
        0,
        harpy,
        Order::Move {
            target: Target::Pos(water),
        },
    );
    m.place(1, water + Vec2::from_ints(90, 0));
    m.place(0, water + Vec2::from_ints(-1200, 0));
    assert!(
        m.until(15 * SECOND, |m| {
            m.views[0]
                .unit(harpy)
                .is_some_and(|u| u.pos.within(water, Fixed::from_int(140)))
        }),
        "Harpy Scout must reach river spot"
    );
    m.cast_from_unit(0, harpy, NeutralAbility::TakeOff.id(), Target::None);
    assert!(
        m.until(60, |m| {
            m.views[0]
                .unit(harpy)
                .is_some_and(|u| has_status(u, StatusFlags::FLYING_MOVEMENT))
        }),
        "Harpy Scout Take Off must activate (flying movement)"
    );
    let harpy_for_meepo = m.views[1]
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepNeutral)
        .expect("Meepo sees flying Harpy Scout")
        .id;
    let hp_before = m.views[0].unit(harpy).expect("harpy").hp;
    m.issue(
        1,
        Order::Attack {
            target: Target::Unit(harpy_for_meepo),
        },
    );
    assert!(
        m.until(60, |m| {
            m.views[0].unit(harpy).is_some_and(|u| u.hp < hp_before)
        }),
        "Meepo standing in water must hit Harpy Scout with Geomancy water slow (EffectId::SLOWED)"
    );
    let after = m.views[0].unit(harpy).expect("harpy still alive");
    assert!(
        has_status(after, StatusFlags::FLYING_MOVEMENT),
        "S10-02: Enemy slow using EffectId::SLOWED must NOT overwrite and cancel Harpy Scout Take Off flying buff (statuses={:?}, effects={:?})",
        after.statuses,
        after.effects
    );
}

// ============================================================================
// ARCH-2: strike.rs `!foes` early-continue strands building on-attack hooks
// ============================================================================

/// S10-03: Abaddon's Curse of Avernus applies to enemy towers in Dota 7.42a
/// (0 DPS via tower_dps_penalty_pct=100, granting attack speed bonus), but
/// strike.rs skips on_attack_landed_abaddon for all structures.
#[test]
fn abaddon_curse_of_avernus_applies_to_enemy_towers() {
    let mut m = Scenario::duel(HeroId::ABADDON, HeroId::AXE);
    m.cheat(0, Cheat::AllVision { on: true });
    m.learn(0, AbilityId::CURSE_OF_AVERNUS);
    let (tower_id, tower_pos) = find_enemy_tower(&m, 0, Team::Dire);
    m.place(0, tower_pos + Vec2::from_ints(-140, 0));
    m.place(1, ARENA + Vec2::from_ints(3000, 0));
    m.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
    let hp_before = m.views[0].unit(tower_id).expect("tower").hp;
    m.issue(
        0,
        Order::Attack {
            target: Target::Unit(tower_id),
        },
    );
    assert!(
        m.until(60, |m| {
            m.views[0].unit(tower_id).is_some_and(|u| u.hp < hp_before)
        }),
        "Abaddon must land an attack on the enemy tower"
    );
    let tower = m.views[0].unit(tower_id).expect("tower visible");
    assert!(
        has_effect(tower, EffectId::CURSE_OF_AVERNUS_DEBUFF),
        "S10-03: Abaddon attack on enemy tower must apply CURSE_OF_AVERNUS_DEBUFF (effects={:?})",
        tower.effects
    );
}

/// S10-05: Windranger Scepter Tailwind grants Tailwind stacks on attacks; attacking
/// an enemy tower must grant Tailwind stacks instead of being skipped by strike.rs `!foes`.
#[test]
fn windranger_scepter_tailwind_grants_stacks_attacking_enemy_towers() {
    let mut m = Scenario::duel(HeroId::WINDRUNNER, HeroId::AXE);
    m.cheat(0, Cheat::AllVision { on: true });
    m.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    let (tower_id, tower_pos) = find_enemy_tower(&m, 0, Team::Dire);
    m.place(0, tower_pos + Vec2::from_ints(-400, 0));
    m.place(1, ARENA + Vec2::from_ints(3000, 0));
    m.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
    let hp_before = m.views[0].unit(tower_id).expect("tower").hp;
    m.issue(
        0,
        Order::Attack {
            target: Target::Unit(tower_id),
        },
    );
    assert!(
        m.until(60, |m| {
            m.views[0].unit(tower_id).is_some_and(|u| u.hp < hp_before)
        }),
        "Windranger must land an attack on the enemy tower"
    );
    assert!(
        has_effect(m.hero(0), EffectId::TAILWIND),
        "S10-05: Windranger with Aghanim's Scepter must gain Tailwind when attacking an enemy tower (effects={:?})",
        m.hero(0).effects
    );
}

// ============================================================================
// ARCH-3: Special attacks implemented as Hit::spell / push_reflected_hit
// ============================================================================

/// S10-06: Undying Bite (Shard) lands an attack with +250 bonus damage (Dota 7.42),
/// so it must trigger Flesh Golem plague/zombie and Desolator corruption.
#[test]
fn undying_bite_lands_attack_triggering_flesh_golem_and_desolator() {
    let mut m = Scenario::duel(HeroId::UNDYING, HeroId::AXE);
    m.settle_duel(ARENA, ARENA + Vec2::from_ints(180, 0));
    m.cheat(0, Cheat::ToggleUpgrade { scepter: false }); // Shard
    m.learn(0, AbilityId::FLESH_GOLEM);
    let _ = m.item(0, "item_desolator");
    m.cast(0, AbilityId::FLESH_GOLEM, Target::None);
    assert!(
        m.until(10, |m| has_effect(m.hero(0), EffectId::FLESH_GOLEM)),
        "Flesh Golem must be active"
    );
    let armor_before = m.hero(1).armor;
    let axe_id = m.handle(0, 1);
    let _face_at = m.hero(1).pos;
    m.face(0, _face_at);
    m.cast(0, AbilityId::UNDYING_BITE, Target::Unit(axe_id));
    assert!(
        m.until(25, |m| has_effect(m.hero(1), EffectId::UNDYING_BITE)),
        "Undying Bite must land on Axe"
    );
    let axe = m.hero(1);
    assert!(
        has_effect(axe, EffectId::FLESH_GOLEM_PLAGUE) && axe.armor < armor_before,
        "S10-06: Undying Bite must land as an attack triggering Flesh Golem plague and Desolator (plague={}, armor before={armor_before:?} after={:?})",
        has_effect(axe, EffectId::FLESH_GOLEM_PLAGUE),
        axe.armor
    );
}

/// S10-07: Defiant Shell counter-attacks for 80% normal attack damage (Dota 7.40);
/// because it is an attack (not reflected spell damage), it must miss a hero
/// with 100% Evasion (Windranger Windrun).
#[test]
fn defiant_shell_counterattack_misses_windrun_evasion() {
    let picks = [
        (Team::Radiant, HeroId::WINDRUNNER),
        (Team::Dire, HeroId::AXE),
    ];
    let mut m = Scenario::with_neutral_artifact(&picks, 1, 2, "item_defiant_shell");
    m.settle_duel(ARENA, ARENA + Vec2::from_ints(120, 0));
    m.learn(0, AbilityId::WINDRUN);
    m.cast(0, AbilityId::WINDRUN, Target::None);
    assert!(
        m.until(10, |m| has_effect(m.hero(0), EffectId::WINDRUN)),
        "Windrun (100% evasion) must be active"
    );
    let wr_hp_before = m.hero(0).hp;
    let axe_hp_before = m.hero(1).hp;
    let axe_id = m.handle(0, 1);
    m.issue(
        0,
        Order::Attack {
            target: Target::Unit(axe_id),
        },
    );
    assert!(
        m.until(45, |m| m.hero(1).hp < axe_hp_before),
        "Windranger must land an attack on Defiant Shell Axe"
    );
    m.advance(5);
    let wr_hp_after = m.hero(0).hp;
    assert_eq!(
        wr_hp_after, wr_hp_before,
        "S10-07: Defiant Shell counter-attack must miss 100% Evasion (Windrun), not hit via push_reflected_hit (Windranger HP {wr_hp_before} -> {wr_hp_after})"
    );
}

// ============================================================================
// ARCH-4: Live perspective vs TeamProjector drift & FoW identity leaks
// ============================================================================

/// S10-08: EventKind::ItemProc leaks real hero identity among active Manta illusions
/// in live enemy views (`carrier: Some(real_id)`), contradicting both FoW disguise rules
/// and `bota_replay::TeamProjector` (which masks `disguise_bodies` to `None`).
#[test]
fn item_proc_does_not_leak_real_hero_among_illusions_and_matches_replay() {
    let mut m = Scenario::recorded(&[(Team::Radiant, HeroId::LION), (Team::Dire, HeroId::AXE)]);
    m.settle_duel(ARENA, ARENA + Vec2::from_ints(350, 0));
    m.learn(0, AbilityId::HEX);
    let manta = m.item(0, "item_manta");
    let _ = m.item(0, "item_phylactery");
    m.use_item(0, manta, Target::None);
    assert!(
        m.until(15, |m| {
            m.views[0]
                .units
                .iter()
                .filter(|u| u.team == Team::Radiant && u.kind == UnitKind::Hero)
                .count()
                >= 3
        }),
        "Manta illusions must be standing"
    );
    m.clear_events();
    let axe_id = m.handle(0, 1);
    let _face_at = m.hero(1).pos;
    m.face(0, _face_at);
    m.cast(0, AbilityId::HEX, Target::Unit(axe_id));
    assert!(
        m.until(30, |m| {
            m.events[1]
                .iter()
                .any(|(_, e)| matches!(e, EventKind::ItemProc { .. }))
        }),
        "Phylactery ItemProc must fire in Dire vision"
    );
    let live_carrier = m.events[1].iter().find_map(|(_, e)| match e {
        EventKind::ItemProc { carrier, .. } => Some(*carrier),
        _ => None,
    });
    let mut projector = TeamProjector::new(Team::Dire);
    let mut replay_carrier = None;
    for rec in m.replay_records() {
        if let Some(ServerMsg::Events { events, .. }) = projector.project_record(&rec) {
            for e in events {
                if let EventKind::ItemProc { carrier, .. } = e {
                    replay_carrier = Some(carrier);
                }
            }
        }
    }
    assert_eq!(
        live_carrier,
        Some(None),
        "S10-08: Live EventKind::ItemProc must scrub disguised real-hero carrier to None (live={live_carrier:?}, replay={replay_carrier:?})"
    );
}

/// S10-10: When a hero fells a tree out of its own team's vision (e.g. Lina Light
/// Strike Array detonating after Lina teleports away), live `fell_trees_along`
/// withholds `EventKind::TreeFelled` while `TeamProjector` delivers it via `by_own`.
#[test]
fn replay_tree_felled_visibility_matches_live_for_fogged_own_cut() {
    let mut m = Scenario::recorded(&[(Team::Radiant, HeroId::LINA), (Team::Dire, HeroId::AXE)]);
    m.place(1, Vec2::from_ints(14000, 14000));
    // Pick a tree near ARENA that is outside Radiant base vision once Lina leaves.
    let tree = m
        .trees()
        .iter()
        .copied()
        .find(|t| t.within(ARENA, Fixed::from_int(1500)))
        .expect("a tree exists near ARENA");
    m.place(0, tree + Vec2::from_ints(-200, 0));
    m.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
    m.learn(0, AbilityId::LIGHT_STRIKE_ARRAY);
    let _face_at = tree;
    m.face(0, _face_at);
    m.clear_events();
    m.cast(0, AbilityId::LIGHT_STRIKE_ARRAY, Target::Pos(tree));
    // Wait until the cast completes and the 0.5s LSA delay begins, then leave vision.
    assert!(
        m.until(30, |m| {
            m.events[0].iter().any(|(_, e)| {
                matches!(
                    e,
                    EventKind::AbilityCast {
                        ability: AbilityId::LIGHT_STRIKE_ARRAY,
                        ..
                    }
                )
            })
        }),
        "LSA must cast at the tree"
    );
    m.clear_events();
    m.place(0, Vec2::from_ints(2000, 2000));
    // Let the delayed LSA detonate while Radiant has zero vision of the tree.
    m.advance(30);
    let live_felled = m.events[0]
        .iter()
        .any(|(_, e)| matches!(e, EventKind::TreeFelled { at, .. } if at.within(tree, Fixed::from_int(300))));
    let mut projector = TeamProjector::new(Team::Radiant);
    let mut replay_felled = false;
    for rec in m.replay_records() {
        if let Some(ServerMsg::Events { events, .. }) = projector.project_record(&rec)
            && events
                .iter()
                .any(|e| matches!(e, EventKind::TreeFelled { at, .. } if at.within(tree, Fixed::from_int(300))))
        {
            replay_felled = true;
        }
    }
    assert_eq!(
        live_felled, replay_felled,
        "S10-10: Live and TeamProjector(Radiant) must agree on TreeFelled visibility when own team lacks sight (live={live_felled}, replay={replay_felled})"
    );
}

// ============================================================================
// ARCH-5: Missing Debuff Immunity / aura-break gating
// ============================================================================

/// S10-11: Beastmaster Primal Roar (`SPELL_IMMUNITY_ENEMIES_YES`) must shove
/// Debuff Immune (BKB) secondary enemies aside, not skip them with pierces=false.
#[test]
fn beastmaster_primal_roar_shove_pierces_debuff_immunity() {
    let mut m = Scenario::new(&[
        (Team::Radiant, HeroId::BEASTMASTER),
        (Team::Dire, HeroId::AXE),
        (Team::Dire, HeroId::LION),
    ]);
    m.place(0, ARENA);
    m.place(1, ARENA + Vec2::from_ints(350, 0));
    m.place(2, ARENA + Vec2::from_ints(180, 20));
    m.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
    m.learn(0, AbilityId::PRIMAL_ROAR);
    let bkb = m.item(2, "item_black_king_bar");
    m.use_item(2, bkb, Target::None);
    assert!(
        m.until(5, |m| has_status(m.hero(2), StatusFlags::MAGIC_IMMUNE)),
        "secondary Dire hero Lion must be Debuff Immune"
    );
    let lion_before = m.hero(2).pos;
    let axe_id = m.handle(0, 1);
    let _face_at = m.hero(1).pos;
    m.face(0, _face_at);
    m.cast(0, AbilityId::PRIMAL_ROAR, Target::Unit(axe_id));
    m.advance(35);
    let lion_after = m.hero(2).pos;
    let dist = bota_core::isqrt64(lion_after.distance_squared(lion_before)) >> Fixed::FRAC_BITS;
    assert!(
        (295..=305).contains(&dist),
        "S10-11: Primal Roar secondary shove must push Debuff Immune Lion aside by 300u (before={lion_before:?}, after={lion_after:?}, dist={dist})"
    );
}

/// S10-13: Necrophos Reaper's Scythe (`SPELL_IMMUNITY_ENEMIES_NO`) must NOT cancel
/// a Town Portal Scroll channel on a Debuff Immune (BKB) enemy hero.
#[test]
fn necrophos_reapers_scythe_does_not_cancel_debuff_immune_channel() {
    let mut m = Scenario::duel(HeroId::NECROPHOS, HeroId::AXE);
    m.settle_duel(ARENA, ARENA + Vec2::from_ints(300, 0));
    m.learn(0, AbilityId::REAPERS_SCYTHE);
    let bkb = m.item(1, "item_black_king_bar");
    m.use_item(1, bkb, Target::None);
    assert!(
        m.until(5, |m| has_status(m.hero(1), StatusFlags::MAGIC_IMMUNE)),
        "Axe must be Debuff Immune"
    );
    // Refresh TP scroll off initial cooldown, then start channeling TP to fountain.
    m.cheat(
        1,
        Cheat::RefreshHero {
            spells: true,
            health: false,
        },
    );
    m.use_item(1, ItemSlot(rules::TOWN_PORTAL_SLOT as u8), Target::None);
    assert!(
        m.until(5, |m| has_status(m.hero(1), StatusFlags::CHANNELLING)),
        "Axe must be channeling TP"
    );
    let axe_id = m.handle(0, 1);
    let _face_at = m.hero(1).pos;
    m.face(0, _face_at);
    m.cast(0, AbilityId::REAPERS_SCYTHE, Target::Unit(axe_id));
    m.advance(25);
    assert!(
        has_status(m.hero(1), StatusFlags::CHANNELLING),
        "S10-13: Reaper's Scythe must not cancel TP channel on Debuff Immune Axe (statuses={:?})",
        m.hero(1).statuses
    );
}

// ============================================================================
// ARCH-6: Cast/channel & order-pipeline lifecycle/targeting mismatches
// ============================================================================

/// S10-16 (`b8512bf5` regression): Stationary unit-targeted channels (Pugna Life Drain)
/// stop turning toward their target as soon as channeling begins because `walk_goal`
/// delegates to `acting_aim` which returns `None` for `Target::Unit`.
#[test]
fn stationary_unit_targeted_channel_keeps_turning_toward_target() {
    let mut m = Scenario::new(&[
        (Team::Radiant, HeroId::PUGNA),
        (Team::Dire, HeroId::BATRIDER),
    ]);
    m.settle_duel(ARENA, ARENA + Vec2::from_ints(400, 0));
    m.learn(0, AbilityId::LIFE_DRAIN);
    m.learn_to(1, AbilityId::STICKY_NAPALM, 4);
    // Slow Pugna's turn rate with Sticky Napalm, face Pugna directly AWAY from Batrider.
    let pugna_pos = m.hero(0).pos;
    m.cast(1, AbilityId::STICKY_NAPALM, Target::Pos(pugna_pos));
    m.advance(15);
    let _face_at = ARENA + Vec2::from_ints(-400, 0);
    m.face(0, _face_at);
    let bat_id = m.handle(0, 1);
    m.cast(0, AbilityId::LIFE_DRAIN, Target::Unit(bat_id));
    assert!(
        m.until(45, |m| has_status(m.hero(0), StatusFlags::CHANNELLING)),
        "Pugna must enter Life Drain channel"
    );
    // Have Batrider walk perpendicular while Pugna channels Life Drain; Pugna should turn to track.
    m.issue(
        1,
        Order::Move {
            target: Target::Pos(ARENA + Vec2::from_ints(0, 400)),
        },
    );
    let facing_at_start = m.hero(0).facing;
    m.advance(30);
    let facing_later = m.hero(0).facing;
    let target_heading = bota_core::facing_towards(m.hero(0).pos, m.hero(1).pos);
    let gap = bota_core::facing_gap(facing_later, target_heading);
    assert!(
        facing_later != facing_at_start && gap < 1_000,
        "S10-16: Stationary unit-targeted channel (Life Drain) must track its moving target instead of freezing facing (start={facing_at_start:?}, later={facing_later:?}, wanted={target_heading:?}, gap={gap})"
    );
}

/// S10-17: In real Dota 7.42a (`batch5`), Drow Ranger's Multishot runs as a non-channeling
/// modifier (`IsChanneling() == false`) that coexists with Town Portal Scroll (`modifier_teleporting`)
/// and continues firing its remaining arrow waves while TP channels. In bota, Multishot is
/// wrongly modeled as `StatusFlags::CHANNELLING` and casting TP Scroll overwrites `ActionState`,
/// aborting waves 2..3 while leaving `MULTISHOT_CHANNEL` stranded.
#[test]
fn multishot_is_non_channeling_and_coexists_with_town_portal_scroll() {
    let mut m = Scenario::duel(HeroId::DROW_RANGER, HeroId::AXE);
    m.settle_duel(ARENA, ARENA + Vec2::from_ints(500, 0));
    m.learn(0, AbilityId::MULTISHOT);
    m.cheat(
        0,
        Cheat::RefreshHero {
            spells: true,
            health: false,
        },
    );
    let _face_at = m.hero(1).pos;
    m.face(0, _face_at);
    m.cast(0, AbilityId::MULTISHOT, Target::Pos(m.hero(1).pos));
    assert!(
        m.until(15, |m| has_effect(m.hero(0), EffectId::MULTISHOT_CHANNEL)),
        "fixture: Drow Ranger must enter Multishot modifier"
    );
    assert!(
        !has_status(m.hero(0), StatusFlags::CHANNELLING),
        "S10-17: In Dota 7.42a Multishot is a non-channeling modifier (IsChanneling() == false)"
    );
    // Cast channeled Town Portal Scroll while Multishot is active: both must coexist and
    // Multishot must keep firing its remaining waves while TP channels.
    m.clear_events();
    m.use_item(0, ItemSlot(rules::TOWN_PORTAL_SLOT as u8), Target::None);
    m.advance(5);
    assert!(
        has_status(m.hero(0), StatusFlags::CHANNELLING),
        "fixture: Town Portal Scroll must begin channeling"
    );
    assert!(
        has_effect(m.hero(0), EffectId::MULTISHOT_CHANNEL),
        "S10-17: Multishot modifier must coexist with Town Portal Scroll"
    );
    m.advance(60);
    let post_tp_multishot_hits = m.events[0]
        .iter()
        .filter(|(_, e)| {
            matches!(
                e,
                EventKind::Damaged {
                    inflictor: Some(Inflictor::Ability(AbilityId::MULTISHOT)),
                    ..
                }
            )
        })
        .count();
    assert!(
        post_tp_multishot_hits >= 2,
        "S10-17: Multishot must continue firing remaining arrow waves while TP channels (hits_after_tp={post_tp_multishot_hits})"
    );
}

/// S10-18: Hero denies / suicides (`denied == true`, e.g. allied hero deny under
/// Venomous Gale or `Cheat::Suicide`) must NOT grant enemy scoreboard assists,
/// set `EventKind::Died::assists`, or trigger global assist rewards.
#[test]
fn hero_self_deny_grants_no_enemy_assists_or_galvanized_charges() {
    let mut m = Scenario::duel(HeroId::STORM_SPIRIT, HeroId::ABADDON);
    m.settle_duel(ARENA, ARENA + Vec2::from_ints(300, 0));
    // Storm Spirit damages Abaddon once, then moves >1500u away (outside Galvanized AoE).
    let abaddon_id = m.handle(0, 1);
    let hp_before = m.hero(1).hp;
    m.issue(
        0,
        Order::Attack {
            target: Target::Unit(abaddon_id),
        },
    );
    assert!(
        m.until(45, |m| m.hero(1).hp < hp_before),
        "Storm Spirit must deal damage to Abaddon"
    );
    m.place(0, ARENA + Vec2::from_ints(-2500, 0));
    // Have Abaddon self-deny via Cheat::Suicide (same `denied == true` credit path as allied hero denies).
    m.clear_events();
    m.cheat(1, Cheat::Suicide);
    m.advance(3);
    let died_assists = m.events[0].iter().find_map(|(_, e)| match e {
        EventKind::Died { assists, .. } => Some(*assists),
        _ => None,
    });
    let storm_assists = m.views[0].player(SlotId(0)).map_or(0, |p| p.assists);
    assert_eq!(
        (storm_assists, died_assists),
        (0, Some(0)),
        "S10-18: Hero self-deny/suicide must not grant enemy assists (scoreboard={storm_assists}, Died.assists={died_assists:?})"
    );
}

/// S10-19: Allied hero afflicted by Venomancer's Venomous Gale below 25% HP must
/// be deniable via `Order::Attack`, but `hero_deny_pct` omits Venomous Gale.
#[test]
fn allied_hero_under_venomous_gale_below_quarter_hp_is_deniable() {
    let mut m = Scenario::new(&[
        (Team::Radiant, HeroId::VENOMANCER),
        (Team::Dire, HeroId::AXE),
        (Team::Dire, HeroId::LION),
    ]);
    m.place(0, ARENA);
    m.place(1, ARENA + Vec2::from_ints(300, 0));
    m.place(2, ARENA + Vec2::from_ints(420, 0));
    m.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
    m.learn(0, AbilityId::VENOMOUS_GALE);
    let axe_pos = m.hero(1).pos;
    let _face_at = axe_pos;
    m.face(0, _face_at);
    m.cast(0, AbilityId::VENOMOUS_GALE, Target::Pos(axe_pos));
    assert!(
        m.until(45, |m| has_effect(
            m.hero(1),
            EffectId::VENOMANCER_VENOMOUS_GALE
        )),
        "Venomous Gale must afflict Axe"
    );
    m.cheat(
        1,
        Cheat::SetPools {
            health: 10,
            mana: 100,
        },
    );
    let axe_hp_before = m.hero(1).hp;
    let axe_for_lion = m.handle(2, 1);
    m.issue(
        2,
        Order::Attack {
            target: Target::Unit(axe_for_lion),
        },
    );
    m.clear_events();
    m.advance(45);
    let lion_attacked_axe = m.events[2].iter().any(|(_, e)| {
        matches!(
            e,
            EventKind::AttackLaunched { attacker, target }
                if *attacker == m.handle(2, 2) && *target == Some(axe_for_lion)
        )
    });
    assert!(
        lion_attacked_axe,
        "S10-19: Allied hero below 25% HP ({axe_hp_before} HP) under Venomous Gale must be deniable by ally attack, but Lion could not swing (axe.deny={:?})",
        m.hero(1).deny
    );
}

// ============================================================================
// Hero, Item & Neutral Specific Mechanics Defects (S10-24 .. S10-44)
// ============================================================================

/// S10-24: Abaddon Mist Coil (Dota 7.42) self-cost is a Health Cost, not regular spell damage,
/// so incoming damage amplification (Undying Flesh Golem +30%) must NOT amplify it.
#[test]
fn abaddon_mist_coil_health_cost_ignores_incoming_damage_amplification() {
    let mut m = Scenario::duel(HeroId::ABADDON, HeroId::UNDYING);
    m.settle_duel(ARENA, ARENA + Vec2::from_ints(140, 0));
    m.learn_to(0, AbilityId::MIST_COIL, 4);
    m.learn_to(1, AbilityId::FLESH_GOLEM, 3);
    // Activate Flesh Golem on Undying and land one attack to apply Flesh Golem plague (+30% incoming amp).
    m.cast(1, AbilityId::FLESH_GOLEM, Target::None);
    assert!(
        m.until(10, |m| has_effect(m.hero(1), EffectId::FLESH_GOLEM)),
        "Flesh Golem must activate"
    );
    let ab_id = m.handle(1, 0);
    m.issue(
        1,
        Order::Attack {
            target: Target::Unit(ab_id),
        },
    );
    assert!(
        m.until(45, |m| has_effect(m.hero(0), EffectId::FLESH_GOLEM_PLAGUE)),
        "Flesh Golem plague (+30% incoming amp) must be on Abaddon"
    );
    m.stop(1);
    m.advance(2);
    // Level 4 Mist Coil: 320 damage * 40% self_damage = 128 health cost.
    let ab_self = m.hero(0).id;
    let und_id = m.handle(0, 1);
    let _face_at = m.hero(1).pos;
    m.face(0, _face_at);
    let before_events = m.events[0].len();
    m.cast(0, AbilityId::MIST_COIL, Target::Unit(und_id));
    assert!(
        m.until(25, |m| {
            m.events[0][before_events..].iter().any(|(_, e)| {
                matches!(
                    e,
                    EventKind::AbilityCast {
                        ability: AbilityId::MIST_COIL,
                        ..
                    }
                )
            })
        }),
        "Mist Coil must cast"
    );
    m.advance(2);
    let self_cost: Vec<i32> = m.events[0][before_events..]
        .iter()
        .filter_map(|(_, e)| match *e {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(AbilityId::MIST_COIL)),
                ..
            } if target == ab_self => Some(amount),
            _ => None,
        })
        .collect();
    assert_eq!(
        self_cost,
        vec![128],
        "S10-24: Mist Coil L4 health cost must be exactly 128 on the cost tick and unaffected by Flesh Golem +30% incoming amp (got {self_cost:?})"
    );
}

/// S10-25: Chen L25 talent "Hand of God applies a Strong Dispel" must
/// dispel stuns from allies, instead of applying only DispelPower::Basic.
#[test]
fn chen_l25_hand_of_god_applies_strong_dispel_removing_stuns() {
    let mut m = Scenario::new(&[
        (Team::Radiant, HeroId::CHEN),
        (Team::Radiant, HeroId::AXE),
        (Team::Dire, HeroId::LION),
    ]);
    // Place Chen off Lion's Earth Spike line (Hand of God is global) so Earth Spike stuns Axe alone.
    m.place(0, ARENA + Vec2::from_ints(0, 400));
    m.place(1, ARENA + Vec2::from_ints(200, 0));
    m.place(2, ARENA + Vec2::from_ints(450, 0));
    m.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
    m.cheat(0, Cheat::Levels { count: 24 });
    m.learn(0, AbilityId::HAND_OF_GOD);
    // L25 talent `special_bonus_unique_chen_12` (slot 7): Hand of God Strong Dispel.
    m.issue(
        0,
        Order::LearnTalent {
            talent: TalentSlot(7),
        },
    );
    m.learn_to(2, AbilityId::EARTH_SPIKE, 4);
    let axe_for_lion = m.handle(2, 1);
    let _face_at = m.hero(1).pos;
    m.face(2, _face_at);
    m.cast(2, AbilityId::EARTH_SPIKE, Target::Unit(axe_for_lion));
    assert!(
        m.until(45, |m| has_status(m.hero(1), StatusFlags::STUNNED)),
        "Lion Earth Spike must stun Axe"
    );
    m.cast(0, AbilityId::HAND_OF_GOD, Target::None);
    m.advance(15);
    assert!(
        !has_status(m.hero(1), StatusFlags::STUNNED),
        "S10-25: Chen L25 Hand of God Strong Dispel must remove Earth Spike stun from Axe"
    );
}

/// S10-26: Chen Aghanim's Scepter Hand of God grants Debuff Immunity to allied units
/// within 800u EXCEPT himself (Dota 7.39); passing include_self=true makes Chen
/// himself debuff immune during channel.
#[test]
fn chen_scepter_hand_of_god_does_not_make_chen_himself_debuff_immune() {
    let mut m = Scenario::duel(HeroId::CHEN, HeroId::LION);
    m.settle_duel(ARENA, ARENA + Vec2::from_ints(350, 0));
    m.learn(0, AbilityId::HAND_OF_GOD);
    m.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    m.cast(0, AbilityId::HAND_OF_GOD, Target::None);
    assert!(
        m.until(20, |m| has_status(m.hero(0), StatusFlags::CHANNELLING)),
        "Chen must be channeling Scepter Hand of God"
    );
    m.advance(5);
    assert!(
        !has_effect(m.hero(0), EffectId::HAND_OF_GOD_SCEPTER)
            && !has_status(m.hero(0), StatusFlags::DEBUFF_IMMUNE),
        "S10-26: Scepter Hand of God must NOT grant Debuff Immunity to Chen himself (statuses={:?}, effects={:?})",
        m.hero(0).statuses,
        m.hero(0).effects
    );
}

/// S10-27: Chen Hand of God must heal banished / hidden allies,
/// such as an ally under Shadow Demon's Disruption.
#[test]
fn chen_hand_of_god_heals_banished_allies() {
    let mut m = Scenario::new(&[
        (Team::Radiant, HeroId::CHEN),
        (Team::Radiant, HeroId::AXE),
        (Team::Dire, HeroId::SHADOW_DEMON),
    ]);
    m.place(0, ARENA);
    m.place(1, ARENA + Vec2::from_ints(200, 0));
    m.place(2, ARENA + Vec2::from_ints(400, 0));
    m.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
    m.cheat(0, Cheat::Levels { count: 17 });
    m.learn_to(0, AbilityId::HAND_OF_GOD, 3);
    m.learn(2, AbilityId::DISRUPTION);
    m.cheat(
        1,
        Cheat::SetPools {
            health: 30,
            mana: 100,
        },
    );
    let hp_before = m.hero(1).hp;
    let axe_for_sd = m.handle(2, 1);
    let _face_at = m.hero(1).pos;
    m.face(2, _face_at);
    m.cast(2, AbilityId::DISRUPTION, Target::Unit(axe_for_sd));
    assert!(
        m.until(25, |m| has_status(m.hero(1), StatusFlags::OUT_OF_GAME)),
        "Axe must be banished by Disruption"
    );
    m.cast(0, AbilityId::HAND_OF_GOD, Target::None);
    m.advance(20);
    // Wait for Disruption to finish so Axe's HP is cleanly readable.
    assert!(
        m.until(90, |m| !has_status(m.hero(1), StatusFlags::OUT_OF_GAME)),
        "Disruption must end"
    );
    let hp_after = m.hero(1).hp;
    let expected_hp = (hp_before + 600).min(m.hero(1).max_hp);
    assert!(
        hp_after >= expected_hp,
        "S10-27: Hand of God L3 (600 instant heal + HoT) must heal banished Axe to at least {expected_hp} (HP {hp_before} -> {hp_after}, max={})",
        m.hero(1).max_hp
    );
}

/// S10-28: Chen 7.42 Zealot innate starts with a melee lane creep as Anointed Zealot
/// so casting `chen_zealot` at match start summons/resurrects a melee creep rather than failing.
#[test]
fn chen_starts_with_anointed_zealot_summonable_at_match_start() {
    let mut m = Scenario::duel(HeroId::CHEN, HeroId::AXE);
    m.settle_duel(ARENA, ARENA + Vec2::from_ints(800, 0));
    m.cast(0, AbilityId::ZEALOT, Target::None);
    m.advance(25);
    let zealot_present = m.views[0].units.iter().any(|u| {
        u.team == Team::Radiant
            && u.owner == Some(SlotId(0))
            && u.id != m.handle(0, 0)
            && u.kind != UnitKind::Courier
    });
    assert!(
        zealot_present,
        "S10-28: Chen starts the match with a melee lane creep as Anointed Zealot; casting chen_zealot must summon it"
    );
}

/// S10-29: Kez Shodo Sai passive (7.41+) procs a 24% critical strike ONLY and must NOT
/// create a Shodo Sai Mark (which would stun on the next hit).
#[test]
fn kez_shodo_sai_passive_crits_without_applying_stun_mark() {
    let mut m = Scenario::duel(HeroId::KEZ, HeroId::AXE);
    m.settle_duel(ARENA, ARENA + Vec2::from_ints(120, 0));
    m.cheat(0, Cheat::Levels { count: 18 });
    m.cheat(0, Cheat::MaxAbilities);
    m.cast(0, AbilityId::SWITCH_DISCIPLINE, Target::None);
    m.advance(2);
    m.cheat(1, Cheat::Levels { count: 20 });
    let _ = m.item(1, "item_heart");
    let _ = m.item(0, "item_moon_shard");
    let _ = m.item(0, "item_moon_shard");
    m.clear_events();
    let axe_id = m.handle(0, 1);
    m.issue(
        0,
        Order::Attack {
            target: Target::Unit(axe_id),
        },
    );
    let mut saw_mark_or_stun = false;
    for _ in 0..(8 * SECOND) {
        m.advance(1);
        let axe = m.hero(1);
        if has_effect(axe, EffectId::SHODO_SAI_MARK) || has_status(axe, StatusFlags::STUNNED) {
            saw_mark_or_stun = true;
            break;
        }
    }
    let crits = m.events[0]
        .iter()
        .filter(|(_, e)| {
            matches!(
                e,
                EventKind::Damaged {
                    target,
                    inflictor: Some(Inflictor::Ability(AbilityId::SHODO_SAI)),
                    amount,
                    ..
                } if *target == axe_id && *amount > 0
            )
        })
        .count();
    assert!(
        crits > 0,
        "S10-29: Shodo Sai passive attacks must still proc critical strikes (saw {crits} crits)"
    );
    assert!(
        !saw_mark_or_stun,
        "S10-29: Shodo Sai passive attacks must crit only and NEVER apply SHODO_SAI_MARK or stun Axe"
    );
}

/// S10-30: Kez Aghanim's Shard adds +0.2s bonus stun to the Shodo Sai MARK trigger
/// (0.8s -> 1.0s), NOT to the Parry counter-stun (which must remain 0.4s = 12 ticks).
#[test]
fn kez_shodo_sai_shard_adds_bonus_stun_to_mark_trigger_not_parry() {
    let mut m = Scenario::duel(HeroId::KEZ, HeroId::AXE);
    m.settle_duel(ARENA, ARENA + Vec2::from_ints(120, 0));
    m.cheat(0, Cheat::Levels { count: 18 });
    m.cheat(0, Cheat::MaxAbilities);
    m.cast(0, AbilityId::SWITCH_DISCIPLINE, Target::None);
    m.advance(2);
    m.cheat(0, Cheat::ToggleUpgrade { scepter: false }); // Shard
    // Activate Shodo Sai parry facing Axe, then have Axe attack once and stop.
    let axe_pos = m.hero(1).pos;
    m.face(0, axe_pos);
    m.cast(0, AbilityId::SHODO_SAI, Target::Pos(axe_pos));
    assert!(
        m.until(10, |m| has_effect(m.hero(0), EffectId::SHODO_SAI_PARRY)),
        "Shodo Sai parry must be active"
    );
    let kez_id = m.handle(1, 0);
    m.issue(
        1,
        Order::Attack {
            target: Target::Unit(kez_id),
        },
    );
    assert!(
        m.until(45, |m| has_effect(m.hero(1), EffectId::SHODO_SAI_MARK)),
        "Axe's attack must be parried and apply SHODO_SAI_MARK"
    );
    // Stop both heroes and measure the parry counter-stun (must remain 0.4s = 12 ticks, NOT 18 ticks).
    m.stop(0);
    m.stop(1);
    let mut parry_stun_ticks = 2u32; // stop(0) + stop(1) already stepped 2 ticks
    while has_status(m.hero(1), StatusFlags::STUNNED) && parry_stun_ticks < 30 {
        parry_stun_ticks += 1;
        m.advance(1);
    }
    assert!(
        (11..=13).contains(&parry_stun_ticks),
        "S10-30: Shard must NOT add bonus stun to Parry counter-stun (expected 0.4s = 12 ticks, got {parry_stun_ticks})"
    );
    // Now attack Axe once to consume SHODO_SAI_MARK and measure mark trigger stun ticks.
    let axe_id = m.handle(0, 1);
    m.issue(
        0,
        Order::Attack {
            target: Target::Unit(axe_id),
        },
    );
    assert!(
        m.until(45, |m| has_status(m.hero(1), StatusFlags::STUNNED)),
        "Consuming SHODO_SAI_MARK must stun Axe"
    );
    m.stop(0);
    let mut stun_ticks = 1u32; // stop(0) stepped 1 tick
    while has_status(m.hero(1), StatusFlags::STUNNED) && stun_ticks < 60 {
        stun_ticks += 1;
        m.advance(1);
    }
    // Base mark stun 0.8s (24t) + Shard +0.2s (6t) = 1.0s (30 ticks).
    assert!(
        (29..=31).contains(&stun_ticks),
        "S10-30: Shard Shodo Sai mark trigger stun must be exact 1.0s (30 ticks), got {stun_ticks} ticks"
    );
}

/// S10-31: Switch Discipline Katana swap bonus grants +12% bonus damage consumed on
/// the first Katana hit or ability (Dota 7.41d), NOT flat +12 attack damage for 2s.
#[test]
fn kez_switch_discipline_katana_swap_grants_pct_bonus_consumed_on_first_hit() {
    let mut m = Scenario::duel(HeroId::KEZ, HeroId::AXE);
    m.settle_duel(ARENA, ARENA + Vec2::from_ints(120, 0));
    let _ = m.item(0, "item_rapier"); // high attack damage so 12% >> flat +12
    // Start in Katana -> switch to Sai -> refresh CD -> switch back to Katana to get KEZ_KATANA_SWAP.
    m.cast(0, AbilityId::SWITCH_DISCIPLINE, Target::None);
    m.advance(2);
    m.cheat(
        0,
        Cheat::RefreshHero {
            spells: true,
            health: false,
        },
    );
    let dmg_before = m.hero(0).attack_damage;
    m.cast(0, AbilityId::SWITCH_DISCIPLINE, Target::None);
    assert!(
        m.until(10, |m| has_effect(m.hero(0), EffectId::KEZ_KATANA_SWAP)),
        "KEZ_KATANA_SWAP must activate when switching to Katana"
    );
    // Give Axe Heart so he survives both boosted first hit and unboosted second hit.
    let _ = m.item(1, "item_heart");
    let _ = m.item(1, "item_heart");
    m.cheat(
        1,
        Cheat::RefreshHero {
            spells: false,
            health: true,
        },
    );
    // Attack Axe once; swap bonus (+12% outgoing damage) must apply and be consumed on the first hit.
    let axe_id = m.handle(0, 1);
    m.clear_events();
    let axe_hp_before = m.hero(1).hp;
    m.issue(
        0,
        Order::Attack {
            target: Target::Unit(axe_id),
        },
    );
    assert!(
        m.until(45, |m| m.hero(1).hp < axe_hp_before),
        "Kez must land first Katana attack"
    );
    m.stop(0);
    m.advance(1);
    let first_hit = m.events[0]
        .iter()
        .find_map(|(_, e)| match e {
            EventKind::Damaged {
                target,
                amount,
                inflictor: None,
                ..
            } if *target == axe_id && *amount > 0 => Some(*amount),
            _ => None,
        })
        .expect("first Katana hit damage");
    assert!(
        !has_effect(m.hero(0), EffectId::KEZ_KATANA_SWAP),
        "S10-31: Katana swap bonus must be consumed on first Katana hit (still active; dmg_before={dmg_before}, dmg_now={})",
        m.hero(0).attack_damage
    );
    // Land a second unboosted Katana attack to confirm the first hit dealt exact +12% bonus damage.
    m.clear_events();
    let hp_before_second = m.hero(1).hp;
    m.issue(
        0,
        Order::Attack {
            target: Target::Unit(axe_id),
        },
    );
    assert!(
        m.until(60, |m| m.hero(1).hp < hp_before_second),
        "Kez must land second unboosted Katana attack"
    );
    let second_hit = m.events[0]
        .iter()
        .find_map(|(_, e)| match e {
            EventKind::Damaged {
                target,
                amount,
                inflictor: None,
                ..
            } if *target == axe_id && *amount > 0 => Some(*amount),
            _ => None,
        })
        .expect("second Katana hit damage");
    let expected_first = second_hit * 112 / 100;
    assert!(
        (first_hit - expected_first).abs() <= 10,
        "S10-31: Katana swap first hit must deal +12% bonus damage over unboosted hit (first={first_hit}, second={second_hit}, expected~={expected_first})"
    );
}

/// S10-32: Kez Echo Slash L4 deals 130 base + 75% attack damage on BOTH the opening
/// strike and the echo strike (Dota 7.42), so both strikes must deal equal damage.
#[test]
fn kez_echo_slash_deals_equal_damage_on_opening_and_echo_strikes() {
    let mut m = Scenario::duel(HeroId::KEZ, HeroId::AXE);
    m.settle_duel(ARENA, ARENA + Vec2::from_ints(200, 0));
    m.learn_to(0, AbilityId::ECHO_SLASH, 4);
    m.cheat(1, Cheat::Levels { count: 20 });
    m.clear_events();
    let axe_pos = m.hero(1).pos;
    let _face_at = axe_pos;
    m.face(0, _face_at);
    m.cast(0, AbilityId::ECHO_SLASH, Target::None);
    m.advance(60);
    let hits: Vec<i32> = m.events[0]
        .iter()
        .filter_map(|(_, e)| match e {
            EventKind::Damaged {
                inflictor: Some(Inflictor::Ability(AbilityId::ECHO_SLASH)),
                amount,
                ..
            } => Some(*amount),
            _ => None,
        })
        .collect();
    assert!(
        hits.len() >= 2,
        "Echo Slash must record both opening and echo strikes (got {hits:?})"
    );
    let diff = (hits[0] - hits[1]).abs();
    assert!(
        diff <= 5,
        "S10-32: Echo Slash opening and echo strikes must both deal base+75% attack damage, not (100%+base) vs (75%+0) (got strikes={hits:?})"
    );
}

/// S10-33: Kez Grappling Claw targeting a tree destroys the tree and ends at the
/// tree's position (Dota 7.41), rather than stopping 75u short.
#[test]
fn kez_grappling_claw_tree_lands_at_tree_position() {
    let mut m = Scenario::duel(HeroId::KEZ, HeroId::AXE);
    m.place(1, Vec2::from_ints(14000, 14000));
    let (tree_idx, tree) = m
        .trees()
        .iter()
        .copied()
        .enumerate()
        .find(|(_, t)| t.within(ARENA, Fixed::from_int(1500)))
        .expect("a tree near ARENA");
    // Place Kez 400u away from the tree in open ground.
    let start = tree + Vec2::from_ints(-400, 0);
    m.place(0, start);
    m.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
    m.learn_to(0, AbilityId::GRAPPLING_CLAW, 4);
    let _face_at = tree;
    m.face(0, _face_at);
    m.cast(0, AbilityId::GRAPPLING_CLAW, Target::Pos(tree));
    m.advance(45);
    let end_pos = m.hero(0).pos;
    let dist_sq = end_pos.distance_squared(tree);
    assert!(
        dist_sq <= Fixed::from_int(10).squared_raw(),
        "S10-33: Grappling Claw on a tree must end at exact tree position {tree:?}, not stop 75u short (got {end_pos:?})"
    );
    assert!(
        m.views[0].felled_trees.contains(&(tree_idx as u32)),
        "S10-33: Grappling Claw on a tree must destroy the targeted tree {tree_idx}"
    );
}

/// S10-34: Meepo Geomancy innate must grant +1 HP regen when within 250u of a tree
/// (Dota 7.41).
#[test]
fn meepo_geomancy_grants_tree_hp_regen_near_trees() {
    let mut m = Scenario::duel(HeroId::MEEPO, HeroId::AXE);
    m.place(1, Vec2::from_ints(14000, 14000));
    // Place Meepo in open clearing (no tree within 250u) and record HP regen.
    let open = Vec2::from_ints(8192, 8192);
    assert!(
        m.trees()
            .iter()
            .all(|t| !t.within(open, Fixed::from_int(250))),
        "fixture open spot must have no tree within 250u"
    );
    m.place(0, open);
    m.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 5);
    let regen_open = m.hero(0).hp_regen;
    // Move Meepo next to a tree (within 250u).
    let tree = m
        .trees()
        .iter()
        .copied()
        .find(|t| t.within(ARENA, Fixed::from_int(1500)))
        .expect("a tree near ARENA");
    m.place(0, tree + Vec2::from_ints(-80, 0));
    m.advance(5);
    let regen_tree = m.hero(0).hp_regen;
    assert!(
        regen_tree >= regen_open + Fixed::from_ratio(9, 10),
        "S10-34: Meepo Geomancy must grant +1 HP regen within 250u of a tree (open={regen_open:?}, near_tree={regen_tree:?})"
    );
}

/// S10-35: Meepo Shard Divided We Stand damage sharing must ONLY share damage with
/// a carried Meepo, NOT with a carried allied lane creep (Dota 7.42).
#[test]
fn meepo_shard_divided_we_stand_does_not_share_damage_with_carried_allied_creep() {
    let mut m = Scenario::duel(HeroId::MEEPO, HeroId::LINA);
    m.settle_duel(ARENA, ARENA + Vec2::from_ints(300, 0));
    m.cheat(0, Cheat::Levels { count: 10 });
    m.learn(0, AbilityId::DIVIDED_WE_STAND);
    m.cheat(0, Cheat::ToggleUpgrade { scepter: false }); // Shard
    m.cheat(
        0,
        Cheat::CreateCreeps {
            enemy: false,
            at: ARENA + Vec2::from_ints(60, 0),
        },
    );
    let creep = m.views[0]
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepMelee)
        .expect("allied creep spawned")
        .id;
    let creep_hp_before = m.views[0].unit(creep).expect("creep").hp;
    // Pick up the allied creep via Divided We Stand Shard active.
    m.cast(0, AbilityId::DIVIDED_WE_STAND, Target::Unit(creep));
    assert!(
        m.until(25, |m| has_effect(m.hero(0), EffectId::FLING_CARRIER)),
        "Meepo must pick up the allied creep"
    );
    // Have enemy Lina cast Laguna Blade (500 magic -> ~375 after 25% MR) onto Meepo.
    m.cheat(1, Cheat::Levels { count: 10 });
    m.learn(1, AbilityId::LAGUNA_BLADE);
    let meepo_for_lina = m.handle(1, 0);
    let meepo_pos = m.hero(0).pos;
    m.face(1, meepo_pos);
    m.cast(1, AbilityId::LAGUNA_BLADE, Target::Unit(meepo_for_lina));
    m.advance(35);
    let creep_hp_after = m.views[0].unit(creep).map_or(0, |u| u.hp);
    assert_eq!(
        creep_hp_after, creep_hp_before,
        "S10-35: Meepo carrying an allied creep must NOT share enemy damage with the creep (creep HP {creep_hp_before} -> {creep_hp_after})"
    );
}

/// S10-36: Meepo Shard Fling (`FLING_RELEASE`) must throw the carried clone at 1000 speed
/// (KV `fling_movespeed = 1000`: 600u takes ~0.6s = 18 ticks), not teleport instantaneously in 0 ticks.
#[test]
fn meepo_shard_fling_travels_at_1000_speed_instead_of_instant_teleport() {
    let mut m = Scenario::duel(HeroId::MEEPO, HeroId::AXE);
    m.settle_duel(ARENA, ARENA + Vec2::from_ints(600, 0));
    m.cheat(0, Cheat::Levels { count: 10 });
    m.learn(0, AbilityId::DIVIDED_WE_STAND);
    m.cheat(0, Cheat::ToggleUpgrade { scepter: false }); // Shard
    let clone = m.views[0]
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Hero && u.id != m.handle(0, 0))
        .expect("Meepo clone exists")
        .id;
    m.cast(0, AbilityId::DIVIDED_WE_STAND, Target::Unit(clone));
    assert!(
        m.until(25, |m| has_effect(m.hero(0), EffectId::FLING_CARRIER)),
        "Meepo must pick up clone"
    );
    let axe_pos = m.hero(1).pos;
    m.face(0, axe_pos);
    m.clear_events();
    m.cast(0, AbilityId::FLING_RELEASE, Target::Pos(axe_pos));
    assert!(
        m.until(30, |m| {
            m.events[0].iter().any(|(_, e)| {
                matches!(
                    e,
                    EventKind::AbilityCast {
                        ability: AbilityId::FLING_RELEASE,
                        ..
                    }
                )
            })
        }),
        "Fling release must cast"
    );
    let cast_tick = m.game.tick();
    // On the exact cast tick, a 600u throw at 1000 speed (~18 ticks) must still be in flight,
    // NOT already teleported to Axe's position.
    let clone_pos = m.views[0].unit(clone).expect("clone visible").pos;
    assert!(
        !clone_pos.within(axe_pos, Fixed::from_int(100)),
        "S10-36: Fling at 600u must travel at 1000 speed (~18 ticks), not teleport immediately to {axe_pos:?} on cast tick (clone_pos={clone_pos:?})"
    );
    // Advance tick-by-tick until the thrown clone reaches axe_pos and verify 1000 u/s (~18t) flight law.
    let mut landed_elapsed = None;
    for _ in 0..40 {
        m.advance(1);
        let pos = m.views[0].unit(clone).expect("clone visible").pos;
        if pos.within(axe_pos, Fixed::from_int(32)) {
            landed_elapsed = Some(m.game.tick() - cast_tick);
            break;
        }
    }
    let flight_ticks = landed_elapsed.expect("S10-36: flung clone must reach target position");
    assert!(
        (16..=20).contains(&flight_ticks),
        "S10-36: 600u Fling at 1000 u/s must take ~18 ticks (16..=20), took {flight_ticks}"
    );
}

/// S10-37: Divided We Stand apportions item proc chances across Meepos (Dota 7.41);
/// with 4 Meepos (75% penalty), MKB's 80% pierce chance must scale to 20%, not stay 80%.
#[test]
fn meepo_divided_we_stand_apportions_item_proc_chance_across_clones() {
    let measure_mkb_procs = |ult_level: u8| -> (u32, u32) {
        let mut m = Scenario::duel(HeroId::MEEPO, HeroId::AXE);
        m.settle_duel(ARENA, ARENA + Vec2::from_ints(120, 0));
        m.cheat(0, Cheat::Levels { count: 20 });
        if ult_level > 0 {
            m.learn_to(0, AbilityId::DIVIDED_WE_STAND, ult_level);
        }
        m.cheat(1, Cheat::Levels { count: 24 });
        let _ = m.item(1, "item_heart");
        let _ = m.item(1, "item_heart");
        let _ = m.item(0, "item_monkey_king_bar");
        let _ = m.item(0, "item_moon_shard");
        let _ = m.item(0, "item_moon_shard");
        // Move any clones far away so ONLY main Meepo attacks Axe.
        let main_id = m.handle(0, 0);
        let clones: Vec<EntityId> = m.views[0]
            .units
            .iter()
            .filter(|u| u.team == Team::Radiant && u.kind == UnitKind::Hero && u.id != main_id)
            .map(|u| u.id)
            .collect();
        assert_eq!(
            clones.len(),
            usize::from(ult_level),
            "Divided We Stand rank {ult_level} must spawn {ult_level} clones"
        );
        for clone in clones {
            m.issue_as(
                0,
                clone,
                Order::Move {
                    target: Target::Pos(ARENA + Vec2::from_ints(-1500, 0)),
                },
            );
        }
        m.advance(20);
        m.clear_events();
        let axe_id = m.handle(0, 1);
        m.issue(
            0,
            Order::Attack {
                target: Target::Unit(axe_id),
            },
        );
        let mut attacks = 0u32;
        let mut mkb_procs = 0u32;
        for _ in 0..(35 * SECOND) {
            m.advance(1);
            for (_, ev) in m.events[0].drain(..) {
                match ev {
                    EventKind::Damaged {
                        source: Some(s),
                        inflictor: None,
                        ..
                    } if s == main_id => attacks += 1,
                    EventKind::Damaged {
                        source: Some(s),
                        inflictor: Some(Inflictor::Item(id)),
                        ..
                    } if s == main_id && Some(id) == item_by_key("item_monkey_king_bar") => {
                        mkb_procs += 1;
                    }
                    _ => {}
                }
            }
            if attacks >= 40 {
                break;
            }
        }
        assert!(
            attacks >= 40,
            "main Meepo (ult_level={ult_level}) must complete >=40 attacks (got {attacks})"
        );
        (mkb_procs, attacks)
    };

    // Compare seeded PRD MKB procs across clone counts:
    // 1 Meepo (L0 ult, 0% penalty -> 80% chance): ~32/40 procs.
    // 2 Meepos (L1 ult, 50% penalty -> 40% chance): ~16/40 procs.
    // 4 Meepos (L3 ult, 75% penalty -> 20% chance): ~8/40 procs.
    let (procs_1, hits_1) = measure_mkb_procs(0);
    let (procs_2, hits_2) = measure_mkb_procs(1);
    let (procs_4, hits_4) = measure_mkb_procs(3);
    assert!(
        procs_1 >= 26 && procs_2 < procs_1 && procs_4 < procs_2 && procs_4 <= 14,
        "S10-37: Divided We Stand must apportion MKB pierce chance monotonically across clone counts \
         (1 Meepo={procs_1}/{hits_1}, 2 Meepos={procs_2}/{hits_2}, 4 Meepos={procs_4}/{hits_4})"
    );
}

/// S10-39: Undying Bite (Shard) creep-converted zombies must inherit the L15 `+20`
/// Zombie Damage talent (Dota 7.42), matching Tombstone zombies.
#[test]
fn undying_bite_creep_zombie_inherits_l15_zombie_damage_talent() {
    let measure = |with_talent: bool| -> i32 {
        let mut m = Scenario::duel(HeroId::UNDYING, HeroId::AXE);
        m.settle_duel(ARENA, ARENA + Vec2::from_ints(1500, 0));
        m.cheat(0, Cheat::Levels { count: 14 });
        m.cheat(0, Cheat::ToggleUpgrade { scepter: false }); // Shard
        if with_talent {
            // L15 talent `special_bonus_unique_undying` (slot 2): +20 Zombie Damage.
            m.issue(
                0,
                Order::LearnTalent {
                    talent: TalentSlot(2),
                },
            );
        }
        m.cheat(
            0,
            Cheat::CreateCreeps {
                enemy: true,
                at: ARENA + Vec2::from_ints(120, 0),
            },
        );
        let enemy_creep = m.views[0]
            .units
            .iter()
            .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
            .expect("enemy creep spawned")
            .id;
        let face_at = m.views[0].unit(enemy_creep).unwrap().pos;
        m.face(0, face_at);
        m.cast(0, AbilityId::UNDYING_BITE, Target::Unit(enemy_creep));
        assert!(
            m.until(25, |m| {
                m.views[0]
                    .units
                    .iter()
                    .any(|u| u.team == Team::Radiant && u.kind == UnitKind::Summon)
            }),
            "Undying Bite must convert enemy creep into a Zombie summon"
        );
        m.views[0]
            .units
            .iter()
            .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Summon)
            .expect("converted zombie")
            .attack_damage
    };

    let base_dmg = measure(false);
    let talented_dmg = measure(true);
    // KV `npc_dota_unit_undying_zombie` AttackDamageMin is 34; L15 talent adds exact +20 -> 54.
    assert_eq!(
        talented_dmg - base_dmg,
        20,
        "S10-39: Undying Bite creep zombie must inherit L15 +20 Zombie Damage talent (base={base_dmg}, talented={talented_dmg})"
    );
}

/// S10-41: Windranger L25 Powershot Execute threshold (10%-16% max HP) must reduce
/// by 15% per unit pierced (Dota 7.41 / 7.41c). Piercing 3 creeps drops
/// 16% -> 16% * 0.85^3 = 9.83%, so an enemy hero at ~14% HP (post-damage) must survive.
#[test]
fn windranger_l25_powershot_execute_threshold_reduces_per_unit_pierced() {
    let run = |spawn_creeps: bool| -> bool {
        let mut m = Scenario::duel(HeroId::WINDRUNNER, HeroId::AXE);
        m.settle_duel(ARENA, ARENA + Vec2::from_ints(600, 0));
        m.cheat(0, Cheat::Levels { count: 24 });
        m.learn_to(0, AbilityId::POWERSHOT, 4);
        // L25 talent `special_bonus_unique_windranger_7` (slot 7): Powershot Execute.
        m.issue(
            0,
            Order::LearnTalent {
                talent: TalentSlot(7),
            },
        );
        m.cheat(1, Cheat::Levels { count: 24 });
        let _ = m.item(1, "item_heart");
        let _ = m.item(1, "item_heart");
        if spawn_creeps {
            // Spawn a Dire creep wave directly between Windranger and Axe and freeze them in line
            // so the arrow deterministically pierces >= 3 creeps before hitting Axe.
            m.cheat(
                0,
                Cheat::CreateCreeps {
                    enemy: true,
                    at: ARENA + Vec2::from_ints(280, 0),
                },
            );
            let creeps: Vec<_> = m.views[0]
                .units
                .iter()
                .filter(|u| u.team == Team::Dire && bota_core::kind_def(u.kind).creep)
                .map(|u| u.id)
                .collect();
            for creep in creeps {
                m.cheat(
                    0,
                    Cheat::Stun {
                        target: Target::Unit(creep),
                        ticks: 120,
                    },
                );
            }
        }
        m.advance(2);
        // With 2x Heart (~5000+ max HP), 16% -> ~800 HP; after Powershot (~180-300 post-MR dmg),
        // post-hit HP is ~11-12% — strictly below 16% (unpierced executes) and strictly above
        // 16% * 0.85^3 = 9.83% (piercing >= 3 creeps must survive!).
        m.cheat(
            1,
            Cheat::SetPools {
                health: 16,
                mana: 100,
            },
        );
        let axe_id = m.handle(1, 1);
        let axe_pos = m.hero(1).pos;
        m.face(0, axe_pos);
        m.cast(0, AbilityId::POWERSHOT, Target::Pos(axe_pos));
        m.advance(60);
        m.views[1].unit(axe_id).is_some_and(|u| u.hp > 0)
    };

    assert!(
        !run(false),
        "S10-41: unpierced full-channel L25 Powershot (16% execute threshold) must execute Axe at ~11% post-hit HP"
    );
    assert!(
        run(true),
        "S10-41: L25 Powershot execute threshold must decay x0.85 per unit pierced; after piercing creeps Axe at ~12% post-hit HP must survive"
    );
}

/// S10-43: Mana Draught KV declares `DOTA_UNIT_TARGET_HERO`, so targeting an allied
/// lane creep must be rejected rather than buffing the creep.
#[test]
fn mana_draught_rejects_allied_lane_creep_target() {
    let picks = [(Team::Radiant, HeroId::LINA), (Team::Dire, HeroId::AXE)];
    let mut m = Scenario::with_neutral_artifact(&picks, 0, 2, "item_mana_draught");
    m.settle_duel(ARENA, ARENA + Vec2::from_ints(2000, 0));
    m.cheat(
        0,
        Cheat::CreateCreeps {
            enemy: false,
            at: ARENA + Vec2::from_ints(150, 0),
        },
    );
    let creep = m.views[0]
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepMelee)
        .expect("allied creep spawned")
        .id;
    let effects_before: Vec<EffectId> = m.views[0]
        .unit(creep)
        .map(|u| u.effects.iter().map(|e| e.id).collect())
        .unwrap_or_default();
    let rejections = m.submit(
        0,
        Order::Use {
            slot: ItemSlot(bota_proto::NEUTRAL_SLOT as u8),
            target: Target::Unit(creep),
        },
    );
    let md_cd = m.hero(0).neutral.map_or(0, |n| n.cooldown_left);
    let creep_effects: Vec<EffectId> = m.views[0]
        .unit(creep)
        .map(|u| u.effects.iter().map(|e| e.id).collect())
        .unwrap_or_default();
    assert!(
        !rejections.is_empty()
            && md_cd == 0
            && creep_effects == effects_before
            && !creep_effects.contains(&EffectId::MANA_DRAUGHT)
            && !creep_effects.contains(&EffectId::CLARITY),
        "S10-43: Mana Draught (DOTA_UNIT_TARGET_HERO) must reject an allied lane creep target without going on cooldown or buffing the creep (rejections={rejections:?}, md_cd={md_cd}, before={effects_before:?}, after={creep_effects:?})"
    );
}

/// S10-44: Harpy Scout Take Off drains 4% of max mana per second (8 mana/s at 200 max
/// mana; KV `cost_per_second=4`, Dota 7.31c), NOT flat 4 mana/s.
#[test]
fn harpy_scout_take_off_drains_four_percent_max_mana_per_second() {
    let mut m = Scenario::duel(HeroId::CHEN, HeroId::AXE);
    m.cheat(0, Cheat::AllVision { on: true });
    let harpy = m.dominate_neutral(0, NeutralKind::HarpyScout);
    m.cast_from_unit(0, harpy, NeutralAbility::TakeOff.id(), Target::None);
    assert!(
        m.until(60, |m| {
            m.views[0]
                .unit(harpy)
                .is_some_and(|u| has_status(u, StatusFlags::DISARMED))
        }),
        "Harpy Scout Take Off must activate"
    );
    let before = m.views[0].unit(harpy).expect("harpy visible");
    let max_mana = before.max_mana;
    let mana_before = before.mana;
    assert_eq!(max_mana, 200, "Harpy Scout max mana is 200");
    // Advance 5 seconds: Harpy mana regen is 1.0/s (+5 mana).
    // Expected drain at 4% max mana/s = 8/s (-40 mana) -> net -35 mana.
    // Buggy flat 4/s drain = -20 mana -> net -15 mana.
    m.advance(5 * SECOND);
    let mana_after = m.views[0].unit(harpy).expect("harpy visible").mana;
    let net_loss = mana_before - mana_after;
    assert!(
        (34..=36).contains(&net_loss),
        "S10-44: Harpy Scout Take Off must drain exact 4% max mana/s (8/s minus 1/s regen = 35 mana over 5s), got net_loss={net_loss} ({mana_before} -> {mana_after})"
    );
}
