//! Dota 7.42a parity RED E2E tests (`pv4-s03`).
//!
//! Each test drives a real `LocalMatch` (and `bota_replay` where applicable)
//! through ordinary player orders and cheats, asserting the documented Dota 2
//! 7.42a behavior so each defect fails deterministically until fixed.

#![allow(clippy::too_many_lines)]

mod common;

use bota_core::{DOTA_ID, NeutralKind, item_by_key, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, DamageKind, EffectId, EntityId, EventKind, Fixed, HeroId,
    ItemId, ItemSlot, Order, OutgoingOrder, ReplayRecord, ServerMsg, SlotId, SlotOrder,
    StatusFlags, TalentSlot, Target, Team, UnitKind, UnitView, Vec2, WorldView,
};
use bota_replay::project::TeamProjector;
use bota_server::{game::OrderDelay, local::LocalMatch};

const RADIANT: Vec2 = Vec2::from_ints(8000, 5000);
const DIRE: Vec2 = Vec2::from_ints(8250, 5000);

struct Arena {
    game: LocalMatch,
    seats: usize,
    views: Vec<Option<WorldView>>,
    events: Vec<Vec<EventKind>>,
    start_info: Option<bota_proto::MatchInfo>,
}

impl Arena {
    fn new_with_recording(roster: &[(Team, HeroId)], recorded: bool) -> Self {
        let teams: Vec<Team> = roster.iter().map(|&(t, _)| t).collect();
        let mut config = common::match_config(DOTA_ID, &teams);
        config.immortal_heroes = false;
        for (i, &(_, hero)) in roster.iter().enumerate() {
            config.picks[i].hero = hero;
        }
        let delays = vec![OrderDelay::NONE; roster.len()];
        let (game, initial) = if recorded {
            LocalMatch::new_recorded(&config, &delays).expect("start recorded arena")
        } else {
            LocalMatch::new(&config, &delays).expect("start arena")
        };
        let mut arena = Self {
            game,
            seats: roster.len(),
            views: vec![None; roster.len()],
            events: vec![Vec::new(); roster.len()],
            start_info: None,
        };
        arena.record(initial);
        arena.cheat(0, Cheat::CreepSpawning { on: false });
        for (i, &(team, _)) in roster.iter().enumerate() {
            let offset = (i as i32) * 120;
            let spot = match team {
                Team::Radiant => RADIANT + Vec2::from_ints(0, offset),
                _ => DIRE + Vec2::from_ints(0, offset),
            };
            arena.place(i, spot);
        }
        arena.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
        arena.clear_events();
        arena
    }

    fn new(roster: &[(Team, HeroId)]) -> Self {
        Self::new_with_recording(roster, false)
    }

    fn duel(radiant: HeroId, dire: HeroId) -> Self {
        Self::new(&[(Team::Radiant, radiant), (Team::Dire, dire)])
    }

    fn duel_recorded(radiant: HeroId, dire: HeroId) -> Self {
        Self::new_with_recording(&[(Team::Radiant, radiant), (Team::Dire, dire)], true)
    }

    fn record(&mut self, streams: Vec<Vec<ServerMsg>>) {
        for (seat, stream) in streams.into_iter().enumerate() {
            for message in stream {
                match message {
                    ServerMsg::MatchStart { info } => {
                        if self.start_info.is_none() {
                            self.start_info = Some(info);
                        }
                    }
                    ServerMsg::Snapshot { view } => self.views[seat] = Some(view),
                    ServerMsg::Events { events, .. } => self.events[seat].extend(events),
                    _ => {}
                }
            }
        }
    }

    fn clear_events(&mut self) {
        for ev in &mut self.events {
            ev.clear();
        }
    }

    fn try_order_from(
        &mut self,
        seat: usize,
        unit: Option<EntityId>,
        order: Order,
    ) -> Vec<bota_proto::RejectReason> {
        let tick = self.game.tick();
        let outgoing = [OutgoingOrder {
            seq: tick,
            seen: tick,
            unit,
            order,
            queue: false,
        }];
        let mut orders: Vec<&[OutgoingOrder]> = vec![&[]; self.seats];
        orders[seat] = &outgoing;
        let streams = self.game.step(&orders).expect("step order");
        let rejected: Vec<_> = streams[seat]
            .iter()
            .filter_map(|message| match message {
                ServerMsg::OrderRejected { reason, .. } => Some(*reason),
                _ => None,
            })
            .collect();
        self.record(streams);
        rejected
    }

    fn order_from(&mut self, seat: usize, unit: Option<EntityId>, order: Order) {
        let rejected = self.try_order_from(seat, unit, order);
        assert!(
            rejected.is_empty(),
            "order {order:?} for seat {seat} was rejected: {rejected:?}"
        );
    }

    fn order(&mut self, seat: usize, order: Order) {
        self.order_from(seat, None, order);
    }

    fn cheat(&mut self, seat: usize, cheat: Cheat) {
        self.order(seat, Order::Cheat { cheat });
    }

    fn place(&mut self, seat: usize, at: Vec2) {
        self.cheat(seat, Cheat::Teleport { at });
        self.stop(seat);
    }

    fn stop(&mut self, seat: usize) {
        self.order(
            seat,
            Order::Move {
                target: Target::None,
            },
        );
    }

    fn advance(&mut self, ticks: u32) {
        let empty: Vec<&[OutgoingOrder]> = vec![&[]; self.seats];
        for _ in 0..ticks {
            let streams = self.game.step(&empty).expect("step arena");
            self.record(streams);
        }
    }

    fn until(&mut self, ticks: u32, ready: impl Fn(&Self) -> bool) -> bool {
        for _ in 0..ticks {
            if ready(self) {
                return true;
            }
            self.advance(1);
        }
        ready(self)
    }

    fn view(&self, seat: usize) -> &WorldView {
        self.views[seat].as_ref().expect("seat snapshot")
    }

    fn handle(&self, viewer: usize, seat: usize) -> EntityId {
        let entity = self.game.hero_of(seat).expect("seat hero");
        self.game
            .handle_of(viewer, entity)
            .expect("visible hero handle")
    }

    fn hero(&self, seat: usize) -> &UnitView {
        self.view(seat)
            .unit(self.handle(seat, seat))
            .expect("own hero")
    }

