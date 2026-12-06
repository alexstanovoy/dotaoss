//! Parity review v4 (part 05) failing (RED) deterministic gameplay E2E regressions.
//!
//! Each test proves a real Dota 7.42a (build 6997) gameplay or infrastructure defect
//! through `LocalMatch`, real player orders, `Cheat`, and `bota_replay::TeamProjector`.

mod common;

use bota_core::{DOTA_ID, NEUTRAL_CRAFTING, NeutralAbility, NeutralKind, item_by_key, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, DamageKind, EffectId, EntityId, EventKind, Fixed, HeroId,
    Inflictor, ItemId, ItemSlot, MatchInfo, ModifierSpec, Order, OutgoingOrder, RejectReason,
    ServerMsg, SlotId, TalentSlot, Target, Team, UnitKind, UnitView, Vec2, WorldView,
};
use bota_server::{game::OrderDelay, local::LocalMatch};

const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

struct Match {
    game: LocalMatch,
    info: MatchInfo,
    views: Vec<WorldView>,
    events: Vec<Vec<(u32, EventKind)>>,
}

impl Match {
    fn new(picks: &[(Team, HeroId)]) -> Self {
        Self::start(picks, None, [7u8; 32])
    }

    fn duel(radiant: HeroId, dire: HeroId) -> Self {
        Self::new(&[(Team::Radiant, radiant), (Team::Dire, dire)])
    }

    fn start(picks: &[(Team, HeroId)], neutral_seed: Option<u8>, master_key: [u8; 32]) -> Self {
        let teams: Vec<_> = picks.iter().map(|&(team, _)| team).collect();
        let mut config = common::match_config(DOTA_ID, &teams);
        config.immortal_heroes = false;
        config.master_key = master_key;
        if let Some(seed) = neutral_seed {
            config.neutral_items = true;
            config.master_key = [seed; 32];
        }
        for (pick, &(_, hero)) in config.picks.iter_mut().zip(picks) {
            pick.hero = hero;
        }
        let info = config.info();
        let delays = vec![OrderDelay::NONE; picks.len()];
        let (game, opening) = LocalMatch::new(&config, &delays).expect("start a local match");
        let mut scenario = Self {
            game,
            info,
            views: vec![WorldView::default(); picks.len()],
            events: vec![Vec::new(); picks.len()],
        };
        assert_eq!(scenario.record(opening), None, "fixture opening");
        scenario.cheat(0, Cheat::CreepSpawning { on: false });
        for seat in 0..picks.len() {
            scenario.place(seat, ARENA + Vec2::from_ints(200 * seat as i32, 0));
        }
        scenario.wait(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
        scenario
    }

    fn record(&mut self, streams: Vec<Vec<ServerMsg>>) -> Option<(usize, RejectReason)> {
        let mut rejected = None;
        for (seat, stream) in streams.into_iter().enumerate() {
            for message in stream {
                match message {
                    ServerMsg::Snapshot { view } => self.views[seat] = view,
                    ServerMsg::Events { tick, events } => {
                        self.events[seat].extend(events.into_iter().map(|event| (tick, event)));
                    }
                    ServerMsg::OrderRejected { reason, .. } => {
                        assert!(
                            rejected.replace((seat, reason)).is_none(),
                            "fixture expected at most one order rejection"
                        );
                    }
                    _ => {}
                }
            }
        }
        rejected
    }

    fn order(&mut self, seat: usize, order: Order) {
        self.order_unit(seat, None, order);
    }

    fn order_unit(&mut self, seat: usize, unit: Option<EntityId>, order: Order) {
        assert_eq!(
            self.submit(seat, unit, order),
            None,
            "fixture order {order:?} rejected"
        );
    }

    fn submit(
        &mut self,
        seat: usize,
        unit: Option<EntityId>,
        order: Order,
    ) -> Option<(usize, RejectReason)> {
        let tick = self.game.tick();
        let sent = [OutgoingOrder {
            seq: tick,
            seen: tick,
            unit,
            order,
            queue: false,
        }];
        let mut orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
        orders[seat] = &sent;
        let streams = self.game.step(&orders).expect("step with order");
        self.record(streams)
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

    fn hold_all(&mut self) {
        for seat in 0..self.views.len() {
            self.order(
                seat,
                Order::Move {
                    target: Target::None,
                },
            );
        }
    }

    fn wait(&mut self, ticks: u32) {
        let orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
        for _ in 0..ticks {
            let streams = self.game.step(&orders).expect("idle tick");
            assert_eq!(self.record(streams), None, "fixture idle tick");
        }
    }

    fn wait_for(&mut self, max_ticks: u32, mut pred: impl FnMut(&Self) -> bool) -> bool {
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

    fn hero(&self, seat: usize) -> &UnitView {
        let side = &self.views[seat];
        let unit = side
            .player(SlotId(seat as u8))
            .and_then(|player| player.unit)
            .expect("own hero handle");
        side.unit(unit).expect("own living hero")
    }

    fn handle(&self, viewer: usize, seat: usize) -> EntityId {
        let hero = self.game.hero_of(seat).expect("seat hero");
        self.game.handle_of(viewer, hero).expect("visible hero")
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

    fn unit_slot(&self, seat: usize, unit: EntityId, ability: AbilityId) -> AbilitySlot {
        let view = self.views[seat].unit(unit).expect("unit visible to owner");
        let index = view
            .abilities
            .iter()
            .position(|entry| entry.id == ability)
            .unwrap_or_else(|| panic!("unit {unit:?} lacks {ability:?}"));
        AbilitySlot(index as u8)
    }

    fn learn(&mut self, seat: usize, ability: AbilityId) {
        let slot = self.slot(seat, ability);
        self.cheat(seat, Cheat::LearnAbility { slot: slot.0 });
    }

    fn learn_to(&mut self, seat: usize, ability: AbilityId, level: u8) {
        for _ in 0..level {
            self.learn(seat, ability);
        }
    }

    fn cast(&mut self, seat: usize, ability: AbilityId, target: Target) {
        let slot = self.slot(seat, ability);
        self.order(seat, Order::Cast { slot, target });
    }

    fn cast_unit(&mut self, seat: usize, unit: EntityId, ability: AbilityId, target: Target) {
        let slot = self.unit_slot(seat, unit, ability);
        self.order_unit(seat, Some(unit), Order::Cast { slot, target });
    }

    fn give(&mut self, seat: usize, item: ItemId) -> ItemSlot {
        let before: Vec<bool> = self.hero(seat).items.iter().map(Option::is_some).collect();
        self.cheat(seat, Cheat::Item { item });
        let index = self
            .hero(seat)
            .items
            .iter()
            .enumerate()
            .find(|&(i, entry)| {
                !before.get(i).copied().unwrap_or(false) && entry.is_some_and(|e| e.id == item)
            })
            .or_else(|| {
                self.hero(seat)
                    .items
                    .iter()
                    .enumerate()
                    .rev()
                    .find(|&(_, entry)| entry.is_some_and(|e| e.id == item))
            })
            .map(|(i, _)| i)
            .unwrap_or_else(|| panic!("seat {seat} lacks {item:?}"));
        ItemSlot(index as u8)
    }

    fn give_key(&mut self, seat: usize, key: &str) -> ItemSlot {
        let item = item_by_key(key).unwrap_or_else(|| panic!("unknown item key {key}"));
        self.give(seat, item)
    }

    fn use_item(&mut self, seat: usize, slot: ItemSlot, target: Target) {
        self.order(seat, Order::Use { slot, target });
    }
}

fn has_effect(unit: &UnitView, id: EffectId) -> bool {
    unit.effects.iter().any(|e| e.id == id)
}

fn ability_damage_since(
    events: &[(u32, EventKind)],
    since: u32,
    ability: AbilityId,
    target: EntityId,
) -> i32 {
    events
        .iter()
        .filter_map(|&(tick, ref event)| match *event {
            EventKind::Damaged {
                inflictor: Some(Inflictor::Ability(by)),
                target: on,
                amount,
                ..
            } if tick >= since && by == ability && on == target => Some(amount),
            _ => None,
        })
        .sum()
}

// ============================================================================
// S05-01 — Ancient Apparition: Ice Blast must not shatter illusions
// ============================================================================

#[test]
fn s05_01_ice_blast_does_not_shatter_illusions() {
    let mut game = Match::duel(HeroId::ANCIENT_APPARITION, HeroId::NAGA_SIREN);
    game.cheat(0, Cheat::Levels { count: 17 });
    game.cheat(1, Cheat::Levels { count: 17 });
    game.learn_to(0, AbilityId::ICE_BLAST, 3);
    game.learn_to(1, AbilityId::MIRROR_IMAGE, 1);

    let target_pos = ARENA + Vec2::from_ints(400, 0);
    game.place(0, ARENA);
    game.place(1, target_pos);
    game.cast(1, AbilityId::MIRROR_IMAGE, Target::None);
    assert!(
        game.wait_for(60, |g| {
            g.views[1]
                .units
                .iter()
                .any(|u| u.team == Team::Dire && u.is_illusion)
        }),
        "fixture must spawn a Dire Mirror Image illusion"
    );

    let illusion = game.views[1]
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.is_illusion)
        .expect("Dire Mirror Image illusion")
        .id;
    let illusion_pos = game.views[1].unit(illusion).expect("illusion").pos;

    // Move real Naga away so Ice Blast only impacts the illusion cleanly.
    game.place(1, ARENA + Vec2::from_ints(1800, 0));
    game.order_unit(
        1,
        Some(illusion),
        Order::Move {
            target: Target::None,
        },
    );

    // Bring illusion down below the 12% shatter threshold (but alive with > 30 HP).
    let max_hp = game.views[1].unit(illusion).expect("illusion").max_hp;
    assert!(
        max_hp / 10 > 40,
        "fixture illusion max_hp too low: {max_hp}"
    );
    game.order_unit(
        1,
        Some(illusion),
        Order::Cheat {
            cheat: Cheat::SetPools {
                health: 11,
                mana: 100,
            },
        },
    );
    // Keep illusion tanky against base impact damage by giving it high magic resistance.
    game.order_unit(
        1,
        Some(illusion),
        Order::Cheat {
            cheat: Cheat::ApplyModifier {
                target: Target::None,
                spec: ModifierSpec {
                    magic_resist: 9_800,
                    ..ModifierSpec::NOMINAL
                },
                ticks: 300,
            },
        },
    );
    let hp_before = game.views[1].unit(illusion).expect("illusion").hp;
    assert!(
        hp_before > 30 && i64::from(hp_before) * 100 <= i64::from(max_hp) * 12,
        "fixture must place illusion alive below the 12% shatter threshold: {hp_before}/{max_hp}"
    );

    // Launch Ice Blast toward illusion (400u away, tracer moves 1500 u/s = 50 u/tick -> 8 ticks).
    let since = game.game.tick();
    game.cast(0, AbilityId::ICE_BLAST, Target::Pos(illusion_pos));
    game.wait(8);
    game.cast(0, AbilityId::ICE_BLAST_RELEASE, Target::None);
    game.wait(40);

    // Sanity: Ice Blast must actually have impacted the illusion.
    let hit_illusion = game.events[1].iter().any(|&(tick, ref ev)| {
        tick >= since
            && matches!(
                ev,
                EventKind::Damaged {
                    inflictor: Some(Inflictor::Ability(AbilityId::ICE_BLAST)),
                    target,
                    ..
                } if *target == illusion
            )
    });
    assert!(
        hit_illusion,
        "fixture Ice Blast must impact the Dire illusion"
    );

    // Build 6997 abilities_english.txt: "The shatter effect doesn't work on illusions."
    let shattered = game.events[1].iter().any(|&(tick, ref ev)| {
        tick >= since
            && matches!(
                ev,
                EventKind::Damaged {
                    inflictor: Some(Inflictor::Ability(AbilityId::ICE_BLAST)),
                    target,
                    kind: DamageKind::Pure,
                    removal: true,
                    ..
                } if *target == illusion
            )
    });
    assert!(
        !shattered && game.views[1].unit(illusion).is_some(),
        "Ice Blast must not shatter illusions (shattered={shattered}, alive={})",
        game.views[1].unit(illusion).is_some()
    );
}

// ============================================================================
// S05-02 — Ancient Apparition: Ice Vortex must not drag enemies toward center
// ============================================================================

#[test]
fn s05_02_ice_vortex_does_not_drag_enemies_toward_center() {
    let mut game = Match::duel(HeroId::ANCIENT_APPARITION, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 7 });
    game.learn_to(0, AbilityId::ICE_VORTEX, 4);

    let vortex_center = ARENA + Vec2::from_ints(200, 0);
    let axe_start = vortex_center + Vec2::from_ints(150, 0);
    game.place(0, ARENA);
    game.place(1, axe_start);
    game.hold_all();
    let axe_before = game.hero(1).pos;

    game.cast(0, AbilityId::ICE_VORTEX, Target::Pos(vortex_center));
    game.wait(30);

    assert!(
        has_effect(game.hero(1), EffectId::ICE_VORTEX),
        "fixture Axe must stand inside Ice Vortex"
    );
    let axe_after = game.hero(1).pos;
    // Dota 7.42a Ice Vortex slows, reduces magic resistance, and deals DoT — it never drags.
    assert_eq!(
        axe_after, axe_before,
        "Ice Vortex must not drag stationary enemies toward its center (moved from {axe_before:?} to {axe_after:?})"
    );
}

// ============================================================================
// S05-03 — Ancient Apparition: L25 450 AoE Cold Feet must not trigger Linken's
// ============================================================================

#[test]
fn s05_03_aoe_cold_feet_talent_does_not_trigger_linkens_sphere() {
    let mut game = Match::duel(HeroId::ANCIENT_APPARITION, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 24 });
    game.learn_to(0, AbilityId::COLD_FEET, 4);
    // TalentSlot(7): special_bonus_unique_ancient_apparition_1 (450 AoE Cold Feet)
    game.order(
        0,
        Order::LearnTalent {
            talent: TalentSlot(7),
        },
    );
    let linkens_slot = game.give_key(1, "item_sphere");

    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(300, 0));
    game.hold_all();
    let axe = game.handle(0, 1);

