//! Shared per-side opaque entity handle aliasing and disguise rotation.
//!
//! Both [`dotaoss_world::Match`] and [`super::SideProjector`] run this exact bijection and
//! ChaCha8 shuffle engine, seeded from an independent [`ProjectionKey`], so live team feeds
//! and projected replay feeds assign identical opaque handles without coupling to gameplay RNG.

use std::collections::BTreeMap;
use std::fmt;

use dotaoss_proto::{EntityId, MatchInfo, Order, ProjectileView, SlotOrder, Team, TetherView};

use crate::rules::TICKS_PER_SECOND;

/// The generation of every projected wire handle. Authoritative simulation handles never have
/// generation zero, so a projected name is never mistaken for an authoritative handle.
pub const NAME_GENERATION: u32 = 0;

/// What an unknown or expired side handle resolves to: generation zero, so no authoritative
/// entity, and every order naming it is refused as naming an unseen target.
pub const NOBODY: EntityId = EntityId::new(u32::MAX, 0);

/// Ticks a side handle outlives both its entity and the last tick the side was told of it
/// (e.g. an event may still name a unit that died while its projectile flew).
pub const KEPT_TICKS: u32 = 30 * TICKS_PER_SECOND;

/// How often handles past [`KEPT_TICKS`] are swept.
pub const SWEEP_TICKS: u32 = 64;

/// Playable team side (`Radiant` or `Dire`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Side {
    Radiant,
    Dire,
}

impl Side {
    /// Both playable sides in canonical `[Radiant, Dire]` order.
    pub const ALL: [Side; 2] = [Side::Radiant, Side::Dire];

    /// Dense `0..2` index (`Radiant = 0`, `Dire = 1`).
    #[inline]
    pub const fn index(self) -> usize {
        match self {
            Side::Radiant => 0,
            Side::Dire => 1,
        }
    }

    /// Corresponding protocol [`Team`].
    #[inline]
    pub const fn team(self) -> Team {
        match self {
            Side::Radiant => Team::Radiant,
            Side::Dire => Team::Dire,
        }
    }

    /// Convert a playable [`Team`] into a [`Side`].
    #[inline]
    pub const fn from_team(team: Team) -> Option<Self> {
        match team {
            Team::Radiant => Some(Side::Radiant),
            Team::Dire => Some(Side::Dire),
            Team::Neutral | Team::Demo => None,
        }
    }

    /// The opposing playable side.
    #[inline]
    pub const fn enemy(self) -> Self {
        match self {
            Side::Radiant => Side::Dire,
            Side::Dire => Side::Radiant,
        }
    }
}

impl From<Side> for Team {
    #[inline]
    fn from(side: Side) -> Self {
        side.team()
    }
}

/// 256-bit key controlling per-side opaque entity handle shuffling, independent of gameplay RNG.
///
/// Kept private while a match is live; redacts its bytes in [`fmt::Debug`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ProjectionKey([u8; 32]);

impl ProjectionKey {
    /// Construct a projection key directly from 32 secret bytes.
    #[inline]
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// Derive a deterministic projection key from a 64-bit seed.
    pub fn from_seed(seed: u64) -> Self {
        let mut state = seed ^ 0xA076_1D64_78BD_642F;
        let mut bytes = [0u8; 32];
        for chunk in bytes.as_chunks_mut::<8>().0 {
            *chunk = splitmix64(&mut state).to_le_bytes();
        }
        Self(bytes)
    }

    /// Derive a deterministic replay-default projection key from public [`MatchInfo`] when the
    /// live match's private [`ProjectionKey`] is not stored alongside a `.drp` file.
    pub fn from_match_info(info: &MatchInfo) -> Self {
        let mut mix = info.match_id.wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ u64::from(info.map.0)
            ^ (u64::from(info.rules.pregame_ticks.count()) << 16);
        for pick in &info.picks {
            mix =
                mix.rotate_left(7) ^ (u64::from(pick.slot.index()) << 16) ^ u64::from(pick.hero.0);
        }
        Self::from_seed(mix)
    }