    fn slot(&self, seat: usize, ability: AbilityId) -> AbilitySlot {
        let index = self
            .hero(seat)
            .abilities
            .iter()
            .position(|entry| entry.id == ability)
            .unwrap_or_else(|| panic!("seat {seat} lacks {ability:?}"));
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

    fn learn_n(&mut self, seat: usize, ability: AbilityId, times: usize) {
        for _ in 0..times {
            self.learn(seat, ability);
        }
    }

    fn learn_talent_key(&mut self, seat: usize, hero: HeroId, key: &str) {
        let keys = bota_core::hero_talent_keys(hero).expect("hero talent keys");
        let idx = keys
            .iter()
            .position(|&k| k == key)
            .unwrap_or_else(|| panic!("{hero:?} lacks talent key {key}"));
        self.order(
            seat,
            Order::LearnTalent {
                talent: TalentSlot(idx as u8),
            },
        );
    }

    fn cast(&mut self, seat: usize, ability: AbilityId, target: Target) {
        self.order(
            seat,
            Order::Cast {
                slot: self.slot(seat, ability),
                target,
            },
        );
    }

    fn give_item(&mut self, seat: usize, item: ItemId) -> ItemSlot {
        self.cheat(seat, Cheat::Item { item });
        let slot = self
            .hero(seat)
            .items
            .iter()
            .position(|entry| entry.is_some_and(|held| held.id == item))
            .unwrap_or_else(|| panic!("seat {seat} lacks {item:?}"));
        ItemSlot(slot as u8)
    }

    fn give_item_key(&mut self, seat: usize, key: &str) -> ItemSlot {
        let id = item_by_key(key).unwrap_or_else(|| panic!("unknown item key {key}"));
        self.give_item(seat, id)
    }

    fn use_item(&mut self, seat: usize, slot: ItemSlot, target: Target) {
        self.order(seat, Order::Use { slot, target });
    }
}

fn has_effect(unit: &UnitView, id: EffectId) -> bool {
    unit.effects.iter().any(|e| e.id == id)
}

fn has_status(unit: &UnitView, flag: u32) -> bool {
    (unit.statuses.bits & flag) != 0
}

// ============================================================================
// 1. Anti-Mage
// ============================================================================

/// S03-01: Mana Void must apply its 0.3s mini-stun to ALL enemy units in the 500 AoE, not only
/// the primary target (Dota 7.32e+, unchanged through 7.42a).
#[test]
fn s03_01_antimage_mana_void_mini_stuns_all_enemies_in_aoe() {
    let mut arena = Arena::new(&[
        (Team::Radiant, HeroId::ANTIMAGE),
        (Team::Dire, HeroId::SVEN),
        (Team::Dire, HeroId::AXE),
    ]);
    arena.cheat(0, Cheat::Levels { count: 5 });
    arena.learn(0, AbilityId::MANA_VOID);
    arena.place(0, RADIANT);
    arena.place(1, RADIANT + Vec2::from_ints(200, 0));
    arena.place(2, RADIANT + Vec2::from_ints(340, 0));
    arena.cheat(
        1,
        Cheat::SetPools {
            health: 100,
            mana: 50,
        },
    );
    arena.cheat(
        2,
        Cheat::SetPools {
            health: 100,
            mana: 50,
        },
    );

    let sven = arena.handle(0, 1);
    arena.cast(0, AbilityId::MANA_VOID, Target::Unit(sven));
    assert!(
        arena.until(30, |a| has_status(a.hero(1), StatusFlags::STUNNED)),
        "Mana Void must mini-stun the primary target"
    );
    assert!(
        has_status(arena.hero(2), StatusFlags::STUNNED),
        "Mana Void must also apply its mini-stun to secondary enemies within the 500 AoE"
    );
}

// ============================================================================
// 2. Broodmother
// ============================================================================

/// S03-03: Broodmother's Level 25 `-0.15s BAT during Insatiable Hunger` talent must also reduce
/// Spiderlings' Base Attack Time from `1.60s` to `1.45s` while Insatiable Hunger is active
/// (Dota 7.41 / 7.41c).
#[test]
fn s03_03_broodmother_l25_bat_talent_applies_to_spiderlings() {
    let mut arena = Arena::duel(HeroId::BROODMOTHER, HeroId::AXE);
    arena.cheat(0, Cheat::Levels { count: 24 });
    arena.learn_n(0, AbilityId::SPAWN_SPIDERLINGS, 3);
    arena.learn_n(0, AbilityId::INSATIABLE_HUNGER, 4);
    arena.learn_talent_key(0, HeroId::BROODMOTHER, "special_bonus_unique_broodmother_1");
    arena.place(0, RADIANT);
    arena.place(1, RADIANT + Vec2::from_ints(1200, 0));

    // Spawn an enemy lane creep right next to Broodmother and kill it with Spawn Spiderlings.
    arena.cheat(
        1,
        Cheat::CreateCreeps {
            enemy: false,
            at: RADIANT + Vec2::from_ints(180, 0),
        },
    );
    let creep = arena
        .view(0)
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
        .expect("dire melee creep spawned")
        .id;
    arena.cheat(
        0,
        Cheat::Damage {
            target: Target::Unit(creep),
            amount: 450,
            kind: DamageKind::Pure,
        },
    );
    arena.cast(0, AbilityId::SPAWN_SPIDERLINGS, Target::Unit(creep));
    assert!(
        arena.until(60, |a| {
            a.view(0)
                .units
                .iter()
                .any(|u| u.owner == Some(SlotId(0)) && u.kind == UnitKind::Summon)
        }),
        "Spawn Spiderlings kill must summon Spiderlings"
    );

    arena.cast(0, AbilityId::INSATIABLE_HUNGER, Target::None);
    assert!(
        arena.until(30, |a| {
            a.view(0).units.iter().any(|u| {
                u.owner == Some(SlotId(0))
                    && u.kind == UnitKind::Summon
                    && has_effect(u, EffectId::INSATIABLE_HUNGER)
            })
        }),
        "Spiderlings within 1200 range must receive Insatiable Hunger"
    );

    let spiderling = arena
        .view(0)
        .units
        .iter()
        .find(|u| {
            u.owner == Some(SlotId(0))
                && u.kind == UnitKind::Summon
                && has_effect(u, EffectId::INSATIABLE_HUNGER)
        })
        .expect("buffed spiderling");
    let expected_bat_ms = 1450;
    assert_eq!(
        spiderling.attack_time, expected_bat_ms,
        "L25 Insatiable Hunger BAT talent must reduce Spiderling BAT from 1600ms to 1450ms, got {}ms",
        spiderling.attack_time
    );
}

/// S03-04: Spider's Milk must stack across multiple kills instead of overwriting an active
/// hero-kill heal with a smaller creep-kill heal (Dota 7.36+).
#[test]
fn s03_04_broodmother_spiders_milk_stacks_across_kills() {
    let mut arena = Arena::duel(HeroId::BROODMOTHER, HeroId::AXE);
    arena.cheat(0, Cheat::Levels { count: 9 });
    arena.place(0, RADIANT);
    arena.place(1, RADIANT + Vec2::from_ints(120, 0));
    // Spawn a Dire lane creep right beside Broodmother as well.
    arena.cheat(
        1,
        Cheat::CreateCreeps {
            enemy: false,
            at: RADIANT + Vec2::from_ints(-120, 0),
        },
    );
    let creep = arena
        .view(0)
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
        .expect("dire melee creep");
    let creep_id = creep.id;
    let creep_max_hp = creep.max_hp;
    let axe = arena.handle(0, 1);
    let axe_max_hp = arena.hero(1).max_hp;

    // Put Broodmother at 20% HP so full heal fits without capping.
    arena.cheat(
        0,
        Cheat::SetPools {
            health: 20,
            mana: 100,
        },
    );
    let hp_before = arena.hero(0).hp;

    // Drop Axe to 1% HP and the lane creep to ~30 HP so one Broodmother attack kills each cleanly
    // (real hero/creep kills attributed to Broodmother, not sourceless Cheat::Damage).
    arena.cheat(
        1,
        Cheat::SetPools {
            health: 1,
            mana: 100,
        },
    );
    arena.cheat(
        0,
        Cheat::Damage {
            target: Target::Unit(creep_id),
            amount: 520,
            kind: DamageKind::Pure,
        },
    );

    let brood_id = arena.hero(0).id;
    arena.clear_events();

    // Kill the enemy hero first (large hero Spider's Milk buff).
    arena.order(
        0,
        Order::Attack {
            target: Target::Unit(axe),
        },
    );
    assert!(
        arena.until(45, |a| has_effect(a.hero(0), EffectId::SPIDERS_MILK_HEAL)),
        "hero kill must grant Spider's Milk"
    );
    // Kill the lane creep right afterward while the hero buff is still ticking.
    arena.order(
        0,
        Order::Attack {
            target: Target::Unit(creep_id),
        },
    );
    assert!(
        arena.until(45, |a| a.view(0).unit(creep_id).is_none()),
        "Broodmother must kill the low-HP lane creep while hero Spider's Milk is active"
    );
    // Let both 3.0s heals complete.
    arena.advance(105);
    let milk_healed: i32 = arena.events[0]
        .iter()
        .filter_map(|ev| match *ev {
            EventKind::Healed {
                target,
                amount,
                inflictor: Some(bota_proto::Inflictor::Ability(AbilityId::SPIDERS_MILK)),
                ..
            } if target == brood_id => Some(amount),
            _ => None,
        })
        .sum();
    let gained = arena.hero(0).hp - hp_before;
    // Spider's Milk heals based on each fallen victim's max HP over 6 pulses (0.5s * 6 = 3.0s).
    // At hero level 10: kill_heal_heroes = 2.9 + 0.1 * 10 = 3.9% per pulse; kill_creeps_penalty = 40% (60% kept).
    let expected_hero_heal = 6 * (axe_max_hp * 39 / 1000);
    let expected_creep_heal = 6 * (creep_max_hp * 39 * 60 / 100_000);
    let expected_stacked = expected_hero_heal + expected_creep_heal;
    assert_eq!(
        milk_healed, expected_stacked,
        "Spider's Milk must stack hero kill ({expected_hero_heal} HP from axe_max_hp={axe_max_hp}) + creep kill ({expected_creep_heal} HP from creep_max_hp={creep_max_hp}) heals (expected {expected_stacked} HP, milk_healed={milk_healed}, net hp gained={gained})"
    );
}

/// S03-05: Spiderlings killing units must spawn Spiderlings (`325` HP) rather than pre-7.36
/// Spiderites (`120` HP).
#[test]
fn s03_05_broodmother_spiderlings_spawn_spiderlings_not_spiderites() {
    let mut arena = Arena::duel(HeroId::BROODMOTHER, HeroId::AXE);
    arena.cheat(0, Cheat::Levels { count: 5 });
    arena.learn(0, AbilityId::SPAWN_SPIDERLINGS);
    arena.place(0, RADIANT);
    arena.place(1, RADIANT + Vec2::from_ints(1500, 0));

    // Spawn first Dire creep and kill with Spawn Spiderlings to create Spiderlings.
    arena.cheat(
        1,
        Cheat::CreateCreeps {
            enemy: false,
            at: RADIANT + Vec2::from_ints(150, 0),
        },
    );
    let creep1 = arena
        .view(0)
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
        .expect("first creep")
        .id;
    arena.cheat(
        0,
        Cheat::Damage {
            target: Target::Unit(creep1),
            amount: 460,
            kind: DamageKind::Pure,
        },
    );
    arena.cast(0, AbilityId::SPAWN_SPIDERLINGS, Target::Unit(creep1));
    assert!(
        arena.until(60, |a| {
            a.view(0)
                .units
                .iter()
                .any(|u| u.owner == Some(SlotId(0)) && u.kind == UnitKind::Summon)
        }),
        "first Spiderlings must spawn"
    );
    let gen1_ids: Vec<EntityId> = arena
        .view(0)
        .units
        .iter()
        .filter(|u| u.owner == Some(SlotId(0)) && u.kind == UnitKind::Summon)
        .map(|u| u.id)
        .collect();
    // Move Broodmother far away so only Spiderlings kill the second creep.
    arena.place(0, RADIANT + Vec2::from_ints(-1200, 0));
    let spider_pos = arena.view(0).unit(gen1_ids[0]).expect("spiderling 1").pos;

    arena.cheat(
        1,
        Cheat::CreateCreeps {
            enemy: false,
            at: spider_pos + Vec2::from_ints(80, 0),
        },
    );
    let creep2 = arena
        .view(0)
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
        .expect("second creep")
        .id;
    // Leave creep2 at very low HP so the Spiderlings kill it quickly with Poison Sting.
    arena.cheat(
        0,
        Cheat::Damage {
            target: Target::Unit(creep2),
            amount: 520,
            kind: DamageKind::Pure,
        },
    );
    for &sp in &gen1_ids {
        arena.order_from(
            0,
            Some(sp),
            Order::Attack {
                target: Target::Unit(creep2),
            },
        );
    }
    assert!(
        arena.until(90, |a| {
            a.view(0).units.iter().any(|u| {
                u.owner == Some(SlotId(0))
                    && u.kind == UnitKind::Summon
                    && !gen1_ids.contains(&u.id)
            })
        }),
        "Spiderling killing a creep must spawn a second-generation spider"
    );
    let gen2 = arena
        .view(0)
        .units
        .iter()
        .find(|u| {
            u.owner == Some(SlotId(0)) && u.kind == UnitKind::Summon && !gen1_ids.contains(&u.id)
        })
        .expect("gen2 spider");
    assert_eq!(
        gen2.max_hp, 325,
        "Dota 7.36+: Spiderlings must spawn Spiderlings (325 HP), not Spiderites (got {} HP)",
        gen2.max_hp
    );
}

/// S03-06: Spinner's Snare (Aghanim's Scepter) must be castable globally anywhere on an existing
/// Spin Web regardless of cast range (Dota 7.31+).
#[test]
fn s03_06_broodmother_spinners_snare_casts_globally_on_distant_web() {
    let mut arena = Arena::duel(HeroId::BROODMOTHER, HeroId::AXE);
    arena.learn(0, AbilityId::SPIN_WEB);
    arena.give_item_key(0, "item_ultimate_scepter");
    arena.place(0, RADIANT);
    arena.place(1, RADIANT + Vec2::from_ints(1800, 0));

    // Place a Spin Web at RADIANT (0.4s cast point + turn), then move Broodmother 1600u away.
    let web_slot = arena.slot(0, AbilityId::SPIN_WEB);
    let charges_before = arena.hero(0).abilities[usize::from(web_slot.0)].charges;
    arena.cast(0, AbilityId::SPIN_WEB, Target::Pos(RADIANT));
    assert!(
        arena.until(30, |a| {
            a.hero(0).abilities[usize::from(web_slot.0)].charges < charges_before
        }),
        "setup precondition: Spin Web must finish casting before Broodmother relocates"
    );
    let far = RADIANT + Vec2::from_ints(-1600, 0);
    arena.place(0, far);
    let snare_slot = arena.slot(0, AbilityId::STICKY_SNARE);

    // Cast Spinner's Snare (vector-targeted tripwire) on the distant web at RADIANT.
    arena.cast(
        0,
        AbilityId::STICKY_SNARE,
        Target::Vector {
            start: RADIANT + Vec2::from_ints(0, -150),
            end: RADIANT + Vec2::from_ints(0, 150),
        },
    );
    arena.advance(15);
    let hero = arena.hero(0);
    assert!(
        hero.pos.within(far, rules::units(50)),
        "Broodmother must cast Spinner's Snare globally on her distant web without walking toward it (moved from {:?} to {:?})",
        far,
        hero.pos
    );
    assert!(
        hero.abilities[usize::from(snare_slot.0)].cooldown_left > 0
            || hero.abilities[usize::from(snare_slot.0)].charges < 2,
        "Spinner's Snare must execute immediately on the distant web"
    );
}

/// S03-07: Spinner's Snare (Aghanim's Scepter) must NOT be triggered or consumed by enemy
/// illusions (Dota 7.30+).
#[test]
fn s03_07_broodmother_spinners_snare_not_triggered_by_illusions() {
    let mut arena = Arena::duel(HeroId::BROODMOTHER, HeroId::AXE);
    arena.learn(0, AbilityId::SPIN_WEB);
    arena.give_item_key(0, "item_ultimate_scepter");
    arena.place(0, RADIANT);
    arena.place(1, RADIANT + Vec2::from_ints(700, 0));

    let snare_pos = RADIANT + Vec2::from_ints(300, 0);
    arena.cast(0, AbilityId::SPIN_WEB, Target::Pos(snare_pos));
    arena.advance(10);
    arena.cast(
        0,
        AbilityId::STICKY_SNARE,
        Target::Vector {
            start: snare_pos + Vec2::from_ints(0, -250),
            end: snare_pos + Vec2::from_ints(0, 250),
        },
    );
    // Wait for Spinner's Snare formation delay (2.0s = 60 ticks).
    arena.advance(75);

    // Enemy Axe pops Manta Style and walks an illusion across the snare.
    let manta = arena.give_item(1, ItemId::MANTA);
    arena.use_item(1, manta, Target::None);
    assert!(
        arena.until(30, |a| {
            a.view(1)
                .units
                .iter()
                .any(|u| u.owner == Some(SlotId(1)) && has_effect(u, EffectId::ILLUSION))
        }),
        "Manta Style must create illusions"
    );
    let illusion = arena
        .view(1)
        .units
        .iter()
        .find(|u| u.owner == Some(SlotId(1)) && has_effect(u, EffectId::ILLUSION))
        .expect("axe illusion")
        .id;
    arena.order_from(
        1,
        Some(illusion),
        Order::Move {
            target: Target::Pos(RADIANT),
        },
    );
    let rooted = arena.until(70, |a| {
        a.view(1)
            .unit(illusion)
            .is_some_and(|u| has_effect(u, EffectId::STICKY_SNARE_ROOT))
    });
    assert!(!rooted, "enemy illusions must not trigger Spinner's Snare");
}

// ============================================================================
// 3. Ember Spirit
// ============================================================================

/// S03-08: Activate Fire Remnant must deal its damage along the dash path (at half radius = 225)
/// instead of only at the final destination (Dota 7.20+).
#[test]
fn s03_08_ember_spirit_activate_fire_remnant_damages_along_dash_path() {
    let mut arena = Arena::duel(HeroId::EMBER_SPIRIT, HeroId::AXE);
    arena.cheat(0, Cheat::Levels { count: 5 });
    arena.learn(0, AbilityId::FIRE_REMNANT);
    arena.place(0, RADIANT);
    // Place Axe at the midpoint (700u from destination, well outside 450u end AoE).
    let dest = RADIANT + Vec2::from_ints(1400, 0);
    arena.place(1, RADIANT + Vec2::from_ints(700, 0));

    arena.cast(0, AbilityId::FIRE_REMNANT, Target::Pos(dest));
    // Wait for the Fire Remnant to arrive at dest (~1.4s).
    arena.advance(60);
    let hp_before = arena.hero(1).hp;

    arena.cast(0, AbilityId::ACTIVATE_FIRE_REMNANT, Target::Pos(dest));
    assert!(
        arena.until(60, |a| a.hero(0).pos.within(dest, rules::units(100))),
        "Ember Spirit must dash to the Fire Remnant"
    );
    // Rank 1 Activate Fire Remnant deals 100 magical damage (~75 after 25% MR); passing innate
    // Immolation ticks only deal ~2-5 HP during the brief transit.
    let dealt = hp_before - arena.hero(1).hp;
    assert!(
        (68..=85).contains(&dealt),
        "Activate Fire Remnant must deal its ~75 post-MR damage (100 raw) to enemies passed along the dash path within 225 radius (before={hp_before}, after={}, dealt={dealt})",
        arena.hero(1).hp
    );
}

/// S03-09: Aghanim's Shard Fire Remnant must only start dealing Immolation burn damage once the
/// Remnant stops moving at its destination, NOT while still in flight (Dota 7.34+).
#[test]
fn s03_09_ember_spirit_shard_remnant_does_not_burn_while_traveling() {
    let mut arena = Arena::duel(HeroId::EMBER_SPIRIT, HeroId::AXE);
    arena.cheat(0, Cheat::Levels { count: 5 });
    arena.learn(0, AbilityId::FIRE_REMNANT);
    arena.give_item_key(0, "item_aghanims_shard");
    // Place Ember at RADIANT, Axe 700u east (outside both Ember's 175u Immolation radius and
    // 600u auto-acquisition range).
    arena.place(0, RADIANT);
    arena.place(1, RADIANT + Vec2::from_ints(700, 0));
    arena.advance(5);
    let hp_before = arena.hero(1).hp;

    // Launch a Fire Remnant east within 1400u cast range straight through Axe's position so
    // Ember stays put at RADIANT while the remnant flies past Axe.
    arena.cast(
        0,
        AbilityId::FIRE_REMNANT,
        Target::Pos(RADIANT + Vec2::from_ints(1350, 0)),
    );
    // Advance 40 ticks (~1.33s, ~980u traveled): remnant passes directly through Axe (+700u)
    // while still traveling toward +1350u (~55 ticks).
    arena.advance(40);
    assert!(
        arena.hero(1).hp >= hp_before,
        "Shard Fire Remnant must not deal Immolation burn while still traveling (before={hp_before}, after={})",
        arena.hero(1).hp
    );
}

/// S03-10: Ember Spirit's Immolation deals `10 + hero_level` DPS every `0.2s` without rounding
/// each pulse to an integer `i32` (at hero level 2, `12 DPS` over `5s` = `60` pre-MR, not `50`).
#[test]
fn s03_10_ember_spirit_immolation_does_not_truncate_per_pulse_dps() {
    let mut arena = Arena::duel(HeroId::EMBER_SPIRIT, HeroId::AXE);
    arena.cheat(0, Cheat::Levels { count: 1 }); // Level 2 Ember -> 12 DPS Immolation
    arena.place(0, RADIANT);
    // Spawn a stationary Dire lane creep (0% magic resistance, 0.5 HP/s regen -> wait: check exact regen).
    arena.place(1, RADIANT + Vec2::from_ints(1500, 0));
    arena.cheat(
        1,
        Cheat::CreateCreeps {
            enemy: false,
            at: RADIANT + Vec2::from_ints(100, 0),
        },
    );
    let creep = arena
        .view(0)
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
        .expect("dire melee creep")
        .id;
    // Keep Ember Spirit disarmed/idle so ONLY Immolation damages the creep.
    arena.cheat(
        0,
        Cheat::Control {
            target: Target::Unit(arena.handle(0, 0)),
            control: bota_proto::ControlKind::Disarm,
            ticks: 300,
        },
    );
    arena.advance(1);
    let start_hp = arena.view(0).unit(creep).expect("creep").hp;
    arena.clear_events();

    // Advance exactly 5.0 seconds (150 ticks = 25 pulses of 0.2s).
    arena.advance(150);
    let end_hp = arena.view(0).unit(creep).expect("creep").hp;
    // LaneMelee has 0% magic resistance and 0.5 HP/s regen (~2.5 HP in 5s).
    // Exact Immolation damage at 12 DPS for 5s = 60 HP -> net HP drop ~57-58.
    // Rounded-to-2-per-pulse deals 50 HP -> net HP drop ~47-48.
    let net_loss = start_hp - end_hp;
    assert!(
        (56..=61).contains(&net_loss),
        "Level 2 Immolation (12 DPS = 2.4/pulse * 25 pulses = 60 raw) over 5s must cause ~57-58 net HP loss on 0% MR creep, got {net_loss} (start={start_hp}, end={end_hp})"
    );
}

// ============================================================================
// 4. Lone Druid
// ============================================================================

/// S03-11: Lone Druid's Savage Roar Aghanim's Shard upgrade must apply a basic dispel to the
/// caster and grant `+10%` move speed and `+40` attack speed to nearby allies for `4s` in 700
/// radius.
#[test]
fn s03_11_lone_druid_savage_roar_shard_dispels_and_buffs_allies() {
    let mut arena = Arena::new(&[
        (Team::Radiant, HeroId::LONE_DRUID),
        (Team::Radiant, HeroId::SVEN),
        (Team::Dire, HeroId::SLARDAR),
    ]);
    arena.cheat(2, Cheat::Levels { count: 5 });
    arena.learn(0, AbilityId::LONE_DRUID_SAVAGE_ROAR);
    arena.give_item_key(0, "item_aghanims_shard");
    arena.learn(2, AbilityId::CORROSIVE_HAZE);
    arena.place(0, RADIANT);
    arena.place(1, RADIANT + Vec2::from_ints(180, 0));
    arena.place(2, RADIANT + Vec2::from_ints(400, 0));

    let as_before = arena.hero(1).attack_speed;
    let ms_before = arena.hero(1).move_speed;
    let ld = arena.handle(2, 0);
    arena.cast(2, AbilityId::CORROSIVE_HAZE, Target::Unit(ld));
    assert!(
        arena.until(30, |a| has_effect(
            a.hero(0),
            EffectId::SLARDAR_AMPLIFY_DAMAGE
        )),
        "setup: Corrosive Haze must apply a basic-dispellable debuff to Lone Druid"
    );

    arena.cast(0, AbilityId::LONE_DRUID_SAVAGE_ROAR, Target::None);
    arena.advance(5);
    let expected_ms = Fixed {
        raw: (i64::from(ms_before.raw) * 110 / 100) as i32,
    };
    assert!(
        !has_effect(arena.hero(0), EffectId::SLARDAR_AMPLIFY_DAMAGE)
            && arena.hero(1).attack_speed == as_before + 40
            && (arena.hero(1).move_speed.raw - expected_ms.raw).abs() <= Fixed::from_int(1).raw,
        "Shard Savage Roar must basic-dispel Lone Druid and grant exact +40 AS and +10% MS to nearby allies (ld_still_hazed={}, sven_as {}->{}, sven_ms {}->{}, expected_ms={expected_ms})",
        has_effect(arena.hero(0), EffectId::SLARDAR_AMPLIFY_DAMAGE),
        as_before,
        arena.hero(1).attack_speed,
        ms_before,
        arena.hero(1).move_speed
    );
}

/// S03-12: Lone Druid's Level 25 `True Form provides 70% Slow Resistance` talent must reduce
/// incoming movement slows by 70% while in True Form.
#[test]
fn s03_12_lone_druid_l25_true_form_grants_70_percent_slow_resistance() {
    let mut arena = Arena::duel(HeroId::LONE_DRUID, HeroId::SPECTRE);
    arena.cheat(0, Cheat::Levels { count: 24 });
    arena.learn_n(0, AbilityId::LONE_DRUID_TRUE_FORM, 3);
    arena.learn_talent_key(0, HeroId::LONE_DRUID, "special_bonus_unique_lone_druid_8");
    arena.learn_n(1, AbilityId::SPECTRAL_DAGGER, 4); // 20% slow at rank 4
    arena.place(0, RADIANT);
    arena.place(1, RADIANT + Vec2::from_ints(300, 0));

    arena.cast(0, AbilityId::LONE_DRUID_TRUE_FORM, Target::None);
    assert!(
        arena.until(90, |a| has_effect(
            a.hero(0),
            EffectId::LONE_DRUID_TRUE_FORM
        ) && !has_status(a.hero(0), StatusFlags::STUNNED)),
        "True Form transformation must complete"
    );
    let tf_ms = arena.hero(0).move_speed;

    let ld = arena.handle(1, 0);
    arena.cast(1, AbilityId::SPECTRAL_DAGGER, Target::Unit(ld));
    assert!(
        arena.until(45, |a| has_effect(
            a.hero(0),
            EffectId::SPECTRAL_DAGGER_TRACK
        )),
        "Spectral Dagger must hit Lone Druid in True Form"
    );
    let slowed_ms = arena.hero(0).move_speed;
    // Rank 4 Spectral Dagger is -20% slow. With 70% slow resistance, effective slow is -6%
    // (ms = 94% of tf_ms). Without slow resistance, effective slow is -20% (ms = 80% of tf_ms).
    let expected_min = Fixed {
        raw: (i64::from(tf_ms.raw) * 93 / 100) as i32,
    };
    let expected_max = Fixed {
        raw: (i64::from(tf_ms.raw) * 95 / 100) as i32,
    };
    assert!(
        slowed_ms >= expected_min && slowed_ms <= expected_max,
        "L25 True Form 70% slow resistance must reduce 20% slow to exact 6% (tf_ms={tf_ms}, slowed_ms={slowed_ms}, expected {expected_min}..={expected_max})"
    );
}

/// S03-13: Spirit Bear's Demolish (`IsBreakable = 1`) must be disabled by Break (Silver Edge).
#[test]
fn s03_13_lone_druid_spirit_bear_demolish_disabled_by_break() {
    let mut arena = Arena::duel(HeroId::LONE_DRUID, HeroId::AXE);
    arena.cheat(0, Cheat::Levels { count: 7 });
    arena.cast(0, AbilityId::SPIRIT_BEAR, Target::None);
    assert!(
        arena.until(30, |a| {
            a.view(0)
                .units
                .iter()
                .any(|u| u.owner == Some(SlotId(0)) && u.kind == UnitKind::CreepHero)
        }),
        "Spirit Bear must spawn"
    );
    let bear = arena
        .view(0)
        .units
        .iter()
        .find(|u| u.owner == Some(SlotId(0)) && u.kind == UnitKind::CreepHero)
        .expect("spirit bear")
        .id;

    // Locate Dire Tier 1 Mid tower and position the Bear + Dire Axe beside it.
    let tower_pos = arena
        .view(1)
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::Tower)
        .expect("dire tower")
        .pos;
    // Place Lone Druid near tower so bear can attack, and move bear next to tower.
    arena.place(0, tower_pos + Vec2::from_ints(-200, 0));
    let bear_entity = arena.game.entity_named(0, bear).expect("bear entity");
    arena
        .game
        .world_mut()
        .transform
        .get_mut(bear_entity)
        .expect("bear transform")
        .pos = tower_pos + Vec2::from_ints(-180, 0);
    arena.place(1, tower_pos + Vec2::from_ints(-280, 0));
    arena.advance(2);

