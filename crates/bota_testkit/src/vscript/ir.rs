//! Typed, JSON-serializable scenario and assertion intermediate representation (`ScenarioIr`)
//! bridging `bota_testkit`, Dota 7.42a VScript compilation, and Rust test generation.

use bota_proto::{Fixed, Vec2};
use serde::{Deserialize, Serialize};

use crate::ARENA_WEST;

/// Current JSON schema version for [`ScenarioIr`].
pub const SCENARIO_IR_SCHEMA_VERSION: u32 = 1;

/// Complete, self-contained deterministic scenario and assertion specification.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScenarioIr {
    pub schema_version: u32,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    pub setup: SetupIr,
    pub steps: Vec<StepIr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unsupported: Option<UnsupportedReason>,
}

impl ScenarioIr {
    /// Creates a new empty scenario with arena defaults anchored at [`ARENA_WEST`].
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            schema_version: SCENARIO_IR_SCHEMA_VERSION,
            name: name.into(),
            source: None,
            setup: SetupIr::default(),
            steps: Vec::new(),
            unsupported: None,
        }
    }

    /// Returns total scheduled simulation ticks across all [`StepIr::AdvanceTicks`] steps.
    #[must_use]
    pub fn total_ticks(&self) -> u32 {
        self.steps
            .iter()
            .filter_map(|s| match s {
                StepIr::AdvanceTicks { ticks } => Some(*ticks),
                _ => None,
            })
            .fold(0u32, u32::saturating_add)
    }

    /// Returns total number of compiled assertions across all checkpoints.
    #[must_use]
    pub fn assertion_count(&self) -> usize {
        self.steps
            .iter()
            .filter_map(|s| match s {
                StepIr::Checkpoint(cp) => Some(cp.assertions.len()),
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

/// Reason a recorded `bota_testkit` test cannot be lowered faithfully into Dota VScript.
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

/// 2D world position in `bota`'s coordinate frame (`0..MAP_SIZE`, shifted by `MAP_SIZE / 2` from Dota).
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
            x: f64::from(v.x.to_f32()),
            y: f64::from(v.y.to_f32()),
        }
    }

    #[must_use]
    #[allow(
        clippy::float_arithmetic,
        reason = "IR position conversion to fixed-point Vec2"
    )]
    pub fn to_vec2(self) -> Vec2 {
        let scale = f64::from(1u32 << Fixed::FRAC_BITS);
        let x = (self.x * scale)
            .round()
            .clamp(i32::MIN as f64, i32::MAX as f64) as i32;
        let y = (self.y * scale)
            .round()
            .clamp(i32::MIN as f64, i32::MAX as f64) as i32;
        Vec2 {
            x: Fixed { raw: x },
            y: Fixed { raw: y },
        }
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
        }
    }
}

/// Lane creep upgrade tier.
fn is_zero_u8(v: &u8) -> bool {
    *v == 0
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

/// One ordered timeline event in a [`ScenarioIr`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum StepIr {
    AdvanceTicks {
        ticks: u32,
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
}

/// Player/unit orders supported identically in `bota` and Dota 7.42a VScript.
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
    DropItem {
        item_key: String,
        pos: Pos2,
    },
    SwapItems {
        from_slot: u8,
        to_slot: u8,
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
        restore_vitals: bool,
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

/// Observable status flag checked identically in `bota` and Dota 7.42a VScript.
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
}

impl StatusFlagKind {
    /// All supported status flags in canonical order.
    pub const ALL: [Self; 12] = [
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
    ];
}

/// One typed assertion compiled directly into Dota VScript and evaluated in `bota`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AssertionIr {
    pub id: String,
    pub actor: String,
    pub kind: AssertionKind,
}

/// Typed property check compiled into inline Lua `assert_prop(...)` and checked natively in `bota`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AssertionKind {
    HpEq {
        expected: i32,
    },
    HpNear {
        expected: i32,
        tol: i32,
    },
    HpRange {
        min: i32,
        max: i32,
    },
    HpDeltaRange {
        from_checkpoint: String,
        min: i32,
        max: i32,
    },
    ManaEq {
        expected: i32,
    },
    ManaNear {
        expected: i32,
        tol: i32,
    },
    ManaRange {
        min: i32,
        max: i32,
    },
    Alive {
        expected: bool,
    },
    PosNear {
        x: f64,
        y: f64,
        tol: f64,
    },
    StatusFlag {
        flag: StatusFlagKind,
        expected: bool,
    },
    AbilityCooldownNear {
        ability_key: String,
        expected: f64,
        tol: f64,
    },
    AbilityChargesEq {
        ability_key: String,
        expected: u8,
    },
    AbilityLevelEq {
        ability_key: String,
        expected: u8,
    },
    ItemCooldownNear {
        item_key: String,
        expected: f64,
        tol: f64,
    },
    ItemChargesEq {
        item_key: String,
        expected: u8,
    },
    HasItem {
        item_key: String,
        expected: bool,
    },
    ArmorNear {
        expected: f64,
        tol: f64,
    },
    MoveSpeedNear {
        expected: f64,
        tol: f64,
    },
    AttackDamageRange {
        min: i32,
        max: i32,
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
    OrderRejected {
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
    pub passed: bool,
    pub expected: String,
    pub actual: String,
    pub tick: u32,
}

/// Complete native execution output of [`crate::vscript::run_in_bota`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BotaRunResult {
    pub scenario: String,
    pub passed: bool,
    pub total_ticks: u32,
    pub assertions: Vec<AssertionOutcome>,
    pub captures: Vec<CheckpointCapture>,
}

/// One property or assertion discrepancy between `bota` and real Dota 7.42a.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PropertyDiff {
    pub checkpoint: String,
    pub actor: String,
    pub property: String,
    pub bota_value: String,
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