    #[inline]
    pub(crate) const fn words(&self) -> [u32; 8] {
        [
            u32::from_le_bytes([self.0[0], self.0[1], self.0[2], self.0[3]]),
            u32::from_le_bytes([self.0[4], self.0[5], self.0[6], self.0[7]]),
            u32::from_le_bytes([self.0[8], self.0[9], self.0[10], self.0[11]]),
            u32::from_le_bytes([self.0[12], self.0[13], self.0[14], self.0[15]]),
            u32::from_le_bytes([self.0[16], self.0[17], self.0[18], self.0[19]]),
            u32::from_le_bytes([self.0[20], self.0[21], self.0[22], self.0[23]]),
            u32::from_le_bytes([self.0[24], self.0[25], self.0[26], self.0[27]]),
            u32::from_le_bytes([self.0[28], self.0[29], self.0[30], self.0[31]]),
        ]
    }
}

impl fmt::Debug for ProjectionKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ProjectionKey(\"[redacted]\")")
    }
}

fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Pure-Rust deterministic ChaCha8 stream keyed by `(ProjectionKey, Team)`.
///
/// Identical across 64-bit native and `wasm32`, zero external dependencies, zero heap
/// allocations, and cryptographically independent across teams and matches.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct AliasStream {
    key: [u32; 8],
    nonce: [u32; 2],
    counter: u64,
    block: [u32; 16],
    word_idx: usize,
}

impl fmt::Debug for AliasStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AliasStream")
            .field("counter", &self.counter)
            .field("word_idx", &self.word_idx)
            .finish()
    }
}

impl AliasStream {
    pub(crate) fn new(key: ProjectionKey, team: Team) -> Self {
        let domain = match team {
            Team::Radiant => 0x5241_4449u32,
            Team::Dire => 0x4449_5245u32,
            Team::Neutral => 0x4E45_5554u32,
            Team::Demo => 0x4445_4D4Fu32,
        };
        Self {
            key: key.words(),
            nonce: [domain, 0x5052_4F4Au32],
            counter: 0,
            block: [0u32; 16],
            word_idx: 16,
        }
    }

    #[inline]
    fn next_u32(&mut self) -> u32 {
        if self.word_idx >= 16 {
            self.refill();
        }
        let value = self.block[self.word_idx];
        self.word_idx += 1;
        value
    }

    /// Unbiased uniform draw in `0..bound` (Lemire's fast range / rejection sampling).
    pub(crate) fn below(&mut self, bound: u32) -> u32 {
        if bound <= 1 {
            return 0;
        }
        let threshold = bound.wrapping_neg() % bound;
        loop {
            let draw = self.next_u32();
            let prod = u64::from(draw) * u64::from(bound);
            if (prod as u32) >= threshold {
                return (prod >> 32) as u32;
            }
        }
    }

    fn refill(&mut self) {
        const SIGMA: [u32; 4] = [0x6170_7865, 0x3320_646E, 0x7962_2D32, 0x6B20_6574];
        let mut s = [
            SIGMA[0],
            SIGMA[1],
            SIGMA[2],
            SIGMA[3],
            self.key[0],
            self.key[1],
            self.key[2],
            self.key[3],
            self.key[4],
            self.key[5],
            self.key[6],
            self.key[7],
            self.counter as u32,
            (self.counter >> 32) as u32,
            self.nonce[0],
            self.nonce[1],
        ];
        let initial = s;
        for _ in 0..4 {
            quarter_round(&mut s, 0, 4, 8, 12);
            quarter_round(&mut s, 1, 5, 9, 13);
            quarter_round(&mut s, 2, 6, 10, 14);
            quarter_round(&mut s, 3, 7, 11, 15);
            quarter_round(&mut s, 0, 5, 10, 15);
            quarter_round(&mut s, 1, 6, 11, 12);
            quarter_round(&mut s, 2, 7, 8, 13);
            quarter_round(&mut s, 3, 4, 9, 14);
        }
        for i in 0..16 {
            self.block[i] = s[i].wrapping_add(initial[i]);
        }
        self.counter = self.counter.wrapping_add(1);
        self.word_idx = 0;
    }
}

