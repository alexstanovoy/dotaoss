//! Protocol-only, Duration-based E2E support helpers for the migrated Dota 7.42a parity suite.
//!
//! Backed strictly by `bota_testkit::TestServer` (`Order`, `Cheat`, `WorldView`, `EventKind`)
//! with zero server internals and zero raw tick counts.

use std::time::Duration;

use bota_client_core::IssuedOrder;
use bota_core::{DOTA_ID, ability_def, cell_is_water, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, Fixed, HeroId, ItemId, ItemSlot,
    Order, RejectReason, RulePreset, RuneSet, StatusFlags, Target, Team, UnitView, Vec2, WorldView,
};
use bota_testkit::{
    Checkpoint, SeatHandle, SeatSpec, TestServer, master_key_for_neutral, ms, secs,
};

/// Open, flat, tower-free Radiant/Dire arena on the Dota map (far from fountains & towers).
pub const ARENA_A: Vec2 = Vec2::from_ints(8000, 5000);
/// Verified walkable water tile in the mid river on `DOTA_ID` (`cell_is_water` == true).
pub const RIVER_WATER: Vec2 = Vec2::from_ints(8768, 9024);
/// Open mid-river ground, outside all Tier 1 tower ranges.
pub const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

pub trait EffectLookup {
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

pub struct ParityWire {
    pub srv: TestServer,
    pub seats: Vec<SeatHandle>,
    pub fact_mark: Checkpoint,
    pub step_mark: Checkpoint,
}

impl ParityWire {
    fn from_builder(
        mut srv: TestServer,
        seats: Vec<SeatHandle>,
        clear_fountain_linger: bool,
    ) -> Self {
        if clear_fountain_linger {
            srv.advance(secs(3.1));
        }
        let mark = srv.checkpoint();
        Self {
            srv,
            seats,
            fact_mark: mark,
            step_mark: mark,
        }
    }

    fn arena_positions(picks: &[(Team, HeroId)]) -> Vec<Vec2> {
        let (mut rad_i, mut dire_i) = (0i32, 0i32);
        picks
            .iter()
            .map(|&(team, _)| match team {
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
            })
            .collect()
    }

    /// Group A preset: `RulePreset::Default`, Radiant/Dire split at `(8000, 5000)` / `(8250, 5000)`.
    pub fn new(picks: &[(Team, HeroId)], neutral_items: bool, seed: u8, all_vision: bool) -> Self {
        let pos = Self::arena_positions(picks);
        let specs: Vec<SeatSpec> = picks
            .iter()
            .zip(pos)
            .map(|(&(team, hero), at)| SeatSpec::new(team, hero).at(at))
            .collect();
        let (srv, seats) = TestServer::builder()
            .map(DOTA_ID)
            .preset(RulePreset::Default)
            .seed(u64::from(seed))
            .master_key([seed; 32])
            .no_creeps()
            .neutral_items(neutral_items)
            .immortal_heroes(false)
            .immortal_structures(true)
            .all_vision(all_vision)
            .seats_vec(specs)
            .build();
        Self::from_builder(srv, seats, false)
    }

    pub fn duel(radiant: HeroId, dire: HeroId) -> Self {
        Self::new(
            &[(Team::Radiant, radiant), (Team::Dire, dire)],
            false,
            7,
            true,
        )
    }

    /// Group B preset: `RulePreset::SoloMid`, `neutral_items = true`, no runes, arena line at `8000 + 180*i`.
    pub fn with_immortal(picks: &[(Team, HeroId)], immortal_heroes: bool) -> Self {
        Self::with_immortal_key(picks, immortal_heroes, 7, [7u8; 32])
    }

    pub fn with_immortal_key(
        picks: &[(Team, HeroId)],
        immortal_heroes: bool,
        seed: u64,
        master_key: [u8; 32],
    ) -> Self {
        let specs: Vec<SeatSpec> = picks
            .iter()
            .enumerate()
            .map(|(i, &(team, hero))| {
                SeatSpec::new(team, hero).at(Vec2::from_ints(8000 + (i as i32) * 180, 5000))
            })
            .collect();
        let (srv, seats) = TestServer::builder()
            .map(DOTA_ID)
            .preset(RulePreset::SoloMid)
            .seed(seed)
            .master_key(master_key)
            .no_creeps()
            .neutral_items(true)
            .immortal_heroes(immortal_heroes)
            .rule(|r| r.runes = RuneSet::NONE)
            .all_vision(true)
            .seats_vec(specs)
            .build();
        Self::from_builder(srv, seats, false)
    }

