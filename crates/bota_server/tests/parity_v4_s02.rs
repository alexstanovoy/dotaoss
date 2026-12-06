//! Gameplay and infrastructure parity witnesses for Dota 7.42a build 6997.

mod common;

use bota_client_core::IssuedOrder;
use bota_core::{DOTA_ID, NeutralKind, item_by_key, map_of, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, EffectId, EventKind, Fixed, HeroId, ItemId, ItemSlot, Order,
    OutgoingOrder, RejectReason, ServerMsg, SlotId, StatusFlags, TalentSlot, Target, Team,
    UnitKind, UnitView, Vec2, WorldView,
};
use bota_server::local::LocalMatch;

const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

struct Match {
    game: LocalMatch,
    views: Vec<WorldView>,
    events: Vec<Vec<EventKind>>,
    rejected: Vec<Vec<(u32, RejectReason)>>,
    sequence: u32,
}

impl Match {
    fn new(picks: &[(Team, HeroId)]) -> Self {
        let teams: Vec<_> = picks.iter().map(|&(team, _)| team).collect();
        let mut config = common::match_config(DOTA_ID, &teams);
        config.immortal_heroes = false;
        config.neutral_items = true;
        for (pick, &(_, hero)) in config.picks.iter_mut().zip(picks) {
            pick.hero = hero;
        }
        let (game, opening) = LocalMatch::new(&config, &[]).expect("start fixture match");
        let mut scenario = Self {
            game,
            views: vec![WorldView::default(); picks.len()],
            events: vec![Vec::new(); picks.len()],
            rejected: vec![Vec::new(); picks.len()],
            sequence: 0,
        };
        scenario.record(opening);
        scenario.cheat(0, Cheat::CreepSpawning { on: false });
        for seat in 0..picks.len() {
            scenario.cheat(
                seat,
                Cheat::Teleport {
                    at: ARENA + Vec2::from_ints(160 * seat as i32, 0),
                },
            );
        }
        scenario.wait(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
        scenario
    }

    fn duel(radiant: HeroId, dire: HeroId) -> Self {
        Self::new(&[(Team::Radiant, radiant), (Team::Dire, dire)])
    }

    fn record(&mut self, streams: Vec<Vec<ServerMsg>>) {
        for (seat, stream) in streams.into_iter().enumerate() {
            for message in stream {
                match message {
                    ServerMsg::Snapshot { view } => self.views[seat] = view,
                    ServerMsg::Events { events, .. } => self.events[seat].extend(events),
                    ServerMsg::OrderRejected { seq, reason } => {
                        self.rejected[seat].push((seq, reason));
                    }
                    _ => {}
                }
            }
        }
    }

    fn send(&mut self, seat: usize, order: IssuedOrder) -> u32 {
        self.send_batch(seat, &[order]);
        self.sequence
    }

    fn send_batch(&mut self, seat: usize, batch: &[IssuedOrder]) {
        let seen = self.views[seat].tick;
        let outgoing: Vec<_> = batch
            .iter()
            .map(|order| {
                self.sequence += 1;
                OutgoingOrder {
                    seq: self.sequence,
                    seen,
                    unit: order.unit,
                    order: order.order,
                    queue: order.queue,
                }
            })
            .collect();
        let mut orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
        orders[seat] = &outgoing;
        let streams = self.game.step(&orders).expect("apply fixture order");
        self.record(streams);
    }

    fn order(&mut self, seat: usize, order: Order) {
        self.accept(seat, IssuedOrder::hero(order));
    }

    fn accept(&mut self, seat: usize, order: IssuedOrder) {
        let seq = self.send(seat, order);
        assert!(
            self.rejected[seat].iter().all(|(id, _)| *id != seq),
            "fixture order {order:?} was refused: {:?}",
            self.rejected[seat]
        );
    }

    fn wait(&mut self, ticks: u32) {
        let orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
        for _ in 0..ticks {
            let streams = self.game.step(&orders).expect("advance fixture tick");
            self.record(streams);
        }
    }

    fn cheat(&mut self, seat: usize, cheat: Cheat) {
        self.order(seat, Order::Cheat { cheat });
    }

    fn hero_opt(&self, seat: usize) -> Option<&UnitView> {
        let view = &self.views[seat];
        let handle = view.players[seat].unit?;
        view.unit(handle)
    }

    fn hero_alive(&self, seat: usize) -> bool {
        self.hero_opt(seat).is_some_and(|u| u.hp > 0)
    }

    fn hero(&self, seat: usize) -> &UnitView {
        self.hero_opt(seat).expect("fixture hero view")
    }

    fn target(&self, seat: usize, other: usize) -> Target {
        let hero = self.game.hero_of(other).expect("fixture target hero");
        Target::Unit(
            self.game
                .handle_of(seat, hero)
                .expect("fixture target is shown"),
        )
    }

    fn slot(&self, seat: usize, ability: AbilityId) -> AbilitySlot {
        let index = self
            .hero(seat)
            .abilities
            .iter()
            .position(|a| a.id == ability)
            .unwrap_or_else(|| panic!("fixture hero lacks {ability:?}"));
        AbilitySlot(index as u8)
    }

    fn learn_to(&mut self, seat: usize, ability: AbilityId, level: u8) -> AbilitySlot {
        let slot = self.slot(seat, ability);
        while self.hero(seat).abilities[usize::from(slot.0)]
            .level
            .unwrap_or(0)
            < level
        {
            self.cheat(seat, Cheat::LearnAbility { slot: slot.0 });
        }
        assert_eq!(
            self.hero(seat).abilities[usize::from(slot.0)].level,
            Some(level),
            "fixture failed to learn {ability:?} to level {level}"
        );
        slot
    }

    fn learn(&mut self, seat: usize, ability: AbilityId) -> AbilitySlot {
        self.learn_to(seat, ability, 1)
    }

    fn give_key(&mut self, seat: usize, key: &str) -> ItemSlot {
        let item = item_by_key(key).unwrap_or_else(|| panic!("unknown item key {key}"));
        self.give(seat, item)
    }

    fn give(&mut self, seat: usize, item: ItemId) -> ItemSlot {
        self.cheat(seat, Cheat::Item { item });
        let index = self
            .hero(seat)
            .items
            .iter()
            .position(|slot| slot.is_some_and(|held| held.id == item))
            .unwrap_or_else(|| panic!("fixture hero lacks {item:?}"));
        ItemSlot(index as u8)
    }

    fn has_effect(&self, seat: usize, effect: EffectId) -> bool {
        self.hero(seat).effects.iter().any(|e| e.id == effect)
    }

    fn effect_stacks(&self, seat: usize, effect: EffectId) -> u32 {
        self.hero(seat)
            .effects
            .iter()
            .filter(|e| e.id == effect)
            .map(|e| e.stacks.unwrap_or(1))
            .sum()
    }

    fn effect_ticks_left(&self, seat: usize, effect: EffectId) -> Option<u32> {
        self.hero(seat)
            .effects
            .iter()
            .find(|e| e.id == effect)
            .and_then(|e| e.ticks_left)
    }

    fn craft_neutral_tier5(&mut self, seat: usize, key: &str) {
        let item = item_by_key(key).unwrap_or_else(|| panic!("unknown neutral {key}"));
        self.cheat(seat, Cheat::SetGameTime { seconds: 3600 });
        self.cheat(seat, Cheat::Madstone { amount: 1000 });
        for _ in 0..12 {
            let offer = self.events[seat]
                .iter()
                .rev()
                .find_map(|event| match event {
                    EventKind::NeutralCrafting(offer) if offer.slot == SlotId(seat as u8) => {
                        Some(offer)
                    }
                    _ => None,
                })
                .expect("fixture crafting offer");
            let selection = offer.artifacts.iter().position(|&offered| offered == item);
            self.order(
                seat,
                Order::CraftNeutral {
                    artifact: selection.unwrap_or(0) as u8,
                    enchantment: 0,
                },
            );
            if selection.is_some() {
                break;
            }
        }
        assert_eq!(
            self.hero(seat)
                .neutral
                .expect("fixture neutral slot")
                .artifact,
            item,
            "fixture crafted {key}"
        );
    }

    fn apply_silver_edge_break(&mut self, breaker_seat: usize, victim_seat: usize) {
        let silver_edge = self.give_key(breaker_seat, "item_silver_edge");
        let victim_pos = self.hero(victim_seat).pos;
        self.cheat(
            breaker_seat,
            Cheat::Teleport {
                at: victim_pos + Vec2::from_ints(110, 0),
            },
        );
        self.order(
            breaker_seat,
            Order::Use {
                slot: silver_edge,
                target: Target::None,
            },
        );
        self.wait(12);
        let mark = self.target(breaker_seat, victim_seat);
        self.order(breaker_seat, Order::Attack { target: mark });
        for _ in 0..45 {
            self.wait(1);
            if self.hero(victim_seat).statuses.bits & StatusFlags::BROKEN != 0 {
                break;
            }
        }
        self.order(
            breaker_seat,
            Order::Move {
                target: Target::None,
            },
        );
        assert_ne!(
            self.hero(victim_seat).statuses.bits & StatusFlags::BROKEN,
            0,
            "fixture victim must be Broken by Silver Edge"
        );
    }
}

fn distance_units(a: Vec2, b: Vec2) -> u64 {
    let dx = i128::from(a.x.raw) - i128::from(b.x.raw);
    let dy = i128::from(a.y.raw) - i128::from(b.y.raw);
    ((dx * dx + dy * dy).unsigned_abs().isqrt() / 65536) as u64
}

// ============================================================================
// S02-01: Live Team View — Fogged Watcher leaks VISION_GRANT / LAMP_OFF effects
// ============================================================================

#[test]
fn watcher_fog_hides_lamp_modifiers_from_live_team_view() {
    let mut game = Match::duel(HeroId::AXE, HeroId::AXE);
    game.cheat(0, Cheat::SetGameTime { seconds: 60 });
    let watcher_pos = map_of(DOTA_ID).watchers[0];
    // Keep Dire far away so the Radiant-side Watcher sits deep in Dire's Fog of War.
    game.cheat(
        1,
        Cheat::Teleport {
            at: Vec2::from_ints(15_000, 15_000),
        },
    );
    game.cheat(
        0,
        Cheat::Teleport {
            at: watcher_pos + Vec2::from_ints(120, 0),
        },
    );
    game.wait(5);

    let watcher_ent = game
        .game
        .world()
        .entities
        .iter()
        .find(|&e| {
            game.game.world().kind.get(e) == Some(&UnitKind::Watcher)
                && game.game.world().transform.get(e).map(|t| t.pos) == Some(watcher_pos)
        })
        .expect("fixture watcher entity");
    let rad_watcher_handle = game
        .game
        .handle_of(0, watcher_ent)
        .expect("Radiant watcher handle");
    game.order(
        0,
        Order::Attack {
            target: Target::Unit(rad_watcher_handle),
        },
    );
    game.wait(65);

    let rad_watcher = game.views[0]
        .unit(rad_watcher_handle)
        .expect("Radiant sees watcher");
    assert_eq!(
        rad_watcher.lit_for,
        Some(Team::Radiant),
        "fixture Radiant must have lit the Watcher"
    );
    assert!(
        rad_watcher
            .effects
            .iter()
            .any(|e| e.id == EffectId::VISION_GRANT),
        "fixture Radiant sees VISION_GRANT on the lit Watcher"
    );

    let dire_watcher_handle = game
        .game
        .handle_of(1, watcher_ent)
        .expect("Dire map layout contains watcher handle");
    let dire_watcher = game.views[1]
        .unit(dire_watcher_handle)
        .expect("Dire watcher view");
    assert_eq!(
        dire_watcher.lit_for, None,
        "fixture Watcher must be in Dire's fog (lit_for redacted)"
    );
    assert_eq!(
        dire_watcher.objective_ready, None,
        "fixture Watcher must be in Dire's fog (objective_ready redacted)"
    );

    let leaked: Vec<_> = dire_watcher.effects.iter().map(|e| e.id).collect();
    assert!(
        !leaked.contains(&EffectId::VISION_GRANT) && !leaked.contains(&EffectId::LAMP_OFF),
        "expected fogged Watcher to hide lamp state modifiers from Dire's live view, got {leaked:?}"
    );
}

// ============================================================================
// S02-03: 7.42 Pip Health — Dead in the Water Anchor & Zeus Nimbus
// ============================================================================

#[test]
fn dead_in_the_water_anchor_uses_742_quarter_pip_damage_for_illusions() {
    let mut game = Match::duel(HeroId::TIDEHUNTER, HeroId::AXE);
    game.give_key(0, "item_aghanims_shard");
    let manta = game.give_key(1, "item_manta");
    let anchor_cast = game.slot(0, AbilityId::DEAD_IN_THE_WATER);

    // Summon Dire Manta illusions, then cast Dead in the Water on Dire Axe.
    game.order(
        1,
        Order::Use {
            slot: manta,
            target: Target::None,
        },
    );
    game.wait(10);
    let axe_target = game.target(0, 1);
    game.order(
        0,
        Order::Cast {
            slot: anchor_cast,
            target: axe_target,
        },
    );
    game.wait(25);

    let anchor_handle = game.views[1]
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.hit_health.is_some() && u.kind != UnitKind::Hero)
        .expect("fixture Dead in the Water anchor spawned")
        .id;
    let initial_hp = game.views[1]
        .unit(anchor_handle)
        .expect("anchor view")
        .hit_health
        .expect("anchor hit_health");