    let tower = arena
        .view(0)
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::Tower && u.pos == tower_pos)
        .expect("visible dire tower")
        .id;

    // 1) Measure one unbroken Spirit Bear attack on the tower (with Demolish +40%).
    let hp_before_unbroken = arena.view(0).unit(tower).expect("tower").hp;
    arena.order_from(
        0,
        Some(bear),
        Order::Attack {
            target: Target::Unit(tower),
        },
    );
    assert!(
        arena.until(45, |a| a.view(0).unit(tower).expect("tower").hp
            < hp_before_unbroken),
        "unbroken Bear must land an attack on the tower"
    );
    arena.order_from(
        0,
        Some(bear),
        Order::Move {
            target: Target::None,
        },
    );
    let unbroken_dmg = hp_before_unbroken - arena.view(0).unit(tower).expect("tower").hp;

    // 2) Apply Silver Edge Break to the Spirit Bear via Dire Axe.
    let se = arena.give_item(1, ItemId::SILVER_EDGE);
    arena.use_item(1, se, Target::None);
    arena.advance(15); // fade time
    let bear_for_dire = arena
        .view(1)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::CreepHero)
        .expect("dire sees bear")
        .id;
    arena.order(
        1,
        Order::Attack {
            target: Target::Unit(bear_for_dire),
        },
    );
    assert!(
        arena.until(60, |a| {
            a.view(0)
                .unit(bear)
                .is_some_and(|u| has_status(u, StatusFlags::BROKEN))
        }),
        "Silver Edge strike must Break Spirit Bear"
    );
    arena.stop(1);

    // 3) Measure one broken Spirit Bear attack on the tower (Demolish +40% must be disabled).
    let hp_before_broken = arena.view(0).unit(tower).expect("tower").hp;
    arena.order_from(
        0,
        Some(bear),
        Order::Attack {
            target: Target::Unit(tower),
        },
    );
    assert!(
        arena.until(45, |a| a.view(0).unit(tower).expect("tower").hp
            < hp_before_broken),
        "broken Bear must land an attack on the tower"
    );
    arena.order_from(
        0,
        Some(bear),
        Order::Move {
            target: Target::None,
        },
    );
    let broken_dmg = hp_before_broken - arena.view(0).unit(tower).expect("tower").hp;
    // Demolish grants +20% bonus building damage (`bonus_building_damage = 20`); when Broken,
    // building damage drops by 1 / 1.20 (~83.3% of unbroken: unbroken ~= broken * 120 / 100).
    let expected_unbroken = broken_dmg * 120 / 100;
    assert!(
        broken_dmg < unbroken_dmg && (unbroken_dmg - expected_unbroken).abs() <= 3,
        "Break must disable Spirit Bear's exact +20% Demolish building damage: unbroken={unbroken_dmg}, broken={broken_dmg}, expected_unbroken~={expected_unbroken}"
    );
}