#[inline]
fn quarter_round(s: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize) {
    s[a] = s[a].wrapping_add(s[b]);
    s[d] = (s[d] ^ s[a]).rotate_left(16);
    s[c] = s[c].wrapping_add(s[d]);
    s[b] = (s[b] ^ s[c]).rotate_left(12);
    s[a] = s[a].wrapping_add(s[b]);
    s[d] = (s[d] ^ s[a]).rotate_left(8);
    s[c] = s[c].wrapping_add(s[d]);
    s[b] = (s[b] ^ s[c]).rotate_left(7);
}

/// A hero with standing illusions or an active Mischief disguise on the current tick.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisguiseGroup {
    pub team: Team,
    pub hero: EntityId,
    pub illusions: Vec<EntityId>,
    pub newest: u32,
    pub mischief: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MaskedHero {
    pub(crate) hero: EntityId,
    pub(crate) illusion_exposed: bool,
    pub(crate) mischief_exposed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Given {
    pub(crate) name: u32,
    pub(crate) named: u32,
    pub(crate) told: u32,
}

/// One side's opaque handle bijection and disguise state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SideHandles {
    team: Team,
    founding: u32,
    given: BTreeMap<EntityId, Given>,
    behind: BTreeMap<u32, EntityId>,
    next: u32,
    order: AliasStream,
    fresh: Vec<EntityId>,
    masked: Vec<MaskedHero>,
    prev_masked: Vec<MaskedHero>,
    visible_disguise_illusions: Vec<(EntityId, Vec<EntityId>)>,
    exposed_disguise_bodies: Vec<EntityId>,
    prev_exposed_disguise_bodies: Vec<EntityId>,
    exposed_disguised_heroes: Vec<EntityId>,
}

impl SideHandles {
    /// Start a fresh alias table for `team` seeded by `key` with founding slot bound `founding`.
    pub fn new(team: Team, key: ProjectionKey, founding: u32) -> Self {
        Self {
            team,
            founding,
            given: BTreeMap::new(),
            behind: BTreeMap::new(),
            next: 0,
            order: AliasStream::new(key, team),
            fresh: Vec::new(),
            masked: Vec::new(),
            prev_masked: Vec::new(),
            visible_disguise_illusions: Vec::new(),
            exposed_disguise_bodies: Vec::new(),
            prev_exposed_disguise_bodies: Vec::new(),
            exposed_disguised_heroes: Vec::new(),
        }
    }

    #[inline]
    pub const fn team(&self) -> Team {
        self.team
    }

    #[inline]
    pub const fn founding(&self) -> u32 {
        self.founding
    }

    #[inline]
    pub fn set_founding(&mut self, founding: u32) {
        self.founding = founding;
    }

    /// Snapshot counters `(next_handle, known_handles, disguised_heroes)`.
    #[inline]
    pub fn counters(&self) -> (u32, usize, usize) {
        (self.next, self.given.len(), self.masked.len())
    }

    /// Read-only lookup of the side handle already assigned to authoritative `entity` (never mints).
    #[inline]
    pub fn name_of(&self, entity: EntityId) -> Option<EntityId> {
        let given = self.given.get(&entity)?;
        Some(projected_name(given.name))
    }

    /// Strictly read-only reverse lookup: authoritative `EntityId` behind `side_handle`, or `None`.
    #[inline]
    pub fn resolve_visible(&self, side_handle: EntityId) -> Option<EntityId> {
        if side_handle.generation() != NAME_GENERATION {
            return None;
        }
        self.behind.get(&side_handle.index()).copied()
    }

    /// Reverse lookup for incoming wire orders/lines: authoritative `EntityId` or [`NOBODY`].
    #[inline]
    pub fn resolve(&self, side_handle: EntityId) -> EntityId {
        self.resolve_visible(side_handle).unwrap_or(NOBODY)
    }