    let illusion_handle = game.views[1]
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.is_illusion)
        .expect("fixture Dire Manta illusion")
        .id;

    // Order the single illusion to land 1 attack on the anchor.
    game.accept(
        1,
        IssuedOrder {
            unit: Some(illusion_handle),
            ..IssuedOrder::hero(Order::Attack {
                target: Target::Unit(anchor_handle),
            })
        },
    );
    let mut after_one_hit = initial_hp;
    for _ in 0..60 {
        game.wait(1);
        let cur = game.views[1]
            .unit(anchor_handle)
            .and_then(|u| u.hit_health)
            .expect("anchor still alive after 1 illusion hit");
        if cur < initial_hp {
            after_one_hit = cur;
            break;
        }
    }
    assert!(
        after_one_hit < initial_hp,
        "fixture illusion must have landed at least one hit on the anchor"
    );

    // 7.42 pip health: standard 4-pip unit takes 1/4 pip from creeps/illusions (16 hits),
    // not 1/2 pip (legacy 8 hits).
    let hits_to_kill = initial_hp.raw / (initial_hp - after_one_hit).raw;
    assert_eq!(
        hits_to_kill, 16,
        "expected 7.42 pip health anchor to require 16 illusion/creep hits (1/4 of 4 pips), got {hits_to_kill} hits (initial={initial_hp:?}, after={after_one_hit:?})"
    );
}

#[test]
fn zeus_nimbus_uses_742_quarter_pip_damage_for_illusions() {
    let mut game = Match::duel(HeroId::ZEUS, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 5 });
    game.learn(0, AbilityId::LIGHTNING_BOLT);
    game.give_key(0, "item_ultimate_scepter");
    let manta = game.give_key(1, "item_manta");
    // Move Zeus far away so Dire Axe never auto-attacks Zeus during cast; Nimbus is global.
    game.cheat(
        0,
        Cheat::Teleport {
            at: ARENA + Vec2::from_ints(-1500, 0),
        },
    );
    game.wait(2);
    game.cheat(0, Cheat::Refresh);
    let nimbus = game.slot(0, AbilityId::NIMBUS);

    game.order(
        1,
        Order::Use {
            slot: manta,
            target: Target::None,
        },
    );
    game.wait(10);
    // Stop Dire Axe and his illusions so only the single ordered illusion hits the cloud.
    game.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    let at = game.hero(1).pos + Vec2::from_ints(200, 0);
    game.order(
        0,
        Order::Cast {
            slot: nimbus,
            target: Target::Pos(at),
        },
    );
    game.wait(12);

    let cloud_handle = game.views[1]
        .units
        .iter()
        .find(|u| {
            u.team == Team::Radiant
                && u.effects.iter().any(|e| e.id == EffectId::ZEUS_CLOUD)
                && u.hit_health.is_some()
        })
        .expect("fixture Zeus Nimbus cloud spawned")
        .id;
    let initial_hp = game.views[1]
        .unit(cloud_handle)
        .expect("cloud view")
        .hit_health
        .expect("cloud hit_health");

    let illusion_handle = game.views[1]
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.is_illusion)
        .expect("fixture Dire Manta illusion")
        .id;

    game.accept(
        1,
        IssuedOrder {
            unit: Some(illusion_handle),
            ..IssuedOrder::hero(Order::Attack {
                target: Target::Unit(cloud_handle),
            })
        },
    );
    let mut after_one_hit = initial_hp;
    for _ in 0..60 {
        game.wait(1);
        let cur = game.views[1]
            .unit(cloud_handle)
            .and_then(|u| u.hit_health)
            .expect("cloud still alive after 1 illusion hit");
        if cur < initial_hp {
            after_one_hit = cur;
            break;
        }
    }
    assert!(
        after_one_hit < initial_hp,
        "fixture illusion must have landed at least one hit on Zeus Nimbus"
    );

    // 7.42 pip health: 8-pip fragile unit (4 melee / 8 ranged / 32 creep or illusion hits)
    // must take 1/32 of max_hp per illusion hit, not legacy 1/16.
    let hits_to_kill = initial_hp.raw / (initial_hp - after_one_hit).raw;
    assert_eq!(
        hits_to_kill, 32,
        "expected 7.42 Zeus Nimbus to require 32 illusion/creep hits (1/4 of 8 pips), got {hits_to_kill} hits (initial={initial_hp:?}, after={after_one_hit:?})"
    );
}

// ============================================================================
// S02-04: Helm of the Hivemind must not count Arc Warden's Tempest Double
// ============================================================================