/// S03-15: Issuing `Order::LearnTalent` targeting the Spirit Bear at level 10 must be accepted
/// and learn the Spirit Bear's own talent tree slot.
#[test]
fn s03_15_lone_druid_spirit_bear_can_learn_own_talents() {
    let mut arena = Arena::duel(HeroId::LONE_DRUID, HeroId::AXE);
    arena.cheat(0, Cheat::Levels { count: 9 }); // Level 10
    arena.cast(0, AbilityId::SPIRIT_BEAR, Target::None);
    assert!(
        arena.until(30, |a| {
            a.view(0)
                .units
                .iter()
                .any(|u| u.owner == Some(SlotId(0)) && u.kind == UnitKind::CreepHero)
        }),
        "Spirit Bear must spawn"
    );
    let bear = arena
        .view(0)
        .units
        .iter()
        .find(|u| u.owner == Some(SlotId(0)) && u.kind == UnitKind::CreepHero)
        .expect("spirit bear")
        .id;
    let bear_mr_before = arena.view(0).unit(bear).expect("bear").magic_resist;
    let druid_talents_before = arena.view(0).talents[0].learned;
    let rejected = arena.try_order_from(
        0,
        Some(bear),
        Order::LearnTalent {
            talent: TalentSlot(0),
        },
    );
    assert!(
        rejected.is_empty(),
        "Order::LearnTalent targeting a level 10 Spirit Bear must be accepted, got rejected: {rejected:?}"
    );
    arena.advance(1);

    let bear_mr_after = arena.view(0).unit(bear).expect("bear").magic_resist;
    assert!(
        bear_mr_after > bear_mr_before,
        "Spirit Bear TalentSlot(0) (+10% Magic Resistance) must apply to Bear stats ({bear_mr_before} -> {bear_mr_after})"
    );
    assert_eq!(
        arena.view(0).talents[0].learned,
        druid_talents_before,
        "Learning a Spirit Bear talent must leave Lone Druid's own hero talent tree untouched"
    );
    let opposite_rejected = arena.try_order_from(
        0,
        Some(bear),
        Order::LearnTalent {
            talent: TalentSlot(1),
        },
    );
    assert!(
        !opposite_rejected.is_empty(),
        "Learning the opposite tier-0 Bear talent at level 10 must be rejected once tier-0 is spent"
    );
}