    // Cast AoE Cold Feet directly on the Linken's Sphere hero.
    game.cast(0, AbilityId::COLD_FEET, Target::Unit(axe));
    game.wait(15);

    let linkens_cd = game.hero(1).items[usize::from(linkens_slot.0)]
        .expect("Linken's Sphere")
        .cooldown_left;
    assert!(
        has_effect(game.hero(1), EffectId::COLD_FEET) && linkens_cd == 0,
        "L25 450 AoE Cold Feet must bypass Linken's Sphere (cold_feet={}, linkens_cd={linkens_cd})",
        has_effect(game.hero(1), EffectId::COLD_FEET)
    );
}

// ============================================================================
// S05-04 — Brewmaster: Scepter Brewlings must receive Brewed Up bonus
// ============================================================================

#[test]
fn s05_04_scepter_primal_split_brewlings_receive_brewed_up_bonus() {
    let mut game = Match::duel(HeroId::BREWMASTER, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 17 });
    game.learn_to(0, AbilityId::DRUNKEN_BRAWLER, 4);
    game.learn_to(0, AbilityId::PRIMAL_SPLIT, 3);
    game.cheat(0, Cheat::ToggleUpgrade { scepter: true });

    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(600, 0));
    game.cast(0, AbilityId::PRIMAL_SPLIT, Target::None);
    assert!(
        game.wait_for(60, |g| {
            g.views[0].units.iter().any(|u| {
                u.team == Team::Radiant
                    && u.abilities.iter().any(|a| a.id == AbilityId::HURL_BOULDER)
            })
        }),
        "fixture must spawn Earth Brewling"
    );

    // Scepter Earth Brewling (lv4): base armor 9 + Earth Stance (rank 4: +9 armor, Brewed Up 2.5x -> +22.5 -> 31.5 total).
    // Without Brewed Up, Earth Brewling only gets +9 armor (18 total).
    let earth = game.views[0]
        .units
        .iter()
        .find(|u| {
            u.team == Team::Radiant && u.abilities.iter().any(|a| a.id == AbilityId::HURL_BOULDER)
        })
        .expect("Earth Brewling");

    assert_eq!(
        earth.armor,
        Fixed::from_ratio(63, 2),
        "Scepter Earth Brewling must receive exact Brewed Up rank-4 Earth Stance armor (9 + 22.5 = 31.5), got {:?}",
        earth.armor
    );
}

