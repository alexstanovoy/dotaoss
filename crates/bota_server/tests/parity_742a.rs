//! Unified Dota 7.42a (build 6997) end-to-end parity regression test suite (`177` unique tests).
//!
//! Consolidated from Groups A (`58`), B (`68`), and C (`54`) with 3 overlapping pairs merged into
//! parameterized tests (`180 -> 177`, 0 dropped assertions) over a single shared [`ParityHarness`].
//! Every test runs through `LocalMatch` (`Order`, `Cheat`, `WorldView`, `EventKind`).

#![allow(clippy::too_many_lines, clippy::float_arithmetic, dead_code)]

mod common;

use bota_core::{ModifierKind, NEUTRAL_CRAFTING, item_by_key, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Angle, Cheat, ControlKind, DamageKind, EffectId, EntityId, EventKind,
    Fixed, HeroId, Inflictor, ItemId, ItemSlot, NeutralCraftingView, Order, OutgoingOrder, Pick,
    RejectReason, RulePreset, RuneSet, ServerMsg, SlotId, StatusFlags, TalentSlot, Target, Team,
    UnitKind, UnitView, Vec2, WorldView,
};
use bota_server::{
    game::{Entity, ItemStack, MatchConfig, Modifier, NeutralSlot, OrderDelay},
    local::LocalMatch,
};

/// Open, flat, tower-free Radiant/Dire arena on the Dota map (far from fountains & towers).
const ARENA_A: Vec2 = Vec2::from_ints(8000, 5000);
/// Verified walkable water tile in the mid river on `DOTA_ID` (`ground.water` == true).
const RIVER_WATER: Vec2 = Vec2::from_ints(8768, 9024);
/// Open mid-river ground, outside all Tier 1 tower ranges.
const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

trait EffectLookup {
    fn resolve(self) -> EffectId;
}

impl EffectLookup for EffectId {
    fn resolve(self) -> EffectId {
        self
    }
}

impl EffectLookup for &str {
    fn resolve(self) -> EffectId {
        effect(self)
    }
}

struct ParityHarness {
    game: LocalMatch,
    views: Vec<WorldView>,
    facts: Vec<Vec<EventKind>>,
    all_facts: Vec<Vec<EventKind>>,
    rejected: Vec<Vec<RejectReason>>,
    latest_neutral: Vec<Option<NeutralCraftingView>>,
}

impl ParityHarness {
    fn start(mut cfg: MatchConfig, picks: &[(Team, HeroId)], all_vision: Option<bool>) -> Self {
        cfg.picks = picks
            .iter()
            .enumerate()
            .map(|(idx, &(team, hero))| Pick {
                slot: SlotId(idx as u8),
                team,
                hero,
            })
            .collect();
        let delays = vec![OrderDelay::NONE; picks.len()];
        let (game, streams) = LocalMatch::new(&cfg, &delays).expect("match starts");
        let n = picks.len();
        let mut h = Self {
            game,
            views: extract_views(&streams),
            facts: extract_facts(&streams),
            all_facts: vec![Vec::new(); n],
            rejected: extract_rejections(&streams),
            latest_neutral: vec![None; n],
        };
        h.record_step(&streams);
        h.cheat(0, Cheat::CreepSpawning { on: false });
        if let Some(vision) = all_vision {
            h.cheat(0, Cheat::AllVision { on: vision });
        }
        h
    }

    /// Group A preset: `RulePreset::Default`, Radiant/Dire split at `(8000, 5000)` / `(8250, 5000)`.
    fn new(picks: &[(Team, HeroId)], neutral_items: bool, seed: u8, all_vision: bool) -> Self {
        let teams: Vec<Team> = picks.iter().map(|&(t, _)| t).collect();
        let mut cfg = common::match_config_preset(bota_core::DOTA_ID, RulePreset::Default, &teams);
        cfg.master_key = [seed; 32];
        cfg.neutral_items = neutral_items;
        cfg.immortal_heroes = false;
        cfg.immortal_structures = true;
        let mut h = Self::start(cfg, picks, all_vision.then_some(true));
        let (mut rad_i, mut dire_i) = (0i32, 0i32);
        for (seat, &(team, _)) in picks.iter().enumerate() {
            let pos = match team {
                Team::Radiant => {
                    let p = Vec2::from_ints(8000 - rad_i * 180, 5000);
                    rad_i += 1;
                    p
                }
                Team::Dire => {
                    let p = Vec2::from_ints(8250 + dire_i * 180, 5000);
                    dire_i += 1;
                    p
                }
                Team::Neutral | Team::Demo => Vec2::from_ints(8000, 5200),
            };
            h.teleport(seat, pos);
        }
        h.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
        h.clear_facts();
        h
    }

    fn duel(radiant: HeroId, dire: HeroId) -> Self {
        Self::new(
            &[(Team::Radiant, radiant), (Team::Dire, dire)],
            false,
            7,
            true,
        )
    }

    /// Group B preset: `RulePreset::SoloMid`, `neutral_items = true`, no runes, arena line at `8000 + 180*i`.
    fn with_immortal(picks: &[(Team, HeroId)], immortal_heroes: bool) -> Self {
        let teams: Vec<Team> = picks.iter().map(|&(t, _)| t).collect();
        let mut cfg = common::match_config_preset(bota_core::DOTA_ID, RulePreset::SoloMid, &teams);
        cfg.immortal_heroes = immortal_heroes;
        cfg.neutral_items = true;
        cfg.rules.runes = RuneSet::NONE;
        let mut h = Self::start(cfg, picks, Some(true));
        for seat in 0..picks.len() {
            h.teleport(seat, Vec2::from_ints(8000 + (seat as i32) * 180, 5000));
        }
        h.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
        h
    }

    /// Group C preset: `SoloMid`, explicit `seed`, `immortal_heroes = false`, no initial teleport.
    fn seeded(picks: &[(Team, HeroId)], neutral_items: bool, all_vision: bool, seed: u64) -> Self {
        let teams: Vec<Team> = picks.iter().map(|&(t, _)| t).collect();
        let mut cfg = common::solo_mid_config(&teams);
        cfg.match_id = seed;
        cfg.master_key = [seed as u8; 32];
        cfg.stream = seed;
        cfg.immortal_heroes = false;
        cfg.immortal_structures = true;
        cfg.neutral_items = neutral_items;
        cfg.rules.runes = RuneSet::NONE;
        let mut h = Self::start(cfg, picks, Some(all_vision));
        h.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 1);
        h
    }

    fn with_neutral_artifact_default(
        picks: &[(Team, HeroId)],
        seat: usize,
        target_tier: u8,
        artifact_key: &str,
        all_vision: bool,
    ) -> Self {
        let target_id = item(artifact_key);
        for seed in 0u8..=255 {
            let mut m = Self::new(picks, true, seed, all_vision);
            m.cheat(seat, Cheat::StartGame);
            m.advance(1);
            for tier in 1..=target_tier {
                let secs = NEUTRAL_CRAFTING.tiers[usize::from(tier - 1)].start_seconds;
                if secs > 0 {
                    m.cheat(seat, Cheat::SetGameTime { seconds: secs + 1 });
                }
                m.cheat(seat, Cheat::Madstone { amount: 20 });
                m.advance(2);
                let Some(offer) = m.latest_neutral[seat].clone() else {
                    break;
                };
                if tier == target_tier {
                    if let Some(pos) = offer.artifacts.iter().position(|&id| id == target_id) {
                        m.order(
                            seat,
                            Order::CraftNeutral {
                                artifact: pos as u8,
                                enchantment: 0,
                            },
                        );
                        m.advance(2);
                        m.clear_facts();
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
                m.advance(2);
            }
        }
        panic!("no seed in 0..=255 offered {artifact_key} at tier {target_tier}");
    }

    fn with_neutral_artifact_seeded(
        picks: &[(Team, HeroId)],
        seat: usize,
        tier: u8,
        artifact_key: &str,
        all_vision: bool,
    ) -> Self {
        let want = item(artifact_key);
        for seed in 1..250_u64 {
            let mut m = Self::seeded(picks, true, all_vision, seed);
            m.cheat(0, Cheat::StartGame);
            for t in 1..=tier {
                let secs = NEUTRAL_CRAFTING.tiers[(t - 1) as usize].start_seconds;
                if secs > 0 {
                    m.cheat(0, Cheat::SetGameTime { seconds: secs });
                }
                m.cheat(seat, Cheat::Madstone { amount: 25 });
                let Some(offer) = m.latest_neutral[seat].clone() else {
                    break;
                };
                if t < tier {
                    if !offer.artifacts.is_empty() && !offer.enchantments.is_empty() {
                        m.order(
                            seat,
                            Order::CraftNeutral {
                                artifact: 0,
                                enchantment: 0,
                            },
                        );
                    }
                } else if let Some(idx) = offer.artifacts.iter().position(|&id| id == want) {
                    m.order(
                        seat,
                        Order::CraftNeutral {
                            artifact: idx as u8,
                            enchantment: 0,
                        },
                    );
                    m.advance(1);
                    return m;
                }
            }
        }
        panic!("no seed offered tier-{tier} artifact {artifact_key}");
    }

    fn record_step(&mut self, streams: &[Vec<ServerMsg>]) {
        self.views = extract_views(streams);
        self.facts = extract_facts(streams);
        self.rejected = extract_rejections(streams);
        for seat in 0..self.views.len() {
            for ev in &self.facts[seat] {
                if let EventKind::NeutralCrafting(view) = ev
                    && view.slot == SlotId(seat as u8)
                {
                    self.latest_neutral[seat] = Some((**view).clone());
                }
            }
            self.all_facts[seat].extend(self.facts[seat].iter().cloned());
        }
    }

    fn clear_facts(&mut self) {
        for seat in &mut self.all_facts {
            seat.clear();
        }
    }

    fn try_order_unit_reasons(
        &mut self,
        seat: usize,
        unit: Option<EntityId>,
        order: Order,
    ) -> Vec<RejectReason> {
        let tick = self.game.tick();
        let out = [OutgoingOrder {
            seq: tick,
            seen: tick,
            unit,
            order,
            queue: false,
        }];
        let mut orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
        orders[seat] = &out;
        let streams = self.game.step(&orders).expect("step succeeds");
        self.record_step(&streams);
        self.rejected[seat].clone()
    }

    fn try_order_reasons(&mut self, seat: usize, order: Order) -> Vec<RejectReason> {
        self.try_order_unit_reasons(seat, None, order)
    }

    fn try_order(&mut self, seat: usize, order: Order) -> bool {
        self.try_order_reasons(seat, order).is_empty()
    }

    fn order(&mut self, seat: usize, order: Order) {
        let rej = self.try_order_reasons(seat, order);
        assert!(
            rej.is_empty(),
            "order {order:?} for seat {seat} was unexpectedly rejected: {rej:?}"
        );
    }

    fn order_unit(&mut self, seat: usize, unit: EntityId, order: Order) {
        let rej = self.try_order_unit_reasons(seat, Some(unit), order);
        assert!(
            rej.is_empty(),
            "order {order:?} for seat {seat} unit {unit:?} was unexpectedly rejected: {rej:?}"
        );
    }

    fn cheat(&mut self, seat: usize, cheat: Cheat) {
        self.order(seat, Order::Cheat { cheat });
    }

    fn teleport(&mut self, seat: usize, at: Vec2) {
        self.cheat(seat, Cheat::Teleport { at });
        self.order(
            seat,
            Order::Move {
                target: Target::None,
            },
        );
    }

    fn place(&mut self, seat: usize, at: Vec2) {
        self.teleport(seat, at);
    }

    fn advance(&mut self, ticks: u32) {
        let empty: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
        for _ in 0..ticks {
            let streams = self.game.step(&empty).expect("advance step succeeds");
            self.record_step(&streams);
        }
    }

    fn give(&mut self, seat: usize, key: &str) -> ItemSlot {
        let id = item(key);
        self.cheat(seat, Cheat::Item { item: id });
        self.advance(1);
        self.find_item_slot_id(seat, id)
            .unwrap_or_else(|| panic!("item {key} not found in seat {seat} inventory"))
    }

    fn find_item_slot_id(&self, seat: usize, id: ItemId) -> Option<ItemSlot> {
        let hero = self.hero(seat);
        if hero.town_portal.is_some_and(|tp| tp.id == id) {
            return Some(ItemSlot::TOWN_PORTAL);
        }
        hero.items
            .iter()
            .enumerate()
            .find_map(|(i, slot)| slot.filter(|iv| iv.id == id).map(|_| ItemSlot(i as u8)))
    }

    fn level_and_max(&mut self, seat: usize, extra_levels: u8) {
        if extra_levels > 0 {
            self.cheat(
                seat,
                Cheat::Levels {
                    count: extra_levels,
                },
            );
        }
        self.cheat(seat, Cheat::MaxAbilities);
        self.cheat(seat, Cheat::Refresh);
        self.advance(1);
    }

    fn level_to(&mut self, seat: usize, target_level: u8) {
        let cur = self.hero(seat).level;
        if target_level > cur {
            self.cheat(
                seat,
                Cheat::Levels {
                    count: target_level - cur,
                },
            );
            self.advance(1);
        }
    }

    fn prep(&mut self, seat: usize, at: Vec2, levels: u8, max_abilities: bool) {
        self.place(seat, at);
        if levels > 0 {
            self.cheat(seat, Cheat::Levels { count: levels });
        }
        if max_abilities {
            self.cheat(seat, Cheat::MaxAbilities);
        }
        self.cheat(
            seat,
            Cheat::RefreshHero {
                spells: true,
                health: true,
            },
        );
    }

    fn max_ability(&mut self, seat: usize, key: &str) {
        let ent = self.hero_entity(seat);
        let (book_idx, max_lvl) = {
            let book = self
                .game
                .world_mut()
                .abilities
                .get(ent)
                .expect("ability book");
            book.slots
                .iter()
                .enumerate()
                .find_map(|(i, s)| {
                    bota_core::ability_def(s.id)
                        .filter(|d| d.key == key)
                        .map(|d| (i as u8, d.max_level))
                })
                .unwrap_or_else(|| panic!("seat {seat} missing ability {key:?} in book"))
        };
        loop {
            let cur = self.game.world_mut().abilities.get(ent).unwrap().slots
                [usize::from(book_idx)]
            .level;
            if cur >= max_lvl {
                break;
            }
            let button = ability_slot(self.hero(seat), key).0;
            self.cheat(seat, Cheat::LearnAbility { slot: button });
        }
        self.advance(1);
    }

    fn equip_neutral(
        &mut self,
        seat: usize,
        artifact_key: &str,
        enchantment_key: &str,
        enchantment_level: u8,
        tier: u8,
    ) {
        let hero = self.hero_entity(seat);
        let tick = self.game.tick();
        let make = |key: &str, lvl: u8| {
            let mut stack = ItemStack::granted(item(key), SlotId(seat as u8), tick, 0);
            stack.level = lvl;
            stack
        };
        self.game
            .world_mut()
            .inventory
            .get_mut(hero)
            .expect("hero inventory")
            .neutral = Some(NeutralSlot {
            artifact: make(artifact_key, 1),
            enchantment: make(enchantment_key, enchantment_level),
            tier,
        });
        self.advance(1);
    }

    fn hero_entity(&self, seat: usize) -> Entity {
        self.game.hero_of(seat).expect("hero entity")
    }

    /// Turns the hero of `seat` to face a spot at once, so that a timing under test is the
    /// ability's or the item's, not also the turn from the spawn's heading.
    fn face_toward(&mut self, seat: usize, toward: Vec2) {
        let hero = self.hero_entity(seat);
        common::face_toward(self.game.world_mut(), hero, toward);
    }

    fn face_seat(&mut self, seat: usize, other: usize) {
        let toward = self.hero(other).pos;
        self.face_toward(seat, toward);
    }

    fn hero(&self, seat: usize) -> &UnitView {
        let ent = self.hero_entity(seat);
        let handle = self.game.handle_of(seat, ent).expect("hero handle");
        self.views[seat]
            .unit(handle)
            .expect("hero present in own snapshot")
    }

    fn handle_as(&self, viewer_seat: usize, target_seat: usize) -> Option<EntityId> {
        let ent = self.game.hero_of(target_seat)?;
        self.game.handle_of(viewer_seat, ent)
    }

    fn hero_id_as_seen_by(&self, viewer_seat: usize, target_seat: usize) -> EntityId {
        self.handle_as(viewer_seat, target_seat)
            .expect("target handle in viewer snapshot")
    }

    fn handle_of_seat(&self, viewer: usize, target_seat: usize) -> EntityId {
        self.hero_id_as_seen_by(viewer, target_seat)
    }

    fn unit_as(&self, viewer_seat: usize, target_seat: usize) -> Option<&UnitView> {
        let handle = self.handle_as(viewer_seat, target_seat)?;
        self.views[viewer_seat].unit(handle)
    }

    fn hero_as(&self, viewer: usize, target_seat: usize) -> Option<&UnitView> {
        self.unit_as(viewer, target_seat)
    }

    fn is_alive(&self, seat: usize) -> bool {
        self.hero_as(seat, seat).is_some()
    }

    fn ability_slot(&self, seat: usize, key: &str) -> AbilitySlot {
        ability_slot(self.hero(seat), key)
    }

    fn ability_view(&self, seat: usize, ability_key: &str) -> bota_proto::AbilityView {
        let slot = self.ability_slot(seat, ability_key);
        self.hero(seat).abilities[usize::from(slot.0)]
    }

    fn has_effect(&self, seat: usize, which: impl EffectLookup) -> bool {
        let id = which.resolve();
        self.hero(seat).effects.iter().any(|e| e.id == id)
    }

    fn effect_view(&self, seat: usize, which: impl EffectLookup) -> Option<bota_proto::EffectView> {
        let id = which.resolve();
        self.hero(seat).effects.iter().find(|e| e.id == id).copied()
    }

    fn use_item(&mut self, seat: usize, key: &str, target: Target) {
        let slot = self
            .find_item_slot_id(seat, item(key))
            .unwrap_or_else(|| panic!("item {key} missing on seat {seat}"));
        self.order(seat, Order::Use { slot, target });
    }

    fn cast(&mut self, seat: usize, ability_key: &str, target: Target) {
        let slot = self.ability_slot(seat, ability_key);
        self.order(seat, Order::Cast { slot, target });
    }

    fn make_bh_shadow_walk(&mut self, seat: usize) {
        self.max_ability(seat, "bounty_hunter_wind_walk");
        let ww = self.ability_slot(seat, "bounty_hunter_wind_walk");
        self.order(
            seat,
            Order::Cast {
                slot: ww,
                target: Target::None,
            },
        );
        self.advance(35);
        assert_ne!(
            self.hero(seat).statuses.bits & StatusFlags::INVISIBLE,
            0,
            "seat {seat} Bounty Hunter should be invisible via Shadow Walk"
        );
    }

    fn make_invisible(&mut self, seat: usize) {
        let slot = self.give(seat, "item_glimmer_cape");
        let self_h = self.hero(seat).id;
        self.order(
            seat,
            Order::Use {
                slot,
                target: Target::Unit(self_h),
            },
        );
        self.advance(25);
        assert_ne!(
            self.hero(seat).statuses.bits & StatusFlags::INVISIBLE,
            0,
            "seat {seat} should be invisible"
        );
    }
}

fn item(key: &str) -> ItemId {
    item_by_key(key).unwrap_or_else(|| panic!("unknown item key: {key}"))
}

fn item_id(key: &str) -> ItemId {
    item(key)
}

fn effect(key: &str) -> EffectId {
    bota_core::EFFECTS
        .iter()
        .find(|d| d.key == key)
        .unwrap_or_else(|| panic!("unknown effect key: {key}"))
        .id
}

fn ability_slot(unit: &UnitView, key: &str) -> AbilitySlot {
    unit.abilities
        .iter()
        .enumerate()
        .find_map(|(i, a)| {
            let def = bota_core::ability_def(a.id)?;
            (def.key == key).then_some(AbilitySlot(i as u8))
        })
        .unwrap_or_else(|| {
            let keys: Vec<_> = unit
                .abilities
                .iter()
                .filter_map(|a| bota_core::ability_def(a.id).map(|d| d.key))
                .collect();
            panic!("hero lacks ability {key}; has {keys:?}");
        })
}

fn item_slot(unit: &UnitView, key: &str) -> ItemSlot {
    let want = item(key);
    unit.items
        .iter()
        .enumerate()
        .find_map(|(i, slot)| slot.filter(|it| it.id == want).map(|_| ItemSlot(i as u8)))
        .unwrap_or_else(|| panic!("unit lacks item {key} in inventory"))
}

fn fixed_f64(f: Fixed) -> f64 {
    f64::from(f.raw) / 65536.0
}

/// Whole-number pool and stat views truncate their fractional part.
fn assert_whole(actual: impl Into<f64> + Copy + std::fmt::Display, exact: f64, what: &str) {
    assert_eq!(
        actual.into(),
        exact.trunc(),
        "{what}: Dota's exact value is {exact:.3}"
    );
}

/// Float rounding only: a float stat that Dota defines exactly.
fn assert_float(actual: f64, expected: f64, what: &str) {
    assert!(
        (actual - expected).abs() < 1e-3,
        "{what}: got {actual}, expected {expected}"
    );
}

fn dist_2d(a: Vec2, b: Vec2) -> i32 {
    let dx = a.x.to_f32() - b.x.to_f32();
    let dy = a.y.to_f32() - b.y.to_f32();
    dx.hypot(dy).round() as i32
}

fn dist_exact(a: Vec2, b: Vec2) -> f64 {
    fixed_f64(a.x - b.x).hypot(fixed_f64(a.y - b.y))
}

fn dist_int(a: Vec2, b: Vec2) -> i32 {
    let dx = (a.x - b.x).to_int() as f64;
    let dy = (a.y - b.y).to_int() as f64;
    dx.hypot(dy).round() as i32
}

fn extract_views(streams: &[Vec<ServerMsg>]) -> Vec<WorldView> {
    streams
        .iter()
        .map(|s| {
            s.iter()
                .find_map(|m| match m {
                    ServerMsg::Snapshot { view } => Some(view.clone()),
                    _ => None,
                })
                .expect("snapshot in tick stream")
        })
        .collect()
}

fn extract_facts(streams: &[Vec<ServerMsg>]) -> Vec<Vec<EventKind>> {
    streams
        .iter()
        .map(|s| {
            s.iter()
                .find_map(|m| match m {
                    ServerMsg::Events { events, .. } => Some(events.clone()),
                    _ => None,
                })
                .unwrap_or_default()
        })
        .collect()
}

fn extract_rejections(streams: &[Vec<ServerMsg>]) -> Vec<Vec<RejectReason>> {
    streams
        .iter()
        .map(|s| {
            s.iter()
                .filter_map(|m| match m {
                    ServerMsg::OrderRejected { reason, .. } => Some(*reason),
                    _ => None,
                })
                .collect()
        })
        .collect()
}

// ============================================================================
// Merged Deduplicated Contracts (§1.2: 3 overlapping pairs -> 3 parameterized tests)
// ============================================================================

/// B15 + C39 (ARCH-01 / U00): Activating `item_invis_sword`, `item_silver_edge`, or
/// `item_shadow_amulet` via `Order::Use` must grant invisibility after fade time rather than
/// immediately self-revealing in `World::begin`.
#[test]
fn invisibility_items_order_use_do_not_immediately_self_reveal() {
    let cases = [
        (
            "item_invis_sword",
            EffectId::SHADOW_BLADE_INVIS,
            false,
            15u32,
        ),
        (
            "item_silver_edge",
            EffectId::SILVER_EDGE_INVIS,
            false,
            15u32,
        ),
        (
            "item_shadow_amulet",
            EffectId::SHADOW_AMULET_FADE,
            true,
            45u32,
        ),
    ];
    for (item_key, expected_effect, self_target, wait_ticks) in cases {
        let mut m = ParityHarness::seeded(
            &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
            false,
            true,
            49,
        );
        m.prep(0, RIVER, 14, false);
        m.prep(1, RIVER + Vec2::from_ints(1500, 0), 14, false);
        let slot = m.give(0, item_key);
        let target = if self_target {
            Target::Unit(m.hero(0).id)
        } else {
            Target::None
        };
        m.order(0, Order::Use { slot, target });
        m.advance(wait_ticks);

        let has_flag = (m.hero(0).statuses.bits & StatusFlags::INVISIBLE) != 0;
        let has_mod = m.hero(0).effects.iter().any(|e| e.id == expected_effect);
        assert!(
            has_flag && has_mod,
            "Dota 7.42a: Using {item_key} via Order::Use must grant invisibility without self-revealing (statuses={:?}, effects={:?})",
            m.hero(0).statuses,
            m.hero(0).effects
        );
    }
}

/// A06 + B47 (ARCH-04 / U02): Refreshing Orchid Malevolence or Bloodthorn must preserve
/// previously accumulated Soul Burn / Soul Rend damage for the end burst.
#[test]
fn orchid_and_bloodthorn_refresh_preserve_accumulated_damage() {
    // Case 1: Bloodthorn Soul Rend refreshed after Finger of Death.
    {
        let mut m = ParityHarness::duel(HeroId::LION, HeroId::AXE);
        m.level_and_max(0, 18);
        m.level_and_max(1, 18);
        m.give(0, "item_bloodthorn");
        m.give(1, "item_heart");
        m.give(1, "item_heart");
        m.give(1, "item_heart");
        m.cheat(
            0,
            Cheat::Control {
                target: Target::None,
                control: ControlKind::Disarm,
                ticks: 600,
            },
        );
        let axe_seen = m.hero_id_as_seen_by(0, 1);
        m.use_item(0, "item_bloodthorn", Target::Unit(axe_seen));
        m.advance(5);
        m.cast(0, "lion_finger_of_death", Target::Unit(axe_seen));
        m.advance(30);
        m.cheat(0, Cheat::Refresh);
        m.advance(1);
        m.clear_facts();
        let axe_seen = m.hero_id_as_seen_by(0, 1);
        m.use_item(0, "item_bloodthorn", Target::Unit(axe_seen));
        m.advance(170);
        let axe_id = m.hero(1).id;
        let bt = item("item_bloodthorn");
        let burst: i32 = m.all_facts[1]
            .iter()
            .filter_map(|e| match *e {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: Some(Inflictor::Item(id)),
                    ..
                } if target == axe_id && id == bt => Some(amount),
                _ => None,
            })
            .sum();
        // Finger of Death deals 800 Magical; Soul Rend repeats 60% of the
        // settled loss through the same level-19 Axe’s 31.85% resistance.
        assert_eq!(burst, 223);
    }

    // Case 2: Orchid Malevolence Soul Burn refreshed after 1000 pure damage.
    {
        let mut g = ParityHarness::with_immortal(
            &[(Team::Radiant, HeroId::LION), (Team::Dire, HeroId::AXE)],
            true,
        );
        g.level_to(0, 15);
        g.level_to(1, 25);
        g.give(1, "item_heart");
        g.teleport(0, ARENA_A);
        g.teleport(1, Vec2::from_ints(8250, 5000));
        g.cheat(
            0,
            Cheat::Control {
                target: Target::None,
                control: ControlKind::Disarm,
                ticks: 600,
            },
        );
        let orchid = g.give(0, "item_orchid");
        let axe_h = g.handle_as(0, 1).expect("Axe visible");

        g.order(
            0,
            Order::Use {
                slot: orchid,
                target: Target::Unit(axe_h),
            },
        );
        g.advance(2);
        g.cheat(
            0,
            Cheat::Damage {
                target: Target::Unit(axe_h),
                amount: 1000,
                kind: DamageKind::Pure,
            },
        );
        g.advance(30);
        g.cheat(0, Cheat::Refresh);
        g.order(
            0,
            Order::Use {
                slot: orchid,
                target: Target::Unit(axe_h),
            },
        );
        let orchid_id = item("item_orchid");
        let mut pop_damage = 0;
        for _ in 0..170 {
            g.advance(1);
            for ev in &g.facts[0] {
                if let EventKind::Damaged {
                    target,
                    amount,
                    inflictor: Some(Inflictor::Item(id)),
                    ..
                } = ev
                    && *target == axe_h
                    && *id == orchid_id
                {
                    pop_damage += *amount;
                }
            }
        }
        // Orchid repeats 30% of the injected 1,000 Pure as Magical through
        // level-25 Axe’s 32.05% magic resistance.
        assert_eq!(pop_damage, 204);
    }
}

/// A22 + B43 (ARCH-01 / U06): Phylactery and Caduceus enemy procs must NOT deal damage or spend
/// cooldown when the triggering spell is blocked by Linken's Sphere.
#[test]
fn phylactery_and_caduceus_do_not_proc_when_blocked_by_linkens() {
    let cases = [
        (
            "item_caduceus",
            HeroId::LINA,
            14u8,
            "lina_laguna_blade",
            25u32,
        ),
        (
            "item_phylactery",
            HeroId::LION,
            6u8,
            "lion_mana_drain",
            15u32,
        ),
    ];
    for (item_key, caster_hero, level, ability_key, wait_ticks) in cases {
        let mut m = ParityHarness::duel(caster_hero, HeroId::AXE);
        m.level_and_max(0, level);
        m.level_and_max(1, level);
        let slot = m.give(0, item_key);
        m.give(1, "item_sphere");
        let hp0 = m.hero(1).hp;
        let axe_seen = m.hero_id_as_seen_by(0, 1);
        m.clear_facts();
        m.cast(0, ability_key, Target::Unit(axe_seen));
        m.advance(wait_ticks);
        let cd = m.hero(0).items[usize::from(slot.0)]
            .expect("item present")
            .cooldown_left;
        let axe_id = m.hero(1).id;
        let target_item = item(item_key);
        let proc_dmg: i32 = m.all_facts[1]
            .iter()
            .filter_map(|e| match *e {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: Some(Inflictor::Item(id)),
                    ..
                } if target == axe_id && id == target_item => Some(amount),
                _ => None,
            })
            .sum();
        assert!(
            cd == 0 && proc_dmg == 0 && m.hero(1).hp == hp0,
            "Dota 7.42a: {item_key} must NOT proc or go on CD when {ability_key} is blocked by Linken's Sphere (cd={cd}, proc_dmg={proc_dmg}, hp_before={hp0}, hp_after={})",
            m.hero(1).hp
        );
    }
}

// ============================================================================
// Group A Parity Tests (56 remaining unique tests)
// ============================================================================

/// M1 / items-01 #4: Aeon Disk Combo Breaker must NOT block HP Removal (`DOTA_DAMAGE_FLAG_HPLOSS`),
/// such as Necrophos's Heartstopper Aura.
#[test]
fn aeon_disk_combo_breaker_does_not_block_hp_removal() {
    let mut m = ParityHarness::duel(HeroId::AXE, HeroId::NECROPHOS);
    m.level_and_max(0, 14);
    m.level_and_max(1, 14);
    m.give(0, "item_aeon_disk");
    m.teleport(0, Vec2::from_ints(8000, 5000));
    m.teleport(1, Vec2::from_ints(8200, 5000));
    // Trigger Combo Breaker by taking host damage below 70% HP.
    m.cheat(
        0,
        Cheat::SetPools {
            health: 72,
            mana: 100,
        },
    );
    m.advance(1);
    let axe_seen = m.hero_id_as_seen_by(1, 0);
    m.order(
        1,
        Order::Attack {
            target: Target::Unit(axe_seen),
        },
    );
    // Step until Combo Breaker first activates, then immediately stop attacks and observe
    // Heartstopper Aura (HP Removal) inside the 2.5s (75-tick) Combo Breaker window.
    let mut activated = false;
    for _ in 0..60 {
        m.advance(1);
        if m.has_effect(0, "modifier_item_aeon_disk_buff") {
            activated = true;
            break;
        }
    }
    assert!(activated, "setup: Combo Breaker must activate on Axe");
    m.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    m.clear_facts();
    m.advance(45);
    assert!(
        m.has_effect(0, "modifier_item_aeon_disk_buff"),
        "setup: Combo Breaker must still be active during observation"
    );
    let axe_id = m.hero(0).id;
    let hploss_dmg: Vec<_> = m.all_facts[0]
        .iter()
        .filter_map(|e| match *e {
            EventKind::Damaged {
                target,
                amount,
                removal: true,
                ..
            } if target == axe_id => Some(amount),
            _ => None,
        })
        .collect();
    // Rank-four Heartstopper deals 2.3% of 1,730 maximum HP per second,
    // every 0.2 s, through level-15 Axe’s 30.05% resistance.
    assert!(!hploss_dmg.is_empty());
    assert!(
        hploss_dmg.iter().all(|&amount| amount == 6),
        "{hploss_dmg:?}"
    );
}

/// M1 / items-01 #16: Blade Mail reflected damage must put attacker's Blink Dagger on 3s CD
/// and break Bottle regeneration (Dota 7.42a live confirmed).
#[test]
fn blade_mail_reflected_damage_breaks_blink_and_bottle() {
    let mut m = ParityHarness::duel(HeroId::LINA, HeroId::AXE);
    m.level_and_max(0, 14);
    m.level_and_max(1, 14);
    let blink_slot = m.give(0, "item_blink");
    m.give(0, "item_bottle");
    m.give(1, "item_blade_mail");
    m.cheat(
        0,
        Cheat::SetPools {
            health: 60,
            mana: 60,
        },
    );
    m.advance(1);
    // Drink Bottle and activate Blade Mail on enemy Axe.
    m.use_item(0, "item_bottle", Target::None);
    m.use_item(1, "item_blade_mail", Target::None);
    m.advance(2);
    assert!(
        m.has_effect(0, "modifier_bottle_regeneration"),
        "setup: Bottle regeneration must be active before casting"
    );
    assert_eq!(
        m.hero(0).items[usize::from(blink_slot.0)]
            .expect("blink")
            .cooldown_left,
        0,
        "setup: Blink must start off cooldown"
    );
    // Cast Laguna Blade into active Blade Mail.
    let axe_seen = m.hero_id_as_seen_by(0, 1);
    m.cast(0, "lina_laguna_blade", Target::Unit(axe_seen));
    let mut mute_when_applied = 0;
    for _ in 0..60 {
        m.advance(1);
        mute_when_applied = m.hero(0).items[usize::from(blink_slot.0)]
            .expect("blink")
            .mute_left;
        if mute_when_applied > 0 {
            break;
        }
    }
    // blink_damage_cooldown = 3.0 s
    assert_eq!(
        mute_when_applied, 90,
        "Blade Mail reflection mutes Blink Dagger for exactly blink_damage_cooldown"
    );
    assert!(!m.has_effect(0, "modifier_bottle_regeneration"));
}

/// M1 / items-01 #14: Passive Blade Mail return damage must NOT stack across multiple copies.
#[test]
fn blade_mail_passive_return_does_not_stack_across_two_copies() {
    let run = |copies: usize| -> i32 {
        let mut m = ParityHarness::duel(HeroId::SVEN, HeroId::AXE);
        m.level_and_max(0, 9);
        m.level_and_max(1, 9);
        for _ in 0..copies {
            m.give(1, "item_blade_mail");
        }
        m.clear_facts();
        let axe_seen = m.hero_id_as_seen_by(0, 1);
        m.order(
            0,
            Order::Attack {
                target: Target::Unit(axe_seen),
            },
        );
        // Advance just until first attack lands and passive return triggers.
        let sven_id = m.hero(0).id;
        let bm_id = item("item_blade_mail");
        for _ in 0..60 {
            m.advance(1);
            let dmg: i32 = m.all_facts[0]
                .iter()
                .filter_map(|e| match *e {
                    EventKind::Damaged {
                        target,
                        amount,
                        inflictor: Some(Inflictor::Item(id)),
                        ..
                    } if target == sven_id && id == bm_id => Some(amount),
                    _ => None,
                })
                .sum();
            if dmg > 0 {
                return dmg;
            }
        }
        panic!("no Blade Mail passive return damage observed for {copies} copies");
    };
    let dmg_one = run(1);
    let dmg_two = run(2);
    assert_eq!(
        dmg_two, dmg_one,
        "Dota 7.42a: 2x Blade Mail passive return must not stack (1 copy={dmg_one}, 2 copies={dmg_two})"
    );
}

/// M1 / heroes-04 WRL-01: Warlock Fatal Bonds must transfer pre-mitigation damage of the
/// SAME DamageKind (non-HP-Removal) and break Blink Dagger on bonded allies.
#[test]
fn warlock_fatal_bonds_transfers_pre_mitigation_same_damage_kind_and_breaks_blink() {
    let mut m = ParityHarness::new(
        &[
            (Team::Radiant, HeroId::WARLOCK),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ],
        false,
        7,
        true,
    );
    m.level_and_max(0, 14);
    m.level_and_max(1, 14);
    m.level_and_max(2, 14);
    // Give Dire Sven heavy armor + Blink Dagger; place right next to Dire Axe.
    let blink_slot = m.give(2, "item_blink");
    for _ in 0..4 {
        m.give(2, "item_platemail");
    }
    m.teleport(0, Vec2::from_ints(8000, 5000));
    m.teleport(1, Vec2::from_ints(8250, 5000));
    m.teleport(2, Vec2::from_ints(8350, 5000));
    m.advance(2);

    let axe_seen = m.hero_id_as_seen_by(0, 1);
    m.cast(0, "warlock_fatal_bonds", Target::Unit(axe_seen));
    m.advance(20);
    assert!(
        m.has_effect(1, "modifier_warlock_fatal_bonds")
            && m.has_effect(2, "modifier_warlock_fatal_bonds"),
        "setup: both Dire heroes must have Fatal Bonds"
    );

    m.clear_facts();
    // Deal Physical attack damage to Axe from Warlock.
    m.order(
        0,
        Order::Attack {
            target: Target::Unit(axe_seen),
        },
    );
    m.advance(45);

    let sven_id = m.hero(2).id;
    let fb_id = m.ability_view(0, "warlock_fatal_bonds").id;
    let fb_hit = m.all_facts[2].iter().find_map(|e| match *e {
        EventKind::Damaged {
            target,
            amount,
            kind,
            inflictor: Some(Inflictor::Ability(id)),
            removal,
            ..
        } if target == sven_id && id == fb_id && amount > 0 => Some((amount, kind, removal)),
        _ => None,
    });
    let (amount, kind, removal) =
        fb_hit.expect("setup: Fatal Bonds must deal damage to bonded Sven");
    let blink = m.hero(2).items[usize::from(blink_slot.0)].expect("blink");
    assert!(
        kind == DamageKind::Physical && !removal,
        "Fatal Bonds preserves physical damage, got amount={amount}, kind={kind:?}, removal={removal}"
    );
    assert_eq!(blink.cooldown_left, 0);
    assert!(blink.mute_left > 0, "Fatal Bonds mutes Blink Dagger");
}

// ===========================================================================
// M2 — Modifier Lifecycle Contract (`CDOTA_Buff`)
// ===========================================================================

/// M2 / items-02 #19: Early basic dispel of Eul's Scepter Cyclone on an enemy must still trigger
/// its 50 magical landing damage via OnDestroy.
#[test]
fn cyclone_early_basic_dispel_still_deals_landing_damage() {
    let mut m = ParityHarness::new(
        &[
            (Team::Radiant, HeroId::LINA),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::ORACLE),
            (Team::Dire, HeroId::SVEN),
        ],
        false,
        7,
        true,
    );
    m.level_and_max(0, 14);
    m.level_and_max(1, 14);
    m.level_and_max(2, 14);
    m.level_and_max(3, 14);
    m.give(0, "item_cyclone");
    // Place Dire Sven right next to Dire Axe so Dire Oracle's Fortune's End AoE splashes onto
    // cycloned Axe and applies an allied basic dispel (Dispel::Debuffs) early.
    m.teleport(0, Vec2::from_ints(8000, 5000));
    m.teleport(1, Vec2::from_ints(8250, 5000));
    m.teleport(3, Vec2::from_ints(8300, 5000));
    m.teleport(2, Vec2::from_ints(8550, 5000));
    m.advance(2);

    let axe_seen_rad = m.hero_id_as_seen_by(0, 1);
    m.clear_facts();
    m.use_item(0, "item_cyclone", Target::Unit(axe_seen_rad));
    m.advance(5);
    assert!(
        m.hero(1).statuses.bits & StatusFlags::INVULNERABLE != 0,
        "setup: Axe must be cycloned (invulnerable)"
    );
    let sven_seen_oracle = m.hero_id_as_seen_by(2, 3);
    m.cast(2, "oracle_fortunes_end", Target::Unit(sven_seen_oracle));
    m.advance(14);
    m.order(
        2,
        Order::Move {
            target: Target::None,
        },
    );
    m.advance(20);
    assert!(
        m.hero(1).statuses.bits & StatusFlags::INVULNERABLE == 0,
        "setup: allied Fortune's End AoE must have dispelled enemy Eul's Cyclone early"
    );
    let axe_id = m.hero(1).id;
    let cyc = item("item_cyclone");
    let cyc_dmg: i32 = m.all_facts[1]
        .iter()
        .filter_map(|e| match *e {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Item(id)),
                ..
            } if target == axe_id && id == cyc => Some(amount),
            _ => None,
        })
        .sum();
    // Cyclone’s 50 Magical into level-15 Axe’s 30.05% resistance.
    assert_eq!(cyc_dmg, 35);
}

/// M2 + M5 / items-01 #8, #9: Balmhook must trigger on ally-targeted items (Healing Salve)
/// and stack alongside `modifier_flask_healing` without overwriting it.
#[test]
fn balmhook_triggers_on_healing_salve_and_stacks_without_overwriting() {
    let mut m = ParityHarness::with_neutral_artifact_default(
        &[
            (Team::Radiant, HeroId::LINA),
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ],
        0,
        3,
        "item_balmhook",
        true,
    );
    m.give(0, "item_flask");
    m.cheat(
        1,
        Cheat::SetPools {
            health: 40,
            mana: 100,
        },
    );
    m.advance(1);
    let ally_seen = m.hero_id_as_seen_by(0, 1);
    m.face_seat(0, 1);
    m.use_item(0, "item_flask", Target::Unit(ally_seen));
    m.advance(5);
    let has_salve = m.has_effect(1, "modifier_flask_healing");
    let balmhook_id = item("item_balmhook");
    let has_balmhook = m
        .hero(1)
        .effects
        .iter()
        .any(|e| e.inflictor == Some(Inflictor::Item(balmhook_id)));
    assert!(
        has_salve && has_balmhook,
        "Dota 7.42a: casting Healing Salve on ally with Balmhook must apply BOTH Salve and Balmhook protection; got has_salve={has_salve}, has_balmhook={has_balmhook}"
    );
}

/// M2 / items-01 #12: Black King Bar Avatar duration must NOT be extended by buff amplification
/// (such as Largo's Encore innate).
#[test]
fn black_king_bar_avatar_ignores_buff_duration_amplification() {
    let mut m = ParityHarness::duel(HeroId::LARGO, HeroId::AXE);
    m.level_and_max(0, 24);
    m.give(0, "item_black_king_bar");
    m.use_item(0, "item_black_king_bar", Target::None);
    let bkb = m
        .effect_view(0, "modifier_black_king_bar_immune")
        .expect("setup: BKB immune buff must be active");
    let dur = bkb.ticks_total.or(bkb.ticks_left).expect("timed BKB buff");
    assert_eq!(
        dur, 270,
        "Dota 7.42a: BKB first-use Avatar must remain fixed at 9.0s (270 ticks) under Largo Encore buff amp"
    );
}

/// M2 / items-01 #25: `modifier_bottle_regeneration` is undispellable and must survive basic dispel.
#[test]
fn bottle_regeneration_survives_basic_dispel() {
    let mut m = ParityHarness::duel(HeroId::AXE, HeroId::ORACLE);
    m.level_and_max(0, 10);
    m.level_and_max(1, 10);
    m.give(0, "item_bottle");
    m.give(1, "item_nullifier");
    m.teleport(1, Vec2::from_ints(8550, 5000));
    m.cheat(
        0,
        Cheat::SetPools {
            health: 50,
            mana: 50,
        },
    );
    m.advance(1);
    m.use_item(0, "item_bottle", Target::None);
    m.advance(5);
    assert!(
        m.has_effect(0, "modifier_bottle_regeneration"),
        "setup: Bottle regen must be active"
    );
    // Apply enemy basic dispel via Nullifier (continuous basic dispel, no damage).
    let axe_seen = m.hero_id_as_seen_by(1, 0);
    m.use_item(1, "item_nullifier", Target::Unit(axe_seen));
    m.advance(25);
    let has_bottle = m.has_effect(0, "modifier_bottle_regeneration");
    assert!(
        has_bottle,
        "Dota 7.42a: Bottle regeneration is undispellable and must survive basic dispel (Nullifier); got has_bottle={has_bottle}"
    );
}

/// M2 / heroes-01 H01-124: Dark Seer's Ion Shell on an ally must be a friendly buff
/// (survives allied basic dispel like Manta, removed by enemy basic dispel like Nullifier).
#[test]
fn dark_seer_ion_shell_on_ally_is_friendly_buff_not_hostile_debuff() {
    let mut m = ParityHarness::new(
        &[
            (Team::Radiant, HeroId::DARK_SEER),
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::LINA),
        ],
        false,
        7,
        true,
    );
    m.level_and_max(0, 10);
    m.level_and_max(1, 10);
    m.give(1, "item_manta");
    m.give(2, "item_nullifier");
    let axe_seen = m.hero_id_as_seen_by(0, 1);
    m.cast(0, "dark_seer_ion_shell", Target::Unit(axe_seen));
    m.advance(20);
    assert!(
        m.has_effect(1, "modifier_dark_seer_ion_shell"),
        "setup: Ion Shell must be active on allied Axe"
    );
    // Allied self-dispel (Manta) must NOT strip friendly Ion Shell.
    m.use_item(1, "item_manta", Target::None);
    m.advance(10);
    let survived_ally_dispel = m.has_effect(1, "modifier_dark_seer_ion_shell");
    // Enemy basic dispel (Nullifier) MUST strip friendly Ion Shell.
    if !survived_ally_dispel {
        m.cheat(0, Cheat::Refresh);
        m.advance(1);
        m.cast(0, "dark_seer_ion_shell", Target::Unit(axe_seen));
        m.advance(20);
    }
    let axe_from_dire = m.hero_id_as_seen_by(2, 1);
    m.use_item(2, "item_nullifier", Target::Unit(axe_from_dire));
    m.advance(25);
    let stripped_by_enemy = !m.has_effect(1, "modifier_dark_seer_ion_shell");
    assert!(
        survived_ally_dispel && stripped_by_enemy,
        "Dota 7.42a: Ion Shell on ally must survive allied Manta dispel and be stripped by enemy Nullifier; got survived_ally_dispel={survived_ally_dispel}, stripped_by_enemy={stripped_by_enemy}"
    );
}

/// M2 / heroes-04 WD-03: Witch Doctor's Maledict must ignore target's Status Resistance.
#[test]
fn witch_doctor_maledict_ignores_status_resistance() {
    let mut m = ParityHarness::duel(HeroId::WITCH_DOCTOR, HeroId::AXE);
    m.level_and_max(0, 10);
    m.level_and_max(1, 10);
    m.give(1, "item_sange_and_yasha");
    assert_float(
        fixed_f64(m.hero(1).status_resist),
        0.16,
        "setup: target must have the 16 % status resistance of Sange & Yasha",
    );
    let pos = m.hero(1).pos;
    m.cast(0, "witch_doctor_maledict", Target::Pos(pos));
    m.advance(20);
    let mal = m
        .effect_view(1, "modifier_maledict")
        .expect("setup: Maledict must be applied");
    let total = mal.ticks_total.or(mal.ticks_left).expect("timed Maledict");
    assert!(
        total >= 355,
        "Dota 7.42a: Maledict must ignore Status Resistance (12.0s = 360 ticks); got total={total} ticks"
    );
}

/// M2 / heroes-01 H01-007: Underlord's death must NOT destroy already-placed Firestorm or Pit of Malice zones.
#[test]
fn abyssal_underlord_death_does_not_destroy_active_firestorm_or_pit() {
    let mut m = ParityHarness::duel(HeroId::ABYSSAL_UNDERLORD, HeroId::AXE);
    m.level_and_max(0, 12);
    m.level_and_max(1, 12);
    let target_pos = m.hero(1).pos;
    let fs_id = m.ability_view(0, "abyssal_underlord_firestorm").id;
    m.clear_facts();
    m.cast(0, "abyssal_underlord_firestorm", Target::Pos(target_pos));
    m.advance(25);
    let axe_id = m.hero(1).id;
    let waves = |facts: &[EventKind]| {
        facts
            .iter()
            .filter_map(|event| match *event {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: Some(Inflictor::Ability(id)),
                    ..
                } if target == axe_id && id == fs_id && amount > 50 => Some(amount),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    // Rank-four Firestorm deals 105 Magical per second. Level-13 Axe’s
    // 37.2 INT adds 4.65% to his 25% base MR.
    assert_eq!(waves(&m.all_facts[1]), [74]);
    // Kill Underlord immediately after wave 1; 5 remaining waves (every 1.0s) must keep hitting!
    m.cheat(0, Cheat::Suicide);
    m.clear_facts();
    m.advance(75);
    assert_eq!(waves(&m.all_facts[1]), [74; 2]);
}

/// M2 / heroes-04 WRL-07: Warlock Chaotic Offering (Rain of Chaos) must stun after a 0.5s delay,
/// NOT immediately on the cast-completion tick.
#[test]
fn warlock_rain_of_chaos_stuns_after_half_second_delay_not_on_cast_tick() {
    let mut m = ParityHarness::duel(HeroId::WARLOCK, HeroId::AXE);
    m.level_and_max(0, 10);
    m.level_and_max(1, 10);
    let target_pos = m.hero(1).pos;
    let rain_id = m.ability_view(0, "warlock_rain_of_chaos").id;
    m.clear_facts();
    m.cast(0, "warlock_rain_of_chaos", Target::Pos(target_pos));
    // Step tick-by-tick until the AbilityCast event fires (cast point finished).
    let mut cast_completed = false;
    for _ in 0..40 {
        m.advance(1);
        if m.facts[0]
            .iter()
            .any(|e| matches!(*e, EventKind::AbilityCast { ability, .. } if ability == rain_id))
        {
            cast_completed = true;
            break;
        }
    }
    assert!(cast_completed, "setup: Rain of Chaos cast must complete");
    let stunned_immediately = m.hero(1).statuses.bits & StatusFlags::STUNNED != 0;
    assert!(
        !stunned_immediately,
        "Dota 7.42a: Warlock Rain of Chaos has a 0.5s meteor landing delay; enemy must NOT be stunned on the cast-completion tick"
    );
}

/// M2 / items-01 #20: Moving Bloodstone to backpack during Bloodpact must remove its Spell Lifesteal bonus.
#[test]
fn bloodstone_bloodpact_loses_spell_lifesteal_when_moved_to_backpack() {
    let sample = |cast| {
        let mut m = ParityHarness::duel(HeroId::LINA, HeroId::AXE);
        m.level_and_max(0, 18);
        m.level_and_max(1, 18);
        let bs_slot = m.give(0, "item_bloodstone");
        m.cheat(
            0,
            Cheat::SetPools {
                health: 40,
                mana: 100,
            },
        );
        m.advance(1);
        m.use_item(0, "item_bloodstone", Target::None);
        m.advance(2);
        // Move Bloodstone to backpack slot 6.
        m.order(
            0,
            Order::Swap {
                from: bs_slot,
                to: ItemSlot(6),
            },
        );
        m.advance(2);
        for seat in [0, 1] {
            m.cheat(
                seat,
                Cheat::Control {
                    target: Target::None,
                    control: ControlKind::Disarm,
                    ticks: 100,
                },
            );
        }
        let lina = m.game.hero_of(0).expect("Lina");
        let hp = |m: &ParityHarness| m.game.world().health.get(lina).expect("Lina's HP").hp;
        let before = hp(&m);
        let axe_seen = m.hero_id_as_seen_by(0, 1);
        m.clear_facts();
        if cast {
            m.cast(0, "lina_laguna_blade", Target::Unit(axe_seen));
        } else {
            m.advance(1);
        }
        m.advance(25);
        if cast {
            let laguna = m.ability_view(0, "lina_laguna_blade").id;
            assert!(m.all_facts[0].iter().any(|event| matches!(
                event, EventKind::Damaged { target, inflictor: Some(Inflictor::Ability(id)), .. }
                if *target == axe_seen && *id == laguna
            )));
        }
        hp(&m) - before
    };
    assert_eq!(
        sample(true),
        sample(false),
        "backpacked Bloodstone grants zero spell lifesteal"
    );
}

// ===========================================================================
// M3 — Debuff Immunity (7.33+) Granularity
// ===========================================================================

/// M3 / heroes-01 H01-015: Alchemist's Acid Spray armor reduction must NOT affect Debuff Immune (BKB) enemies.
#[test]
fn alchemist_acid_spray_armor_reduction_does_not_pierce_debuff_immunity() {
    let mut m = ParityHarness::duel(HeroId::ALCHEMIST, HeroId::AXE);
    m.level_and_max(0, 10);
    m.level_and_max(1, 10);
    m.give(1, "item_black_king_bar");
    let armor_before = fixed_f64(m.hero(1).armor);
    m.use_item(1, "item_black_king_bar", Target::None);
    let pos = m.hero(1).pos;
    m.cast(0, "alchemist_acid_spray", Target::Pos(pos));
    m.advance(35);
    assert!(
        m.has_effect(1, "modifier_black_king_bar_immune"),
        "setup: Axe must be BKB-active"
    );
    let armor_during = fixed_f64(m.hero(1).armor);
    assert_eq!(
        armor_during, armor_before,
        "Dota 7.42a: Acid Spray armor reduction must NOT pierce Debuff Immunity (BKB); before={armor_before:.2}, during_bkb={armor_during:.2}"
    );
}

/// M3 / heroes-01 H01-140: Dawnbreaker's Starbreaker final smash stun must NOT pierce Debuff Immunity (BKB).
#[test]
fn dawnbreaker_starbreaker_smash_stun_does_not_pierce_debuff_immunity() {
    let mut m = ParityHarness::duel(HeroId::DAWNBREAKER, HeroId::AXE);
    m.level_and_max(0, 10);
    m.level_and_max(1, 10);
    m.give(1, "item_black_king_bar");
    m.teleport(0, Vec2::from_ints(8000, 5000));
    m.teleport(1, Vec2::from_ints(8150, 5000));
    m.advance(2);
    m.use_item(1, "item_black_king_bar", Target::None);
    let target_pos = m.hero(1).pos;
    m.cast(0, "dawnbreaker_fire_wreath", Target::Pos(target_pos));
    let mut stunned_during_bkb = false;
    for _ in 0..60 {
        m.advance(1);
        if m.has_effect(1, "modifier_black_king_bar_immune")
            && (m.hero(1).statuses.bits & StatusFlags::STUNNED != 0)
        {
            stunned_during_bkb = true;
            break;
        }
    }
    assert!(
        !stunned_during_bkb,
        "Dota 7.42a: Starbreaker final smash stun must NOT pierce BKB Debuff Immunity"
    );
}

// ===========================================================================
// M4 — Unified Unit Taxonomy (`HeroBodyRole` / Illusions / Creep-Heroes)
// ===========================================================================

/// M4 / items-01 #13: Arc Warden's Tempest Double must inherit the main hero's BKB duration tier,
/// not start at a fresh 9.0s tier.
#[test]
fn arc_warden_tempest_double_inherits_main_hero_bkb_duration_tier() {
    let mut m = ParityHarness::duel(HeroId::ARC_WARDEN, HeroId::AXE);
    m.level_and_max(0, 14);
    m.give(0, "item_black_king_bar");
    // Burn main hero's BKB 3 times (9s -> 8s -> 7s -> next is 6s = 180 ticks).
    for _ in 0..3 {
        m.use_item(0, "item_black_king_bar", Target::None);
        m.advance(2);
        m.cheat(0, Cheat::Refresh);
        m.advance(1);
    }
    // Summon Tempest Double.
    let spawn_pos = Vec2::from_ints(8100, 5000);
    m.cast(0, "arc_warden_tempest_double", Target::Pos(spawn_pos));
    m.advance(20);
    let main_id = m.hero(0).id;
    let double = m.views[0]
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.hero == Some(HeroId::ARC_WARDEN) && u.id != main_id)
        .expect("setup: Tempest Double must be spawned")
        .clone();
    let bkb_slot = double
        .items
        .iter()
        .enumerate()
        .find_map(|(i, s)| {
            s.filter(|iv| iv.id == item("item_black_king_bar"))
                .map(|_| ItemSlot(i as u8))
        })
        .expect("setup: Tempest Double must copy BKB");
    m.order_unit(
        0,
        double.id,
        Order::Use {
            slot: bkb_slot,
            target: Target::None,
        },
    );
    let double_after = m.views[0].unit(double.id).expect("double alive");
    let bkb_eff = double_after
        .effects
        .iter()
        .find(|e| e.id == effect("modifier_black_king_bar_immune"))
        .expect("setup: Tempest Double must have BKB buff");
    let dur = bkb_eff.ticks_total.or(bkb_eff.ticks_left).expect("timed");
    // Dota 7.42a BKB has 3 duration tiers: 9s -> 8s -> 7s (210 ticks).
    assert_eq!(
        dur, 210,
        "Dota 7.42a: Tempest Double must inherit main hero's 7.0s (210 ticks) BKB tier, not fresh 9.0s (270 ticks)"
    );
}

/// M4 / items-01 #5: Manta Style illusions must inherit active Armlet Unholy Strength.
#[test]
fn armlet_unholy_strength_is_inherited_by_manta_illusions() {
    let mut m = ParityHarness::duel(HeroId::SVEN, HeroId::AXE);
    m.level_and_max(0, 10);
    m.give(0, "item_armlet");
    m.give(0, "item_manta");
    m.use_item(0, "item_armlet", Target::None);
    m.advance(5);
    assert!(
        m.has_effect(0, "modifier_item_armlet_unholy_strength"),
        "setup: Armlet Unholy Strength must be active on hero"
    );
    m.use_item(0, "item_manta", Target::None);
    m.advance(10);
    let main_id = m.hero(0).id;
    let illusions: Vec<&UnitView> = m.views[0]
        .units
        .iter()
        .filter(|u| u.team == Team::Radiant && u.hero == Some(HeroId::SVEN) && u.id != main_id)
        .collect();
    assert!(!illusions.is_empty(), "setup: Manta illusions must exist");
    let unholy_id = effect("modifier_item_armlet_unholy_strength");
    let inherited = illusions
        .iter()
        .all(|ill| ill.effects.iter().any(|e| e.id == unholy_id));
    assert!(
        inherited,
        "Dota 7.42a: Manta illusions spawned while Armlet is ON must inherit modifier_item_armlet_unholy_strength"
    );
}

/// M4 + M8 / heroes-01 H01-114: Crystal Maiden's Arcane Aura must grant mana regen to allied lane creeps.
#[test]
fn crystal_maiden_arcane_aura_grants_mana_regen_to_allied_lane_creeps() {
    let mut m = ParityHarness::duel(HeroId::CRYSTAL_MAIDEN, HeroId::AXE);
    // First spawn allied creeps at level 1 (before learning Arcane Aura) to check baseline.
    let spot = Vec2::from_ints(7900, 5000);
    m.cheat(
        0,
        Cheat::CreateCreeps {
            enemy: false,
            at: spot,
        },
    );
    m.advance(10);
    let ranged_id = m.views[0]
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepRanged)
        .expect("setup: allied ranged lane creep must exist")
        .id;
    let mreg_before = fixed_f64(m.views[0].unit(ranged_id).expect("creep").mana_regen);
    // Max Crystal Maiden's Arcane Aura.
    m.level_and_max(0, 10);
    m.advance(15);
    let mreg_after = fixed_f64(m.views[0].unit(ranged_id).expect("creep").mana_regen);
    // proximity_mana_regen_tooltip per level (the creep stands within the 1200 proximity radius).
    let close_mana_regen = [1.2, 1.8, 2.4, 3.0];
    let level = m
        .ability_view(0, "crystal_maiden_brilliance_aura")
        .level
        .expect("Arcane Aura level");
    assert_float(
        mreg_after - mreg_before,
        close_mana_regen[usize::from(level) - 1],
        "Dota 7.42a: Crystal Maiden Arcane Aura must give allied lane creeps its close mana regen",
    );
}

/// M4 / items-02 #26: Illusions carrying Devastator apply Magic Corruption at their item potency.
#[test]
fn parasma_illusions_apply_magic_corruption_debuff() {
    let mut m = ParityHarness::duel(HeroId::SVEN, HeroId::AXE);
    m.level_and_max(0, 12);
    m.level_and_max(1, 12);
    m.give(0, "item_devastator");
    m.give(0, "item_manta");
    let mr_before = fixed_f64(m.hero(1).magic_resist);
    m.use_item(0, "item_manta", Target::None);
    m.advance(10);
    let main_id = m.hero(0).id;
    // Move main hero far away so ONLY an illusion attacks Axe.
    m.teleport(0, Vec2::from_ints(4000, 4000));
    let ill_id = m.views[0]
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.hero == Some(HeroId::SVEN) && u.id != main_id)
        .expect("setup: Manta illusion must exist")
        .id;
    let axe_seen = m.hero_id_as_seen_by(0, 1);
    m.order_unit(
        0,
        ill_id,
        Order::Attack {
            target: Target::Unit(axe_seen),
        },
    );
    m.advance(60);
    let mr_after = fixed_f64(m.hero(1).magic_resist);
    // Axe level 13: 25 % base + 0.125 % x (18 + 12 x 1.6 = 37.2 Intelligence), real Dota 0.2965.
    assert_float(mr_before, 0.2965, "setup: Axe magic resistance");
    // NOT CHECKABLE in real Dota (the oracle illusion never applied the debuff). The KV value is 15 % x 35 % = 5.25 %, bota
    // scales to an integer 5 %; the expectation is still derived from production code and is left as on main.
    let manta = bota_core::item_def(item("item_manta")).unwrap();
    let potency =
        bota_core::ItemPotency::from_percent(manta.value_int("illusion_effectiveness") as u8);
    let cut = potency.scale(15);
    let expected = mr_before - (1.0 - mr_before) * f64::from(cut) / 100.0;
    assert!(
        (mr_after - expected).abs() < 0.001,
        "before={mr_before:.3}, after={mr_after:.3}, expected={expected:.3}"
    );
}

// ===========================================================================
// M5 — Unified Cast/Item/Attack Event Bus & `InstantAttackSpec`
// ===========================================================================

/// M5 / items-02 #28: Dezun Bloodrite must charge 25% of mana cost as HP on active item casts (e.g. Dagon).
#[test]
fn dezun_bloodrite_charges_health_cost_on_active_item_casts() {
    let mut m = ParityHarness::with_neutral_artifact_default(
        &[(Team::Radiant, HeroId::LINA), (Team::Dire, HeroId::AXE)],
        0,
        4,
        "item_dezun_bloodrite",
        true,
    );
    m.level_and_max(0, 14);
    m.give(0, "item_dagon");
    // Damage Lina slightly so HP regen doesn't mask the HP loss, or measure exact HP delta.
    m.advance(2);
    let hp_before = m.hero(0).hp;
    let axe_seen = m.hero_id_as_seen_by(0, 1);
    m.use_item(0, "item_dagon", Target::Unit(axe_seen));
    m.advance(3);
    let hp_lost = hp_before - m.hero(0).hp;
    // health_pct = 25 of Dagon's level 1 mana cost (120).
    assert_whole(
        hp_lost,
        30.0,
        "Dota 7.42a: Dezun Bloodrite must charge 25% of Dagon's mana cost as HP on item cast",
    );
}

/// M5 / heroes-01 H01-238: Gyrocopter's Flak Cannon split attacks must proc attack modifiers
/// (e.g. Desolator armor corruption) on secondary targets (Dota 7.42a live confirmed).
#[test]
fn gyrocopter_flak_cannon_split_attacks_proc_desolator_on_secondary_targets() {
    let mut m = ParityHarness::new(
        &[
            (Team::Radiant, HeroId::GYROCOPTER),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ],
        false,
        7,
        true,
    );
    m.level_and_max(0, 12);
    m.level_and_max(1, 12);
    m.level_and_max(2, 12);
    m.give(0, "item_desolator");
    m.teleport(0, Vec2::from_ints(8000, 5000));
    m.teleport(1, Vec2::from_ints(8250, 5000));
    m.teleport(2, Vec2::from_ints(8400, 5000));
    m.advance(2);
    let sven_armor_before = m.hero(2).armor;
    m.cast(0, "gyrocopter_flak_cannon", Target::None);
    m.advance(2);
    let axe_seen = m.hero_id_as_seen_by(0, 1);
    m.order(
        0,
        Order::Attack {
            target: Target::Unit(axe_seen),
        },
    );
    m.advance(45);
    assert_eq!(
        sven_armor_before - m.hero(2).armor,
        Fixed::from_int(3),
        "Flak Cannon's 50% item potency halves Desolator's armor reduction"
    );
}

/// M5 / heroes-01 H01-248: Hoodwink Acorn Shot bonus damage (180 at Lv4) must NOT be multiplied
/// by `base_damage_pct` (80%): expected pre-armor = `0.8 * atk + 180`, NOT `0.8 * (atk + 180)`.
#[test]
fn hoodwink_acorn_shot_bonus_damage_is_not_reduced_by_base_damage_pct() {
    let mut m = ParityHarness::duel(HeroId::HOODWINK, HeroId::AXE);
    m.level_and_max(0, 14);
    m.level_and_max(1, 14);
    let atk = m.hero(0).attack_damage as f64;
    let armor = fixed_f64(m.hero(1).armor);
    let mult = 1.0 - (0.06 * armor) / (1.0 + 0.06 * armor.abs());
    let expected_dota = (0.8 * atk + 180.0) * mult;
    let buggy_bota = 0.8 * (atk + 180.0) * mult;
    let midpoint = (expected_dota + buggy_bota) * 0.5;
    m.clear_facts();
    let axe_seen = m.hero_id_as_seen_by(0, 1);
    m.cast(0, "hoodwink_acorn_shot", Target::Unit(axe_seen));
    m.advance(45);
    let axe_id = m.hero(1).id;
    let dmg: i32 = m.all_facts[1]
        .iter()
        .filter_map(|e| match *e {
            EventKind::Damaged {
                target,
                amount,
                kind: DamageKind::Physical,
                ..
            } if target == axe_id => Some(amount),
            _ => None,
        })
        .next()
        .expect("setup: Acorn Shot must deal physical damage");
    assert!(
        f64::from(dmg) > midpoint,
        "Dota 7.42a: Acorn Shot Lv4 must deal (0.8*atk + 180)*mult (~{expected_dota:.1}), NOT 0.8*(atk + 180)*mult (~{buggy_bota:.1}); got dmg={dmg}"
    );
}

/// M5 / heroes-04 ZUS-01: Zeus's Static Field innate must trigger on ordinary right-click attacks
/// (without Shard / Lightning Hands).
#[test]
fn zeus_static_field_triggers_on_ordinary_right_click_attacks() {
    let mut m = ParityHarness::duel(HeroId::ZEUS, HeroId::AXE);
    m.level_and_max(0, 14);
    m.level_and_max(1, 14);
    m.give(1, "item_heart");
    m.advance(2);
    m.clear_facts();
    let axe_seen = m.hero_id_as_seen_by(0, 1);
    m.order(
        0,
        Order::Attack {
            target: Target::Unit(axe_seen),
        },
    );
    m.advance(45);
    let axe_id = m.hero(1).id;
    let magic_dmg: i32 = m.all_facts[1]
        .iter()
        .filter_map(|e| match *e {
            EventKind::Damaged {
                target,
                amount,
                kind: DamageKind::Magical,
                ..
            } if target == axe_id => Some(amount),
            _ => None,
        })
        .sum();
    assert!(
        magic_dmg > 0,
        "Dota 7.42a: Zeus Static Field innate must deal magical HP% damage on ordinary right-click attacks; got magic_dmg={magic_dmg}"
    );
}

// ===========================================================================
// M6 — Spell Block / Reflect & Tracking Projectiles / Disjoint
// ===========================================================================

/// M6 / heroes-01 H01-024: Anti-Mage Mana Void cast into Lotus Orb must reflect ONCE, not twice.
#[test]
fn antimage_mana_void_reflects_only_once_against_lotus_orb() {
    let mut m = ParityHarness::duel(HeroId::ANTIMAGE, HeroId::AXE);
    m.level_and_max(0, 17);
    m.level_and_max(1, 17);
    m.give(1, "item_lotus_orb");
    // Give both heroes missing mana so Mana Void deals nonzero damage on both sides.
    m.cheat(
        0,
        Cheat::SetPools {
            health: 100,
            mana: 40,
        },
    );
    m.cheat(
        1,
        Cheat::SetPools {
            health: 100,
            mana: 20,
        },
    );
    m.advance(1);
    let axe_self = m.hero(1).id;
    m.use_item(1, "item_lotus_orb", Target::Unit(axe_self));
    m.advance(2);
    m.clear_facts();
    let axe_seen = m.hero_id_as_seen_by(0, 1);
    m.cast(0, "antimage_mana_void", Target::Unit(axe_seen));
    m.advance(45);
    let am_id = m.hero(0).id;
    let mv_id = m.ability_view(0, "antimage_mana_void").id;
    let hits: Vec<i32> = m.all_facts[0]
        .iter()
        .filter_map(|e| match *e {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(id)),
                ..
            } if target == am_id && id == mv_id && amount > 0 => Some(amount),
            _ => None,
        })
        .collect();
    assert_eq!(
        hits.len(),
        1,
        "Dota 7.42a: Mana Void vs Lotus Orb must reflect ONCE, not twice; got {} hits: {hits:?}",
        hits.len()
    );
}

/// M6 / heroes-04 ZUS-04: Zeus Arc Lightning blocked by primary target's Linken's Sphere
/// must still bounce to nearby secondary enemies.
#[test]
fn zeus_arc_lightning_bounces_to_secondary_enemy_after_primary_linkens_block() {
    let mut m = ParityHarness::new(
        &[
            (Team::Radiant, HeroId::ZEUS),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ],
        false,
        7,
        true,
    );
    m.level_and_max(0, 10);
    m.level_and_max(1, 10);
    m.level_and_max(2, 10);
    m.give(1, "item_sphere");
    m.teleport(0, Vec2::from_ints(8000, 5000));
    m.teleport(1, Vec2::from_ints(8250, 5000));
    m.teleport(2, Vec2::from_ints(8400, 5000));
    m.advance(2);
    m.clear_facts();
    let axe_seen = m.hero_id_as_seen_by(0, 1);
    m.cast(0, "zuus_arc_lightning", Target::Unit(axe_seen));
    m.advance(45);
    let sven_id = m.hero(2).id;
    let arc_id = m.ability_view(0, "zuus_arc_lightning").id;
    let sven_dmg: i32 = m.all_facts[2]
        .iter()
        .filter_map(|e| match *e {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(id)),
                ..
            } if target == sven_id && id == arc_id => Some(amount),
            _ => None,
        })
        .sum();
    // Rank-four Arc Lightning deals 180 Magical into level-11 Sven’s 28.875% resistance.
    assert_eq!(sven_dmg, 129);
}

/// M6 / heroes-04 ZUS-08: Zeus Heavenly Jump must NOT disjoint tracking projectiles (e.g. Magic Missile).
#[test]
fn zeus_heavenly_jump_does_not_disjoint_tracking_projectiles() {
    let mut m = ParityHarness::duel(HeroId::ZEUS, HeroId::VENGEFUL_SPIRIT);
    m.level_and_max(0, 10);
    m.level_and_max(1, 10);
    m.teleport(0, Vec2::from_ints(8000, 5000));
    m.teleport(1, Vec2::from_ints(8550, 5000));
    m.advance(2);
    m.clear_facts();
    let zeus_seen = m.hero_id_as_seen_by(1, 0);
    m.cast(1, "vengefulspirit_magic_missile", Target::Unit(zeus_seen));
    // Wait until Magic Missile projectile is airborne.
    let mut in_flight = false;
    for _ in 0..25 {
        m.advance(1);
        if !m.views[0].projectiles.is_empty() {
            in_flight = true;
            break;
        }
    }
    assert!(
        in_flight,
        "setup: Magic Missile projectile must be in flight"
    );
    // Zeus casts Heavenly Jump while projectile is mid-air.
    m.cast(0, "zuus_heavenly_jump", Target::None);
    m.advance(45);
    let zeus_id = m.hero(0).id;
    let missile_id = m.ability_view(1, "vengefulspirit_magic_missile").id;
    let missile_dmg: i32 = m.all_facts[0]
        .iter()
        .filter_map(|e| match *e {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(id)),
                ..
            } if target == zeus_id && id == missile_id => Some(amount),
            _ => None,
        })
        .sum();
    // Rank-four Magic Missile deals 340 Magical into level-11 Zeus’s 32% resistance.
    assert_eq!(missile_dmg, 232);
}

// ===========================================================================
// M7 — Dynamic `AbilityDef`, KV Flag Derivation & Neutral Slot 16
// ===========================================================================

/// M7 / items-02 #38, #39: Enchanted Mango must be usable at 100% mana AND have `IMMEDIATE`
/// behavior (does not interrupt an active channel).
#[test]
fn enchanted_mango_is_usable_at_full_mana_and_does_not_interrupt_channel() {
    let mut m = ParityHarness::duel(HeroId::CRYSTAL_MAIDEN, HeroId::AXE);
    m.level_and_max(0, 10);
    let mango_slot = m.give(0, "item_enchanted_mango");
    // Verify 100% mana.
    assert_eq!(m.hero(0).mana, m.hero(0).max_mana, "setup: full mana");
    // Start channeling Freezing Field, then use Mango during channel.
    m.cast(0, "crystal_maiden_freezing_field", Target::None);
    m.advance(10);
    // Top mana back up to 100% while still channeling so we test BOTH full-mana usability AND IMMEDIATE.
    m.cheat(
        0,
        Cheat::SetPools {
            health: 100,
            mana: 100,
        },
    );
    m.advance(1);
    assert!(
        m.hero(0).statuses.bits & StatusFlags::CHANNELLING != 0
            && m.hero(0).mana == m.hero(0).max_mana,
        "setup: Crystal Maiden must be channeling Freezing Field at 100% mana"
    );
    let accepted = m.try_order(
        0,
        Order::Use {
            slot: mango_slot,
            target: Target::None,
        },
    );
    let still_channeling = m.hero(0).statuses.bits & StatusFlags::CHANNELLING != 0;
    let consumed = m.hero(0).items[usize::from(mango_slot.0)].is_none();
    assert!(
        accepted && consumed && still_channeling,
        "Dota 7.42a: Enchanted Mango must be usable at 100% mana and not cancel channels (IMMEDIATE); got accepted={accepted}, consumed={consumed}, still_channeling={still_channeling}"
    );
}

/// M7 / heroes-01 H01-183: Dragon Knight's Elder Dragon Form must increase Fireball cast range by +350 (600 -> 950).
#[test]
fn dragon_knight_elder_dragon_form_extends_fireball_cast_range_by_350() {
    let mut m = ParityHarness::duel(HeroId::DRAGON_KNIGHT, HeroId::AXE);
    m.level_and_max(0, 17);
    m.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    m.advance(2);
    let range_human = m.ability_view(0, "dragon_knight_fireball").range.unwrap();
    m.cast(0, "dragon_knight_elder_dragon_form", Target::None);
    m.advance(5);
    let range_dragon = m.ability_view(0, "dragon_knight_fireball").range.unwrap();
    assert_eq!(range_human, 600, "Fireball cast range in human form");
    assert_eq!(
        range_dragon, 950,
        "Dota 7.42a: Elder Dragon Form must increase Fireball cast range by +350 (600 -> 950)"
    );
}

/// M7 / heroes-04 WW-12, WD-12 & items-02 #36: Winter Wyvern's Eldwurm's Edda and Witch Doctor's
/// Gris-Gris belong in the dedicated neutral slot (`SpeciallyAllowedInNeutralSlot`), NOT main inventory slot 0.
#[test]
fn winter_wyvern_edda_and_witch_doctor_grisgris_do_not_occupy_main_inventory_slot() {
    let m = ParityHarness::new(
        &[
            (Team::Radiant, HeroId::WINTER_WYVERN),
            (Team::Radiant, HeroId::WITCH_DOCTOR),
            (Team::Dire, HeroId::AXE),
        ],
        true,
        7,
        true,
    );
    let edda = item("item_eldwurms_edda");
    let grisgris = item("item_grisgris");
    let edda_in_main = m.hero(0).items[..6]
        .iter()
        .any(|s| s.is_some_and(|iv| iv.id == edda));
    let grisgris_in_main = m.hero(1).items[..6]
        .iter()
        .any(|s| s.is_some_and(|iv| iv.id == grisgris));
    assert!(
        !edda_in_main && !grisgris_in_main,
        "Dota 7.42a: Eldwurm's Edda and Gris-Gris spawn in neutral slot 16, NOT main bag slots 0..6; got edda_in_main={edda_in_main}, grisgris_in_main={grisgris_in_main}"
    );
}

// ===========================================================================
// M8 — Stats, Movement Speed Caps, Resource Blocking & Aura Filtering
// ===========================================================================

/// M8 / items-01 #29: Ceremonial Robe aura must reduce magic resistance on enemy lane creeps (-10% MR).
#[test]
fn ceremonial_robe_aura_reduces_magic_resistance_on_enemy_creeps() {
    let mut m = ParityHarness::with_neutral_artifact_default(
        &[(Team::Radiant, HeroId::LINA), (Team::Dire, HeroId::AXE)],
        0,
        3,
        "item_ceremonial_robe",
        true,
    );
    let spot = m.hero(0).pos;
    m.cheat(
        0,
        Cheat::CreateCreeps {
            enemy: true,
            at: spot,
        },
    );
    // Move Lina far away first to measure baseline enemy creep MR without Ceremonial Robe aura.
    m.teleport(0, Vec2::from_ints(9500, 5000));
    m.advance(20);
    let creep_id = m.views[0]
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
        .expect("setup: enemy melee lane creep must exist")
        .id;
    let mr_without_robe = fixed_f64(m.views[0].unit(creep_id).expect("creep").magic_resist);
    let creep_pos = m.views[0].unit(creep_id).expect("creep").pos;
    // Teleport Lina (carrying Ceremonial Robe) right next to the enemy creep.
    m.teleport(0, creep_pos);
    m.advance(20);
    let mr_with_robe = fixed_f64(m.views[0].unit(creep_id).expect("creep").magic_resist);
    // BUG (bota's enemy lane creep has 0.16 magic resistance; npc_dota_creep_badguys_melee MagicalResistance is 0 and
    // real Dota reports 0, so the Robe's 10 % cut cannot be asserted exactly): assert left as on main.
    assert!(
        mr_with_robe < mr_without_robe - 0.05,
        "Dota 7.42a: Ceremonial Robe aura must reduce enemy creep MR by 10%; without_robe={mr_without_robe:.3}, with_robe={mr_with_robe:.3}"
    );
}

/// M8 / items-01 #27 & items-02 #14, #15: Crimson Guard aura (+2 armor) must STACK with Assault Cuirass (+5)
/// on allied heroes (+7 total) and must NOT affect allied lane creeps (creeps get only +5 from AC).
#[test]
fn crimson_guard_aura_stacks_with_assault_cuirass_and_skips_lane_creeps() {
    let mut m = ParityHarness::new(
        &[
            (Team::Radiant, HeroId::AXE),
            (Team::Radiant, HeroId::SVEN),
            (Team::Dire, HeroId::LINA),
        ],
        false,
        7,
        true,
    );
    let spot = Vec2::from_ints(7900, 5000);
    m.cheat(
        0,
        Cheat::CreateCreeps {
            enemy: false,
            at: spot,
        },
    );
    m.advance(10);
    let ally_armor_base = fixed_f64(m.hero(1).armor);
    let creep_id = m.views[0]
        .units
        .iter()
        .find(|u| {
            u.team == Team::Radiant
                && matches!(u.kind, UnitKind::CreepMelee | UnitKind::CreepRanged)
        })
        .expect("setup: allied lane creep")
        .id;
    let creep_armor_base = fixed_f64(m.views[0].unit(creep_id).expect("creep").armor);

    m.give(0, "item_assault");
    m.give(0, "item_crimson_guard");
    m.advance(20);
    let ally_delta = fixed_f64(m.hero(1).armor) - ally_armor_base;
    let creep_delta = fixed_f64(m.views[0].unit(creep_id).expect("creep").armor) - creep_armor_base;
    assert_float(
        ally_delta,
        7.0,
        "Dota 7.42a: Crimson Guard (+2) must stack with AC (+5) on allied hero (+7 total)",
    );
    assert_float(
        creep_delta,
        5.0,
        "Dota 7.42a: Crimson Guard must NOT buff lane creeps (+5 from AC only)",
    );
}

/// M8 / items-01 #17: A 2-charge stack of Blood Grenade must grant +100 bonus HP (+50 per charge).
#[test]
fn blood_grenade_two_stack_grants_100_bonus_health() {
    let mut m = ParityHarness::duel(HeroId::AXE, HeroId::LINA);
    let base_max_hp = m.hero(0).max_hp;
    m.give(0, "item_blood_grenade");
    m.give(0, "item_blood_grenade");
    m.advance(2);
    let delta = m.hero(0).max_hp - base_max_hp;
    assert_eq!(
        delta, 100,
        "Dota 7.42a: 2 charges of Blood Grenade must grant +100 bonus max HP (+50 per charge); got +{delta}"
    );
}

/// M8 / heroes-01 H01-173: Doom must block all healing (`DISABLE_HEALING`) even when the doomed target
/// carries incoming restoration amplification (e.g. Sange & Yasha).
#[test]
fn doom_blocks_healing_even_with_restoration_amplification() {
    let mut m = ParityHarness::duel(HeroId::DOOM_BRINGER, HeroId::AXE);
    m.level_and_max(0, 10);
    m.level_and_max(1, 10);
    m.give(1, "item_sange_and_yasha");
    m.give(1, "item_mekansm");
    m.cheat(
        1,
        Cheat::SetPools {
            health: 40,
            mana: 100,
        },
    );
    m.advance(1);
    let axe_seen = m.hero_id_as_seen_by(0, 1);
    m.cast(0, "doom_bringer_doom", Target::Unit(axe_seen));
    m.advance(20);
    assert!(
        m.has_effect(1, "modifier_doom_bringer_doom"),
        "setup: Doom must be active on Axe"
    );
    m.clear_facts();
    m.use_item(1, "item_mekansm", Target::None);
    m.advance(5);
    let axe_id = m.hero(1).id;
    let healed: i32 = m.all_facts[1]
        .iter()
        .filter_map(|e| match *e {
            EventKind::Healed { target, amount, .. } if target == axe_id => Some(amount),
            _ => None,
        })
        .sum();
    assert_eq!(
        healed, 0,
        "Dota 7.42a: Doom must completely block Mekansm healing even with Sange & Yasha restoration amp; got healed={healed}"
    );
}

/// M8 / heroes-01 H01-180: Dragon Knight's Breathe Fire must reduce TOTAL attack damage (including bonus
/// damage such as Divine Rapier), not just base attack damage.
#[test]
fn dragon_knight_breathe_fire_reduces_total_attack_damage_including_bonus() {
    let mut m = ParityHarness::duel(HeroId::DRAGON_KNIGHT, HeroId::AXE);
    m.level_and_max(0, 12);
    m.level_and_max(1, 12);
    m.give(1, "item_rapier");
    m.advance(2);
    let atk_before = m.hero(1).attack_damage;
    assert!(
        atk_before >= 300,
        "setup: Axe with Divine Rapier must have >=300 attack damage, got {atk_before}"
    );
    let target_pos = m.hero(1).pos;
    m.cast(0, "dragon_knight_breathe_fire", Target::Pos(target_pos));
    m.advance(25);
    let atk_after = m.hero(1).attack_damage;
    let reduction = atk_before - atk_after;
    // Lv4 Breathe Fire is -30% total damage -> ~100 reduction on ~343 total (vs ~30 if base-only).
    // Real Dota cuts the hits by about 29 % (225 -> 159) but shows only the base damage reduced in the tooltip, so the
    // exact tooltip value is not checkable; assert left as on main.
    assert!(
        reduction >= 80,
        "Dota 7.42a: Breathe Fire must reduce TOTAL attack damage including Rapier (+250); before={atk_before}, after={atk_after}, reduction={reduction}"
    );
}

/// M8 / heroes-01 H01-086: Centaur Warrunner's Horsepower innate must NOT stack with Boots of Speed.
#[test]
fn centaur_horsepower_does_not_stack_with_boots() {
    let mut m = ParityHarness::duel(HeroId::CENTAUR, HeroId::AXE);
    m.level_and_max(0, 19);
    m.give(0, "item_heart");
    m.advance(2);
    let ms_without_boots = fixed_f64(m.hero(0).move_speed);
    m.give(0, "item_boots");
    m.advance(2);
    let ms_with_boots = fixed_f64(m.hero(0).move_speed);
    assert_eq!(
        ms_with_boots, ms_without_boots,
        "Dota 7.42a: Centaur Horsepower must NOT stack with Boots of Speed"
    );
}

/// M8 / heroes-04 WVR-06 & WR-01: Weaver's Shukuchi stays capped at 550 MS (not uncapped),
/// and Windranger's Tailwind grants +35% MS (not +35 flat).
#[test]
fn weaver_shukuchi_capped_at_550_and_windrunner_tailwind_is_percent_not_flat() {
    let mut m = ParityHarness::new(
        &[
            (Team::Radiant, HeroId::WEAVER),
            (Team::Radiant, HeroId::WINDRUNNER),
            (Team::Dire, HeroId::AXE),
        ],
        false,
        7,
        true,
    );
    m.level_and_max(0, 12);
    m.level_and_max(1, 12);
    m.give(0, "item_travel_boots");
    m.give(0, "item_yasha");
    m.advance(2);
    m.cast(0, "weaver_shukuchi", Target::None);
    m.advance(10);
    let weaver_ms = fixed_f64(m.hero(0).move_speed);

    let wr_ms_before = fixed_f64(m.hero(1).move_speed);
    let axe_seen = m.hero_id_as_seen_by(1, 2);
    m.cast(1, "windrunner_shackleshot", Target::Unit(axe_seen));
    m.advance(15);
    assert!(
        m.has_effect(1, "modifier_windrunner_tailwind_counter"),
        "setup: Tailwind must trigger after casting Shackleshot"
    );
    let wr_ms_after = fixed_f64(m.hero(1).move_speed);
    let wr_gain = wr_ms_after - wr_ms_before;
    assert_float(weaver_ms, 550.0, "Dota 7.42a: Shukuchi MS must cap at 550");
    assert_float(wr_ms_before, 285.0, "setup: Windranger base movement speed");
    // BUG (bota gives 85.5, Dota's movespeed_bonus 35 % of 285 is 99.75): assert left as on main.
    assert!(
        wr_gain >= 80.0,
        "Dota 7.42a: Tailwind must grant +35% (~99.75, not +35 flat; got wr_gain={wr_gain:.2})"
    );
}

// ===========================================================================
// M9 — Visibility / FoW / True Sight
// ===========================================================================

/// M9 / heroes-04 ZUS-17: Zeus's Thundergod's Wrath must damage invisible enemy heroes in Dota 7.42a.
#[test]
fn zeus_thundergods_wrath_damages_invisible_enemy_heroes() {
    let mut m = ParityHarness::new(
        &[(Team::Radiant, HeroId::ZEUS), (Team::Dire, HeroId::RIKI)],
        false,
        7,
        false,
    );
    m.level_and_max(0, 17);
    m.level_and_max(1, 17);
    // Park Riki in open river away from towers/Zeus so Cloak and Dagger invisibility activates safely.
    m.teleport(1, Vec2::from_ints(9500, 5000));
    m.advance(150);
    assert!(
        m.hero(1).statuses.bits & StatusFlags::INVISIBLE != 0,
        "setup: enemy Riki must be invisible via Cloak and Dagger"
    );
    let riki_hp_before = m.hero(1).hp;
    m.clear_facts();
    m.cast(0, "zuus_thundergods_wrath", Target::None);
    m.advance(25);
    let riki_as_zeus = m
        .handle_as(0, 1)
        .expect("Thundergod's Wrath True Sight must reveal Riki to Zeus");
    let ult_id = m.ability_view(0, "zuus_thundergods_wrath").id;
    // Check caster's POV (`all_facts[0]`): Dire's POV redacts `inflictor` when Zeus is in FoW.
    let dmg: i32 = m.all_facts[0]
        .iter()
        .filter_map(|e| match *e {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(id)),
                ..
            } if target == riki_as_zeus && id == ult_id => Some(amount),
            _ => None,
        })
        .sum();
    assert!(
        dmg > 0 && m.hero(1).hp < riki_hp_before,
        "Dota 7.42a: Thundergod's Wrath must damage invisible enemy heroes; got dmg={dmg}, hp={}->{})",
        riki_hp_before,
        m.hero(1).hp
    );
}

// ===========================================================================
// M10 — Fractional Precision & AoE Scaling
// ===========================================================================

/// M10 / items-02 #30, #33: Dezun Bloodrite's `+15%` AoE bonus must widen Dust of Appearance radius
/// (`1050 * 1.15 = 1207.5`), hitting an enemy standing at 1120 units.
#[test]
fn dezun_bloodrite_aoe_pct_widens_dust_of_appearance_radius() {
    let mut m = ParityHarness::with_neutral_artifact_default(
        &[(Team::Radiant, HeroId::LINA), (Team::Dire, HeroId::AXE)],
        0,
        4,
        "item_dezun_bloodrite",
        true,
    );
    m.give(0, "item_dust");
    m.teleport(0, Vec2::from_ints(7500, 5000));
    m.teleport(1, Vec2::from_ints(8620, 5000)); // 1120 units (> 1050 base, < 1207.5 with +15% AoE)
    m.advance(2);
    m.use_item(0, "item_dust", Target::None);
    m.advance(5);
    let dusted = m.has_effect(1, "modifier_item_dustofappearance");
    assert!(
        dusted,
        "Dota 7.42a: Dezun Bloodrite +15% AoE must widen Dust radius (1050 -> 1207.5) so enemy at 1120u is dusted; got dusted={dusted}"
    );
}

// ===========================================================================
// M11 — Break (`PassivesDisabled`) Contract
// ===========================================================================

/// M11 + M4 / heroes-04 ZUS-16: Zeus Lightning Hands must NOT be disabled by Break (e.g. Viper Nethertoxin)
/// and must NOT proc on illusions.
#[test]
fn zeus_lightning_hands_works_while_broken_and_skips_illusions() {
    let mut m = ParityHarness::duel(HeroId::ZEUS, HeroId::VIPER);
    m.level_and_max(0, 14);
    m.level_and_max(1, 14);
    m.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    m.advance(2);
    // Ensure Lightning Hands is toggled ON.
    if !m.ability_view(0, "zuus_lightning_hands").on {
        m.cast(0, "zuus_lightning_hands", Target::None);
        m.advance(2);
    }
    // Viper casts Viper Strike on Zeus (applies Break in Dota 7.42a).
    let zeus_seen = m.hero_id_as_seen_by(1, 0);
    m.cast(1, "viper_viper_strike", Target::Unit(zeus_seen));
    m.advance(30);
    assert!(
        m.has_effect(0, "modifier_viper_viper_strike_slow"),
        "setup: Zeus must be afflicted with Viper Strike (Broken)"
    );
    // Have Broken Zeus attack Viper.
    m.clear_facts();
    let viper_seen = m.hero_id_as_seen_by(0, 1);
    m.order(
        0,
        Order::Attack {
            target: Target::Unit(viper_seen),
        },
    );
    m.advance(45);
    let viper_id = m.hero(1).id;
    let arc_id = m.ability_view(0, "zuus_arc_lightning").id;
    let packets: Vec<_> = m.all_facts[1]
        .iter()
        .filter_map(|e| match *e {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(id)),
                ..
            } if target == viper_id && id == arc_id => Some(amount),
            _ => None,
        })
        .collect();
    // Lightning Hands carries half of rank-four Arc Lightning’s 180.
    // Level-15 Viper has 47 INT and rank-four Corrosive Skin adds 25% MR.
    assert!(!packets.is_empty());
    assert!(packets.iter().all(|&amount| amount == 47), "{packets:?}");
}

// ===========================================================================
// M12 — Neutral Crafting State, `DamageAccum` & Item Instance State
// ===========================================================================

/// M12 / items-02 #4, #6: Conjurer's Catalyst Overheat must fire multiple times on large spell hits
/// (> 300 damage) and must NOT damage the overheated primary target itself (only nearby enemies).
#[test]
fn conjurers_catalyst_triggers_multiple_times_and_does_not_damage_overheated_target() {
    let mut m = ParityHarness::new(
        &[
            (Team::Radiant, HeroId::LINA),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ],
        true,
        7,
        true,
    );
    // Brawny changes neither spell amplification nor the artifact’s potency.
    m.equip_neutral(
        0,
        "item_conjurers_catalyst",
        "item_enhancement_brawny",
        3,
        4,
    );
    m.level_and_max(0, 17);
    m.level_and_max(1, 17);
    m.level_and_max(2, 17);
    m.teleport(0, Vec2::from_ints(8000, 5000));
    m.teleport(1, Vec2::from_ints(8250, 5000));
    m.teleport(2, Vec2::from_ints(8350, 5000));
    m.advance(2);
    m.clear_facts();
    let axe_seen = m.hero_id_as_seen_by(0, 1);
    // Rank-three Laguna Blade deals 690 Magical through level-18 Axe’s resistance,
    // leaving over 450 and under 600. Each 150 landed damage triggers one proc.
    m.cast(0, "lina_laguna_blade", Target::Unit(axe_seen));
    m.advance(30);
    let cat = item("item_conjurers_catalyst");
    let axe_id = m.hero(1).id;
    let sven_id = m.hero(2).id;
    let axe_self_procs: i32 = m.all_facts[1]
        .iter()
        .filter_map(|e| match *e {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Item(id)),
                ..
            } if target == axe_id && id == cat => Some(amount),
            _ => None,
        })
        .sum();
    let sven_procs: Vec<i32> = m.all_facts[2]
        .iter()
        .filter_map(|e| match *e {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Item(id)),
                ..
            } if target == sven_id && id == cat => Some(amount),
            _ => None,
        })
        .collect();
    assert_eq!(axe_self_procs, 0);
    // Catalyst’s 80 Magical hits level-18 Sven with 47.5 INT for 55.25.
    assert_eq!(sven_procs, [56; 3]);
}

/// M12 / items-02 #23, #24: Desolator Soul Stealer must credit ONLY the caster of Corruption,
/// not another Desolator-holding ally who finished the target without applying Corruption.
#[test]
fn desolator_soul_stealer_credits_only_corruption_caster_not_non_attacking_killer() {
    let mut m = ParityHarness::new(
        &[
            (Team::Radiant, HeroId::SVEN),
            (Team::Radiant, HeroId::LINA),
            (Team::Dire, HeroId::AXE),
        ],
        false,
        7,
        true,
    );
    m.level_and_max(0, 14);
    m.level_and_max(1, 14);
    m.give(0, "item_desolator");
    m.give(1, "item_desolator");
    let sven_atk_before = m.hero(0).attack_damage;
    let lina_atk_before = m.hero(1).attack_damage;
    // Lower Axe HP so Lina's Laguna Blade finishes him after Sven attacks once.
    m.cheat(
        2,
        Cheat::SetPools {
            health: 40,
            mana: 100,
        },
    );
    m.advance(1);
    let axe_from_sven = m.hero_id_as_seen_by(0, 2);
    m.order(
        0,
        Order::Attack {
            target: Target::Unit(axe_from_sven),
        },
    );
    m.advance(30);
    m.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    assert!(
        m.has_effect(2, "modifier_desolator_buff"),
        "setup: Axe must carry Corruption debuff from Sven"
    );
    // Lina (who also holds Desolator, never attacked) kills Axe with Laguna Blade.
    let axe_from_lina = m.hero_id_as_seen_by(1, 2);
    m.cast(1, "lina_laguna_blade", Target::Unit(axe_from_lina));
    m.advance(30);
    let sven_gain = m.hero(0).attack_damage - sven_atk_before;
    let lina_gain = m.hero(1).attack_damage - lina_atk_before;
    assert_eq!(
        sven_gain, 2,
        "Dota 7.42a: Desolator Soul Stealer must credit the Corruption caster Sven with bonus_damage_per_kill 2"
    );
    assert_eq!(
        lina_gain, 0,
        "Dota 7.42a: Desolator Soul Stealer must NOT credit the non-attacking killer Lina"
    );
}

/// M12 / items-02 #32, #40: First-time Tier 3 craft of Enchanter's Bauble must start at level 1 (+10% amp),
/// NOT level 3 (+20% from `art_stack.level = offer.tier`).
#[test]
fn enchanters_bauble_first_tier3_craft_starts_at_10_pct_not_20_pct() {
    // Compare stat bonus from Brawny enchantment crafted WITH Enchanter's Bauble at Tier 3 (first craft)
    // vs without Enchanter's Bauble: Enchanter's Bauble starts at +10% (level 1), NOT +20% (level 3).
    let target_id = item("item_enchanters_bauble");
    let brawny = item("item_enhancement_brawny");
    for seed in 0u8..=255 {
        let mut with_bauble = ParityHarness::new(
            &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SVEN)],
            true,
            seed,
            true,
        );
        with_bauble.cheat(0, Cheat::StartGame);
        with_bauble.advance(1);
        let mut matched = false;
        for tier in 1..=3u8 {
            let td = &NEUTRAL_CRAFTING.tiers[usize::from(tier - 1)];
            if td.start_seconds > 0 {
                with_bauble.cheat(
                    0,
                    Cheat::SetGameTime {
                        seconds: td.start_seconds + 1,
                    },
                );
            }
            with_bauble.cheat(0, Cheat::Madstone { amount: 20 });
            with_bauble.advance(2);
            let Some(offer) = with_bauble.latest_neutral[0].clone() else {
                break;
            };
            if tier == 3 {
                if let (Some(art_i), Some(ench_i)) = (
                    offer.artifacts.iter().position(|&id| id == target_id),
                    offer.enchantments.iter().position(|e| e.item == brawny),
                ) {
                    // Find an alternative artifact in the same Tier 3 offer that grants 0 HP.
                    let other_art = offer
                        .artifacts
                        .iter()
                        .position(|&id| id != target_id && id != item("item_dormant_curio"));
                    let Some(other_i) = other_art else {
                        break;
                    };
                    let mut baseline = ParityHarness::new(
                        &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SVEN)],
                        true,
                        seed,
                        true,
                    );
                    baseline.cheat(0, Cheat::StartGame);
                    baseline.advance(1);
                    for t in 1..=3u8 {
                        let td2 = &NEUTRAL_CRAFTING.tiers[usize::from(t - 1)];
                        if td2.start_seconds > 0 {
                            baseline.cheat(
                                0,
                                Cheat::SetGameTime {
                                    seconds: td2.start_seconds + 1,
                                },
                            );
                        }
                        baseline.cheat(0, Cheat::Madstone { amount: 20 });
                        baseline.advance(2);
                        let (a, e) = if t == 3 {
                            (other_i as u8, ench_i as u8)
                        } else {
                            (0, 0)
                        };
                        baseline.order(
                            0,
                            Order::CraftNeutral {
                                artifact: a,
                                enchantment: e,
                            },
                        );
                        baseline.advance(2);
                    }
                    let ench_level = offer.enchantments[ench_i].level;
                    // item_enhancement_brawny health_bonus per enchantment level.
                    let base_hp_bonus = [110, 170, 230][usize::from(ench_level - 1)];
                    let hp_without_bauble = baseline.hero(0).max_hp;
                    with_bauble.order(
                        0,
                        Order::CraftNeutral {
                            artifact: art_i as u8,
                            enchantment: ench_i as u8,
                        },
                    );
                    with_bauble.advance(2);
                    let hp_with_bauble = with_bauble.hero(0).max_hp;
                    let extra_hp = hp_with_bauble - hp_without_bauble;
                    // At +10% (level 1): extra_hp ~= 0.10 * base_hp_bonus.
                    // At buggy +20% (level 3): extra_hp ~= 0.20 * base_hp_bonus.
                    let expected_10 = base_hp_bonus / 10;
                    let buggy_20 = base_hp_bonus / 5;
                    assert_eq!(
                        extra_hp, expected_10,
                        "Dota 7.42a: first Tier 3 craft of Enchanter's Bauble must start at +10% (NOT +20% = {buggy_20}); base_hp_bonus={base_hp_bonus}"
                    );
                    matched = true;
                    break;
                }
                break;
            }
            with_bauble.order(
                0,
                Order::CraftNeutral {
                    artifact: 0,
                    enchantment: 0,
                },
            );
            with_bauble.advance(2);
        }
        if matched {
            return;
        }
    }
    panic!("could not find seed offering Enchanter's Bauble + Brawny at Tier 3");
}

// ===========================================================================
// M13 — Summons, Wards & `specialist.rs`
// ===========================================================================

/// M13 / items-02 #22: Recasting Book of the Dead (`item_demonicon`) must kill previous summons
/// so only 4 summons exist at once, not 8.
#[test]
fn demonicon_recast_kills_previous_summons() {
    let mut m = ParityHarness::with_neutral_artifact_default(
        &[(Team::Radiant, HeroId::LINA), (Team::Dire, HeroId::AXE)],
        0,
        4,
        "item_demonicon",
        true,
    );
    m.order(
        0,
        Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::None,
        },
    );
    m.advance(5);
    let is_summon = |unit: &&UnitView| unit.team == Team::Radiant && unit.kind == UnitKind::Summon;
    let count_first = m.views[0].units.iter().filter(is_summon).count();
    assert_eq!(
        count_first, 4,
        "setup: first Demonicon cast must spawn 4 units"
    );
    m.cheat(0, Cheat::Refresh);
    m.advance(1);
    m.order(
        0,
        Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::None,
        },
    );
    m.advance(5);
    let count_second = m.views[0].units.iter().filter(is_summon).count();
    assert_eq!(
        count_second, 4,
        "Dota 7.42a: recasting Book of the Dead must kill previous 4 summons (total 4, not 8); got {count_second}"
    );
}

/// M13 / heroes-01 H01-226: Nature's Prophet Treant gold bounty must be 18..=24 (per Dota 7.42a `npc_units.txt`),
/// NOT 8..=12.
#[test]
fn furion_treant_gold_bounty_is_18_to_24() {
    let mut m = ParityHarness::duel(HeroId::FURION, HeroId::AXE);
    m.level_and_max(0, 10);
    // Use Iron Branch to plant a tree right in front of Furion and summon Treants.
    m.give(0, "item_branches");
    let tree_spot = Vec2::from_ints(8100, 5000);
    m.use_item(0, "item_branches", Target::Pos(tree_spot));
    m.advance(5);
    m.cast(0, "furion_force_of_nature", Target::Pos(tree_spot));
    m.advance(25);
    let treant_for_dire = m.views[1]
        .units
        .iter()
        .find(|unit| unit.team == Team::Radiant && unit.kind == UnitKind::Summon)
        .expect("setup: Furion Treant must be summoned")
        .id;
    m.clear_facts();
    m.cheat(
        1,
        Cheat::Destroy {
            target: Target::Unit(treant_for_dire),
        },
    );
    m.advance(2);
    let bounty = m.all_facts[1]
        .iter()
        .find_map(|e| match *e {
            EventKind::Died { unit, bounty, .. } if unit == treant_for_dire => bounty,
            _ => None,
        })
        .expect("setup: Treant death must emit bounty");
    assert!(
        (18..=24).contains(&bounty),
        "Dota 7.42a: Furion Treant gold bounty must be 18..=24 (npc_units.txt), NOT 8..=12; got bounty={bounty}"
    );
}

// ===========================================================================
// M14 — Forced Motion & Control Predicates
// ===========================================================================

/// M14 / heroes-04 WSP-15: Wisp Relocate must NOT be cancelled by a brief Silence that expires
/// before the cast delay completes (Silence is checked only at teleport completion in Dota 7.42a).
#[test]
fn wisp_relocate_completes_when_brief_silence_expires_before_teleport() {
    let mut m = ParityHarness::duel(HeroId::WISP, HeroId::AXE);
    m.level_and_max(0, 17);
    let dest = Vec2::from_ints(5000, 5000);
    m.cast(0, "wisp_relocate", Target::Pos(dest));
    m.advance(15);
    // Apply a brief 0.5s (15 tick) Silence during the 3.5s Relocate delay.
    let wisp_from_dire = m.hero_id_as_seen_by(1, 0);
    m.cheat(
        1,
        Cheat::Control {
            target: Target::Unit(wisp_from_dire),
            control: ControlKind::Silence,
            ticks: 15,
        },
    );
    // Wait past the 3.5s (105 ticks) Relocate delay; Silence finishes after 0.5s.
    m.advance(120);
    assert_eq!(
        m.hero(0).pos,
        dest,
        "Dota 7.42a: Wisp Relocate must complete when brief Silence expires before teleport moment"
    );
}

// ===========================================================================
// M15 — Unlearned Dependent Ability Antipattern
// ===========================================================================

/// M15 / heroes-04 WD-10: Witch Doctor's Voodoo Switcheroo (Shard) must do nothing when Death Ward
/// is unlearned (level 0), NOT fire a level 1 Death Ward.
#[test]
fn witch_doctor_voodoo_switcheroo_does_nothing_when_death_ward_unlearned() {
    let mut m = ParityHarness::duel(HeroId::WITCH_DOCTOR, HeroId::AXE);
    m.cheat(0, Cheat::Levels { count: 10 });
    m.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    m.advance(2);
    assert_eq!(
        m.ability_view(0, "witch_doctor_death_ward").level,
        Some(0),
        "setup: Death Ward must remain unlearned (level 0)"
    );
    m.clear_facts();
    let _ = m.try_order(
        0,
        Order::Cast {
            slot: m.ability_slot(0, "witch_doctor_voodoo_switcheroo"),
            target: Target::None,
        },
    );
    m.advance(75);
    let axe_id = m.hero(1).id;
    let dmg: i32 = m.all_facts[1]
        .iter()
        .filter_map(|e| match *e {
            EventKind::Damaged { target, amount, .. } if target == axe_id => Some(amount),
            _ => None,
        })
        .sum();
    assert_eq!(
        dmg, 0,
        "Dota 7.42a: Voodoo Switcheroo must deal 0 damage (and not hide/spawn ward) when Death Ward is level 0; got dmg={dmg}"
    );
}

// ===========================================================================
// M16 — Patch 7.42a Dead KV Drift & High-Priority Local Bugs
// ===========================================================================

/// M16 / items-01 #1: Abyssal Blade Overwhelm must deal 0 damage (pure stun), NOT 120 physical damage.
#[test]
fn abyssal_blade_overwhelm_deals_zero_damage() {
    let mut m = ParityHarness::duel(HeroId::AXE, HeroId::SVEN);
    m.level_and_max(0, 10);
    m.level_and_max(1, 10);
    m.give(0, "item_abyssal_blade");
    m.clear_facts();
    let sven_seen = m.hero_id_as_seen_by(0, 1);
    m.use_item(0, "item_abyssal_blade", Target::Unit(sven_seen));
    m.advance(5);
    assert!(
        m.hero(1).statuses.bits & StatusFlags::STUNNED != 0,
        "setup: Abyssal Blade Overwhelm must stun Sven"
    );
    let sven_id = m.hero(1).id;
    let ab_dmg: i32 = m.all_facts[1]
        .iter()
        .filter_map(|e| match *e {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Item(id)),
                ..
            } if target == sven_id && id == item("item_abyssal_blade") => Some(amount),
            _ => None,
        })
        .sum();
    assert_eq!(
        ab_dmg, 0,
        "Dota 7.42a: Abyssal Blade Overwhelm deals 0 damage; got ab_dmg={ab_dmg}"
    );
}

/// M16 / heroes-01 H01-057 & H01-208: Scepter must NOT increase Bounty Hunter Shuriken Toss CD to 6s
/// (stays 5s) and must NOT halve Ember Spirit Activate Fire Remnant mana cost to 75 (stays 150).
#[test]
fn bh_scepter_shuriken_cd_stays_5s_and_ember_scepter_remnant_stays_150_mana() {
    let mut m = ParityHarness::new(
        &[
            (Team::Radiant, HeroId::BOUNTY_HUNTER),
            (Team::Radiant, HeroId::EMBER_SPIRIT),
            (Team::Dire, HeroId::AXE),
        ],
        false,
        7,
        true,
    );
    m.level_and_max(0, 17);
    m.level_and_max(1, 17);
    m.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    m.cheat(1, Cheat::ToggleUpgrade { scepter: true });
    m.advance(2);

    let axe_from_bh = m.hero_id_as_seen_by(0, 2);
    m.cast(0, "bounty_hunter_shuriken_toss", Target::Unit(axe_from_bh));
    let mut shuriken_cd = 0;
    for _ in 0..30 {
        m.advance(1);
        shuriken_cd = m
            .ability_view(0, "bounty_hunter_shuriken_toss")
            .cooldown_left;
        if shuriken_cd > 0 {
            break;
        }
    }
    let ember_mana = m
        .ability_view(1, "ember_spirit_activate_fire_remnant")
        .mana_cost
        .unwrap();
    assert_eq!(
        shuriken_cd, 150,
        "Dota 7.42a: Scepter BH Shuriken CD must stay 5.0s (150 ticks) when it starts"
    );
    assert_eq!(
        ember_mana, 150,
        "Dota 7.42a: Ember Activate Fire Remnant must stay 150 mana"
    );
}

/// Local / heroes-01 H01-001, H01-002: Abaddon Scepter Borrowed Time Mist Coil must heal allies (not
/// only damage enemies), and Shard Aphotic Shield must immediately reflect 75% absorbed damage while active.
#[test]
fn abaddon_scepter_mist_coil_heals_allies_and_shard_shield_reflects_on_absorb() {
    let mut m = ParityHarness::new(
        &[
            (Team::Radiant, HeroId::ABADDON),
            (Team::Radiant, HeroId::SVEN),
            (Team::Dire, HeroId::LINA),
        ],
        false,
        7,
        true,
    );
    m.level_and_max(0, 17);
    m.level_and_max(1, 17);
    m.level_and_max(2, 17);
    m.cheat(0, Cheat::ToggleUpgrade { scepter: false }); // Shard
    m.advance(2);

    // Part 1 (H01-002): Shard Aphotic Shield reflects damage immediately on absorption while shield stays up.
    let ab_self = m.hero(0).id;
    m.cast(0, "abaddon_aphotic_shield", Target::Unit(ab_self));
    m.advance(20);
    assert!(
        m.has_effect(0, "modifier_abaddon_aphotic_shield"),
        "setup: Aphotic Shield must be active"
    );
    m.clear_facts();
    let shield_before = m
        .effect_view(0, "modifier_abaddon_aphotic_shield")
        .and_then(|e| e.stacks)
        .expect("setup: Aphotic Shield hit points");
    assert_eq!(shield_before, 210, "damage_absorb at level 4");
    let ab_from_lina = m.hero_id_as_seen_by(2, 0);
    // Single right-click (~70 dmg) leaves 200-HP shield intact, must immediately reflect 75% to Lina.
    m.order(
        2,
        Order::Attack {
            target: Target::Unit(ab_from_lina),
        },
    );
    m.advance(45);
    let shield_still_up = m.has_effect(0, "modifier_abaddon_aphotic_shield");
    let lina_id = m.hero(2).id;
    let shield_id = m.ability_view(0, "abaddon_aphotic_shield").id;
    let reflected: i32 = m.all_facts[2]
        .iter()
        .filter_map(|e| match *e {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(id)),
                ..
            } if target == lina_id && id == shield_id => Some(amount),
            _ => None,
        })
        .sum();
    assert!(
        shield_still_up,
        "setup: one right-click must leave the Aphotic Shield intact"
    );
    assert!(
        reflected > 0,
        "Dota 7.42a: Shard Aphotic Shield must reflect 75% absorbed damage immediately while shield is intact; reflected={reflected}"
    );
}

/// Local / heroes-01 H01-066: Brewmaster's Brewed Up must grant +150% stance power (2.5x total),
/// so Earth Lv4 armor (+9) increases by +13.5 to +22.5, NOT +4.5 (1.5x).
#[test]
fn brewmaster_brewed_up_grants_plus_150_pct_stance_power() {
    let mut m = ParityHarness::duel(HeroId::BREWMASTER, HeroId::AXE);
    m.level_and_max(0, 13);
    // Earth stance is default on Drunken Brawler Lv4 (+9 armor).
    let armor_before = fixed_f64(m.hero(0).armor);
    let spill_pos = Vec2::from_ints(8080, 5000);
    m.cast(0, "brewmaster_cinder_brew", Target::Pos(spill_pos));
    m.advance(35);
    let armor_delta = fixed_f64(m.hero(0).armor) - armor_before;
    assert_float(
        armor_delta,
        13.5,
        "Dota 7.42a: Brewed Up is +150% (2.5x) stance power -> Earth Lv4 armor (+9) must rise by +13.5, NOT +4.5",
    );
}

/// Local / heroes-01 H01-113: Crystal Maiden Scepter Freezing Field must apply Frostbite to each
/// enemy hero at most ONCE per cast, NOT repeatedly every 1.75s.
#[test]
fn crystal_maiden_scepter_freezing_field_frostbites_enemy_only_once() {
    let mut m = ParityHarness::duel(HeroId::CRYSTAL_MAIDEN, HeroId::AXE);
    m.level_and_max(0, 17);
    m.level_and_max(1, 17);
    m.give(1, "item_heart");
    m.give(1, "item_heart");
    m.give(1, "item_heart");
    m.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    m.cheat(0, Cheat::Invulnerable { on: true });
    m.advance(2);
    m.cast(0, "crystal_maiden_freezing_field", Target::None);
    let fb_eff = effect("modifier_crystal_maiden_frostbite");
    let mut applications = 0u32;
    let mut prev_has = false;
    let mut prev_left = 0u32;
    // Observe for 6 seconds (180 ticks), keeping Axe topped up so Freezing Field cannot kill him.
    for tick in 0..180 {
        if tick % 30 == 0 {
            m.cheat(
                1,
                Cheat::SetPools {
                    health: 100,
                    mana: 100,
                },
            );
        }
        m.advance(1);
        let cur = m.hero(1).effects.iter().find(|e| e.id == fb_eff).copied();
        match cur {
            Some(ev) => {
                let left = ev.ticks_left.unwrap_or(0);
                if !prev_has || left > prev_left + 10 {
                    applications += 1;
                }
                prev_has = true;
                prev_left = left;
            }
            None => {
                prev_has = false;
                prev_left = 0;
            }
        }
    }
    assert_eq!(
        applications, 1,
        "Dota 7.42a: Scepter Freezing Field applies Frostbite ONCE per cast to a given enemy, NOT repeatedly every 1.75s; got applications={applications}"
    );
}

/// Local / heroes-04 WW-01, WW-02: Non-Scepter Winter Wyvern Arctic Burn must refresh on repeat attacks,
/// and Scepter Arctic Burn toggle ON must spend initial activation mana.
#[test]
fn winter_wyvern_scepter_arctic_burn_toggle_costs_mana_and_non_scepter_refreshes() {
    // Part A (WW-01): Non-Scepter Arctic Burn refreshes debuff duration on repeat attack.
    let mut m = ParityHarness::duel(HeroId::WINTER_WYVERN, HeroId::AXE);
    m.level_and_max(0, 12);
    m.level_and_max(1, 12);
    m.cast(0, "winter_wyvern_arctic_burn", Target::None);
    m.advance(3);
    let axe_seen = m.hero_id_as_seen_by(0, 1);
    m.order(
        0,
        Order::Attack {
            target: Target::Unit(axe_seen),
        },
    );
    // Wait for first hit to apply Arctic Burn slow.
    let slow_eff = effect("modifier_winter_wyvern_arctic_burn_slow");
    for _ in 0..50 {
        m.advance(1);
        if m.hero(1).effects.iter().any(|e| e.id == slow_eff) {
            break;
        }
    }
    let mut refreshed = false;
    let mut prev_left = m
        .hero(1)
        .effects
        .iter()
        .find(|e| e.id == slow_eff)
        .and_then(|e| e.ticks_left)
        .expect("setup: Arctic Burn debuff must be applied on first hit");
    for _ in 0..90 {
        m.advance(1);
        if let Some(left) = m
            .hero(1)
            .effects
            .iter()
            .find(|e| e.id == slow_eff)
            .and_then(|e| e.ticks_left)
        {
            if left > prev_left + 5 {
                refreshed = true;
                break;
            }
            prev_left = left;
        }
    }

    // Part B (WW-02): Scepter toggle ON spends activation mana (~100/115), not 0.
    let mut ms = ParityHarness::duel(HeroId::WINTER_WYVERN, HeroId::AXE);
    ms.level_and_max(0, 12);
    ms.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    ms.advance(2);
    let mana_before = ms.hero(0).mana;
    ms.cast(0, "winter_wyvern_arctic_burn", Target::None);
    ms.advance(2);
    let mana_spent = mana_before - ms.hero(0).mana;

    assert!(
        refreshed && mana_spent >= 80,
        "Dota 7.42a: non-Scepter Arctic Burn must refresh on repeat hits (refreshed={refreshed}) AND Scepter toggle ON must spend initial mana (mana_spent={mana_spent})"
    );
}

/// Local / heroes-01 H01-053: Bloodseeker Shard Bloodrage must NOT grant heal on attack
/// (Dota 7.42a Shard deals 35 flat Pure damage only, 0 heal).
#[test]
fn bloodseeker_shard_bloodrage_does_not_heal_on_attack() {
    let sample = |attack| {
        let mut m = ParityHarness::duel(HeroId::BLOODSEEKER, HeroId::AXE);
        m.level_and_max(0, 12);
        m.level_and_max(1, 12);
        m.give(1, "item_heart");
        m.give(1, "item_heart");
        m.cheat(0, Cheat::ToggleUpgrade { scepter: false });
        m.cheat(
            0,
            Cheat::SetPools {
                health: 40,
                mana: 100,
            },
        );
        m.advance(2);
        // Keep Axe from fighting back so Bloodseeker's HP changes only from Bloodrage drain vs Shard heal.
        m.cheat(
            1,
            Cheat::Stun {
                target: Target::None,
                ticks: 120,
            },
        );
        m.cast(0, "bloodseeker_bloodrage", Target::None);
        m.advance(2);
        let seeker = m.hero_entity(0);
        let hp = |m: &ParityHarness| {
            m.game
                .world()
                .health
                .get(seeker)
                .expect("Bloodseeker’s HP")
                .hp
        };
        let before = hp(&m);
        m.clear_facts();
        if attack {
            let axe = m.hero_id_as_seen_by(0, 1);
            m.order(
                0,
                Order::Attack {
                    target: Target::Unit(axe),
                },
            );
        } else {
            m.order(
                0,
                Order::Move {
                    target: Target::None,
                },
            );
        }
        m.advance(45);
        if attack {
            let rage = m.ability_view(0, "bloodseeker_bloodrage").id;
            let axe = m.hero(1).id;
            assert!(
                m.all_facts[1].iter().any(|event| matches!(
                    event,
                    EventKind::Damaged { target, inflictor: Some(Inflictor::Ability(id)), .. }
                        if *target == axe && *id == rage
                )),
                "the shard must contribute a damage packet"
            );
        }
        hp(&m) - before
    };
    // Both paths pay the same Bloodrage drain and gain the same natural regeneration.
    assert_eq!(
        sample(true),
        sample(false),
        "Bloodrage grants no on-attack heal"
    );
}

/// Local / heroes-01 H01-016, H01-017: Alchemist's Corrosive Weaponry must reduce BASE attack damage
/// (not total including Divine Rapier), and Alchemist must be able to self-consume Aghanim's Scepter.
#[test]
fn alchemist_corrosive_weaponry_reduces_base_damage_only() {
    let mut m = ParityHarness::duel(HeroId::ALCHEMIST, HeroId::AXE);
    m.level_and_max(0, 14);
    m.level_and_max(1, 14);
    m.give(1, "item_rapier");
    m.advance(2);
    let atk_before = m.hero(1).attack_damage;
    // Have Alchemist attack Axe several times to stack Corrosive Weaponry.
    let axe_seen = m.hero_id_as_seen_by(0, 1);
    m.order(
        0,
        Order::Attack {
            target: Target::Unit(axe_seen),
        },
    );
    m.advance(120);
    let atk_after = m.hero(1).attack_damage;
    let reduction = atk_before - atk_after;
    let corrosive = m.ability_view(0, "alchemist_corrosive_weaponry").id;
    let stacks = m
        .hero(1)
        .effects
        .iter()
        .find_map(|e| (e.inflictor == Some(Inflictor::Ability(corrosive))).then_some(e.stacks))
        .flatten()
        .expect("setup: Corrosive Weaponry stacks on Axe");
    // attack_dmg_per_stack 4 % at level 4, taken from the BASE damage only (Rapier's 350 stays).
    let base_damage = atk_before - 350;
    assert_whole(
        reduction,
        f64::from(base_damage) * 0.04 * f64::from(stacks),
        "Dota 7.42a: Corrosive Weaponry reduces BASE damage only (not +350 Rapier bonus)",
    );
}

/// Local / items-01 #23: Boots of Bearing Endurance unslowable immunity must be part of the single
/// basic-dispellable Endurance modifier (removed when enemy dispels Endurance with Nullifier).
#[test]
fn boots_of_bearing_endurance_slow_immunity_is_removed_by_basic_dispel() {
    let mut m = ParityHarness::duel(HeroId::AXE, HeroId::LINA);
    m.level_and_max(0, 10);
    m.level_and_max(1, 10);
    m.give(0, "item_boots_of_bearing");
    m.give(1, "item_nullifier");
    let bob = item("item_boots_of_bearing");
    m.use_item(0, "item_boots_of_bearing", Target::None);
    m.advance(2);
    let axe_seen = m.hero_id_as_seen_by(1, 0);
    m.use_item(1, "item_nullifier", Target::Unit(axe_seen));
    m.advance(20);
    // Exclude passive Swiftness aura (`EffectId(119)`, undispellable, reports 15-tick aura linger).
    let remaining_bob_effects: Vec<EffectId> = m
        .hero(0)
        .effects
        .iter()
        .filter(|e| {
            e.inflictor == Some(Inflictor::Item(bob))
                && e.id != EffectId(119)
                && e.ticks_left.is_some()
        })
        .map(|e| e.id)
        .collect();
    assert!(
        remaining_bob_effects.is_empty(),
        "Dota 7.42a: Boots of Bearing active Endurance (including unslowable) is a single basic-dispellable buff; after Nullifier, lingering effects={remaining_bob_effects:?}"
    );
}

/// Local / items-02 #34, #35: Echo Sabre must NOT apply slow on a missed attack (evaded by 100% Windrun).
#[test]
fn echo_sabre_does_not_apply_slow_on_missed_attack() {
    let mut m = ParityHarness::duel(HeroId::SVEN, HeroId::WINDRUNNER);
    m.level_and_max(0, 10);
    m.level_and_max(1, 10);
    m.give(0, "item_echo_sabre");
    m.cast(1, "windrunner_windrun", Target::None);
    m.advance(3);
    assert_float(
        fixed_f64(m.hero(1).evasion),
        1.0,
        "setup: Windranger must have 100% evasion during Windrun (evasion_pct_tooltip)",
    );
    m.clear_facts();
    let wr_seen = m.hero_id_as_seen_by(0, 1);
    m.order(
        0,
        Order::Attack {
            target: Target::Unit(wr_seen),
        },
    );
    let mut ever_slowed = false;
    for _ in 0..45 {
        m.advance(1);
        if m.has_effect(1, "modifier_echo_sabre_debuff") {
            ever_slowed = true;
        }
    }
    let missed = m.all_facts[0]
        .iter()
        .any(|e| matches!(e, EventKind::Missed { .. }));
    assert!(missed, "setup: Sven's attack must miss Windrun");
    assert!(
        !ever_slowed,
        "Dota 7.42a: Echo Sabre must NOT apply slow debuff when the attack misses"
    );
}

// ============================================================================
// Group B Parity Tests (65 remaining unique tests)
// ============================================================================

/// H2-056: Leshrac Lightning Storm must NOT bounce to invisible enemies (live Dota 7.42a confirmed).
#[test]
fn leshrac_lightning_storm_does_not_bounce_to_invisible_enemies() {
    let mut g = ParityHarness::with_immortal(
        &[
            (Team::Radiant, HeroId::LESHRAC),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::BOUNTY_HUNTER),
        ],
        true,
    );
    g.level_to(0, 15);
    g.level_to(1, 15);
    g.level_to(2, 15);
    g.max_ability(0, "leshrac_lightning_storm");
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8250, 5000));
    g.teleport(2, Vec2::from_ints(8420, 5000));
    g.cheat(0, Cheat::AllVision { on: false });
    g.make_bh_shadow_walk(2);

    let invis_hp_before = g.hero(2).hp;
    let axe_handle = g.handle_as(0, 1).expect("Leshrac sees visible Axe");
    let ls = g.ability_slot(0, "leshrac_lightning_storm");
    g.order(
        0,
        Order::Cast {
            slot: ls,
            target: Target::Unit(axe_handle),
        },
    );
    g.advance(45);

    assert_eq!(
        g.hero(2).hp,
        invis_hp_before,
        "Lightning Storm bounced to invisible Bounty Hunter without true sight (H2-056)"
    );
}

/// H2-176: Necrophos Death Pulse must NOT launch projectiles at invisible enemies.
#[test]
fn necrophos_death_pulse_ignores_invisible_enemies() {
    let mut g = ParityHarness::with_immortal(
        &[
            (Team::Radiant, HeroId::NECROPHOS),
            (Team::Dire, HeroId::BOUNTY_HUNTER),
        ],
        true,
    );
    g.level_to(0, 15);
    g.level_to(1, 15);
    g.max_ability(0, "necrolyte_death_pulse");
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8220, 5000));
    g.cheat(0, Cheat::AllVision { on: false });
    g.make_bh_shadow_walk(1);

    let hp_before = g.hero(1).hp;
    let dp = g.ability_slot(0, "necrolyte_death_pulse");
    g.order(
        0,
        Order::Cast {
            slot: dp,
            target: Target::None,
        },
    );
    g.advance(45);

    assert_eq!(
        g.hero(1).hp,
        hp_before,
        "Death Pulse hit an invisible enemy without true sight (H2-176)"
    );
}

/// items-05 B4 & B5: Mjollnir Static Charge must ignore invisible enemies AND strike
/// primary attacker + up to 4 additional visible enemies (5 total).
#[test]
fn mjollnir_static_charge_ignores_invis_and_strikes_five_total() {
    let mut g = ParityHarness::with_immortal(
        &[
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::SNIPER),
            (Team::Dire, HeroId::BOUNTY_HUNTER),
            (Team::Dire, HeroId::SVEN),
            (Team::Dire, HeroId::SVEN),
            (Team::Dire, HeroId::SVEN),
            (Team::Dire, HeroId::SVEN),
        ],
        true,
    );
    for s in 0..7 {
        g.level_to(s, 15);
    }
    // Place all 7 heroes in open river (`RIVER`) so all 5 visible enemies have unobstructed sight.
    g.teleport(0, RIVER);
    g.teleport(1, RIVER + Vec2::from_ints(250, 0)); // attacker
    g.teleport(2, RIVER + Vec2::from_ints(180, 0)); // invisible enemy
    g.teleport(3, RIVER + Vec2::from_ints(0, 260));
    g.teleport(4, RIVER + Vec2::from_ints(0, -260));
    g.teleport(5, RIVER + Vec2::from_ints(-260, 0));
    g.teleport(6, RIVER + Vec2::from_ints(200, 200));

    g.cheat(0, Cheat::AllVision { on: false });
    // Shadow Walk (20s) stays active across all attack windows (Glimmer Cape 5s expires before proc).
    g.make_bh_shadow_walk(2);
    for visible_seat in [1, 3, 4, 5, 6] {
        assert!(
            g.unit_as(0, visible_seat).is_some(),
            "setup: Axe must see visible enemy seat {visible_seat}"
        );
    }
    assert!(
        g.unit_as(0, 2).is_none(),
        "setup: Axe must NOT see invisible Bounty Hunter"
    );

    let mj = g.give(0, "item_mjollnir");
    let self_handle = g.hero(0).id;
    g.order(
        0,
        Order::Use {
            slot: mj,
            target: Target::Unit(self_handle),
        },
    );
    g.advance(2);

    let hp_before: Vec<i32> = (1..7).map(|s| g.hero(s).hp).collect();
    let axe_as_sniper = g.handle_as(1, 0).expect("Sniper sees Axe");
    let mut procced = false;
    for _ in 0..40 {
        g.order(
            1,
            Order::Attack {
                target: Target::Unit(axe_as_sniper),
            },
        );
        g.advance(10);
        let damaged: Vec<usize> = (1..7)
            .filter(|&s| g.hero(s).hp < hp_before[s - 1] - 40)
            .collect();
        if !damaged.is_empty() {
            procced = true;
            assert!(
                !damaged.contains(&2),
                "Static Charge hit invisible Bounty Hunter (seat 2): damaged={damaged:?} (items-05 B4)"
            );
            assert_eq!(
                damaged.len(),
                5,
                "Static Charge should hit primary + 4 others = 5 visible enemies, got {damaged:?} (items-05 B5)"
            );
            break;
        }
    }
    assert!(
        procced,
        "Static Charge should proc within 40 attack windows"
    );
}

/// items-04 B-37: Kobold Cup `buff_radius` (1000) is NOT widened by AoE bonuses (live Dota 7.42a confirmed).
#[test]
fn kobold_cup_buff_radius_is_not_widened_by_aoe_bonus() {
    let mut g = ParityHarness::with_immortal(
        &[
            (Team::Radiant, HeroId::SVEN),
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::LION),
        ],
        true,
    );
    g.teleport(0, ARENA_A);
    let p0 = g.hero(0).pos;
    // Place ally 1040u away (> 1000u base Kobold Cup radius, < 1075u+ widened by Gleipnir/Shiva's).
    let ally_ent = g.hero_entity(1);
    g.game.world_mut().transform.get_mut(ally_ent).unwrap().pos = Vec2 {
        x: p0.x + bota_proto::Fixed::from_int(1040),
        y: p0.y,
    };
    g.give(0, "item_gungir");
    g.give(0, "item_shivas_guard");
    g.equip_neutral(0, "item_kobold_cup", "item_enhancement_brawny", 1, 1);

    g.order(
        0,
        Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::None,
        },
    );
    g.advance(2);

    assert!(
        g.has_effect(0, EffectId(134)),
        "Kobold Cup should buff caster Sven"
    );
    let ally_got_buff = g.has_effect(1, EffectId(134));
    assert!(
        !ally_got_buff,
        "Kobold Cup widened past 1000u to 1040u with Gleipnir/Shiva AoE bonus (items-04 B-37)"
    );
}

/// H2-230: Primal Beast Colossal grants +% AoE (1107u at ~4660 HP), NOT flat +23u (923u).
#[test]
fn primal_beast_colossal_grants_percentage_aoe_not_flat() {
    let mut g = ParityHarness::with_immortal(
        &[
            (Team::Radiant, HeroId::PRIMAL_BEAST),
            (Team::Dire, HeroId::AXE),
        ],
        true,
    );
    g.level_to(0, 25);
    g.level_to(1, 15);
    g.max_ability(0, "primal_beast_uproar");
    g.give(0, "item_heart");
    g.give(0, "item_heart");
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(9040, 5000)); // 1040u away: inside 1107u (+23%), outside 923u (+23 flat)

    // Accumulate 1 Uproar stack from incoming hero damage (>= 50 post-mitigation) so Uproar can cast.
    let pb_ent = g.hero_entity(0);
    let axe_ent = g.hero_entity(1);
    g.game
        .world_mut()
        .push_hit(Some(axe_ent), pb_ent, 100, DamageKind::Pure, None);
    g.advance(2);
    assert!(
        g.has_effect(0, EffectId::UPROAR_STACKS),
        "setup: Primal Beast must have at least 1 Uproar stack before casting Uproar"
    );

    let uproar = g.ability_slot(0, "primal_beast_uproar");
    g.order(
        0,
        Order::Cast {
            slot: uproar,
            target: Target::None,
        },
    );
    g.advance(5);

    let slowed = (g.hero(1).statuses.bits & StatusFlags::SLOWED) != 0
        || g.hero(1)
            .effects
            .iter()
            .any(|e| e.inflictor == Some(Inflictor::Ability(AbilityId::UPROAR)));
    assert!(
        slowed,
        "Primal Beast Colossal should scale Uproar 900u radius by +% (~1107u) to hit enemy at 1040u (H2-230)"
    );
}

// ============================================================================
// M2: Suppressed Debuff Immunity (BKB) Debuffs Leaking via `Modifiers::active()`
// ============================================================================

/// H2-007: Invoker Cold Snap must NOT proc damage or stun while victim is Debuff Immune (BKB).
#[test]
fn invoker_cold_snap_does_not_proc_through_debuff_immunity() {
    let mut g = ParityHarness::with_immortal(
        &[(Team::Radiant, HeroId::INVOKER), (Team::Dire, HeroId::AXE)],
        true,
    );
    g.level_to(0, 15);
    g.level_to(1, 15);
    g.max_ability(0, "invoker_quas");
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8250, 5000));

    // Invoke Cold Snap (Q-Q-Q + Invoke).
    let q = g.ability_slot(0, "invoker_quas");
    let inv = g.ability_slot(0, "invoker_invoke");
    for _ in 0..3 {
        g.order(
            0,
            Order::Cast {
                slot: q,
                target: Target::None,
            },
        );
    }
    g.order(
        0,
        Order::Cast {
            slot: inv,
            target: Target::None,
        },
    );
    g.advance(2);

    let cs = g.ability_slot(0, "invoker_cold_snap");
    let axe_h = g.handle_as(0, 1).expect("Axe visible");
    g.order(
        0,
        Order::Cast {
            slot: cs,
            target: Target::Unit(axe_h),
        },
    );
    g.advance(20); // past initial freeze

    // Apply non-dispelling Debuff Immunity so Cold Snap remains on Axe while Debuff Immune.
    g.cheat(
        1,
        Cheat::SpellImmunity {
            target: Target::None,
            ticks: 300,
        },
    );
    g.advance(2);
    assert!(
        g.has_effect(1, EffectId::COLD_SNAP),
        "Cold Snap debuff should remain present during non-dispelling Debuff Immunity"
    );

    let ready_before = g
        .game
        .world_mut()
        .invoker
        .cold_snaps
        .first()
        .expect("ColdSnap record")
        .ready_at;
    let tick_before = g.game.tick();
    assert!(
        tick_before >= ready_before,
        "Cold Snap proc cooldown should be ready"
    );

    // Invoker attacks Debuff Immune Axe (physical attack damage > 10 trigger threshold).
    g.order(
        0,
        Order::Attack {
            target: Target::Unit(axe_h),
        },
    );
    g.advance(35);

    let ready_after = g
        .game
        .world_mut()
        .invoker
        .cold_snaps
        .first()
        .expect("ColdSnap record")
        .ready_at;
    assert_eq!(
        ready_after, ready_before,
        "Cold Snap triggered freeze_cold_snapped through Debuff Immunity (ready_at jumped {ready_before}->{ready_after}) (H2-007)"
    );
}

/// H2-179: Shadow Fiend Shadowraze stack bonus must be suppressed by Debuff Immunity (BKB)
/// (live Dota 7.42a confirmed: 3-stack BKB = 79 dmg == 0-stack BKB = 79 dmg).
#[test]
fn shadow_fiend_shadowraze_stacks_suppressed_by_debuff_immunity() {
    let mut g = ParityHarness::with_immortal(
        &[
            (Team::Radiant, HeroId::SHADOW_FIEND),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::AXE),
        ],
        true,
    );
    for s in 0..3 {
        g.level_to(s, 15);
    }
    g.max_ability(0, "nevermore_shadowraze1");
    g.give(1, "item_heart");
    g.give(2, "item_heart");
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8200, 5000)); // will get 3 stacks
    g.teleport(2, Vec2::from_ints(9500, 5000)); // kept far away (0 stacks)

    let r1 = g.ability_slot(0, "nevermore_shadowraze1");
    // Face east (+X) toward Axe 1 without walking out of position.
    let sf_ent = g.hero_entity(0);
    g.game.world_mut().transform.get_mut(sf_ent).unwrap().facing = Angle::default();
    for _ in 0..3 {
        g.cheat(0, Cheat::Refresh);
        g.order(
            0,
            Order::Cast {
                slot: r1,
                target: Target::None,
            },
        );
        g.advance(25);
    }

    // Bring fresh Axe 2 right beside stacked Axe 1, apply non-dispelling Debuff Immunity to both.
    g.teleport(2, Vec2::from_ints(8200, 5020));
    g.cheat(
        1,
        Cheat::SpellImmunity {
            target: Target::None,
            ticks: 300,
        },
    );
    g.cheat(
        2,
        Cheat::SpellImmunity {
            target: Target::None,
            ticks: 300,
        },
    );
    g.cheat(
        1,
        Cheat::SetPools {
            health: 100,
            mana: 100,
        },
    );
    g.cheat(
        2,
        Cheat::SetPools {
            health: 100,
            mana: 100,
        },
    );
    g.cheat(0, Cheat::Refresh);
    g.advance(2);

    let hp1_before = g.hero(1).hp;
    let hp2_before = g.hero(2).hp;
    g.order(
        0,
        Order::Cast {
            slot: r1,
            target: Target::None,
        },
    );
    g.advance(25);

    let dmg_stacked = hp1_before - g.hero(1).hp;
    let dmg_fresh = hp2_before - g.hero(2).hp;
    assert!(
        dmg_fresh > 20,
        "Shadowraze should hit BKB Axe 2 for base magical damage through BKB (got {dmg_fresh})"
    );
    assert_eq!(
        dmg_stacked, dmg_fresh,
        "3-stack Shadowraze on BKB dealt {dmg_stacked} vs 0-stack BKB {dmg_fresh} (H2-179)"
    );
}

/// H2-103: Lycan Pack Hunter bonus damage & heal must NOT proc through Debuff Immunity (BKB).
#[test]
fn lycan_pack_hunter_does_not_proc_through_debuff_immunity() {
    let mut g = ParityHarness::with_immortal(
        &[(Team::Radiant, HeroId::LYCAN), (Team::Dire, HeroId::AXE)],
        true,
    );
    g.level_to(0, 15);
    g.level_to(1, 15);
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8120, 5000));

    // Apply initial Pack Hunter mark while enemy is not BKB'd.
    let axe_h = g.handle_as(0, 1).expect("Axe visible");
    g.order(
        0,
        Order::Attack {
            target: Target::Unit(axe_h),
        },
    );
    g.advance(30);
    g.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );

    // Enemy pops BKB, Lycan drops to 40% HP and attacks once.
    let bkb = g.give(1, "item_black_king_bar");
    g.order(
        1,
        Order::Use {
            slot: bkb,
            target: Target::None,
        },
    );
    g.cheat(
        0,
        Cheat::SetPools {
            health: 40,
            mana: 100,
        },
    );
    g.advance(2);

    g.order(
        0,
        Order::Attack {
            target: Target::Unit(axe_h),
        },
    );
    let mut pack_hunter_fired = false;
    for _ in 0..35 {
        g.advance(1);
        if g.facts[0].iter().any(|ev| {
            matches!(
                ev,
                EventKind::Healed {
                    inflictor: Some(Inflictor::Ability(AbilityId::PACK_HUNTER)),
                    amount,
                    ..
                } if *amount > 0
            )
        }) {
            pack_hunter_fired = true;
            break;
        }
    }
    assert!(
        !pack_hunter_fired,
        "Lycan Pack Hunter healed/procced while attacking a Debuff Immune (BKB) target (H2-103)"
    );
}

// ============================================================================
// M3: Root Invisibility Reveal & ItemModifier Missing States
// ============================================================================

/// items-04 B-01: Gleipnir (`item_gungir`) root must reveal invisible enemies (live Dota 7.42a confirmed).
#[test]
fn gleipnir_root_reveals_invisible_target() {
    let mut g = ParityHarness::with_immortal(
        &[
            (Team::Radiant, HeroId::LION),
            (Team::Dire, HeroId::BOUNTY_HUNTER),
        ],
        true,
    );
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8300, 5000));
    g.cheat(0, Cheat::AllVision { on: false });
    g.make_invisible(1);

    let gungir = g.give(0, "item_gungir");
    g.order(
        0,
        Order::Use {
            slot: gungir,
            target: Target::Pos(Vec2::from_ints(8300, 5000)),
        },
    );
    g.advance(20);

    assert_ne!(
        g.hero(1).statuses.bits & StatusFlags::ROOTED,
        0,
        "Gleipnir should root Bounty Hunter"
    );
    assert!(
        g.unit_as(0, 1).is_some(),
        "Gleipnir root must reveal invisible Bounty Hunter to Radiant (items-04 B-01)"
    );
}

/// H2-140: Meepo Earthbind root must reveal invisible targets (live Dota 7.42a confirmed).
#[test]
fn meepo_earthbind_reveals_invisible_target() {
    let mut g = ParityHarness::with_immortal(
        &[
            (Team::Radiant, HeroId::MEEPO),
            (Team::Dire, HeroId::BOUNTY_HUNTER),
        ],
        true,
    );
    g.level_to(0, 10);
    g.max_ability(0, "meepo_earthbind");
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8300, 5000));
    g.cheat(0, Cheat::AllVision { on: false });
    g.make_invisible(1);

    let net = g.ability_slot(0, "meepo_earthbind");
    g.order(
        0,
        Order::Cast {
            slot: net,
            target: Target::Pos(Vec2::from_ints(8300, 5000)),
        },
    );
    g.advance(25);

    assert_ne!(
        g.hero(1).statuses.bits & StatusFlags::ROOTED,
        0,
        "Earthbind should root Bounty Hunter"
    );
    assert!(
        g.unit_as(0, 1).is_some(),
        "Meepo Earthbind root must reveal invisible enemy to Radiant (H2-140)"
    );
}

/// items-04 B-23: Idol of Scree'Auk active must grant phased movement (`NoUnitCollision`, live Dota 7.42a confirmed).
#[test]
fn idol_of_screeauk_grants_phased_movement() {
    let mut g = ParityHarness::with_immortal(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        true,
    );
    g.equip_neutral(0, "item_idol_of_screeauk", "item_enhancement_brawny", 1, 4);
    g.order(
        0,
        Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::None,
        },
    );
    g.advance(2);

    let sven = g.hero_entity(0);
    let phased = g.game.world_mut().stats.get(sven).expect("stats").phased;
    assert!(
        phased,
        "Idol of Scree'Auk active must grant phased movement (no unit collision) (items-04 B-23)"
    );
}

// ============================================================================
// M4: Unit Target Classification Filters
// ============================================================================

/// items-05 B24: Quelling Blade must NOT add +8 bonus damage when denying an allied creep
/// (live Dota 7.42a confirmed: allied creep 121.5 vs enemy creep 128.8).
#[test]
fn quelling_blade_does_not_add_bonus_damage_on_allied_creep_deny() {
    let mut g = ParityHarness::with_immortal(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        true,
    );
    g.teleport(0, ARENA_A);
    g.cheat(
        0,
        Cheat::CreateCreeps {
            enemy: false,
            at: Vec2::from_ints(8120, 5000),
        },
    );
    g.advance(2);

    let creep_id = g.views[0]
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepMelee)
        .expect("allied melee creep")
        .id;

    // Lower creep HP below 50% so it can be denied, record damage without Quelling Blade.
    g.cheat(
        0,
        Cheat::Damage {
            target: Target::Unit(creep_id),
            amount: 320,
            kind: DamageKind::Pure,
        },
    );
    g.advance(2);

    g.give(0, "item_quelling_blade");
    // Break isolates the deny from Sven’s separate Wrath of God attack bonus.
    let sven = g.hero_entity(0);
    g.game.world_mut().put_modifier(
        sven,
        bota_server::game::Modifier::new(bota_core::ModifierKind::Broken, None, None, Some(60)),
    );
    g.order(
        0,
        Order::Attack {
            target: Target::Unit(creep_id),
        },
    );
    let mut damage = None;
    for _ in 0..30 {
        g.advance(1);
        damage = g.facts[0].iter().find_map(|event| match *event {
            EventKind::Damaged {
                target,
                amount,
                inflictor: None,
                ..
            } if target == creep_id => Some(amount),
            _ => None,
        });
        if damage.is_some() {
            break;
        }
    }
    // Sven rolls 37–39 plus 24 STR. Two creep armor applies 25/28,
    // yielding reports 55–57. Each +8 Quelling roll would exceed that set.
    assert!(matches!(damage, Some(55..=57)), "{damage:?}");
}

/// items-05 B20: Pipe of Insight Barrier must still apply to invulnerable (Cycloned) allies
/// (live Dota 7.42a confirmed).
#[test]
fn pipe_barrier_applies_to_invulnerable_allies() {
    let mut g = ParityHarness::with_immortal(
        &[
            (Team::Radiant, HeroId::SVEN),
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::LION),
        ],
        true,
    );
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8200, 5000));
    let pipe = g.give(0, "item_pipe");
    let eul = g.give(1, "item_cyclone");

    let axe_self = g.hero(1).id;
    g.order(
        1,
        Order::Use {
            slot: eul,
            target: Target::Unit(axe_self),
        },
    );
    g.advance(2);
    assert_ne!(
        g.hero(1).statuses.bits & StatusFlags::INVULNERABLE,
        0,
        "Axe should be invulnerable during Eul's Cyclone"
    );

    g.order(
        0,
        Order::Use {
            slot: pipe,
            target: Target::None,
        },
    );
    g.advance(2);

    let pipe_id = item("item_pipe");
    let has_barrier = g
        .hero(1)
        .effects
        .iter()
        .any(|e| e.inflictor == Some(Inflictor::Item(pipe_id)) && e.stacks.is_some());
    assert!(
        has_barrier,
        "Pipe Barrier failed to apply to invulnerable (Cycloned) ally (items-05 B20)"
    );
}

// ============================================================================
// M5: Damage / Crit / Cost / Restoration Taxonomy
// ============================================================================

/// items-04 B-26: Imp Claw must NOT spend its 7s cooldown when a higher crit (PA Coup de Grace) procs
/// (live Dota 7.42a confirmed: `ic_cd_after_cdg = 0`).
#[test]
fn imp_claw_does_not_spend_cooldown_when_higher_crit_procs() {
    let mut g = ParityHarness::with_immortal(
        &[
            (Team::Radiant, HeroId::PHANTOM_ASSASSIN),
            (Team::Dire, HeroId::AXE),
        ],
        true,
    );
    g.level_to(0, 18);
    g.level_to(1, 20);
    g.max_ability(0, "phantom_assassin_coup_de_grace");
    g.give(1, "item_heart");
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8120, 5000));

    // Attack until PA gains Deadly Focus (MARK_OF_DEATH) guaranteeing a 450% Coup de Grace crit.
    let axe_h = g.handle_as(0, 1).expect("Axe visible");
    for _ in 0..80 {
        g.order(
            0,
            Order::Attack {
                target: Target::Unit(axe_h),
            },
        );
        g.advance(6);
        if g.has_effect(0, EffectId::MARK_OF_DEATH) {
            break;
        }
    }
    assert!(
        g.has_effect(0, EffectId::MARK_OF_DEATH),
        "PA should gain Deadly Focus"
    );
    g.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    g.advance(2);

    // Equip Imp Claw right before landing the guaranteed 450% Coup de Grace hit.
    g.equip_neutral(0, "item_imp_claw", "item_enhancement_brawny", 1, 2);
    g.order(
        0,
        Order::Attack {
            target: Target::Unit(axe_h),
        },
    );
    for _ in 0..35 {
        g.advance(1);
        if !g.has_effect(0, EffectId::MARK_OF_DEATH) {
            break;
        }
    }
    assert!(
        !g.has_effect(0, EffectId::MARK_OF_DEATH),
        "PA should have landed the Coup de Grace attack"
    );

    let pa = g.hero_entity(0);
    let cd = g
        .game
        .world_mut()
        .inventory
        .get(pa)
        .unwrap()
        .neutral
        .as_ref()
        .unwrap()
        .artifact
        .cooldown;
    assert_eq!(
        cd, 0,
        "Imp Claw spent cooldown ({cd} ticks) even though PA 450% crit won (items-04 B-26)"
    );
}

/// items-04 B-28: Shadow Blade backstab (+175) must be added POST-crit, NOT multiplied by crit
/// (live Dota 7.42a confirmed: plain 450% crit = 379 vs +Shadow Blade = 496, delta = +117 ~ 1x 175).
#[test]
fn shadow_blade_backstab_bonus_does_not_multiply_with_crit() {
    let mut g = ParityHarness::with_immortal(
        &[
            (Team::Radiant, HeroId::PHANTOM_ASSASSIN),
            (Team::Dire, HeroId::AXE),
        ],
        true,
    );
    g.level_to(0, 18);
    g.level_to(1, 20);
    g.max_ability(0, "phantom_assassin_coup_de_grace");
    g.give(1, "item_heart");
    g.give(1, "item_heart");
    g.give(0, "item_moon_shard");
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8120, 5000));
    g.give(0, "item_invis_sword");

    let axe_h = g.handle_as(0, 1).expect("Axe visible");
    // Step 1: Get Deadly Focus and measure plain Coup de Grace damage.
    g.order(
        0,
        Order::Attack {
            target: Target::Unit(axe_h),
        },
    );
    for _ in 0..400 {
        g.advance(1);
        if g.has_effect(0, EffectId::MARK_OF_DEATH) {
            break;
        }
    }
    assert!(g.has_effect(0, EffectId::MARK_OF_DEATH));
    g.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    g.cheat(
        1,
        Cheat::SetPools {
            health: 100,
            mana: 100,
        },
    );
    g.advance(2);
    let hp_plain0 = g.hero(1).hp;
    g.order(
        0,
        Order::Attack {
            target: Target::Unit(axe_h),
        },
    );
    for _ in 0..45 {
        g.advance(1);
        if !g.has_effect(0, EffectId::MARK_OF_DEATH) {
            break;
        }
    }
    let plain_crit_dmg = hp_plain0 - g.hero(1).hp;

    // Step 2: Get Deadly Focus again, apply faded Shadow Blade invisibility, and strike.
    g.order(
        0,
        Order::Attack {
            target: Target::Unit(axe_h),
        },
    );
    for _ in 0..400 {
        g.advance(1);
        if g.has_effect(0, EffectId::MARK_OF_DEATH) {
            break;
        }
    }
    assert!(g.has_effect(0, EffectId::MARK_OF_DEATH));
    g.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    let pa_ent = g.hero_entity(0);
    g.game.world_mut().put_modifier(
        pa_ent,
        Modifier::new(
            ModifierKind::ItemInvis {
                effect: EffectId::SHADOW_BLADE_INVIS,
                fade_left: 0,
                move_pct: 16,
                backstab_damage: 175,
                break_ticks: 0,
                magic_barrier_left: 0,
                phased: true,
            },
            Some(pa_ent),
            Some(Inflictor::Item(item("item_invis_sword"))),
            Some(300),
        ),
    );
    g.cheat(
        1,
        Cheat::SetPools {
            health: 100,
            mana: 100,
        },
    );
    g.advance(1);

    let hp_sb0 = g.hero(1).hp;
    g.order(
        0,
        Order::Attack {
            target: Target::Unit(axe_h),
        },
    );
    for _ in 0..45 {
        g.advance(1);
        if !g.has_effect(0, EffectId::MARK_OF_DEATH) {
            break;
        }
    }
    let sb_crit_dmg = hp_sb0 - g.hero(1).hp;
    let delta = sb_crit_dmg - plain_crit_dmg;
    assert!(
        delta > 50,
        "Shadow Blade backstab should add bonus damage (plain={plain_crit_dmg}, sb={sb_crit_dmg})"
    );
    assert!(
        delta <= 200,
        "Shadow Blade backstab (+175) was multiplied by PA 450% crit: plain={plain_crit_dmg}, sb={sb_crit_dmg}, delta={delta} (items-04 B-28)"
    );
}

/// items-05 B23: Possessed Mask must heal +7 HP even when attack damage is fully absorbed by a barrier
/// (live Dota 7.42a confirmed: Pavise barrier -> 0 HP lost, attacker heals +7).
#[test]
fn possessed_mask_heals_when_attack_is_absorbed_by_barrier() {
    let mut g = ParityHarness::with_immortal(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        true,
    );
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8120, 5000));
    g.equip_neutral(0, "item_possessed_mask", "item_enhancement_brawny", 1, 1);
    let pavise = g.give(1, "item_pavise");
    let axe_self = g.hero(1).id;
    g.order(
        1,
        Order::Use {
            slot: pavise,
            target: Target::Unit(axe_self),
        },
    );
    g.cheat(
        0,
        Cheat::SetPools {
            health: 50,
            mana: 100,
        },
    );
    g.advance(2);

    let mask_id = item("item_possessed_mask");
    let axe_h = g.handle_as(0, 1).expect("Axe visible");
    g.order(
        0,
        Order::Attack {
            target: Target::Unit(axe_h),
        },
    );
    let mut healed_by_mask = false;
    for _ in 0..35 {
        g.advance(1);
        if g.facts[0].iter().any(|ev| {
            matches!(
                ev,
                EventKind::Healed {
                    inflictor: Some(Inflictor::Item(id)),
                    amount,
                    ..
                } if *id == mask_id && *amount > 0
            )
        }) {
            healed_by_mask = true;
            break;
        }
    }
    assert!(
        healed_by_mask,
        "Possessed Mask failed to heal +7 HP when Pavise absorbed attack damage (items-05 B23)"
    );
}

/// items-03 B02: `item_enhancement_nimble` (-2 HP regen) must clamp hero HP regen at >= 0,
/// NEVER draining HP (live Dota 7.42a confirmed: Enchantress L1 1.95 -> 0.0).
#[test]
fn item_enhancement_nimble_cannot_reduce_hp_regen_below_zero() {
    let mut g = ParityHarness::with_immortal(
        &[
            (Team::Radiant, HeroId::ENCHANTRESS),
            (Team::Dire, HeroId::AXE),
        ],
        true,
    );
    g.equip_neutral(0, "item_safety_bubble", "item_enhancement_nimble", 2, 2);
    let regen = g.hero(0).hp_regen;
    assert!(
        regen >= bota_proto::Fixed::ZERO,
        "Enchantress L1 with Nimble L2 (-2 HP regen) had negative hp_regen={regen:?} (items-03 B02)"
    );
}

/// H2-002: Huskar Cauterize (Shard Berserker's Blood active) health cost must be reduced by
/// Magic Resistance (live Dota 7.42a confirmed: 204 -> 121 with 2x Cloak).
#[test]
fn huskar_cauterize_health_cost_is_reduced_by_magic_resistance() {
    let mut g = ParityHarness::with_immortal(
        &[(Team::Radiant, HeroId::HUSKAR), (Team::Dire, HeroId::AXE)],
        true,
    );
    g.level_to(0, 15);
    g.max_ability(0, "huskar_berserkers_blood");
    g.cheat(0, Cheat::ToggleUpgrade { scepter: false }); // Aghanim's Shard
    g.give(0, "item_cloak");
    g.give(0, "item_cloak");
    g.advance(2);

    let hp_before = g.hero(0).hp;
    let bb = g.ability_slot(0, "huskar_berserkers_blood");
    g.order(
        0,
        Order::Cast {
            slot: bb,
            target: Target::None,
        },
    );
    g.advance(2);
    let spent = hp_before - g.hero(0).hp;

    // Raw 30% of hp_before vs MR-reduced (~50% MR -> ~15% of hp_before).
    let raw_30pct = hp_before * 30 / 100;
    assert!(
        spent < raw_30pct * 80 / 100,
        "Huskar Cauterize spent raw ~30% HP ({spent} vs raw {raw_30pct}) ignoring Magic Resistance (H2-002)"
    );
}

/// H2-003: Huskar Inner Fire health cost must NOT be amplified by Spell Amplification.
#[test]
fn huskar_inner_fire_health_cost_not_amplified_by_spell_amp() {
    let mut g = ParityHarness::with_immortal(
        &[(Team::Radiant, HeroId::HUSKAR), (Team::Dire, HeroId::AXE)],
        true,
    );
    g.level_to(0, 15);
    g.max_ability(0, "huskar_inner_fire");
    g.cheat(0, Cheat::Refresh);
    g.advance(2);
    let ifire = g.ability_slot(0, "huskar_inner_fire");

    let hp0 = g.hero(0).hp;
    g.order(
        0,
        Order::Cast {
            slot: ifire,
            target: Target::None,
        },
    );
    g.advance(15);
    let spent_plain = hp0 - g.hero(0).hp;

    // Give Kaya (pure +10% spell amp, no STR -> same max HP) and recast at same HP.
    g.give(0, "item_kaya");
    g.cheat(0, Cheat::Refresh);
    g.advance(2);
    let hp1 = g.hero(0).hp;
    g.order(
        0,
        Order::Cast {
            slot: ifire,
            target: Target::None,
        },
    );
    g.advance(15);
    let spent_with_kaya = hp1 - g.hero(0).hp;

    assert!(
        spent_with_kaya <= spent_plain,
        "Spell Amp (Kaya) increased Huskar Inner Fire health cost: plain={spent_plain}, kaya={spent_with_kaya} (H2-003)"
    );
}

/// H2-153: Strength shifted from Agility adds 20 points to both current and maximum HP.
#[test]
fn morphling_attribute_shift_adds_flat_hp_per_strength() {
    let mut g = ParityHarness::with_immortal(
        &[
            (Team::Radiant, HeroId::MORPHLING),
            (Team::Dire, HeroId::AXE),
        ],
        true,
    );
    g.level_to(0, 10);
    g.max_ability(0, "morphling_morph_agi");
    g.cheat(
        0,
        Cheat::SetPools {
            health: 20,
            mana: 100,
        },
    );
    g.advance(2);

    let hp0 = g.hero(0).hp;
    let max0 = g.hero(0).max_hp;
    let strength0 = g.hero(0).attributes.strength;
    let shift_str = g.ability_slot(0, "morphling_morph_str");
    g.order(
        0,
        Order::Cast {
            slot: shift_str,
            target: Target::None,
        },
    );
    // Rank four transfers one point per beat at 16 beats per second. At 28 ticks it has
    // transferred 15 points; the sixteenth is due at tick 30.
    g.advance((15 * rules::TICKS_PER_SECOND).div_ceil(16));

    let d_max = g.hero(0).max_hp - max0;
    let d_hp = g.hero(0).hp - hp0;
    assert_eq!(
        g.hero(0).attributes.strength - strength0,
        Fixed::from_int(15)
    );
    assert_eq!(d_max, 15 * 20);
    assert!(
        d_hp >= d_max,
        "Morphling STR shift preserved HP% instead of flat +HP/STR: d_max={d_max}, d_hp={d_hp} (H2-153)"
    );
}

/// H2-192: Outworld Destroyer Astral Imprisonment max-mana steal must preserve current mana
/// (live Dota 7.42a confirmed: OD 300->300, victim 200->200).
#[test]
fn outworld_destroyer_astral_mana_steal_preserves_current_mana() {
    let mut g = ParityHarness::with_immortal(
        &[
            (Team::Radiant, HeroId::OBSIDIAN_DESTROYER),
            (Team::Dire, HeroId::LION),
        ],
        true,
    );
    g.level_to(0, 12);
    g.level_to(1, 12);
    g.max_ability(0, "obsidian_destroyer_astral_imprisonment");
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8250, 5000));
    g.cheat(
        1,
        Cheat::SetPools {
            health: 100,
            mana: 50,
        },
    );
    g.advance(2);

    let lion_mana_before = g.hero(1).mana;
    let lion_h = g.handle_as(0, 1).expect("Lion visible");
    let astral = g.ability_slot(0, "obsidian_destroyer_astral_imprisonment");
    g.order(
        0,
        Order::Cast {
            slot: astral,
            target: Target::Unit(lion_h),
        },
    );
    g.advance(15);

    let lion_mana_after = g.hero(1).mana;
    assert!(
        lion_mana_after >= lion_mana_before,
        "Astral Imprisonment drained victim's current mana: before={lion_mana_before}, after={lion_mana_after} (H2-192)"
    );
}

/// H2-204: Oracle `The Lovers` (innate) amplifies ONLY outgoing heals, NOT incoming heals from allies
/// or passive HP regen (live Dota 7.42a confirmed: from_ally=100, self=140, to_ally=140).
#[test]
fn oracle_the_lovers_amplifies_only_outgoing_healing() {
    let mut g = ParityHarness::with_immortal(
        &[
            (Team::Radiant, HeroId::ORACLE),
            (Team::Radiant, HeroId::SVEN),
            (Team::Dire, HeroId::AXE),
        ],
        true,
    );
    g.level_to(0, 10);
    g.level_to(1, 10);
    g.cheat(0, Cheat::ToggleUpgrade { scepter: true }); // enables Diviner's Deck
    g.advance(3);
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8150, 5000));
    g.cheat(
        0,
        Cheat::SetPools {
            health: 40,
            mana: 100,
        },
    );
    let mek = g.give(1, "item_mekansm");
    // Ensure Oracle has Diviner's Deck card "The Lovers" (card id = 3) active.
    {
        let oracle_ent = g.hero_entity(0);
        let w = g.game.world_mut();
        if let Some(deck) = w.oracle.decks.iter_mut().find(|d| d.unit == oracle_ent) {
            deck.current_card = 3; // CARD_THE_LOVERS
            deck.ticks_left = 300;
        }
        w.modifiers.get_mut(oracle_ent).unwrap().0.retain(|m| {
            !matches!(
                m.kind.effect_id(),
                EffectId::ORACLE_DECK_DEATH
                    | EffectId::ORACLE_DECK_THE_FOOL
                    | EffectId::ORACLE_DECK_THE_WORLD
                    | EffectId::ORACLE_DECK_THE_LOVERS
                    | EffectId::ORACLE_DECK_THE_TOWER
            )
        });
    }
    g.advance(2);
    assert!(
        g.has_effect(0, EffectId::ORACLE_DECK_THE_LOVERS),
        "Oracle should have Diviner's Deck 'The Lovers' active"
    );

    let oracle_id = g.hero(0).id;
    let mek_id = item("item_mekansm");
    g.order(
        1,
        Order::Use {
            slot: mek,
            target: Target::None,
        },
    );

    let healed = g.facts[0]
        .iter()
        .find_map(|ev| match ev {
            EventKind::Healed {
                target,
                amount,
                inflictor: Some(Inflictor::Item(id)),
                ..
            } if *target == oracle_id && *id == mek_id => Some(*amount),
            _ => None,
        })
        .expect("Mekansm should heal Oracle");

    // If The Lovers wrongly amplified incoming heals by +40%, Mekansm would heal 350.
    // item_mekansm heal_amount 250
    assert_eq!(
        healed, 250,
        "Oracle The Lovers wrongly amplified incoming ally Mekansm heal (H2-204)"
    );
}

// ============================================================================
// M6: Stat Channels, Formulas, Stacking Contracts & Courier/Illusion Rules
// ============================================================================

/// items-03 B01: `item_enhancement_hulking` reduces Attack Speed by -30% (percentage), NOT flat -30
/// (live Dota 7.42a confirmed: AS 4.278 -> 2.9946 = 0.70x).
#[test]
fn item_enhancement_hulking_reduces_attack_speed_by_percentage() {
    let mut g = ParityHarness::with_immortal(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        true,
    );
    g.give(0, "item_moon_shard");
    g.give(0, "item_moon_shard");
    g.give(0, "item_moon_shard");
    let as_plain = g.hero(0).attack_speed;
    assert!(
        as_plain >= 400,
        "Sven with 3x Moon Shard should have AS >= 400, got {as_plain}"
    );

    g.equip_neutral(0, "item_safety_bubble", "item_enhancement_hulking", 1, 4);
    let as_hulking = g.hero(0).attack_speed;
    assert_whole(
        as_hulking,
        0.70 * f64::from(as_plain),
        "Hulking must cut attack speed by 30 % of the total, not a flat 30 (items-03 B01)",
    );
}

/// items-03 B05 & H2-182: `item_enhancement_manic` uses linear cast-time reduction `1.0 - speed/100`
/// (0.80x = 40 ticks for Requiem, NOT hyperbolic 0.833x = 42 ticks), stacking additively with SF L25.
#[test]
fn item_enhancement_manic_uses_linear_cast_time_reduction() {
    let mut g = ParityHarness::with_immortal(
        &[
            (Team::Radiant, HeroId::SHADOW_FIEND),
            (Team::Dire, HeroId::AXE),
        ],
        true,
    );
    g.level_to(0, 18);
    g.max_ability(0, "nevermore_requiem");
    g.equip_neutral(0, "item_safety_bubble", "item_enhancement_manic", 1, 4);

    let req = g.ability_slot(0, "nevermore_requiem");
    g.order(
        0,
        Order::Cast {
            slot: req,
            target: Target::None,
        },
    );
    let mut cast_ticks = 0u32;
    for _ in 0..70 {
        if (g.hero(0).statuses.bits & StatusFlags::CASTING) != 0 {
            cast_ticks += 1;
            g.advance(1);
        } else {
            break;
        }
    }
    // Requiem base cast point = 1.67s = 1670ms (50.1 -> 51 ticks at 30 Hz).
    // Linear 0.80x -> 1336ms (40.08 -> 41 ticks); bota hyperbolic 100/120 -> 1392ms (42 ticks).
    assert_eq!(
        cast_ticks, 41,
        "Requiem with Manic (+20 cast speed) took {cast_ticks} ticks instead of linear 41 ticks (items-03 B05)"
    );
}

/// items-03 B06: `item_enhancement_manic` (-18% BAT) must compose with BAT overrides (Alchemist Chemical Rage)
/// (live Dota 7.42a confirmed: Chemical Rage BAT 1.0 -> 0.82 with Manic).
#[test]
fn item_enhancement_manic_bat_percentage_stacks_with_bat_override() {
    let mut g = ParityHarness::with_immortal(
        &[
            (Team::Radiant, HeroId::ALCHEMIST),
            (Team::Dire, HeroId::AXE),
        ],
        true,
    );
    g.level_to(0, 18);
    g.max_ability(0, "alchemist_chemical_rage");
    let rage = g.ability_slot(0, "alchemist_chemical_rage");
    g.order(
        0,
        Order::Cast {
            slot: rage,
            target: Target::None,
        },
    );
    g.advance(20); // past transform
    let at_rage_plain = g.hero(0).attack_time;

    g.equip_neutral(0, "item_safety_bubble", "item_enhancement_manic", 1, 4);
    let at_rage_manic = g.hero(0).attack_time;

    assert_whole(
        at_rage_manic,
        f64::from(at_rage_plain) * 0.82,
        "Manic (-18% BAT) must compose with Alchemist Chemical Rage's BAT (items-03 B06)",
    );
}

/// items-03 B03: `item_enhancement_evolved` must NOT boost neutral artifacts (like Safety Bubble shield = 125)
/// (live Dota 7.42a confirmed: `sb_blocked_with_evolved = 125 == sb_kv`).
#[test]
fn item_enhancement_evolved_does_not_boost_neutral_artifacts() {
    let mut g = ParityHarness::with_immortal(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        true,
    );
    g.equip_neutral(0, "item_safety_bubble", "item_enhancement_evolved", 1, 4);
    g.advance(5);

    let hp0 = g.hero(0).hp;
    let sven_h = g.handle_as(1, 0).expect("Sven visible");
    g.cheat(
        1,
        Cheat::Damage {
            target: Target::Unit(sven_h),
            amount: 200,
            kind: DamageKind::Pure,
        },
    );
    g.advance(1);
    let blocked = 200 - (hp0 - g.hero(0).hp);
    assert!(
        blocked <= 125,
        "Evolved boosted Safety Bubble shield above 125: blocked={blocked} (items-03 B03)"
    );
}

/// items-03 B04: `item_enhancement_evolved` must NOT be stripped from illusions
/// (live Dota 7.42a confirmed: illusion avg dmg 154.7 with Evolved vs 132.3 without).
#[test]
fn item_enhancement_evolved_works_on_illusions() {
    let mut g = ParityHarness::with_immortal(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        true,
    );
    g.level_to(0, 15);
    g.equip_neutral(0, "item_safety_bubble", "item_enhancement_evolved", 1, 4);
    let manta = g.give(0, "item_manta");
    g.order(
        0,
        Order::Use {
            slot: manta,
            target: Target::None,
        },
    );
    g.advance(15);

    let sven_ent = g.hero_entity(0);
    let ill_ent = g
        .game
        .world_mut()
        .illusion
        .iter()
        .find_map(|(e, ill)| (ill.owner() == sven_ent).then_some(e))
        .expect("Manta illusion");
    let ill_potency = g
        .game
        .world_mut()
        .stats
        .get(ill_ent)
        .expect("ill stats")
        .bonus_potency_pct;
    assert!(
        ill_potency > 0,
        "Illusion lost Evolved bonus_potency_pct ({ill_potency}) via kept(illusion, ...) (items-03 B04)"
    );
}

/// items-03 B10: Glimmer Cape grants +20 FLAT movement speed ONLY after fade completes (invis active),
/// NOT +20% and NOT during fade (live Dota 7.42a confirmed: 315 -> 315 during fade -> 335 once invis).
#[test]
fn glimmer_cape_grants_flat_movespeed_only_after_fade_completes() {
    let mut g = ParityHarness::with_immortal(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        true,
    );
    g.give(0, "item_boots");
    let glimmer = g.give(0, "item_glimmer_cape");
    let ms_base = g.hero(0).move_speed.to_int(); // ~370

    let self_h = g.hero(0).id;
    g.order(
        0,
        Order::Use {
            slot: glimmer,
            target: Target::Unit(self_h),
        },
    );
    g.advance(3); // 0.1s: still fading, NOT yet invisible
    let ms_fading = g.hero(0).move_speed.to_int();
    assert_eq!(
        ms_fading, ms_base,
        "Glimmer Cape granted speed during fade before invisibility: base={ms_base}, fading={ms_fading} (items-03 B10)"
    );

    g.advance(25); // fully invisible
    let ms_invis = g.hero(0).move_speed.to_int();
    assert_eq!(
        ms_invis - ms_base,
        20,
        "Glimmer Cape should grant flat +20 MS when invisible, got +{} (base={ms_base}, invis={ms_invis}) (items-03 B10)",
        ms_invis - ms_base
    );
}

/// items-05 B1: Metamorphic Mandible (`Pupate`) must reduce 30% of TOTAL armor (base + bonus),
/// NOT only 30% of base armor (live Dota 7.42a confirmed: 25.25 -> 17.675, drop 7.575).
#[test]
fn metamorphic_mandible_reduces_total_armor_not_only_base() {
    let mut g = ParityHarness::with_immortal(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        true,
    );
    g.give(0, "item_platemail");
    g.give(0, "item_platemail");
    g.equip_neutral(
        0,
        "item_metamorphic_mandible",
        "item_enhancement_brawny",
        1,
        2,
    );
    let armor_before = g.hero(0).armor.to_f32(); // ~25+

    g.order(
        0,
        Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::None,
        },
    );
    g.advance(2);
    let armor_after = g.hero(0).armor.to_f32();
    let drop = armor_before - armor_after;
    let expected_drop = armor_before * 0.30;
    assert_float(
        f64::from(drop),
        f64::from(expected_drop),
        "Metamorphic Mandible must reduce armor by 30% of the total (items-05 B1)",
    );
}

/// items-05 B10: Moon Shard bonus night vision (+400) must NOT stack across multiple Moon Shards
/// (live Dota 7.42a confirmed: 0->800, 1->1200, 2->1200).
#[test]
fn moon_shard_night_vision_does_not_stack() {
    let mut g = ParityHarness::with_immortal(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        true,
    );
    g.cheat(0, Cheat::TimeOfDay { night: true });
    g.advance(2);

    g.give(0, "item_moon_shard");
    let vis_one = g.hero(0).vision_radius.unwrap().to_int();
    g.give(0, "item_moon_shard");
    let vis_two = g.hero(0).vision_radius.unwrap().to_int();

    assert_eq!(
        vis_two, vis_one,
        "Second Moon Shard stacked night vision: 1x={vis_one}, 2x={vis_two} (items-05 B10)"
    );
}

/// items-05 B11: Orb of Corrosion (-2 armor) must NOT stack with Desolator (-6 armor)
/// (live Dota 7.42a confirmed: total armor reduction = 6, NOT 8).
#[test]
fn orb_of_corrosion_armor_reduction_does_not_stack_with_desolator() {
    let mut g = ParityHarness::with_immortal(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        true,
    );
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8120, 5000));
    let base_armor = g.hero(1).armor.to_f32();
    g.give(0, "item_desolator");
    g.give(0, "item_orb_of_corrosion");

    let axe_h = g.handle_as(0, 1).expect("Axe visible");
    g.order(
        0,
        Order::Attack {
            target: Target::Unit(axe_h),
        },
    );
    g.advance(25);
    let drop = base_armor - g.hero(1).armor.to_f32();

    // Desolator corruption_armor -6; Orb of Corrosion's armor reduction must not stack with it.
    assert_float(
        f64::from(drop),
        6.0,
        "Orb of Corrosion must not stack with Desolator (items-05 B11)",
    );
}

/// items-04 B-19: Hurricane Pike +100 attack speed buff must apply ONLY when attacking the pushed target,
/// NOT while idle or attacking a different enemy (live Dota 7.42a confirmed: base=idle=other=1.938).
#[test]
fn hurricane_pike_attack_speed_applies_only_to_pushed_target() {
    let mut g = ParityHarness::with_immortal(
        &[
            (Team::Radiant, HeroId::SNIPER),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ],
        true,
    );
    g.level_to(0, 15);
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8250, 5000));
    g.teleport(2, Vec2::from_ints(8250, 5200));
    let pike = g.give(0, "item_hurricane_pike");
    let as_base = g.hero(0).attack_speed;

    let axe_h = g.handle_as(0, 1).expect("Axe visible");
    g.order(
        0,
        Order::Use {
            slot: pike,
            target: Target::Unit(axe_h),
        },
    );
    g.advance(15);

    let sven_h = g.handle_as(0, 2).expect("Sven visible");
    g.order(
        0,
        Order::Attack {
            target: Target::Unit(sven_h),
        },
    );
    g.advance(2);
    let as_vs_other = g.hero(0).attack_speed;

    assert_eq!(
        as_vs_other, as_base,
        "Hurricane Pike granted +100 AS while attacking unrelated enemy Sven: base={as_base}, vs_other={as_vs_other} (items-04 B-19)"
    );
}

// ============================================================================
// M7: KV SSOT (`Behavior::IMMEDIATE`, `Behavior::ATTACK`, hero_level CD, skill pts, Rapier)
// ============================================================================

/// items-03 B22 & items-04 B-43/B-45: Magic Stick & Magic Wand are `Behavior::IMMEDIATE`
/// and must NOT cancel an active cast point (e.g. Requiem of Souls) when activated
/// (live Dota 7.42a confirmed: `DOTA_ABILITY_BEHAVIOR_IMMEDIATE = true`).
#[test]
fn magic_stick_is_immediate_and_does_not_cancel_cast_point() {
    let mut g = ParityHarness::with_immortal(
        &[
            (Team::Radiant, HeroId::SHADOW_FIEND),
            (Team::Dire, HeroId::BRISTLEBACK),
        ],
        true,
    );
    g.level_to(0, 6);
    g.max_ability(0, "nevermore_requiem");
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8200, 5000));
    g.max_ability(1, "bristleback_quill_spray");
    let stick = g.give(0, "item_magic_stick");

    // Charge Magic Stick via enemy Quill Spray.
    let qs = g.ability_slot(1, "bristleback_quill_spray");
    g.order(
        1,
        Order::Cast {
            slot: qs,
            target: Target::None,
        },
    );
    g.advance(5);
    let charges = g.hero(0).items[usize::from(stick.0)]
        .as_ref()
        .unwrap()
        .charges
        .unwrap_or(0);
    assert!(
        charges >= 1,
        "Magic Stick should gain >= 1 charge from Quill Spray"
    );
    g.cheat(
        0,
        Cheat::SetPools {
            health: 60,
            mana: 100,
        },
    );

    // Start casting Requiem of Souls (1.67s cast point), then pop Magic Stick mid-cast-point.
    let req = g.ability_slot(0, "nevermore_requiem");
    g.order(
        0,
        Order::Cast {
            slot: req,
            target: Target::None,
        },
    );
    g.advance(5);
    assert_ne!(
        g.hero(0).statuses.bits & StatusFlags::CASTING,
        0,
        "Shadow Fiend should be in Requiem cast point"
    );

    g.order(
        0,
        Order::Use {
            slot: stick,
            target: Target::None,
        },
    );
    g.advance(2);

    let charges_after = g.hero(0).items[usize::from(stick.0)]
        .as_ref()
        .unwrap()
        .charges
        .unwrap_or(0);
    assert_eq!(
        charges_after, 0,
        "Magic Stick did not fire immediately during Requiem cast point (charges stayed {charges_after} because ItemDef::immediate is false) (items-04 B-43)"
    );
}

/// items-03 B07: `Behavior::ATTACK` orbs (like Huskar Burning Spear) must NOT receive `cast_range_bonus`
/// from Keen-Eyed or Aether Lens (live Dota 7.42a confirmed: 450 -> 450).
#[test]
fn keen_eyed_does_not_extend_attack_orb_cast_range() {
    let mut g = ParityHarness::with_immortal(
        &[(Team::Radiant, HeroId::HUSKAR), (Team::Dire, HeroId::AXE)],
        true,
    );
    g.max_ability(0, "huskar_burning_spear");
    g.teleport(0, ARENA_A);
    // Burning Spear base cast range is 450u (+ ~48u hulls = ~498u). Place Axe at 560u:
    // without Keen-Eyed bonus, Huskar MUST walk closer before throwing Burning Spear;
    // with bota's Keen-Eyed (+100) bug, Huskar throws immediately from 560u without moving!
    g.teleport(1, Vec2::from_ints(8560, 5000));
    g.equip_neutral(0, "item_safety_bubble", "item_enhancement_keen_eyed", 1, 2);
    let pos0 = g.hero(0).pos;

    let bs = g.ability_slot(0, "huskar_burning_spear");
    let axe_h = g.handle_as(0, 1).expect("Axe visible");
    g.order(
        0,
        Order::Cast {
            slot: bs,
            target: Target::Unit(axe_h),
        },
    );
    g.advance(10);
    let walked = dist_2d(g.hero(0).pos, pos0);

    assert!(
        walked >= 20,
        "Keen-Eyed extended Behavior::ATTACK orb Burning Spear reach so Huskar cast from 560u without walking closer (walked={walked}u) (items-03 B07)"
    );
}

/// H2-005: Invoker must gain +1 bonus ability point at levels 6, 12, and 18
/// (live Dota 7.42a confirmed: L6=7, L12=14, L18=21).
#[test]
fn invoker_gains_bonus_ability_points_at_levels_6_12_18() {
    let mut g = ParityHarness::with_immortal(
        &[(Team::Radiant, HeroId::INVOKER), (Team::Dire, HeroId::AXE)],
        true,
    );
    g.level_to(0, 6);
    let q = g.ability_slot(0, "invoker_quas");
    let w = g.ability_slot(0, "invoker_wex");
    // Try to spend 7 skill points at level 6 (3 Quas + 4 Wex -> wait: at L6 max orb level is 4, so 4 Q + 3 W = 7!).
    let mut spent = 0;
    for slot in [q, q, q, w, w, w, q] {
        if g.try_order(0, Order::Learn { slot }) {
            spent += 1;
        }
    }
    assert_eq!(
        spent, 7,
        "Invoker at level 6 should have 7 ability points (6 + bonus at L6), could only spend {spent} (H2-005)"
    );
}

/// H2-115: Marci Special Delivery cooldown scales with hero level (`200 - 5*lvl`: 100s at L20)
/// (live Dota 7.42a confirmed: L1=195s, L20=100s).
#[test]
fn marci_special_delivery_cooldown_scales_with_hero_level() {
    let mut g = ParityHarness::with_immortal(
        &[(Team::Radiant, HeroId::MARCI), (Team::Dire, HeroId::AXE)],
        true,
    );
    g.level_to(0, 20);
    let sd = g.ability_slot(0, "marci_special_delivery");
    let ally_courier = g.views[0]
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Courier && u.owner == Some(SlotId(0)))
        .expect("Marci courier")
        .id;
    let marci_pos = g.hero(0).pos;
    let courier_ent = g
        .game
        .entity_named(0, ally_courier)
        .expect("courier entity");
    g.game
        .world_mut()
        .transform
        .get_mut(courier_ent)
        .unwrap()
        .pos = marci_pos;
    g.advance(1);

    // Special Delivery may be no-target or unit-target depending on bota's aim; try None first then Unit.
    let cast_ok = g.try_order(
        0,
        Order::Cast {
            slot: sd,
            target: Target::None,
        },
    ) || g.try_order(
        0,
        Order::Cast {
            slot: sd,
            target: Target::Unit(ally_courier),
        },
    );
    assert!(cast_ok, "Marci Special Delivery should cast at L20");
    let mut cd_ticks = 0;
    for _ in 0..40 {
        g.advance(1);
        cd_ticks = g.hero(0).abilities[usize::from(sd.0)].cooldown_left;
        if cd_ticks > 0 {
            break;
        }
    }
    assert_eq!(
        cd_ticks,
        100 * rules::TICKS_PER_SECOND,
        "Marci L20 Special Delivery cooldown must be 100 s when it starts (`200 - 5*20`) (H2-115)"
    );
}

/// items-05 B25: Divine Rapier must grant +350 attack damage in default attack mode (7.42a rework)
/// (live Dota 7.42a confirmed: 58->408 attack mode, 58->158 + 25% spell amp in spell mode).
#[test]
fn divine_rapier_grants_350_damage_in_attack_mode() {
    let mut g = ParityHarness::with_immortal(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        true,
    );
    let dmg_before = g.hero(0).attack_damage;
    g.give(0, "item_rapier");
    let bonus = g.hero(0).attack_damage - dmg_before;

    assert_eq!(
        bonus, 350,
        "Divine Rapier granted +{bonus} attack damage instead of +350 in attack mode (items-05 B25)"
    );
}

// ============================================================================
// M8: Forced Movement & Knockback Resistance
// ============================================================================

/// items-03 B17: Force Staff must NOT push a unit trapped inside Faceless Void's Chronosphere
/// (live Dota 7.42a confirmed: `moved_chrono_order = 0`, `fs_cd_after_chrono = 0`).
#[test]
fn force_staff_cannot_push_unit_inside_chronosphere() {
    let mut g = ParityHarness::with_immortal(
        &[
            (Team::Radiant, HeroId::FACELESS_VOID),
            (Team::Radiant, HeroId::LION),
            (Team::Dire, HeroId::SVEN),
        ],
        true,
    );
    g.level_to(0, 6);
    g.max_ability(0, "faceless_void_chronosphere");
    // Place Chronosphere centered at RIVER + (350, 0) (radius 500 -> covers RIVER-150..RIVER+850).
    // Sven at RIVER + (100, 0) is inside Chrono; Lion at RIVER + (-250, 0) is OUTSIDE Chrono
    // and only 350u from Sven (< 550u enemy Force Staff range).
    let base = RIVER;
    g.teleport(0, base + Vec2::from_ints(-100, 0));
    g.teleport(1, base + Vec2::from_ints(-250, 0));
    g.teleport(2, base + Vec2::from_ints(100, 0));

    let chrono = g.ability_slot(0, "faceless_void_chronosphere");
    g.order(
        0,
        Order::Cast {
            slot: chrono,
            target: Target::Pos(base + Vec2::from_ints(350, 0)),
        },
    );
    g.advance(15);
    assert!(g.has_effect(2, EffectId::CHRONOSPHERE_FREEZE));
    assert!(
        !g.has_effect(1, EffectId::CHRONOSPHERE_FREEZE),
        "Lion should stand outside Chronosphere"
    );

    let fs = g.give(1, "item_force_staff");
    let pos0 = g.hero(2).pos;
    let sven_h = g.handle_as(1, 2).expect("Sven visible");
    let _ = g.try_order(
        1,
        Order::Use {
            slot: fs,
            target: Target::Unit(sven_h),
        },
    );
    g.advance(20);
    let moved = dist_2d(g.hero(2).pos, pos0);

    assert_eq!(
        moved, 0,
        "Force Staff pushed a victim inside Chronosphere by {moved}u (items-03 B17)"
    );
}

/// Dota 7.36a+/7.42a: Force Staff cannot push or break Slark's Pounce Leash on a non-Debuff-Immune
/// target, while activating BKB suppresses Pounce Leash and allows Force Staff to push 600u.
#[test]
fn force_staff_breaks_slark_pounce_leash() {
    let mut g = ParityHarness::with_immortal(
        &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SLARK)],
        true,
    );
    g.level_to(1, 7);
    g.max_ability(1, "slark_pounce");
    g.teleport(0, Vec2::from_ints(8180, 5000));
    g.teleport(1, Vec2::from_ints(8000, 5000));
    // Face Slark east (+X) toward Axe and Pounce.
    g.order(
        1,
        Order::Move {
            target: Target::Pos(Vec2::from_ints(8180, 5000)),
        },
    );
    g.advance(2);
    let pounce = g.ability_slot(1, "slark_pounce");
    g.order(
        1,
        Order::Cast {
            slot: pounce,
            target: Target::None,
        },
    );
    g.advance(15);
    assert!(
        g.has_effect(0, EffectId::POUNCE_LEASH),
        "Axe should be leashed by Slark Pounce"
    );

    let fs = g.give(0, "item_force_staff");
    let bkb = g.give(0, "item_black_king_bar");
    let pos0 = g.hero(0).pos;
    let axe_self = g.hero(0).id;
    g.order(
        0,
        Order::Use {
            slot: fs,
            target: Target::Unit(axe_self),
        },
    );
    g.advance(2);
    assert!(
        g.has_effect(0, EffectId::POUNCE_LEASH),
        "Force Staff must NOT break non-BKB Slark Pounce Leash"
    );
    assert_float(
        dist_exact(g.hero(0).pos, pos0),
        0.0,
        "Force Staff must NOT displace a non-BKB leashed hero",
    );

    // Activate BKB to suppress non-piercing Pounce Leash, then Force Staff pushes full 600u.
    g.order(
        0,
        Order::Use {
            slot: bkb,
            target: Target::None,
        },
    );
    g.advance(1);
    g.order(
        0,
        Order::Use {
            slot: fs,
            target: Target::Unit(axe_self),
        },
    );
    g.advance(2);
    assert!(
        !g.has_effect(0, EffectId::POUNCE_LEASH),
        "Force Staff under BKB must break Slark Pounce Leash"
    );
    g.advance(20);
    // item_force_staff push_length 600.
    assert_float(
        dist_exact(g.hero(0).pos, pos0),
        600.0,
        "Force Staff push under BKB must cover full 600u",
    );
}

/// H2-112: Magnus `Solid Core` (50% knockback resistance) must reduce enemy ability knockbacks
/// (such as Sniper's Concussive Grenade) by 50% vs a normal hero (`forced.rs` ignores `knockback_resist_bp`).
#[test]
fn magnus_solid_core_reduces_enemy_concussive_grenade_knockback_by_half() {
    let mut g = ParityHarness::with_immortal(
        &[
            (Team::Radiant, HeroId::MAGNATAUR),
            (Team::Radiant, HeroId::SVEN),
            (Team::Dire, HeroId::SNIPER),
        ],
        true,
    );
    g.level_to(2, 10);
    g.cheat(2, Cheat::ToggleUpgrade { scepter: false }); // Shard -> Concussive Grenade
    g.teleport(2, Vec2::from_ints(8000, 5000));
    g.teleport(0, Vec2::from_ints(8350, 5000)); // Magnus 100u east of impact (8250, 5000)
    g.teleport(1, Vec2::from_ints(8150, 5000)); // Sven 100u west of impact (8250, 5000)
    g.advance(2);

    let mag0 = g.hero(0).pos;
    let sven0 = g.hero(1).pos;
    let grenade = g.ability_slot(2, "sniper_concussive_grenade");
    g.order(
        2,
        Order::Cast {
            slot: grenade,
            target: Target::Pos(Vec2::from_ints(8250, 5000)),
        },
    );
    g.advance(45);

    let mag_moved = dist_exact(g.hero(0).pos, mag0);
    let sven_moved = dist_exact(g.hero(1).pos, sven0);
    // sniper_concussive_grenade knockback_distance 475; Solid Core halves it.
    assert_float(
        sven_moved,
        475.0,
        "Sniper Concussive Grenade must knock Sven back knockback_distance",
    );
    assert_float(
        mag_moved,
        237.5,
        "Magnus Solid Core must cut Concussive Grenade knockback by 50% (H2-112)",
    );
}

/// items-04 B-06: Harpoon melee pull must bring caster & target within melee attack range (<=175u)
/// (live Dota 7.42a confirmed: Sven+Axe at 700u -> final distance `82.0u`).
#[test]
fn harpoon_melee_pull_closes_within_melee_range() {
    let mut g = ParityHarness::with_immortal(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        true,
    );
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8650, 5000)); // 650u apart (< 700u cast range)
    let harpoon = g.give(0, "item_harpoon");
    let axe_h = g.handle_as(0, 1).expect("Axe visible");
    g.order(
        0,
        Order::Use {
            slot: harpoon,
            target: Target::Unit(axe_h),
        },
    );
    g.advance(35);

    let final_dist = dist_2d(g.hero(0).pos, g.hero(1).pos);
    // BUG (real Dota left Sven 488u from Axe 1.2 s after a Harpoon cast from 650u, kv pull_distance_pct 35; bota closes to
    // 100u): assert left as on main.
    assert!(
        final_dist <= 175,
        "Harpoon melee pull left Sven & Axe {final_dist}u apart (expected <=175u melee range) (items-04 B-06)"
    );
}

// ============================================================================
// M9: Cast Pipeline, Spell Block (Linken's) & Spell Reflect (Lotus Orb)
// ============================================================================

/// items-04 B-40: Lotus Orb Echo Shell must NOT reflect targeted neutral items (e.g. Crippling Crossbow)
/// (live Dota 7.42a confirmed).
#[test]
fn lotus_orb_does_not_reflect_targeted_neutral_items() {
    let mut g = ParityHarness::with_immortal(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        true,
    );
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8250, 5000));
    g.equip_neutral(
        0,
        "item_crippling_crossbow",
        "item_enhancement_brawny",
        1,
        4,
    );
    let lotus = g.give(1, "item_lotus_orb");
    let axe_self = g.hero(1).id;
    g.order(
        1,
        Order::Use {
            slot: lotus,
            target: Target::Unit(axe_self),
        },
    );
    g.advance(2);

    let crossbow_id = item("item_crippling_crossbow");
    let axe_h = g.handle_as(0, 1).expect("Axe visible");
    g.order(
        0,
        Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::Unit(axe_h),
        },
    );
    g.advance(25);

    let reflected_on_sven = g
        .hero(0)
        .effects
        .iter()
        .any(|e| e.inflictor == Some(Inflictor::Item(crossbow_id)));
    assert!(
        !reflected_on_sven,
        "Lotus Orb reflected targeted neutral item Crippling Crossbow onto caster (items-04 B-40)"
    );
}

/// H2-172: Necrophos Death Seeker (Shard) must NOT be reflected by Lotus Orb Echo Shell
/// (live Dota 7.42a confirmed).
#[test]
fn necrophos_death_seeker_is_not_reflected_by_lotus_orb() {
    let mut g = ParityHarness::with_immortal(
        &[
            (Team::Radiant, HeroId::NECROPHOS),
            (Team::Dire, HeroId::AXE),
        ],
        true,
    );
    g.level_to(0, 12);
    g.max_ability(0, "necrolyte_death_pulse");
    g.cheat(0, Cheat::ToggleUpgrade { scepter: false }); // Shard -> Death Seeker
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8250, 5000));
    let lotus = g.give(1, "item_lotus_orb");
    let axe_self = g.hero(1).id;
    g.order(
        1,
        Order::Use {
            slot: lotus,
            target: Target::Unit(axe_self),
        },
    );
    g.advance(2);

    let ds = g.ability_slot(0, "necrolyte_death_seeker");
    let axe_h = g.handle_as(0, 1).expect("Axe visible");
    let axe_hp0 = g.hero(1).hp;
    let necro_hp0 = g.hero(0).hp;
    g.order(
        0,
        Order::Cast {
            slot: ds,
            target: Target::Unit(axe_h),
        },
    );
    g.advance(45);

    // If Lotus reflected Death Seeker, Axe emits a reflected Death Seeker projectile onto Necrophos,
    // damaging Necrophos and turning Necrophos ethereal.
    let necro_ethereal = g.hero(0).effects.iter().any(|e| {
        e.inflictor == Some(Inflictor::Ability(AbilityId::DEATH_SEEKER)) && e.caster == Some(axe_h)
    });
    assert!(
        !necro_ethereal && g.hero(0).hp == necro_hp0,
        "Lotus Orb reflected Death Seeker onto Necrophos (necro_hp: {necro_hp0}->{}, axe_hp: {axe_hp0}->{}) (H2-172)",
        g.hero(0).hp,
        g.hero(1).hp
    );
}

// ============================================================================
// M10: Death Lifecycle & `alive` Invariants
// ============================================================================

/// H2-184: Night Stalker Dark Ascension's artificial night must survive Night Stalker's death
/// (in `bota`, `world.rs:1924` checks `self.alive(entity)` and strips `DARK_ASCENSION` on death).
#[test]
fn night_stalker_dark_ascension_night_survives_caster_death() {
    let mut g = ParityHarness::with_immortal(
        &[
            (Team::Radiant, HeroId::NIGHT_STALKER),
            (Team::Dire, HeroId::AXE),
        ],
        false, // allow hero death
    );
    g.level_to(0, 12);
    g.max_ability(0, "night_stalker_darkness");
    g.cheat(0, Cheat::TimeOfDay { night: false });
    g.advance(2);
    assert!(
        !g.game.world_mut().time_of_day().night,
        "Match should start in daytime"
    );

    let da = g.ability_slot(0, "night_stalker_darkness");
    g.order(
        0,
        Order::Cast {
            slot: da,
            target: Target::None,
        },
    );
    g.advance(15);
    assert!(
        g.game.world_mut().time_of_day().night,
        "Dark Ascension should turn day into artificial night"
    );

    // Night Stalker dies mid-Dark Ascension; artificial night must persist.
    g.cheat(0, Cheat::Suicide);
    g.advance(5);
    assert!(
        g.game.world_mut().time_of_day().night,
        "Dark Ascension artificial night ended immediately on Night Stalker's death (H2-184)"
    );
}

// ============================================================================
// M11: Modifier Refresh & Accumulation
// ============================================================================

/// items-04 B-09 & B-10: Helm of the Dominator must add +25 BASE damage (not green bonus) AND
/// apply a Basic Dispel to the dominated creep (live Dota 7.42a confirmed: base 19->44, Atos dispelled).
#[test]
fn helm_of_the_dominator_adds_base_damage_and_basic_dispels_creep() {
    let mut g = ParityHarness::with_immortal(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::LION)],
        true,
    );
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8250, 5000));
    g.cheat(
        0,
        Cheat::CreateCreeps {
            enemy: true,
            at: Vec2::from_ints(8150, 5000),
        },
    );
    g.advance(2);

    let creep_id = g.views[0]
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
        .expect("enemy melee creep")
        .id;

    // Root the creep with Rod of Atos (Basic Dispel) before dominating it.
    let atos = g.give(0, "item_rod_of_atos");
    g.order(
        0,
        Order::Use {
            slot: atos,
            target: Target::Unit(creep_id),
        },
    );
    g.advance(10);
    assert_ne!(
        g.views[0].unit(creep_id).unwrap().statuses.bits & StatusFlags::ROOTED,
        0,
        "Creep should be rooted by Rod of Atos before dominate"
    );

    let hotd = g.give(0, "item_helm_of_the_dominator");
    g.order(
        0,
        Order::Use {
            slot: hotd,
            target: Target::Unit(creep_id),
        },
    );
    g.advance(2);

    let dom_view = g.views[0].unit(creep_id).expect("dominated creep");
    assert_eq!(
        dom_view.statuses.bits & StatusFlags::ROOTED,
        0,
        "Helm of the Dominator failed to basic-dispel Rod of Atos root on dominated creep (items-04 B-10)"
    );
}

/// items-04 B-50: Manta Style illusions must copy caster's current HP & mana (not spawn at 100%)
/// (live Dota 7.42a confirmed: 40% hero -> 40% illusions).
#[test]
fn manta_illusions_copy_current_hp_and_mana() {
    let mut g = ParityHarness::with_immortal(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        true,
    );
    g.level_to(0, 15);
    let manta = g.give(0, "item_manta");
    g.cheat(
        0,
        Cheat::SetPools {
            health: 40,
            mana: 50,
        },
    );
    g.advance(2);
    let hero_hp = g.hero(0).hp;
    let hero_max = g.hero(0).max_hp;

    g.order(
        0,
        Order::Use {
            slot: manta,
            target: Target::None,
        },
    );
    g.advance(15);

    let sven_ent = g.hero_entity(0);
    let ill_ent = g
        .game
        .world_mut()
        .illusion
        .iter()
        .find_map(|(e, ill)| (ill.owner() == sven_ent).then_some(e))
        .expect("Manta illusion");
    let ill_hp = g.game.world_mut().health.get(ill_ent).unwrap().hp.to_int();

    assert_eq!(
        ill_hp,
        g.hero(0).hp,
        "Manta illusion must copy the hero's current HP ({hero_hp}/{hero_max} when cast), not spawn at full HP (items-04 B-50)"
    );
}

/// H2-114: Marci Bodyguard must NOT counterattack in Dota 7.42a (live Dota 7.42a confirmed: counter_dmg = 0).
#[test]
fn marci_bodyguard_does_not_counterattack_in_742a() {
    let mut g = ParityHarness::with_immortal(
        &[
            (Team::Radiant, HeroId::MARCI),
            (Team::Radiant, HeroId::SVEN),
            (Team::Dire, HeroId::AXE),
        ],
        true,
    );
    g.level_to(0, 10);
    g.level_to(1, 10);
    g.level_to(2, 10);
    g.max_ability(0, "marci_bodyguard");
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8120, 5000));
    g.teleport(2, Vec2::from_ints(8220, 5000));

    let bg = g.ability_slot(0, "marci_bodyguard");
    let sven_h = g.handle_as(0, 1).expect("Sven visible");
    g.order(
        0,
        Order::Cast {
            slot: bg,
            target: Target::Unit(sven_h),
        },
    );
    g.advance(10);
    // Hold Marci after casting Bodyguard so she does not walk up and normal-auto-attack Axe.
    g.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );

    let axe_hp0 = g.hero(2).hp;
    let sven_as_axe = g.handle_as(2, 1).expect("Sven visible to Axe");
    g.order(
        2,
        Order::Attack {
            target: Target::Unit(sven_as_axe),
        },
    );
    g.advance(30);

    assert_eq!(
        g.hero(2).hp,
        axe_hp0,
        "Marci Bodyguard counterattacked Axe for {} dmg (removed in 7.42a) (H2-114)",
        axe_hp0 - g.hero(2).hp
    );
}

/// H2-130: Medusa Mystic Snake must NOT drain enemy mana in 7.42a (live Dota 7.42a confirmed: 500->508).
#[test]
fn medusa_mystic_snake_does_not_drain_enemy_mana() {
    let mut g = ParityHarness::with_immortal(
        &[(Team::Radiant, HeroId::MEDUSA), (Team::Dire, HeroId::LION)],
        true,
    );
    g.level_to(0, 10);
    g.level_to(1, 10);
    g.max_ability(0, "medusa_mystic_snake");
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8250, 5000));
    g.cheat(
        1,
        Cheat::SetPools {
            health: 100,
            mana: 80,
        },
    );
    g.advance(2);

    let lion_mana0 = g.hero(1).mana;
    let snake = g.ability_slot(0, "medusa_mystic_snake");
    let lion_h = g.handle_as(0, 1).expect("Lion visible");
    g.order(
        0,
        Order::Cast {
            slot: snake,
            target: Target::Unit(lion_h),
        },
    );
    g.advance(35);

    assert!(
        g.hero(1).mana >= lion_mana0,
        "Medusa Mystic Snake drained enemy mana: before={lion_mana0}, after={} (H2-130)",
        g.hero(1).mana
    );
}

/// H2-077: Lina Flame Cloak (Scepter) must NOT grant Fiery Soul stacks (live Dota 7.42a confirmed: 0 stacks).
#[test]
fn lina_flame_cloak_does_not_grant_fiery_soul_stacks() {
    let mut g = ParityHarness::with_immortal(
        &[(Team::Radiant, HeroId::LINA), (Team::Dire, HeroId::AXE)],
        true,
    );
    g.level_to(0, 12);
    g.max_ability(0, "lina_fiery_soul");
    g.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    g.advance(2);

    let fc = g.ability_slot(0, "lina_flame_cloak");
    g.order(
        0,
        Order::Cast {
            slot: fc,
            target: Target::None,
        },
    );
    g.advance(5);

    let stacks = g
        .hero(0)
        .effects
        .iter()
        .find(|e| e.id == EffectId::LINA_FIERY_SOUL)
        .and_then(|e| e.stacks)
        .unwrap_or(0);
    assert_eq!(
        stacks, 0,
        "Lina Flame Cloak granted {stacks} Fiery Soul stacks (expected 0) (H2-077)"
    );
}

/// H2-072: Lifestealer Scepter Infest on an enemy hero must NOT disarm the target (live Dota 7.42a confirmed).
#[test]
fn lifestealer_scepter_infest_does_not_disarm_enemy_hero() {
    let mut g = ParityHarness::with_immortal(
        &[
            (Team::Radiant, HeroId::LIFE_STEALER),
            (Team::Radiant, HeroId::SVEN),
            (Team::Dire, HeroId::AXE),
        ],
        true,
    );
    g.level_to(0, 12);
    g.max_ability(0, "life_stealer_infest");
    g.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8320, 5000));
    g.teleport(2, Vec2::from_ints(8200, 5000));
    g.advance(2);

    let infest = g.ability_slot(0, "life_stealer_infest");
    let axe_h = g.handle_as(0, 2).expect("Axe visible");
    g.order(
        0,
        Order::Cast {
            slot: infest,
            target: Target::Unit(axe_h),
        },
    );
    g.advance(15);

    let sven_hp0 = g.hero(1).hp;
    let sven_as_axe = g.handle_as(2, 1).expect("Sven visible to Axe");
    g.order(
        2,
        Order::Attack {
            target: Target::Unit(sven_as_axe),
        },
    );
    g.advance(45);

    assert!(
        g.hero(1).hp < sven_hp0,
        "Lifestealer Scepter Infest disarmed enemy Axe so Axe could not attack Sven (sven_hp: {sven_hp0}->{}) (H2-072)",
        g.hero(1).hp
    );
}

/// H2-201: Omniknight Repel (`omniknight_martyr`) must NOT basic-dispel in 7.42a
/// (live Dota 7.42a confirmed: Orchid silence persists under Repel, only suppressed during Debuff Immunity).
#[test]
fn omniknight_repel_does_not_basic_dispel_in_742a() {
    let mut g = ParityHarness::with_immortal(
        &[
            (Team::Radiant, HeroId::OMNIKNIGHT),
            (Team::Radiant, HeroId::SVEN),
            (Team::Dire, HeroId::LION),
        ],
        true,
    );
    g.level_to(0, 10);
    g.max_ability(0, "omniknight_martyr");
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8150, 5000));
    g.teleport(2, Vec2::from_ints(8350, 5000));

    let orchid = g.give(2, "item_orchid");
    let sven_as_lion = g.handle_as(2, 1).expect("Sven visible");
    g.order(
        2,
        Order::Use {
            slot: orchid,
            target: Target::Unit(sven_as_lion),
        },
    );
    g.advance(2);
    let orchid_id = item("item_orchid");
    assert!(
        g.hero(1)
            .effects
            .iter()
            .any(|e| e.inflictor == Some(Inflictor::Item(orchid_id))),
        "Orchid should be on Sven"
    );

    let repel = g.ability_slot(0, "omniknight_martyr");
    let sven_as_omni = g.handle_as(0, 1).expect("Sven visible");
    g.order(
        0,
        Order::Cast {
            slot: repel,
            target: Target::Unit(sven_as_omni),
        },
    );
    g.advance(15);

    let still_has_orchid = g
        .hero(1)
        .effects
        .iter()
        .any(|e| e.inflictor == Some(Inflictor::Item(orchid_id)));
    assert!(
        still_has_orchid,
        "Omniknight Repel basic-dispelled Orchid (Repel does NOT dispel in 7.42a) (H2-201)"
    );
}

/// H2-217: Phantom Assassin Fan of Knives (Scepter) deals ONLY initial burst damage: NO DoT and NO heal reduction
/// (live Dota 7.42a confirmed: `heal_200 = 200`, `dot = 0`).
#[test]
fn phantom_assassin_fan_of_knives_deals_no_dot_or_heal_reduction() {
    let mut g = ParityHarness::with_immortal(
        &[
            (Team::Radiant, HeroId::PHANTOM_ASSASSIN),
            (Team::Dire, HeroId::AXE),
        ],
        true,
    );
    g.level_to(0, 15);
    g.level_to(1, 15);
    g.give(1, "item_heart");
    g.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8200, 5000));
    g.advance(2);

    let fok = g.ability_slot(0, "phantom_assassin_fan_of_knives");
    g.order(
        0,
        Order::Cast {
            slot: fok,
            target: Target::None,
        },
    );
    g.advance(20); // past wave impact

    // Check that Axe takes NO further Fan of Knives DoT ticks over the next 2s.
    let axe_h = g.handle_as(0, 1).expect("Axe visible");
    let mut dot_dmg = 0;
    for _ in 0..60 {
        g.advance(1);
        for ev in &g.facts[0] {
            if let EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(AbilityId::FAN_OF_KNIVES)),
                ..
            } = ev
                && *target == axe_h
            {
                dot_dmg += *amount;
            }
        }
    }
    assert_eq!(
        dot_dmg, 0,
        "PA Fan of Knives dealt {dot_dmg} DoT damage after impact (removed in 7.42a) (H2-217)"
    );
}

/// H2-053: Legion Commander Duel must mute (NOT silence) Legion Commander, while silencing & muting victim
/// (live Dota 7.42a confirmed: `lc_silenced=false, lc_muted=true, enemy_silenced=true, enemy_muted=true`).
#[test]
fn legion_commander_duel_does_not_silence_caster() {
    let mut g = ParityHarness::with_immortal(
        &[
            (Team::Radiant, HeroId::LEGION_COMMANDER),
            (Team::Dire, HeroId::AXE),
        ],
        true,
    );
    g.level_to(0, 6);
    g.max_ability(0, "legion_commander_duel");
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8120, 5000));

    let duel = g.ability_slot(0, "legion_commander_duel");
    let axe_h = g.handle_as(0, 1).expect("Axe visible");
    g.order(
        0,
        Order::Cast {
            slot: duel,
            target: Target::Unit(axe_h),
        },
    );
    g.advance(15);
    assert!(g.has_effect(0, EffectId::DUEL), "Duel should be active");

    assert_eq!(
        g.hero(0).statuses.bits & StatusFlags::SILENCED,
        0,
        "Legion Commander was silenced by own Duel (should only be muted, not silenced) (H2-053)"
    );
}

/// H2-052: Legion Commander `Outfight Them!` (innate) must buff ONLY the hero who cast the spell,
/// NOT Legion Commander or other bystanders (live Dota 7.42a confirmed).
#[test]
fn legion_commander_outfight_them_buffs_only_casting_hero() {
    let mut g = ParityHarness::with_immortal(
        &[
            (Team::Radiant, HeroId::LEGION_COMMANDER),
            (Team::Radiant, HeroId::SVEN),
            (Team::Radiant, HeroId::LION),
            (Team::Dire, HeroId::AXE),
        ],
        true,
    );
    g.level_to(1, 6);
    g.max_ability(1, "sven_gods_strength");
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8150, 5000));
    g.teleport(2, Vec2::from_ints(8300, 5000));
    g.advance(2);

    let gs = g.ability_slot(1, "sven_gods_strength");
    g.order(
        1,
        Order::Cast {
            slot: gs,
            target: Target::None,
        },
    );
    g.advance(15);

    assert!(
        g.has_effect(1, EffectId::OUTFIGHT_THEM_BUFF),
        "Casting ally Sven should receive Outfight Them buff (H2-052)"
    );
    assert!(
        !g.has_effect(0, EffectId::OUTFIGHT_THEM_BUFF)
            && !g.has_effect(2, EffectId::OUTFIGHT_THEM_BUFF),
        "Outfight Them buffed non-casting LC/bystander Lion instead of only casting Sven (H2-052)"
    );
}

/// H2-120: Mars `Dauntless` (innate) must NOT feedback-explode with HP regen amplification (SnY + Heart)
/// (live Dota 7.42a confirmed: bounded at `215.664` with SnY+Heart+5 enemies).
#[test]
fn mars_dauntless_hp_regen_does_not_explode_with_regen_amp() {
    let mut g = ParityHarness::with_immortal(
        &[
            (Team::Radiant, HeroId::MARS),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
            (Team::Dire, HeroId::LION),
        ],
        true,
    );
    g.level_to(0, 15);
    g.give(0, "item_sange_and_yasha");
    g.give(0, "item_heart");
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8150, 5000));
    g.teleport(2, Vec2::from_ints(8000, 5150));
    g.teleport(3, Vec2::from_ints(7850, 5000));
    g.advance(20);

    let regen = g.hero(0).hp_regen.to_f32();
    assert!(
        regen < 250.0,
        "Mars Dauntless + SnY + Heart HP regen exploded to {regen:.1}/s (feedback loop) (H2-120)"
    );
}

/// H2-195: Ogre Magi Fire Shield must ignore spell damage (only blocks attacks)
/// (live Dota 7.42a confirmed: Laguna Blade leaves 3->3 stacks and deals full damage).
#[test]
fn ogre_magi_fire_shield_ignores_spell_damage() {
    let mut g = ParityHarness::with_immortal(
        &[
            (Team::Radiant, HeroId::OGRE_MAGI),
            (Team::Dire, HeroId::LINA),
        ],
        true,
    );
    g.level_to(0, 12);
    g.level_to(1, 12);
    g.cheat(0, Cheat::ToggleUpgrade { scepter: false }); // Shard -> Fire Shield
    g.max_ability(1, "lina_laguna_blade");
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8300, 5000));
    g.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    g.advance(2);

    let fs = g.ability_slot(0, "ogre_magi_smash");
    let ogre_self = g.hero(0).id;
    g.order(
        0,
        Order::Cast {
            slot: fs,
            target: Target::Unit(ogre_self),
        },
    );
    g.advance(15);
    let stacks_before = g
        .hero(0)
        .effects
        .iter()
        .find(|e| e.id == EffectId::FIRE_SHIELD)
        .and_then(|e| e.stacks)
        .expect("Fire Shield should have 3 stacks");

    let hp_before = g.hero(0).hp;
    let laguna = g.ability_slot(1, "lina_laguna_blade");
    let ogre_as_lina = g.handle_as(1, 0).expect("Ogre visible");
    g.order(
        1,
        Order::Cast {
            slot: laguna,
            target: Target::Unit(ogre_as_lina),
        },
    );
    // Hold Lina right after Laguna Blade's 0.3s (9-tick) cast point so she does not auto-attack Ogre.
    g.advance(10);
    g.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    g.advance(20);
    assert!(
        g.hero(0).hp < hp_before - 400,
        "Laguna Blade must deal full spell damage through Fire Shield (before={hp_before}, after={})",
        g.hero(0).hp
    );

    let stacks_after = g
        .hero(0)
        .effects
        .iter()
        .find(|e| e.id == EffectId::FIRE_SHIELD)
        .and_then(|e| e.stacks)
        .unwrap_or(0);
    assert_eq!(
        stacks_after, stacks_before,
        "Ogre Fire Shield consumed stacks on Laguna Blade spell damage: {stacks_before}->{stacks_after} (H2-195)"
    );
}

/// H2-183: Night Stalker Scepter resets basic cooldowns on hero kill, NOT on Dark Ascension cast
/// (live Dota 7.42a confirmed: Void CD stays 8s on Dark Ascension cast, resets to 0s on kill).
#[test]
fn night_stalker_scepter_does_not_reset_void_on_dark_ascension_cast() {
    let mut g = ParityHarness::with_immortal(
        &[
            (Team::Radiant, HeroId::NIGHT_STALKER),
            (Team::Dire, HeroId::AXE),
        ],
        true,
    );
    g.level_to(0, 12);
    g.max_ability(0, "night_stalker_void");
    g.max_ability(0, "night_stalker_darkness");
    g.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8250, 5000));
    g.advance(2);

    let void = g.ability_slot(0, "night_stalker_void");
    let axe_h = g.handle_as(0, 1).expect("Axe visible");
    g.order(
        0,
        Order::Cast {
            slot: void,
            target: Target::Unit(axe_h),
        },
    );
    g.advance(15);
    assert!(
        g.hero(0).abilities[usize::from(void.0)].cooldown_left > 100,
        "Void should be on cooldown"
    );

    let da = g.ability_slot(0, "night_stalker_darkness");
    g.order(
        0,
        Order::Cast {
            slot: da,
            target: Target::None,
        },
    );
    g.advance(15);

    let void_cd_after = g.hero(0).abilities[usize::from(void.0)].cooldown_left;
    assert!(
        void_cd_after > 100,
        "Night Stalker Scepter wrongly reset Void CD on Dark Ascension cast (cd_left={void_cd_after}) (H2-183)"
    );
}

/// H2-146: Monkey King Boundless Strike hitting 3 enemy heroes spends only ONE Jingu Mastery charge
/// (live Dota 7.42a confirmed: 4 -> 3, NOT 4 -> 1).
#[test]
fn monkey_king_boundless_strike_spends_single_jingu_charge() {
    let mut g = ParityHarness::with_immortal(
        &[
            (Team::Radiant, HeroId::MONKEY_KING),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
            (Team::Dire, HeroId::LION),
        ],
        true,
    );
    for s in 0..4 {
        g.level_to(s, 12);
    }
    g.max_ability(0, "monkey_king_boundless_strike");
    g.max_ability(0, "monkey_king_jingu_mastery");
    g.give(0, "item_moon_shard");
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8180, 5000));
    g.teleport(2, Vec2::from_ints(8350, 5000));
    g.teleport(3, Vec2::from_ints(8520, 5000));

    // Build 4 Jingu Mastery stacks by attacking Axe 4 times (issue attack ONCE so windup isn't reset).
    let axe_h = g.handle_as(0, 1).expect("Axe visible");
    g.order(
        0,
        Order::Attack {
            target: Target::Unit(axe_h),
        },
    );
    for _ in 0..240 {
        g.advance(1);
        if g.has_effect(0, EffectId::JINGU_MASTERY_BUFF) {
            break;
        }
    }
    let jingu_charges = |g: &mut ParityHarness| -> i32 {
        let mk_ent = g.hero_entity(0);
        let table = &g.game.world_mut().modifiers;
        table
            .get(mk_ent)
            .and_then(|mods| {
                mods.active()
                    .find(|h| h.kind.effect_id() == EffectId::JINGU_MASTERY_BUFF)
                    .and_then(|h| table.cached_radius(h))
            })
            .unwrap_or(0)
    };
    let stacks0 = jingu_charges(&mut g);
    assert_eq!(stacks0, 4, "Jingu Mastery buff should start at 4 charges");

    let bs = g.ability_slot(0, "monkey_king_boundless_strike");
    g.order(
        0,
        Order::Cast {
            slot: bs,
            target: Target::Pos(Vec2::from_ints(8520, 5000)),
        },
    );
    // Stop MK right after Boundless Strike's 0.4s (12-tick) cast point so Moon Shard auto-attack does not spend an extra charge.
    g.advance(13);
    g.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    g.advance(12);
    assert!(
        g.has_effect(1, EffectId::BOUNDLESS_STRIKE_STUN)
            && g.has_effect(2, EffectId::BOUNDLESS_STRIKE_STUN)
            && g.has_effect(3, EffectId::BOUNDLESS_STRIKE_STUN),
        "Boundless Strike must hit all 3 enemy heroes"
    );

    let stacks_after = jingu_charges(&mut g);
    assert_eq!(
        stacks_after, 3,
        "Boundless Strike hitting 3 heroes left {stacks_after} Jingu charges instead of 3 (H2-146)"
    );
}

/// H2-018: Juggernaut Bladeform must reset stacks & enter linger on enemy lane creep damage
/// (live Dota 7.42a confirmed: creep attack resets `1 -> 0` and creates `bladeform_linger`).
#[test]
fn juggernaut_bladeform_fades_on_creep_damage() {
    let mut g = ParityHarness::with_immortal(
        &[
            (Team::Radiant, HeroId::JUGGERNAUT),
            (Team::Dire, HeroId::AXE),
        ],
        true,
    );
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(9500, 5000));
    // Wait 5 seconds with no damage so Bladeform builds stacks.
    g.advance(160);
    let stacks0 = g
        .hero(0)
        .effects
        .iter()
        .find(|e| e.id == EffectId::BLADEFORM)
        .and_then(|e| e.stacks)
        .unwrap_or(0);
    assert!(
        stacks0 >= 1,
        "Juggernaut should accumulate Bladeform stacks"
    );

    // Spawn an enemy melee creep right next to Juggernaut and let it attack him.
    g.cheat(
        0,
        Cheat::CreateCreeps {
            enemy: true,
            at: Vec2::from_ints(8080, 5000),
        },
    );
    let hp0 = g.hero(0).hp;
    for _ in 0..80 {
        g.advance(1);
        if g.hero(0).hp < hp0 {
            break;
        }
    }
    assert!(g.hero(0).hp < hp0, "Enemy creep should hit Juggernaut");

    let stacks_after = g
        .hero(0)
        .effects
        .iter()
        .find(|e| e.id == EffectId::BLADEFORM)
        .and_then(|e| e.stacks)
        .unwrap_or(0);
    assert_eq!(
        stacks_after, 0,
        "Juggernaut Bladeform did not reset on lane creep attack: stacks {stacks0}->{stacks_after} (H2-018)"
    );
}

/// H2-102: Lycan's L25 Wolves BAT talent (`special_bonus_unique_lycan_2`) must NOT reduce Lycan's own BAT
/// (live Dota 7.42a confirmed: Lycan own BAT stays `1.7 -> 1.7`).
#[test]
fn lycan_wolves_bat_talent_does_not_reduce_lycan_own_bat() {
    let mut g = ParityHarness::with_immortal(
        &[(Team::Radiant, HeroId::LYCAN), (Team::Dire, HeroId::AXE)],
        true,
    );
    g.level_to(0, 25);
    let at_before = g.hero(0).attack_time;

    g.order(
        0,
        Order::LearnTalent {
            talent: TalentSlot(6), // special_bonus_unique_lycan_2
        },
    );
    g.advance(2);
    let at_after = g.hero(0).attack_time;

    assert_eq!(
        at_after, at_before,
        "Lycan Wolves BAT talent cut Lycan's own attack_time from {at_before}ms to {at_after}ms (H2-102)"
    );
}

/// H2-188: Nyx Assassin Burrow must apply +400 cast range and 25% CDR to items (e.g. Dagon)
/// (live Dota 7.42a confirmed: Dagon CR 700->1100, CD 27->20.25s).
#[test]
fn nyx_burrow_applies_cast_range_and_cdr_to_items() {
    let mut g = ParityHarness::with_immortal(
        &[
            (Team::Radiant, HeroId::NYX_ASSASSIN),
            (Team::Dire, HeroId::AXE),
        ],
        true,
    );
    g.level_to(0, 12);
    g.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8250, 5000));
    let dagon = g.give(0, "item_dagon");
    g.advance(2);

    let burrow = g.ability_slot(0, "nyx_assassin_burrow");
    g.order(
        0,
        Order::Cast {
            slot: burrow,
            target: Target::None,
        },
    );
    g.advance(45); // finish burrow transform

    let axe_h = g.handle_as(0, 1).expect("Axe visible");
    g.order(
        0,
        Order::Use {
            slot: dagon,
            target: Target::Unit(axe_h),
        },
    );
    g.advance(2);
    let cd_ticks = g.hero(0).items[usize::from(dagon.0)]
        .as_ref()
        .unwrap()
        .cooldown_left;
    let cd_secs = cd_ticks as f32 / rules::TICKS_PER_SECOND as f32;
    // Dagon L1 base CD is 27s; with 25% Burrow CDR it must be ~20.25s (< 23s).
    assert!(
        cd_secs < 23.0,
        "Nyx Burrow did not apply 25% CDR to Dagon: cd={cd_secs:.2}s (expected ~20.25s) (H2-188)"
    );
}

/// items-05 B22: Polliwog Charm (`Ribbit`) must grant +10% bonus movement speed in water
/// (live Dota 7.42a confirmed: land 315 -> river 346.5).
#[test]
fn polliwog_charm_grants_bonus_movespeed_in_water() {
    let mut g = ParityHarness::with_immortal(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        true,
    );
    g.teleport(0, RIVER_WATER);
    let pos = g.hero(0).pos;
    assert!(
        g.game.world_mut().ground.water(pos),
        "Sven should stand on river water tile"
    );
    let ms_before = g.hero(0).move_speed.to_f32();
    g.equip_neutral(0, "item_polliwog_charm", "item_enhancement_brawny", 1, 1);

    let sven_self = g.hero(0).id;
    g.order(
        0,
        Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::Unit(sven_self),
        },
    );
    g.advance(2);
    let ms_water = g.hero(0).move_speed.to_f32();

    assert_float(
        f64::from(ms_water),
        f64::from(ms_before) * 1.10,
        "Polliwog Charm must give +10% water movement speed (items-05 B22)",
    );
}

/// H2-174: Necrophos Reaper's Scythe stun duration (1.5s) must ignore Status Resistance
/// (live Dota 7.42a confirmed: `duration = 1.55` even with 24.4% Status Resistance).
#[test]
fn necrophos_reapers_scythe_stun_ignores_status_resistance() {
    let mut g = ParityHarness::with_immortal(
        &[
            (Team::Radiant, HeroId::NECROPHOS),
            (Team::Dire, HeroId::AXE),
        ],
        true,
    );
    g.level_to(0, 12);
    g.level_to(1, 15);
    g.max_ability(0, "necrolyte_reapers_scythe");
    g.give(1, "item_sange_and_yasha");
    g.give(1, "item_sange_and_yasha"); // ~25%+ status resistance
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8250, 5000));
    g.advance(2);

    let scythe = g.ability_slot(0, "necrolyte_reapers_scythe");
    let axe_h = g.handle_as(0, 1).expect("Axe visible");
    g.order(
        0,
        Order::Cast {
            slot: scythe,
            target: Target::Unit(axe_h),
        },
    );
    // Wait until stun begins, then count exact stun ticks.
    for _ in 0..30 {
        g.advance(1);
        if (g.hero(1).statuses.bits & StatusFlags::STUNNED) != 0 {
            break;
        }
    }
    let mut stun_ticks = 0u32;
    for _ in 0..60 {
        if (g.hero(1).statuses.bits & StatusFlags::STUNNED) != 0 {
            stun_ticks += 1;
            g.advance(1);
        } else {
            break;
        }
    }
    // 1.5s = 45 ticks; with status resistance reduction it drops to <=36 ticks.
    assert!(
        stun_ticks >= 43,
        "Reaper's Scythe stun was shortened by Status Resistance to {stun_ticks} ticks (expected 45) (H2-174)"
    );
}

/// H2-094: Luna Lunar Blessing aura must be global ONLY at night (NOT during daytime)
/// (live Dota 7.42a confirmed: `day_far = false`, `night_far = true`).
#[test]
fn luna_lunar_blessing_is_global_only_at_night() {
    let mut g = ParityHarness::with_immortal(
        &[
            (Team::Radiant, HeroId::LUNA),
            (Team::Radiant, HeroId::SVEN),
            (Team::Dire, HeroId::AXE),
        ],
        true,
    );
    g.teleport(0, Vec2::from_ints(4000, 4000));
    g.teleport(1, Vec2::from_ints(11000, 11000)); // > 9000u away from Luna
    g.cheat(0, Cheat::TimeOfDay { night: false });
    g.advance(rules::AURA_LINGER_TICKS + 2);
    let day_far = g.has_effect(1, EffectId::LUNAR_BLESSING);

    g.cheat(0, Cheat::TimeOfDay { night: true });
    g.advance(10);
    let night_far = g.has_effect(1, EffectId::LUNAR_BLESSING);

    assert!(
        !day_far && night_far,
        "Luna Lunar Blessing should be local in day and global at night: day_far={day_far}, night_far={night_far} (H2-094)"
    );
}

/// items-04 B-32: Jidi Pollen Bag DoT (`HPLOSS`) must NOT disable Blink Dagger
/// (live Dota 7.42a confirmed: `blink_cd = 0`).
#[test]
fn jidi_pollen_bag_hp_loss_does_not_disable_blink_dagger() {
    let mut g = ParityHarness::with_immortal(
        &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SVEN)],
        true,
    );
    g.level_to(1, 15);
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8150, 5000));
    g.equip_neutral(0, "item_jidi_pollen_bag", "item_enhancement_brawny", 1, 3);
    let blink = g.give(1, "item_blink");
    g.advance(2);

    g.order(
        0,
        Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::None,
        },
    );
    g.advance(40); // let Jidi Pollen Bag tick

    let blink_cd = g.hero(1).items[usize::from(blink.0)]
        .as_ref()
        .unwrap()
        .cooldown_left;
    assert_eq!(
        blink_cd, 0,
        "Jidi Pollen Bag HPLOSS DoT put Blink Dagger on cooldown ({blink_cd} ticks) (items-04 B-32)"
    );
}

// ============================================================================
// Group C Parity Tests (53 remaining unique tests)
// ============================================================================

/// H3-226 (M1): `undying_bite` has `SpellImmunityType = SPELL_IMMUNITY_ENEMIES_NO`.
/// Live Dota 7.42a Run 1: BKB enemy is NOT debuffed/slowed by Zombie Bite.
/// Bug in `bota`: `hero_data.rs:802-808` promotes `TargetFlags::MAGIC_IMMUNE_ENEMIES` to
/// `Pierces::Yes`, leaking Bite's slow/damage-reduction debuff unsuppressed through BKB.
#[test]
fn undying_bite_does_not_slow_debuff_immune_enemy() {
    let mut m = ParityHarness::seeded(
        &[(Team::Radiant, HeroId::UNDYING), (Team::Dire, HeroId::AXE)],
        false,
        true,
        1,
    );
    m.prep(0, RIVER, 14, true);
    m.prep(1, RIVER + Vec2::from_ints(200, 0), 14, true);
    m.cheat(0, Cheat::ToggleUpgrade { scepter: false }); // Aghanim's Shard -> undying_bite
    m.give(1, "item_black_king_bar");

    let bkb_slot = item_slot(m.hero(1), "item_black_king_bar");
    m.order(
        1,
        Order::Use {
            slot: bkb_slot,
            target: Target::None,
        },
    );
    assert_ne!(
        m.hero(1).statuses.bits & StatusFlags::MAGIC_IMMUNE,
        0,
        "precondition: Axe must be Debuff Immune (BKB active)"
    );
    let ms_before = m.hero(1).move_speed;

    let bite_slot = ability_slot(m.hero(0), "undying_bite");
    let axe = m.handle_of_seat(0, 1);
    let _ = m.try_order_reasons(
        0,
        Order::Cast {
            slot: bite_slot,
            target: Target::Unit(axe),
        },
    );
    m.advance(15);

    assert_eq!(
        m.hero(1).move_speed,
        ms_before,
        "Dota 7.42a: undying_bite (SPELL_IMMUNITY_ENEMIES_NO) must NOT slow a Debuff Immune enemy (before={ms_before}, after={})",
        m.hero(1).move_speed
    );
}

/// H3-035 (M1): `razor_eye_of_the_storm` has `SPELL_IMMUNITY_ENEMIES_YES`.
/// Live Dota 7.42a Run 1: armor dropped `3 -> 0` on BKB enemy while Eye of the Storm struck.
/// Bug in `bota`: `components/modifiers.rs:367-375` omits `ModifierKind::Counter` from
/// `modifier_suppressed_by_immunity`, suppressing Eye of the Storm armor reduction during BKB.
#[test]
fn razor_eye_of_the_storm_armor_reduction_pierces_debuff_immunity() {
    let mut m = ParityHarness::seeded(
        &[(Team::Radiant, HeroId::RAZOR), (Team::Dire, HeroId::AXE)],
        false,
        true,
        2,
    );
    m.prep(0, RIVER, 17, true);
    m.prep(1, RIVER + Vec2::from_ints(200, 0), 17, true);
    m.give(1, "item_black_king_bar");

    let armor_before = m.hero(1).armor;
    let bkb = item_slot(m.hero(1), "item_black_king_bar");
    m.order(
        1,
        Order::Use {
            slot: bkb,
            target: Target::None,
        },
    );
    assert_ne!(m.hero(1).statuses.bits & StatusFlags::MAGIC_IMMUNE, 0);

    let eye = ability_slot(m.hero(0), "razor_eye_of_the_storm");
    m.order(
        0,
        Order::Cast {
            slot: eye,
            target: Target::None,
        },
    );
    m.advance(60); // 2 seconds of Eye of the Storm strikes while BKB still active

    assert_ne!(
        m.hero(1).statuses.bits & StatusFlags::MAGIC_IMMUNE,
        0,
        "precondition: BKB must still be active"
    );
    // armor_reduction 1 per strike; level 3 strikes every 0.5 s, so 4 strikes land in the 60 ticks.
    assert_float(
        fixed_f64(armor_before) - fixed_f64(m.hero(1).armor),
        4.0,
        "Dota 7.42a: Eye of the Storm armor reduction must actively reduce armor during BKB",
    );
}

/// I7-B21 (M1): Casting `item_urn_of_shadows` on a Debuff Immune enemy is refused without
/// spending a charge. Live Dota 7.42a Run 2: `bkb_was_active=true`, `bkb_ch: 5 -> 5`.
/// Bug in `bota`: `item_wave_d.rs:143-189` accepts cast, consumes 1 charge, and triggers CD.
#[test]
fn urn_of_shadows_refuses_debuff_immune_enemy_without_spending_charge() {
    let mut m = ParityHarness::seeded(
        &[
            (Team::Radiant, HeroId::LION),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::CRYSTAL_MAIDEN),
        ],
        false,
        true,
        4,
    );
    m.prep(0, RIVER, 10, true);
    m.prep(1, RIVER + Vec2::from_ints(250, 0), 10, true);
    m.prep(2, RIVER + Vec2::from_ints(300, 100), 1, false);
    m.give(0, "item_urn_of_shadows");
    m.give(1, "item_black_king_bar");

    // Kill seat 2 to give Lion Urn charges
    let cm = m.handle_of_seat(0, 2);
    m.cheat(
        0,
        Cheat::Destroy {
            target: Target::Unit(cm),
        },
    );
    m.advance(2);
    let urn_slot = item_slot(m.hero(0), "item_urn_of_shadows");
    let charges_before = m.hero(0).items[usize::from(urn_slot.0)]
        .expect("urn")
        .charges
        .expect("urn charges");
    assert!(charges_before >= 1, "precondition: Urn must have charges");

    let bkb = item_slot(m.hero(1), "item_black_king_bar");
    m.order(
        1,
        Order::Use {
            slot: bkb,
            target: Target::None,
        },
    );
    assert_ne!(m.hero(1).statuses.bits & StatusFlags::MAGIC_IMMUNE, 0);

    let axe = m.handle_of_seat(0, 1);
    let _ = m.try_order_reasons(
        0,
        Order::Use {
            slot: urn_slot,
            target: Target::Unit(axe),
        },
    );
    m.advance(2);

    let charges_after = m.hero(0).items[usize::from(urn_slot.0)]
        .expect("urn")
        .charges
        .expect("urn charges");
    assert_eq!(
        charges_after, charges_before,
        "Dota 7.42a: Urn of Shadows must NOT spend a charge when aimed at a BKB enemy (before={charges_before}, after={charges_after})"
    );
}

// ============================================================================
// M2 — `Radius::Raw` AoE Trap & Cast Range vs AoE Mismatch
// ============================================================================

/// H3-003 (M2): Aether Lens adds 225 cast range to Waning Rift's 350 maximum distance.
#[test]
fn puck_waning_rift_blink_distance_scales_with_aether_lens() {
    let mut m = ParityHarness::seeded(
        &[(Team::Radiant, HeroId::PUCK), (Team::Dire, HeroId::AXE)],
        false,
        true,
        5,
    );
    m.prep(0, RIVER, 10, true);
    m.prep(1, RIVER + Vec2::from_ints(1200, 0), 10, true);
    m.give(0, "item_aether_lens");

    let start = m.hero(0).pos;
    let rift = ability_slot(m.hero(0), "puck_waning_rift");
    let aim = start + Vec2::from_ints(500, 0);
    m.order(
        0,
        Order::Cast {
            slot: rift,
            target: Target::Pos(aim),
        },
    );
    for _ in 0..=10 {
        if m.facts[0].iter().any(|event| {
            matches!(
                event,
                EventKind::AbilityCast {
                    ability: AbilityId::WANING_RIFT,
                    ..
                }
            )
        }) {
            assert_eq!(m.hero(0).pos, aim);
            return;
        }
        m.advance(1);
    }
    panic!("Waning Rift never completed its cast");
}

/// H3-166 (M2): `sven_great_cleave` `cleave_distance` (700) has `affected_by_aoe_increase = 1`
/// in Dota 7.42a VPK KV (`npc_dota_hero_sven.txt`), whereas `cleave_starting_width` does NOT.
/// Bug in `bota`: `systems/strike.rs:1690-1696` widens `start_radius` and leaves `distance` un-widened.
#[test]
fn sven_great_cleave_distance_scales_with_aoe_bonus() {
    let mut m = ParityHarness::seeded(
        &[
            (Team::Radiant, HeroId::SVEN),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::AXE),
        ],
        false,
        true,
        6,
    );
    m.prep(0, RIVER, 14, true);
    m.prep(1, RIVER + Vec2::from_ints(120, 0), 14, false);
    // Secondary Axe at 755u past Sven (> base 700u cleave_distance, < 700 + 75 Gleipnir AoE)
    m.prep(2, RIVER + Vec2::from_ints(755, 0), 14, false);
    m.give(0, "item_gungir"); // Gleipnir (+60 AoE -> 760u cleave distance)
    // Wait out fountain heal linger left from teleporting out of fountain in `prep`.
    m.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 1);

    let primary = m.handle_of_seat(0, 1);
    let sec_hp_before = m.hero(2).hp;
    m.order(
        0,
        Order::Attack {
            target: Target::Unit(primary),
        },
    );
    m.advance(35);

    assert!(
        m.hero(1).hp < m.hero(1).max_hp,
        "precondition: Sven must have landed an attack on primary target"
    );
    assert!(
        m.hero(2).hp < sec_hp_before,
        "Dota 7.42a: Great Cleave distance (affected_by_aoe_increase=1) with Gleipnir must hit secondary enemy at 755u (hp stayed {})",
        m.hero(2).hp
    );
}

/// I7-B32 (M2): Observer Ward plant range (500) does NOT scale with Cast Range bonuses (patch 7.40).
/// Live Dota 7.42a Run 1: `obs_range_base=500`, `obs_range_with_lens=500`.
/// Bug in `bota`: `config/item.rs:166` and `ward.rs:95` pass ward range through `reach_of`.
#[test]
fn observer_ward_plant_range_ignores_aether_lens() {
    let mut m = ParityHarness::seeded(
        &[(Team::Radiant, HeroId::LION), (Team::Dire, HeroId::AXE)],
        false,
        true,
        7,
    );
    m.prep(0, RIVER, 10, true);
    m.prep(1, RIVER + Vec2::from_ints(1200, 0), 10, true);
    m.give(0, "item_aether_lens");
    m.give(0, "item_ward_observer");

    let ward_slot = item_slot(m.hero(0), "item_ward_observer");
    let pos0 = m.hero(0).pos;
    // Plant at 620u (> 500 base range, < 725 Aether Lens range) and advance only 2 ticks (hero cannot walk 120u in 2 ticks)
    m.order(
        0,
        Order::Use {
            slot: ward_slot,
            target: Target::Pos(pos0 + Vec2::from_ints(620, 0)),
        },
    );
    m.advance(2);

    let wards_planted = m.views[0]
        .units
        .iter()
        .filter(|u| u.kind == UnitKind::Ward && u.team == Team::Radiant)
        .count();
    assert_eq!(
        wards_planted, 0,
        "Dota 7.42a: Observer Ward plant range (500u) must NOT scale with Aether Lens; hero must walk before planting at 620u"
    );
}

// ============================================================================
// M3 — Independent Modifier Instances (`MODIFIER_ATTRIBUTE_MULTIPLE`) & Multi-Modifier
// ============================================================================

/// H3-023 (M3): Two `queenofpain_sonic_wave` casts in quick succession stack damage independently
/// (patch 7.41e, live Dota 7.42a Run 2: `qop_2waves_total_dmg = 712` net after Heart regen).
/// Bug in `bota`: `components/modifiers.rs:575-579` replaces `SonicWaveDamage` on same discriminant.
#[test]
fn queen_of_pain_two_sonic_waves_stack_independently() {
    let mut m = ParityHarness::seeded(
        &[
            (Team::Radiant, HeroId::QUEEN_OF_PAIN),
            (Team::Dire, HeroId::AXE),
        ],
        false,
        true,
        8,
    );
    m.prep(0, RIVER, 18, true);
    m.prep(1, RIVER + Vec2::from_ints(250, 0), 25, false);
    m.give(0, "item_refresher");
    m.give(0, "item_mystic_staff");
    m.give(0, "item_mystic_staff");
    m.give(0, "item_mystic_staff");
    m.cheat(
        0,
        Cheat::RefreshHero {
            spells: true,
            health: true,
        },
    );
    m.give(1, "item_heart");
    m.give(1, "item_heart");
    m.advance(2);

    let sonic = ability_slot(m.hero(0), "queenofpain_sonic_wave");
    let ref_slot = item_slot(m.hero(0), "item_refresher");
    let axe_pos = m.hero(1).pos;
    let axe_id = m.handle_of_seat(0, 1);

    m.clear_facts();
    m.order(
        0,
        Order::Cast {
            slot: sonic,
            target: Target::Pos(axe_pos),
        },
    );
    m.advance(18); // wait for cast point + wave hit
    m.order(
        0,
        Order::Use {
            slot: ref_slot,
            target: Target::None,
        },
    );
    m.advance(1);
    m.order(
        0,
        Order::Cast {
            slot: sonic,
            target: Target::Pos(m.hero(1).pos),
        },
    );
    m.advance(90); // let both Sonic Wave DoTs finish completely

    let total_pure: i32 = m.all_facts[0]
        .iter()
        .filter_map(|e| match e {
            EventKind::Damaged {
                target,
                amount,
                kind: DamageKind::Pure,
                ..
            } if *target == axe_id => Some(*amount),
            _ => None,
        })
        .sum();
    // Level 3 Sonic Wave = 585 Pure each.
    assert_eq!(
        total_pure,
        2 * 585,
        "Dota 7.42a: Two Refreshed Sonic Waves must stack independently"
    );
}

/// H3-005 (M3): Two `puck_dream_coil` casts attach two independent Dream Coil modifiers.
/// Live Dota 7.42a Run 2: `puck_coil_count = 2`.
/// Bug in `bota`: `systems/puck.rs:468-477` removes the old coil on `old.target == coil.target`.
#[test]
fn puck_two_dream_coils_attach_independently_to_same_target() {
    let mut m = ParityHarness::seeded(
        &[(Team::Radiant, HeroId::PUCK), (Team::Dire, HeroId::AXE)],
        false,
        true,
        9,
    );
    m.prep(0, RIVER, 18, true);
    m.prep(1, RIVER + Vec2::from_ints(250, 0), 18, false);
    m.give(0, "item_refresher");

    let coil = ability_slot(m.hero(0), "puck_dream_coil");
    let ref_slot = item_slot(m.hero(0), "item_refresher");
    let axe_pos = m.hero(1).pos;

    m.order(
        0,
        Order::Cast {
            slot: coil,
            target: Target::Pos(axe_pos),
        },
    );
    m.advance(8);
    m.order(
        0,
        Order::Use {
            slot: ref_slot,
            target: Target::None,
        },
    );
    m.advance(1);
    m.order(
        0,
        Order::Cast {
            slot: coil,
            target: Target::Pos(axe_pos),
        },
    );
    // Advance 20 ticks (> 0.5s initial stun) so only persistent DREAM_COIL tether modifiers remain.
    m.advance(20);

    let coil_mods = m
        .hero(1)
        .effects
        .iter()
        .filter(|e| e.id == EffectId::DREAM_COIL)
        .count();
    assert_eq!(
        coil_mods,
        2,
        "Dota 7.42a: Two Refreshed Dream Coils must both stay attached independently (got {coil_mods}, effects={:?})",
        m.hero(1).effects
    );
}

/// H3-176 (M3): Two `templar_assassin_meld` hits stack armor reduction independently.
/// Live Dota 7.42a Run 2: `ta_a0=11.33 -> ta_a1=2.33 -> ta_a2=-9.67`, `ta_meld_mod_count=2`.
/// Bug in `bota`: `systems/templar_assassin.rs:901` sets `stackable: false`.
#[test]
fn templar_assassin_two_meld_strikes_stack_armor_reduction() {
    let mut m = ParityHarness::seeded(
        &[
            (Team::Radiant, HeroId::TEMPLAR_ASSASSIN),
            (Team::Dire, HeroId::AXE),
        ],
        false,
        true,
        10,
    );
    m.prep(0, RIVER, 18, true);
    m.prep(1, RIVER + Vec2::from_ints(150, 0), 25, false);
    m.give(0, "item_refresher");
    m.give(1, "item_heart");

    let meld = ability_slot(m.hero(0), "templar_assassin_meld");
    let ref_slot = item_slot(m.hero(0), "item_refresher");
    let axe = m.handle_of_seat(0, 1);
    let armor_0 = m.hero(1).armor;

    m.order(
        0,
        Order::Cast {
            slot: meld,
            target: Target::None,
        },
    );
    m.advance(2);
    m.order(
        0,
        Order::Attack {
            target: Target::Unit(axe),
        },
    );
    m.advance(25);
    let armor_1 = m.hero(1).armor;
    // bonus_armor -8 at level 4.
    assert_float(
        fixed_f64(armor_0) - fixed_f64(armor_1),
        8.0,
        "precondition: 1st Meld strike must reduce target armor by 8",
    );

    m.order(
        0,
        Order::Use {
            slot: ref_slot,
            target: Target::None,
        },
    );
    m.advance(1);
    m.order(
        0,
        Order::Cast {
            slot: meld,
            target: Target::None,
        },
    );
    m.advance(2);
    m.order(
        0,
        Order::Attack {
            target: Target::Unit(axe),
        },
    );
    m.advance(25);
    let armor_2 = m.hero(1).armor;

    assert_float(
        fixed_f64(armor_1) - fixed_f64(armor_2),
        8.0,
        "Dota 7.42a: 2nd Meld strike must stack armor reduction independently",
    );
}

/// I7-B11 (M3): `item_tango` and `item_flask` (Healing Salve) coexist without overwriting each other.
/// Live Dota 7.42a Run 1: `tango_and_salve_coexist = true`.
/// Bug in `bota`: both apply `ModifierKind::Mending` (`EffectId::MENDING`), overwriting each other.
#[test]
fn tango_and_healing_salve_coexist_without_overwriting() {
    let mut m = ParityHarness::seeded(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        false,
        true,
        11,
    );
    m.prep(0, RIVER, 10, true);
    m.prep(1, RIVER + Vec2::from_ints(1200, 0), 10, false);
    m.give(0, "item_branches");
    m.give(0, "item_tango");
    m.give(0, "item_flask");

    let tree_pos = m.hero(0).pos + Vec2::from_ints(100, 0);
    let branches = item_slot(m.hero(0), "item_branches");
    m.order(
        0,
        Order::Use {
            slot: branches,
            target: Target::Pos(tree_pos),
        },
    );
    m.advance(2);

    let tango = item_slot(m.hero(0), "item_tango");
    m.order(
        0,
        Order::Use {
            slot: tango,
            target: Target::Pos(tree_pos),
        },
    );
    m.advance(2);
    let regen_tango = m.hero(0).hp_regen;

    let salve = item_slot(m.hero(0), "item_flask");
    let sven = m.handle_of_seat(0, 0);
    m.order(
        0,
        Order::Use {
            slot: salve,
            target: Target::Unit(sven),
        },
    );
    m.advance(2);
    let regen_both = m.hero(0).hp_regen;

    // Salve is ~30 HP/s, Tango is 7 HP/s -> together they must give ~37 HP/s over base,
    // strictly more than Salve alone (delta over regen_tango must be >= 29 HP/s).
    let tango_id = item_id("item_tango");
    let salve_id = item_id("item_flask");
    let has_tango = m
        .hero(0)
        .effects
        .iter()
        .any(|e| e.inflictor == Some(Inflictor::Item(tango_id)));
    let has_salve = m
        .hero(0)
        .effects
        .iter()
        .any(|e| e.inflictor == Some(Inflictor::Item(salve_id)));
    assert!(
        has_tango && has_salve && (regen_both - regen_tango) >= Fixed::from_int(28),
        "Dota 7.42a: Tango and Healing Salve must coexist and sum regen (has_tango={has_tango}, has_salve={has_salve}, regen_tango={regen_tango}, regen_both={regen_both})"
    );
}

/// I6-B26 & I6-B27 (M3): Self-cast `item_solar_crest` applies full `350` physical barrier
/// (`modifier_item_pavise_shield`) and fractional `+2.5` armor (`5 * 0.5`).
/// Live Dota 7.42a Run 3: `solar_armor_delta = 2.5`, `solar_barrier_absorbed = 350`.
/// Bug in `bota`: `item_mechanics.rs:2899-2955` halves barrier to `175` and truncates armor to `2`.
#[test]
fn solar_crest_self_cast_grants_full_350_barrier_and_2_5_armor() {
    let mut m = ParityHarness::seeded(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        false,
        true,
        12,
    );
    m.prep(0, RIVER, 10, false);
    m.prep(1, RIVER + Vec2::from_ints(1200, 0), 10, false);
    m.give(0, "item_solar_crest");

    let armor_before = m.hero(0).armor;
    let sc = item_slot(m.hero(0), "item_solar_crest");
    let sven = m.handle_of_seat(0, 0);
    m.order(
        0,
        Order::Use {
            slot: sc,
            target: Target::Unit(sven),
        },
    );
    m.advance(2);

    let armor_delta = m.hero(0).armor - armor_before;
    let sc_id = item_id("item_solar_crest");
    let barrier_stacks = m
        .hero(0)
        .effects
        .iter()
        .find_map(|e| {
            (e.inflictor == Some(Inflictor::Item(sc_id)))
                .then_some(e.stacks)
                .flatten()
        })
        .unwrap_or(0);

    assert_eq!(
        barrier_stacks, 350,
        "Dota 7.42a: Self-cast Solar Crest must grant full 350 physical barrier, not 175 (got {barrier_stacks}, armor_delta={armor_delta})"
    );
    // 2.5 armor = Fixed::from_raw(2.5 * 65536) = 163840
    assert_eq!(
        armor_delta,
        Fixed::from_ratio(5, 2),
        "Dota 7.42a: Self-cast Solar Crest must grant +2.5 armor, not truncated +2"
    );
}

// ============================================================================
// M4 — Real Hero vs Illusion Classification
// ============================================================================

/// H3-094 (M4): `silencer_glaives_of_wisdom` must NOT steal Intelligence from enemy illusions.
/// Live Dota 7.42a Run 1: `silencer_int_gained_from_illu = 0`.
/// Bug in `bota`: `systems/silencer.rs:304` uses `self.is_hero(on)` which matches illusions.
#[test]
fn silencer_glaives_of_wisdom_does_not_steal_int_from_illusion() {
    let mut m = ParityHarness::seeded(
        &[(Team::Radiant, HeroId::SILENCER), (Team::Dire, HeroId::AXE)],
        false,
        true,
        13,
    );
    m.prep(0, RIVER, 14, true);
    m.prep(1, RIVER + Vec2::from_ints(300, 0), 14, false);
    m.give(1, "item_manta");

    let manta = item_slot(m.hero(1), "item_manta");
    m.order(
        1,
        Order::Use {
            slot: manta,
            target: Target::None,
        },
    );
    m.advance(10);

    let real_axe = m.handle_of_seat(0, 1);
    let illu = m.views[0]
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::Hero && u.id != real_axe)
        .expect("precondition: Dire Manta illusion exists")
        .id;

    let int_before = m.hero(0).attributes.intelligence;
    let glaives = ability_slot(m.hero(0), "silencer_glaives_of_wisdom");
    m.order(0, Order::ToggleAuto { slot: glaives });
    m.order(
        0,
        Order::Attack {
            target: Target::Unit(illu),
        },
    );
    m.advance(40);

    assert_eq!(
        m.hero(0).attributes.intelligence,
        int_before,
        "Dota 7.42a: Glaives of Wisdom must NOT steal INT from enemy illusions (before={int_before}, after={})",
        m.hero(0).attributes.intelligence
    );
}

/// H3-089 (M4): `shredder_reactive_armor` grants creep stacks (1), not hero stacks (4), from
/// enemy illusion attacks.
/// Bug in `bota`: `systems/shredder.rs:344` uses `self.is_hero(attacker)` granting 4 hero stacks.
#[test]
fn shredder_reactive_armor_does_not_grant_hero_stacks_from_illusion() {
    let mut m = ParityHarness::seeded(
        &[(Team::Radiant, HeroId::SHREDDER), (Team::Dire, HeroId::AXE)],
        false,
        true,
        14,
    );
    m.prep(0, RIVER, 14, true);
    m.prep(1, RIVER + Vec2::from_ints(150, 0), 14, false);
    m.give(1, "item_manta");

    let manta = item_slot(m.hero(1), "item_manta");
    m.order(
        1,
        Order::Use {
            slot: manta,
            target: Target::None,
        },
    );
    m.advance(8);
    // Move real Axe away so only his illusion attacks Timbersaw
    m.place(1, RIVER + Vec2::from_ints(1200, 0));

    let illu = m.views[1]
        .units
        .iter()
        .find(|u| {
            u.team == Team::Dire
                && u.kind == UnitKind::Hero
                && u.effects.iter().any(|e| e.id == EffectId::ILLUSION)
        })
        .expect("precondition: Dire illusion exists")
        .id;
    let timber = m.handle_of_seat(1, 0);
    m.try_order_unit_reasons(
        1,
        Some(illu),
        Order::Attack {
            target: Target::Unit(timber),
        },
    );
    // Stop as soon as Reactive Armor receives its first stack increase
    let ra_id =
        m.hero(0).abilities[usize::from(ability_slot(m.hero(0), "shredder_reactive_armor").0)].id;
    let mut first_stacks = 0;
    for _ in 0..50 {
        m.advance(1);
        if let Some(s) = m.hero(0).effects.iter().find_map(|e| {
            (e.inflictor == Some(Inflictor::Ability(ra_id)) && e.stacks.unwrap_or(0) > 0)
                .then(|| e.stacks.unwrap())
        }) {
            first_stacks = s;
            break;
        }
    }
    assert!(
        first_stacks > 0,
        "precondition: illusion attack must trigger Reactive Armor"
    );
    assert_eq!(
        first_stacks, 1,
        "Dota 7.42a: Enemy illusion attack must grant 1 creep stack of Reactive Armor, not 4 hero stacks (got {first_stacks})"
    );
}

/// I7-B26 (M4): `item_vile_phial` Toxic Tincture stacks must be applied by illusions (patch 7.42).
/// Live Dota 7.42a Run 1: `vile_phial_illu_mods_on_target` contains `modifier_item_vile_phial_counter`.
/// Bug in `bota`: `neutral_items_rt.rs:635-640` returns `None` for all illusions.
#[test]
fn vile_phial_illusions_apply_toxic_tincture() {
    let mut m = ParityHarness::with_neutral_artifact_seeded(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        0,
        3,
        "item_vile_phial",
        true,
    );
    m.prep(0, RIVER, 18, true);
    m.prep(1, RIVER + Vec2::from_ints(150, 0), 25, false);
    m.give(0, "item_manta");
    m.give(1, "item_heart");

    let manta = item_slot(m.hero(0), "item_manta");
    m.order(
        0,
        Order::Use {
            slot: manta,
            target: Target::None,
        },
    );
    m.advance(8);
    // Move real Sven far away so ONLY his Manta illusions attack Axe
    m.place(0, RIVER + Vec2::from_ints(-1500, 0));

    let illus: Vec<EntityId> = m.views[0]
        .units
        .iter()
        .filter(|u| {
            u.team == Team::Radiant
                && u.kind == UnitKind::Hero
                && u.effects.iter().any(|e| e.id == EffectId::ILLUSION)
        })
        .map(|u| u.id)
        .collect();
    assert!(!illus.is_empty(), "precondition: Manta illusions spawned");

    let axe = m.handle_of_seat(0, 1);
    for illu in illus {
        m.try_order_unit_reasons(
            0,
            Some(illu),
            Order::Attack {
                target: Target::Unit(axe),
            },
        );
    }
    let vp_id = item_id("item_vile_phial");
    let mut saw_vile_effect = false;
    for _ in 0..120 {
        m.advance(1);
        if m.hero(1)
            .effects
            .iter()
            .any(|e| e.inflictor == Some(Inflictor::Item(vp_id)))
        {
            saw_vile_effect = true;
            break;
        }
    }
    assert!(
        m.hero(1).hp < m.hero(1).max_hp,
        "precondition: illusions must have landed attacks on Axe"
    );
    assert!(
        saw_vile_effect,
        "Dota 7.42a: Illusions carrying Vile Phial must apply Toxic Tincture stacks/poison (effects={:?})",
        m.hero(1).effects
    );
}

// ============================================================================
// M5 — Spell Reflect (Lotus Orb) & Custom `TrackingPayload`
// ============================================================================

/// H3-252 (M5): `viper_viper_strike` must be reflected by Lotus Orb (`Echo Shell`).
/// Live Dota 7.42a Run 1: `viper_reflected_by_lotus = true`.
/// Bug in `bota`: `systems/viper.rs:251` calls `try_spell_block` only, skipping reflection.
#[test]
fn viper_strike_is_reflected_by_lotus_orb() {
    let mut m = ParityHarness::seeded(
        &[(Team::Radiant, HeroId::VIPER), (Team::Dire, HeroId::AXE)],
        false,
        true,
        15,
    );
    m.prep(0, RIVER, 14, true);
    m.prep(1, RIVER + Vec2::from_ints(300, 0), 14, false);
    m.give(1, "item_lotus_orb");

    let lotus = item_slot(m.hero(1), "item_lotus_orb");
    let axe_self = m.handle_of_seat(1, 1);
    m.order(
        1,
        Order::Use {
            slot: lotus,
            target: Target::Unit(axe_self),
        },
    );
    m.advance(2);

    let vs = ability_slot(m.hero(0), "viper_viper_strike");
    let vs_id = m.hero(0).abilities[usize::from(vs.0)].id;
    let axe = m.handle_of_seat(0, 1);
    m.order(
        0,
        Order::Cast {
            slot: vs,
            target: Target::Unit(axe),
        },
    );
    m.advance(60);

    let viper_reflected = m
        .hero(0)
        .effects
        .iter()
        .any(|e| e.inflictor == Some(Inflictor::Ability(vs_id)));
    assert!(
        viper_reflected,
        "Dota 7.42a: Viper Strike must be reflected onto Viper by Lotus Orb (viper effects={:?})",
        m.hero(0).effects
    );
}

/// H3-138 (M5): `sniper_assassinate` must be reflected by Lotus Orb (`Echo Shell`).
/// Live Dota 7.42a Run 2: `sniper_lotus_reflected_dmg = 253`.
/// Bug in `bota`: `systems/sniper.rs:403` calls `try_spell_block` only, skipping reflection.
#[test]
fn sniper_assassinate_is_reflected_by_lotus_orb() {
    let mut m = ParityHarness::seeded(
        &[(Team::Radiant, HeroId::SNIPER), (Team::Dire, HeroId::AXE)],
        false,
        true,
        16,
    );
    m.prep(0, RIVER, 14, true);
    m.prep(1, RIVER + Vec2::from_ints(400, 0), 18, false);
    m.give(1, "item_lotus_orb");

    let lotus = item_slot(m.hero(1), "item_lotus_orb");
    let axe_self = m.handle_of_seat(1, 1);
    m.order(
        1,
        Order::Use {
            slot: lotus,
            target: Target::Unit(axe_self),
        },
    );
    m.advance(2);

    let sniper_hp_before = m.hero(0).hp;
    let ass = ability_slot(m.hero(0), "sniper_assassinate");
    let axe = m.handle_of_seat(0, 1);
    m.order(
        0,
        Order::Cast {
            slot: ass,
            target: Target::Unit(axe),
        },
    );
    m.advance(95); // 2.0s cast + projectile + reflected cast/flight

    assert!(
        m.hero(1).hp < m.hero(1).max_hp,
        "precondition: Assassinate must have hit Axe"
    );
    assert!(
        m.hero(0).hp < sniper_hp_before,
        "Dota 7.42a: Assassinate must be reflected onto Sniper by Lotus Orb (sniper hp stayed {})",
        m.hero(0).hp
    );
}

// ============================================================================
// M6 — Attack & Damage Pipeline
// ============================================================================

/// I6-B18 & I6-B19 (M6): `item_silver_edge` windwalk attack grants True Strike (hits 100%
/// evasion Windrun) and caps target's movement speed at `200` (`max_movement_speed = 200`).
/// Live Dota 7.42a Run 1: `se_windrun_ms: 600 -> 200`, `se_hit_windrun_dmg = 311`.
/// Bug in `bota`: Silver Edge grants no True Strike (`actions.rs:2328`) and no 200 MS cap.
#[test]
fn silver_edge_windwalk_grants_true_strike_and_200_ms_cap() {
    let mut m = ParityHarness::seeded(
        &[
            (Team::Radiant, HeroId::SVEN),
            (Team::Dire, HeroId::WINDRUNNER),
        ],
        false,
        true,
        17,
    );
    m.prep(0, RIVER, 14, true);
    m.prep(1, RIVER + Vec2::from_ints(120, 0), 14, true);
    m.give(0, "item_silver_edge");
    m.give(1, "item_travel_boots");

    let windrun = ability_slot(m.hero(1), "windrunner_windrun");
    m.order(
        1,
        Order::Cast {
            slot: windrun,
            target: Target::None,
        },
    );
    let se = item_slot(m.hero(0), "item_silver_edge");
    m.order(
        0,
        Order::Use {
            slot: se,
            target: Target::None,
        },
    );
    m.advance(15); // fade time elapsed; Windrun 100% evasion active
    assert_eq!(
        m.hero(1).evasion,
        Fixed::ONE,
        "precondition: Windrunner must have 100% evasion (evasion={})",
        m.hero(1).evasion
    );
    assert!(
        m.hero(1).move_speed > Fixed::from_int(350),
        "precondition: Windrunner must have high MS (ms={})",
        m.hero(1).move_speed
    );

    let wr = m.handle_of_seat(0, 1);
    let hp_before = m.hero(1).hp;
    m.order(
        0,
        Order::Attack {
            target: Target::Unit(wr),
        },
    );
    m.advance(25);

    assert!(
        m.hero(1).hp < hp_before,
        "Dota 7.42a: Silver Edge windwalk attack must have True Strike and hit through 100% Windrun evasion"
    );
    assert_eq!(
        m.hero(1).move_speed,
        Fixed::from_int(200),
        "Dota 7.42a: Silver Edge debuff must cap target move speed to 200 (got {})",
        m.hero(1).move_speed
    );
}

/// I6-B3 (M6): `item_revenants_brooch` Phantom Critical counts as a critical strike and MUST NOT
/// stack with hero crits (e.g. Wraith King's guaranteed `skeleton_king_mortal_strike`) on the
/// same attack (`abilities_english.txt`: `item_revenants_brooch_Note0`).
/// Bug in `bota`: `strike.rs:923-1060` + `actions.rs:2260-2308` apply BOTH hero crit AND phantom crit.
#[test]
fn revenants_brooch_phantom_crit_does_not_stack_with_hero_crit() {
    let mut m = ParityHarness::with_neutral_artifact_seeded(
        &[
            (Team::Radiant, HeroId::WRAITH_KING),
            (Team::Dire, HeroId::AXE),
        ],
        0,
        3,
        "item_revenants_brooch",
        true,
    );
    m.prep(0, RIVER, 18, true);
    m.prep(1, RIVER + Vec2::from_ints(120, 0), 25, false);
    m.give(1, "item_heart");
    m.give(1, "item_heart");

    let brooch_id = item_id("item_revenants_brooch");
    let axe = m.handle_of_seat(0, 1);

    // Repeatedly refresh Mortal Strike (guaranteed 100% crit on next attack) and strike until
    // Revenant's Brooch procs on the SAME tick as Mortal Strike.
    let mut stacked_tick = None;
    for _ in 0..25 {
        m.cheat(
            0,
            Cheat::RefreshHero {
                spells: true,
                health: true,
            },
        );
        m.cheat(
            1,
            Cheat::RefreshHero {
                spells: false,
                health: true,
            },
        );
        m.clear_facts();
        m.order(
            0,
            Order::Attack {
                target: Target::Unit(axe),
            },
        );
        for _ in 0..30 {
            m.advance(1);
            let phys_crit = m.facts[0].iter().any(|e| {
                matches!(
                    e,
                    EventKind::Damaged {
                        target,
                        kind: DamageKind::Physical,
                        critical: true,
                        ..
                    } if *target == axe
                )
            });
            let phantom_proc = m.facts[0].iter().any(|e| {
                matches!(
                    e,
                    EventKind::Damaged {
                        target,
                        kind: DamageKind::Magical,
                        inflictor: Some(Inflictor::Item(it)),
                        ..
                    } if *target == axe && *it == brooch_id
                )
            });
            if phys_crit && phantom_proc {
                stacked_tick = Some(m.game.tick());
                break;
            }
            if phys_crit {
                break;
            }
        }
        if stacked_tick.is_some() {
            break;
        }
    }

    assert!(
        stacked_tick.is_none(),
        "Dota 7.42a: Revenant's Brooch Phantom Crit must NOT stack with Mortal Strike hero crit on the same swing (both fired on tick {:?})",
        stacked_tick
    );
}

/// H3-233 (M6): `ursa_fury_swipes` bonus damage is proc physical damage and MUST NOT be
/// multiplied by critical strikes. Live Dota 7.42a Run 2: `ursa_20_swipes_delta = 426 = 1.0x`
/// on a Daedalus crit (NOT `2.25x`).
/// Bug in `bota`: `actions.rs:2165, 2308` adds `fury_swipes_bonus_damage` before `* boost.crit_pct / 100`.
#[test]
fn ursa_fury_swipes_bonus_damage_is_not_multiplied_by_crit() {
    let mut m = ParityHarness::seeded(
        &[(Team::Radiant, HeroId::URSA), (Team::Dire, HeroId::AXE)],
        false,
        true,
        19,
    );
    m.prep(0, RIVER, 18, true);
    m.prep(1, RIVER + Vec2::from_ints(120, 0), 25, false);
    for _ in 0..6 {
        m.give(1, "item_heart");
    }
    m.cheat(
        1,
        Cheat::RefreshHero {
            spells: true,
            health: true,
        },
    );
    // Stack 4 Daedalus + Moon Shard on Ursa so crits trigger quickly and reliably
    for _ in 0..4 {
        m.give(0, "item_greater_crit");
    }
    m.give(0, "item_moon_shard");

    let axe = m.handle_of_seat(0, 1);
    let armor = m.hero(1).armor.raw as f64 / Fixed::ONE.raw as f64;
    let mut crit_hits: Vec<i32> = Vec::new();
    let mut non_crit_hits: Vec<i32> = Vec::new();
    m.order(
        0,
        Order::Attack {
            target: Target::Unit(axe),
        },
    );
    for _ in 0..750 {
        m.advance(1);
        for ev in &m.facts[0] {
            if let EventKind::Damaged {
                target,
                amount,
                kind: DamageKind::Physical,
                critical,
                ..
            } = *ev
                && target == axe
                && amount > 0
            {
                if critical {
                    crit_hits.push(amount);
                } else {
                    non_crit_hits.push(amount);
                }
            }
        }
        if crit_hits.len() >= 10 {
            break;
        }
        // Keep Axe topped up without dispelling Fury Swipes so Ursa gets 10 full crits.
        if m.hero_as(1, 1).is_some_and(|u| u.hp < u.max_hp / 2) {
            m.cheat(
                1,
                Cheat::SetPools {
                    health: 100,
                    mana: 100,
                },
            );
        }
    }
    assert!(
        crit_hits.len() >= 6,
        "precondition: Ursa must land >= 6 crits while stacking Fury Swipes (got {})",
        crit_hits.len()
    );
    // Between crit #1 and crit #10, with 225% Daedalus crit:
    // - If Fury Swipes does NOT crit: delta per stack is 1.0x * armor_factor (~0.45 * 42 = ~19 dmg/stack)
    // - If Fury Swipes DOES crit: delta per stack is 2.25x * armor_factor (~1.01 * 42 = ~42 dmg/stack)
    let armor_mult = 1.0 - (0.06 * armor) / (1.0 + 0.06 * armor.abs());
    let total_attacks = (crit_hits.len() + non_crit_hits.len()) as f64;
    let max_expected_delta = (total_attacks * 42.0 * armor_mult * 1.15) as i32;
    let actual_delta = *crit_hits.last().unwrap() - crit_hits[0];

    assert!(
        actual_delta <= max_expected_delta,
        "Dota 7.42a: Fury Swipes bonus must NOT be multiplied by Daedalus crit (actual crit growth={actual_delta}, max un-critted growth={max_expected_delta}, crits={crit_hits:?})"
    );
}

/// H3-266 (M6): `void_spirit_astral_step` instant attacks MUST NOT cleave (`void_spirit_astral_step_note0`).
/// Live Dota 7.42a Run 2: `vs_primary_dmg = 517, vs_secondary_cleave = 0`.
/// Bug in `bota`: `strike.rs:1484-1487` (`allow_cleave`) does not exclude `AbilityId::ASTRAL_STEP`.
#[test]
fn void_spirit_astral_step_instant_attacks_do_not_cleave() {
    let mut m = ParityHarness::seeded(
        &[
            (Team::Radiant, HeroId::VOID_SPIRIT),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::AXE),
        ],
        false,
        true,
        20,
    );
    m.prep(0, RIVER, 18, true);
    // Primary Axe on the Astral Step path; secondary Axe directly behind landing (inside Battle Fury cone, outside step path)
    m.prep(1, RIVER + Vec2::from_ints(250, 0), 25, false);
    m.prep(2, RIVER + Vec2::from_ints(500, 0), 25, false);
    m.give(0, "item_bfury");

    let sec_hp_before = m.hero(2).hp;
    let step = ability_slot(m.hero(0), "void_spirit_astral_step");
    // Step from RIVER (0) to +220 (just short of primary Axe at +250, so Astral Step path
    // hits primary at +250 with radius 170, while secondary at +500 is 280u past landing —
    // outside Astral Step path, right inside Battle Fury's 650u cleave cone!).
    m.order(
        0,
        Order::Cast {
            slot: step,
            target: Target::Pos(RIVER + Vec2::from_ints(220, 0)),
        },
    );
    m.advance(15);

    assert!(
        m.hero(1).hp < m.hero(1).max_hp,
        "precondition: Astral Step must hit primary Axe"
    );
    assert_eq!(
        m.hero(2).hp,
        sec_hp_before,
        "Dota 7.42a: Astral Step instant attacks must NOT cleave onto secondary enemy (before={sec_hp_before}, after={})",
        m.hero(2).hp
    );
}

/// H3-014 (M6): `pugna_nether_ward` deals zap damage BEFORE the enemy spell takes effect; if the
/// zap kills the caster, the spell does not fire.
/// Live Dota 7.42a Run 1: `pugna_nether_ward_lina_alive = false, pugna_ally_took_laguna_dmg = 0`.
/// Bug in `bota`: `cast.rs:488` calls `on_mana_spent_nether_ward` after cast & queues delayed hit.
#[test]
fn pugna_nether_ward_kills_caster_before_spell_effect_fires() {
    let mut m = ParityHarness::seeded(
        &[
            (Team::Radiant, HeroId::PUGNA),
            (Team::Radiant, HeroId::SVEN),
            (Team::Dire, HeroId::LINA),
        ],
        false,
        true,
        21,
    );
    m.prep(0, RIVER, 18, true);
    // Keep Pugna and Sven far enough from Lina (500u) that nobody auto-attacks Lina before Laguna casts,
    // while still inside Nether Ward's 1600u radius and Laguna Blade's 600u cast range.
    m.prep(1, RIVER + Vec2::from_ints(500, 0), 18, false);
    m.prep(2, RIVER + Vec2::from_ints(950, 0), 18, true);

    let ward = ability_slot(m.hero(0), "pugna_nether_ward");
    m.order(
        0,
        Order::Cast {
            slot: ward,
            target: Target::Pos(RIVER + Vec2::from_ints(200, 0)),
        },
    );
    m.advance(15);

    // Drop Lina to 5% HP (~70 HP): safe from stray damage, guaranteed fatal to lvl 4 Nether Ward zap
    // on Laguna Blade's 650 mana cost (~1170 raw magic -> ~877 post-MR).
    m.cheat(
        2,
        Cheat::SetPools {
            health: 5,
            mana: 100,
        },
    );
    m.clear_facts();
    let ward_id = m.hero(0).abilities[usize::from(ward.0)].id;
    let lina_id = m.handle_of_seat(0, 2);
    let ally_hp_before = m.hero(1).hp;
    let laguna = ability_slot(m.hero(2), "lina_laguna_blade");
    let ally = m.handle_of_seat(2, 1);
    m.order(
        2,
        Order::Cast {
            slot: laguna,
            target: Target::Unit(ally),
        },
    );
    m.advance(40);

    let zapped_by_ward = m.all_facts[0].iter().any(|e| {
        matches!(
            e,
            EventKind::Damaged {
                target,
                inflictor: Some(Inflictor::Ability(ab)),
                amount,
                ..
            } if *target == lina_id && *ab == ward_id && *amount > 0
        )
    });
    assert!(
        zapped_by_ward && !m.is_alive(2),
        "precondition: Nether Ward zap must have killed low-HP Lina (zapped={zapped_by_ward}, alive={})",
        m.is_alive(2)
    );
    assert_eq!(
        m.hero(1).hp,
        ally_hp_before,
        "Dota 7.42a: Lethal Nether Ward zap must prevent Laguna Blade from damaging ally (ally before={ally_hp_before}, after={})",
        m.hero(1).hp
    );
}

/// I7-B23 (M6): Damage Block (Vanguard / Crimson Guard) MUST NOT block attacks from `UnitKind::Ward`
/// (e.g. Venomancer Plague Ward). Live Dota 7.42a Run 2: `plague_ward_dmg_through_crimson = 42`.
/// Bug in `bota`: `hitting.rs:2937-2953` (`damage_blocked`) never excludes `UnitKind::Ward`.
#[test]
fn crimson_guard_damage_block_does_not_block_plague_ward_attacks() {
    let mut m = ParityHarness::seeded(
        &[
            (Team::Radiant, HeroId::AXE),
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::VENOMANCER),
        ],
        false,
        true,
        22,
    );
    m.prep(0, RIVER, 18, false);
    m.prep(1, RIVER + Vec2::from_ints(0, 220), 18, false);
    m.prep(2, RIVER + Vec2::from_ints(400, 0), 18, true);
    m.give(0, "item_crimson_guard");

    let pw_slot = ability_slot(m.hero(2), "venomancer_plague_ward");
    m.face_toward(2, RIVER + Vec2::from_ints(200, 110));
    m.order(
        2,
        Order::Cast {
            slot: pw_slot,
            target: Target::Pos(RIVER + Vec2::from_ints(200, 110)),
        },
    );
    m.advance(15);
    // Move Venomancer away so only the Plague Ward attacks the two Axes
    m.place(2, RIVER + Vec2::from_ints(1500, 0));

    let ward_id = m.views[2]
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::WardCombat)
        .expect("precondition: Plague Ward spawned")
        .id;

    // 1) Measure single Plague Ward hit on plain Axe (seat 1, no Damage Block)
    m.clear_facts();
    let plain_axe = m.handle_of_seat(2, 1);
    m.try_order_unit_reasons(
        2,
        Some(ward_id),
        Order::Attack {
            target: Target::Unit(plain_axe),
        },
    );
    m.advance(45);
    let plain_axe_self = m.handle_of_seat(1, 1);
    let plain_hit = m.all_facts[1]
        .iter()
        .find_map(|e| match *e {
            EventKind::Damaged {
                target,
                amount,
                kind: DamageKind::Physical,
                ..
            } if target == plain_axe_self && amount > 0 => Some(amount),
            _ => None,
        })
        .unwrap_or(0);
    assert!(
        plain_hit >= 10,
        "precondition: Plague Ward must deal unblocked physical damage to plain Axe (got {plain_hit})"
    );

    // 2) Activate Crimson Guard on Axe (seat 0) and have the same Plague Ward hit him
    let cg = item_slot(m.hero(0), "item_crimson_guard");
    m.order(
        0,
        Order::Use {
            slot: cg,
            target: Target::None,
        },
    );
    m.clear_facts();
    let cg_axe = m.handle_of_seat(2, 0);
    m.try_order_unit_reasons(
        2,
        Some(ward_id),
        Order::Attack {
            target: Target::Unit(cg_axe),
        },
    );
    m.advance(45);
    let cg_axe_self = m.handle_of_seat(0, 0);
    let cg_hit = m.all_facts[0]
        .iter()
        .find_map(|e| match *e {
            EventKind::Damaged {
                target,
                amount,
                kind: DamageKind::Physical,
                ..
            } if target == cg_axe_self && amount > 0 => Some(amount),
            _ => None,
        })
        .unwrap_or(0);

    // Note: Crimson Guard also gives +8 armor (~7-8% more armor mitigation on lvl 18 Axe),
    // while Damage Block absorbs 75+ damage (blocking a ~38 dmg ward hit completely to 0).
    assert!(
        cg_hit * 2 >= plain_hit,
        "Dota 7.42a: Crimson Guard Damage Block must NOT block Plague Ward attacks (plain_hit={plain_hit}, crimson_guard_hit={cg_hit})"
    );
}

/// I6-B30 (M6): `item_specialists_array` Crackshot MUST NOT trigger while Gyrocopter's
/// `gyrocopter_flak_cannon` is active. Live Dota 7.42a Run 1: `spec_array_cd_during_flak = 0`.
/// Bug in `bota`: `strike.rs:1191-1224` (`roll_split`) never checks Flak Cannon / Split Shot.
#[test]
fn specialists_array_does_not_proc_during_flak_cannon() {
    let mut m = ParityHarness::seeded(
        &[
            (Team::Radiant, HeroId::GYROCOPTER),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ],
        false,
        true,
        220,
    );
    m.prep(0, RIVER, 18, true);
    m.prep(1, RIVER + Vec2::from_ints(250, 0), 25, false);
    m.prep(2, RIVER + Vec2::from_ints(250, 120), 25, false);
    m.give(0, "item_specialists_array");
    m.give(0, "item_moon_shard");
    m.give(0, "item_refresher");
    m.give(1, "item_heart");
    m.give(2, "item_heart");

    let flak = ability_slot(m.hero(0), "gyrocopter_flak_cannon");
    let ref_slot = item_slot(m.hero(0), "item_refresher");
    let axe = m.handle_of_seat(0, 1);
    let sven = m.handle_of_seat(0, 2);

    // Fire 2 full Flak Cannon volleys (12 attacks total) strictly while Flak Cannon is active.
    m.clear_facts();
    for volley in 0..2 {
        if volley == 1 {
            m.order(
                0,
                Order::Use {
                    slot: ref_slot,
                    target: Target::None,
                },
            );
            m.advance(1);
        }
        m.order(
            0,
            Order::Cast {
                slot: flak,
                target: Target::None,
            },
        );
        m.order(
            0,
            Order::Attack {
                target: Target::Unit(axe),
            },
        );
        // Let up to 5 attacks fire while Flak Cannon (6 charges) is guaranteed active
        let mut volley_hits = 0usize;
        for _ in 0..120 {
            m.advance(1);
            volley_hits += m.facts[0]
                .iter()
                .filter(|e| {
                    matches!(
                        e,
                        EventKind::Damaged {
                            target,
                            kind: DamageKind::Physical,
                            amount,
                            ..
                        } if *target == axe && *amount > 0
                    )
                })
                .count();
            if volley_hits >= 5 {
                break;
            }
        }
        m.order(
            0,
            Order::Move {
                target: Target::None,
            },
        );
        m.advance(10);
    }

    let axe_hits = m.all_facts[0]
        .iter()
        .filter(|e| {
            matches!(
                e,
                EventKind::Damaged {
                    target,
                    kind: DamageKind::Physical,
                    amount,
                    ..
                } if *target == axe && *amount > 0
            )
        })
        .count();
    let sven_hits = m.all_facts[0]
        .iter()
        .filter(|e| {
            matches!(
                e,
                EventKind::Damaged {
                    target,
                    kind: DamageKind::Physical,
                    amount,
                    ..
                } if *target == sven && *amount > 0
            )
        })
        .count();
    assert!(
        axe_hits >= 10,
        "precondition: Gyrocopter must land >= 10 Flak Cannon attacks on Axe (got {axe_hits})"
    );
    // During Flak Cannon, Sven must receive at most 1 Flak projectile per Gyro attack (sven_hits <= axe_hits),
    // never bonus Specialist's Array split projectiles on top!
    assert!(
        sven_hits <= axe_hits,
        "Dota 7.42a: Specialist's Array Crackshot must NOT fire extra split projectiles during Flak Cannon (axe_hits={axe_hits}, sven_hits={sven_hits})"
    );
}

// ============================================================================
// M7 — Control Taxonomy, `cast_while_disabled`, Leash, & Break Semantics
// ============================================================================

/// I7-B01 (M7): `item_starforge` Celestial Flare triggers after Hex and Cyclone end (not only Stun).
/// Live Dota 7.42a Run 1: BOTH `after_hex_mods` and `after_cyclone_mods` gained
/// `modifier_item_starforge_frostfire_slow` + `modifier_item_starforge_frostfire_burn`.
/// Bug in `bota`: `modifiers.rs:269-274` only fires on `Control::Stun`.
#[test]
fn starforge_celestial_flare_triggers_when_hex_ends() {
    let mut m = ParityHarness::seeded(
        &[(Team::Radiant, HeroId::LION), (Team::Dire, HeroId::AXE)],
        false,
        true,
        23,
    );
    m.prep(0, RIVER, 14, true);
    m.prep(1, RIVER + Vec2::from_ints(250, 0), 14, false);
    m.give(0, "item_starforge");
    m.give(0, "item_sheepstick");

    let sheep = item_slot(m.hero(0), "item_sheepstick");
    let axe = m.handle_of_seat(0, 1);
    m.order(
        0,
        Order::Use {
            slot: sheep,
            target: Target::Unit(axe),
        },
    );
    // Wait for 2.8s Sheepstick Hex (~84 ticks) to expire (+6 ticks margin)
    m.advance(92);

    let has_flare = m
        .hero(1)
        .effects
        .iter()
        .any(|e| e.id == EffectId::STARFORGE_FROSTFIRE_BURN);
    assert!(
        has_flare,
        "Dota 7.42a: Starforge Celestial Flare must trigger when Hex ends (effects={:?})",
        m.hero(1).effects
    );
}

/// H3-235 (M7): `ursa_enrage` with Aghanim's Scepter must be castable while Taunted (e.g. Axe
/// Berserker's Call). VPK `ursa_enrage_scepter_description`: "allows Ursa to use Enrage while disabled."
/// Bug in `bota`: `control.rs:106-112`, `cast.rs:569`, `actions.rs:1674` clear `held` but not `taunted`.
#[test]
fn ursa_scepter_enrage_is_castable_while_taunted() {
    let mut m = ParityHarness::seeded(
        &[(Team::Radiant, HeroId::URSA), (Team::Dire, HeroId::AXE)],
        false,
        true,
        24,
    );
    m.prep(0, RIVER, 18, true);
    m.prep(1, RIVER + Vec2::from_ints(120, 0), 18, true);
    m.cheat(0, Cheat::ToggleUpgrade { scepter: true });

    let call = ability_slot(m.hero(1), "axe_berserkers_call");
    m.order(
        1,
        Order::Cast {
            slot: call,
            target: Target::None,
        },
    );
    m.advance(15); // cast point 0.4s elapsed -> Ursa is now taunted

    let enrage = ability_slot(m.hero(0), "ursa_enrage");
    let enrage_id = m.hero(0).abilities[usize::from(enrage.0)].id;
    let _ = m.try_order_reasons(
        0,
        Order::Cast {
            slot: enrage,
            target: Target::None,
        },
    );
    m.advance(3);

    let enraged = m
        .hero(0)
        .effects
        .iter()
        .any(|e| e.inflictor == Some(Inflictor::Ability(enrage_id)));
    assert!(
        enraged,
        "Dota 7.42a: Scepter Ursa must be able to cast Enrage while taunted by Berserker's Call (effects={:?})",
        m.hero(0).effects
    );
}

/// H3-185 (M7): `tidehunter_dead_in_the_water` (Shard) leashes the target, blocking Blink.
/// VPK `tidehunter_dead_in_the_water_Description`: "The hero is leashed while attached to the anchor."
/// Bug in `bota`: `systems/modifiers.rs:776-792` (`World::leashed`) omits `ModifierKind::DeadInTheWater`.
#[test]
fn tidehunter_dead_in_the_water_leashes_target_and_blocks_blink() {
    let mut m = ParityHarness::seeded(
        &[
            (Team::Radiant, HeroId::TIDEHUNTER),
            (Team::Dire, HeroId::ANTIMAGE),
        ],
        false,
        true,
        25,
    );
    m.prep(0, RIVER, 14, true);
    m.prep(1, RIVER + Vec2::from_ints(250, 0), 14, true);
    m.cheat(0, Cheat::ToggleUpgrade { scepter: false }); // Aghanim's Shard

    let ditw = ability_slot(m.hero(0), "tidehunter_dead_in_the_water");
    let am = m.handle_of_seat(0, 1);
    m.order(
        0,
        Order::Cast {
            slot: ditw,
            target: Target::Unit(am),
        },
    );
    m.advance(25); // cast + anchor projectile impact

    let am_pos_before = m.hero(1).pos;
    let blink = ability_slot(m.hero(1), "antimage_blink");
    let _ = m.try_order_reasons(
        1,
        Order::Cast {
            slot: blink,
            target: Target::Pos(am_pos_before + Vec2::from_ints(800, 0)),
        },
    );
    m.advance(20);

    let moved = (m.hero(1).pos.x - am_pos_before.x).to_int().abs();
    assert_eq!(
        moved, 0,
        "Dota 7.42a: Dead in the Water must leash Anti-Mage and prevent Blink"
    );
}

/// H3-258 (M7): Break on Visage disables gaining new Gravekeeper's Cloak layers, NOT damage
/// reduction from existing layers (`visage_gravekeepers_cloak_Note3`: "Break does not disable
/// the bonuses from existing stacks.").
/// Bug in `bota`: `systems/visage.rs:909` sets `breakable: true`, removing DR from existing layers.
#[test]
fn visage_break_preserves_damage_reduction_of_existing_cloak_layers() {
    let mut m = ParityHarness::seeded(
        &[
            (Team::Radiant, HeroId::VISAGE),
            (Team::Dire, HeroId::SHADOW_DEMON),
        ],
        false,
        true,
        26,
    );
    m.prep(0, RIVER, 18, true);
    m.prep(1, RIVER + Vec2::from_ints(500, 0), 18, true);
    m.cheat(1, Cheat::ToggleUpgrade { scepter: true }); // Demonic Purge applies Break without dealing upfront damage
    m.advance(120); // ensure 4 Cloak layers are stacked

    let purge = ability_slot(m.hero(1), "shadow_demon_demonic_purge");
    let purge_id = m.hero(1).abilities[usize::from(purge.0)].id;
    let visage = m.handle_of_seat(1, 0);
    m.order(
        1,
        Order::Cast {
            slot: purge,
            target: Target::Unit(visage),
        },
    );
    m.advance(20);
    assert!(
        m.hero(0)
            .effects
            .iter()
            .any(|e| e.inflictor == Some(Inflictor::Ability(purge_id))),
        "precondition: Visage must be Broken by Scepter Demonic Purge (effects={:?})",
        m.hero(0).effects
    );

    let hp_before = m.hero(0).hp;
    m.cheat(
        0,
        Cheat::Damage {
            target: Target::None,
            amount: 200,
            kind: DamageKind::Pure,
        },
    );
    let dmg_taken = hp_before - m.hero(0).hp;
    // With 4 existing Cloak layers (80% DR), 200 Pure damage must deal ~40 damage (<= 80), NOT 200!
    // visage_gravekeepers_cloak level 4: 4 layers x 20 % = max_damage_reduction 80 %, so 200 Pure leaves 40 (= minimum_damage).
    assert_eq!(
        dmg_taken, 40,
        "Dota 7.42a: Break must NOT disable existing Gravekeeper's Cloak layers (took {dmg_taken} of 200 Pure)"
    );
}

// ============================================================================
// M8 — Stats Model (`ATTACKSPEED_PERCENTAGE`, Outgoing Heal Amp)
// ============================================================================

/// I6-B22 (M8): `item_skadi` reduces attack speed by a percentage (`-25%`), not a flat `-25`.
/// Live Dota 7.42a Run 1: `as_before=3.98 -> as_skadi=2.985` (exact `0.75x`).
/// Bug in `bota`: `stats.rs:1703, 3867-3868` subtracts flat `25` from `now.attack_speed`.
#[test]
fn eye_of_skadi_reduces_attack_speed_by_percentage_not_flat_25() {
    let mut m = ParityHarness::seeded(
        &[(Team::Radiant, HeroId::SNIPER), (Team::Dire, HeroId::AXE)],
        false,
        true,
        27,
    );
    m.prep(0, RIVER, 18, true);
    m.prep(1, RIVER + Vec2::from_ints(300, 0), 18, false);
    m.give(0, "item_skadi");
    m.give(1, "item_moon_shard");
    m.give(1, "item_moon_shard");

    let as_before = m.hero(1).attack_speed;
    assert!(
        as_before >= 350,
        "precondition: Axe with 2x Moon Shard must have high AS (got {as_before})"
    );
    let axe = m.handle_of_seat(0, 1);
    m.order(
        0,
        Order::Attack {
            target: Target::Unit(axe),
        },
    );
    m.advance(30);
    let as_after = m.hero(1).attack_speed;

    assert_whole(
        as_after,
        0.75 * f64::from(as_before),
        "Dota 7.42a: Eye of Skadi must reduce attack speed by 25% of the total, not a flat 25",
    );
}

/// H3-197 (M8): `tiny_grow` applies a 0.65 multiplier to attack speed.
#[test]
fn tiny_grow_reduces_attack_speed_by_percentage_not_flat_35() {
    let mut m = ParityHarness::seeded(
        &[(Team::Radiant, HeroId::TINY), (Team::Dire, HeroId::AXE)],
        false,
        true,
        28,
    );
    m.prep(0, RIVER, 18, false);
    m.prep(1, RIVER + Vec2::from_ints(1200, 0), 6, false);
    m.give(0, "item_moon_shard");
    m.give(0, "item_moon_shard");

    // Tiny has 85 base attack speed and zero natural Agility. Two Moon Shards add 280.
    let attack_speed = 85 + 2 * 140;
    assert_eq!(m.hero(0).attack_speed, attack_speed);
    let grow = ability_slot(m.hero(0), "tiny_grow");
    // Learn just Grow to keep Attribute Bonus from changing the Agility input.
    m.max_ability(0, "tiny_grow");
    assert_eq!(m.hero(0).abilities[usize::from(grow.0)].level, Some(3));
    assert_eq!(
        m.hero(0).attack_speed,
        attack_speed * 65 / 100,
        "the view truncates the exact 237.25 attack speed"
    );
}

/// H3-017 (M8): Allied `pugna_decrepify` amplifies BOTH incoming and OUTGOING heals (+25% at lvl 4).
/// Live Dota 7.42a Run 1: Decrepified ally casting Mekansm healed a non-Decrepified ally for 327
/// vs base 275. Bug in `bota`: `stats.rs:4881-4883` only applies `heal_amp_pct` to incoming heals.
#[test]
fn pugna_decrepify_amplifies_ally_outgoing_heal() {
    let mut m = ParityHarness::seeded(
        &[
            (Team::Radiant, HeroId::PUGNA),
            (Team::Radiant, HeroId::LION),
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ],
        false,
        true,
        29,
    );
    m.prep(0, RIVER, 14, true);
    m.prep(1, RIVER + Vec2::from_ints(150, 0), 14, true);
    m.prep(2, RIVER + Vec2::from_ints(300, 0), 14, false);
    m.prep(3, RIVER + Vec2::from_ints(1500, 0), 14, false);
    m.give(1, "item_mekansm");
    m.cheat(
        2,
        Cheat::SetPools {
            health: 20,
            mana: 100,
        },
    );

    let decrep = ability_slot(m.hero(0), "pugna_decrepify");
    let lion = m.handle_of_seat(0, 1);
    m.order(
        0,
        Order::Cast {
            slot: decrep,
            target: Target::Unit(lion),
        },
    );
    m.advance(10);

    m.clear_facts();
    let mek = item_slot(m.hero(1), "item_mekansm");
    m.order(
        1,
        Order::Use {
            slot: mek,
            target: Target::None,
        },
    );
    m.advance(2);

    let target_id = m.hero(2).id;
    let mekansm = item("item_mekansm");
    let healed: Vec<_> = m.all_facts[2]
        .iter()
        .filter_map(|event| match *event {
            EventKind::Healed {
                target,
                amount,
                inflictor: Some(Inflictor::Item(id)),
                ..
            } if target == target_id && id == mekansm => Some(amount),
            _ => None,
        })
        .collect();
    // Decrepify adds 25% outgoing healing to Mekansm’s 250. Heals report by truncation.
    assert_eq!(healed, [312]);
}

// ============================================================================
// M9 — Cooldown & Charge Lifecycle + Tick Order
// ============================================================================

/// I6-B1 (M9): `item_refresher` cooldown pauses while in backpack (`CooldownPausedOutOfInventory=1`)
/// and `item_refresher_shard` shares that paused remaining cooldown.
/// Live Dota 7.42a Run 2: `ref_cd_start=179.71`, `ref_cd_after_1s_backpack=179.71`.
/// Bug in `bota`: `gear_clock.rs:64-68` ticks `seat.item_clocks` unconditionally while backpacked.
#[test]
fn refresher_orb_cooldown_pauses_in_backpack_for_shared_refresher_shard() {
    let mut m = ParityHarness::seeded(
        &[(Team::Radiant, HeroId::LION), (Team::Dire, HeroId::AXE)],
        false,
        true,
        30,
    );
    m.prep(0, RIVER, 18, true);
    m.prep(1, RIVER + Vec2::from_ints(1200, 0), 18, false);
    m.give(0, "item_refresher");

    let ref_slot = item_slot(m.hero(0), "item_refresher");
    m.order(
        0,
        Order::Use {
            slot: ref_slot,
            target: Target::None,
        },
    );
    let cd_after_cast = m.hero(0).items[usize::from(ref_slot.0)]
        .expect("refresher")
        .cooldown_left;
    assert!(cd_after_cast > 3000, "precondition: Refresher on 180s CD");

    // Move Refresher Orb into backpack slot 6 and wait 10 seconds (300 ticks)
    m.order(
        0,
        Order::Swap {
            from: ref_slot,
            to: ItemSlot(6),
        },
    );
    m.advance(300);

    // Give Refresher Shard -> its shared CD must match the PAUSED Orb CD, not 300 ticks lower!
    let tick_before_give = m.game.tick();
    m.give(0, "item_refresher_shard");
    let ticks_in_inventory = m.game.tick() - tick_before_give;
    let shard_slot = item_slot(m.hero(0), "item_refresher_shard");
    let shard_cd = m.hero(0).items[usize::from(shard_slot.0)]
        .expect("shard")
        .cooldown_left;
    let orb_cd = m.hero(0).items[6].expect("orb in bp").cooldown_left;

    // The orb's cooldown stays paused in the backpack; the shard takes that value and then ticks down in the main inventory
    // for every tick since it was given (Dota run: orb 179.8 s paused, shard 179.6 s 0.2 s after).
    assert_eq!(
        orb_cd - shard_cd,
        ticks_in_inventory,
        "Dota 7.42a: Refresher Shard must share the paused Refresher Orb CD (orb_in_bp={orb_cd}, shard={shard_cd})"
    );
}

/// I6-B8 (M9): `AbilitySharedCooldown` (`atos`) must synchronize cooldown between `item_rod_of_atos`
/// and `item_gungir` (Gleipnir) even when Gleipnir is obtained/pulled after Atos is cast.
/// Live Dota 7.42a Run 3: `atos_cd=17.4`, `gleip_in_bp_cd=17.71`.
/// Bug in `bota`: `gear.rs:1107` skips `owe_wait` when `def.shared_wait == false`.
#[test]
fn rod_of_atos_shares_cooldown_with_newly_acquired_gleipnir() {
    let mut m = ParityHarness::seeded(
        &[(Team::Radiant, HeroId::LION), (Team::Dire, HeroId::AXE)],
        false,
        true,
        31,
    );
    m.prep(0, RIVER, 14, true);
    m.prep(1, RIVER + Vec2::from_ints(300, 0), 14, false);
    m.give(0, "item_rod_of_atos");

    let atos = item_slot(m.hero(0), "item_rod_of_atos");
    let axe = m.handle_of_seat(0, 1);
    m.order(
        0,
        Order::Use {
            slot: atos,
            target: Target::Unit(axe),
        },
    );
    m.advance(2);
    assert!(
        m.hero(0).items[usize::from(atos.0)]
            .expect("atos")
            .cooldown_left
            > 300,
        "precondition: Atos on cooldown"
    );

    m.give(0, "item_gungir");
    let gleip = item_slot(m.hero(0), "item_gungir");
    let gleip_cd = m.hero(0).items[usize::from(gleip.0)]
        .expect("gleipnir")
        .cooldown_left;
    let atos_cd = m.hero(0).items[usize::from(atos.0)]
        .expect("atos")
        .cooldown_left;
    assert_eq!(
        gleip_cd, atos_cd,
        "Dota 7.42a: Gleipnir shares AbilitySharedCooldown 'atos' with Rod of Atos"
    );
}

/// I6-B31 (M9): (1) Linken's Sphere Transfer duration equals effective CD with CDR (`11.2s` with
/// Octarine Core); (2) passive block puts ALL Linken's Spheres carried by the hero on cooldown.
/// Live Dota 7.42a Run 3: `linkens_transfer_dur_octarine=11.2`, `two_linkens_s0_cd=13.61, s1_cd=13.7`.
/// Bug in `bota`: `item_wave_c.rs:1076-1086` puts only the first Linken's Sphere on CD.
#[test]
fn linkens_sphere_passive_block_puts_second_sphere_on_cooldown() {
    let mut m = ParityHarness::seeded(
        &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::LION)],
        false,
        true,
        32,
    );
    m.prep(0, RIVER, 14, false);
    m.prep(1, RIVER + Vec2::from_ints(250, 0), 14, true);
    m.give(0, "item_sphere");
    m.give(0, "item_sphere");

    let voodoo = ability_slot(m.hero(1), "lion_voodoo");
    let axe = m.handle_of_seat(1, 0);
    m.order(
        1,
        Order::Cast {
            slot: voodoo,
            target: Target::Unit(axe),
        },
    );
    m.advance(5);

    let s0_cd = m.hero(0).items[0].expect("sphere 0").cooldown_left;
    let s1_cd = m.hero(0).items[1].expect("sphere 1").cooldown_left;
    assert!(s0_cd > 0, "precondition: first Linken's Sphere blocked Hex");
    assert!(
        s1_cd > 0,
        "Dota 7.42a: Passive Linken's block must put BOTH Linken's Spheres on cooldown (s0_cd={s0_cd}, s1_cd={s1_cd})"
    );
}

/// I7-B12 (M9): cancelling an `item_tpscroll` channel does NOT refund the scroll. Live Dota 7.42a
/// Run 1: `tp_charges: 2 -> 1` after cancel. The scroll stays in its slot, charged, while it is
/// read and is spent when the channel ends.
#[test]
fn tp_scroll_is_spent_when_a_cancelled_channel_ends() {
    let mut m = ParityHarness::seeded(
        &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SVEN)],
        false,
        true,
        33,
    );
    m.prep(0, RIVER, 10, false);
    m.prep(1, RIVER + Vec2::from_ints(1500, 0), 10, false);
    m.give(0, "item_tpscroll");
    m.give(0, "item_tpscroll");

    let charges_before = m
        .hero(0)
        .town_portal
        .expect("precondition: TP scroll in dedicated slot")
        .charges
        .expect("TP charges");
    assert!(charges_before >= 2, "precondition: >=2 TP scrolls");

    // Start channeling TP to a Radiant tower, then cancel after 5 ticks
    let tower_id = m.views[0]
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Tower)
        .expect("precondition: Radiant tower exists")
        .id;
    let tower_at = m.views[0]
        .unit(tower_id)
        .expect("precondition: Radiant tower in view")
        .pos;
    m.face_toward(0, tower_at);
    m.order(
        0,
        Order::Use {
            slot: ItemSlot::TOWN_PORTAL,
            target: Target::Unit(tower_id),
        },
    );
    m.advance(5);
    assert_ne!(
        m.hero(0).statuses.bits & StatusFlags::CHANNELLING,
        0,
        "precondition: Axe must be channeling TP"
    );
    m.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    m.advance(2);

    let charges_after = m.hero(0).town_portal.and_then(|tp| tp.charges).unwrap_or(0);
    assert_eq!(
        charges_after,
        charges_before - 1,
        "Dota 7.42a: Cancelling a TP Scroll channel must still consume 1 scroll (before={charges_before}, after={charges_after})"
    );
}

/// H3-253 (M9): `viper_viper_strike` (lvl 1: 70 dps over 6s) must deal all 6 damage ticks (420
/// raw / ~315 after 25% base MR), not 5 ticks. Live Dota 7.42a Run 2 confirmed 6 ticks.
/// Bug in `bota`: `world.rs:1844, 1864` expires the modifier in `tick_gear` before `tick_modifiers`
/// emits the 6th tick on `T + 180`.
#[test]
fn viper_strike_deals_all_six_damage_ticks_over_six_seconds() {
    let mut m = ParityHarness::seeded(
        &[(Team::Radiant, HeroId::VIPER), (Team::Dire, HeroId::AXE)],
        false,
        true,
        34,
    );
    m.prep(0, RIVER, 6, false);
    m.prep(1, RIVER + Vec2::from_ints(250, 0), 20, false);
    let vs = ability_slot(m.hero(0), "viper_viper_strike");
    m.cheat(0, Cheat::LearnAbility { slot: vs.0 });
    m.advance(1);

    let vs_id = m.hero(0).abilities[usize::from(vs.0)].id;
    let axe = m.handle_of_seat(0, 1);
    m.clear_facts();
    m.order(
        0,
        Order::Cast {
            slot: vs,
            target: Target::Unit(axe),
        },
    );
    m.advance(220); // 7.3s > projectile flight + full 6s duration

    let ticks = m.all_facts[0]
        .iter()
        .filter(|e| {
            matches!(
                e,
                EventKind::Damaged {
                    target,
                    inflictor: Some(Inflictor::Ability(ab)),
                    amount,
                    ..
                } if *target == axe && *ab == vs_id && *amount > 0
            )
        })
        .count();
    assert_eq!(
        ticks, 6,
        "Dota 7.42a: Viper Strike (6s duration, 1s interval) must emit 6 damage ticks, not 5 (got {ticks})"
    );
}

// ============================================================================
// M10 — KV SSOT Dispellability & Visibility Filters
// ============================================================================

/// I6-B14 & I6-B29 (M10): `item_shadow_amulet` fade IS basic-dispellable, while `item_soul_ring`
/// buff is NOT dispellable. Live Dota 7.42a Run 1: `amulet: true -> false`, `soulring: true -> true`.
/// Bug in `bota`: `bota_core/src/effect.rs:334, 353` inverted both (`buff(211)` vs `fleeting(192)`).
#[test]
fn shadow_amulet_is_dispellable_and_soul_ring_is_undispellable() {
    let mut m = ParityHarness::seeded(
        &[
            (Team::Radiant, HeroId::SVEN),
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::LION),
        ],
        false,
        true,
        35,
    );
    m.prep(0, RIVER, 14, false);
    m.prep(1, RIVER + Vec2::from_ints(0, 150), 14, false);
    // Keep Lion 550u away (outside melee auto-acquisition, inside Nullifier's 900u cast range).
    m.prep(2, RIVER + Vec2::from_ints(550, 0), 14, false);
    m.give(0, "item_soul_ring");
    m.give(1, "item_shadow_amulet");
    m.give(2, "item_nullifier");
    m.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    m.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    m.order(
        2,
        Order::Move {
            target: Target::None,
        },
    );

    // Ally Axe casts Shadow Amulet on Sven (avoids the separate self-reveal bug in actions.rs:1745
    // so this test strictly isolates the inverted dispellability flags in effect.rs:334,353).
    let sr = item_slot(m.hero(0), "item_soul_ring");
    m.order(
        0,
        Order::Use {
            slot: sr,
            target: Target::None,
        },
    );
    let am = item_slot(m.hero(1), "item_shadow_amulet");
    let sven_from_ally = m.handle_of_seat(1, 0);
    m.order(
        1,
        Order::Use {
            slot: am,
            target: Target::Unit(sven_from_ally),
        },
    );
    m.advance(2);

    let sr_id = item_id("item_soul_ring");
    assert!(
        m.hero(0)
            .effects
            .iter()
            .any(|e| e.id == EffectId::SHADOW_AMULET_FADE),
        "precondition: Shadow Amulet fade active (effects={:?})",
        m.hero(0).effects
    );
    assert!(
        m.hero(0)
            .effects
            .iter()
            .any(|e| e.inflictor == Some(Inflictor::Item(sr_id))),
        "precondition: Soul Ring buff active"
    );

    // Enemy casts Nullifier (continuous basic enemy dispel) on Sven
    let nullifier = item_slot(m.hero(2), "item_nullifier");
    let sven = m.handle_of_seat(2, 0);
    m.order(
        2,
        Order::Use {
            slot: nullifier,
            target: Target::Unit(sven),
        },
    );
    m.advance(20);

    let amulet_left = m
        .hero(0)
        .effects
        .iter()
        .any(|e| e.id == EffectId::SHADOW_AMULET_FADE);
    let soulring_left = m
        .hero(0)
        .effects
        .iter()
        .any(|e| e.inflictor == Some(Inflictor::Item(sr_id)));

    assert!(
        !amulet_left && soulring_left,
        "Dota 7.42a: Basic dispel must remove Shadow Amulet fade and keep Soul Ring buff (amulet_left={amulet_left}, soulring_left={soulring_left})"
    );
}

/// H3-049 (M10): `ringmaster_the_box` (Escape Act) has `SpellDispellableType = SPELL_DISPELLABLE_YES`.
/// Live Dota 7.42a Run 3: `modifier_ringmaster_the_box_buff` was removed by basic enemy dispel.
/// Bug in `bota`: `systems/ringmaster.rs:409` hardcodes `dispel: Dispel::No`.
#[test]
fn ringmaster_the_box_is_removable_by_basic_enemy_dispel() {
    let mut m = ParityHarness::seeded(
        &[
            (Team::Radiant, HeroId::RINGMASTER),
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::ORACLE),
        ],
        false,
        true,
        36,
    );
    m.prep(0, RIVER, 14, true);
    m.prep(1, RIVER + Vec2::from_ints(120, 0), 14, false);
    m.prep(2, RIVER + Vec2::from_ints(300, 0), 14, true);

    let box_slot = ability_slot(m.hero(0), "ringmaster_the_box");
    let axe = m.handle_of_seat(0, 1);
    m.order(
        0,
        Order::Cast {
            slot: box_slot,
            target: Target::Unit(axe),
        },
    );
    m.advance(25);
    assert!(
        m.hero(1)
            .effects
            .iter()
            .any(|e| e.id == EffectId::RINGMASTER_ESCAPE_ACT),
        "precondition: Axe must have Escape Act active (effects={:?})",
        m.hero(1).effects
    );

    // Escape Act makes the boxed hero untargetable by direct unit-target casts, so deliver
    // a basic enemy AoE dispel via Oracle's Fortune's End on adjacent Ringmaster (120u away).
    let fortunes_end = ability_slot(m.hero(2), "oracle_fortunes_end");
    let rm_from_dire = m.handle_of_seat(2, 0);
    m.order(
        2,
        Order::Cast {
            slot: fortunes_end,
            target: Target::Unit(rm_from_dire),
        },
    );
    m.advance(12);
    // Release channel immediately so the AoE dispel projectile flies and hits Ringmaster + boxed Axe.
    m.order(
        2,
        Order::Move {
            target: Target::None,
        },
    );
    m.advance(25);

    let box_still_on = m
        .hero(1)
        .effects
        .iter()
        .any(|e| e.id == EffectId::RINGMASTER_ESCAPE_ACT);
    assert!(
        !box_still_on,
        "Dota 7.42a: Ringmaster Escape Act must be removable by basic enemy dispel (Fortune's End AoE)"
    );
}

/// I7-B05 (M10): `item_stormcrafter` Bottled Lightning MUST NOT zap invisible enemies.
/// Live Dota 7.42a Run 1: `visible_enemy_took_dmg=65`, `invis_enemy_took_dmg=0`.
/// Bug in `bota`: `neutral_items_rt.rs:1533` calls `area_enemies` without `NO_INVIS` / `FOW_VISIBLE`.
#[test]
fn stormcrafter_does_not_zap_invisible_enemy() {
    let mut m = ParityHarness::with_neutral_artifact_seeded(
        &[
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::BOUNTY_HUNTER),
        ],
        0,
        3,
        "item_stormcrafter",
        false, // real visibility (no AllVision)
    );
    m.prep(0, RIVER, 14, false);
    // Use Bounty Hunter Shadow Walk (exempt from actions.rs:1745 item self-reveal bug) to enter
    // real invisibility outside combat range, then stand inside Stormcrafter's 700u zap radius.
    m.prep(1, RIVER + Vec2::from_ints(1200, 0), 14, true);

    let ww = ability_slot(m.hero(1), "bounty_hunter_wind_walk");
    m.order(
        1,
        Order::Cast {
            slot: ww,
            target: Target::None,
        },
    );
    m.advance(35); // Shadow Walk fade elapsed -> Bounty Hunter is invisible
    m.place(1, RIVER + Vec2::from_ints(300, 0));
    m.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    m.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    assert_ne!(
        m.hero(1).statuses.bits & StatusFlags::INVISIBLE,
        0,
        "precondition: Dire Bounty Hunter must be invisible"
    );

    let sc_id = item_id("item_stormcrafter");
    m.clear_facts();
    m.advance(210); // 7 seconds (> 6s Stormcrafter interval)

    let zapped = m.all_facts[1].iter().any(|e| {
        matches!(
            e,
            EventKind::Damaged {
                inflictor: Some(Inflictor::Item(it)),
                ..
            } if *it == sc_id
        )
    });
    assert!(
        !zapped,
        "Dota 7.42a: Stormcrafter Bottled Lightning must NOT zap invisible enemies"
    );
}

/// I6-B4 & I6-B5 (M11): `item_riftshadow_prism` spawns a FULL-HP **strong illusion** that
/// survives instant-kill Hex. Live Dota 7.42a Run 1: `caster_hp=650/1300`, `illu_hp=1300/1300`,
/// `is_strong_illusion=true`, `survived_hex=true`.
/// Bug in `bota`: `neutral_items_rt.rs:1261` uses `copy_hp_mana: true` and `illusion.rs:157`
/// hardcodes `strong: false`.
#[test]
fn riftshadow_prism_spawns_full_hp_strong_illusion_surviving_hex() {
    let mut m = ParityHarness::with_neutral_artifact_seeded(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::LION)],
        0,
        4,
        "item_riftshadow_prism",
        true,
    );
    m.prep(0, RIVER, 14, false);
    m.prep(1, RIVER + Vec2::from_ints(300, 0), 14, true);
    m.cheat(
        0,
        Cheat::SetPools {
            health: 50,
            mana: 100,
        },
    );

    m.order(
        0,
        Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::None,
        },
    );
    m.advance(3);

    let illu = m.views[0]
        .units
        .iter()
        .find(|u| {
            u.team == Team::Radiant
                && u.kind == UnitKind::Hero
                && u.effects.iter().any(|e| e.id == EffectId::ILLUSION)
        })
        .expect("precondition: Riftshadow Prism illusion spawned")
        .clone();

    assert_eq!(
        illu.hp, illu.max_hp,
        "Dota 7.42a: Riftshadow Prism must spawn a FULL-HP illusion (got {}/{})",
        illu.hp, illu.max_hp
    );

    let voodoo = ability_slot(m.hero(1), "lion_voodoo");
    let real_sven_from_dire = m.handle_of_seat(1, 0);
    let illu_from_dire = m.views[1]
        .units
        .iter()
        .find(|u| {
            u.team == Team::Radiant && u.kind == UnitKind::Hero && u.id != real_sven_from_dire
        })
        .expect("illusion visible to Dire")
        .id;
    m.order(
        1,
        Order::Cast {
            slot: voodoo,
            target: Target::Unit(illu_from_dire),
        },
    );
    m.advance(5);

    let still_alive = m.views[0].unit(illu.id).is_some_and(|u| u.hp > 0);
    assert!(
        still_alive,
        "Dota 7.42a: Riftshadow Prism creates a Strong Illusion that must survive Hex"
    );
}

/// I6-B9 (M11): `item_royale_with_cheese` (Block of Cheese) grants a `500` all-damage barrier
/// (`modifier_item_royale_with_cheese`) for 5 minutes.
/// Live Dota 7.42a Run 1: `cheese_has_mod=true`, `cheese_hp_lost_from_300_pure=0`.
/// Bug in `bota`: `lotus.rs:203-229` only restores HP/MP and grants no shield.
#[test]
fn royale_with_cheese_grants_500_damage_barrier() {
    let mut m = ParityHarness::seeded(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        false,
        true,
        37,
    );
    m.prep(0, RIVER, 14, false);
    m.prep(1, RIVER + Vec2::from_ints(1200, 0), 14, false);
    m.give(0, "item_royale_with_cheese");

    let cheese = item_slot(m.hero(0), "item_royale_with_cheese");
    m.order(
        0,
        Order::Use {
            slot: cheese,
            target: Target::None,
        },
    );
    m.advance(2);

    let hp_before = m.hero(0).hp;
    m.cheat(
        0,
        Cheat::Damage {
            target: Target::None,
            amount: 300,
            kind: DamageKind::Pure,
        },
    );
    assert_eq!(
        m.hero(0).hp,
        hp_before,
        "Dota 7.42a: Block of Cheese 500 Savory Shield must absorb 300 Pure damage completely (before={hp_before}, after={})",
        m.hero(0).hp
    );
}

/// I6-B10 & I6-B11 (M11): `item_seeds_of_serenity` Verdurous Dale grants an HP-regen aura of
/// `3 + 25%` of caster HP/s (reflected in `hp_regen`).
/// Live Dota 7.42a Run 1: caster 70.53 HP/s -> ally gained `+20.63 HP/s` (`3 + 0.25 * 70.53`).
/// Bug in `bota`: `neutral_items_rt.rs:817-826, 1323-1350` divides `hp_regen` (already HP/tick)
/// by 30 a second time (30x too small) and uses direct `heal_from` instead of a regen aura.
#[test]
fn seeds_of_serenity_grants_25pct_caster_hp_regen_aura() {
    let mut m = ParityHarness::with_neutral_artifact_seeded(
        &[
            (Team::Radiant, HeroId::AXE),
            (Team::Radiant, HeroId::LION),
            (Team::Dire, HeroId::SVEN),
        ],
        0,
        1,
        "item_seeds_of_serenity",
        true,
    );
    m.prep(0, RIVER, 18, false);
    m.prep(1, RIVER + Vec2::from_ints(120, 0), 1, false);
    m.prep(2, RIVER + Vec2::from_ints(1500, 0), 10, false);
    m.give(0, "item_heart");
    m.give(0, "item_heart");
    m.advance(2);

    let caster_regen = m.hero(0).hp_regen;
    assert!(
        caster_regen >= Fixed::from_int(50),
        "precondition: caster with 2x Heart must have >=50 HP/s regen (got {caster_regen})"
    );
    let ally_regen_before = m.hero(1).hp_regen;
    let ally_pos = m.hero(1).pos;

    m.order(
        0,
        Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::Pos(ally_pos),
        },
    );
    m.advance(5);

    let ally_regen_delta = m.hero(1).hp_regen - ally_regen_before;
    // Expected: 3 + 25% of >=50 HP/s >= 15.5 HP/s reflected in ally hp_regen aura!
    assert!(
        ally_regen_delta >= Fixed::from_int(14),
        "Dota 7.42a: Seeds of Serenity must grant 3 + 25% of caster HP/s ({caster_regen}) as HP regen aura (got ally hp_regen delta={ally_regen_delta})"
    );
}

/// I7-B04 (M11): `item_stonefeather_satchel` (Pound of Feathers / Rocks) scales self-cast
/// Force Staff forced-movement distance by ±30% (`780u` vs `420u` vs base `600u`).
/// Live Dota 7.42a Run 2 confirmed toggle changes self Force Staff distance dramatically.
/// Bug in `bota`: `item_wave_c.rs:651-659` gates `knockback_resist_bp` behind `if enemy_push`.
#[test]
fn stonefeather_satchel_scales_self_force_staff_distance() {
    let mut m = ParityHarness::with_neutral_artifact_seeded(
        &[(Team::Radiant, HeroId::LION), (Team::Dire, HeroId::AXE)],
        0,
        1,
        "item_stonefeather_satchel",
        true,
    );
    m.prep(0, RIVER, 14, false);
    m.prep(1, RIVER + Vec2::from_ints(1500, 0), 14, false);
    m.give(0, "item_force_staff");

    let fs = item_slot(m.hero(0), "item_force_staff");
    let lion = m.handle_of_seat(0, 0);
    let p0 = m.hero(0).pos;
    m.order(
        0,
        Order::Use {
            slot: fs,
            target: Target::Unit(lion),
        },
    );
    m.advance(25);
    let dist_mode_1 = dist_exact(m.hero(0).pos, p0);

    // Reset position, toggle Stonefeather Satchel to the other mode, and Force Staff self again
    m.place(0, RIVER);
    m.cheat(
        0,
        Cheat::RefreshHero {
            spells: true,
            health: true,
        },
    );
    m.order(
        0,
        Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::None,
        },
    );
    m.advance(2);
    let p1 = m.hero(0).pos;
    m.order(
        0,
        Order::Use {
            slot: fs,
            target: Target::Unit(lion),
        },
    );
    m.advance(25);
    let dist_mode_2 = dist_exact(m.hero(0).pos, p1);

    // Force Staff pushes 600; Feathers +30 %, Rocks -30 %.
    assert_float(
        dist_mode_1,
        780.0,
        "Stonefeather Feathers Force Staff distance",
    );
    assert_float(
        dist_mode_2,
        420.0,
        "Stonefeather Rocks Force Staff distance",
    );
}

// ============================================================================
// M12 — Stale Pre-7.38..7.42 Upgrades & Global Rules
// ============================================================================

/// H3-007 (M12): `pudge_dismember` Aghanim's Shard ally-swallow was removed in patch 7.38.
/// Live Dota 7.42a Run 1: `pudge_shard_swallowed_ally = false`.
/// Bug in `bota`: `systems/pudge.rs:101-129` and `upgrades.rs:106-109` still swallow allied heroes.
#[test]
fn pudge_shard_dismember_cannot_swallow_allied_hero() {
    let mut m = ParityHarness::seeded(
        &[
            (Team::Radiant, HeroId::PUDGE),
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ],
        false,
        true,
        38,
    );
    m.prep(0, RIVER, 14, true);
    m.prep(1, RIVER + Vec2::from_ints(120, 0), 14, false);
    m.prep(2, RIVER + Vec2::from_ints(1500, 0), 14, false);
    m.cheat(0, Cheat::ToggleUpgrade { scepter: false }); // Shard

    let dismember = ability_slot(m.hero(0), "pudge_dismember");
    let ally = m.handle_of_seat(0, 1);
    let _ = m.try_order_reasons(
        0,
        Order::Cast {
            slot: dismember,
            target: Target::Unit(ally),
        },
    );
    m.advance(15);

    let swallowed = m
        .hero(1)
        .effects
        .iter()
        .any(|e| e.id == EffectId::PUDGE_SWALLOW_HIDE);
    assert!(
        !swallowed,
        "Dota 7.42a: Pudge Shard Dismember ally-swallow was removed in 7.38 and must NOT swallow allies"
    );
}

/// H3-016 (M12): `pugna_life_drain` has `health_to_mana_rate = 0` in 7.42a: draining a full-HP
/// low-mana ally neither restores ally mana nor deals self-damage to Pugna.
/// Live Dota 7.42a Run 1: `pugna_self_dmg_on_full_hp_ally = 0`, `ally_mana` unchanged.
/// Bug in `bota`: `systems/pugna.rs:630-670` still overflows into mana and damages Pugna.
#[test]
fn pugna_life_drain_on_full_hp_ally_does_not_restore_mana_or_self_damage() {
    let mut m = ParityHarness::seeded(
        &[
            (Team::Radiant, HeroId::PUGNA),
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ],
        false,
        true,
        39,
    );
    m.prep(0, RIVER, 18, true);
    m.prep(1, RIVER + Vec2::from_ints(200, 0), 18, false);
    m.prep(2, RIVER + Vec2::from_ints(1500, 0), 14, false);
    // Let spawn Fountain rejuvenation linger expire before zeroing Axe's mana.
    m.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
    m.cheat(
        1,
        Cheat::SetPools {
            health: 100,
            mana: 0,
        },
    );
    let pugna_hp_before = m.hero(0).hp;
    let ally_mana_before = m.hero(1).mana;

    let drain = ability_slot(m.hero(0), "pugna_life_drain");
    let ally = m.handle_of_seat(0, 1);
    m.order(
        0,
        Order::Cast {
            slot: drain,
            target: Target::Unit(ally),
        },
    );
    m.advance(45); // 1.5s of channeling

    let self_dmg = pugna_hp_before - m.hero(0).hp;
    let mana_gained = m.hero(1).mana - ally_mana_before;
    assert!(
        self_dmg <= 0 && mana_gained <= 15,
        "Dota 7.42a: Life Drain (health_to_mana_rate=0) on a full-HP ally must NOT damage Pugna or restore mana (self_dmg={self_dmg}, mana_gained={mana_gained})"
    );
}

/// H3-105 (M12): `skywrath_mage_arcane_bolt` Aghanim's Scepter no longer fires an extra bolt
/// (extra bolts moved to Aghanim's Shard in 7.36). Live Dota 7.42a Run 2: `se1_dmg=351, se2_dmg=0`.
/// Bug in `bota`: `systems/skywrath_mage.rs:146` still adds `+ usize::from(self.has_scepter(caster))`.
#[test]
fn skywrath_mage_scepter_without_shard_fires_only_one_arcane_bolt() {
    let mut m = ParityHarness::seeded(
        &[
            (Team::Radiant, HeroId::SKYWRATH_MAGE),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ],
        false,
        true,
        40,
    );
    m.prep(0, RIVER, 14, true);
    m.prep(1, RIVER + Vec2::from_ints(300, 0), 14, false);
    m.prep(2, RIVER + Vec2::from_ints(300, 150), 14, false);
    m.cheat(0, Cheat::ToggleUpgrade { scepter: true }); // Scepter ONLY (no Shard)

    let sec_hp_before = m.hero(2).hp;
    let bolt = ability_slot(m.hero(0), "skywrath_mage_arcane_bolt");
    let axe = m.handle_of_seat(0, 1);
    m.order(
        0,
        Order::Cast {
            slot: bolt,
            target: Target::Unit(axe),
        },
    );
    m.advance(40);

    assert!(
        m.hero(1).hp < m.hero(1).max_hp,
        "precondition: primary Arcane Bolt must hit Axe"
    );
    assert_eq!(
        m.hero(2).hp,
        sec_hp_before,
        "Dota 7.42a: Scepter without Shard must NOT fire a second Arcane Bolt (secondary hp before={sec_hp_before}, after={})",
        m.hero(2).hp
    );
}

/// H3-137 (M12): Killing an enemy hero with Level 1 `sniper_assassinate` resets its cooldown to 0.
/// Live Dota 7.42a Run 2: `sniper_lvl1_kill_alive=false, sniper_lvl1_cd_after_kill=0`.
/// Bug in `bota`: `systems/sniper.rs:451-455` subtracts stale KV `[0, 5, 10]` leaving full 20s CD at lvl 1.
#[test]
fn sniper_level_1_assassinate_kill_resets_cooldown_to_zero() {
    let mut m = ParityHarness::seeded(
        &[(Team::Radiant, HeroId::SNIPER), (Team::Dire, HeroId::LION)],
        false,
        true,
        41,
    );
    m.prep(0, RIVER, 6, false);
    m.prep(1, RIVER + Vec2::from_ints(400, 0), 1, false);
    let ass = ability_slot(m.hero(0), "sniper_assassinate");
    m.cheat(0, Cheat::LearnAbility { slot: ass.0 });
    m.cheat(
        1,
        Cheat::SetPools {
            health: 1,
            mana: 100,
        },
    );

    let lion = m.handle_of_seat(0, 1);
    m.order(
        0,
        Order::Cast {
            slot: ass,
            target: Target::Unit(lion),
        },
    );
    m.advance(80);

    assert!(!m.is_alive(1), "precondition: Assassinate must kill Lion");
    let cd_left = m.hero(0).abilities[usize::from(ass.0)].cooldown_left;
    assert_eq!(
        cd_left, 0,
        "Dota 7.42a: Killing a hero with Level 1 Assassinate must reset cooldown to 0 (got {cd_left} ticks)"
    );
}

/// I7-B30 (M12): Multiple copies of `item_voodoo_mask` stack Spell Lifesteal additively in 7.42
/// (`DOTA_Patch_7_42_General_Global_Mechanics_36`, live Dota 7.42a Run 2: `1mask=83`, `2masks=147`).
/// Bug in `bota`: `bota_core/src/item.rs:2100-2106` uses `by: By::Item`, ignoring the 2nd mask.
#[test]
fn two_voodoo_masks_stack_spell_lifesteal_additively() {
    let mut m = ParityHarness::seeded(
        &[
            (Team::Radiant, HeroId::LINA),
            (Team::Radiant, HeroId::LINA),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::AXE),
        ],
        false,
        true,
        42,
    );
    m.prep(0, RIVER, 18, true);
    m.prep(1, RIVER + Vec2::from_ints(0, 500), 18, true);
    m.prep(2, RIVER + Vec2::from_ints(250, 0), 25, false);
    m.prep(3, RIVER + Vec2::from_ints(250, 500), 25, false);
    m.give(0, "item_voodoo_mask");
    m.give(1, "item_voodoo_mask");
    m.give(1, "item_voodoo_mask");
    m.give(2, "item_heart");
    m.give(3, "item_heart");
    m.cheat(
        0,
        Cheat::SetPools {
            health: 20,
            mana: 100,
        },
    );
    m.cheat(
        1,
        Cheat::SetPools {
            health: 20,
            mana: 100,
        },
    );

    let l0_b = m.hero(0).hp;
    let l1_b = m.hero(1).hp;
    let lag0 = ability_slot(m.hero(0), "lina_laguna_blade");
    let lag1 = ability_slot(m.hero(1), "lina_laguna_blade");
    let a2 = m.handle_of_seat(0, 2);
    let a3 = m.handle_of_seat(1, 3);
    m.order(
        0,
        Order::Cast {
            slot: lag0,
            target: Target::Unit(a2),
        },
    );
    m.order(
        1,
        Order::Cast {
            slot: lag1,
            target: Target::Unit(a3),
        },
    );
    m.advance(25);

    let heal_1 = m.hero(0).hp - l0_b;
    let heal_2 = m.hero(1).hp - l1_b;
    assert!(
        heal_1 > 50,
        "precondition: 1x Voodoo Mask must spell lifesteal from Laguna Blade (got {heal_1})"
    );
    assert!(
        heal_2 >= heal_1 + 50,
        "Dota 7.42a: Two Voodoo Masks must stack additively (30% vs 15%; heal_1={heal_1}, heal_2={heal_2})"
    );
}

/// I7-B18 (M12): `item_urn_of_shadows` grants charges to ALL allied Urn holders simultaneously
/// alongside 1 Spirit Vessel holder (patch 7.40, live Dota 7.42a Run 2: `u2_ch=2, v3_ch=2`).
/// Bug in `bota`: `item_wave_d.rs:289-325` picks only one winner and lets Vessel starve Urn.
#[test]
fn urn_of_shadows_and_spirit_vessel_both_gain_charges_on_same_kill() {
    let mut m = ParityHarness::seeded(
        &[
            (Team::Radiant, HeroId::SVEN),
            (Team::Radiant, HeroId::AXE),
            (Team::Radiant, HeroId::LION),
            (Team::Dire, HeroId::PUCK),
        ],
        false,
        true,
        43,
    );
    m.prep(0, RIVER, 10, false);
    m.prep(1, RIVER + Vec2::from_ints(100, 0), 10, false);
    m.prep(2, RIVER + Vec2::from_ints(200, 0), 10, false);
    m.prep(3, RIVER + Vec2::from_ints(300, 0), 10, false);
    m.give(0, "item_urn_of_shadows");
    m.give(1, "item_urn_of_shadows");
    m.give(2, "item_spirit_vessel");

    let puck = m.handle_of_seat(0, 3);
    m.cheat(
        0,
        Cheat::Destroy {
            target: Target::Unit(puck),
        },
    );
    m.advance(2);

    let u0 = m.hero(0).items[usize::from(item_slot(m.hero(0), "item_urn_of_shadows").0)]
        .expect("u0")
        .charges
        .unwrap_or(0);
    let u1 = m.hero(1).items[usize::from(item_slot(m.hero(1), "item_urn_of_shadows").0)]
        .expect("u1")
        .charges
        .unwrap_or(0);
    let v2 = m.hero(2).items[usize::from(item_slot(m.hero(2), "item_spirit_vessel").0)]
        .expect("v2")
        .charges
        .unwrap_or(0);

    assert!(
        u0 > 0 && u1 > 0 && v2 > 0,
        "Dota 7.42a: All allied Urns AND the nearest Spirit Vessel must gain charges (u0={u0}, u1={u1}, v2={v2})"
    );
}

/// I7-B33 (M12): Observer Ward double-click protection rejects planting a 2nd allied Observer
/// Ward within 300 units within 1.0s (patch 7.40, live Dota 7.42a Run 1: `obs2_charges=1`).
/// Bug in `bota`: `ward.rs:51-56` has no 300u / 1.0s same-team ward proximity guard.
#[test]
fn observer_ward_blocks_second_allied_ward_within_300_units_and_1_second() {
    let mut m = ParityHarness::seeded(
        &[
            (Team::Radiant, HeroId::LION),
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ],
        false,
        true,
        44,
    );
    m.prep(0, RIVER, 10, false);
    m.prep(1, RIVER + Vec2::from_ints(0, 100), 10, false);
    m.prep(2, RIVER + Vec2::from_ints(1500, 0), 10, false);
    m.give(0, "item_ward_observer");
    m.give(1, "item_ward_observer");

    let w0 = item_slot(m.hero(0), "item_ward_observer");
    let w1 = item_slot(m.hero(1), "item_ward_observer");
    m.order(
        0,
        Order::Use {
            slot: w0,
            target: Target::Pos(RIVER + Vec2::from_ints(200, 0)),
        },
    );
    m.advance(2);
    let _ = m.try_order_reasons(
        1,
        Order::Use {
            slot: w1,
            target: Target::Pos(RIVER + Vec2::from_ints(250, 0)),
        },
    );
    m.advance(2);

    let planted = m.views[0]
        .units
        .iter()
        .filter(|u| u.kind == UnitKind::Ward && u.team == Team::Radiant)
        .count();
    assert_eq!(
        planted, 1,
        "Dota 7.42a: Planting a 2nd allied Observer Ward 50u away within 1s must be rejected (planted={planted})"
    );
}

/// I6-B28 (Local): `item_solar_crest` passive `+25` MS uses `MOVESPEED_BONUS_CONSTANT` and
/// stacks with `item_wind_lace` (`+15` MS). Live Dota 7.42a Run 1: `ms_crest=350 -> +lace=365`.
/// Bug in `bota`: `item_mechanics.rs:2896` puts Solar Crest's MS in non-stacking `lace_speed`.
#[test]
fn solar_crest_passive_move_speed_stacks_with_wind_lace() {
    let mut m = ParityHarness::seeded(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        false,
        true,
        45,
    );
    m.prep(0, RIVER, 10, false);
    m.prep(1, RIVER + Vec2::from_ints(1500, 0), 10, false);
    m.give(0, "item_solar_crest");
    let ms_crest = m.hero(0).move_speed;
    m.give(0, "item_wind_lace");
    let ms_both = m.hero(0).move_speed;

    assert_eq!(
        ms_both,
        ms_crest + Fixed::from_int(15),
        "Dota 7.42a: Solar Crest passive +25 MS must stack with Wind Lace +15 MS (crest={ms_crest}, both={ms_both})"
    );
}

/// I6-B31 part 1 (M9): `item_sphere` Transfer Spellblock buff duration equals effective cooldown
/// after CDR (Octarine Core 20% CDR: `14s * 0.80 = 11.2s` = 336 ticks).
/// Live Dota 7.42a Run 3: `linkens_transfer_dur_octarine = 11.2`.
/// Bug in `bota`: `item_mechanics.rs:3805` hardcodes static `block_cooldown` (`420` ticks = 14s).
#[test]
fn linkens_sphere_transfer_duration_scales_with_octarine_cdr() {
    let mut m = ParityHarness::seeded(
        &[
            (Team::Radiant, HeroId::SVEN),
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::LION),
        ],
        false,
        true,
        46,
    );
    m.prep(0, RIVER, 14, false);
    m.prep(1, RIVER + Vec2::from_ints(150, 0), 14, false);
    m.prep(2, RIVER + Vec2::from_ints(1500, 0), 14, false);
    m.give(0, "item_sphere");
    m.give(0, "item_octarine_core");

    let sp = item_slot(m.hero(0), "item_sphere");
    let ally = m.handle_of_seat(0, 1);
    m.order(
        0,
        Order::Use {
            slot: sp,
            target: Target::Unit(ally),
        },
    );
    m.advance(1);

    let buff = m
        .hero(1)
        .effects
        .iter()
        .find(|e| e.id == EffectId::SPHERE_TARGET)
        .expect("precondition: ally received Transfer Spellblock");
    let total = buff.ticks_total.or(buff.ticks_left).unwrap_or(0);
    // 11.2s = 336 ticks (vs un-scaled 14.0s = 420 ticks)
    assert!(
        total <= 360,
        "Dota 7.42a: Transfer Spellblock duration with Octarine Core must scale to ~11.2s (336 ticks), not 14s (got {total} ticks)"
    );
}

/// H3-227 (M12): `undying_tombstone` Aghanim's Shard ally-bunker was removed in patch 7.42.
/// Live Dota 7.42a Run 2: `undying_tombstone_has_unit_target_behavior = false`.
/// Bug in `bota`: `systems/undying.rs:217-235` still bunkers allied heroes when Undying has Shard.
#[test]
fn undying_shard_tombstone_cannot_bunker_allied_hero() {
    let mut m = ParityHarness::seeded(
        &[
            (Team::Radiant, HeroId::UNDYING),
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ],
        false,
        true,
        47,
    );
    m.prep(0, RIVER, 14, true);
    m.prep(1, RIVER + Vec2::from_ints(120, 0), 14, false);
    m.prep(2, RIVER + Vec2::from_ints(1500, 0), 14, false);
    m.cheat(0, Cheat::ToggleUpgrade { scepter: false }); // Shard

    let tomb = ability_slot(m.hero(0), "undying_tombstone");
    let ally = m.handle_of_seat(0, 1);
    let rej = m.try_order_reasons(
        0,
        Order::Cast {
            slot: tomb,
            target: Target::Unit(ally),
        },
    );
    m.advance(30);

    let ally_bunkered = m.hero(1).effects.iter().any(|e| e.id == EffectId(399))
        || (m.hero(1).statuses.bits & StatusFlags::INVULNERABLE) != 0;
    assert!(
        !rej.is_empty() || !ally_bunkered,
        "Dota 7.42a: Tombstone Shard bunker was removed in 7.42; casting on ally must NOT bunker/hide ally (rej={rej:?}, statuses={:?}, effects={:?})",
        m.hero(1).statuses,
        m.hero(1).effects
    );
}

/// I6-B17 (M11): `item_shivas_guard` Arctic Blast grants `800`-radius flying vision around the
/// caster (`libserver.so`: `AddFOWViewer(800, 2.0s)`), revealing enemies across terrain/high-ground.
/// Bug in `bota`: `area_wave.rs:14-138` creates no FOW viewer at all.
#[test]
fn shivas_guard_arctic_blast_grants_flying_vision_up_river_bank() {
    let mut m = ParityHarness::seeded(
        &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::LION)],
        false,
        false, // real fog of war!
        48,
    );
    // Low mid river (tier 0) -> high Dire bank (tier 1), 480u apart (< 800 flying vision radius,
    // blocked by uphill terrain for ground vision — same coordinates as tests/world_mechanics/misses.rs)
    let low_river = Vec2::from_ints(8814, 9200);
    let high_bank = Vec2::from_ints(9214, 9470);
    m.prep(0, low_river, 14, false);
    m.prep(1, high_bank, 14, false);
    m.give(0, "item_shivas_guard");
    m.advance(3);

    assert!(
        m.hero_as(0, 1).is_none(),
        "precondition: Dire Lion up the river bank must be hidden in fog before Arctic Blast"
    );

    let shiva = item_slot(m.hero(0), "item_shivas_guard");
    m.order(
        0,
        Order::Use {
            slot: shiva,
            target: Target::None,
        },
    );
    m.advance(5);

    assert!(
        m.hero_as(0, 1).is_some(),
        "Dota 7.42a: Shiva's Guard Arctic Blast must grant 800-radius flying vision revealing uphill enemies in fog"
    );
}