    /// Group C preset: `SoloMid`, explicit `seed`, `immortal_heroes = false`, no initial teleport.
    pub fn seeded(
        picks: &[(Team, HeroId)],
        neutral_items: bool,
        all_vision: bool,
        seed: u64,
    ) -> Self {
        Self::seeded_key(picks, neutral_items, all_vision, seed, [seed as u8; 32])
    }

    pub fn seeded_key(
        picks: &[(Team, HeroId)],
        neutral_items: bool,
        all_vision: bool,
        seed: u64,
        master_key: [u8; 32],
    ) -> Self {
        let specs: Vec<SeatSpec> = picks
            .iter()
            .map(|&(team, hero)| SeatSpec::new(team, hero))
            .collect();
        let (srv, seats) = TestServer::builder()
            .map(DOTA_ID)
            .preset(RulePreset::SoloMid)
            .seed(seed)
            .master_key(master_key)
            .no_creeps()
            .neutral_items(neutral_items)
            .immortal_heroes(false)
            .immortal_structures(true)
            .rule(|r| r.runes = RuneSet::NONE)
            .all_vision(all_vision)
            .seats_vec(specs)
            .build();
        Self::from_builder(srv, seats, true)
    }

    /// Builds a Group A match whose deterministic `master_key` guarantees `seat` can craft
    /// `(tier, artifact_key, enchantment_key)` strictly over wire `Order::CraftNeutral`, and
    /// immediately crafts it.
    pub fn with_neutral_artifact_default(
        picks: &[(Team, HeroId)],
        seat: usize,
        target_tier: u8,
        artifact_key: &str,
        all_vision: bool,
    ) -> Self {
        Self::with_neutral_default(picks, seat, target_tier, artifact_key, None, all_vision)
    }

    pub fn with_neutral_default(
        picks: &[(Team, HeroId)],
        seat: usize,
        target_tier: u8,
        artifact_key: &str,
        enchantment_key: Option<&str>,
        all_vision: bool,
    ) -> Self {
        let ench = enchantment_key.map(item);
        let key = master_key_for_neutral(
            seat as u8,
            picks[seat].1,
            7,
            target_tier,
            item(artifact_key),
            ench,
            false,
        );
        let pos = Self::arena_positions(picks);
        let specs: Vec<SeatSpec> = picks
            .iter()
            .zip(pos)
            .map(|(&(team, hero), at)| SeatSpec::new(team, hero).at(at))
            .collect();
        let (srv, seats) = TestServer::builder()
            .map(DOTA_ID)
            .preset(RulePreset::Default)
            .seed(7)
            .master_key(key)
            .no_creeps()
            .neutral_items(true)
            .immortal_heroes(false)
            .immortal_structures(true)
            .all_vision(all_vision)
            .seats_vec(specs)
            .build();
        let mut w = Self::from_builder(srv, seats, false);
        w.craft_neutral(seat, target_tier, artifact_key, enchantment_key);
        w.clear_facts();
        w
    }

    /// Builds a Group B (`SoloMid`) match with a `master_key` that guarantees `seat` can craft
    /// `(tier, artifact_key, enchantment_key)` when `craft_neutral` is called (either immediately
    /// or after measuring a baseline).
    pub fn with_immortal_for_neutral(
        picks: &[(Team, HeroId)],
        immortal_heroes: bool,
        seat: usize,
        tier: u8,
        artifact_key: &str,
        enchantment_key: Option<&str>,
    ) -> Self {
        let key = master_key_for_neutral(
            seat as u8,
            picks[seat].1,
            7,
            tier,
            item(artifact_key),
            enchantment_key.map(item),
            false,
        );
        Self::with_immortal_key(picks, immortal_heroes, 7, key)
    }