    /// Translate an incoming `(unit, order)` from this side's handles into authoritative handles.
    pub fn translate_incoming_order(
        &self,
        mut unit: Option<EntityId>,
        mut order: Order,
    ) -> (Option<EntityId>, Order) {
        let mut behind = |id: &mut EntityId| *id = self.resolve(*id);
        unit.iter_mut().for_each(&mut behind);
        order.visit_ids(&mut behind);
        (unit, order)
    }

    /// Translate an incoming `(unit, cheat)` from this side's handles into authoritative handles.
    pub fn translate_incoming_cheat(
        &self,
        mut unit: Option<EntityId>,
        mut cheat: dotaoss_proto::Cheat,
    ) -> (Option<EntityId>, dotaoss_proto::Cheat) {
        let mut behind = |id: &mut EntityId| *id = self.resolve(*id);
        unit.iter_mut().for_each(&mut behind);
        cheat.visit_ids(&mut behind);
        (unit, cheat)
    }

    /// Translate an incoming chat line from this side's handles into authoritative handles.
    pub fn translate_incoming_line(&self, line: &mut dotaoss_proto::Line) {
        line.visit_ids(&mut |id: &mut EntityId| *id = self.resolve(*id));
    }

    /// Visible disguising illusions standing for opposing `hero` on the last projected tick.
    pub fn illusions_of(&self, hero: EntityId) -> &[EntityId] {
        self.visible_disguise_illusions
            .iter()
            .find(|(h, _)| *h == hero)
            .map_or(&[], |(_, illusions)| illusions.as_slice())
    }

    /// Opposing bodies belonging to a disguise group that this side has seen.
    #[inline]
    pub fn exposed_disguise_bodies(&self) -> &[EntityId] {
        &self.exposed_disguise_bodies
    }

    /// Opposing bodies belonging to a disguise group that this side had seen on the prior tick.
    #[inline]
    pub fn prev_exposed_disguise_bodies(&self) -> &[EntityId] {
        &self.prev_exposed_disguise_bodies
    }

    /// Opposing heroes whose active disguise (illusion or Mischief) this side has seen.
    #[inline]
    pub fn exposed_disguised_heroes(&self) -> &[EntityId] {
        &self.exposed_disguised_heroes
    }

    /// Whether `raw` belongs to an opposing disguise group this side has seen on the current tick.
    #[inline]
    pub fn is_exposed_disguise_body(&self, raw: EntityId) -> bool {
        self.exposed_disguise_bodies.binary_search(&raw).is_ok()
    }

    /// Whether `raw` belonged to an opposing disguise group this side had seen on the prior tick.
    #[inline]
    pub fn was_exposed_disguise_body(&self, raw: EntityId) -> bool {
        self.prev_exposed_disguise_bodies
            .binary_search(&raw)
            .is_ok()
    }

    /// Whether `raw` is an opposing hero whose active disguise this side has seen.
    #[inline]
    pub fn is_exposed_disguised_hero(&self, raw: EntityId) -> bool {
        self.exposed_disguised_heroes.binary_search(&raw).is_ok()
    }

    /// Whether `raw` is an opposing hero whose active Mischief disguise this side has seen.
    #[inline]
    pub fn is_exposed_mischief(&self, raw: EntityId) -> bool {
        self.masked
            .iter()
            .any(|m| m.hero == raw && m.mischief_exposed)
    }

    /// The tick at which the currently projected wire handle `projected_id` was assigned.
    #[inline]
    pub fn named_tick_of(&self, projected_id: EntityId) -> Option<u32> {
        let raw = self.resolve_visible(projected_id)?;
        Some(self.given.get(&raw)?.named)
    }

    /// Scrubs `source` on opposing projectiles whose thrower's current handle was assigned strictly
    /// after the projectile was first named (e.g. a missile already in flight when its thrower
    /// split and rotated handles), or whose thrower belongs to an exposed disguise group and the
    /// projectile carries a spell or item inflictor (e.g. bounces and delayed secondary waves).
    pub fn scrub_stale_projectile_sources(&self, projectiles: &mut [ProjectileView]) {
        for shot in projectiles {
            if shot.team != self.team
                && let Some(src) = shot.source
                && let Some(raw_src) = self.resolve_visible(src)
            {
                let stale = self
                    .named_tick_of(shot.id)
                    .zip(self.named_tick_of(src))
                    .is_some_and(|(proj_named, src_named)| src_named > proj_named);
                if stale || (shot.inflictor.is_some() && self.is_exposed_disguise_body(raw_src)) {
                    shot.source = None;
                }
            }
        }
    }

