//! Typed, JSON-serializable scenario and assertion intermediate representation (`ScenarioIr`)
//! bridging `dotaoss_testkit`, Dota 7.42a VScript compilation, and Rust test generation.

use std::time::Duration;

use dotaoss_proto::{Fixed, Vec2};
use serde::{Deserialize, Serialize};

use crate::ARENA_WEST;

/// Current JSON schema version for [`ScenarioIr`].
pub const SCENARIO_IR_SCHEMA_VERSION: u32 = 2;

/// Documents a known Valve Dota 7.42a bug where `DotaOSS` intentionally enforces the intended rule.
///
/// In `DotaOSS` (`cargo test`), tagged assertions MUST PASS. In live Dota 7.42a (`vscript_oracle.py`),
/// a failure is classified as `xfail` (confirmed Valve bug), whereas passing is flagged as `xpass`
/// so Valve fixes are surfaced immediately.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DotaBugRef {
    pub id: String,
    pub reason: String,
}

impl DotaBugRef {
    #[must_use]
    pub fn new(id: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            reason: reason.into(),
        }
    }
}

/// Complete, self-contained deterministic scenario and assertion specification.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScenarioIr {
    #[serde(deserialize_with = "check_version")]
    pub schema_version: u32,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_dota_bug: Option<DotaBugRef>,
    pub setup: SetupIr,
    pub steps: Vec<StepIr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unsupported: Option<UnsupportedReason>,
    /// Reads the test made outside the `observe` API (`view`, `player`, event logs): whatever it
    /// asserted on them is invisible to the export, so a run on Dota can at best be partial.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub raw_reads: Vec<String>,
    /// True when the Rust test panicked mid-run and exported a partial timeline.
    #[serde(default, skip_serializing_if = "is_false")]
    pub truncated: bool,
}

fn check_version<'de, D: serde::Deserializer<'de>>(reader: D) -> Result<u32, D::Error> {
    let version = u32::deserialize(reader)?;
    if version != SCENARIO_IR_SCHEMA_VERSION {
        return Err(serde::de::Error::custom(format!(
            "unsupported scenario schema {version}, re-export for version {SCENARIO_IR_SCHEMA_VERSION}"
        )));
    }
    Ok(version)
}

impl ScenarioIr {
    /// Creates a new empty scenario with arena defaults anchored at [`ARENA_WEST`].
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            schema_version: SCENARIO_IR_SCHEMA_VERSION,
            name: name.into(),
            source: None,
            expected_dota_bug: None,
            setup: SetupIr::default(),
            steps: Vec::new(),
            unsupported: None,
            raw_reads: Vec::new(),
            truncated: false,
        }
    }

    /// Returns an upper bound on scheduled simulation ticks across all advances and causal waits.
    #[must_use]
    pub fn total_ticks(&self) -> u32 {
        self.steps
            .iter()
            .filter_map(|s| match s {
                StepIr::AdvanceTicks { ticks } => Some(*ticks),
                StepIr::WaitUntil { max_ticks, .. } => Some(*max_ticks),
                StepIr::BindSummon { .. } => Some(90),
                StepIr::BindIllusion { .. } => Some(30),
                StepIr::BindCourier { .. } => Some(30),
                _ => None,
            })
            .fold(0u32, u32::saturating_add)
    }

    /// Returns number of checkpoint and order assertions executed by each runner.
    #[must_use]
    pub fn assertion_count(&self) -> usize {
        self.steps
            .iter()
            .filter_map(|s| match s {
                StepIr::Checkpoint(cp) => Some(cp.assertions.len()),
                StepIr::Order {
                    expect_rejected: Some(_),
                    ..
                } => Some(1),
                _ => None,
            })
            .sum()
    }

    /// Serializes this scenario to pretty-printed JSON.
    pub fn to_json_pretty(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self).map_err(|e| e.to_string())
    }

    /// Deserializes a scenario from JSON.
    pub fn from_json(json: &str) -> Result<Self, String> {
        serde_json::from_str(json).map_err(|e| e.to_string())
    }
}

