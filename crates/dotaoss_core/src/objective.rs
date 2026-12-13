//! The map's objectives a match stands up when its rules ask for them
//! ([`ObjectiveSet`]): the Outposts, the Watchers, the Shrines of Wisdom and
//! the Twin Gates of Dota 7.41f, as numbers, places and units.
//!
//! Sources, tagged where each number is used: `[U:n]` and `[A:n]` the lines
//! of the game's `scripts/npc/npc_units.txt` and `npc_abilities.txt` (client
//! 6966, 7.41f; unchanged in 6972); `[ENT:n]` the entity blocks of the map's
//! `maps/dota/entities/default_ents.vents` (7.41f), shifted by half the map
//! like every landmark; `[BIN]` a server convar default or code constant of
//! the 6966 build (6972 for the Twin Gates); `[PN v]` Valve's patch notes of
//! version `v`; `[LIQ page]` Liquipedia's article (read 2026-10-24, the Twin
//! Gate's 2026-11-06); `[FAN page]` the Dota 2 Wiki's.

use dotaoss_proto::{
    AbilityId, Aim, Angle, Fixed, GameSpan, ObjectiveKind, ObjectiveSet, Team, UnitKind, Vec2,
};

use crate::ability::BARE_ABILITY;
use crate::unit::BARE_UNIT;
use crate::{AbilityDef, Pierces, StructureId, TargetFilter, UnitDef, Until, rules};

/// The objectives the simulation stands up and plays.
pub const SIMULATED_OBJECTIVES: ObjectiveSet = ObjectiveSet::of(ObjectiveKind::Watchers)
    .with(ObjectiveKind::Outposts)
    .with(ObjectiveKind::Shrines)
    .with(ObjectiveKind::LotusPools)
    .with(ObjectiveKind::Roshan)
    .with(ObjectiveKind::Tormentor)
    .with(ObjectiveKind::TwinGates);

/// The kind of unit an objective stands as, for those that stand as one.
pub const fn objective_unit(objective: ObjectiveKind) -> Option<UnitKind> {
    match objective {
        ObjectiveKind::Watchers => Some(UnitKind::Watcher),
        ObjectiveKind::Outposts => Some(UnitKind::Outpost),
        ObjectiveKind::Shrines => Some(UnitKind::Shrine),
        ObjectiveKind::LotusPools => Some(UnitKind::LotusPool),
        ObjectiveKind::Roshan => Some(UnitKind::Roshan),
        ObjectiveKind::Tormentor => Some(UnitKind::Tormentor),
        ObjectiveKind::TwinGates => Some(UnitKind::TwinGate),
    }
}

/// Ticks past the horn the Outposts and the Watchers may first be worked:
/// none, the horn itself: the Outposts' entities are `vulnerableoncreepspawn
/// 1` [ENT:193780, ENT:193871], and a Watcher "cannot be activated before the
/// horn" [PN 7.39].
pub const OBJECTIVES_OPEN_AFTER_HORN: u32 = 0;

// Outposts (`npc_dota_watch_tower`) and `ability_capture` [A:142-163].

/// Outpost health [U:3866]; it is invulnerable all the same.
pub const OUTPOST_HP: i32 = 450;
/// How near a hero must stand to capture an Outpost: `AbilityCastRange`.
pub const CAPTURE_RANGE: i32 = 300;
/// Ticks one hero channels to capture an Outpost alone: `base_capture_time`
/// 6.0. Several heroes of one side channelling at it share it: 6 s over
/// their number (`ally_exponent` 1.0) [LIQ Outpost].
pub const CAPTURE_DURATION: GameSpan = rules::seconds(6);
pub const CAPTURE_TICKS: u32 = rules::dota_ticks(CAPTURE_DURATION);

/// One Outpost of a map: where it stands, the side it starts with and that
/// guards it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutpostDef {
    /// Where it stands.
    pub at: Vec2,
    /// The side on whose half it stands: it holds the Outpost at the start,
    /// and the other side may capture it only once one of this side's
    /// tier-two towers has fallen [LIQ Buildings, Neutral Buildings; LOC
    /// `DOTA_Tooltip_modifier_watch_tower_invulnerable_Description`].
    pub home: Team,
}

/// The Dota map's two Outposts [PN 7.38: the corner ones are gone].
pub use crate::map_data::DOTA_OUTPOSTS;