#[test]
fn helm_of_the_hivemind_does_not_count_tempest_double() {
    let mut game = Match::duel(HeroId::ARC_WARDEN, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 5 });
    let summon = game.learn(0, AbilityId::TEMPEST_DOUBLE);
    game.craft_neutral_tier5(0, "item_helm_of_the_hivemind");
    let helm = item_by_key("item_helm_of_the_hivemind").expect("Hivemind ID");

    let before = game.hero(0).max_hp;
    let at = game.hero(0).pos + Vec2::from_ints(120, 0);
    game.order(
        0,
        Order::Cast {
            slot: summon,
            target: Target::Pos(at),
        },
    );
    game.wait(25);

    assert!(
        game.views[0].units.iter().any(|u| {
            u.id != game.hero(0).id
                && u.kind == UnitKind::Hero
                && u.owner == Some(SlotId(0))
                && u.neutral.is_some_and(|slot| slot.artifact == helm)
        }),
        "fixture Tempest Double must exist and carry a copy of Helm of the Hivemind"
    );

    let after = game.hero(0).max_hp;
    assert_eq!(
        after, before,
        "expected Tempest Double not to count as an extra assimilated Hivemind hero (max HP should stay {before}), got {after}"
    );
}

// ============================================================================
// S02-08: Bristleback Quill Spray supports auto-cast
// ============================================================================

#[test]
fn bristleback_quill_spray_autocast_fires_automatically() {
    let mut game = Match::duel(HeroId::BRISTLEBACK, HeroId::AXE);
    let quill = game.learn(0, AbilityId::QUILL_SPRAY);

    let seq = game.send(0, IssuedOrder::hero(Order::ToggleAuto { slot: quill }));
    assert!(
        game.rejected[0].iter().all(|(id, _)| *id != seq),
        "expected Quill Spray ToggleAuto to be accepted, got rejections {:?}",
        game.rejected[0]
    );
    game.wait(30);

    let cd = game.hero(0).abilities[usize::from(quill.0)].cooldown_left;
    assert!(
        cd > 0 && game.has_effect(1, EffectId::BRISTLEBACK_QUILL_SPRAY),
        "expected auto-cast Quill Spray to fire automatically (cooldown={cd}, axe_quill_stacks={})",
        game.effect_stacks(1, EffectId::BRISTLEBACK_QUILL_SPRAY)
    );
}

// ============================================================================
// S02-09: Bristleback excess rear damage releases multiple Quills & Warpath stacks
// ============================================================================

#[test]
fn bristleback_excess_rear_damage_releases_multiple_quills_and_warpath_stacks() {
    let mut game = Match::duel(HeroId::BRISTLEBACK, HeroId::SVEN);
    game.cheat(0, Cheat::Levels { count: 17 });
    game.cheat(1, Cheat::Levels { count: 17 });
    game.learn_to(0, AbilityId::BRISTLEBACK, 4);
    game.learn_to(0, AbilityId::QUILL_SPRAY, 4);
    game.learn_to(0, AbilityId::WARPATH, 3);
    game.give_key(0, "item_heart");
    game.give_key(0, "item_heart");

    // Equip Dire Sven with 5 Rapiers so a single rear hit deals >600 post-reduction damage
    // (crossing Bristleback's 250 threshold at least twice in one blow).
    for _ in 0..5 {
        game.give_key(1, "item_rapier");
    }
    // Ensure Bristleback faces East (+X) by walking East, then stop.
    let bb_start = game.hero(0).pos;
    game.order(
        0,
        Order::Move {
            target: Target::Pos(bb_start + Vec2::from_ints(300, 0)),
        },
    );
    game.wait(10);
    game.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    let bb_pos = game.hero(0).pos;
    // Put Dire Sven directly behind Bristleback (West, -X) in melee range.
    game.cheat(
        1,
        Cheat::Teleport {
            at: bb_pos + Vec2::from_ints(-110, 0),
        },
    );
    game.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    game.wait(2);

    let bb_target = game.target(1, 0);
    let bb_id = game.hero(0).id;
    game.events[0].clear();
    game.order(1, Order::Attack { target: bb_target });
    let mut hit_dmg = 0;
    for _ in 0..40 {
        let ev_start = game.events[0].len();
        game.wait(1);
        if let Some(dmg) = game.events[0][ev_start..].iter().find_map(|ev| match *ev {
            EventKind::Damaged {
                target,
                inflictor: None,
                amount,
                ..
            } if target == bb_id && amount >= 100 => Some(amount),
            _ => None,
        }) {
            hit_dmg = dmg;
            game.order(
                1,
                Order::Move {
                    target: Target::None,
                },
            );
            break;
        }
    }
    // Allow 25 ticks (0.83s >> 0.1s quill_release_interval) for queued passive Quills to fire.
    game.wait(25);
    assert!(
        hit_dmg >= 550,
        "fixture single rear hit must deal >=550 post-reduction damage (2+ thresholds), got {hit_dmg}"
    );

    // Level 4 Bristleback `quill_release_threshold` in Dota 7.42a KV is 200.
    let expected_triggers = (hit_dmg / 200) as u32;
    let quill_stacks = game.effect_stacks(1, EffectId::BRISTLEBACK_QUILL_SPRAY);
    let warpath_stacks = game.effect_stacks(0, EffectId::BRISTLEBACK_WARPATH);
    assert!(
        quill_stacks == expected_triggers && warpath_stacks == expected_triggers,
        "expected excess rear damage ({hit_dmg}) to release exact {expected_triggers} Quill Sprays (200 threshold) and grant {expected_triggers} Warpath stacks, got quills={quill_stacks}, warpath={warpath_stacks}"
    );
}

// ============================================================================
// S02-10: Centaur Horsepower must obey the 550 move speed cap (7.41 rework)
// ============================================================================

#[test]
fn centaur_horsepower_respects_550_move_speed_cap() {
    let mut game = Match::duel(HeroId::CENTAUR, HeroId::AXE);
    // Keep Dire Axe far away so Smoke of Deceit does not break.
    game.cheat(
        1,
        Cheat::Teleport {
            at: ARENA + Vec2::from_ints(3000, 0),
        },
    );
    game.cheat(0, Cheat::Levels { count: 29 });
    game.give_key(0, "item_heart");
    game.give_key(0, "item_heart");
    game.give_key(0, "item_wind_waker");
    game.give_key(0, "item_sange_and_yasha");
    let drum = game.give_key(0, "item_ancient_janggo");
    let smoke = game.give_key(0, "item_smoke_of_deceit");
    game.wait(5);

    // None of Heart, Wind Waker, Sange & Yasha, Drum, or Smoke uncap move speed;
    // any non-Centaur hero with these items caps at 550.
    game.order(
        0,
        Order::Use {
            slot: drum,
            target: Target::None,
        },
    );
    game.order(
        0,
        Order::Use {
            slot: smoke,
            target: Target::None,
        },
    );
    game.wait(5);

    let ms = game.hero(0).move_speed;
    assert!(
        ms <= Fixed::from_int(550),
        "expected Centaur move speed with Horsepower innate to cap at 550, got {ms:?}"
    );
}

// ============================================================================
// S02-11: Centaur Double Edge Shard applies Strength before damage & linearly
// ============================================================================

#[test]
fn centaur_double_edge_shard_applies_strength_before_damage_and_scales_linearly() {
    let mut game = Match::duel(HeroId::CENTAUR, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 24 });
    game.cheat(1, Cheat::Levels { count: 24 });
    let de = game.learn_to(0, AbilityId::DOUBLE_EDGE, 4);
    game.give_key(0, "item_aghanims_shard");
    game.give_key(0, "item_heart");
    game.give_key(0, "item_heart");
    game.give_key(0, "item_heart");
    // Use Vitality Boosters (no HP regen) on Dire Axe so HP loss measures exact burst damage.
    game.give_key(1, "item_vitality_booster");
    game.give_key(1, "item_vitality_booster");
    game.give_key(1, "item_vitality_booster");
    game.wait(10);

    let base_str = game.hero(0).attributes.strength;
    let axe_id = game.hero(1).id;
    let axe_mr = game.hero(1).magic_resist;
    let axe_target = game.target(0, 1);
    game.events[1].clear();

    game.order(
        0,
        Order::Cast {
            slot: de,
            target: axe_target,
        },
    );
    let mut actual_dmg = 0;
    for _ in 0..25 {
        let ev_start = game.events[1].len();
        game.wait(1);
        if let Some(dmg) = game.events[1][ev_start..].iter().find_map(|ev| match *ev {
            EventKind::Damaged {
                target,
                inflictor: Some(bota_proto::Inflictor::Ability(AbilityId::DOUBLE_EDGE)),
                amount,
                ..
            } if target == axe_id => Some(amount),
            _ => None,
        }) {
            actual_dmg = dmg;
            break;
        }
    }

    let str_after_1 = game.hero(0).attributes.strength;
    let gain_1 = str_after_1 - base_str;
    assert!(
        actual_dmg > 0 && gain_1 > Fixed::ZERO && game.has_effect(0, EffectId::DOUBLE_EDGE_BUFF),
        "fixture Double Edge Shard must deal damage and grant Strength stack on hero hit"
    );

    // Expected damage WITH +12% Shard Strength applied BEFORE damage (7.42a L4: 330 + 135% Str).
    let expected_dmg = |str_fixed: Fixed| -> i32 {
        let raw = 330 * 65536_i64 + (i64::from(str_fixed.raw) * 135) / 100;
        let post_mr = (raw * i64::from(Fixed::ONE.raw - axe_mr.raw)) / 65536;
        ((post_mr + 32768) / 65536) as i32
    };
    let expected_with_buff = expected_dmg(str_after_1);
    let expected_without_buff = expected_dmg(base_str);

    // Cast a second Double Edge while stack 1 is active to check linear vs compounding Str gain.
    game.cheat(0, Cheat::Refresh);
    game.order(
        0,
        Order::Cast {
            slot: de,
            target: axe_target,
        },
    );
    game.wait(20);
    let str_after_2 = game.hero(0).attributes.strength;
    let gain_2 = str_after_2 - str_after_1;

    assert!(
        (actual_dmg - expected_with_buff).abs() <= 1,
        "expected Double Edge Shard to apply Strength BEFORE damage (exact {expected_with_buff} HP vs {expected_without_buff} without buff), actual damage={actual_dmg}; stack1_gain={gain_1:?}, stack2_gain={gain_2:?}"
    );
    assert!(
        (gain_2.raw - gain_1.raw).abs() <= 1,
        "expected Double Edge Shard stacks to scale linearly off the same pre-buff Strength basis, got stack1={gain_1:?}, stack2={gain_2:?}"
    );
}