/// Reason a recorded `dotaoss_testkit` test cannot be lowered faithfully into Dota VScript.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reason", content = "detail", rename_all = "snake_case")]
pub enum UnsupportedReason {
    ReplayParity,
    FogOfWarOrSpectator,
    AbilityDraft,
    CustomMatchRules,
    CustomMap(String),
    OrderDelay,
    EconomySchedule,
    NeutralCampRandomDraw,
    ChatOrLines,
    DemoOnlyCheat(String),
    DynamicUnitLookup(String),
    NoSupportedActors,
    Other(String),
}

/// 2D world position in `DotaOSS`'s coordinate frame (`0..MAP_SIZE`, shifted by `MAP_SIZE / 2` from Dota).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pos2 {
    pub x: f64,
    pub y: f64,
}

impl Pos2 {
    #[must_use]
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    #[must_use]
    pub fn from_vec2(v: Vec2) -> Self {
        Self {
            x: crate::observe::fixed_to_f64(v.x),
            y: crate::observe::fixed_to_f64(v.y),
        }
    }

    #[must_use]
    pub fn to_vec2(self) -> Vec2 {
        Vec2 {
            x: fixed_from_f64(self.x),
            y: fixed_from_f64(self.y),
        }
    }
}

#[allow(
    clippy::float_arithmetic,
    reason = "convert an IR capture to a wire value"
)]
pub(super) fn fixed_from_f64(value: f64) -> Fixed {
    let raw = (value * f64::from(Fixed::ONE.raw)).round();
    Fixed {
        raw: raw.clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32,
    }
}

/// Side allegiance for heroes and spawned units.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TeamIr {
    Radiant,
    Dire,
    Neutral,
}

/// Damage type for cheat hits and combat-damage filters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DamageKindIr {
    Physical,
    Magical,
    Pure,
}

/// Bounded status-control class applied by staging/cheat commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlKindIr {
    Stun,
    Root,
    Disarm,
    Silence,
    Break,
    /// Silver Edge Break specifically (carries Silver Edge's 200 move-speed cap in Dota 7.42a).
    SilverEdgeBreak,
    Mute,
    Hex,
    Ethereal,
}

/// Initial arena configuration before tick 0 of the scenario timeline.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SetupIr {
    pub anchor: Pos2,
    pub seed: u64,
    pub all_vision: bool,
    pub disable_creeps: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub night: Option<bool>,
    #[serde(default)]
    pub wtf: bool,
    pub heroes: Vec<HeroSetupIr>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub units: Vec<UnitSetupIr>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trees: Vec<TreeSetupIr>,
}

impl Default for SetupIr {
    fn default() -> Self {
        Self {
            anchor: Pos2::from_vec2(ARENA_WEST),
            seed: 7,
            all_vision: true,
            disable_creeps: true,
            night: None,
            wtf: false,
            heroes: Vec::new(),
            units: Vec::new(),
            trees: Vec::new(),
        }
    }
}

/// Ability rank learned during hero setup.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LearnedAbilityIr {
    pub ability_key: String,
    pub level: u8,
}

/// Neutral artifact (and optional enchantment) equipped during setup.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NeutralItemIr {
    pub tier: u8,
    pub artifact_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enchantment_key: Option<String>,
    /// True when equipped with Dormant Curio (+30% artifact bonus, lowered via `art:SetLevel(2)`).
    #[serde(default, skip_serializing_if = "is_false")]
    pub curio_boost: bool,
}

/// Initial modifier/buff applied during hero setup.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ModifierSetupIr {
    Control {
        control: ControlKindIr,
        duration_secs: f64,
    },
    SpellImmunity {
        duration_secs: f64,
    },
    Invulnerable,
    RawModifier {
        modifier_key: String,
        duration_secs: f64,
    },
}