/// When the other side may capture an Outpost of its home side: once any
/// of that side's tier-two towers is down.
pub const OUTPOST_OPENS: Until = Until::AnyOf(&[
    Until::Down(StructureId::Tower {
        lane: rules::LANE_MID,
        tier: 2,
    }),
    Until::Down(StructureId::Tower {
        lane: rules::LANE_TOP,
        tier: 2,
    }),
    Until::Down(StructureId::Tower {
        lane: rules::LANE_BOT,
        tier: 2,
    }),
]);

/// An Outpost: an invulnerable building with no attack and no sight of its
/// own (7.33: "Outposts no longer provide vision"), on the filler hull
/// [U:3853-3879].
pub const OUTPOST: UnitDef = UnitDef {
    template: crate::Template::Unit("npc_dota_watch_tower"),
    kind: UnitKind::Outpost,
    max_hp: OUTPOST_HP,
    collision: rules::FILLER_COLLISION,
    bound: rules::FILLER_BOUND,
    invulnerable: true,
    ..BARE_UNIT
};

/// Every hero's hidden `ability_capture`: a channel at an Outpost of the
/// other side, from [`CAPTURE_RANGE`].
pub const CAPTURE: AbilityDef = AbilityDef {
    behavior: BARE_ABILITY.behavior.and(
        crate::Behavior::IGNORE_SILENCE.when(crate::wave_data::OUTPOST_CAPTURE_IGNORES_SILENCE),
    ),
    id: AbilityId::CAPTURE,
    key: "ability_capture",

    aim: Aim::Unit,
    max_level: 1,
    passive: false,
    mana: &[0],
    cooldown: &[0],
    range: CAPTURE_RANGE,
    duration: CAPTURE_TICKS,
    pierces: Pierces::Yes,
    granted_at: Some(1),
    hidden: true,
    targets: TargetFilter::of(&[UnitKind::Outpost], false),
    // Objective interactions charge no Magic Stick (ValveSoftware/Dota2-Gameplay issue 32850).
    procs_magic_stick: false,
    ..BARE_ABILITY
};

// Watchers (`npc_dota_lantern`) and `ability_lamp_use` [A:168-194].

/// Watcher health [U:21469]; it is invulnerable all the same.
pub const WATCHER_HP: i32 = 100;
/// How far a lit Watcher sees for its side by day [U:21481]; ground sight
/// [LIQ Watcher].
pub const WATCHER_DAY_VISION: i32 = 800;
/// How far a lit Watcher sees for its side by night [U:21482].
pub const WATCHER_NIGHT_VISION: i32 = 450;
/// How near a hero must stand to light a Watcher: `AbilityCastRange` 200
/// [PN 7.39c].
pub const LAMP_RANGE: i32 = 200;
/// Ticks a hero channels to light or put out a Watcher: `AbilityChannelTime`
/// 1.0 [PN 7.40], whoever else channels.
pub const LAMP_CHANNEL: GameSpan = rules::seconds(1);
pub const LAMP_CHANNEL_TICKS: u32 = rules::dota_ticks(LAMP_CHANNEL);
/// Ticks a lit Watcher sees for its side: `active_duration` 420.
pub const LAMP_LIT: GameSpan = rules::seconds(420);
pub const LAMP_LIT_TICKS: u32 = rules::dota_ticks(LAMP_LIT);
/// Ticks a Watcher put out by the other side stays out: `inactive_duration`
/// 120.
pub const LAMP_OFF: GameSpan = rules::seconds(120);
pub const LAMP_OFF_TICKS: u32 = rules::dota_ticks(LAMP_OFF);

/// The Dota map's ten Watchers, all of the neutral team; none stands within
/// about 2300 of the mid lane since 7.40.
pub use crate::map_data::DOTA_WATCHERS;

/// A Watcher: an invulnerable lantern of the neutral team, on the small hull
/// [U:21460-21482]. Its sight is the neutral team's; a side sees through it
/// only while it is lit for that side.
pub const WATCHER: UnitDef = UnitDef {
    template: crate::Template::Unit("npc_dota_lantern"),
    kind: UnitKind::Watcher,
    max_hp: WATCHER_HP,
    day_vision: WATCHER_DAY_VISION,
    night_vision: WATCHER_NIGHT_VISION,
    collision: rules::RANGED_CREEP_COLLISION,
    bound: rules::RANGED_CREEP_BOUND,
    invulnerable: true,
    ..BARE_UNIT
};