// ============================================================================
// S05-05 — Brewmaster: Scepter Primal Split Cancel starts on 3s cooldown
// ============================================================================

#[test]
fn s05_05_scepter_primal_split_cancel_starts_with_three_second_cooldown() {
    let mut game = Match::duel(HeroId::BREWMASTER, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 17 });
    game.learn_to(0, AbilityId::PRIMAL_SPLIT, 3);
    game.cheat(0, Cheat::ToggleUpgrade { scepter: true });

    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(600, 0));
    game.cast(0, AbilityId::PRIMAL_SPLIT, Target::None);
    // Primal Split cast point (0.65s) + split duration (0.6s) = 38 ticks. Wait right until Brewlings appear.
    let spawned = game.wait_for(60, |g| {
        g.views[0].units.iter().any(|u| {
            u.team == Team::Radiant
                && u.abilities
                    .iter()
                    .any(|a| a.id == AbilityId::PRIMAL_SPLIT_CANCEL)
        })
    });
    assert!(
        spawned,
        "fixture must spawn Scepter Brewlings with PRIMAL_SPLIT_CANCEL"
    );

    let cancel = game.views[0]
        .units
        .iter()
        .find_map(|u| {
            (u.team == Team::Radiant)
                .then(|| {
                    u.abilities
                        .iter()
                        .find(|a| a.id == AbilityId::PRIMAL_SPLIT_CANCEL)
                })
                .flatten()
        })
        .expect("PRIMAL_SPLIT_CANCEL on Brewling");

    // Build 6997 KV & patch 7.41c: Primal Split Cancel has a 3.0s (90-tick) initial cooldown.
    assert!(
        (88..=90).contains(&cancel.cooldown_left),
        "Scepter Primal Split Cancel must start on its exact 3s (90 tick) cooldown, got {}",
        cancel.cooldown_left
    );
}

// ============================================================================
// S05-06 — Brewmaster: Fire Brewling crit must inherit L25 1.5x stance talent
// ============================================================================

#[test]
fn s05_06_fire_brewling_crit_inherits_brewmaster_level_25_stance_talent() {
    let mut game = Match::duel(HeroId::BREWMASTER, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 24 });
    game.cheat(1, Cheat::Levels { count: 24 });
    game.learn_to(0, AbilityId::DRUNKEN_BRAWLER, 4);
    game.learn_to(0, AbilityId::PRIMAL_SPLIT, 3);
    // TalentSlot(7): special_bonus_unique_brewmaster_drunken_brawler_stance_bonus (1.5x stance bonuses)
    game.order(
        0,
        Order::LearnTalent {
            talent: TalentSlot(7),
        },
    );

    // Give Axe massive HP so Fire Brewling can attack long enough to land both normal and crit hits.
    for _ in 0..4 {
        game.give_key(1, "item_heart");
    }
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(150, 0));
    game.hold_all();
    let axe_handle = game.handle(0, 1);

    game.cast(0, AbilityId::PRIMAL_SPLIT, Target::None);
    assert!(
        game.wait_for(60, |g| {
            g.views[0].units.iter().any(|u| {
                u.team == Team::Radiant
                    && u.abilities
                        .iter()
                        .any(|a| a.id == AbilityId::PERMANENT_IMMOLATION)
            })
        }),
        "fixture must spawn Fire Brewling"
    );

    let fire = game.views[0]
        .units
        .iter()
        .find(|u| {
            u.team == Team::Radiant
                && u.abilities
                    .iter()
                    .any(|a| a.id == AbilityId::PERMANENT_IMMOLATION)
        })
        .expect("Fire Brewling")
        .id;

    // Move other brewlings away so only Fire Brewling attacks Axe.
    let other_brewlings: Vec<EntityId> = game.views[0]
        .units
        .iter()
        .filter(|u| u.team == Team::Radiant && u.id != fire && u.kind == UnitKind::CreepHero)
        .map(|u| u.id)
        .collect();
    for b in other_brewlings {
        game.order_unit(
            0,
            Some(b),
            Order::Move {
                target: Target::Pos(ARENA + Vec2::from_ints(-1200, 0)),
            },
        );
    }

    let since = game.game.tick();
    game.order_unit(
        0,
        Some(fire),
        Order::Attack {
            target: Target::Unit(axe_handle),
        },
    );
    let mut normal_dmg = None;
    let mut normal_hits = 0usize;
    let mut crit_dmg = None;
    let mut scanned = game.events[0].len();
    for _ in 0..520 {
        game.wait(1);
        let events = &game.events[0];
        for &(tick, ref ev) in &events[scanned..] {
            if tick < since {
                continue;
            }
            if let EventKind::Damaged {
                source: Some(src),
                target,
                amount,
                kind: DamageKind::Physical,
                critical,
                ..
            } = *ev
                && src == fire
                && target == axe_handle
            {
                if critical {
                    crit_dmg.get_or_insert(amount);
                } else {
                    normal_hits += 1;
                    normal_dmg.get_or_insert(amount);
                }
            }
        }
        scanned = events.len();
        if normal_hits >= 10 && crit_dmg.is_some() {
            break;
        }
    }
    assert!(
        normal_hits >= 10,
        "fixture Fire Brewling must land at least 10 attacks on Axe (landed {normal_hits})"
    );
    let normal = normal_dmg.expect("normal attack damage");
    // Fire Brewling carries Fire Stance (20% PRD crit: guaranteed within 18 swings, ~20 swings in 520t)
    // AND must inherit Brewmaster's L25 1.5x stance talent (180% -> 270% crit).
    let crit = crit_dmg.unwrap_or_else(|| {
        panic!(
            "Fire Brewling must crit via Drunken Brawler Fire Stance (landed {normal_hits} normal attacks, 0 crits)"
        )
    });
    assert!(
        crit * 100 >= normal * 240 && crit * 100 <= normal * 300,
        "Fire Brewling crit with L25 1.5x stance talent must be 270% of normal damage (got crit={crit}, normal={normal})"
    );
}

// ============================================================================
// S05-07 — Brewmaster: Storm Brewling Dispel Magic must dispel Cyclone target
// ============================================================================

#[test]
fn s05_07_storm_brewling_dispel_magic_dispels_invulnerable_cyclone_target() {
    let mut game = Match::duel(HeroId::BREWMASTER, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 17 });
    game.learn_to(0, AbilityId::PRIMAL_SPLIT, 3);

    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(250, 0));
    game.hold_all();
    let axe = game.handle(0, 1);

    game.cast(0, AbilityId::PRIMAL_SPLIT, Target::None);
    assert!(
        game.wait_for(60, |g| {
            g.views[0].units.iter().any(|u| {
                u.team == Team::Radiant
                    && u.abilities.iter().any(|a| a.id == AbilityId::STORM_CYCLONE)
            })
        }),
        "fixture must spawn Storm Brewling"
    );

    let storm = game.views[0]
        .units
        .iter()
        .find(|u| {
            u.team == Team::Radiant && u.abilities.iter().any(|a| a.id == AbilityId::STORM_CYCLONE)
        })
        .expect("Storm Brewling")
        .id;

    // Cyclone enemy Axe (makes Axe invulnerable for 5 seconds).
    game.cast_unit(0, storm, AbilityId::STORM_CYCLONE, Target::Unit(axe));
    assert!(
        game.wait_for(30, |g| has_effect(g.hero(1), EffectId::STORM_CYCLONE)),
        "fixture Axe must be lifted by Storm Cyclone"
    );
    let axe_pos = game.hero(1).pos;

    // Cast Storm Brewling's Dispel Magic on the cycloned Axe.
    game.cast_unit(0, storm, AbilityId::DISPEL_MAGIC, Target::Pos(axe_pos));
    game.wait(25);

    // Build 6997 abilities_english.txt: Dispel Magic "Can be cast on invulnerable units."
    assert!(
        !has_effect(game.hero(1), EffectId::STORM_CYCLONE),
        "Storm Brewling's Dispel Magic must dispel invulnerable Storm Cyclone targets"
    );
}