    /// Builds a Group C (`SoloMid`, no initial teleport) match and crafts `(tier, artifact_key)`
    /// strictly over wire `Order::CraftNeutral`.
    pub fn with_neutral_artifact_seeded(
        picks: &[(Team, HeroId)],
        seat: usize,
        tier: u8,
        artifact_key: &str,
        all_vision: bool,
    ) -> Self {
        let key = master_key_for_neutral(
            seat as u8,
            picks[seat].1,
            7,
            tier,
            item(artifact_key),
            None,
            false,
        );
        let mut w = Self::seeded_key(picks, true, all_vision, 7, key);
        w.craft_neutral(seat, tier, artifact_key, None);
        w.clear_facts();
        w
    }

    /// Crafts `(tier, artifact_key, enchantment_key)` on `seat` strictly via wire `Order::CraftNeutral`.
    pub fn craft_neutral(
        &mut self,
        seat: usize,
        tier: u8,
        artifact_key: &str,
        enchantment_key: Option<&str>,
    ) {
        self.step_mark = self.srv.checkpoint();
        self.srv.hero(self.seats[seat]).craft_neutral_item(
            tier,
            item(artifact_key),
            enchantment_key.map(item),
            false,
        );
    }

    pub fn clear_facts(&mut self) {
        self.fact_mark = self.srv.checkpoint();
    }

    pub fn all_facts(&self, seat: usize) -> Vec<EventKind> {
        self.srv
            .events_for(self.seats[seat])
            .since(self.fact_mark)
            .raw()
            .iter()
            .map(|e| e.kind.clone())
            .collect()
    }

    pub fn facts(&self, seat: usize) -> Vec<EventKind> {
        self.srv
            .events_for(self.seats[seat])
            .since(self.step_mark)
            .raw()
            .iter()
            .map(|e| e.kind.clone())
            .collect()
    }

    pub fn view(&self, seat: usize) -> &WorldView {
        self.srv.view_of(self.seats[seat]).as_view()
    }

    pub fn try_order_unit_reasons(
        &mut self,
        seat: usize,
        unit: Option<EntityId>,
        order: Order,
    ) -> Vec<RejectReason> {
        self.step_mark = self.srv.checkpoint();
        let issued = match unit {
            Some(id) => IssuedOrder::courier(id, order),
            None => IssuedOrder::hero(order),
        };
        let all = self.srv.step_seat_orders_raw(&[(self.seats[seat], issued)]);
        all.into_iter().nth(seat).unwrap_or_default()
    }

    pub fn try_order_reasons(&mut self, seat: usize, order: Order) -> Vec<RejectReason> {
        self.try_order_unit_reasons(seat, None, order)
    }

    pub fn try_order(&mut self, seat: usize, order: Order) -> bool {
        self.try_order_reasons(seat, order).is_empty()
    }

    #[track_caller]
    pub fn order(&mut self, seat: usize, order: Order) {
        let rej = self.try_order_reasons(seat, order);
        assert!(
            rej.is_empty(),
            "order {order:?} for seat {seat} was unexpectedly rejected: {rej:?}"
        );
    }

    #[track_caller]
    pub fn order_unit(&mut self, seat: usize, unit: EntityId, order: Order) {
        let rej = self.try_order_unit_reasons(seat, Some(unit), order);
        assert!(
            rej.is_empty(),
            "order {order:?} for seat {seat} unit {unit:?} was unexpectedly rejected: {rej:?}"
        );
    }

    pub fn cheat(&mut self, seat: usize, cheat: Cheat) {
        self.order(seat, Order::Cheat { cheat });
    }

    pub fn teleport(&mut self, seat: usize, at: Vec2) {
        self.cheat(seat, Cheat::Teleport { at });
        self.order(
            seat,
            Order::Move {
                target: Target::None,
            },
        );
    }

    pub fn place(&mut self, seat: usize, at: Vec2) {
        self.teleport(seat, at);
    }

    pub fn advance(&mut self, duration: Duration) {
        self.step_mark = self.srv.checkpoint();
        self.srv.advance(duration);
    }

    pub fn wait_until(
        &mut self,
        timeout: Duration,
        label: &str,
        pred: impl Fn(&TestServer) -> bool,
    ) {
        self.step_mark = self.srv.checkpoint();
        self.srv.wait_until(timeout, label, pred);
    }

    pub fn give(&mut self, seat: usize, key: &str) -> ItemSlot {
        let id = item(key);
        self.cheat(seat, Cheat::Item { item: id });
        self.advance(ms(33));
        self.find_item_slot_id(seat, id)
            .unwrap_or_else(|| panic!("item {key} not found in seat {seat} inventory"))
    }