/// Every hero's hidden `ability_lamp_use`: a channel at a Watcher of either
/// team, from [`LAMP_RANGE`]; `IGNORE_SILENCE`, so a silence does not stop
/// it [LIQ Watcher].
pub const LAMP_USE: AbilityDef = AbilityDef {
    behavior: BARE_ABILITY.behavior.and(crate::Behavior::IGNORE_SILENCE),
    id: AbilityId::LAMP_USE,
    key: "ability_lamp_use",

    aim: Aim::Unit,
    max_level: 1,
    passive: false,
    mana: &[0],
    cooldown: &[0],
    range: LAMP_RANGE,
    duration: LAMP_CHANNEL_TICKS,
    pierces: Pierces::Yes,
    granted_at: Some(1),
    hidden: true,
    targets: TargetFilter::of(&[UnitKind::Watcher], true),
    // Objective interactions charge no Magic Stick (ValveSoftware/Dota2-Gameplay issue 32850).
    procs_magic_stick: false,
    ..BARE_ABILITY
};

// Shrines of Wisdom (`npc_dota_xp_fountain`) and `ability_xp_fountain`
// [A:375-395].

/// Shrine health [U:21855-21914]; it is invulnerable all the same.
pub const SHRINE_HP: i32 = 1750;
/// How near a hero must stand to gather a Shrine: `radius`.
pub const SHRINE_RADIUS: i32 = 300;
/// Ticks a side's heroes must stand in a Shrine's radius to gather it:
/// `countdown_time` 3 [PN 7.38].
pub const SHRINE_COUNTDOWN: GameSpan = rules::seconds(3);
pub const SHRINE_COUNTDOWN_TICKS: u32 = rules::dota_ticks(SHRINE_COUNTDOWN);
/// Ticks past the horn a Shrine first holds experience: 7:00 [LIQ Shrine of
/// Wisdom].
pub const SHRINE_FIRST: GameSpan = rules::seconds(7 * 60);
pub const SHRINE_FIRST_AFTER_HORN: u32 = rules::dota_ticks(SHRINE_FIRST);
/// Ticks between two activations: `dota_xp_fountain_activation_interval`
/// 420 [BIN], bound to the game clock, not to the last gathering [PN 7.38].
pub const SHRINE_PERIOD: GameSpan = rules::seconds(420);
pub const SHRINE_PERIOD_TICKS: u32 = rules::dota_ticks(SHRINE_PERIOD);
/// Experience of the first activation [PN 7.41: "200 base and 300 per
/// subsequent shrine (200/500/800 etc)"].
pub const SHRINE_XP_FIRST: i32 = 200;
/// Experience each later activation adds (Dota 7.42: "Wisdom Shrine experience decreased from
/// 200 + 300 per subsequent use to 200 + 200 per subsequent use").
pub const SHRINE_XP_STEP: i32 = 200;

/// The Dota map's two Shrines of Wisdom.
pub use crate::map_data::DOTA_SHRINES;

/// A Shrine of Wisdom: an invulnerable building of the neutral team with no
/// sight, a plaza with no body that heroes walk onto and stand in, as Dota
/// 7.41f plays it (the filler hull of its `BoundsHullName` [U:21855-21914]
/// blocks nothing there; its kind is `walkable`), with the filler's bound
/// [LIQ Shrine of Wisdom].
pub const SHRINE: UnitDef = UnitDef {
    template: crate::Template::Unit("npc_dota_xp_fountain"),
    kind: UnitKind::Shrine,
    max_hp: SHRINE_HP,
    collision: 0,
    bound: rules::FILLER_BOUND,
    invulnerable: true,
    ..BARE_UNIT
};

/// The activations of the Shrines the game clock has passed by `clock`,
/// counted from one; zero before the first.
pub fn shrine_activations(clock: u32, schedule: impl Into<rules::MatchSchedule>) -> u32 {
    let schedule = schedule.into();
    let Some(first) = schedule.after_horn(SHRINE_FIRST) else {
        return 0;
    };
    let first = first.index();
    if clock < first {
        0
    } else {
        (clock - first) / schedule.ticks(SHRINE_PERIOD) + 1
    }
}

