//! Bounded observations derived exclusively from a seat's projected stream.
use crate::{
    ActivityClock, BotSession, DirectionHistory, EntityTrack, ItemUseObservation, OrderRefusal,
    OwnerUpgrades, RecentDamage, TeamMemory, VelocityEstimate,
    bot_actions::{BotActionImpact, BotActionView},
};
use dotaoss_proto::{
    AbilityView, Audience, Body, EntityId, EventKind, HeroId, Inflictor, ItemSlot, ItemView, Kit,
    PingAt, PingKind, SlotId, Speaker, StockView, TalentView, Team, UnitView, Vec2,
};

const MAX_SNAPSHOT_BYTES: usize = 4 << 20;
pub const MAX_HANDLES: usize = 8192;
pub const NEUTRAL_ENCHANTMENT_SLOT: u8 = 17;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemoryError(pub &'static str);

impl std::fmt::Display for MemoryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for MemoryError {}

pub fn validate_team_size(count: usize) -> Result<(), MemoryError> {
    if count > 5 {
        return Err(MemoryError(
            "bot API supports at most five players per side",
        ));
    }
    Ok(())
}

#[derive(Debug, PartialEq)]
pub struct Player {
    pub slot: SlotId,
    pub team: Team,
    pub hero: HeroId,
    pub level: u8,
    /// Experience gathered over the whole match, on the terms of `level`.
    pub xp: i32,
    pub deaths: u16,
    pub kills: u16,
    pub assists: u16,
    /// Absent for the opposing team.
    pub creep_score: Option<dotaoss_proto::CreepScore>,
    pub last_seen: Option<(u32, dotaoss_proto::Vec2)>,
    pub statistics: Option<UnitStatistics>,
    pub unit: Option<EntityId>,
    /// The seat's courier, where it was last seen, and its collision bound, kept while it lies
    /// dead: a courier is the same unit when it stands again. Own side only.
    pub courier: Option<(EntityId, dotaoss_proto::Vec2, dotaoss_proto::Fixed)>,
    pub gold: Option<i32>,
    pub net_worth: Option<i32>,
    pub kit: Option<Kit>,
    pub stash: Option<Vec<Option<ItemView>>>,
    /// The seat's fallen courier bag as told by the view while the courier lies dead. Own side only.
    pub courier_bag: Option<Vec<Option<ItemView>>>,
    pub respawn_left: u32,
    /// The seat's buyback, as its own side is told it.
    pub buyback: Option<dotaoss_proto::BuybackView>,
    pub scepter_active: Option<bool>,
    pub upgrades: Option<dotaoss_proto::HeroUpgrades>,
}

impl Player {
    pub fn owner_upgrades(&self, talents: &[TalentView]) -> OwnerUpgrades {
        OwnerUpgrades {
            scepter_active: self.scepter_active,
            upgrades: self.upgrades,
            talents: talents
                .iter()
                .find(|row| row.slot == self.slot)
                .map(|row| row.learned),
        }
    }
}

/// Scalar statistics received for a body; no inventory, effects or new hidden state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UnitStatistics {
    pub max_hp: i32,
    pub mana: i32,
    pub max_mana: i32,
    pub hp_regen: dotaoss_proto::Fixed,
    pub mana_regen: dotaoss_proto::Fixed,
    pub armor: dotaoss_proto::Fixed,
    pub attack_damage: i32,
    pub attack_range: dotaoss_proto::Fixed,
    pub attack_time: u32,
    pub attack_point: u32,
    /// The attack speed the server times with, its fraction included.
    pub attack_speed: dotaoss_proto::Fixed,
    pub move_speed: dotaoss_proto::Fixed,
    pub bound: dotaoss_proto::Fixed,
    pub evasion: dotaoss_proto::Fixed,
    pub facing: dotaoss_proto::Angle,
    pub attributes: dotaoss_proto::Attributes,
    pub primary: Option<dotaoss_proto::Attribute>,
}