/// Initial specification of one hero actor in the scenario.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HeroSetupIr {
    pub id: String,
    pub team: TeamIr,
    pub hero_key: String,
    pub level: u8,
    pub pos: Pos2,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facing_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hp: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mana: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hp_pct: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mana_pct: Option<u8>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub abilities: Vec<LearnedAbilityIr>,
    #[serde(default)]
    pub max_abilities: bool,
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub attribute_bonus: u8,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub talents: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub neutral_item: Option<NeutralItemIr>,
    #[serde(default)]
    pub shard: bool,
    #[serde(default)]
    pub scepter: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modifiers: Vec<ModifierSetupIr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reliable_gold: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gold: Option<i32>,
    #[serde(default)]
    pub held: bool,
    #[serde(default)]
    pub disarmed: bool,
    #[serde(default)]
    pub no_auto_attack: bool,
    /// Per-seat "Teleport Requires Hold/Stop" mode (`true` = bot-owned hero, `false` = ownerless).
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub teleport_requires_halt: bool,
}

impl HeroSetupIr {
    /// Creates a level-1 hero setup with empty bags and default vitals.
    #[must_use]
    pub fn new(
        id: impl Into<String>,
        team: TeamIr,
        hero_key: impl Into<String>,
        pos: Pos2,
    ) -> Self {
        Self {
            id: id.into(),
            team,
            hero_key: hero_key.into(),
            level: 1,
            pos,
            facing_deg: None,
            hp: None,
            mana: None,
            hp_pct: None,
            mana_pct: None,
            abilities: Vec::new(),
            max_abilities: false,
            attribute_bonus: 0,
            talents: Vec::new(),
            items: Vec::new(),
            neutral_item: None,
            shard: false,
            scepter: false,
            modifiers: Vec::new(),
            reliable_gold: None,
            gold: None,
            held: false,
            disarmed: false,
            no_auto_attack: false,
            teleport_requires_halt: true,
        }
    }
}

/// Lane creep upgrade tier.
fn is_zero_u8(v: &u8) -> bool {
    *v == 0
}

fn is_false(v: &bool) -> bool {
    !*v
}

fn is_true(v: &bool) -> bool {
    *v
}

const fn default_true() -> bool {
    true
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CreepTierIr {
    Normal,
    Super,
    Mega,
}

/// Lane creep body archetype.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LaneCreepKindIr {
    Melee,
    Ranged,
    Siege,
    Flagbearer,
}

/// Non-hero unit kind spawned during setup or timeline.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SpawnUnitKindIr {
    LaneCreep {
        creep: LaneCreepKindIr,
        tier: CreepTierIr,
    },
    Neutral {
        unit_key: String,
    },
    TargetDummy,
}

/// Initial or mid-timeline non-hero unit spawn specification.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UnitSetupIr {
    pub id: String,
    pub team: TeamIr,
    pub unit: SpawnUnitKindIr,
    pub pos: Pos2,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hp: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mana: Option<i32>,
}

/// Planted temporary tree specification.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TreeSetupIr {
    pub pos: Pos2,
    pub duration_secs: f64,
}