// ============================================================================
// S02-12: Centaur Hitch a Ride persists through Blink Dagger > 600u (Patch 7.36)
// ============================================================================

#[test]
fn centaur_hitch_a_ride_persists_through_blink_dagger() {
    let mut game = Match::new(&[
        (Team::Radiant, HeroId::CENTAUR),
        (Team::Radiant, HeroId::SVEN),
        (Team::Dire, HeroId::AXE),
    ]);
    game.cheat(0, Cheat::Levels { count: 5 });
    game.learn(0, AbilityId::STAMPEDE);
    game.give_key(0, "item_ultimate_scepter");
    let blink = game.give_key(0, "item_blink");
    game.wait(2);
    let work_horse = game.slot(0, AbilityId::WORK_HORSE);

    game.order(
        0,
        Order::Cast {
            slot: work_horse,
            target: Target::None,
        },
    );
    game.wait(5);
    let mount = game.slot(0, AbilityId::CENTAUR_MOUNT);
    let sven = game.target(0, 1);
    game.order(
        0,
        Order::Cast {
            slot: mount,
            target: sven,
        },
    );
    game.wait(20);
    assert!(
        game.has_effect(1, EffectId::CENTAUR_CART),
        "fixture Sven must be riding inside Centaur's cart"
    );

    let dest = game.hero(0).pos + Vec2::from_ints(1000, 0);
    game.order(
        0,
        Order::Use {
            slot: blink,
            target: Target::Pos(dest),
        },
    );
    game.wait(10);

    assert!(
        game.has_effect(1, EffectId::CENTAUR_CART),
        "expected Hitch a Ride not to break when Centaur blinks >600u (Patch 7.36)"
    );
}

// ============================================================================
// S02-13: Centaur Hoof Stomp 0.5s windup cancels on Stop order (Patch 7.34)
// ============================================================================

#[test]
fn centaur_hoof_stomp_windup_cancels_on_stop_order() {
    let mut game = Match::duel(HeroId::CENTAUR, HeroId::AXE);
    let stomp = game.learn(0, AbilityId::HOOF_STOMP);
    let hp_before = game.hero(1).hp;

    game.order(
        0,
        Order::Cast {
            slot: stomp,
            target: Target::None,
        },
    );
    game.wait(3);
    assert!(
        game.has_effect(0, EffectId::HOOF_STOMP_WINDUP),
        "fixture Centaur must be in Hoof Stomp 0.5s windup"
    );

    // Issue Stop order during windup.
    game.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    game.wait(25);

    assert!(
        game.hero(1).hp == hp_before && (game.hero(1).statuses.bits & StatusFlags::STUNNED == 0),
        "expected Stop during Hoof Stomp windup to cancel the stomp (axe HP {hp_before} -> {}, stunned={})",
        game.hero(1).hp,
        game.hero(1).statuses.bits & StatusFlags::STUNNED != 0
    );
}

// ============================================================================
// S02-14: Centaur Work Horse uses Stampede's duration, not Work Horse's 6s
// ============================================================================

#[test]
fn centaur_work_horse_stampede_uses_stampede_duration() {
    let mut game = Match::duel(HeroId::CENTAUR, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 5 });
    game.learn(0, AbilityId::STAMPEDE);
    game.give_key(0, "item_ultimate_scepter");
    let work_horse = game.slot(0, AbilityId::WORK_HORSE);

    game.order(
        0,
        Order::Cast {
            slot: work_horse,
            target: Target::None,
        },
    );
    game.wait(3);
    assert!(
        game.has_effect(0, EffectId::CENTAUR_WORK_HORSE)
            && game.has_effect(0, EffectId::CENTAUR_STAMPEDE),
        "fixture Work Horse must start both CENTAUR_WORK_HORSE and CENTAUR_STAMPEDE"
    );

    // Level 1 Stampede lasts 3.5s (105 ticks); Work Horse cart lasts 6.0s (180 ticks).
    game.wait(98);
    assert!(
        game.has_effect(0, EffectId::CENTAUR_STAMPEDE)
            && game.has_effect(0, EffectId::CENTAUR_WORK_HORSE),
        "expected Work Horse Stampede to remain active before 3.5s (105t)"
    );
    game.wait(12);
    assert!(
        game.has_effect(0, EffectId::CENTAUR_WORK_HORSE),
        "fixture Work Horse cart must still be active past 3.5s"
    );
    assert!(
        !game.has_effect(0, EffectId::CENTAUR_STAMPEDE),
        "expected Work Horse's Stampede buff to expire at Stampede's 3.5s duration (105 ticks), ticks_left={:?}",
        game.effect_ticks_left(0, EffectId::CENTAUR_STAMPEDE)
    );
}

// ============================================================================
// S02-15: Enchantress Rabble-Rouser must amplify Enchanted neutral creeps
// ============================================================================

#[test]
fn enchantress_rabblerouser_amplifies_enchanted_neutral_creep_damage() {
    fn hit_damage_at_hero_level(extra_levels: u8) -> i32 {
        let mut game = Match::duel(HeroId::ENCHANTRESS, HeroId::AXE);
        if extra_levels > 0 {
            game.cheat(
                0,
                Cheat::Levels {
                    count: extra_levels,
                },
            );
        }
        let enchant = game.learn(0, AbilityId::ENCHANT);
        game.cheat(0, Cheat::SpawnNeutrals);

        let creep = game
            .game
            .world()
            .entities
            .iter()
            .find(|&e| game.game.world().neutral.get(e) == Some(&NeutralKind::Wildkin))
            .expect("fixture Wildkin spawned");
        let creep_pos = game
            .game
            .world()
            .transform
            .get(creep)
            .expect("creep pos")
            .pos;
        // Keep Dire Axe far away until the Enchanted Wildkin walks clear of its camp,
        // so no wild neutral creeps ever hit Axe.
        game.cheat(
            0,
            Cheat::Teleport {
                at: creep_pos + Vec2::from_ints(180, 0),
            },
        );
        game.cheat(
            1,
            Cheat::Teleport {
                at: ARENA + Vec2::from_ints(1500, 0),
            },
        );
        game.wait(5);

        let creep_handle = game.game.handle_of(0, creep).expect("creep handle");
        game.order(
            0,
            Order::Cast {
                slot: enchant,
                target: Target::Unit(creep_handle),
            },
        );
        game.wait(20);
        assert_eq!(
            game.views[0].unit(creep_handle).expect("enchanted").owner,
            Some(SlotId(0)),
            "fixture Wildkin must be Enchanted by Enchantress"
        );
        // Move Enchantress away and walk the Enchanted Wildkin 900u clear of its neutral camp.
        game.cheat(
            0,
            Cheat::Teleport {
                at: ARENA + Vec2::from_ints(-1500, 0),
            },
        );
        game.accept(
            0,
            IssuedOrder {
                unit: Some(creep_handle),
                ..IssuedOrder::hero(Order::Move {
                    target: Target::Pos(creep_pos + Vec2::from_ints(0, 900)),
                })
            },
        );
        game.wait(90);
        let isolated_pos = game.views[0]
            .unit(creep_handle)
            .expect("isolated enchanted wildkin")
            .pos;
        game.cheat(
            1,
            Cheat::Teleport {
                at: isolated_pos + Vec2::from_ints(110, 0),
            },
        );
        game.order(
            0,
            Order::Move {
                target: Target::None,
            },
        );
        game.order(
            1,
            Order::Move {
                target: Target::None,
            },
        );
        game.wait(2);

        let axe_hp_before = game.hero(1).hp;
        let axe_handle = game.target(0, 1);
        game.accept(
            0,
            IssuedOrder {
                unit: Some(creep_handle),
                ..IssuedOrder::hero(Order::Attack { target: axe_handle })
            },
        );
        for _ in 0..50 {
            game.wait(1);
            let lost = axe_hp_before - game.hero(1).hp;
            if lost > 0 {
                return lost;
            }
        }
        panic!("fixture Enchanted Wildkin must land a hit on Dire Axe");
    }

    // Level 1 Rabble-Rouser = +13% vs Level 25 Rabble-Rouser = +85% (same Level 1 Enchant).
    // Expected ratio is 185 / 113 (~1.637x); account for Wildkin's narrow base attack spread.
    let dmg_l1 = hit_damage_at_hero_level(0);
    let dmg_l25 = hit_damage_at_hero_level(24);
    assert!(
        dmg_l25 >= dmg_l1 * 130 / 100 && dmg_l25 <= dmg_l1 * 205 / 100 && dmg_l25 > dmg_l1 + 10,
        "expected Level 25 Rabble-Rouser (+85%) to scale Enchanted Wildkin damage by ~185/113 over Level 1 (+13%), got l1={dmg_l1}, l25={dmg_l25}"
    );
}