// ============================================================================
// S05-08 — Brewmaster: Extending Brewed Up must defer the 9s Hangover cooldown
// ============================================================================

#[test]
fn s05_08_drunken_brawler_brewed_up_extension_defers_hangover_start() {
    let mut game = Match::duel(HeroId::BREWMASTER, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 11 });
    game.learn_to(0, AbilityId::DRUNKEN_BRAWLER, 4);
    game.learn_to(0, AbilityId::THUNDER_CLAP, 4);
    game.learn_to(0, AbilityId::CINDER_BREW, 1);

    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(1200, 0));
    game.hold_all();
    game.wait(2);

    // Earth Stance (rank 4): +9 armor unbrewed, +22.5 armor (+13.5 delta) while Brewed Up.
    let armor_unbrewed = game.hero(0).armor.to_int();

    // 1) Cast Thunder Clap -> triggers 5s (150t) Brewed Up.
    game.cast(0, AbilityId::THUNDER_CLAP, Target::None);
    assert!(
        game.wait_for(25, |g| g.hero(0).armor.to_int() >= armor_unbrewed + 12),
        "fixture Thunder Clap must trigger Brewed Up (+13.5 Earth armor)"
    );
    let brew_started_at = game.game.tick();

    // 2) Cast Cinder Brew while Brewed Up -> extends Brewed Up by +2s (+60t) to 7s (210t) total.
    game.wait(30);
    game.cast(
        0,
        AbilityId::CINDER_BREW,
        Target::Pos(ARENA + Vec2::from_ints(300, 0)),
    );
    game.wait(15);

    // Wait for Brewed Up to expire and verify the extension actually pushed expiry past 6.5s.
    assert!(
        game.wait_for(220, |g| g.hero(0).armor.to_int() <= armor_unbrewed),
        "fixture extended Brewed Up must eventually expire"
    );
    let brew_ended_at = game.game.tick();
    assert!(
        (205..=215).contains(&(brew_ended_at - brew_started_at)),
        "fixture Cinder Brew must extend Brewed Up duration to 7.0s (210t), lasted {}t",
        brew_ended_at - brew_started_at
    );

    // 3) Build 6997 abilities_english.txt: "After Brewed Up expires, he is hungover and cannot Brew Up again for 9s."
    //    "The cooldown starts when the effect ends."
    // Wait 7.5s (225t) after expiry: strictly INSIDE the 9s (270t) Hangover, yet strictly PAST the unshifted
    // 5s + 9s = 14s (420t) stale hangover deadline from the initial cast.
    game.wait(225);
    game.cast(0, AbilityId::THUNDER_CLAP, Target::None);
    game.wait(20);

    let armor_after = game.hero(0).armor.to_int();
    assert!(
        armor_after <= armor_unbrewed + 1,
        "Brewmaster must remain Hungover 7.5s after extended Brewed Up ended (9s hangover), not Brew Up again (unbrewed={armor_unbrewed}, after={armor_after})"
    );
}

// ============================================================================
// S05-09 — Nature's Prophet: Treants must not be capped at 12
// ============================================================================

#[test]
fn s05_09_natures_prophet_treants_are_not_capped_at_twelve() {
    let mut game = Match::duel(HeroId::FURION, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 24 });
    game.learn_to(0, AbilityId::FORCE_OF_NATURE, 4);
    // TalentSlot(4): special_bonus_unique_furion_force_of_nature_treants (+2 Treants -> 7 per cast)
    game.order(
        0,
        Order::LearnTalent {
            talent: TalentSlot(4),
        },
    );
    let refresher = game.give_key(0, "item_refresher");

    // Pick a dense forest cluster on the real Dota map with >= 14 trees nearby.
    let cluster_center = game
        .info
        .trees
        .iter()
        .copied()
        .find(|&t| {
            game.info
                .trees
                .iter()
                .filter(|&&other| other.within(t, Fixed::from_int(380)))
                .count()
                >= 16
        })
        .expect("Dota map must contain a forest cluster with >= 16 trees");

    game.place(0, cluster_center + Vec2::from_ints(200, 0));
    game.place(1, ARENA + Vec2::from_ints(2000, 0));
    game.hold_all();

    // First cast summons 7 Treants (projected as UnitKind::Summon).
    let treant_count = |g: &Match| {
        g.views[0]
            .units
            .iter()
            .filter(|u| u.team == Team::Radiant && u.kind == UnitKind::Summon)
            .count()
    };
    game.cast(0, AbilityId::FORCE_OF_NATURE, Target::Pos(cluster_center));
    game.wait(40);
    let first = treant_count(&game);
    assert_eq!(
        first, 7,
        "fixture first cast with +2 Treants talent must summon 7 Treants"
    );

    // Refresh via Refresher Orb and cast again on remaining nearby trees -> 14 simultaneous Treants.
    game.use_item(0, refresher, Target::None);
    game.wait(2);
    game.cast(0, AbilityId::FORCE_OF_NATURE, Target::Pos(cluster_center));
    game.wait(40);

    let total = treant_count(&game);
    assert_eq!(
        total, 14,
        "two Force of Nature casts with +2 Treants talent and Refresher must keep all 14 Treants alive (got {total})"
    );
}

// ============================================================================
// S05-10 — Luna: Lunar Orbit collision radius must ignore AoE bonuses (7.42)
// ============================================================================

#[test]
fn s05_10_lunar_orbit_collision_radius_ignores_aoe_bonuses() {
    let mut game = Match::duel(HeroId::LUNA, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 7 });
    game.learn_to(0, AbilityId::LUNAR_ORBIT, 4);
    game.give_key(0, "item_gungir"); // +60 AoE bonus

    // Base Lunar Orbit rotating_glaives_movement_radius = 250, collision_radius = 175 -> max center reach = 425 + 24 (Axe bound) = 449.
    // With erroneous +60 AoE widening, reach becomes 509. Place Axe at 480u: strictly outside unwidened 449, inside 509.
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(480, 0));
    game.hold_all();
    let axe = game.handle(0, 1);

    let since = game.game.tick();
    game.cast(0, AbilityId::LUNAR_ORBIT, Target::None);
    game.wait(90);

    let orbit_hits = ability_damage_since(&game.events[0], since, AbilityId::LUNAR_ORBIT, axe);
    // Patch 7.42: "Lunar Orbit: Collision Radius is no longer affected by AoE changes".
    assert_eq!(
        orbit_hits, 0,
        "Lunar Orbit collision radius must not widen with Gleipnir (+60 AoE); hit enemy at 480u for {orbit_hits} dmg"
    );
}

// ============================================================================
// S05-11 — Luna: Moon Glaives bounces must not inherit primary-target crit
// ============================================================================