/// Causal event predicate polled tick-by-tick by [`StepIr::WaitUntil`] in both `DotaOSS` and
/// Dota 7.42a VScript without fixed magic tick padding.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum WaitEventIr {
    /// Wait until `victim` takes damage (optionally restricted to `inflictor` or `"__attack__"`).
    Damage {
        victim: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        inflictor: Option<String>,
    },
    /// Wait until `actor`'s `flag` equals `expected`.
    Status {
        actor: String,
        flag: StatusFlagKind,
        expected: bool,
    },
    /// Wait until `actor` has (or loses) modifier `effect_key`.
    Effect {
        actor: String,
        effect_key: String,
        expected: bool,
    },
    /// Wait until `actor` dies (`!IsAlive()`).
    Death { actor: String },
    /// Wait until `actor`'s `ability_key` fires an ability event (and optionally finishes
    /// channeling when `wait_channel` is true).
    CastComplete {
        actor: String,
        ability_key: String,
        #[serde(default, skip_serializing_if = "is_false")]
        wait_channel: bool,
    },
    /// Wait until `actor`'s `item_key` enters cooldown or is consumed.
    ItemUsed { actor: String, item_key: String },
    /// Wait until `actor` arrives within `radius` units of `pos`.
    Arrived {
        actor: String,
        pos: Pos2,
        radius: f64,
    },
    /// Wait until `actor` leaves `pos` by more than `radius` units horizontally or vertically
    /// (e.g. leap takeoff / forced movement onset).
    LeftPosition {
        actor: String,
        pos: Pos2,
        radius: f64,
    },
    HealthDecreased {
        actor: String,
        from_checkpoint: String,
    },
    /// Wait until a spawned rune entity disappears (taken, denied, or expired).
    RuneGone { rune: String },
    /// Wait until `actor`'s `ability_key` reports cooldown ready (`IsCooldownReady()`).
    AbilityCooldownReady { actor: String, ability_key: String },
    /// Wait until `actor`'s `item_key` reports cooldown ready (`IsCooldownReady()`).
    ItemCooldownReady { actor: String, item_key: String },
}

/// One ordered timeline event in a [`ScenarioIr`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum StepIr {
    AdvanceTicks {
        ticks: u32,
    },
    WaitUntil {
        event: WaitEventIr,
        max_ticks: u32,
    },
    Order {
        actor: String,
        order: OrderIr,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expect_rejected: Option<bool>,
    },
    Cheat {
        op: CheatOpIr,
    },
    Checkpoint(CheckpointIr),
    /// Binds `owner`'s `ordinal`-th live summon named `unit_key` (from `ability_key`) as `actor`
    /// after a bounded wait; the oracle never spawns a substitute.
    BindSummon {
        actor: String,
        owner: String,
        ability_key: String,
        unit_key: String,
        ordinal: u8,
    },
    /// Binds `owner`'s `ordinal`-th live illusion (by entity index) as `actor` after a bounded
    /// wait.
    BindIllusion {
        actor: String,
        owner: String,
        ordinal: u8,
    },
    /// Binds `owner`'s personal courier as `actor`.
    BindCourier {
        actor: String,
        owner: String,
    },
}

/// Player/unit orders supported identically in `DotaOSS` and Dota 7.42a VScript.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OrderIr {
    MoveTo {
        pos: Pos2,
    },
    AttackUnit {
        target: String,
    },
    AttackMove {
        pos: Pos2,
    },
    Stop,
    Hold,
    CastNoTarget {
        ability_key: String,
    },
    CastTarget {
        ability_key: String,
        target: String,
    },
    CastPoint {
        ability_key: String,
        pos: Pos2,
    },
    CastVector {
        ability_key: String,
        start: Pos2,
        end: Pos2,
    },
    CastVectorUnit {
        ability_key: String,
        target: String,
        end: Pos2,
    },
    UseItemNoTarget {
        item_key: String,
    },
    UseItemTarget {
        item_key: String,
        target: String,
    },
    UseItemPoint {
        item_key: String,
        pos: Pos2,
    },
    ToggleAbility {
        ability_key: String,
    },
    ToggleAuto {
        ability_key: String,
    },
    ToggleItem {
        item_key: String,
    },
    LearnAbility {
        ability_key: String,
    },
    LearnTalent {
        talent_key: String,
    },
    BuyItem {
        item_key: String,
    },
    SellItem {
        item_key: String,
    },
    /// Hands an item to an allied unit with a bag (`DOTA_UNIT_ORDER_GIVE_ITEM`).
    GiveItem {
        item_key: String,
        target: String,
    },
    DropItem {
        item_key: String,
        pos: Pos2,
    },
    SwapItems {
        from_slot: u8,
        to_slot: u8,
    },
    /// Picks up a spawned rune entity (`DOTA_UNIT_ORDER_PICKUP_RUNE`).
    PickupRune {
        rune: String,
    },
}