// ============================================================================
// S02-16: Enchantress Enchant talents require at least 1 level of Enchant
// ============================================================================

#[test]
fn enchantress_enchant_talents_do_not_buff_hero_at_enchant_level_zero() {
    let mut game = Match::duel(HeroId::ENCHANTRESS, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 9 }); // Level 10, Enchant stays level 0
    let enchant_slot = game.slot(0, AbilityId::ENCHANT);
    assert_eq!(
        game.hero(0).abilities[usize::from(enchant_slot.0)]
            .level
            .unwrap_or(0),
        0,
        "fixture Enchant must remain unlearned (level 0)"
    );
    let armor_before = game.hero(0).armor;

    // TalentSlot(1) = special_bonus_unique_enchantress_enchant_armor (+4 Enchant Armor).
    game.order(
        0,
        Order::LearnTalent {
            talent: TalentSlot(1),
        },
    );
    game.wait(5);

    let armor_after = game.hero(0).armor;
    assert_eq!(
        armor_after, armor_before,
        "expected Enchant armor talent not to buff Enchantress when Enchant is level 0 (before={armor_before:?}, after={armor_after:?})"
    );
}

// ============================================================================
// S02-17: Jakiro Double Trouble is not disabled by Break (7.42a KV)
// ============================================================================

#[test]
fn jakiro_double_trouble_continues_firing_second_attack_while_broken() {
    let mut game = Match::duel(HeroId::JAKIRO, HeroId::AXE);
    game.apply_silver_edge_break(1, 0);

    game.events[0].clear();
    let axe_target = game.target(0, 1);
    game.order(0, Order::Attack { target: axe_target });

    // Wait until Jakiro's primary shot lands, then stop Jakiro and wait 15 more ticks
    // (enough for Double Trouble's +0.2s = 6t second shot, well before a second attack cycle).
    let mut hits = 0u32;
    let mut prev_hp = game.hero(1).hp;
    let mut after_first: Option<u32> = None;
    for _ in 0..55 {
        game.wait(1);
        let cur = game.hero(1).hp;
        if cur < prev_hp {
            hits += 1;
            if after_first.is_none() {
                after_first = Some(15);
                game.order(
                    0,
                    Order::Move {
                        target: Target::None,
                    },
                );
            }
        }
        prev_hp = cur;
        if let Some(left) = after_first.as_mut() {
            if *left == 0 {
                break;
            }
            *left -= 1;
        }
    }

    assert!(
        hits >= 1,
        "fixture Jakiro must have landed at least the primary attack while Broken"
    );
    assert!(
        game.hero(0).statuses.bits & StatusFlags::BROKEN != 0,
        "fixture Jakiro must remain Broken during the attack cycle"
    );
    assert_eq!(
        hits, 2,
        "expected Jakiro Double Trouble (unbreakable in 7.42a) to land 2 hits while Broken, got {hits}"
    );
}

// ============================================================================
// S02-18: Juggernaut Break preserves existing Bladeform Agility and Move Speed
// ============================================================================

#[test]
fn juggernaut_break_preserves_existing_bladeform_agility_and_speed() {
    // Use Shadow Demon with Scepter Demonic Purge to apply Break with zero upfront damage,
    // leaving Juggernaut's accumulated BLADEFORM stacks intact while Broken.
    let mut game = Match::duel(HeroId::JUGGERNAUT, HeroId::SHADOW_DEMON);
    game.cheat(1, Cheat::Levels { count: 5 });
    let purge = game.learn(1, AbilityId::DEMONIC_PURGE);
    game.give_key(1, "item_ultimate_scepter");
    game.cheat(
        1,
        Cheat::Teleport {
            at: ARENA + Vec2::from_ints(2000, 0),
        },
    );
    game.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    game.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    game.wait(360);

    let stacks_before = game.effect_stacks(0, EffectId::BLADEFORM);
    assert!(
        stacks_before >= 4,
        "fixture Juggernaut must accumulate >=4 Bladeform stacks out of combat, got {stacks_before}"
    );
    let agi_before = game.hero(0).attributes.agility;
    let ms_before = game.hero(0).move_speed;

    let jugg_pos = game.hero(0).pos;
    game.cheat(
        1,
        Cheat::Teleport {
            at: jugg_pos + Vec2::from_ints(400, 0),
        },
    );
    game.wait(2);
    let jugg_target = game.target(1, 0);
    game.order(
        1,
        Order::Cast {
            slot: purge,
            target: jugg_target,
        },
    );
    game.wait(15);

    assert_ne!(
        game.hero(0).statuses.bits & StatusFlags::BROKEN,
        0,
        "fixture Juggernaut must be Broken by Scepter Demonic Purge"
    );
    let stacks_while_broken = game.effect_stacks(0, EffectId::BLADEFORM);
    assert_eq!(
        stacks_while_broken, stacks_before,
        "fixture Bladeform stacks must remain intact during zero-upfront-damage Demonic Purge"
    );
    let agi_broken = game.hero(0).attributes.agility;
    // Compare Agility directly (Demonic Purge also slows move speed).
    assert_eq!(
        agi_broken, agi_before,
        "expected Break not to remove Agility from existing Bladeform stacks (before={agi_before:?}, broken={agi_broken:?}, ms_before={ms_before:?})"
    );
}

// ============================================================================
// S02-19: Juggernaut Omnislash must not target Buildings
// ============================================================================

#[test]
fn juggernaut_omnislash_does_not_target_enemy_towers() {
    let mut game = Match::duel(HeroId::JUGGERNAUT, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 5 });
    let omni = game.learn(0, AbilityId::OMNISLASH);

    let tower_id = game.views[1]
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::Tower)
        .expect("fixture Dire tower")
        .id;
    let tower_pos = game.views[1].unit(tower_id).expect("tower").pos;
    let tower_hp_before = game.views[1].unit(tower_id).expect("tower").hp;

    game.cheat(
        1,
        Cheat::Teleport {
            at: tower_pos + Vec2::from_ints(-140, 0),
        },
    );
    game.cheat(
        0,
        Cheat::Teleport {
            at: tower_pos + Vec2::from_ints(-240, 0),
        },
    );
    game.cheat(
        1,
        Cheat::SetPools {
            health: 1,
            mana: 100,
        },
    );
    game.wait(5);

    let axe_target = game.target(0, 1);
    game.order(
        0,
        Order::Cast {
            slot: omni,
            target: axe_target,
        },
    );
    let mut started_omni = false;
    let mut ended_tick = None;
    for t in 1u32..=60 {
        game.wait(1);
        let active = game.has_effect(0, EffectId::OMNISLASH);
        if active {
            started_omni = true;
        } else if started_omni {
            ended_tick = Some(t);
            break;
        }
    }

    assert!(
        !game.hero_alive(1),
        "fixture Dire Axe must die to the first Omnislash slash"
    );
    assert!(
        ended_tick.is_some_and(|t| t <= 40),
        "expected Omnislash to end after killing Axe rather than jumping onto the Tower (ended_tick={ended_tick:?})"
    );
    let tower_hp_after = game.views[1].unit(tower_id).expect("tower").hp;
    assert_eq!(
        tower_hp_after, tower_hp_before,
        "expected Omnislash not to jump onto enemy Towers (HP {tower_hp_before} -> {tower_hp_after})"
    );
}

// ============================================================================
// S02-20: Juggernaut Omnislash 0.15s target-search grace period (Patch 7.26c)
// ============================================================================