impl From<&UnitView> for UnitStatistics {
    fn from(unit: &UnitView) -> Self {
        Self {
            max_hp: unit.max_hp,
            mana: unit.mana,
            max_mana: unit.max_mana,
            hp_regen: unit.hp_regen,
            mana_regen: unit.mana_regen,
            armor: unit.armor,
            attack_damage: unit.attack_damage,
            attack_range: unit.attack_range,
            attack_time: unit.attack_time.millis(),
            attack_point: unit.attack_point.millis(),
            attack_speed: dotaoss_core::exact_attack_speed(unit),
            move_speed: unit.move_speed,
            bound: unit.bound,
            evasion: unit.evasion,
            facing: unit.facing,
            attributes: unit.attributes,
            primary: unit.primary,
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct KnownUnit {
    pub unit: UnitView,
    pub visible: bool,
    pub last_visible: (u32, dotaoss_proto::Vec2),
    pub velocity: Option<VelocityEstimate>,
    pub activity: ActivityClock,
    pub recent_damage: RecentDamage,
    pub attack_target: Option<EntityId>,
    pub last_attack_at: Option<u32>,
    pub damage_dealt_at: Option<u32>,
    pub last_item_use: Option<ItemUseObservation>,
    pub direction_history: DirectionHistory,
    pub offensive_power: f64,
    /// Bitmask of seats permitted to order this unit according to `Facts::controls`.
    pub controlled_by: u16,
}

impl KnownUnit {
    /// Whether `slot` may order this unit according to `Facts::controls`.
    pub const fn controlled_by(&self, slot: SlotId) -> bool {
        match 1u16.checked_shl(slot.index() as u32) {
            Some(bit) => self.controlled_by & bit != 0,
            None => false,
        }
    }
}

/// The latest ping a teammate's seat made, as this seat heard it.
#[derive(Debug, PartialEq)]
pub struct HeardPing {
    pub from: SlotId,
    /// The tick the sender was watching when it spoke.
    pub tick: u32,
    pub normal: bool,
    /// Where it points; none for a ping at a unit the session no longer tracks.
    pub at: Option<dotaoss_proto::Vec2>,
}

#[derive(Debug, PartialEq)]
pub struct AttackFact {
    pub tick: u32,
    pub source: EntityId,
    pub target: Option<EntityId>,
}

#[derive(Clone, Copy)]
pub struct PendingOnce {
    pub source: EntityId,
    pub target: EntityId,
    pub tick: u32,
    pub launched: bool,
    /// Native policy requests expire; explicit script requests have no host lease.
    pub expires_at: Option<u32>,
}

pub struct Snapshot {
    pub ended: Option<dotaoss_client_sdk::SessionEnd>,
    pub statics: std::sync::Arc<dotaoss_client_sdk::MatchStatic>,
    pub felled_trees: Vec<u32>,
    pub planted_trees: Vec<dotaoss_proto::PlantedTreeView>,
    pub team: Team,
    pub tick: u32,
    pub game_tick: u32,
    pub day_tick: u32,
    pub time_of_day_override: Option<dotaoss_proto::TimeOfDayOverride>,
    pub horn: u32,
    pub map: &'static dotaoss_core::MapDef,
    pub players: Vec<Player>,
    pub units: Vec<KnownUnit>,
    pub talents: Vec<TalentView>,
    pub stock: Vec<StockView>,
    pub catalogue: dotaoss_core::Catalogue,
    pub glyph_cooldown: Option<u32>,
    pub attacks: Vec<AttackFact>,
    pub workshop_events: Vec<Observed>,
    pub workshop_castability: Vec<(EntityId, dotaoss_proto::WorkshopCastability)>,
    pub action_impacts: Vec<BotActionImpact>,
    pub refusals: Vec<OrderRefusal>,
    pub projectiles: Vec<dotaoss_proto::ProjectileView>,
    /// Observed velocity (world units/sec) for visible non-homing projectiles, sorted by id.
    pub linear_velocities: Vec<(EntityId, [f64; 2])>,
    pub teleports: Vec<dotaoss_proto::TeleportView>,
    /// At most one per teammate seat.
    pub pings: Vec<HeardPing>,
    pub runes: Vec<dotaoss_proto::RuneView>,
    pub loot: Vec<dotaoss_proto::LootView>,
    pub lairs: Vec<dotaoss_proto::LairView>,
    pub ground_zones: Vec<dotaoss_proto::GroundZoneView>,
    pub lane_fronts: std::cell::Cell<[Option<f64>; 12]>,
}

impl Snapshot {
    pub fn tick_rate(&self) -> dotaoss_proto::TickRate {
        self.statics.schedule().tick_rate()
    }

    /// The authoritative match rules for this match.
    pub fn rules(&self) -> dotaoss_proto::MatchRules {
        self.statics.metadata().rules
    }

    pub fn base_thinkers(
        &self,
    ) -> impl Iterator<Item = (dotaoss_proto::Vec2, dotaoss_proto::Fixed)> + '_ {
        dotaoss_core::active_base_blockers(self.map, &self.rules())
            .iter()
            .filter(move |blocker| blocker.team == self.team)
            .flat_map(|blocker| blocker.bodies().map(move |(pos, _)| (pos, blocker.height)))
    }

    /// The tracked unit of this id. Units are in id order, as the session tracks them.
    pub fn known_unit(&self, id: EntityId) -> Option<&KnownUnit> {
        let at = self
            .units
            .binary_search_by_key(&id, |known| known.unit.id)
            .ok()?;
        Some(&self.units[at])
    }

    pub fn player(&self, id: EntityId) -> Option<&Player> {
        self.players.iter().find(|player| player.unit == Some(id))
    }

    pub fn unit(&self, id: EntityId) -> Option<&UnitView> {
        Some(&self.known_unit(id)?.unit)
    }

    pub fn ability_book(&self, id: EntityId) -> Option<&[AbilityView]> {
        self.player(id)
            .and_then(|player| player.kit.as_ref())
            .map(|kit| kit.abilities.as_slice())
            .or_else(|| self.unit(id).map(|unit| unit.abilities.as_slice()))
    }

    pub fn item(&self, id: EntityId, slot: u8, workshop: bool) -> Option<ItemView> {
        Self::item_on(self.player(id), self.unit(id), slot, workshop)
    }

    pub fn item_on(
        player: Option<&Player>,
        unit: Option<&UnitView>,
        slot: u8,
        workshop: bool,
    ) -> Option<ItemView> {
        let kit = player.and_then(|player| player.kit.as_ref());
        match usize::from(slot) {
            index @ 0..=8 => kit
                .map(|kit| kit.items.as_slice())
                .or_else(|| unit.map(|unit| unit.items.as_slice()))?
                .get(index)
                .copied()
                .flatten(),
            index @ 9..=14 => player?.stash.as_ref()?.get(index - 9).copied().flatten(),
            index if index == usize::from(ItemSlot::TOWN_PORTAL.index()) => kit
                .map(|kit| &kit.town_portal)
                .or_else(|| unit.map(|unit| &unit.town_portal))?
                .to_owned(),
            _ if slot == ItemSlot::NEUTRAL.index()
                || workshop && slot == NEUTRAL_ENCHANTMENT_SLOT =>
            {
                let owner = player.map(|player| player.slot).or_else(|| unit?.owner)?;
                let equipment = kit.and_then(|kit| kit.neutral).or_else(|| unit?.neutral)?;
                if !workshop {
                    equipment.mana_cost()?;
                }
                if slot == ItemSlot::NEUTRAL.index() {
                    return dotaoss_client_sdk::neutral_as_item(equipment, owner);
                }
                let enchantment = equipment.enchantment?;
                let passive = dotaoss_proto::NeutralEquipmentView {
                    artifact: Some(enchantment.item),
                    enchantment: None,
                    own: Some(dotaoss_proto::OwnNeutralView::default()),
                };
                let item = dotaoss_client_sdk::neutral_as_item(passive, owner)?;
                Some(ItemView {
                    level: enchantment.level,
                    ..item
                })
            }
            _ => None,
        }
    }

    #[expect(
        clippy::float_arithmetic,
        reason = "Dota publishes a smoothed attack estimate to Lua"
    )]
    pub fn smooth_offensive_power(&mut self, previous: Option<&Self>) {
        let rate = u64::from(self.tick_rate().per_second());
        let samples_at = |tick: u32| u64::from(tick) * 3 / rate;
        let mut samples = samples_at(self.tick)
            .saturating_sub(previous.map_or(0, |snapshot| samples_at(snapshot.tick)));
        // Compute (9/10)^samples in integer fixed point, rounding each product to the
        // nearest multiple of 2^-53. Both the final integer and the scale fit exactly in f64.
        const SCALE: u128 = 1 << 53;
        let multiply = |a, b| (a * b + SCALE / 2) / SCALE;
        let mut factor = (9 * SCALE + 5) / 10;
        let mut retained = SCALE;
        while samples != 0 {
            if samples & 1 != 0 {
                retained = multiply(retained, factor);
            }
            samples >>= 1;
            factor = multiply(factor, factor);
        }
        let retained = retained as f64 / SCALE as f64;
        for known in &mut self.units {
            let unit = &known.unit;
            let old = previous.and_then(|snapshot| snapshot.known_unit(unit.id));
            let previous_power = old.map_or(0.0, |known| known.offensive_power);
            let power = 4_000.0 * f64::from(unit.attack_damage.max(0))
                / f64::from(unit.attack_time.millis().max(1));
            known.offensive_power = previous_power * retained + power * (1.0 - retained);
        }
    }