#[test]
fn s05_11_moon_glaives_bounces_do_not_inherit_primary_target_critical_strike() {
    let mut game = Match::new(&[
        (Team::Radiant, HeroId::LUNA),
        (Team::Dire, HeroId::AXE),
        (Team::Dire, HeroId::SVEN),
    ]);
    game.cheat(0, Cheat::Levels { count: 17 });
    game.learn_to(0, AbilityId::MOON_GLAIVE, 4);
    game.give_key(0, "item_greater_crit"); // Daedalus: 30% chance, 225% crit
    for seat in [1, 2] {
        game.cheat(seat, Cheat::Levels { count: 17 });
        for _ in 0..4 {
            game.give_key(seat, "item_heart");
        }
    }

    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(250, 0));
    game.place(2, ARENA + Vec2::from_ints(400, 0));
    game.hold_all();
    let axe = game.handle(0, 1);
    let sven = game.handle(0, 2);

    let since = game.game.tick();
    game.order(
        0,
        Order::Attack {
            target: Target::Unit(axe),
        },
    );

    let mut noncrit_bounce = None;
    let mut crit_bounce = None;
    let mut scanned = 0usize;
    let mut last_primary_crit: Option<(u32, bool)> = None;
    for _ in 0..300 {
        game.wait(1);
        let events = &game.events[0];
        for &(tick, ref ev) in &events[scanned..] {
            if tick < since {
                continue;
            }
            if let EventKind::Damaged {
                target,
                amount,
                kind: DamageKind::Physical,
                critical,
                inflictor,
                ..
            } = *ev
            {
                if target == axe && inflictor.is_none() {
                    last_primary_crit = Some((tick, critical));
                } else if target == sven
                    && inflictor == Some(Inflictor::Ability(AbilityId::MOON_GLAIVE))
                    && let Some((_, was_crit)) = last_primary_crit
                {
                    if was_crit {
                        crit_bounce.get_or_insert(amount);
                    } else {
                        noncrit_bounce.get_or_insert(amount);
                    }
                }
            }
        }
        scanned = events.len();
        if noncrit_bounce.is_some() && crit_bounce.is_some() {
            break;
        }
    }
    let normal =
        noncrit_bounce.expect("fixture must observe a non-crit primary Moon Glaive bounce");
    let after_crit = crit_bounce.expect("fixture must observe a crit primary Moon Glaive bounce");

    // Patch 7.42: "Bounces are now full attacks with reduced damage. Lifesteal and Critical Strikes disabled on bounces."
    // Bounce damage must match normal (~1.0x within attack spread + Sven's innate melee 16-damage block),
    // NOT scale by Daedalus's 2.25x primary crit (~218).
    assert!(
        (after_crit - normal).abs() <= 15,
        "Moon Glaive bounce must match normal non-crit bounce (~1.0x, not 2.25x primary Daedalus crit): after_crit={after_crit}, normal={normal}"
    );
}

// ============================================================================
// S05-12 — npc_dota_neutral_ancient_frog: Congregations AI requires >= 3 foes
// ============================================================================

#[test]
fn s05_12_ancient_frog_congregations_requires_three_enemies_in_crowd() {
    let mut game = Match::duel(HeroId::AXE, HeroId::LUNA);
    game.cheat(0, Cheat::Levels { count: 17 });
    // Advance past 30:00 so flooded camps evolve to Ancient Croakers (AncientFrog).
    game.cheat(0, Cheat::StartGame);
    game.cheat(0, Cheat::SetGameTime { seconds: 35 * 60 });
    game.cheat(0, Cheat::SpawnNeutrals);
    game.wait(2);

    let (frog_entity, frog_pos) = {
        let full = game.game.world().view_full();
        let unit = full
            .units
            .iter()
            .find(|u| u.neutral_creep == Some(NeutralKind::AncientFrog.id()))
            .expect("fixture must spawn an Ancient Frog after flooded camp evolution");
        let e = game.game.world().of_wire(unit.id).expect("frog entity");
        (e, unit.pos)
    };

    // Place ONLY ONE hero (Radiant Axe) next to the Ancient Frog; move Dire far away.
    game.place(1, ARENA + Vec2::from_ints(-4000, 0));
    game.place(0, frog_pos + Vec2::from_ints(150, 0));
    game.hold_all();
    let frog_handle = game
        .game
        .handle_of(0, frog_entity)
        .expect("Ancient Frog visible to Axe");
    let axe_handle = game.handle(0, 0);

    // Aggro the Ancient Frog with a single solo hero (1 enemy, NOT >= 3 within 600u).
    let since = game.game.tick();
    game.order(
        0,
        Order::Attack {
            target: Target::Unit(frog_handle),
        },
    );
    game.wait(120);

    let congregations_dmg = ability_damage_since(
        &game.events[0],
        since,
        NeutralAbility::CongregationsOfTheDeep.id(),
        axe_handle,
    );
    // Patch 7.38 / build 6997: "Congregations of the Deep: Neutrals will cast this ability
    // if there are three or more enemies within 600 (2x the ability's range) radius".
    assert_eq!(
        congregations_dmg, 0,
        "wild Ancient Frog must not cast Congregations of the Deep against 1 solo enemy hero (dealt {congregations_dmg} dmg)"
    );
}

// ============================================================================
// S05-13 — Naga Siren: Enemy Naga illusions must proc Rip Tide & keep Eelskin
// ============================================================================

#[test]
fn s05_13_enemy_owned_naga_illusions_proc_rip_tide_and_surviving_illusions_keep_eelskin() {
    let mut game = Match::duel(HeroId::SHADOW_DEMON, HeroId::NAGA_SIREN);
    game.cheat(0, Cheat::Levels { count: 17 });
    game.cheat(1, Cheat::Levels { count: 17 });
    game.learn_to(0, AbilityId::DISRUPTION, 4);
    game.learn_to(1, AbilityId::RIP_TIDE, 4);
    game.learn_to(1, AbilityId::MIRROR_IMAGE, 4);

    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(300, 0));
    game.hold_all();
    let naga_handle = game.handle(0, 1);

    // Shadow Demon Disrupts Naga Siren to create two Radiant-owned illusions of Naga Siren.
    game.cast(0, AbilityId::DISRUPTION, Target::Unit(naga_handle));
    assert!(
        game.wait_for(120, |g| {
            g.views[0]
                .units
                .iter()
                .filter(|u| u.team == Team::Radiant && u.is_illusion)
                .count()
                >= 2
        }),
        "fixture Disruption must spawn Radiant-owned illusions of Naga Siren"
    );

    let illusions: Vec<EntityId> = game.views[0]
        .units
        .iter()
        .filter(|u| u.team == Team::Radiant && u.is_illusion)
        .map(|u| u.id)
        .collect();

    // Two Radiant-owned Naga illusions standing next to each other must benefit from Eelskin
    // AND proc Rip Tide when attacking Dire Naga 6 times.
    let eelskin_evasion = game.views[0]
        .unit(illusions[0])
        .expect("first illusion")
        .evasion;

    let since = game.game.tick();
    for &ill in &illusions {
        game.order_unit(
            0,
            Some(ill),
            Order::Attack {
                target: Target::Unit(naga_handle),
            },
        );
    }
    game.wait(150);

    let rip_tide_dmg =
        ability_damage_since(&game.events[0], since, AbilityId::RIP_TIDE, naga_handle);
    assert!(
        rip_tide_dmg > 0 && eelskin_evasion > Fixed::ZERO,
        "enemy-owned Naga Siren illusions from Disruption must proc Rip Tide and gain Eelskin (rip_tide_dmg={rip_tide_dmg}, evasion={eelskin_evasion:?})"
    );
}

// ============================================================================
// S05-14 — Naga Siren: Song of the Siren must not sleep Roshan
// ============================================================================

#[test]
fn s05_14_song_of_the_siren_does_not_sleep_roshan() {
    let mut game = Match::duel(HeroId::NAGA_SIREN, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 17 });
    game.learn_to(0, AbilityId::SONG_OF_THE_SIREN, 3);

    let roshan_pos = game
        .game
        .world()
        .view_full()
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Roshan)
        .expect("Dota map must have Roshan")
        .pos;

    game.place(0, roshan_pos + Vec2::from_ints(200, 0));
    game.place(1, ARENA + Vec2::from_ints(2000, 0));
    game.hold_all();

    game.cast(0, AbilityId::SONG_OF_THE_SIREN, Target::None);
    game.wait(30);

    let roshan = game.views[0]
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Roshan)
        .expect("Roshan must be visible to Naga inside pit");
    assert!(
        !has_effect(roshan, EffectId::SONG_OF_THE_SIREN),
        "Song of the Siren must not sleep Roshan"
    );
}