// ============================================================================
// 5. Oracle
// ============================================================================

/// S03-16: Since Dota 7.40, Oracle's Fate's Edict has unified ally/enemy behavior: it ALWAYS
/// both disarms the target AND grants 100% magic resistance regardless of team.
#[test]
fn s03_16_oracle_fates_edict_always_disarms_and_grants_100_magic_resist() {
    let mut arena = Arena::new(&[
        (Team::Radiant, HeroId::ORACLE),
        (Team::Radiant, HeroId::SVEN),
        (Team::Dire, HeroId::AXE),
    ]);
    arena.learn(0, AbilityId::FATES_EDICT);
    arena.learn(0, AbilityId::PURIFYING_FLAMES);
    arena.place(0, RADIANT);
    arena.place(1, RADIANT + Vec2::from_ints(180, 0));
    arena.place(2, RADIANT + Vec2::from_ints(320, 0));

    // 1) Cast Fate's Edict on allied Sven -> must DISARM Sven too (not only 100% MR).
    let sven = arena.handle(0, 1);
    arena.cast(0, AbilityId::FATES_EDICT, Target::Unit(sven));
    assert!(
        arena.until(25, |a| {
            has_effect(a.hero(1), EffectId::ORACLE_FATES_EDICT)
                || has_effect(a.hero(1), EffectId::ORACLE_FATES_EDICT_RESISTANCE)
        }),
        "Fate's Edict must land on allied Sven"
    );
    let ally_disarmed = has_status(arena.hero(1), StatusFlags::DISARMED);

    // 2) Cast Fate's Edict on enemy Axe -> must grant 100% MR so Purifying Flames deals 0 damage.
    arena.cheat(0, Cheat::Refresh);
    let axe = arena.handle(0, 2);
    arena.cast(0, AbilityId::FATES_EDICT, Target::Unit(axe));
    assert!(
        arena.until(25, |a| {
            has_effect(a.hero(2), EffectId::ORACLE_FATES_EDICT)
                || has_effect(a.hero(2), EffectId::ORACLE_FATES_EDICT_RESISTANCE)
        }),
        "Fate's Edict must land on enemy Axe"
    );
    let axe_hp_before = arena.hero(2).hp;
    arena.cast(0, AbilityId::PURIFYING_FLAMES, Target::Unit(axe));
    assert!(
        arena.until(25, |a| has_effect(
            a.hero(2),
            EffectId::ORACLE_PURIFYING_FLAMES
        )),
        "Purifying Flames must land on enemy Axe"
    );
    let enemy_took_zero = arena.hero(2).hp >= axe_hp_before;

    assert!(
        ally_disarmed && enemy_took_zero,
        "Dota 7.40+ Fate's Edict must BOTH disarm allies (ally_disarmed={ally_disarmed}) AND grant enemies 100% magic resistance (enemy_took_zero={enemy_took_zero}, before={axe_hp_before}, after={})",
        arena.hero(2).hp
    );
}