    pub fn capture(session: &BotSession) -> Result<Self, MemoryError> {
        Self::capture_team_reusing(&[session], None)
    }

    pub fn capture_team(sessions: &[&BotSession]) -> Result<Self, MemoryError> {
        Self::capture_team_reusing(sessions, None)
    }

    /// [`capture`](Self::capture) in the memory of a snapshot that is no longer needed: a host that
    /// hands back the one of the turn before takes new memory only when the match outgrows it.
    pub fn capture_reusing(
        session: &BotSession,
        retired: Option<Self>,
    ) -> Result<Self, MemoryError> {
        Self::capture_team_reusing(&[session], retired)
    }

    /// Validates that `sessions` belong to one side, one match, and one tick and fit within
    /// snapshot storage limits, returning the shared [`TeamMemory`], tick, and terminal state.
    pub fn validate_team_memory<'a>(
        sessions: &'a [&'a BotSession],
    ) -> Result<
        (
            &'a std::sync::Arc<TeamMemory>,
            u32,
            Option<dotaoss_client_sdk::SessionEnd>,
        ),
        MemoryError,
    > {
        let session = *sessions
            .first()
            .ok_or(MemoryError("a current view is required"))?;
        let memory = session
            .team_memory()
            .ok_or(MemoryError("a current view is required"))?;
        let view = memory
            .view()
            .ok_or(MemoryError("a current view is required"))?;
        for other in &sessions[1..] {
            if other.team() != session.team()
                || !same_match(other.statics(), session.statics())
                || other.current().map(|v| v.tick) != Some(view.tick)
            {
                return Err(MemoryError(
                    "team sessions must share team, match, and tick",
                ));
            }
        }
        let refusal_count: usize = sessions.iter().map(|s| s.refusals().len()).sum();
        validate_memory_capture(memory, view, refusal_count)?;
        Ok((memory, view.tick.index(), session.ended()))
    }

    /// Captures one team snapshot directly from a shared [`TeamMemory`] and per-seat refusals,
    /// reusing `retired`'s allocations when supplied.
    pub fn capture_memory_reusing(
        memory: &TeamMemory,
        team: Team,
        ended: Option<dotaoss_client_sdk::SessionEnd>,
        refusals: &[OrderRefusal],
        retired: Option<Self>,
    ) -> Result<Self, MemoryError> {
        Self::capture_memory_with_refusals(
            memory,
            team,
            ended,
            refusals.len(),
            refusals.iter(),
            retired,
        )
    }

    /// Captures one team snapshot from all controlled seats of that side, reusing `retired`'s
    /// allocations when supplied.
    pub fn capture_team_reusing(
        sessions: &[&BotSession],
        retired: Option<Self>,
    ) -> Result<Self, MemoryError> {
        let (memory, _, ended) = Self::validate_team_memory(sessions)?;
        let team = sessions[0].team();
        let refusal_count: usize = sessions.iter().map(|s| s.refusals().len()).sum();
        Self::capture_memory_with_refusals(
            memory,
            team,
            ended,
            refusal_count,
            sessions.iter().flat_map(|s| s.refusals()),
            retired,
        )
    }

    fn capture_memory_with_refusals<'a>(
        memory: &TeamMemory,
        team: Team,
        ended: Option<dotaoss_client_sdk::SessionEnd>,
        refusal_count: usize,
        refusals: impl IntoIterator<Item = &'a OrderRefusal>,
        mut retired: Option<Self>,
    ) -> Result<Self, MemoryError> {
        let view = memory
            .view()
            .ok_or(MemoryError("a current view is required"))?;
        validate_memory_capture(memory, view, refusal_count)?;
        let retired = &mut retired;
        let own_talents = |talents: &&TalentView| {
            view.players
                .iter()
                .any(|player| player.slot == talents.slot && player.team == team)
        };
        let units = capture_units(memory, team, view, room(retired, |held| &mut held.units));
        Ok(Self {
            ended,
            statics: memory.statics().clone(),
            felled_trees: refill(retired, |held| &mut held.felled_trees, &view.felled_trees),
            planted_trees: refill(retired, |held| &mut held.planted_trees, &view.planted_trees),
            team,
            tick: view.tick.index(),
            game_tick: view
                .game_tick(memory.statics().metadata().pregame_ticks)
                .index(),
            day_tick: view.day_tick().index(),
            time_of_day_override: view.clock.light,
            horn: memory.statics().schedule().pregame().count(),
            map: memory.map(),
            players: capture_players(memory, team, view, room(retired, |held| &mut held.players)),
            talents: refill(
                retired,
                |held| &mut held.talents,
                view.talents.iter().filter(own_talents),
            ),
            stock: refill(retired, |held| &mut held.stock, &view.stock),
            catalogue: memory.statics().catalogue(),
            glyph_cooldown: view
                .glyphs
                .iter()
                .find(|glyph| glyph.team == team)
                .and_then(|glyph| glyph.ready_after.map(dotaoss_proto::Ticks::count)),
            attacks: attack_facts(memory, team, view, room(retired, |held| &mut held.attacks)),
            workshop_events: observed_events(
                memory,
                room(retired, |held| &mut held.workshop_events),
            ),
            workshop_castability: refill(
                retired,
                |held| &mut held.workshop_castability,
                memory.workshop_castability(),
            ),
            refusals: capture_refusals(refusals, room(retired, |held| &mut held.refusals)),
            action_impacts: action_impacts(memory, room(retired, |held| &mut held.action_impacts)),
            projectiles: refill(retired, |held| &mut held.projectiles, &view.projectiles),
            linear_velocities: capture_linear_velocities(
                memory,
                view,
                room(retired, |held| &mut held.linear_velocities),
            ),
            teleports: refill(retired, |held| &mut held.teleports, &view.teleports),
            lane_fronts: std::cell::Cell::new([None; 12]),
            runes: refill(retired, |held| &mut held.runes, visible_runes(team, view)),
            loot: refill(retired, |held| &mut held.loot, visible_loot(team, view)),
            lairs: refill(retired, |held| &mut held.lairs, &view.lairs),
            ground_zones: refill(retired, |held| &mut held.ground_zones, &view.ground_zones),
            pings: capture_pings(memory, team, &units, room(retired, |held| &mut held.pings)),
            units,
        })
    }
}