/// Experience a Shrine gathered on its `activation`, counted from one,
/// gives: 200, 400, 600 and on, the activation read off the game clock.
pub const fn shrine_xp(activation: u32) -> i32 {
    let later = activation.saturating_sub(1);
    SHRINE_XP_FIRST + SHRINE_XP_STEP * later as i32
}

// Twin Gates (`npc_dota_unit_twin_gate`) and `twin_gate_portal_warp`
// [U:20700-20788, A:255-282].

/// Twin Gate health [U:20774]; it is invulnerable all the same [LIQ
/// Buildings/Neutral Buildings: "permanently invulnerable"].
pub const TWIN_GATE_HP: i32 = 450;
/// How far a Twin Gate sees round it, by day and by night [U:20786-20787],
/// for the neutral team it stands for: no side sees through it ("enemies
/// cannot see when a Twin Gate gets used without having vision over them"
/// [LIQ Buildings/Neutral Buildings]).
pub const TWIN_GATE_VISION: i32 = 500;
/// How near a unit must stand to channel a warp: `AbilityCastRange` 200
/// [A:273].
pub const WARP_RANGE: i32 = 200;
/// Maximum center-to-center distance from the Twin Gate before a warp channel cancels (`stop_distance` 500).
pub const WARP_STOP_DISTANCE: i32 = 500;
/// Ticks a warp channels: `AbilityChannelTime` 4.0 [A:267]; 3 s at 7.33,
/// "Increased channel time for Twin Gates by 1 second" [PN 7.33b].
pub const WARP_CHANNEL: GameSpan = rules::seconds(4);
pub const WARP_CHANNEL_TICKS: u32 = rules::dota_ticks(WARP_CHANNEL);
/// Mana a warp costs: `AbilityManaCost` 30 [A:268]; "Twin Gate mana cost
/// decreased from 75 to 30" [PN 7.40]. Given back when the channel is broken
/// off [PN 7.40: "Twin Gates now refund the mana cost if the teleporting
/// channel was interrupted"]; free to a unit with no mana at all [PN 7.35:
/// "Units without mana can use Twin Gates for free"].
pub const WARP_MANA: i32 = 30;
/// Where a warp lands: the other gate's centre moved 140 along the map's
/// y axis, south, the way both gates face (yaw 270 and 267.6 [ENT:193962,
/// ENT:194065]). The server's `twin_gate_portal_warp` adds -140.0 to the
/// other gate's origin's y (+140.0 to its x for the Templar gates of
/// another mode only) and finds clear space for the unit there [BIN]; the
/// unit is then turned to face away from the gate it came out of [BIN].
pub const WARP_EXIT_SOUTH: i32 = 140;

/// One Twin Gate of a map: where it stands, which way it faces and where a
/// unit that warps to it comes out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TwinGateDef {
    /// Where it stands.
    pub at: Vec2,
    /// The way it faces.
    pub facing: Angle,
    /// Where a unit carried to it lands, before open ground is looked for
    /// round it: [`WARP_EXIT_SOUTH`] south of `at`.
    pub exit: Vec2,
    /// The side whose look it takes on: Dota draws `npc_dota_portal1`, the
    /// north-western gate, in the Dire's colours and the other in the
    /// Radiant's [BIN: `modifier_twin_gate_fx` picks
    /// `team_portal_dire_ambient.vpcf` for `npc_dota_portal1`]; it belongs
    /// to neither [LIQ Buildings/Neutral Buildings].
    pub look: Team,
}

/// A Twin Gate at a world spot given in hundredths of a unit, already
/// shifted by half the map, facing `yaw` in hundredths of a degree.
pub(crate) const fn twin_gate(
    x_hundredths: i32,
    y_hundredths: i32,
    yaw_hundredths: i32,
    look: Team,
) -> TwinGateDef {
    let at = Vec2 {
        x: Fixed::from_ratio(x_hundredths, 100),
        y: Fixed::from_ratio(y_hundredths, 100),
    };
    TwinGateDef {
        at,
        facing: Angle {
            brads: ((yaw_hundredths as i64 * 65536 + 18_000) / 36_000) as u16,
        },
        exit: Vec2 {
            x: at.x,
            y: Fixed::from_ratio(y_hundredths - WARP_EXIT_SOUTH * 100, 100),
        },
        look,
    }
}

/// The Dota map's two Twin Gates, at the map's north-western and
/// south-eastern corners [PN 7.38, PN 7.41]; each carries to the other.
pub use crate::map_data::DOTA_TWIN_GATES;