    pub fn find_item_slot_id(&self, seat: usize, id: ItemId) -> Option<ItemSlot> {
        self.srv.view(self.seats[seat]).slot_of(id)
    }

    pub fn level_and_max(&mut self, seat: usize, extra_levels: u8) {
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
        self.advance(ms(33));
    }

    pub fn level_to(&mut self, seat: usize, target_level: u8) {
        let cur = self.hero(seat).level;
        if target_level > cur {
            self.cheat(
                seat,
                Cheat::Levels {
                    count: target_level - cur,
                },
            );
            self.advance(ms(33));
        }
    }

    pub fn prep(&mut self, seat: usize, at: Vec2, levels: u8, max_abilities: bool) {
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

    /// Learns every rank of `key` on `seat` strictly via wire `Cheat::LearnAbility` + `UnitView`.
    pub fn max_ability(&mut self, seat: usize, key: &str) {
        let slot = self.ability_slot(seat, key);
        let id = self.hero(seat).abilities[usize::from(slot.0)].id;
        let max_lvl = ability_def(id)
            .unwrap_or_else(|| panic!("unknown ability def for {key:?}"))
            .max_level;
        loop {
            let cur = self.hero(seat).abilities[usize::from(slot.0)].level;
            if cur.unwrap_or(0) >= max_lvl {
                break;
            }
            self.cheat(seat, Cheat::LearnAbility { slot: slot.0 });
        }
        self.advance(ms(33));
    }

    pub fn face_toward(&mut self, seat: usize, toward: Vec2) {
        self.srv.hero(self.seats[seat]).face_toward(toward);
    }

    pub fn face_seat(&mut self, seat: usize, other: usize) {
        let toward = self.hero(other).pos;
        self.face_toward(seat, toward);
    }

    pub fn hero(&self, seat: usize) -> &UnitView {
        self.srv.view(self.seats[seat]).as_view()
    }

    pub fn handle_as(&self, viewer_seat: usize, target_seat: usize) -> Option<EntityId> {
        if let Some(id) = self
            .srv
            .entity_of(self.seats[viewer_seat], self.seats[target_seat])
        {
            return Some(id);
        }
        // When an enemy hero has active illusions, `player.unit` is redacted from opposing views
        // to preserve illusion privacy; match the real hero by its exact position + hero id.
        let target = self.srv.try_view(self.seats[target_seat])?;
        self.view(viewer_seat)
            .units
            .iter()
            .find(|u| u.hero == target.hero && u.team == target.team && u.pos == target.pos)
            .map(|u| u.id)
    }

    pub fn hero_id_as_seen_by(&self, viewer_seat: usize, target_seat: usize) -> EntityId {
        self.handle_as(viewer_seat, target_seat)
            .expect("target handle in viewer snapshot")
    }

    pub fn handle_of_seat(&self, viewer: usize, target_seat: usize) -> EntityId {
        self.hero_id_as_seen_by(viewer, target_seat)
    }

    pub fn unit_as(&self, viewer_seat: usize, target_seat: usize) -> Option<&UnitView> {
        let handle = self.handle_as(viewer_seat, target_seat)?;
        self.view(viewer_seat).unit(handle)
    }

    pub fn hero_as(&self, viewer: usize, target_seat: usize) -> Option<&UnitView> {
        self.unit_as(viewer, target_seat)
    }

    pub fn is_alive(&self, seat: usize) -> bool {
        self.srv.is_alive(self.seats[seat])
    }

    pub fn is_night(&self, _seat: usize) -> bool {
        self.srv.is_night()
    }

    pub fn is_water(&self, seat: usize, pos: Vec2) -> bool {
        let statics = self.srv.session(self.seats[seat]).statics();
        let terrain = statics.terrain();
        statics
            .cell_of(pos)
            .is_some_and(|(cx, cy)| cell_is_water(terrain[cy * rules::GRID_CELLS + cx]))
    }

    pub fn ability_slot(&self, seat: usize, key: &str) -> AbilitySlot {
        ability_slot(self.hero(seat), key)
    }

    pub fn ability_id(&self, seat: usize, key: &str) -> AbilityId {
        let slot = self.ability_slot(seat, key);
        self.hero(seat).abilities[usize::from(slot.0)].id
    }

    pub fn ability_view(&self, seat: usize, ability_key: &str) -> bota_proto::AbilityView {
        let slot = self.ability_slot(seat, ability_key);
        self.hero(seat).abilities[usize::from(slot.0)]
    }

    pub fn has_effect(&self, seat: usize, which: impl EffectLookup) -> bool {
        let id = which.resolve();
        self.hero(seat).effects.iter().any(|e| e.id == id)
    }

    pub fn effect_view(
        &self,
        seat: usize,
        which: impl EffectLookup,
    ) -> Option<bota_proto::EffectView> {
        let id = which.resolve();
        self.hero(seat).effects.iter().find(|e| e.id == id).copied()
    }

    pub fn use_item(&mut self, seat: usize, key: &str, target: Target) {
        let slot = self
            .find_item_slot_id(seat, item(key))
            .unwrap_or_else(|| panic!("item {key} missing on seat {seat}"));
        self.order(seat, Order::Use { slot, target });
    }

    pub fn cast(&mut self, seat: usize, ability_key: &str, target: Target) {
        let slot = self.ability_slot(seat, ability_key);
        self.order(seat, Order::Cast { slot, target });
    }

    pub fn make_bh_shadow_walk(&mut self, seat: usize) {
        self.max_ability(seat, "bounty_hunter_wind_walk");
        let ww = self.ability_slot(seat, "bounty_hunter_wind_walk");
        self.order(
            seat,
            Order::Cast {
                slot: ww,
                target: Target::None,
            },
        );
        let sh = self.seats[seat];
        self.wait_until(secs(2.0), "Bounty Hunter Shadow Walk fade", |s| {
            s.view(sh).statuses.bits & StatusFlags::INVISIBLE != 0
        });
    }

    pub fn make_invisible(&mut self, seat: usize) {
        let slot = self.give(seat, "item_glimmer_cape");
        let self_h = self.hero(seat).id;
        self.order(
            seat,
            Order::Use {
                slot,
                target: Target::Unit(self_h),
            },
        );
        let sh = self.seats[seat];
        self.wait_until(secs(2.0), "Glimmer Cape invisibility fade", |s| {
            s.view(sh).statuses.bits & StatusFlags::INVISIBLE != 0
        });
    }
}

pub use bota_testkit::item;

pub fn item_id(key: &str) -> ItemId {
    item(key)
}

pub fn effect(key: &str) -> EffectId {
    bota_core::EFFECTS
        .iter()
        .find(|d| d.key == key)
        .unwrap_or_else(|| panic!("unknown effect key: {key}"))
        .id
}

pub fn ability_slot(unit: &UnitView, key: &str) -> AbilitySlot {
    unit.abilities
        .iter()
        .enumerate()
        .find_map(|(i, a)| {
            let def = ability_def(a.id)?;
            (def.key == key).then_some(AbilitySlot(i as u8))
        })
        .unwrap_or_else(|| {
            let keys: Vec<_> = unit
                .abilities
                .iter()
                .filter_map(|a| ability_def(a.id).map(|d| d.key))
                .collect();
            panic!("hero lacks ability {key}; has {keys:?}");
        })
}

pub fn item_slot(unit: &UnitView, key: &str) -> ItemSlot {
    let want = item(key);
    unit.items
        .iter()
        .enumerate()
        .find_map(|(i, slot)| slot.filter(|it| it.id == want).map(|_| ItemSlot(i as u8)))
        .unwrap_or_else(|| panic!("unit lacks item {key} in inventory"))
}

pub fn fixed_f64(f: Fixed) -> f64 {
    f64::from(f.raw) / 65536.0
}

pub fn assert_whole(actual: impl Into<f64> + Copy + std::fmt::Display, exact: f64, what: &str) {
    assert_eq!(
        actual.into(),
        exact.trunc(),
        "{what}: Dota's exact value is {exact:.3}"
    );
}

pub fn assert_float(actual: f64, expected: f64, what: &str) {
    assert!(
        (actual - expected).abs() < 1e-3,
        "{what}: got {actual}, expected {expected}"
    );
}

pub fn dist_2d(a: Vec2, b: Vec2) -> i32 {
    let dx = a.x.to_f32() - b.x.to_f32();
    let dy = a.y.to_f32() - b.y.to_f32();
    dx.hypot(dy).round() as i32
}

pub use bota_testkit::dist as dist_exact;