    /// Scrubs `source` on tethers whose thrower's current handle was assigned strictly after the
    /// tether was first named.
    pub fn scrub_stale_tether_sources(&self, tethers: &mut [TetherView]) {
        for tether in tethers {
            if let Some(src) = tether.source
                && let (Some(tether_named), Some(src_named)) =
                    (self.named_tick_of(tether.id), self.named_tick_of(src))
                && src_named > tether_named
            {
                tether.source = None;
            }
        }
    }

    /// Scrubs `EffectView.caster` (in raw authoritative handles, before [`Self::rename`]) whenever
    /// the caster belongs to an opposing disguise group this side has seen, or when an opposing
    /// unit is its own effect source (so self-auras and self-buffs never distinguish a lone hero
    /// from a lone illusion).
    pub fn scrub_disguised_effect_casters(&self, units: &mut [dotaoss_proto::UnitView]) {
        for unit in units {
            let opposing_unit = unit.team != self.team;
            for effect in &mut unit.effects {
                if let Some(caster) = effect.caster
                    && (self.is_exposed_disguise_body(caster)
                        || (opposing_unit && caster == unit.id))
                {
                    effect.caster = None;
                }
            }
        }
    }

    /// Drop aliases for entities that are gone and have not been told for [`KEPT_TICKS`].
    pub fn sweep(&mut self, tick: u32, is_alive: impl Fn(EntityId) -> bool) {
        let behind = &mut self.behind;
        self.given.retain(|entity, given| {
            let keep = is_alive(*entity) || tick.saturating_sub(given.told) < KEPT_TICKS;
            if !keep {
                behind.remove(&given.name);
            }
            keep
        });
    }

    /// Rotate opposing hero/illusion handles whenever a disguise is exposed or ends out of sight.
    /// Hidden illusions never rotate a continuously visible hero's handle.
    pub fn unmask(&mut self, disguised: &[DisguiseGroup], shows: impl Fn(EntityId) -> bool) {
        core::mem::swap(&mut self.prev_masked, &mut self.masked);
        self.masked.clear();
        self.visible_disguise_illusions.clear();
        core::mem::swap(
            &mut self.prev_exposed_disguise_bodies,
            &mut self.exposed_disguise_bodies,
        );
        self.exposed_disguise_bodies.clear();
        self.exposed_disguised_heroes.clear();
        let team = self.team;
        for i in 0..self.prev_masked.len() {
            let prev = self.prev_masked[i];
            if disguised.iter().all(|disguise| disguise.hero != prev.hero)
                && (prev.mischief_exposed || (prev.illusion_exposed && !shows(prev.hero)))
            {
                self.forget_handle(&prev.hero);
            }
        }
        for disguise in disguised.iter().filter(|disguise| disguise.team != team) {
            let prev = self
                .prev_masked
                .iter()
                .find(|m| m.hero == disguise.hero)
                .copied();
            let sees_hero = shows(disguise.hero);
            let visible_illusions: Vec<EntityId> = disguise
                .illusions
                .iter()
                .copied()
                .filter(|&id| shows(id))
                .collect();
            let sees_illusion = !visible_illusions.is_empty();
            if sees_illusion {
                self.visible_disguise_illusions
                    .push((disguise.hero, visible_illusions));
            }
            let prev_illusion = prev.is_some_and(|m| m.illusion_exposed);
            let prev_mischief = prev.is_some_and(|m| m.mischief_exposed);
            let illusion_exposed =
                !disguise.illusions.is_empty() && (prev_illusion || sees_illusion);
            let mischief_exposed = disguise.mischief && (prev_mischief || sees_hero);
            self.masked.push(MaskedHero {
                hero: disguise.hero,
                illusion_exposed,
                mischief_exposed,
            });
            if illusion_exposed || mischief_exposed {
                self.exposed_disguised_heroes.push(disguise.hero);
                self.exposed_disguise_bodies.push(disguise.hero);
                self.exposed_disguise_bodies
                    .extend(disguise.illusions.iter().copied());
            }
            if (disguise.mischief && sees_hero && !prev_mischief)
                || (!disguise.mischief && prev_mischief)
                || (prev_illusion && disguise.illusions.is_empty() && !sees_hero)
            {
                self.forget_handle(&disguise.hero);
            }
            if sees_illusion {
                for entity in core::iter::once(&disguise.hero).chain(&disguise.illusions) {
                    if self
                        .given
                        .get(entity)
                        .is_some_and(|given| given.named < disguise.newest)
                    {
                        self.forget_handle(entity);
                    }
                }
            }
        }
        if !self.exposed_disguise_bodies.is_empty() {
            self.exposed_disguise_bodies.sort_unstable();
            self.exposed_disguise_bodies.dedup();
        }
        if !self.exposed_disguised_heroes.is_empty() {
            self.exposed_disguised_heroes.sort_unstable();
            self.exposed_disguised_heroes.dedup();
        }
    }