#[test]
fn juggernaut_omnislash_waits_grace_period_before_ending() {
    // Use two 1%-HP Dire heroes first to measure the exact Omnislash slash interval,
    // then leave the arena empty until (interval + 2) ticks (~0.067s < 0.15s grace window)
    // after the second kill before moving a third Dire hero into range.
    let mut game = Match::new(&[
        (Team::Radiant, HeroId::JUGGERNAUT),
        (Team::Dire, HeroId::CRYSTAL_MAIDEN),
        (Team::Dire, HeroId::LINA),
        (Team::Dire, HeroId::AXE),
    ]);
    game.cheat(0, Cheat::Levels { count: 5 });
    let omni = game.learn(0, AbilityId::OMNISLASH);

    let origin = game.hero(0).pos;
    game.cheat(
        1,
        Cheat::Teleport {
            at: origin + Vec2::from_ints(120, 0),
        },
    );
    game.cheat(
        2,
        Cheat::Teleport {
            at: origin + Vec2::from_ints(150, 0),
        },
    );
    game.cheat(
        3,
        Cheat::Teleport {
            at: origin + Vec2::from_ints(1500, 0),
        },
    );
    game.cheat(
        1,
        Cheat::SetPools {
            health: 1,
            mana: 100,
        },
    );
    game.cheat(
        2,
        Cheat::SetPools {
            health: 1,
            mana: 100,
        },
    );
    game.wait(5);

    let axe_hp_before = game.hero(3).hp;
    let cm_target = game.target(0, 1);
    game.order(
        0,
        Order::Cast {
            slot: omni,
            target: cm_target,
        },
    );

    let mut first_kill_tick = None;
    let mut second_kill_tick = None;
    for t in 1u32..=60 {
        game.wait(1);
        if first_kill_tick.is_none() && !game.hero_alive(1) {
            first_kill_tick = Some(t);
        }
        if first_kill_tick.is_some() && second_kill_tick.is_none() && !game.hero_alive(2) {
            second_kill_tick = Some(t);
            break;
        }
    }
    let t1 = first_kill_tick.expect("fixture CM must die to slash #1");
    let t2 = second_kill_tick.expect("fixture Lina must die to slash #2");
    let interval = t2.saturating_sub(t1).max(1);

    // Wait (interval + 2) ticks: one slash check fires with 0 targets at +interval, and
    // 2 ticks (~0.067s, strictly inside Patch 7.26c's 0.15s grace window) later Omnislash
    // must STILL be active so moving Dire Axe into range continues the Omnislash.
    game.wait(interval + 2);
    let still_in_omnislash = game.has_effect(0, EffectId::OMNISLASH);
    let jugg_pos = game.hero(0).pos;
    game.cheat(
        3,
        Cheat::Teleport {
            at: jugg_pos + Vec2::from_ints(120, 0),
        },
    );
    game.wait(interval + 5);

    assert!(
        still_in_omnislash
            && game.has_effect(0, EffectId::OMNISLASH)
            && game.hero(3).hp < axe_hp_before,
        "expected Omnislash (interval={interval}t) to survive a 2-tick (0.067s < 0.15s) empty window and continue slashing Dire Axe (still_active_at_2t={still_in_omnislash}, still_active_after={}, axe_hp={})",
        game.has_effect(0, EffectId::OMNISLASH),
        game.hero(3).hp
    );

    // Upper bound of the 0.15s (5-tick) grace window: teleport Axe far away and wait
    // (interval + 7) ticks (> 0.15s past the missed slash check); Omnislash must now end.
    game.cheat(
        3,
        Cheat::Teleport {
            at: origin + Vec2::from_ints(1500, 0),
        },
    );
    game.wait(interval + 7);
    assert!(
        !game.has_effect(0, EffectId::OMNISLASH),
        "expected Omnislash to end once the 0.15s empty-target grace window expires"
    );
}

// ============================================================================
// S02-21: Shadow Demon Demonic Cleanse is standalone (not Scepter-upgraded)
// ============================================================================

#[test]
fn shadow_demon_demonic_cleanse_does_not_share_scepter_charges_with_demonic_purge() {
    let mut game = Match::duel(HeroId::SHADOW_DEMON, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 11 });
    game.learn_to(0, AbilityId::DEMONIC_PURGE, 2);
    game.give_key(0, "item_aghanims_shard");
    game.give_key(0, "item_ultimate_scepter");
    game.wait(5);
    let purge = game.slot(0, AbilityId::DEMONIC_PURGE);
    let cleanse = game.slot(0, AbilityId::DEMONIC_CLEANSE);

    let purge_charges_before = game.hero(0).abilities[usize::from(purge.0)].charges;
    assert_eq!(
        purge_charges_before, 2,
        "fixture Scepter Demonic Purge must start with 2 charges"
    );

    let self_target = game.target(0, 0);
    game.order(
        0,
        Order::Cast {
            slot: cleanse,
            target: self_target,
        },
    );
    game.wait(15);

    let purge_view = &game.hero(0).abilities[usize::from(purge.0)];
    let cleanse_view = &game.hero(0).abilities[usize::from(cleanse.0)];
    assert_eq!(
        purge_view.charges, 2,
        "expected casting Demonic Cleanse not to consume a Demonic Purge Scepter charge (got {})",
        purge_view.charges
    );
    assert!(
        cleanse_view.charges == 0 && cleanse_view.cooldown_left > 1000,
        "expected Demonic Cleanse to have its own standalone 40s cooldown without shared charges, got charges={}, cooldown_left={}",
        cleanse_view.charges,
        cleanse_view.cooldown_left
    );
}

// ============================================================================
// S02-22: Shadow Demon Disruption targets Spirit Bear; illusions do not freeze Disseminate
// ============================================================================

#[test]
fn shadow_demon_disruption_can_target_spirit_bear() {
    let mut game = Match::duel(HeroId::SHADOW_DEMON, HeroId::LONE_DRUID);
    let disruption = game.learn(0, AbilityId::DISRUPTION);
    let summon = game.slot(1, AbilityId::SPIRIT_BEAR);
    game.order(
        1,
        Order::Cast {
            slot: summon,
            target: Target::None,
        },
    );
    game.wait(25);

    let bear_handle = game.views[0]
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepHero)
        .expect("fixture Dire Spirit Bear visible to Shadow Demon")
        .id;

    let seq = game.send(
        0,
        IssuedOrder::hero(Order::Cast {
            slot: disruption,
            target: Target::Unit(bear_handle),
        }),
    );
    let rejection = game.rejected[0]
        .iter()
        .find(|(id, _)| *id == seq)
        .map(|(_, reason)| *reason);
    assert_eq!(
        rejection, None,
        "expected Disruption to accept Lone Druid's Spirit Bear (Patch 7.41), got rejection {rejection:?}"
    );
}

#[test]
fn shadow_demon_disruption_illusions_do_not_pause_disseminate() {
    let mut game = Match::duel(HeroId::SHADOW_DEMON, HeroId::AXE);
    let disruption = game.learn(0, AbilityId::DISRUPTION);
    let disseminate = game.learn(0, AbilityId::DISSEMINATE);

    let axe_target = game.target(0, 1);
    game.order(
        0,
        Order::Cast {
            slot: disruption,
            target: axe_target,
        },
    );
    // Disruption banish lasts 2.75s (~83 ticks); wait 100 ticks for the 2 illusions to spawn.
    game.wait(100);

    let illusion_handle = game.views[0]
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.is_illusion)
        .expect("fixture Disruption illusion spawned")
        .id;

    game.order(
        0,
        Order::Cast {
            slot: disseminate,
            target: Target::Unit(illusion_handle),
        },
    );
    game.wait(15);

    let ticks_before = game.views[0]
        .unit(illusion_handle)
        .expect("illusion alive")
        .effects
        .iter()
        .find(|e| e.id == EffectId::SHADOW_DEMON_DISSEMINATE)
        .and_then(|e| e.ticks_left)
        .expect("fixture Disseminate must be active on Disruption illusion");

    game.wait(30);
    let ticks_after = game.views[0]
        .unit(illusion_handle)
        .expect("illusion still alive")
        .effects
        .iter()
        .find(|e| e.id == EffectId::SHADOW_DEMON_DISSEMINATE)
        .and_then(|e| e.ticks_left)
        .expect("Disseminate still active after 1s");

    assert_eq!(
        ticks_before.saturating_sub(ticks_after),
        30,
        "expected Disseminate duration on a Disruption illusion to tick down exactly 30 ticks over 30 ticks (before={ticks_before}, after={ticks_after})"
    );
}

// ============================================================================
// S02-23: Slark Saltwater Shiv respects attack cooldown and does not proc on miss
// ============================================================================

#[test]
fn slark_saltwater_shiv_respects_attack_cooldown() {
    let mut game = Match::duel(HeroId::SLARK, HeroId::AXE);
    let shiv = game.learn(0, AbilityId::SALTWATER_SHIV);

    let axe_target = game.target(0, 1);
    let hp_start = game.hero(1).hp;
    game.order(0, Order::Attack { target: axe_target });
    for _ in 0..40 {
        game.wait(1);
        if game.hero(1).hp < hp_start {
            break;
        }
    }
    let hp_after_normal = game.hero(1).hp;
    assert!(
        hp_after_normal < hp_start,
        "fixture Slark must have landed one normal attack to start attack cooldown"
    );

    // Immediately cast Saltwater Shiv while attack cooldown (~1.3s = ~40t) has just started.
    game.order(
        0,
        Order::Cast {
            slot: shiv,
            target: axe_target,
        },
    );
    game.wait(2);

    assert!(
        game.hero(1).hp == hp_after_normal && !game.has_effect(1, EffectId::SALTWATER_SHIV_DEBUFF),
        "expected manual Saltwater Shiv to wait for Slark's attack cooldown + attack point instead of dealing an instant free hit (hp {hp_after_normal} -> {}, debuff={})",
        game.hero(1).hp,
        game.has_effect(1, EffectId::SALTWATER_SHIV_DEBUFF)
    );
}