/// A Twin Gate: an invulnerable building of the neutral team on the filler
/// hull, with no attack and no mana [U:20700-20788; LIQ Twin Gate].
pub const TWIN_GATE: UnitDef = UnitDef {
    template: crate::Template::Unit("npc_dota_unit_twin_gate"),
    kind: UnitKind::TwinGate,
    max_hp: TWIN_GATE_HP,
    day_vision: TWIN_GATE_VISION,
    night_vision: TWIN_GATE_VISION,
    collision: rules::FILLER_COLLISION,
    bound: rules::FILLER_BOUND,
    invulnerable: true,
    ..BARE_UNIT
};

/// Every unit's hidden `twin_gate_portal_warp` [A:255-282]: a channel at a
/// Twin Gate from [`WARP_RANGE`] that carries its caster to the other gate.
/// No cooldown, at any time of the match: the ability has no
/// `AbilityCooldown` and nothing in the patch notes or the server's convars
/// opens the gates later. `IGNORE_SILENCE`; `ROOT_DISABLES`, and since 7.41e
/// a root breaks it off too [PN 7.41e: "Channeling the Twin Gate can now be
/// interrupted by root"]; damage does not, as it breaks off no channel. Any
/// unit holds it, a courier too ("This is an innate ability for all units";
/// "can be initiated by any unit, except for illusions that cannot cast
/// abilities" [LIQ Twin Gate; FAN Twin Gate]); an illusion casts nothing, so
/// none warps. `IGNORE_SILENCE` asks nothing of the simulation yet: it has no
/// silence. `DONT_CANCEL_CHANNEL` [A:262]: clicking the gate again while the
/// warp runs leaves it running. A teleport by Dota's Teleport Classification
/// [PN 7.37], so "Teleports Require Hold/Stop to Cancel" covers it [LIQ Game
/// Settings]. It charges no Magic Stick: Valve's tracker has objective
/// interactions charge none (ValveSoftware/Dota2-Gameplay issue 32850), and a
/// 7.41 update fixed "Crystal Maiden's Glacier Guard triggering when using
/// the Twin Gates", an on-cast effect the warp is not to set off.
pub const TWIN_GATE_WARP: AbilityDef = AbilityDef {
    behavior: BARE_ABILITY
        .behavior
        .and(crate::Behavior::ROOT_DISABLES)
        .and(crate::Behavior::DONT_CANCEL_CHANNEL)
        .and(crate::Behavior::IGNORE_SILENCE),
    id: AbilityId::TWIN_GATE_WARP,
    key: "twin_gate_portal_warp",

    aim: Aim::Unit,
    max_level: 1,
    passive: false,
    mana: &[WARP_MANA],
    cooldown: &[0],
    range: WARP_RANGE,
    duration: WARP_CHANNEL_TICKS,
    pierces: Pierces::Yes,
    granted_at: Some(1),
    hidden: true,
    free_without_mana: true,
    every_unit: true,
    teleport: true,
    procs_magic_stick: false,
    targets: TargetFilter::of(&[UnitKind::TwinGate], false),
    ..BARE_ABILITY
};

// Tormentor (`npc_dota_miniboss`) and its four 7.42a abilities:
// `miniboss_unyielding_shield`, `miniboss_reflect`, `miniboss_radiance`, and `miniboss_alleviation`.

const MB_UNIT: &crate::ScriptData = &crate::roshan_data::MINIBOSS_UNIT;
const MB_SHIELD: &crate::ScriptData = &crate::roshan_data::MINIBOSS_UNYIELDING_SHIELD;
const MB_REFLECT: &crate::ScriptData = &crate::roshan_data::MINIBOSS_REFLECT;
const MB_RADIANCE: &crate::ScriptData = &crate::roshan_data::MINIBOSS_RADIANCE;
const MB_ALLEVIATION: &crate::ScriptData = &crate::roshan_data::MINIBOSS_ALLEVIATION;