    /// Assign opaque side handles to every unseen entity visited by `visit`, naming founding
    /// entities in slot order and shuffling all later or exposed-disguised handles with ChaCha8.
    pub fn rename(&mut self, tick: u32, mut visit: impl FnMut(&mut dyn FnMut(&mut EntityId))) {
        self.fresh.clear();
        visit(&mut |id: &mut EntityId| {
            if !self.given.contains_key(id) {
                self.fresh.push(*id);
            }
        });
        let founding = self.founding;
        let masked = &self.masked;
        let set_up = |id: &EntityId| {
            id.index() < founding
                && id.generation() == 1
                && masked
                    .iter()
                    .all(|m| m.hero != *id || (!m.illusion_exposed && !m.mischief_exposed))
        };
        self.fresh.sort_unstable_by_key(|id| (!set_up(id), *id));
        self.fresh.dedup();
        let since = self.fresh.partition_point(set_up);
        let later = &mut self.fresh[since..];
        for last in (1..later.len()).rev() {
            let pick = self.order.below(last as u32 + 1) as usize;
            later.swap(last, pick);
        }
        for entity in self.fresh.drain(..) {
            let fresh = self.next;
            self.next = fresh.saturating_add(1);
            self.given.insert(
                entity,
                Given {
                    name: fresh,
                    named: tick,
                    told: tick,
                },
            );
            self.behind.insert(fresh, entity);
        }
        visit(&mut |id: &mut EntityId| {
            if let Some(given) = self.given.get_mut(id) {
                given.told = tick;
                *id = projected_name(given.name);
            }
        });
    }

    /// Strictly read-only order remapping for a single seat (never mints new handles).
    /// Orders naming an entity not known/visible to this side are dropped.
    pub fn remap_seat_orders_into(
        &self,
        seat: dotaoss_proto::SlotId,
        orders: &[SlotOrder],
        is_visible: impl Fn(EntityId) -> bool,
        out: &mut Vec<SlotOrder>,
    ) {
        out.clear();
        for order in orders.iter().filter(|o| o.slot == seat) {
            let mut remapped = order.clone();
            let mut known = true;
            remapped.visit_ids(&mut |id| {
                if is_visible(*id)
                    && let Some(local) = self.name_of(*id)
                {
                    *id = local;
                } else {
                    known = false;
                }
            });
            if known {
                out.push(remapped);
            }
        }
    }

    fn forget_handle(&mut self, entity: &EntityId) {
        if let Some(given) = self.given.remove(entity) {
            self.behind.remove(&given.name);
        }
    }
}

/// Format an internal monotonic index as a projected wire handle (`generation = 0`).
#[inline]
pub const fn projected_name(idx: u32) -> EntityId {
    EntityId::new(idx, NAME_GENERATION)
}