#[test]
fn slark_saltwater_shiv_does_not_apply_debuff_on_missed_attack() {
    let mut game = Match::duel(HeroId::SLARK, HeroId::TINKER);
    let shiv = game.learn(0, AbilityId::SALTWATER_SHIV);
    let laser = game.learn(1, AbilityId::LASER);

    // Dire Tinker blinds Slark with 100% miss chance via Laser.
    let slark_target = game.target(1, 0);
    game.order(
        1,
        Order::Cast {
            slot: laser,
            target: slark_target,
        },
    );
    game.wait(20);
    assert!(
        game.has_effect(0, EffectId::TINKER_LASER_BLIND),
        "fixture Slark must be 100% blinded by Tinker's Laser"
    );

    let tinker_hp_before = game.hero(1).hp;
    let tinker_id = game.hero(1).id;
    game.events[1].clear();
    let tinker_target = game.target(0, 1);
    game.order(
        0,
        Order::Cast {
            slot: shiv,
            target: tinker_target,
        },
    );
    game.wait(20);

    let tinker_damaged = game.events[1].iter().any(|ev| {
        matches!(
            ev,
            EventKind::Damaged {
                target,
                amount,
                ..
            } if *target == tinker_id && *amount > 0
        )
    });
    assert!(
        !tinker_damaged && game.hero(1).hp >= tinker_hp_before,
        "fixture blinded Saltwater Shiv attack must have missed (no attack damage; hp {} -> {}, damaged={tinker_damaged})",
        tinker_hp_before,
        game.hero(1).hp
    );
    assert!(
        !game.has_effect(1, EffectId::SALTWATER_SHIV_DEBUFF),
        "expected missed Saltwater Shiv attack not to apply SALTWATER_SHIV_DEBUFF"
    );
}

// ============================================================================
// S02-24: Slark Essence Shift permanent Agility steal reduces slain enemy's Agi
// ============================================================================

#[test]
fn slark_essence_shift_permanent_steal_reduces_slain_enemy_agility() {
    let mut game = Match::duel(HeroId::SLARK, HeroId::AXE);
    let base_axe_agi = game.hero(1).attributes.agility;

    game.cheat(
        1,
        Cheat::SetPools {
            health: 1,
            mana: 100,
        },
    );
    let axe_target = game.target(0, 1);
    game.order(0, Order::Attack { target: axe_target });
    for _ in 0..50 {
        game.wait(1);
        if !game.hero_alive(1) {
            break;
        }
    }
    assert!(
        !game.hero_alive(1),
        "fixture Slark must have killed Dire Axe"
    );
    assert!(
        game.has_effect(0, EffectId::ESSENCE_SHIFT_PERMANENT),
        "fixture Slark must have gained a permanent Essence Shift Agility stack"
    );

    game.cheat(1, Cheat::Respawn);
    game.wait(5);
    let after_axe_agi = game.hero(1).attributes.agility;
    assert_eq!(
        after_axe_agi,
        base_axe_agi - Fixed::ONE,
        "expected slain enemy hero to permanently lose 1 Agility to Essence Shift (before={base_axe_agi:?}, after={after_axe_agi:?})"
    );
}

// ============================================================================
// S02-25: Slark Pounce leash must not restrain a Debuff-Immune (BKB) hero
// ============================================================================

#[test]
fn slark_pounce_leash_does_not_hold_debuff_immune_target() {
    let mut game = Match::duel(HeroId::SLARK, HeroId::AXE);
    let pounce = game.learn(0, AbilityId::POUNCE);
    let bkb = game.give_key(1, "item_black_king_bar");
    game.give_key(1, "item_travel_boots");

    // Position Axe directly East of Slark (Slark faces East after brief move).
    let slark_pos = game.hero(0).pos;
    game.cheat(
        1,
        Cheat::Teleport {
            at: slark_pos + Vec2::from_ints(180, 0),
        },
    );
    game.order(
        0,
        Order::Move {
            target: Target::Pos(slark_pos + Vec2::from_ints(100, 0)),
        },
    );
    game.wait(3);
    game.order(
        0,
        Order::Cast {
            slot: pounce,
            target: Target::None,
        },
    );
    for _ in 0..25 {
        game.wait(1);
        if game.has_effect(1, EffectId::POUNCE_LEASH) {
            break;
        }
    }
    assert!(
        game.has_effect(1, EffectId::POUNCE_LEASH),
        "fixture Dire Axe must be leashed by Slark's Pounce"
    );

    let anchor = game.hero(1).pos;
    game.order(
        1,
        Order::Use {
            slot: bkb,
            target: Target::None,
        },
    );
    game.order(
        1,
        Order::Move {
            target: Target::Pos(anchor + Vec2::from_ints(900, 0)),
        },
    );
    // 45 ticks (1.5s) is strictly within Pounce's 2.75s leash duration, yet at 405 MS
    // Axe walks ~600u if unimpeded (>450u), vs clamped inside 400u while leashed.
    game.wait(45);

    assert_ne!(
        game.hero(1).statuses.bits & StatusFlags::DEBUFF_IMMUNE,
        0,
        "fixture Dire Axe must be Debuff-Immune (BKB)"
    );
    assert!(
        game.has_effect(1, EffectId::POUNCE_LEASH),
        "fixture POUNCE_LEASH must still be on Axe during the test window"
    );
    let moved = distance_units(anchor, game.hero(1).pos);
    assert!(
        moved > 450,
        "expected Debuff-Immune (BKB) hero to walk freely beyond Pounce's 400u leash radius, moved only {moved}u"
    );
}

// ============================================================================
// S02-26: Tidehunter Kraken Shell must ignore allied hero damage
// ============================================================================

#[test]
fn tidehunter_kraken_shell_ignores_allied_hero_damage() {
    let mut game = Match::new(&[
        (Team::Radiant, HeroId::TIDEHUNTER),
        (Team::Radiant, HeroId::ORACLE),
        (Team::Dire, HeroId::VENOMANCER),
    ]);
    game.cheat(0, Cheat::Levels { count: 9 });
    game.cheat(1, Cheat::Levels { count: 9 });
    game.learn_to(0, AbilityId::KRAKEN_SHELL, 4); // cleanse threshold = 450
    let flames = game.learn_to(1, AbilityId::PURIFYING_FLAMES, 4); // 360 magic damage
    let gale = game.learn(2, AbilityId::VENOMOUS_GALE);
    game.give_key(0, "item_heart");

    // Dire Venomancer applies Venomous Gale (dispellable debuff, ~50 initial dmg << 450).
    let tide_pos = game.hero(0).pos;
    game.order(
        2,
        Order::Cast {
            slot: gale,
            target: Target::Pos(tide_pos),
        },
    );
    game.wait(20);
    assert!(
        game.has_effect(0, EffectId::VENOMANCER_VENOMOUS_GALE),
        "fixture Tidehunter must wear Venomous Gale before allied Purifying Flames"
    );

    // Allied Oracle hits Tidehunter with 2x L4 Purifying Flames (~540 post-MR allied damage > 450).
    let tide_from_oracle = game.target(1, 0);
    game.order(
        1,
        Order::Cast {
            slot: flames,
            target: tide_from_oracle,
        },
    );
    game.wait(15);
    game.cheat(1, Cheat::Refresh);
    game.order(
        1,
        Order::Cast {
            slot: flames,
            target: tide_from_oracle,
        },
    );
    game.wait(15);

    assert!(
        game.has_effect(0, EffectId::VENOMANCER_VENOMOUS_GALE),
        "expected allied hero damage (Oracle Purifying Flames) not to count toward Kraken Shell's cleanse threshold"
    );
}

// ============================================================================
// S02-27: Venomancer Snakebite deals initial damage again when target attacks
// ============================================================================

#[test]
fn venomancer_snakebite_deals_damage_when_debuffed_target_attacks() {
    let mut game = Match::duel(HeroId::VENOMANCER, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 6 });
    let snakebite = game.learn_to(0, AbilityId::SNAKEBITE, 4); // 130 initial, 40 dps

    let axe_target = game.target(0, 1);
    game.order(
        0,
        Order::Cast {
            slot: snakebite,
            target: axe_target,
        },
    );
    game.wait(15);
    assert!(
        game.has_effect(1, EffectId::VENOMANCER_SNAKEBITE),
        "fixture Dire Axe must wear VENOMANCER_SNAKEBITE"
    );

    let veno_pos = game.hero(0).pos;
    game.cheat(
        1,
        Cheat::Teleport {
            at: veno_pos + Vec2::from_ints(80, 0),
        },
    );
    // Stun Venomancer so he cannot auto-attack Axe while Axe lands a single melee attack.
    game.cheat(
        0,
        Cheat::Stun {
            target: Target::None,
            ticks: 60,
        },
    );
    game.wait(2);

    // Measure Axe's HP loss across his single melee attack while under L4 Snakebite.
    let hp_before = game.hero(1).hp;
    let veno_target = game.target(1, 0);
    let veno_hp_before = game.hero(0).hp;
    game.order(
        1,
        Order::Attack {
            target: veno_target,
        },
    );
    let mut axe_attacked = false;
    for _ in 0..40 {
        game.wait(1);
        if game.hero(0).hp < veno_hp_before {
            axe_attacked = true;
            game.order(
                1,
                Order::Move {
                    target: Target::None,
                },
            );
            game.wait(2);
            break;
        }
    }
    assert!(
        axe_attacked,
        "fixture Snakebitten Dire Axe must have landed an attack on Venomancer"
    );

    // L4 Snakebite DoT is 40 dps (~30 post-MR/sec), while on-attack re-trigger is 130 raw (~97 post-MR).
    let axe_id = game.hero(1).id;
    let max_snakebite_hit = game.events[1]
        .iter()
        .filter_map(|ev| match ev {
            EventKind::Damaged {
                target,
                inflictor: Some(bota_proto::Inflictor::Ability(AbilityId::SNAKEBITE)),
                amount,
                ..
            } if *target == axe_id => Some(*amount),
            _ => None,
        })
        .max()
        .unwrap_or(0);
    let hp_loss = hp_before - game.hero(1).hp;
    assert!(
        max_snakebite_hit >= 80 && hp_loss >= 80,
        "expected attacking while under L4 Snakebite to emit a 130 raw (~95 post-MR) SNAKEBITE re-trigger hit, got max_hit={max_snakebite_hit}, hp_loss={hp_loss}"
    );
}