/// Ticks after the horn when the Tormentor first spawns: 15:00 (`dota_tormentor_spawn_time` 900; PN 7.42).
pub const TORMENTOR_SPAWN: GameSpan = rules::seconds(15 * 60);
pub const TORMENTOR_SPAWN_AFTER_HORN: u32 = rules::dota_ticks(TORMENTOR_SPAWN);
/// Deterministic respawn delay after each Tormentor death: 10:00 (`dota_tormentor_respawn_time_base` 600).
pub const TORMENTOR_RESPAWN: GameSpan = rules::seconds(10 * 60);
pub const TORMENTOR_RESPAWN_TICKS: u32 = rules::dota_ticks(TORMENTOR_RESPAWN);
/// Ticks after a day/night transition before a living Tormentor relocates between chasms (3.4 s = 102 ticks).
pub const TORMENTOR_RELOCATE_DELAY: GameSpan = GameSpan::from_millis(3400);
pub const TORMENTOR_RELOCATE_DELAY_TICKS: u32 = rules::dota_ticks(TORMENTOR_RELOCATE_DELAY);
/// Period of each Tormentor minute-scaling step from the horn: 60 s.
pub const TORMENTOR_UPGRADE_PERIOD_TICKS: u32 = rules::dota_ticks(rules::MINUTE);

/// Base Unyielding Shield capacity (`damage_absorb` 4000).
pub const TORMENTOR_SHIELD_BASE: i32 = MB_SHIELD.first("damage_absorb").int();
/// Bonus Unyielding Shield capacity per minute interval (`absorb_bonus_per_interval` 50).
pub const TORMENTOR_SHIELD_PER_INTERVAL: i32 = MB_SHIELD.first("absorb_bonus_per_interval").int();
/// Base Unyielding Shield regeneration per second (`regen_per_second` 20).
pub const TORMENTOR_SHIELD_REGEN_BASE: i32 = MB_SHIELD.first("regen_per_second").int();
/// Bonus Unyielding Shield regeneration per second per minute interval (`regen_bonus_per_interval` 5).
pub const TORMENTOR_SHIELD_REGEN_PER_INTERVAL: i32 =
    MB_SHIELD.first("regen_bonus_per_interval").int();

/// Base Reflect share in per-mille (`passive_reflection_pct` 15% = 150).
pub const TORMENTOR_REFLECT_BASE_PERMILLE: i32 = MB_REFLECT.first("passive_reflection_pct").0 / 100;
/// Bonus Reflect share per minute interval in per-mille (`passive_reflection_bonus_per_interval` 1.5% = 15).
pub const TORMENTOR_REFLECT_PER_INTERVAL_PERMILLE: i32 =
    MB_REFLECT.first("passive_reflection_bonus_per_interval").0 / 100;
/// Bonus Reflect share per prior Tormentor death in per-mille (`passive_reflection_bonus_per_kill` 5% = 50).
pub const TORMENTOR_REFLECT_PER_KILL_PERMILLE: i32 =
    MB_REFLECT.first("passive_reflection_bonus_per_kill").0 / 100;
/// Maximum kill-scaled Reflect bonus in per-mille (`passive_reflection_max_from_kills` 30% = 300).
pub const TORMENTOR_REFLECT_MAX_KILL_PERMILLE: i32 =
    MB_REFLECT.first("passive_reflection_max_from_kills").0 / 100;
/// Nominal radius around the Tormentor within which heroes split reflected damage (`radius` 1200).
pub const TORMENTOR_REFLECT_RADIUS: i32 = MB_REFLECT.first("radius").int();
/// Multiplier applied to the per-hero reflected share dealt to nearby illusions (PN 7.33 / 7.33b: 200%).
pub const TORMENTOR_REFLECT_ILLUSION_MULT: i32 = 2;

/// Nominal radius of The Shining (`miniboss_radiance` `aura_radius` 1000).
pub const TORMENTOR_SHINING_RADIUS: i32 = MB_RADIANCE.first("aura_radius").int();
/// Base raw magical DPS of The Shining (`aura_damage` 20).
pub const TORMENTOR_SHINING_BASE_DPS: i32 = MB_RADIANCE.first("aura_damage").int();
/// Additional raw magical DPS of The Shining per elapsed minute (`aura_damage_per_upgrade` 2).
pub const TORMENTOR_SHINING_DPS_PER_INTERVAL: i32 =
    MB_RADIANCE.first("aura_damage_per_upgrade").int();
/// Pulse cadence of The Shining (`aura_interval` 0.2 s = 6 ticks).
pub const TORMENTOR_SHINING_INTERVAL: GameSpan = MB_RADIANCE.first("aura_interval").secs().span();
pub const TORMENTOR_SHINING_INTERVAL_TICKS: u32 = rules::dota_ticks(TORMENTOR_SHINING_INTERVAL);
/// Combat activity window of The Shining after taking damage (`attack_timer_duration` 10 s = 300 ticks).
pub const TORMENTOR_SHINING_ACTIVE_TICKS: u16 =
    MB_RADIANCE.first("attack_timer_duration").secs().ticks() as u16;