/// Staging and cheat operations executable mid-timeline.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum CheatOpIr {
    SetVitals {
        actor: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hp: Option<i32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mana: Option<i32>,
    },
    SetPools {
        actor: String,
        hp_pct: u8,
        mana_pct: u8,
    },
    SetFacing {
        actor: String,
        toward: Pos2,
    },
    Teleport {
        actor: String,
        pos: Pos2,
    },
    Dispel {
        actor: String,
        strong: bool,
        buffs: bool,
    },
    Hit {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        attacker: Option<String>,
        target: String,
        amount: u32,
        kind: DamageKindIr,
        attributed: bool,
    },
    ResetCooldowns {
        actor: String,
        #[serde(default = "default_true")]
        spells: bool,
        restore_vitals: bool,
    },
    /// Refreshes all heroes' cooldowns and vitals (`Cheat::Refresh`).
    RefreshAll,
    /// Adjusts an actor seat's unreliable or reliable gold.
    Gold {
        actor: String,
        amount: i32,
        reliable: bool,
    },
    /// Grants experience points to a hero.
    AddExperience {
        actor: String,
        amount: u32,
    },
    /// Enables or disables lane/neutral creep spawning.
    CreepSpawning {
        on: bool,
    },
    /// Enables or disables arena-wide shared vision.
    AllVision {
        on: bool,
    },
    /// Enables or disables WTF mode (`dota_ability_debug`).
    Wtf {
        on: bool,
    },
    ApplyControl {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        caster: Option<String>,
        target: String,
        control: ControlKindIr,
        duration_secs: f64,
    },
    ApplySpellImmunity {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        caster: Option<String>,
        target: String,
        duration_secs: f64,
    },
    GrantItem {
        actor: String,
        item_key: String,
    },
    GrantUpgrade {
        actor: String,
        scepter: bool,
    },
    LevelUp {
        actor: String,
        levels: u8,
    },
    LearnAbilityCheat {
        actor: String,
        ability_key: String,
    },
    MaxAbilities {
        actor: String,
    },
    Suicide {
        actor: String,
    },
    Respawn {
        actor: String,
    },
    Invulnerable {
        actor: String,
        on: bool,
    },
    SpawnUnit {
        unit: UnitSetupIr,
    },
    PlantTree {
        pos: Pos2,
        duration_secs: f64,
    },
    SpawnRune {
        id: String,
        kind: String,
        pos: Pos2,
    },
    DestroyUnit {
        actor: String,
    },
    TimeOfDay {
        night: bool,
    },
    MarkDamageWindow {
        label: String,
    },
}

/// Observable status flag checked identically in `DotaOSS` and Dota 7.42a VScript.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatusFlagKind {
    Stunned,
    Silenced,
    Rooted,
    Muted,
    Hexed,
    Disarmed,
    Ethereal,
    DebuffImmune,
    Invulnerable,
    Invisible,
    Broken,
    Taunted,
    Phased,
}

impl StatusFlagKind {
    /// All supported status flags in canonical order.
    pub const ALL: [Self; 13] = [
        Self::Stunned,
        Self::Silenced,
        Self::Rooted,
        Self::Muted,
        Self::Hexed,
        Self::Disarmed,
        Self::Ethereal,
        Self::DebuffImmune,
        Self::Invulnerable,
        Self::Invisible,
        Self::Broken,
        Self::Taunted,
        Self::Phased,
    ];
}

/// One typed assertion compiled directly into Dota VScript and evaluated in `DotaOSS`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AssertionIr {
    pub id: String,
    pub actor: String,
    pub kind: AssertionKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub derivation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_dota_bug: Option<DotaBugRef>,
}

impl AssertionIr {
    #[must_use]
    pub fn new(id: impl Into<String>, actor: impl Into<String>, kind: AssertionKind) -> Self {
        Self {
            id: id.into(),
            actor: actor.into(),
            kind,
            derivation: None,
            expected_dota_bug: None,
        }
    }