fn same_match(
    a: &std::sync::Arc<dotaoss_client_sdk::MatchStatic>,
    b: &std::sync::Arc<dotaoss_client_sdk::MatchStatic>,
) -> bool {
    std::sync::Arc::ptr_eq(a, b) || (a.metadata() == b.metadata() && a.roster() == b.roster())
}

/// The memory of one list of a retired snapshot, with what the list held; new without a snapshot.
fn room<T>(retired: &mut Option<Snapshot>, list: fn(&mut Snapshot) -> &mut Vec<T>) -> Vec<T> {
    retired
        .as_mut()
        .map(|held| std::mem::take(list(held)))
        .unwrap_or_default()
}

/// A list of `entries` in the memory of a retired snapshot's.
fn refill<'a, T: Copy + 'a>(
    retired: &mut Option<Snapshot>,
    list: fn(&mut Snapshot) -> &mut Vec<T>,
    entries: impl IntoIterator<Item = &'a T>,
) -> Vec<T> {
    let mut held = room(retired, list);
    held.clear();
    held.extend(entries);
    held
}

fn action_impacts(memory: &TeamMemory, mut held: Vec<BotActionImpact>) -> Vec<BotActionImpact> {
    held.clear();
    held.extend(
        memory
            .recent_events()
            .iter()
            .filter_map(|event| BotActionImpact::observed(event.tick.index(), &event.kind)),
    );
    held
}