// ============================================================================
// S05-15 — Clockwerk: Walking over own Power Cog must sink it, not destroy it
// ============================================================================

#[test]
fn s05_15_walking_over_own_power_cog_does_not_permanently_destroy_it() {
    let mut game = Match::duel(HeroId::RATTLETRAP, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 7 });
    game.learn_to(0, AbilityId::POWER_COGS, 4);

    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(1200, 0));
    game.hold_all();

    game.cast(0, AbilityId::POWER_COGS, Target::None);
    game.wait(10);

    let cog_count = |g: &Match| {
        g.views[0]
            .units
            .iter()
            .filter(|u| u.team == Team::Radiant && has_effect(u, EffectId::POWER_COG))
            .count()
    };
    let initial_cogs = cog_count(&game);
    assert_eq!(initial_cogs, 8, "fixture must summon 8 Power Cogs");

    // Walk Clockwerk straight out through the ring of cogs, then well past it.
    game.order(
        0,
        Order::Move {
            target: Target::Pos(ARENA + Vec2::from_ints(500, 0)),
        },
    );
    game.wait(45);

    // Patch 7.41: "Clockwerk can now move freely through the cogs, sinking them down while walking over them."
    // All 8 cogs must still remain alive after Clockwerk walks through the ring.
    let remaining = cog_count(&game);
    assert_eq!(
        remaining, initial_cogs,
        "walking over own Power Cogs must temporarily sink them, not permanently destroy them ({remaining}/{initial_cogs} left)"
    );
}

// ============================================================================
// S05-17 — Clockwerk: Hookshot stun radius & Rocket Flare vision widen w/ AoE
// ============================================================================

#[test]
fn s05_17_hookshot_stun_radius_and_rocket_flare_vision_widen_with_aoe_bonuses() {
    let mut game = Match::new(&[
        (Team::Radiant, HeroId::RATTLETRAP),
        (Team::Dire, HeroId::AXE),
        (Team::Dire, HeroId::SVEN),
    ]);
    game.cheat(0, Cheat::Levels { count: 17 });
    game.learn_to(0, AbilityId::HOOKSHOT, 3);
    game.learn_to(0, AbilityId::ROCKET_FLARE, 4);
    game.give_key(0, "item_gungir"); // +60 AoE bonus

    // 1) Hookshot stun_radius = 175 (affected_by_aoe_increase: 1 -> 235 with Gleipnir).
    // Hook Axe at (8600, 5000); place Sven perpendicular at (8600, 5220) -> 220u from Axe center.
    // Unwidened reach = 175 + 24 = 199 (misses Sven); widened reach = 235 + 24 = 259 (hits Sven).
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(600, 0));
    game.place(2, ARENA + Vec2::from_ints(600, 220));
    game.hold_all();
    let sven = game.handle(0, 2);

    let since = game.game.tick();
    game.cast(0, AbilityId::HOOKSHOT, Target::Pos(game.hero(1).pos));
    // L3 Hookshot stuns Axe for 2.0s (60 ticks); wait past stun expiry before Axe drops the branch.
    game.wait(70);
    let sven_hook_dmg = ability_damage_since(&game.events[0], since, AbilityId::HOOKSHOT, sven);

    // 2) Rocket Flare radius = 600 (affected_by_aoe_increase: 1 -> 660 with Gleipnir).
    // Drop a Dire Iron Branch 630u east of a fogged open-ground flare impact point so only
    // widened vision sees it (base 600u misses 630u; widened 660u reveals it).
    let flare_center = ARENA;
    let loot_spot = flare_center + Vec2::from_ints(630, 0);
    let branch = game.give_key(1, "item_branches");
    game.place(1, loot_spot);
    game.order(
        1,
        Order::Put {
            slot: branch,
            target: Target::Pos(loot_spot),
        },
    );
    game.wait(5);
    assert!(
        game.views[1]
            .loot
            .iter()
            .any(|l| l.pos.within(loot_spot, Fixed::from_int(32))),
        "setup: Dire must drop Iron Branch on open ground at {loot_spot:?}"
    );
    game.place(0, ARENA + Vec2::from_ints(-2500, 0));
    game.place(1, ARENA + Vec2::from_ints(3000, 0));
    game.place(2, ARENA + Vec2::from_ints(3000, 200));
    game.hold_all();
    game.wait(10);
    assert!(
        !game.views[0]
            .loot
            .iter()
            .any(|l| l.pos.within(loot_spot, Fixed::from_int(32))),
        "setup: dropped Iron Branch must start fogged to Radiant before Rocket Flare"
    );

    game.cast(0, AbilityId::ROCKET_FLARE, Target::Pos(flare_center));
    let sees_rocket_loot = game.wait_for(120, |g| {
        g.views[0]
            .loot
            .iter()
            .any(|l| l.pos.within(loot_spot, Fixed::from_int(32)))
    });

    assert!(
        sven_hook_dmg > 0 && sees_rocket_loot,
        "Hookshot stun_radius (175+60=235) must hit Sven at 220u and Rocket Flare vision (600+60=660) must reveal loot at 630u (sven_hook_dmg={sven_hook_dmg}, sees_rocket_loot={sees_rocket_loot})"
    );
}

// ============================================================================
// S05-18 — Storm Spirit: Static Remnant grants 100u unobstructed vision
// ============================================================================

#[test]
fn s05_18_static_remnant_and_ball_lightning_grant_unobstructed_vision() {
    let mut game = Match::duel(HeroId::STORM_SPIRIT, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 7 });
    game.learn_to(0, AbilityId::STATIC_REMNANT, 4);

    // Dire drops a branch at target_spot so it can be observed only with vision (and never detonates Remnant).
    let remnant_spot = ARENA + Vec2::from_ints(400, 0);
    let loot_spot = remnant_spot + Vec2::from_ints(60, 0); // 60u <= 100u static_remnant_vision_radius
    let branch = game.give_key(1, "item_branches");
    game.place(1, loot_spot);
    game.order(
        1,
        Order::Put {
            slot: branch,
            target: Target::Pos(loot_spot),
        },
    );
    game.wait(5);
    game.place(1, ARENA + Vec2::from_ints(3000, 0));

    // Cast Static Remnant at remnant_spot, wait for it to reach remnant_spot, then move Storm far away.
    game.place(0, remnant_spot);
    game.hold_all();
    game.cast(0, AbilityId::STATIC_REMNANT, Target::Pos(remnant_spot));
    game.wait(5);
    game.place(0, ARENA + Vec2::from_ints(-4000, 0));
    game.wait(10);

    // Build 6997 KV: static_remnant_vision_radius_day/night = 100 ("Remnants grant unobstructed vision for their duration.").
    let sees_loot = game.views[0]
        .loot
        .iter()
        .any(|l| l.pos.within(loot_spot, Fixed::from_int(32)));
    assert!(
        sees_loot,
        "Storm Spirit's Static Remnant must grant 100u unobstructed vision revealing dropped item 60u away"
    );

    // Also verify Ball Lightning grants 400u unobstructed vision during active flight:
    // drop a second branch behind trees / across fog along Storm's Ball Lightning zip path.
    game.learn(0, AbilityId::BALL_LIGHTNING);
    game.cheat(0, Cheat::TimeOfDay { night: true });
    let zip_start = ARENA + Vec2::from_ints(-2000, 0);
    let zip_end = ARENA + Vec2::from_ints(-1000, 0);
    let zip_loot = ARENA + Vec2::from_ints(-1500, 250);
    let branch2 = game.give_key(1, "item_branches");
    game.place(1, zip_loot);
    game.order(
        1,
        Order::Put {
            slot: branch2,
            target: Target::Pos(zip_loot),
        },
    );
    game.wait(5);
    game.place(1, ARENA + Vec2::from_ints(3000, 0));
    game.place(0, zip_start);
    game.cheat(0, Cheat::Refresh);
    game.wait(2);
    game.cast(0, AbilityId::BALL_LIGHTNING, Target::Pos(zip_end));
    let sees_zip_loot = game.wait_for(45, |g| {
        g.views[0]
            .loot
            .iter()
            .any(|l| l.pos.within(zip_loot, Fixed::from_int(32)))
    });
    assert!(
        sees_zip_loot,
        "Storm Spirit's Ball Lightning must grant unobstructed vision (400u) during active flight"
    );
}