/// S03-17: Oracle's Rain of Destiny (Aghanim's Shard) creates a 650-radius visible ground zone
/// that must be published in `WorldView::ground_zones`.
#[test]
fn s03_17_oracle_rain_of_destiny_published_in_world_view_zones() {
    let mut arena = Arena::duel(HeroId::ORACLE, HeroId::AXE);
    arena.give_item_key(0, "item_aghanims_shard");
    arena.place(0, RADIANT);
    arena.place(1, RADIANT + Vec2::from_ints(200, 0));

    let rain = AbilityId::RAIN_OF_DESTINY;
    let spot = RADIANT + Vec2::from_ints(200, 0);
    arena.cast(0, rain, Target::Pos(spot));
    arena.advance(15);
    assert!(
        has_effect(arena.hero(1), EffectId::ORACLE_RAIN_OF_DESTINY),
        "Rain of Destiny must be active and affecting nearby units"
    );
    assert!(
        arena.view(0).ground_zones.iter().any(|z| z.ability == rain),
        "active Rain of Destiny ground zone must be visible in WorldView::ground_zones (got {:?})",
        arena.view(0).ground_zones
    );
}

// ============================================================================
// 6. Timbersaw (Shredder)
// ============================================================================

/// S03-18: Timbersaw's Aghanim's Scepter Reactive Armor active barrier must NOT count enemy
/// illusions for its `+75 HP/s` nearby-hero barrier gain (Dota 7.33+).
#[test]
fn s03_18_timbersaw_scepter_reactive_armor_does_not_count_illusions() {
    let mut arena = Arena::duel(HeroId::SHREDDER, HeroId::AXE);
    arena.learn(0, AbilityId::REACTIVE_ARMOR);
    arena.give_item_key(0, "item_ultimate_scepter");
    arena.place(0, RADIANT);
    arena.place(1, RADIANT + Vec2::from_ints(180, 0));

    // Dire Axe spawns Manta illusions beside Timbersaw, then teleports the real Axe far away.
    let manta = arena.give_item(1, ItemId::MANTA);
    arena.use_item(1, manta, Target::None);
    assert!(
        arena.until(30, |a| {
            a.view(1)
                .units
                .iter()
                .filter(|u| u.owner == Some(SlotId(1)) && has_effect(u, EffectId::ILLUSION))
                .count()
                >= 2
        }),
        "Manta Style must spawn 2 illusions"
    );
    arena.place(1, RADIANT + Vec2::from_ints(2000, 0));
    arena.advance(2);

    arena.cast(0, AbilityId::REACTIVE_ARMOR, Target::None);
    // Advance 2.0 seconds: KV `initial_shield = 150` + `2 * shield_per_sec (100)` = `350` with
    // 0 real enemy heroes nearby (counting 2 illusions at `+75/s` each wrongly inflates it to `650`).
    arena.advance(60);
    let barrier_total: u32 = arena.hero(0).barriers.iter().map(|b| b.remaining).sum();
    assert_eq!(
        barrier_total, 350,
        "Scepter Reactive Armor barrier must equal initial_shield(150) + 2*shield_per_sec(100) = 350 and not gain +75/s from enemy illusions (got remaining={barrier_total})"
    );
}

/// S03-19: Timbersaw's Flamethrower (Shard) must NOT afflict invulnerable (Cycloned) enemies.
#[test]
fn s03_19_timbersaw_flamethrower_ignores_invulnerable_enemies() {
    let mut arena = Arena::duel(HeroId::SHREDDER, HeroId::AXE);
    arena.give_item_key(0, "item_aghanims_shard");
    arena.place(0, RADIANT);
    arena.place(1, RADIANT + Vec2::from_ints(180, 0));
    // Face Timbersaw directly east toward Axe.
    arena.order(
        0,
        Order::Move {
            target: Target::Pos(RADIANT + Vec2::from_ints(180, 0)),
        },
    );
    arena.advance(3);
    arena.stop(0);

    let euls = arena.give_item(1, ItemId::CYCLONE);
    let axe_self = arena.handle(1, 1);
    arena.use_item(1, euls, Target::Unit(axe_self));
    assert!(
        arena.until(10, |a| has_status(a.hero(1), StatusFlags::INVULNERABLE)),
        "Eul's Cyclone must make Axe invulnerable"
    );

    arena.cast(0, AbilityId::FLAMETHROWER, Target::None);
    // Advance 40 ticks (~1.33s, while Axe is still Cycloned for 2.5s = 75 ticks).
    arena.advance(40);
    assert!(
        has_status(arena.hero(1), StatusFlags::INVULNERABLE),
        "Axe is still Cycloned"
    );
    assert!(
        !has_effect(arena.hero(1), EffectId::FLAMETHROWER_DAMAGE),
        "Flamethrower must not apply its burn debuff to invulnerable (Cycloned) enemies"
    );
}

// ============================================================================
// 7. Spectre
// ============================================================================

/// S03-20: Spectre's Spectral Dagger Shadow Path must also grant its bonus movement speed and
/// path buff to Spectre's illusions (Dota 7.40+).
#[test]
fn s03_20_spectre_spectral_dagger_path_benefits_spectre_illusions() {
    let mut arena = Arena::duel(HeroId::SPECTRE, HeroId::AXE);
    arena.learn_n(0, AbilityId::SPECTRAL_DAGGER, 4);
    arena.place(0, RADIANT);
    arena.place(1, RADIANT + Vec2::from_ints(1000, 0));

    let manta = arena.give_item(0, ItemId::MANTA);
    arena.use_item(0, manta, Target::None);
    assert!(
        arena.until(30, |a| {
            a.view(0)
                .units
                .iter()
                .any(|u| u.owner == Some(SlotId(0)) && has_effect(u, EffectId::ILLUSION))
        }),
        "Manta Style must create Spectre illusions"
    );
    let illusion = arena
        .view(0)
        .units
        .iter()
        .find(|u| u.owner == Some(SlotId(0)) && has_effect(u, EffectId::ILLUSION))
        .expect("spectre illusion");
    let illu_id = illusion.id;
    let illu_pos = illusion.pos;
    let illu_ms_before = illusion.move_speed;

    // Throw Spectral Dagger straight through the illusion's position.
    arena.cast(0, AbilityId::SPECTRAL_DAGGER, Target::Pos(illu_pos));
    arena.advance(20);

    let illu_after = arena.view(0).unit(illu_id).expect("illusion alive");
    assert!(
        has_effect(illu_after, EffectId::SPECTRAL_DAGGER_HASTE)
            && illu_after.move_speed > illu_ms_before,
        "Spectre's illusions standing on the Spectral Dagger Shadow Path must receive its haste buff (ms {} -> {}, effects: {:?})",
        illu_ms_before,
        illu_after.move_speed,
        illu_after.effects.iter().map(|e| e.id).collect::<Vec<_>>()
    );
}