#[expect(
    clippy::float_arithmetic,
    reason = "linear projectile velocity is exposed to Lua in world units per second"
)]
fn capture_linear_velocities(
    memory: &TeamMemory,
    view: &dotaoss_proto::WorldView,
    mut held: Vec<(EntityId, [f64; 2])>,
) -> Vec<(EntityId, [f64; 2])> {
    let rate = memory.statics().schedule().tick_rate();
    let tick_rate = f64::from(rate.per_second());
    let missiles = memory.missiles();
    held.clear();
    held.extend(
        view.projectiles
            .iter()
            .filter(|proj| !proj.homing)
            .filter_map(|proj| {
                if let Ok(at) = missiles.binary_search_by_key(&proj.id, |track| track.id)
                    && let Some((delta, ticks)) = crate::tactics::displacement(&missiles[at])
                    && delta != [0, 0]
                {
                    let dt = f64::from(ticks) / tick_rate;
                    return Some((proj.id, delta.map(|raw| raw as f64 / 65536.0 / dt)));
                }
                let speed =
                    memory
                        .recent_events()
                        .iter()
                        .rev()
                        .find_map(|event| match event.kind {
                            dotaoss_proto::EventKind::ProjectileLaunched {
                                missile, speed, ..
                            } if missile == proj.id && speed.raw > 0 => Some(speed),
                            _ => None,
                        })?;
                let delta =
                    dotaoss_core::point_ahead(dotaoss_proto::Vec2::ZERO, proj.facing, speed);
                Some((
                    proj.id,
                    [
                        f64::from(delta.x.raw) / 65536.0,
                        f64::from(delta.y.raw) / 65536.0,
                    ],
                ))
            }),
    );
    held.sort_unstable_by_key(|&(id, _)| id);
    held
}

fn visible_runes(
    team: Team,
    view: &dotaoss_proto::WorldView,
) -> impl Iterator<Item = &dotaoss_proto::RuneView> {
    view.runes
        .iter()
        .filter(move |rune| rune.seen_by.is_none_or(|seen| seen.by(team)))
}

fn visible_loot(
    team: Team,
    view: &dotaoss_proto::WorldView,
) -> impl Iterator<Item = &dotaoss_proto::LootView> {
    view.loot
        .iter()
        .filter(move |loot| loot.seen_by.is_none_or(|seen| seen.by(team)))
}

fn capture_refusals<'a>(
    refusals: impl IntoIterator<Item = &'a OrderRefusal>,
    mut held: Vec<OrderRefusal>,
) -> Vec<OrderRefusal> {
    let mut index = 0;
    for refusal in refusals {
        if let Some(slot) = held.get_mut(index) {
            if slot != refusal {
                *slot = refusal.clone();
            }
        } else {
            held.push(refusal.clone());
        }
        index += 1;
    }
    held.truncate(index);
    held
}

fn validate_memory_capture(
    memory: &TeamMemory,
    view: &dotaoss_proto::WorldView,
    refusal_count: usize,
) -> Result<(), MemoryError> {
    for side in [Team::Radiant, Team::Dire] {
        validate_team_size(
            view.players
                .iter()
                .filter(|player| player.team == side)
                .count(),
        )?;
    }
    if memory.recent_events().len() > 16384
        || memory.entities().len() > MAX_HANDLES
        || view.players.len() > 10
        || snapshot_bytes(memory, view, refusal_count)
            .is_none_or(|bytes| bytes > MAX_SNAPSHOT_BYTES)
    {
        return Err(MemoryError("Lua snapshot storage limit exceeded"));
    }
    Ok(())
}

fn capture_players(
    memory: &TeamMemory,
    team: Team,
    view: &dotaoss_proto::WorldView,
    mut held: Vec<Player>,
) -> Vec<Player> {
    held.truncate(view.players.len());
    for (index, told) in view.players.iter().enumerate() {
        let (kit, stash, courier_bag) = held.get_mut(index).map_or((None, None, None), |player| {
            (
                player.kit.take(),
                player.stash.take(),
                player.courier_bag.take(),
            )
        });
        let player = capture_player(
            memory,
            team,
            view.tick.index(),
            told,
            kit,
            stash,
            courier_bag,
        );
        match held.get_mut(index) {
            Some(place) => *place = player,
            None => held.push(player),
        }
    }
    held
}

/// A copy of `source` in the memory of `held`.
fn copy_stash(
    held: Option<Vec<Option<ItemView>>>,
    source: Option<&[Option<ItemView>]>,
) -> Option<Vec<Option<ItemView>>> {
    let source = source?;
    let mut stash = held.unwrap_or_default();
    stash.clear();
    stash.extend_from_slice(source);
    Some(stash)
}

/// A copy of `source` in the memory of `held`. A new field that owns memory is a compile error here.
fn copy_kit(held: Option<Kit>, source: Option<&Kit>) -> Option<Kit> {
    let source = source?;
    let Some(Kit {
        mut abilities,
        mut items,
        recap,
        ..
    }) = held
    else {
        return Some(source.clone());
    };
    abilities.clone_from(&source.abilities);
    items.clone_from(&source.items);
    // A death's recap stays as it was told until the hero stands again.
    let recap = if recap == source.recap {
        recap
    } else {
        source.recap.clone()
    };
    Some(Kit {
        abilities,
        items,
        recap,
        ..*source
    })
}

fn capture_player(
    memory: &TeamMemory,
    team: Team,
    tick: u32,
    player: &dotaoss_proto::PlayerView,
    kit: Option<Kit>,
    stash: Option<Vec<Option<ItemView>>>,
    courier_bag: Option<Vec<Option<ItemView>>>,
) -> Player {
    let own = player.team == team;
    let unit = memory.body_of(player.slot);
    let known = unit.and_then(|id| memory.known(id));
    Player {
        slot: player.slot,
        team: player.team,
        hero: player.hero,
        level: player.level,
        xp: player.xp(),
        deaths: player.deaths,
        kills: player.kills,
        assists: player.assists,
        creep_score: own.then_some(player.creep_score()).flatten(),
        last_seen: known.map(|(unit, age)| (tick.saturating_sub(age), unit.pos)),
        statistics: if own {
            known.map(|(unit, _)| UnitStatistics::from(unit))
        } else {
            None
        },
        unit,
        courier: own
            .then(|| memory.courier_of(player.slot))
            .flatten()
            .and_then(|id| {
                let unit = memory.known(id)?.0;
                Some((id, unit.pos, unit.bound))
            }),
        gold: own.then_some(player.gold()).flatten(),
        net_worth: own.then_some(player.current_net_worth()).flatten(),
        kit: copy_kit(kit, player.kit().filter(|_| own)),
        stash: copy_stash(stash, player.stash().filter(|_| own)),
        courier_bag: copy_stash(courier_bag, player.courier_bag().filter(|_| own)),
        respawn_left: player.respawn_left.count(),
        buyback: own.then_some(player.buyback()).flatten(),
        scepter_active: own
            .then(|| {
                known
                    .map(|(unit, _)| unit.upgrades.scepter)
                    .or_else(|| player.upgrades().map(|u| u.scepter_blessing))
            })
            .flatten(),
        upgrades: own.then_some(player.upgrades()).flatten(),
    }
}