// ============================================================================
// S05-20 — item_crippling_crossbow: Hobble heal_reduce must scale with Curio
// ============================================================================

#[test]
fn s05_20_crippling_crossbow_heal_reduction_scales_with_dormant_curio() {
    let curio = item_by_key("item_dormant_curio").expect("item_dormant_curio");
    let crossbow = item_by_key("item_crippling_crossbow").expect("item_crippling_crossbow");

    let craft_crossbow = |take_curio: bool| -> Match {
        let picks = [(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::AXE)];
        (1..=64u8)
            .find_map(|seed| {
                let mut game = Match::start(&picks, Some(seed), [seed; 32]);
                game.cheat(0, Cheat::StartGame);
                for (index, tier) in NEUTRAL_CRAFTING.tiers.iter().take(2).enumerate() {
                    if tier.start_seconds > 0 {
                        game.cheat(
                            0,
                            Cheat::SetGameTime {
                                seconds: tier.start_seconds + 1,
                            },
                        );
                    }
                    game.cheat(0, Cheat::Madstone { amount: 20 });
                    let offer = game.events[0].iter().rev().find_map(|(_, ev)| match ev {
                        EventKind::NeutralCrafting(o) if o.slot == SlotId(0) => Some(o),
                        _ => None,
                    })?;
                    let artifact = if index == 0 {
                        if take_curio {
                            offer.artifacts.iter().position(|&id| id == curio)? as u8
                        } else {
                            offer.artifacts.iter().position(|&id| id != curio)? as u8
                        }
                    } else {
                        offer.artifacts.iter().position(|&id| id == crossbow)? as u8
                    };
                    game.order(
                        0,
                        Order::CraftNeutral {
                            artifact,
                            enchantment: 0,
                        },
                    );
                }
                Some(game)
            })
            .expect(
                "fixture must find a neutral seed offering Curio/non-Curio + Crippling Crossbow",
            )
    };

    let measure_heal = |take_curio: bool| -> i32 {
        let mut game = craft_crossbow(take_curio);
        game.place(0, ARENA);
        game.place(1, ARENA + Vec2::from_ints(300, 0));
        game.hold_all();
        game.cheat(
            1,
            Cheat::SetPools {
                health: 40,
                mana: 100,
            },
        );
        let dire = game.handle(0, 1);
        game.use_item(
            0,
            ItemSlot(bota_proto::NEUTRAL_SLOT as u8),
            Target::Unit(dire),
        );
        assert!(
            game.wait_for(30, |g| has_effect(g.hero(1), EffectId::CRIPPLING_CROSSBOW)),
            "fixture Crippling Crossbow debuff must land"
        );
        // Apply Mekansm (KV heal_amount = 250) on the debuffed hero and read exact EventKind::Healed.
        let mek = game.give_key(1, "item_mekansm");
        let dire_self = game.hero(1).id;
        let ev_start = game.events[1].len();
        game.use_item(1, mek, Target::None);
        game.wait(2);
        game.events[1][ev_start..]
            .iter()
            .filter_map(|(_, ev)| match ev {
                EventKind::Healed { target, amount, .. } if *target == dire_self => Some(*amount),
                _ => None,
            })
            .sum()
    };

    let heal_plain = measure_heal(false); // 40% reduction: 250 * 0.60 = 150 HP
    let heal_curio = measure_heal(true); // 40% * 1.30 = 52% reduction: 250 * 0.48 = 120 HP

    assert_eq!(
        (heal_plain, heal_curio),
        (150, 120),
        "Crippling Crossbow heal_reduce (apply_curio_bonus: 1) must scale 40% -> 52% with Dormant Curio (plain_heal={heal_plain}, curio_heal={heal_curio})"
    );
}

// ============================================================================
// S05-21 — item_jidi_pollen_bag: Pollinate debuff_radius must ignore AoE bonus
// ============================================================================

#[test]
fn s05_21_jidi_pollen_bag_radius_ignores_aoe_bonuses() {
    let pollen = item_by_key("item_jidi_pollen_bag").expect("item_jidi_pollen_bag");
    let picks = [(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::AXE)];
    let mut game = (1..=64u8)
        .find_map(|seed| {
            let mut game = Match::start(&picks, Some(seed), [seed; 32]);
            game.cheat(0, Cheat::StartGame);
            for (index, tier) in NEUTRAL_CRAFTING.tiers.iter().take(2).enumerate() {
                if tier.start_seconds > 0 {
                    game.cheat(
                        0,
                        Cheat::SetGameTime {
                            seconds: tier.start_seconds + 1,
                        },
                    );
                }
                game.cheat(0, Cheat::Madstone { amount: 20 });
                let offer = game.events[0].iter().rev().find_map(|(_, ev)| match ev {
                    EventKind::NeutralCrafting(o) if o.slot == SlotId(0) => Some(o),
                    _ => None,
                })?;
                let artifact = if index == 1 {
                    offer.artifacts.iter().position(|&id| id == pollen)? as u8
                } else {
                    0
                };
                game.order(
                    0,
                    Order::CraftNeutral {
                        artifact,
                        enchantment: 0,
                    },
                );
            }
            Some(game)
        })
        .expect("fixture must offer Jidi Pollen Bag at tier 2");

    game.give_key(0, "item_gungir"); // +60 AoE bonus
    // Base debuff_radius = 900 (NOT marked affected_by_aoe_increase in items.txt).
    // Place Dire Axe at 945u (strictly beyond 900 + 24 = 924, inside erroneous widened 960 + 24 = 984).
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(945, 0));
    game.hold_all();

    game.use_item(0, ItemSlot(bota_proto::NEUTRAL_SLOT as u8), Target::None);
    game.wait(5);

    assert!(
        !has_effect(game.hero(1), EffectId::JIDI_POLLEN_BAG),
        "Jidi Pollen Bag debuff_radius (900, not affected_by_aoe_increase) must not widen with Gleipnir to hit enemy at 945u"
    );
}

// ============================================================================
// S05-23 — npc_dota_neutral_ancient_frog: Congregations range widens with AoE
// ============================================================================