/// S03-21: Spectre's Reality must have a `0.2s` (6-tick) invulnerable travel time to the target
/// illusion instead of teleporting instantaneously on tick 0 (Dota 7.40+).
#[test]
fn s03_21_spectre_reality_has_invulnerable_travel_time() {
    let mut arena = Arena::duel(HeroId::SPECTRE, HeroId::AXE);
    arena.cheat(0, Cheat::AllVision { on: true });
    arena.cheat(0, Cheat::Levels { count: 5 });
    arena.learn(0, AbilityId::SHADOW_STEP);
    arena.place(0, RADIANT);
    // Within rank-1 Shadow Step cast range (700), well beyond the 200u arrival check.
    let far_enemy = RADIANT + Vec2::from_ints(600, 0);
    arena.place(1, far_enemy);

    let axe = arena.handle(0, 1);
    arena.cast(0, AbilityId::SHADOW_STEP, Target::Unit(axe));
    assert!(
        arena.until(30, |a| {
            a.view(0)
                .units
                .iter()
                .any(|u| u.owner == Some(SlotId(0)) && has_effect(u, EffectId::ILLUSION))
        }),
        "Shadow Step must create a Spectre illusion"
    );

    arena.cast(0, AbilityId::REALITY, Target::Pos(far_enemy));
    // After 1 tick (0.033s << 0.2s travel_time), Spectre must still be traveling and invulnerable.
    arena.advance(1);
    let spec = arena.hero(0);
    assert!(
        has_status(spec, StatusFlags::INVULNERABLE)
            && !spec.pos.within(far_enemy, rules::units(200)),
        "Reality must have a 0.2s invulnerable travel time instead of arriving instantaneously (pos={:?}, invuln={})",
        spec.pos,
        has_status(spec, StatusFlags::INVULNERABLE)
    );
    // After 0.2s (6 ticks), Spectre must arrive at the illusion and leave invulnerability.
    arena.advance(7);
    let spec_done = arena.hero(0);
    assert!(
        !has_status(spec_done, StatusFlags::INVULNERABLE)
            && spec_done.pos.within(far_enemy, rules::units(200)),
        "Reality must complete after 0.2s travel and end invulnerability (pos={:?}, invuln={})",
        spec_done.pos,
        has_status(spec_done, StatusFlags::INVULNERABLE)
    );
}

// ============================================================================
// 8. Tusk
// ============================================================================

/// S03-23: Tusk's Walrus PUNCH! no longer slows target movement speed by 40% (removed in Dota
/// 7.36).
#[test]
fn s03_23_tusk_walrus_punch_does_not_apply_removed_40_pct_slow() {
    let mut arena = Arena::duel(HeroId::TUSK, HeroId::AXE);
    arena.cheat(0, Cheat::Levels { count: 5 });
    arena.learn(0, AbilityId::WALRUS_PUNCH);
    arena.place(0, RADIANT);
    arena.place(1, RADIANT + Vec2::from_ints(110, 0));

    let base_ms = arena.hero(1).move_speed;
    let axe = arena.handle(0, 1);
    arena.cast(0, AbilityId::WALRUS_PUNCH, Target::Unit(axe));
    assert!(
        arena.until(45, |a| has_effect(
            a.hero(1),
            EffectId::TUSK_WALRUS_PUNCH_AIR
        )),
        "Walrus PUNCH! must launch Axe"
    );
    // Keep Tusk idle so no second attack happens, wait for punch air-time to settle or inspect MS.
    arena.stop(0);
    assert_eq!(
        arena.hero(1).move_speed,
        base_ms,
        "Walrus PUNCH! must not apply the removed 40% movement slow (base={base_ms}, got={})",
        arena.hero(1).move_speed
    );
}

// ============================================================================
// 9. Void Spirit
// ============================================================================

/// S03-25: Void Spirit's Aghanim's Shard Aether Remnant creep burn must deal `50%` of impact
/// damage per second (`120 DPS` at rank 4 = `60` per `0.5s` tick), NOT `100%` per second
/// (`240 DPS` = `120` per `0.5s` tick).
#[test]
fn s03_25_void_spirit_shard_aether_remnant_creep_burn_deals_50_pct_per_second() {
    let mut arena = Arena::duel(HeroId::VOID_SPIRIT, HeroId::AXE);
    arena.cheat(0, Cheat::Levels { count: 7 });
    arena.learn_n(0, AbilityId::AETHER_REMNANT, 4); // impact damage = 240 -> 50%/s = 120 DPS
    arena.give_item_key(0, "item_aghanims_shard");
    arena.place(0, RADIANT);
    arena.place(1, RADIANT + Vec2::from_ints(1500, 0));

    // Spawn a Dire melee lane creep (0% MR, 550 HP) 600u east of Void Spirit and stun it in place.
    // Disarm Void Spirit so only Aether Remnant's creep burn can damage the creep.
    let creep_pos = RADIANT + Vec2::from_ints(600, 0);
    arena.cheat(
        1,
        Cheat::CreateCreeps {
            enemy: false,
            at: creep_pos,
        },
    );
    let creep = arena
        .view(0)
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
        .expect("dire melee creep")
        .id;
    arena.cheat(
        0,
        Cheat::Stun {
            target: Target::Unit(creep),
            ticks: 180,
        },
    );
    arena.cheat(
        0,
        Cheat::Control {
            target: Target::Unit(arena.handle(0, 0)),
            control: bota_proto::ControlKind::Disarm,
            ticks: 180,
        },
    );
    arena.stop(0);

    // Place Aether Remnant watching across the stunned creep.
    let start_hp = arena.view(0).unit(creep).expect("creep").hp;
    arena.cast(
        0,
        AbilityId::AETHER_REMNANT,
        Target::Vector {
            start: creep_pos + Vec2::from_ints(-100, 0),
            end: creep_pos + Vec2::from_ints(200, 0),
        },
    );
    // Wait for remnant activation + exactly 1.0s of burn ticks (2 beats of 0.5s).
    assert!(
        arena.until(60, |a| a.view(0).unit(creep).expect("creep").hp < start_hp),
        "Shard Aether Remnant must deal first creep burn tick"
    );
    let after_tick1 = arena.view(0).unit(creep).expect("creep").hp;
    let first_tick_dmg = start_hp - after_tick1;
    // Rank 4 impact = 240 -> 50%/sec at 0.5s tick rate = exact 60 damage per tick (not 120!).
    assert_eq!(
        first_tick_dmg, 60,
        "Shard Aether Remnant 0.5s burn tick must deal exact 60 damage (50% of 240 per second), got {first_tick_dmg}"
    );
}

// ============================================================================
// 10. Assigned Items (`item_crimson_guard`)
// ============================================================================

/// S03-26: Crimson Guard's Guard active on allied buildings must block `70 + 2% of caster's max HP`
/// (no `-25` ranged-hero penalty) BEFORE the `50%` Hero->Fortified attack-class multiplier.
#[test]
fn s03_26_crimson_guard_active_does_not_apply_ranged_hero_penalty_to_towers() {
    let mut arena = Arena::duel(HeroId::AXE, HeroId::SVEN);
    // Pick a Tier 1 Radiant tower (`max_hp == 1800`, 12 armor, no Backdoor Protection).
    let tower_pos = arena
        .view(0)
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Tower && u.max_hp == 1800)
        .expect("radiant tier 1 tower")
        .pos;
    arena.place(0, tower_pos + Vec2::from_ints(120, 0));
    arena.place(1, tower_pos + Vec2::from_ints(180, 0));
    // Disarm Axe so only Sven's attack hits the Tower.
    arena.cheat(
        0,
        Cheat::Control {
            target: Target::Unit(arena.handle(0, 0)),
            control: bota_proto::ControlKind::Disarm,
            ticks: 300,
        },
    );

    // Give Dire Sven 1x Sacred Relic (+55) so his raw attack (~115..120) exceeds the full
    // unpenalized Guard block (~91) and leaves ~25..29 raw damage before 50% Hero->Fortified
    // and 12-armor reduction (~7..9 HP per hit in real Dota 7.42a).
    // With the -25 ranged penalty (block ~66) before 50%, damage would jump to ~15..16 HP;
    // with block applied after 50% Hero->Fortified, damage collapses to 0 HP.
    arena.give_item_key(1, "item_relic");
    let crimson = arena.give_item_key(0, "item_crimson_guard");
    arena.advance(2);

    let caster_max_hp = arena.hero(0).max_hp;
    let expected_block = 70 + (caster_max_hp * 2 / 100);
    let atk_min = arena.hero(1).attack_damage_min;
    let atk_max = arena.hero(1).attack_damage_max;
    assert!(
        atk_min > expected_block,
        "setup invariant: Sven raw attack [{atk_min}, {atk_max}] must exceed unpenalized Guard block ({expected_block})"
    );

    let tower_view = arena
        .view(0)
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Tower && u.pos == tower_pos)
        .expect("radiant tower view");
    let tower_id = tower_view.id;
    let tower_armor = f64::from(tower_view.armor.raw) / f64::from(Fixed::ONE.raw);
    let armor_mult = 1.0 - (0.06 * tower_armor) / (1.0 + 0.06 * tower_armor);
    let expected_min = (((atk_min - expected_block) as f64) * 0.5 * armor_mult).floor() as i32;
    let expected_max = (((atk_max - expected_block) as f64) * 0.5 * armor_mult).ceil() as i32;
    let tower_id_for_dire = arena
        .view(1)
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Tower && u.pos == tower_pos)
        .expect("dire sees radiant tower")
        .id;

    // Activate Crimson Guard next to the Radiant Tower, then let Sven land 1 attack on the Tower.
    arena.use_item(0, crimson, Target::None);
    arena.advance(2);
    assert!(
        has_effect(
            arena.view(0).unit(tower_id).expect("tower"),
            EffectId::CRIMSON_GUARD_EXTRA
        ),
        "Crimson Guard active must apply Guard to allied Tier 1 Tower"
    );
    let hp_before = arena.view(0).unit(tower_id).expect("tower").hp;
    arena.clear_events();
    arena.order(
        1,
        Order::Attack {
            target: Target::Unit(tower_id_for_dire),
        },
    );
    // Advance 45 ticks (1.5s) and inspect Sven's first attack damage on the Tower (stopping after 1 swing).
    arena.advance(35);
    let first_hit = arena.events[0]
        .iter()
        .find_map(|ev| match ev {
            EventKind::Damaged { target, amount, .. } if *target == tower_id => Some(*amount),
            _ => None,
        })
        .unwrap_or(hp_before - arena.view(0).unit(tower_id).expect("tower").hp);
    assert!(
        (expected_min..=expected_max).contains(&first_hit),
        "Crimson Guard on a Tower must block {expected_block} (no -25 ranged penalty) before 50% Hero->Fortified and armor ({tower_armor:.1}), yielding [{expected_min}..={expected_max}] HP on Sven's [{atk_min}..={atk_max}] attack, got {first_hit} HP"
    );
}