fn capture_units(
    memory: &TeamMemory,
    team: Team,
    view: &dotaoss_proto::WorldView,
    mut held: Vec<KnownUnit>,
) -> Vec<KnownUnit> {
    let meta = memory.statics().metadata();
    let map = memory.map();
    let catalogue = memory.statics().catalogue();
    let mut team_facts: [Option<(u16, dotaoss_core::admission::Facts<'_>)>; 5] =
        [const { None }; 5];
    let mut fact_count = 0usize;
    for player in &view.players {
        if player.team == team
            && let Some(bit) = 1u16.checked_shl(u32::from(player.slot.index()))
            && let Some(slot) = team_facts.get_mut(fact_count)
        {
            *slot = Some((
                bit,
                dotaoss_core::admission::Facts::new(
                    view,
                    player,
                    map,
                    meta.rules,
                    catalogue,
                    meta.cheats,
                ),
            ));
            fact_count += 1;
        }
    }
    let team_facts = &team_facts[..fact_count];

    let tracks = memory.entities();
    held.truncate(tracks.len());
    let (over, new) = tracks.split_at(held.len());
    for (known, track) in held.iter_mut().zip(over) {
        known.unit.copy_from(&track.unit);
        known.observe(view, team_facts, track);
    }
    held.extend(
        new.iter()
            .map(|track| KnownUnit::capture(view, team_facts, track)),
    );
    assert!(
        held.is_sorted_by_key(|known| known.unit.id),
        "tracked units are in id order"
    );
    held
}

fn controlled_mask(
    team_facts: &[Option<(u16, dotaoss_core::admission::Facts<'_>)>],
    unit: &UnitView,
) -> u16 {
    let mut mask = 0u16;
    for (bit, facts) in team_facts.iter().flatten() {
        if facts.controls(unit) {
            mask |= *bit;
        }
    }
    mask
}

impl KnownUnit {
    fn capture(
        view: &dotaoss_proto::WorldView,
        team_facts: &[Option<(u16, dotaoss_core::admission::Facts<'_>)>],
        track: &EntityTrack,
    ) -> Self {
        let mut known = Self {
            unit: track.unit.clone(),
            visible: false,
            last_visible: (0, Vec2::ZERO),
            velocity: None,
            activity: ActivityClock::default(),
            recent_damage: RecentDamage::default(),
            attack_target: None,
            last_attack_at: None,
            damage_dealt_at: None,
            last_item_use: None,
            direction_history: DirectionHistory::default(),
            offensive_power: 0.0,
            controlled_by: 0,
        };
        known.observe(view, team_facts, track);
        known
    }

    /// Writes all that a track tells beside its unit. A field left out is a compile error here.
    fn observe(
        &mut self,
        view: &dotaoss_proto::WorldView,
        team_facts: &[Option<(u16, dotaoss_core::admission::Facts<'_>)>],
        track: &EntityTrack,
    ) {
        let Self {
            unit: _,
            visible,
            last_visible,
            velocity,
            activity,
            recent_damage,
            attack_target,
            last_attack_at,
            damage_dealt_at,
            last_item_use,
            direction_history,
            offensive_power,
            controlled_by,
        } = self;
        *visible = view
            .units
            .binary_search_by_key(&track.unit.id, |unit| unit.id)
            .is_ok();
        *controlled_by = controlled_mask(team_facts, &track.unit);
        *last_visible = (track.last_seen_tick, track.unit.pos);
        *velocity = track.velocity;
        *activity = track.activity;
        *recent_damage = track.recent_damage;
        *attack_target = track.attack_target();
        *last_attack_at = track.last_attack_launched.map(|attack| attack.tick);
        *damage_dealt_at = track.last_damage_dealt.map(|damage| damage.tick);
        *last_item_use = track.last_item_use;
        *direction_history = track.direction_history;
        *offensive_power = 0.0;
    }
}

/// The latest ping of each teammate seat among the pings and calls this seat heard last, newest first.
fn capture_pings(
    memory: &TeamMemory,
    team: Team,
    units: &[KnownUnit],
    mut latest: Vec<HeardPing>,
) -> Vec<HeardPing> {
    latest.clear();
    for heard in memory.recent_team_lines().rev() {
        let (Speaker::Seat(from), Body::Ping(ping), Audience::Team, Some(tick)) =
            (&heard.from, &heard.line.body, heard.line.to, heard.tick)
        else {
            continue;
        };
        let teammate = memory
            .statics()
            .pick(*from)
            .is_some_and(|pick| pick.team == team);
        if !teammate || latest.iter().any(|known| known.from == *from) {
            continue;
        }
        let at = match ping.at {
            PingAt::Spot(spot) => Some(spot),
            PingAt::Unit(id) => units
                .binary_search_by_key(&id, |known| known.unit.id)
                .ok()
                .map(|at| units[at].unit.pos),
        };
        latest.push(HeardPing {
            from: *from,
            tick: tick.index(),
            normal: ping.kind == PingKind::Regular,
            at,
        });
    }
    latest
}

fn snapshot_bytes(
    memory: &TeamMemory,
    view: &dotaoss_proto::WorldView,
    refusal_count: usize,
) -> Option<usize> {
    fn rows<T>(rows: usize) -> Option<usize> {
        rows.checked_mul(std::mem::size_of::<T>())
    }
    let bytes = std::mem::size_of::<Snapshot>()
        .checked_add(rows::<TalentView>(view.talents.len())?)?
        .checked_add(rows::<StockView>(view.stock.len())?)?
        .checked_add(rows::<AttackFact>(memory.entities().len())?)?
        .checked_add(rows::<(u32, EntityId, EntityId)>(
            memory.recent_events().len(),
        )?)?
        .checked_add(rows::<BotActionImpact>(memory.recent_events().len())?)?
        .checked_add(rows::<OrderRefusal>(refusal_count)?)?
        .checked_add(rows::<Observed>(memory.recent_events().len() + 1)?)?
        .checked_add(rows::<dotaoss_proto::RuneView>(view.runes.len())?)?
        .checked_add(rows::<dotaoss_proto::LootView>(view.loot.len())?)?
        .checked_add(rows::<dotaoss_proto::LairView>(view.lairs.len())?)?
        .checked_add(rows::<dotaoss_proto::GroundZoneView>(
            view.ground_zones.len(),
        )?)?
        .checked_add(rows::<dotaoss_proto::ProjectileView>(
            view.projectiles.len(),
        )?)?
        .checked_add(rows::<(EntityId, [f64; 2])>(view.projectiles.len())?)?
        .checked_add(rows::<dotaoss_proto::TeleportView>(view.teleports.len())?)?
        .checked_add(rows::<HeardPing>(memory.recent_team_lines().count())?)?
        .checked_add(rows::<u32>(view.felled_trees.len())?)?
        .checked_add(rows::<dotaoss_proto::PlantedTreeView>(
            view.planted_trees.len(),
        )?)?;
    let bytes = view.players.iter().try_fold(bytes, |bytes, player| {
        bytes
            .checked_add(std::mem::size_of::<Player>())?
            .checked_add(rows::<Option<ItemView>>(
                player.stash().map_or(0, <[Option<ItemView>]>::len),
            )?)?
            .checked_add(rows::<Option<ItemView>>(
                player.courier_bag().map_or(0, <[Option<ItemView>]>::len),
            )?)?
            .checked_add(rows::<AbilityView>(
                player.kit().map_or(0, |kit| kit.abilities.len()),
            )?)?
            .checked_add(rows::<Option<ItemView>>(
                player.kit().map_or(0, |kit| kit.items.len()),
            )?)
    })?;
    memory.entities().iter().try_fold(bytes, |bytes, track| {
        let unit = &track.unit;
        bytes
            .checked_add(std::mem::size_of::<KnownUnit>())?
            .checked_add(rows::<AbilityView>(unit.abilities.len())?)?
            .checked_add(rows::<Option<ItemView>>(unit.items.len())?)?
            .checked_add(rows::<dotaoss_proto::EffectView>(unit.effects.len())?)?
            .checked_add(rows::<dotaoss_proto::Order>(unit.queue().len())?)
    })
}

fn attack_facts(
    memory: &TeamMemory,
    team: Team,
    view: &dotaoss_proto::WorldView,
    mut facts: Vec<AttackFact>,
) -> Vec<AttackFact> {
    let owned = |source| {
        view.unit(source).is_some_and(|unit| unit.team == team)
            || view
                .players
                .iter()
                .any(|player| player.team == team && player.unit == Some(source))
    };
    facts.clear();
    facts.reserve(memory.entities().len());
    for track in memory.entities() {
        if owned(track.id)
            && let Some(launch) = track.last_attack_launched
        {
            facts.push(AttackFact {
                tick: launch.tick,
                source: track.id,
                target: launch.target,
            });
        }
    }
    facts
}

impl BotActionView for Snapshot {
    fn refusals(&self) -> &[OrderRefusal] {
        &self.refusals
    }
    fn item_use_observation(&self, id: EntityId) -> Option<ItemUseObservation> {
        self.known_unit(id)?.last_item_use
    }
    fn deaths(&self, id: EntityId) -> Option<u16> {
        self.players
            .iter()
            .find(|player| player.unit == Some(id))
            .map(|player| player.deaths)
    }
    fn tick(&self) -> u32 {
        self.tick
    }
    fn visible_unit(&self, id: EntityId) -> Option<&UnitView> {
        self.known_unit(id)
            .filter(|known| known.visible)
            .map(|known| &known.unit)
    }
    fn damage_dealt_at(&self, id: EntityId) -> Option<u32> {
        self.known_unit(id).and_then(|known| known.damage_dealt_at)
    }
    fn impacts(&self) -> impl Iterator<Item = BotActionImpact> {
        self.action_impacts.iter().copied()
    }
    fn visible_loot(&self, id: EntityId) -> bool {
        self.loot.iter().any(|loot| loot.id == id)
    }
    fn visible_rune(&self, id: EntityId) -> bool {
        self.runes.iter().any(|rune| rune.id == id)
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Observed {
    pub tick: u32,
    pub event: Event,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    Damage {
        unit: EntityId,
        attacker: Option<EntityId>,
        inflictor: Option<Inflictor>,
        amount: i32,
    },
    Cast {
        unit: EntityId,
        ability: Inflictor,
        target: Option<EntityId>,
        location: Option<Vec2>,
    },
    Death {
        unit: EntityId,
        killer: Option<EntityId>,
    },
    RoshanDeath {
        killer: Option<EntityId>,
    },
}

fn capture_public_roshan_death(snapshot: &mut Snapshot, previous: &Snapshot) {
    let falls = |snapshot: &Snapshot| snapshot.lairs.first().map_or(0, |lair| lair.falls);
    if falls(snapshot) <= falls(previous) {
        return;
    }
    let observed = snapshot.workshop_events.iter().any(|observed| {
        observed.tick > previous.tick && matches!(observed.event, Event::RoshanDeath { .. })
    });
    if !observed {
        snapshot.workshop_events.push(Observed {
            tick: snapshot.tick,
            event: Event::RoshanDeath { killer: None },
        });
    }
}

fn observed_events(memory: &TeamMemory, mut held: Vec<Observed>) -> Vec<Observed> {
    held.clear();
    held.extend(memory.recent_events().iter().filter_map(|observed| {
        let event = match &observed.kind {
            EventKind::Damaged {
                target,
                source,
                inflictor,
                amount,
                removal: false,
                ..
            } => Event::Damage {
                unit: *target,
                attacker: *source,
                inflictor: *inflictor,
                amount: *amount,
            },
            EventKind::AbilityCast {
                caster,
                ability,
                point,
                target,
                ..
            } => Event::Cast {
                unit: *caster,
                ability: Inflictor::Ability(*ability),
                target: target.as_deref().copied(),
                location: *point,
            },
            EventKind::ItemUsed {
                caster: Some(caster),
                item,
                target,
                at,
            } => Event::Cast {
                unit: *caster,
                ability: Inflictor::Item(*item),
                target: *target,
                location: *at,
            },
            EventKind::Died { unit, killer, .. } => Event::Death {
                unit: *unit,
                killer: *killer,
            },
            EventKind::BossFell {
                objective: dotaoss_proto::ObjectiveKind::Roshan,
                killer,
                ..
            } => Event::RoshanDeath { killer: *killer },
            _ => return None,
        };
        Some(Observed {
            tick: observed.tick.index(),
            event,
        })
    }));
    held
}

/// The projected history of a seat or team. Reset by constructing a new memory on a new match.
#[derive(Default)]
pub struct Memory {
    latest: Option<Snapshot>,
    /// The snapshot before the latest: the next one is captured in its memory.
    retired: Option<Snapshot>,
    slots: [Option<SlotId>; 5],
}

impl Memory {
    pub fn new() -> Self {
        Self::default()
    }

    /// Accept one complete baseline followed by strictly increasing turns. A bad frame leaves the last
    /// accepted observation intact.
    pub fn observe(&mut self, session: &BotSession) -> Result<&Snapshot, MemoryError> {
        self.observe_team(&[session])
    }

    /// Accept one complete baseline followed by strictly increasing turns for all controlled seats of a team.
    pub fn observe_team(&mut self, sessions: &[&BotSession]) -> Result<&Snapshot, MemoryError> {
        let first = *sessions
            .first()
            .ok_or(MemoryError("expected a player's session"))?;
        if sessions.len() > self.slots.len() {
            return Err(MemoryError(
                "bot API supports at most five players per side",
            ));
        }
        let mut slots = [None; 5];
        let tick = first
            .current()
            .ok_or(MemoryError("missing bot snapshot"))?
            .tick;
        for (dst, session) in slots.iter_mut().zip(sessions) {
            let slot = session
                .slot()
                .ok_or(MemoryError("expected a player's session"))?;
            if session.current().map(|v| v.tick) != Some(tick)
                || session.last_event_tick() != Some(tick)
            {
                return Err(MemoryError("incomplete bot turn"));
            }
            if session.team() != first.team() || !same_match(session.statics(), first.statics()) {
                return Err(MemoryError("bot seat or match changed"));
            }
            *dst = Some(slot);
        }
        if let Some(previous) = &self.latest {
            if self.slots != slots
                || previous.team != first.team()
                || !std::sync::Arc::ptr_eq(&previous.statics, first.statics())
            {
                return Err(MemoryError("bot seat or match changed"));
            }
            if tick.index() <= previous.tick {
                return Err(MemoryError("repeated or non-increasing bot turn"));
            }
        }
        let mut frame = Snapshot::capture_team_reusing(sessions, self.retired.take())?;
        frame.remember(self.latest.as_ref());
        self.slots = slots;
        self.retired = self.latest.take();
        Ok(self.latest.insert(frame))
    }

    pub fn last_seen(&self, id: EntityId) -> Option<(u32, Vec2)> {
        Some(self.latest.as_ref()?.known_unit(id)?.last_visible)
    }

    pub fn velocity(&self, id: EntityId) -> Option<VelocityEstimate> {
        self.latest.as_ref()?.known_unit(id)?.velocity
    }
}

impl Snapshot {
    /// Also used when the host has captured the filtered snapshot on a different thread.
    pub fn remember(&mut self, previous: Option<&Self>) {
        self.smooth_offensive_power(previous);
        if let Some(previous) = previous {
            capture_public_roshan_death(self, previous);
        }
    }
}