/// Nominal radius of post-death Alleviation (`miniboss_alleviation` `radius` 900).
pub const TORMENTOR_ALLEVIATION_RADIUS: i32 = MB_ALLEVIATION.first("radius").int();
/// Duration of post-death Alleviation emitter (`aura_duration` 15 s = 450 ticks).
pub const TORMENTOR_ALLEVIATION_DURATION_TICKS: u16 =
    MB_ALLEVIATION.first("aura_duration").secs().ticks() as u16;
/// Standard 0.5 s (15-tick) aura linger on `modifier_miniboss_alleviation_active`.
pub const TORMENTOR_ALLEVIATION_LINGER_TICKS: u32 = rules::AURA_LINGER_TICKS;
/// Maximum-health regeneration per second granted by Alleviation in milli-percent (`hp_restoration_pct` 2.25% = 2250).
pub const TORMENTOR_ALLEVIATION_REGEN_MILLI_PCT: i32 = MB_ALLEVIATION.first("hp_restoration_pct").0;

/// Base unreliable gold per non-Shard player on Tormentor death (125 on 1st kill, +50 per later kill).
pub const TORMENTOR_KILL_GOLD_BASE: i32 = 125;
/// Additional unreliable gold per prior Tormentor kill paid to non-Shard recipients on 2nd+ kills.
pub const TORMENTOR_KILL_GOLD_PER_PRIOR_FALL: i32 = 50;
/// Unreliable gold per player on 2nd+ Tormentor kills when all teammates already hold Aghanim's Shard.
pub const TORMENTOR_ALL_SHARDED_GOLD: i32 = 415;

/// Dota's Tormentor chasms, southeast by day and northwest by night.
pub use crate::map_data::{TORMENTOR_DAY_CHASM, TORMENTOR_NIGHT_CHASM};

/// The Tormentor (`npc_dota_miniboss`): immobile ancient boss with 1 HP, 20 HP/s base regen,
/// 20 armor (floored at 0), 55% magic resistance, 0% status resistance, and no attack.
pub const TORMENTOR: UnitDef = UnitDef {
    template: crate::Template::Unit("npc_dota_miniboss"),
    kind: UnitKind::Tormentor,
    forced_move_immune: true,
    base_level: 1,
    max_hp: MB_UNIT.first("StatusHealth").int(),
    hp_regen: crate::per_tick_of(MB_UNIT.first("StatusHealthRegen")),
    armor: MB_UNIT.first("ArmorPhysical").int(),
    min_armor: Some(0),
    magic_resist_pct: MB_UNIT.first("MagicalResistance").int(),
    move_speed: MB_UNIT.first("MovementSpeed").int(),
    day_vision: MB_UNIT.first("VisionDaytimeRange").int(),
    night_vision: MB_UNIT.first("VisionNighttimeRange").int(),
    collision: rules::HERO_COLLISION,
    bound: rules::HERO_BOUND,
    ancient: MB_UNIT.first("IsAncient").int() != 0,
    ..BARE_UNIT
};

/// Tormentor's passive `miniboss_unyielding_shield`.
pub const MINIBOSS_UNYIELDING_SHIELD_DEF: AbilityDef = AbilityDef {
    id: AbilityId::MINIBOSS_UNYIELDING_SHIELD,
    key: "miniboss_unyielding_shield",
    max_level: 1,
    passive: true,
    granted_at: Some(1),
    procs_magic_stick: false,
    ..BARE_ABILITY
};

/// Tormentor's passive `miniboss_reflect`.
pub const MINIBOSS_REFLECT_DEF: AbilityDef = AbilityDef {
    id: AbilityId::MINIBOSS_REFLECT,
    key: "miniboss_reflect",
    max_level: 1,
    passive: true,
    granted_at: Some(1),
    procs_magic_stick: false,
    ..BARE_ABILITY
};

/// Tormentor's passive `miniboss_radiance` (The Shining).
pub const MINIBOSS_RADIANCE_DEF: AbilityDef = AbilityDef {
    id: AbilityId::MINIBOSS_RADIANCE,
    key: "miniboss_radiance",
    max_level: 1,
    passive: true,
    granted_at: Some(1),
    procs_magic_stick: false,
    ..BARE_ABILITY
};