// ============================================================================
// 11. Assigned Neutrals (`npc_dota_neutral_froglet`, `npc_dota_neutral_black_dragon`)
// ============================================================================

/// S03-28: A neutral Boglet (`npc_dota_neutral_froglet`) must only cast Arm of the Deep when
/// three or more enemies are within 550 radius, NOT against a single lone hero (Dota 7.38+).
#[test]
fn s03_28_neutral_froglet_does_not_cast_arm_of_the_deep_against_single_hero() {
    let mut arena = Arena::duel(HeroId::AXE, HeroId::SVEN);
    arena.place(0, RADIANT);
    arena.place(1, RADIANT + Vec2::from_ints(2000, 0));

    let frog_pos = RADIANT + Vec2::from_ints(150, 0);
    let frog = arena
        .game
        .world_mut()
        .spawn_neutral(NeutralKind::Froglet, frog_pos, 1, 0);
    arena.advance(2);

    // Lone Axe attacks the neutral Froglet within 150u (well inside cast range 275).
    let frog_handle = arena
        .game
        .handle_of(0, frog)
        .expect("froglet visible to radiant");
    arena.order(
        0,
        Order::Attack {
            target: Target::Unit(frog_handle),
        },
    );
    // Give Axe enough HP/keep alive while trading for 4 seconds.
    let cast_happened = arena.until(120, |a| {
        has_status(a.hero(0), StatusFlags::STUNNED)
            || a.view(0)
                .unit(frog_handle)
                .is_some_and(|u| u.mana < u.max_mana)
    });
    assert!(
        !cast_happened,
        "neutral Boglet (Froglet) must require >= 3 enemies within 550 radius before casting Arm of the Deep, not cast against 1 lone hero"
    );
}

// ============================================================================
// 12. Live Views, FoW & `bota_replay`
// ============================================================================

/// S03-29: Enemy hero ability projection must NOT leak Eldwurm's Edda by showing `max_level == 5`
/// on the boosted ability slot in `WorldView`.
#[test]
fn s03_29_enemy_world_view_does_not_leak_eldwurms_edda_max_level() {
    let mut arena = Arena::duel(HeroId::AXE, HeroId::SVEN);
    // Move Dire Sven into Radiant's fog of war, consume Eldwurm's Edda on slot 0, then enter vision.
    arena.place(0, RADIANT);
    arena.place(1, RADIANT + Vec2::from_ints(2500, 0));
    arena.give_item(1, ItemId::ELDWURMS_EDDA);
    arena.order(
        1,
        Order::ConsumeEdda {
            slot: AbilitySlot(0),
        },
    );
    arena.advance(2);
    assert_eq!(
        arena.hero(1).abilities[0].max_level,
        5,
        "Sven's own view must reflect Eldwurm's Edda max_level == 5"
    );

    // Move Dire Sven into Radiant vision.
    arena.place(1, RADIANT + Vec2::from_ints(250, 0));
    arena.advance(2);
    let sven_as_enemy = arena
        .view(0)
        .unit(arena.handle(0, 1))
        .expect("radiant sees sven");
    assert_eq!(
        sven_as_enemy.abilities[0].max_level, 4,
        "enemy WorldView must not leak Eldwurm's Edda via AbilityView::max_level (got {})",
        sven_as_enemy.abilities[0].max_level
    );
}

/// S03-31 (replay): `game_loop` and `LocalMatch::new_recorded` record `ReplayRecord::Orders` for
/// tick `T` immediately BEFORE `ServerMsg::Snapshot` for tick `T`, so `TeamProjector::project_record`
/// must NOT drop own-team orders written before the first snapshot.
#[test]
fn s03_31_replay_team_projector_preserves_orders_recorded_before_same_tick_snapshot() {
    let mut arena = Arena::duel_recorded(HeroId::AXE, HeroId::SVEN);
    let start_info = arena.start_info.clone().expect("match start info");
    // Drain setup records, then capture one real tick's recorded snapshot from `LocalMatch`.
    let _ = arena.game.take_records();
    arena.advance(1);
    let tick_records = arena.game.take_records();
    let spec = tick_records
        .into_iter()
        .find_map(|rec| match rec {
            ReplayRecord::Msg(ServerMsg::Snapshot { view }) => Some(view),
            _ => None,
        })
        .expect("recorded spectator snapshot");

    let radiant_hero_raw = spec
        .players
        .iter()
        .find(|p| p.slot == SlotId(0))
        .and_then(|p| p.unit)
        .expect("radiant hero raw id");
    let order = SlotOrder {
        slot: SlotId(0),
        unit: Some(radiant_hero_raw),
        order: Order::Move {
            target: Target::Pos(RADIANT + Vec2::from_ints(100, 0)),
        },
        queue: false,
    };

    let buy = SlotOrder {
        slot: SlotId(0),
        unit: None,
        order: Order::Buy {
            item: item_by_key("item_boots").expect("Boots of Speed"),
        },
        queue: false,
    };
    let mut projector = TeamProjector::new(Team::Radiant);
    let _ = projector.project_record(&ReplayRecord::Msg(ServerMsg::MatchStart {
        info: start_info,
    }));

    // Replay in the exact file order emitted by `game_loop` / `LocalMatch::record_tick`:
    // `Orders` for tick `T`, then `Snapshot` for tick `T`, using the multi-output frame API so
    // neither `Orders(T)` nor `Snapshot(T)` is dropped.
    let expected_tick = spec.tick;
    let mut out = Vec::new();
    for rec in [
        ReplayRecord::Orders {
            tick: expected_tick,
            orders: vec![order, buy],
        },
        ReplayRecord::Msg(ServerMsg::Snapshot { view: spec }),
    ] {
        projector.project_record_into(&rec, &mut out);
    }
    projector.drain_buffered_orders(&mut out);

    let mut saw_snapshot = false;
    let mut projected_orders = Vec::new();
    for msg in out {
        match msg {
            ServerMsg::Snapshot { view } if view.tick == expected_tick => saw_snapshot = true,
            ServerMsg::Orders { tick, orders } if tick == expected_tick => {
                projected_orders.extend(orders);
            }
            _ => {}
        }
    }
    assert!(
        saw_snapshot,
        "Snapshot({expected_tick}) must be emitted alongside same-tick Orders"
    );
    assert_eq!(
        projected_orders.len(),
        2,
        "both the explicit move and the seat purchase must survive same-tick projection"
    );
    assert_eq!(projected_orders[0].order, order.order);
    assert!(projected_orders[0].unit.is_some());
    assert_eq!(projected_orders[1], buy);
}