    #[must_use]
    pub fn with_dota_bug(mut self, bug: Option<DotaBugRef>) -> Self {
        self.expected_dota_bug = bug;
        self
    }
}

/// Typed property check compiled into inline Lua `assert_*` and checked natively in `DotaOSS`.
///
/// Exact (`*Eq`) variants assert strict equality in deterministic `DotaOSS` while compiling with
/// minimal Dota-only float/regen noise tolerances in emitted `.lua`. Discrete flags (`Alive`,
/// `StatusFlag`, `HasItem`, `HasEffect`, levels, charges) are strictly exact in both backends.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AssertionKind {
    HpEq {
        expected: i32,
    },
    HpRange {
        min: i32,
        max: i32,
    },
    /// Exact beat-based HP check in `DotaOSS`, lowered to `[min, max]` in live Dota 7.42a.
    HpBeatRange {
        exact: i32,
        min: i32,
        max: i32,
    },
    HpDeltaEq {
        from_checkpoint: String,
        expected: i32,
    },
    HpDeltaRange {
        from_checkpoint: String,
        min: i32,
        max: i32,
    },
    /// Exact beat-based HP delta in `DotaOSS`, lowered to `[min, max]` in live Dota 7.42a.
    HpDeltaBeatRange {
        from_checkpoint: String,
        exact: i32,
        min: i32,
        max: i32,
    },
    ManaEq {
        expected: i32,
    },
    ManaRange {
        min: i32,
        max: i32,
    },
    Alive {
        expected: bool,
    },
    PosEq {
        expected: Vec2,
    },
    PosWithin {
        center: Vec2,
        radius: Fixed,
    },
    StatusFlag {
        flag: StatusFlagKind,
        expected: bool,
    },
    HasEffect {
        effect_key: String,
        expected: bool,
    },
    AbilityCooldownEq {
        ability_key: String,
        expected: Duration,
    },
    AbilityCooldownEq10Hz {
        ability_key: String,
        expected: Duration,
    },
    AbilityCooldownRange {
        ability_key: String,
        min: Duration,
        max: Duration,
    },
    AbilityCooldownRange10Hz {
        ability_key: String,
        min: Duration,
        max: Duration,
    },
    AbilityChargesEq {
        ability_key: String,
        expected: u8,
    },
    AbilityLevelEq {
        ability_key: String,
        expected: u8,
    },
    ItemCooldownEq {
        item_key: String,
        expected: Duration,
    },
    ItemCooldownEq10Hz {
        item_key: String,
        expected: Duration,
    },
    ItemCooldownRange {
        item_key: String,
        min: Duration,
        max: Duration,
    },
    ItemCooldownRange10Hz {
        item_key: String,
        min: Duration,
        max: Duration,
    },
    /// Elapsed time until the most recent `AbilityCooldownReady`/`ItemCooldownReady` wait finished.
    CooldownReadyElapsedEq {
        expected: Duration,
        #[serde(default, skip_serializing_if = "is_false")]
        clock_10hz: bool,
    },
    CooldownReadyElapsedRange {
        min: Duration,
        max: Duration,
        #[serde(default, skip_serializing_if = "is_false")]
        clock_10hz: bool,
    },
    ItemChargesEq {
        item_key: String,
        expected: u8,
    },
    HasItem {
        item_key: String,
        expected: bool,
    },
    ArmorEq {
        expected: Fixed,
    },
    ArmorRange {
        min: Fixed,
        max: Fixed,
    },
    MoveSpeedEq {
        expected: Fixed,
    },
    MoveSpeedRange {
        min: Fixed,
        max: Fixed,
    },
    AttackDamageEq {
        expected: i32,
    },
    AttackDamageRange {
        min: i32,
        max: i32,
    },
    DamageTakenEq {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        window: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        damage_kind: Option<DamageKindIr>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        inflictor: Option<String>,
        expected: i32,
    },
    DamageTakenRange {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        window: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        damage_kind: Option<DamageKindIr>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        inflictor: Option<String>,
        min: i32,
        max: i32,
    },
    /// Exact beat-based damage total in `DotaOSS`, lowered to `[min, max]` in live Dota 7.42a.
    DamageTakenBeatRange {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        window: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        damage_kind: Option<DamageKindIr>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        inflictor: Option<String>,
        exact: i32,
        min: i32,
        max: i32,
    },
    OrderRejected {
        expected: bool,
    },
    MaxHpRange {
        min: i32,
        max: i32,
    },
    MaxManaRange {
        min: i32,
        max: i32,
    },
    /// The actor stands farther than `radius` from the point.
    PositionOutside {
        center: Vec2,
        radius: Fixed,
    },
    /// Exact `hp / max_hp` Q16.16 fraction.
    HealthFractionEq {
        expected: Fixed,
    },
    /// Inclusive `hp / max_hp` Q16.16 fraction range.
    HealthFractionRange {
        min: Fixed,
        max: Fixed,
    },
    XpEq {
        expected: i32,
    },
    XpRange {
        min: i32,
        max: i32,
    },
    XpDeltaEq {
        from_checkpoint: String,
        expected: i32,
    },
    XpDeltaRange {
        from_checkpoint: String,
        min: i32,
        max: i32,
    },
    AbilityOn {
        ability_key: String,
        expected: bool,
    },
    RuneExists {
        expected: bool,
    },
    /// Whether `actor` is currently visible (outside fog of war and undetected invis) to `viewer`.
    VisibleTo {
        viewer: String,
        expected: bool,
    },
}