// ============================================================================
// S02-28: Venomancer Noxious Plague (non-lethal initial hit, full debuff spread,
//         re-infection preserves remaining duration)
// ============================================================================

#[test]
fn venomancer_noxious_plague_initial_impact_is_non_lethal() {
    let mut game = Match::duel(HeroId::VENOMANCER, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 5 });
    let plague = game.learn(0, AbilityId::NOXIOUS_PLAGUE);

    game.cheat(
        1,
        Cheat::SetPools {
            health: 1,
            mana: 100,
        },
    );
    let axe_target = game.target(0, 1);
    game.order(
        0,
        Order::Cast {
            slot: plague,
            target: axe_target,
        },
    );
    game.wait(20);

    assert!(
        game.hero_alive(1),
        "expected Noxious Plague initial impact damage to be non-lethal (Patch 7.41), but Dire Axe died"
    );
}

#[test]
fn venomancer_noxious_plague_spread_copies_venomous_gale_and_poison_sting() {
    let mut game = Match::new(&[
        (Team::Radiant, HeroId::VENOMANCER),
        (Team::Dire, HeroId::AXE),
        (Team::Dire, HeroId::SVEN),
    ]);
    game.cheat(0, Cheat::Levels { count: 5 });
    let gale = game.learn(0, AbilityId::VENOMOUS_GALE);
    let plague = game.learn(0, AbilityId::NOXIOUS_PLAGUE);
    game.give_key(1, "item_heart");
    game.give_key(2, "item_heart");

    // Place Dire Sven 400u behind Dire Axe so Gale hits only Axe (we aim Gale away from Sven).
    let origin = game.hero(0).pos;
    game.cheat(
        1,
        Cheat::Teleport {
            at: origin + Vec2::from_ints(160, 0),
        },
    );
    game.cheat(
        2,
        Cheat::Teleport {
            at: origin + Vec2::from_ints(160, 420),
        },
    );
    game.wait(5);

    // Apply Poison Sting (1 attack), Venomous Gale (aimed East, missing Sven to the North),
    // and Noxious Plague to Dire Axe.
    let axe_target = game.target(0, 1);
    game.order(0, Order::Attack { target: axe_target });
    for _ in 0..40 {
        game.wait(1);
        if game.has_effect(1, EffectId::VENOMANCER_POISON_STING) {
            break;
        }
    }
    game.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    game.order(
        0,
        Order::Cast {
            slot: gale,
            target: Target::Pos(origin + Vec2::from_ints(600, 0)),
        },
    );
    game.wait(20);
    game.order(
        0,
        Order::Cast {
            slot: plague,
            target: axe_target,
        },
    );
    game.wait(20);

    assert!(
        game.has_effect(1, EffectId::VENOMANCER_POISON_STING)
            && game.has_effect(1, EffectId::VENOMANCER_VENOMOUS_GALE)
            && game.has_effect(1, EffectId::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS),
        "fixture Dire Axe must hold Poison Sting, Venomous Gale, and Noxious Plague"
    );
    assert!(
        !game.has_effect(2, EffectId::VENOMANCER_VENOMOUS_GALE)
            && !game.has_effect(2, EffectId::VENOMANCER_POISON_STING),
        "fixture Dire Sven must not have Gale or Poison Sting before spread"
    );

    // Wait past Noxious Plague's 4s (120 tick) duration so it expires and spreads to Sven.
    game.wait(130);
    assert!(
        game.has_effect(2, EffectId::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY),
        "fixture Noxious Plague must have spread from Axe to nearby Sven"
    );
    assert!(
        game.has_effect(2, EffectId::VENOMANCER_VENOMOUS_GALE)
            && game.has_effect(2, EffectId::VENOMANCER_POISON_STING),
        "expected Noxious Plague spread to carry Venomous Gale and Poison Sting to Sven (gale={}, sting={})",
        game.has_effect(2, EffectId::VENOMANCER_VENOMOUS_GALE),
        game.has_effect(2, EffectId::VENOMANCER_POISON_STING)
    );
}

#[test]
fn venomancer_noxious_plague_reinfection_preserves_remaining_duration() {
    let mut game = Match::duel(HeroId::VENOMANCER, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 5 });
    let plague = game.learn(0, AbilityId::NOXIOUS_PLAGUE);
    game.give_key(1, "item_heart");

    let axe_target = game.target(0, 1);
    game.order(
        0,
        Order::Cast {
            slot: plague,
            target: axe_target,
        },
    );
    game.wait(20);
    assert!(
        game.has_effect(1, EffectId::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY),
        "fixture Dire Axe must be infected by first Noxious Plague"
    );

    // Let 2.5 seconds (75 ticks) elapse so remaining duration drops below ~45 ticks.
    game.wait(75);
    let remaining_before = game
        .effect_ticks_left(1, EffectId::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY)
        .expect("Noxious Plague still active before recast");
    assert!(
        remaining_before < 60,
        "fixture remaining Noxious Plague duration must be <60 ticks, got {remaining_before}"
    );

    // Refresh and recast Noxious Plague on the already-infected hero.
    game.cheat(0, Cheat::Refresh);
    game.order(
        0,
        Order::Cast {
            slot: plague,
            target: axe_target,
        },
    );
    game.wait(20);

    let remaining_after = game
        .effect_ticks_left(1, EffectId::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY)
        .unwrap_or(0);
    assert!(
        remaining_after <= remaining_before.saturating_sub(15),
        "expected re-applying Noxious Plague to keep the original countdown ticking (before={remaining_before}, after={remaining_after})"
    );
}

// ============================================================================
// S02-29: Venomancer Poison Sting DoT must not break Blink Dagger or Salve
// ============================================================================

#[test]
fn venomancer_poison_sting_does_not_break_blink_dagger_or_healing_salve() {
    let mut game = Match::duel(HeroId::VENOMANCER, HeroId::AXE);
    let blink = game.give_key(1, "item_blink");
    let salve = game.give_key(1, "item_flask");

    // Venomancer lands 1 attack to apply Poison Sting (5.0s = 150 ticks at L1).
    let axe_target = game.target(0, 1);
    game.order(0, Order::Attack { target: axe_target });
    for _ in 0..40 {
        game.wait(1);
        if game.has_effect(1, EffectId::VENOMANCER_POISON_STING) {
            break;
        }
    }
    game.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    assert!(
        game.has_effect(1, EffectId::VENOMANCER_POISON_STING),
        "fixture Dire Axe must have VENOMANCER_POISON_STING"
    );

    // Wait past 3.0s Blink damage mute from the initial attack hit, then wait for one Poison
    // Sting tick to fire so we cast Healing Salve cleanly between ticks.
    game.wait(92);
    let mut prev_hp = game.hero(1).hp;
    for _ in 0..35 {
        game.wait(1);
        let cur = game.hero(1).hp;
        if cur < prev_hp {
            break;
        }
        prev_hp = cur;
    }
    assert!(
        game.has_effect(1, EffectId::VENOMANCER_POISON_STING),
        "fixture Poison Sting must still be active after Blink's 3s attack mute expires"
    );
    game.cheat(
        1,
        Cheat::SetPools {
            health: 50,
            mana: 100,
        },
    );
    let axe_self = game.target(1, 1);
    game.order(
        1,
        Order::Use {
            slot: salve,
            target: axe_self,
        },
    );
    game.wait(2);
    assert!(
        game.has_effect(1, EffectId::MENDING),
        "fixture Healing Salve (MENDING) must apply cleanly between Poison Sting ticks"
    );

    game.wait(40);

    let blink_item = game.hero(1).items[usize::from(blink.0)].expect("blink held");
    let blink_cd = blink_item.cooldown_left.max(blink_item.mute_left);
    let has_salve = game.has_effect(1, EffectId::MENDING);
    assert!(
        blink_cd == 0 && has_salve,
        "expected Poison Sting DoT not to break Blink Dagger or Healing Salve (blink_cd={blink_cd}, salve_active={has_salve})"
    );
}