/// Tormentor's passive `miniboss_alleviation` (Alleviation).
pub const MINIBOSS_ALLEVIATION_DEF: AbilityDef = AbilityDef {
    id: AbilityId::MINIBOSS_ALLEVIATION,
    key: "miniboss_alleviation",
    max_level: 1,
    passive: true,
    granted_at: Some(1),
    procs_magic_stick: false,
    ..BARE_ABILITY
};

/// Whole minute intervals elapsed since the horn for Tormentor recovery, Reflect, and Shining scaling.
pub fn tormentor_intervals(clock: u32, schedule: impl Into<rules::MatchSchedule>) -> u32 {
    let schedule = schedule.into();
    clock.saturating_sub(schedule.horn().index()) / schedule.ticks(rules::MINUTE)
}

/// Clock-continuous Unyielding Shield capacity `4000 + 50 * elapsed_ticks / ticks_per_minute`.
pub fn tormentor_shield_cap_fixed(clock: u32, schedule: impl Into<rules::MatchSchedule>) -> Fixed {
    let schedule = schedule.into();
    let elapsed = clock.saturating_sub(schedule.horn().index()) as i64;
    let base_raw = Fixed::from_int(TORMENTOR_SHIELD_BASE).raw as i64;
    let bonus_raw = (elapsed
        .saturating_mul(TORMENTOR_SHIELD_PER_INTERVAL as i64)
        .saturating_mul(Fixed::ONE.raw as i64))
        / schedule.ticks(rules::MINUTE) as i64;
    let total = base_raw.saturating_add(bonus_raw);
    let raw = if total > i32::MAX as i64 {
        i32::MAX
    } else if total < 0 {
        0
    } else {
        total as i32
    };
    Fixed { raw }
}

/// Unyielding Shield regeneration per second after `intervals` completed minutes from the horn.
pub const fn tormentor_shield_regen_per_sec(intervals: u32) -> i32 {
    let scaled = (intervals as i64).saturating_mul(TORMENTOR_SHIELD_REGEN_PER_INTERVAL as i64);
    let total = (TORMENTOR_SHIELD_REGEN_BASE as i64).saturating_add(scaled);
    if total > i32::MAX as i64 {
        i32::MAX
    } else {
        total as i32
    }
}

/// Raw magical damage pool emitted per 0.2 s pulse of The Shining after `intervals` completed minutes.
pub const fn tormentor_shining_pulse_pool(intervals: u32) -> Fixed {
    let dps = (TORMENTOR_SHINING_BASE_DPS as i64).saturating_add(
        (intervals as i64).saturating_mul(TORMENTOR_SHINING_DPS_PER_INTERVAL as i64),
    );
    let raw = dps
        .saturating_mul(TORMENTOR_SHINING_INTERVAL.millis() as i64)
        .saturating_mul(Fixed::ONE.raw as i64)
        / 1000;
    let clamped = if raw > i32::MAX as i64 {
        i32::MAX
    } else if raw < 0 {
        0
    } else {
        raw as i32
    };
    Fixed { raw: clamped }
}

/// Passive reflection share in per-mille (`1000` = `100%`) at `intervals` minutes and `prior_kills`.
pub const fn tormentor_reflect_permille(intervals: u32, prior_kills: u32) -> i32 {
    let raw_kill = TORMENTOR_REFLECT_PER_KILL_PERMILLE * prior_kills as i32;
    let kill_bonus = if raw_kill > TORMENTOR_REFLECT_MAX_KILL_PERMILLE {
        TORMENTOR_REFLECT_MAX_KILL_PERMILLE
    } else {
        raw_kill
    };
    TORMENTOR_REFLECT_BASE_PERMILLE
        + TORMENTOR_REFLECT_PER_INTERVAL_PERMILLE * intervals as i32
        + kill_bonus
}

/// Unreliable gold paid to each non-Shard recipient on the `falls`-th Tormentor kill (`falls >= 1`).
pub const fn tormentor_kill_gold(falls: u32) -> i32 {
    TORMENTOR_KILL_GOLD_BASE + TORMENTOR_KILL_GOLD_PER_PRIOR_FALL * falls.saturating_sub(1) as i32
}