#[test]
fn s05_23_ancient_frog_congregations_range_widens_with_aoe() {
    let mut game = Match::duel(HeroId::DOOM_BRINGER, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 17 });
    game.learn_to(0, AbilityId::DEVOUR, 4);
    game.cheat(0, Cheat::ToggleUpgrade { scepter: false }); // Shard: Devour can target Ancients
    game.give_key(0, "item_gungir"); // +60 AoE bonus

    // Advance past 30:00 so flooded camps evolve to Ancient Croakers (AncientFrog).
    game.cheat(0, Cheat::StartGame);
    game.cheat(0, Cheat::SetGameTime { seconds: 35 * 60 });
    game.cheat(0, Cheat::SpawnNeutrals);
    game.wait(2);

    let (frog_entity, frog_pos) = {
        let full = game.game.world().view_full();
        let unit = full
            .units
            .iter()
            .find(|u| u.neutral_creep == Some(NeutralKind::AncientFrog.id()))
            .expect("fixture must spawn an Ancient Frog after flooded camp evolution");
        let e = game.game.world().of_wire(unit.id).expect("frog entity");
        (e, unit.pos)
    };

    // Devour Ancient Frog -> Doom with Gleipnir (+60 AoE) + Shard (+15% Devour AoE per 7.41d)
    // casts Congregations of the Deep (range 300, affected_by_aoe_increase: 1).
    game.place(0, frog_pos + Vec2::from_ints(150, 0));
    let frog_handle = game
        .game
        .handle_of(0, frog_entity)
        .expect("Ancient Frog visible to Doom");
    game.cast(0, AbilityId::DEVOUR, Target::Unit(frog_handle));
    assert!(
        game.wait_for(25, |g| {
            g.hero(0)
                .abilities
                .iter()
                .any(|a| a.id == NeutralAbility::CongregationsOfTheDeep.id())
        }),
        "fixture Doom must acquire Congregations of the Deep"
    );

    // Congregations of the Deep: range = 300 (affected_by_aoe_increase: 1), width = 100 (+15% Shard = 115).
    // Without widening `range`, max tip reach along the facing line is 300 + 115 + 24 (Axe bound) = 439u.
    // With Gleipnir (+60 AoE) widening `range` to >= 360, tip reach is >= 360 + 100 + 24 = 484u (or 499u with Shard).
    // Place enemy Axe at 470u: strictly beyond unwidened 439u, strictly inside widened >= 484u.
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(470, 0));
    game.hold_all();
    common::face_hero_toward_hero(&mut game.game, 0, 1);
    let axe = game.handle(0, 1);

    let since = game.game.tick();
    game.cast(0, NeutralAbility::CongregationsOfTheDeep.id(), Target::None);
    game.wait(35);

    let dmg = ability_damage_since(
        &game.events[0],
        since,
        NeutralAbility::CongregationsOfTheDeep.id(),
        axe,
    );
    // Patch 7.41 & build 6997 KV: Congregations of the Deep `range: 300` has `affected_by_aoe_increase: 1`.
    assert!(
        dmg > 0,
        "Congregations of the Deep range (300, affected_by_aoe_increase: 1) must widen with Gleipnir (+60) to hit Axe at 470u (got {dmg} dmg)"
    );
}

// ============================================================================
// S05-26 — Infra (Systemic): Rubick L25 stolen spell amp bypassed by push_hit
// ============================================================================

#[test]
fn s05_26_rubick_stolen_spell_amp_talent_amplifies_stolen_lucent_beam() {
    let measure_stolen_lucent_beam = |learn_l25_talent: bool| -> i32 {
        let mut game = Match::duel(HeroId::RUBICK, HeroId::LUNA);
        game.cheat(0, Cheat::Levels { count: 24 });
        game.cheat(1, Cheat::Levels { count: 17 });
        game.learn_to(0, AbilityId::SPELL_STEAL, 3);
        if learn_l25_talent {
            // TalentSlot(6): special_bonus_unique_rubick_5 (+30% Spell Amp For Stolen Spells)
            game.order(
                0,
                Order::LearnTalent {
                    talent: TalentSlot(6),
                },
            );
        }
        game.learn_to(1, AbilityId::LUCENT_BEAM, 4); // 300 base magical damage

        game.place(0, ARENA);
        game.place(1, ARENA + Vec2::from_ints(400, 0));
        game.hold_all();
        let rubick_for_luna = game.handle(1, 0);
        let luna_for_rubick = game.handle(0, 1);

        // Luna casts Lucent Beam so Rubick can steal it; wait past cast point (12t) + 0.8s stun (24t).
        game.cast(1, AbilityId::LUCENT_BEAM, Target::Unit(rubick_for_luna));
        game.wait(40);
        game.cast(0, AbilityId::SPELL_STEAL, Target::Unit(luna_for_rubick));
        assert!(
            game.wait_for(30, |g| {
                g.hero(0)
                    .abilities
                    .iter()
                    .any(|a| a.id == AbilityId::LUCENT_BEAM)
            }),
            "fixture Rubick must steal Luna's Lucent Beam"
        );
        game.cheat(1, Cheat::Refresh);

        let since = game.game.tick();
        game.cast(0, AbilityId::LUCENT_BEAM, Target::Unit(luna_for_rubick));
        game.wait(25);
        ability_damage_since(
            &game.events[0],
            since,
            AbilityId::LUCENT_BEAM,
            luna_for_rubick,
        )
    };

    let without_talent = measure_stolen_lucent_beam(false);
    let with_talent = measure_stolen_lucent_beam(true);

    assert!(
        without_talent > 150,
        "fixture stolen Lucent Beam must deal normal damage, got {without_talent}"
    );
    // Rubick L25 talent special_bonus_unique_rubick_5 grants exact +30% Spell Amp For Stolen Spells.
    let expected = without_talent * 130 / 100;
    assert!(
        (with_talent - expected).abs() <= 5,
        "Rubick L25 +30% stolen spell amp talent must amplify stolen Lucent Beam by exact +30% (without={without_talent}, expected~={expected}, with={with_talent})"
    );
}

// ============================================================================
// S05-27 — Infra (Determinism): Equal-distance target ties must vary by seed
// ============================================================================

#[test]
fn s05_27_equal_distance_target_ties_vary_by_match_seed_not_slot_index() {
    // Luna attacks Axe; Sven (seat 2) and Lion (seat 3) stand at identical distance from Axe.
    // Moon Glaives must break equal-distance ties by a seed-hashed rank, NOT always lowest slot index.
    let mut sven_picks = 0usize;
    let mut lion_picks = 0usize;

    for seed in 1u8..=24 {
        let mut game = Match::start(
            &[
                (Team::Radiant, HeroId::LUNA),
                (Team::Dire, HeroId::AXE),
                (Team::Dire, HeroId::SVEN),
                (Team::Dire, HeroId::LION),
            ],
            None,
            [seed; 32],
        );
        game.cheat(0, Cheat::Levels { count: 7 });
        // Rank 1 Moon Glaives has 1 bounce (wait: check rank 1 bounces = 2; we inspect the FIRST bounce target!).
        game.learn_to(0, AbilityId::MOON_GLAIVE, 1);

        let axe_pos = Vec2::from_ints(8400, 8400);
        game.place(0, axe_pos + Vec2::from_ints(-220, 0));
        game.place(1, axe_pos);
        // Exact equal distance (150u) from Axe in flat mid-river: Sven north, Lion south.
        game.place(2, axe_pos + Vec2::from_ints(0, 150));
        game.place(3, axe_pos + Vec2::from_ints(0, -150));
        game.hold_all();
        // Set exact equal coordinates after holds are active so grid snapping or setup steps cannot break the tie.
        for (seat, pos) in [
            (1, axe_pos),
            (2, axe_pos + Vec2::from_ints(0, 150)),
            (3, axe_pos + Vec2::from_ints(0, -150)),
        ] {
            let e = game.game.hero_of(seat).expect("hero entity");
            game.game
                .world_mut()
                .transform
                .get_mut(e)
                .expect("transform")
                .pos = pos;
        }
        game.wait(1);
        assert_eq!(
            game.hero(2).pos.distance_squared(game.hero(1).pos),
            game.hero(3).pos.distance_squared(game.hero(1).pos),
            "fixture Sven and Lion must sit at identical distance from Axe"
        );

        let axe = game.handle(0, 1);
        let sven = game.handle(0, 2);
        let lion = game.handle(0, 3);

        let since = game.game.tick();
        game.order(
            0,
            Order::Attack {
                target: Target::Unit(axe),
            },
        );
        let first_bounce = (0..60).find_map(|_| {
            game.wait(1);
            game.events[0].iter().find_map(|&(tick, ref ev)| match *ev {
                EventKind::Damaged {
                    inflictor: Some(Inflictor::Ability(AbilityId::MOON_GLAIVE)),
                    target,
                    ..
                } if tick >= since && (target == sven || target == lion) => Some(target),
                _ => None,
            })
        });
        match first_bounce {
            Some(t) if t == sven => sven_picks += 1,
            Some(t) if t == lion => lion_picks += 1,
            other => panic!(
                "fixture Moon Glaive must bounce to Sven or Lion on seed {seed}, got {other:?}"
            ),
        }
    }

    assert!(
        sven_picks > 0 && lion_picks > 0,
        "equal-distance Moon Glaive ties across 24 seeds must not always pick lowest entity slot (sven={sven_picks}, lion={lion_picks})"
    );
}