/// Snapshot probe + assertion bundle evaluated at one timeline tick.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CheckpointIr {
    pub label: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub capture_actors: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub assertions: Vec<AssertionIr>,
}

/// Per-damage-type breakdown captured for an actor at a checkpoint.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DamageByKind {
    pub physical: i32,
    pub magical: i32,
    pub pure: i32,
}

/// Structured observable property vector captured for one actor at a checkpoint.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ActorProps {
    pub actor: String,
    pub alive: bool,
    pub hp: i32,
    pub max_hp: i32,
    pub mana: f64,
    pub max_mana: f64,
    pub pos: Pos2,
    pub armor: f64,
    pub magic_resist: f64,
    pub move_speed: f64,
    pub attack_damage_min: i32,
    pub attack_damage_max: i32,
    pub statuses: Vec<StatusFlagKind>,
    pub damage_taken_total: i32,
    #[serde(default)]
    pub hp_loss_taken: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub damage_taken_by_kind: Option<DamageByKind>,
}

/// All actor probes captured at one named checkpoint.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CheckpointCapture {
    pub label: String,
    pub tick: u32,
    pub actors: Vec<ActorProps>,
}

/// Pass/fail result of a single [`AssertionIr`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AssertionOutcome {
    pub id: String,
    pub checkpoint: String,
    pub actor: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub property: String,
    pub passed: bool,
    pub expected: String,
    pub actual: String,
    pub tick: u32,
}

/// Complete native execution output of [`crate::vscript::run_in_dotaoss`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DotaOSSRunResult {
    pub scenario: String,
    pub passed: bool,
    pub total_ticks: u32,
    pub assertions: Vec<AssertionOutcome>,
    pub captures: Vec<CheckpointCapture>,
}

/// One property or assertion discrepancy between `DotaOSS` and real Dota 7.42a.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PropertyDiff {
    pub checkpoint: String,
    pub actor: String,
    pub property: String,
    pub dotaoss_value: String,
    pub dota_value: String,
}

/// Oracle evidence attached when emitting a regression Rust `#[test]`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OracleEvidence {
    pub dota_build: String,
    pub seed: Option<u64>,
    pub summary: String,
    pub diffs: Vec<PropertyDiff>,
}
