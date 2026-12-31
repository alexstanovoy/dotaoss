//! What every hero's and courier's ability does at each moment of its life:
//! a hook table with one row to each of their entries of
//! [`dotaoss_core::ABILITIES`]. A neutral's ability is data its mechanics read
//! ([`World::cast_spell`](crate::game::World::cast_spell)).

use dotaoss_core::{ABILITY_COUNT, NeutralAbility};
use dotaoss_proto::{AbilityId, Target};

use crate::game::{Entity, World};

/// Post-cast cooldown adjustment returned by an ability cast (`None`: cast refused).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CooldownAdjust {
    None,
    Reduce(u32),
    Halve,
    Set(u32),
    Skip,
}

impl CooldownAdjust {
    pub const fn apply(self, cooldown: u32) -> Option<u32> {
        match self {
            Self::None => Some(cooldown),
            Self::Reduce(ticks) => Some(cooldown.saturating_sub(ticks)),
            Self::Halve => Some(cooldown / 2),
            Self::Set(ticks) => Some(ticks),
            Self::Skip => None,
        }
    }
}

/// What a cast comes to: `None` where it was refused, and then nothing is spent.
pub type CastResult = Option<CooldownAdjust>;

/// A cast that went off and leaves its cooldown as it is.
pub const WENT_OFF: CastResult = Some(CooldownAdjust::None);

/// One cast of an ability, as its hooks are handed it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CastCx {
    pub caster: Entity,
    pub ability: AbilityId,
    /// The caster's level of the ability, counted from zero.
    pub level: usize,
    pub target: Target,
}

impl CastCx {
    pub fn at_level(caster: Entity, ability: AbilityId, level: usize, target: Target) -> Self {
        Self {
            caster,
            ability,
            level,
            target,
        }
    }

    /// A cast at the level `caster` has of `ability`.
    pub fn of(world: &World, caster: Entity, ability: AbilityId, target: Target) -> Self {
        Self::at_level(caster, ability, level_of(world, caster, ability), target)
    }
}

/// At the cast point.
pub type CastHook = fn(&mut World, CastCx) -> CastResult;

/// What is left of a cast that the target's spell block stopped.
pub type BlockedHook = fn(&mut World, CastCx);

/// Per-tick channel hook (`false`: breaks off).
pub type DuringHook = fn(&mut World, Entity, Target) -> bool;

/// What an ability does when it ends.
pub type EndHook = fn(&mut World, Entity, Target);

/// A cast that went off or not, and leaves its cooldown as it is.
#[inline]
pub fn plain(went: bool) -> CastResult {
    went.then_some(CooldownAdjust::None)
}

/// Which level of an ability its caster has learned, counted from zero,
/// clamped to the last rank, the Scepter's extra ranks included.
pub fn level_of(world: &World, caster: Entity, id: AbilityId) -> usize {
    let level = world.carried_level(caster, id);
    if level == 5
        && world.cast_tracking.reflecting
        && dotaoss_core::heroes::winter_wyvern::edda_can_upgrade(id)
    {
        return 4;
    }
    let book_cap = world
        .abilities
        .get(caster)
        .map_or(0, |book| book.max_level(id));
    // The Scepter's extra ranks sit above the book's last learnable rank.
    let cap = (book_cap + world.scepter_ability_levels(caster, id)).max(1);
    usize::from(level.clamp(1, cap) - 1)
}

/// The rows of a hook table: an ability, the [`World`] method that casts it, then each other moment
/// of its life that does something, by its field of [`AbilityHooks`]. A row of an ability alone does
/// nothing.
#[macro_export]
macro_rules! hook_rows {
    ($($id:expr $(=> $cast:ident $(, $moment:ident $hook:ident)*)?;)*) => {
        &[$((
            $id,
            $crate::game::AbilityHooks {
                $(
                    on_cast: $crate::game::World::$cast,
                    $($moment: $crate::game::World::$hook,)*
                )?
                ..$crate::game::INERT
            },
        )),*]
    };
}
#[cfg(any(test, feature = "testing"))]
pub use hook_rows;

/// What one ability does at each moment of its life.
#[derive(Clone, Copy)]
pub struct AbilityHooks {
    /// At the cast point. `None`: nothing happened and nothing is spent.
    pub on_cast: CastHook,
    /// Every tick it runs on. `false`: it breaks off.
    pub on_during: DuringHook,
    /// Broken off by an order, a stun, the caster falling, or its own
    /// `false`.
    pub on_cancel: EndHook,
    /// Run to the end of its duration.
    pub on_complete: EndHook,
    /// Caster-side effect that still runs when a target's spell block absorbs the cast.
    pub on_blocked: BlockedHook,
    /// When the cast-point windup begins (`ActionPhase::Before`).
    pub on_windup_start: EndHook,
    /// When a cast-point windup is cancelled or interrupted before the cast point completes.
    pub on_windup_cancel: EndHook,
}

/// Does nothing at all, so a row names only the moments that do something.
pub const INERT: AbilityHooks = AbilityHooks {
    on_cast: |_, _| None,
    on_during: |_, _, _| true,
    on_cancel: |_, _, _| {},
    on_complete: |_, _, _| {},
    on_blocked: |_, _| {},
    on_windup_start: |_, _, _| {},
    on_windup_cancel: |_, _, _| {},
};

/// The hooks of every hero's and courier's ability, each by its id. Passives, innates and retired
/// abilities have no row.
const HOOKS: &[(AbilityId, AbilityHooks)] = hook_rows! {
    AbilityId::MEAT_HOOK => cast_hook;
    AbilityId::ROT => toggle_rot;
    AbilityId::DISMEMBER => dismember_takes_hold, on_during dismember_holds,
        on_cancel dismember_lets_go, on_complete dismember_lets_go;
    AbilityId::MEAT_SHIELD => cast_meat_shield;
    AbilityId::CAPTURE => capture_begins, on_during capture_goes_on, on_cancel capture_breaks_off,
        on_complete capture_completes;
    AbilityId::LAMP_USE => lamp_begins, on_during lamp_goes_on, on_complete lamp_completes;
    AbilityId::TWIN_GATE_WARP => warp_begins, on_during warp_goes_on, on_cancel warp_breaks_off,
        on_complete warp_completes;
    AbilityId::BURST => courier_burst;
    AbilityId::RETURN_ITEMS => courier_return_items;
    AbilityId::TAKE_STASH => courier_take_stash;
    AbilityId::DELIVER => courier_deliver;
    AbilityId::SHIELD => courier_shield;
    AbilityId::RAZE_NEAR => cast_shadowraze;
    AbilityId::RAZE_MID => cast_shadowraze;
    AbilityId::RAZE_FAR => cast_shadowraze;
    AbilityId::REQUIEM => cast_requiem;
    AbilityId::FEAST_OF_SOULS => cast_feast;
    AbilityId::STORM_BOLT => cast_storm_bolt;
    AbilityId::WARCRY => cast_warcry;
    AbilityId::GODS_STRENGTH => cast_gods_strength;
    AbilityId::EARTH_SPIKE => cast_earth_spike;
    AbilityId::HEX => cast_hex;
    AbilityId::MANA_DRAIN => cast_mana_drain, on_during mana_drain_holds,
        on_cancel mana_drain_ends, on_complete mana_drain_ends;
    AbilityId::FINGER_OF_DEATH => cast_finger_of_death, on_blocked on_blocked_finger_of_death;
    AbilityId::SHADOW_STRIKE => cast_shadow_strike;
    AbilityId::QOP_BLINK => cast_qop_blink;
    AbilityId::SCREAM_OF_PAIN => cast_scream_of_pain;
    AbilityId::SONIC_WAVE => cast_sonic_wave;
    AbilityId::BERSERKERS_CALL => cast_berserkers_call;
    AbilityId::BATTLE_HUNGER => cast_battle_hunger;
    AbilityId::CULLING_BLADE => cast_culling_blade;
    AbilityId::PARALYZING_CASK => cast_paralyzing_cask;
    AbilityId::VOODOO_RESTORATION => toggle_voodoo_restoration;
    AbilityId::MALEDICT => cast_maledict;
    AbilityId::VOODOO_SWITCHEROO => cast_voodoo_switcheroo;
    AbilityId::DEATH_WARD => death_ward_begins, on_during death_ward_holds,
        on_cancel death_ward_ends, on_complete death_ward_ends;
    AbilityId::FISSURE => cast_fissure;
    AbilityId::ENCHANT_TOTEM => cast_enchant_totem;
    AbilityId::ECHO_SLAM => cast_echo_slam;
    AbilityId::DEATH_PULSE => cast_death_pulse;
    AbilityId::GHOST_SHROUD => cast_ghost_shroud;
    AbilityId::DEATH_SEEKER => cast_death_seeker;
    AbilityId::REAPERS_SCYTHE => cast_reapers_scythe;
    AbilityId::SHRAPNEL => cast_shrapnel;
    AbilityId::TAKE_AIM => cast_take_aim;
    AbilityId::CONCUSSIVE_GRENADE => cast_concussive_grenade;
    AbilityId::ASSASSINATE => cast_assassinate;
    AbilityId::GUSH => cast_gush;
    AbilityId::KRAKEN_SHELL => cast_kraken_shell;
    AbilityId::ANCHOR_SMASH => cast_anchor_smash;
    AbilityId::DEAD_IN_THE_WATER => cast_dead_in_the_water;
    AbilityId::RAVAGE => cast_ravage;
    AbilityId::POISON_ATTACK => cast_poison_attack;
    AbilityId::NETHERTOXIN => cast_nethertoxin;
    AbilityId::NOSE_DIVE => cast_nose_dive;
    AbilityId::VIPER_STRIKE => cast_viper_strike;
    AbilityId::CRYPT_SWARM => cast_crypt_swarm;
    AbilityId::SILENCE => cast_silence;
    AbilityId::SPIRIT_SIPHON => cast_spirit_siphon;
    AbilityId::EXORCISM => cast_exorcism;
    AbilityId::SMOKE_SCREEN => cast_smoke_screen;
    AbilityId::BLINK_STRIKE => cast_blink_strike;
    AbilityId::TRICKS_OF_THE_TRADE => tricks_begins, on_during tricks_during,
        on_cancel tricks_ends, on_complete tricks_ends;
    AbilityId::DARK_PACT => cast_dark_pact;
    AbilityId::POUNCE => cast_pounce;
    AbilityId::SALTWATER_SHIV => cast_saltwater_shiv;
    AbilityId::DEPTH_SHROUD => cast_depth_shroud;
    AbilityId::SHADOW_DANCE => cast_shadow_dance;
    AbilityId::ROCKET_BARRAGE => cast_rocket_barrage;
    AbilityId::HOMING_MISSILE => cast_homing_missile;
    AbilityId::FLAK_CANNON => cast_flak_cannon;
    AbilityId::CALL_DOWN => cast_call_down;
    AbilityId::PLASMA_FIELD => cast_plasma_field;
    AbilityId::STATIC_LINK => cast_static_link;
    AbilityId::EYE_OF_THE_STORM => cast_eye_of_the_storm;
    AbilityId::CRYSTAL_NOVA => cast_crystal_nova;
    AbilityId::FROSTBITE => cast_frostbite;
    AbilityId::CRYSTAL_CLONE => cast_crystal_clone;
    AbilityId::FREEZING_FIELD => freezing_field_begins, on_during freezing_field_holds,
        on_cancel freezing_field_ends,
        on_complete freezing_field_ends;
    AbilityId::FREEZING_FIELD_STOP => cast_freezing_field_stop;
    AbilityId::ARCANE_BOLT => cast_arcane_bolt;
    AbilityId::CONCUSSIVE_SHOT => cast_concussive_shot;
    AbilityId::ANCIENT_SEAL => cast_ancient_seal;
    AbilityId::MYSTIC_FLARE => cast_mystic_flare;
    AbilityId::LUCENT_BEAM => cast_lucent_beam;
    AbilityId::LUNAR_ORBIT => cast_lunar_orbit;
    AbilityId::ECLIPSE => cast_eclipse;
    AbilityId::WRAITHFIRE_BLAST => cast_wraithfire_blast;
    AbilityId::BONE_GUARD => cast_bone_guard;
    AbilityId::REINCARNATION => cast_reincarnation;
    AbilityId::BLADE_FURY => cast_blade_fury;
    AbilityId::HEALING_WARD => cast_healing_ward;
    AbilityId::OMNISLASH => on_cast_omnislash, on_blocked on_blocked_omnislash;
    AbilityId::ARC_LIGHTNING => cast_arc_lightning, on_blocked bounce_blocked_arc_lightning;
    AbilityId::LIGHTNING_BOLT => cast_lightning_bolt;
    AbilityId::HEAVENLY_JUMP => cast_heavenly_jump;
    AbilityId::NIMBUS => cast_nimbus;
    AbilityId::LIGHTNING_HANDS => toggle_lightning_hands;
    AbilityId::THUNDERGODS_WRATH => cast_thundergods_wrath;
    AbilityId::FROST_BLAST => cast_frost_blast;
    AbilityId::FROST_SHIELD => cast_frost_shield;
    AbilityId::SINISTER_GAZE => sinister_gaze_begins, on_during sinister_gaze_holds,
        on_cancel sinister_gaze_ends, on_complete sinister_gaze_ends;
    AbilityId::ICE_SPIRE => cast_ice_spire;
    AbilityId::DEATH_CHARGE => cast_death_charge;
    AbilityId::CHAIN_FROST => cast_chain_frost;
    AbilityId::ANTIMAGE_BLINK => cast_antimage_blink;
    AbilityId::COUNTERSPELL => cast_counterspell;
    AbilityId::MANA_VOID => cast_mana_void;
    AbilityId::STIFLING_DAGGER => cast_stifling_dagger;
    AbilityId::PHANTOM_STRIKE => cast_phantom_strike;
    AbilityId::BLUR => cast_blur;
    AbilityId::FAN_OF_KNIVES => cast_fan_of_knives;
    AbilityId::ETHER_SHOCK => cast_ether_shock;
    AbilityId::SHADOW_SHAMAN_VOODOO => cast_shadow_shaman_voodoo;
    AbilityId::SHACKLES => shackles_begins, on_during shackles_during, on_cancel shackles_ends,
        on_complete shackles_ends;
    AbilityId::URNACONDA => cast_urnaconda;
    AbilityId::MASS_SERPENT_WARD => cast_mass_serpent_ward;
    AbilityId::MARS_SPEAR => cast_mars_spear;
    AbilityId::GODS_REBUKE => cast_gods_rebuke;
    AbilityId::BULWARK => toggle_bulwark;
    AbilityId::ARENA_OF_BLOOD => cast_arena_of_blood;
    AbilityId::OVERWHELMING_ODDS => cast_overwhelming_odds;
    AbilityId::PRESS_THE_ATTACK => cast_press_the_attack;
    AbilityId::DUEL => cast_duel;
    AbilityId::EARTHSHOCK => cast_earthshock;
    AbilityId::OVERPOWER => cast_overpower;
    AbilityId::URSA_ENRAGE => cast_ursa_enrage;
    AbilityId::CHARGE_OF_DARKNESS => cast_charge_of_darkness;
    AbilityId::BULLDOZE => cast_bulldoze;
    AbilityId::PLANAR_POCKET => cast_planar_pocket;
    AbilityId::NETHER_STRIKE => cast_nether_strike;
    AbilityId::POISON_TOUCH => cast_poison_touch;
    AbilityId::SHALLOW_GRAVE => cast_shallow_grave;
    AbilityId::SHADOW_WAVE => cast_shadow_wave;
    AbilityId::THROUGH_THE_REALM => cast_through_the_realm;
    AbilityId::NOTHL_PROJECTION => cast_nothl_projection;
    AbilityId::NOTHL_PROJECTION_END => cast_nothl_projection_end;
    AbilityId::BREATHE_FIRE => cast_breathe_fire;
    AbilityId::DRAGON_TAIL => cast_dragon_tail;
    AbilityId::FIREBALL => cast_fireball;
    AbilityId::ELDER_DRAGON_FORM => cast_elder_dragon_form;
    AbilityId::DECAY => cast_decay;
    AbilityId::SOUL_RIP => cast_soul_rip;
    AbilityId::TOMBSTONE => cast_tombstone;
    AbilityId::UNDYING_BITE => cast_undying_bite;
    AbilityId::FLESH_GOLEM => cast_flesh_golem;
    AbilityId::VOID => cast_void, on_blocked void_past_block;
    AbilityId::CRIPPLING_FEAR => cast_crippling_fear;
    AbilityId::MIDNIGHT_FEAST => cast_midnight_feast;
    AbilityId::DARK_ASCENSION => cast_dark_ascension;
    AbilityId::FATAL_BONDS => cast_fatal_bonds;
    AbilityId::SHADOW_WORD => cast_shadow_word;
    AbilityId::UPHEAVAL => upheaval_begins, on_during upheaval_holds, on_cancel upheaval_ends,
        on_complete upheaval_ends;
    AbilityId::CHAOTIC_OFFERING => cast_chaotic_offering;
    AbilityId::CHAOS_BOLT => cast_chaos_bolt;
    AbilityId::REALITY_RIFT => cast_reality_rift;
    AbilityId::ARMAGEDDON => cast_armageddon;
    AbilityId::PHANTASM => cast_phantasm;
    AbilityId::ARMAGEDDON_END => cast_armageddon_end;
    AbilityId::FIREBLAST => cast_fireblast;
    AbilityId::IGNITE => cast_ignite;
    AbilityId::BLOODLUST => cast_bloodlust;
    AbilityId::UNREFINED_FIREBLAST => cast_unrefined_fireblast;
    AbilityId::FIRE_SHIELD => cast_fire_shield;
    AbilityId::VENOMOUS_GALE => cast_venomous_gale;
    AbilityId::SNAKEBITE => cast_snakebite;
    AbilityId::PLAGUE_WARD => cast_plague_ward;
    AbilityId::NOXIOUS_PLAGUE => cast_noxious_plague;
    AbilityId::SHURIKEN_TOSS => cast_shuriken_toss;
    AbilityId::JINADA => cast_jinada;
    AbilityId::SHADOW_WALK => cast_shadow_walk;
    AbilityId::FRIENDLY_SHADOW => cast_friendly_shadow;
    AbilityId::TRACK => cast_track;
    AbilityId::MIST_COIL => cast_mist_coil;
    AbilityId::APHOTIC_SHIELD => cast_aphotic_shield;
    AbilityId::BORROWED_TIME => cast_borrowed_time;
    AbilityId::FROST_ARROWS => cast_frost_arrows;
    AbilityId::GUST => cast_gust;
    AbilityId::MULTISHOT => multishot_begins, on_during multishot_during, on_cancel multishot_ends,
        on_complete multishot_ends;
    AbilityId::GLACIER => cast_glacier;
    AbilityId::DRAGON_SLAVE => cast_dragon_slave;
    AbilityId::LIGHT_STRIKE_ARRAY => cast_light_strike_array;
    AbilityId::FLAME_CLOAK => cast_flame_cloak;
    AbilityId::LAGUNA_BLADE => cast_laguna_blade;
    AbilityId::PURIFICATION => cast_purification;
    AbilityId::REPEL => cast_repel;
    AbilityId::HAMMER_OF_PURITY => cast_hammer_of_purity;
    AbilityId::GUARDIAN_ANGEL => cast_guardian_angel;
    AbilityId::MAGIC_MISSILE => cast_magic_missile;
    AbilityId::WAVE_OF_TERROR => cast_wave_of_terror;
    AbilityId::NETHER_SWAP => cast_nether_swap;
    AbilityId::DUAL_BREATH => cast_dual_breath;
    AbilityId::ICE_PATH => cast_ice_path;
    AbilityId::LIQUID_FIRE => cast_liquid_fire;
    AbilityId::LIQUID_ICE => cast_liquid_ice;
    AbilityId::MACROPYRE => cast_macropyre;
    AbilityId::ICE_SHARDS => cast_ice_shards;
    AbilityId::SNOWBALL => cast_snowball;
    AbilityId::TAG_TEAM => cast_tag_team;
    AbilityId::DRINKING_BUDDIES => cast_drinking_buddies;
    AbilityId::WALRUS_KICK => cast_walrus_kick;
    AbilityId::WALRUS_PUNCH => cast_walrus_punch;
    AbilityId::LAUNCH_SNOWBALL => cast_launch_snowball;
    AbilityId::SCATTERBLAST => cast_scatterblast;
    AbilityId::FIRESNAP_COOKIE => cast_firesnap_cookie;
    AbilityId::LIL_SHREDDER => cast_lil_shredder;
    AbilityId::GOBBLE_UP => cast_gobble_up;
    AbilityId::SPIT_CREEP => cast_spit_creep;
    AbilityId::MORTIMER_KISSES => mortimer_kisses_begins, on_during mortimer_kisses_during,
        on_cancel mortimer_kisses_ends, on_complete mortimer_kisses_ends;
    AbilityId::STARBREAKER => cast_starbreaker;
    AbilityId::CELESTIAL_HAMMER => cast_celestial_hammer;
    AbilityId::CONVERGE => cast_converge;
    AbilityId::SOLAR_GUARDIAN => solar_guardian_start, on_during solar_guardian_during,
        on_cancel solar_guardian_cancel, on_complete solar_guardian_complete;
    AbilityId::DAWNBREAKER_LAND => cast_dawnbreaker_land;
    AbilityId::ONSLAUGHT => cast_onslaught;
    AbilityId::TRAMPLE => cast_trample;
    AbilityId::UPROAR => cast_uproar;
    AbilityId::ROCK_THROW => cast_rock_throw;
    AbilityId::ONSLAUGHT_RELEASE => cast_onslaught_release;
    AbilityId::PULVERIZE => pulverize_start, on_during pulverize_during, on_cancel pulverize_end,
        on_complete pulverize_complete;
    AbilityId::VACUUM => cast_vacuum;
    AbilityId::ION_SHELL => cast_ion_shell;
    AbilityId::SURGE => cast_surge;
    AbilityId::WALL_OF_REPLICA => cast_wall_of_replica;
    AbilityId::INNER_FIRE => cast_inner_fire;
    AbilityId::BURNING_SPEAR => cast_burning_spear;
    AbilityId::BERSERKERS_BLOOD => cast_berserkers_blood;
    AbilityId::LIFE_BREAK => cast_life_break;
    AbilityId::SPLIT_SHOT => toggle_split_shot;
    AbilityId::MYSTIC_SNAKE => cast_mystic_snake;
    AbilityId::GORGON_GRASP => cast_gorgon_grasp;
    AbilityId::STONE_GAZE => cast_stone_gaze;
    AbilityId::HOOF_STOMP => cast_hoof_stomp;
    AbilityId::DOUBLE_EDGE => cast_double_edge;
    AbilityId::WORK_HORSE => cast_work_horse;
    AbilityId::CENTAUR_MOUNT => cast_centaur_mount;
    AbilityId::STAMPEDE => cast_stampede;
    AbilityId::BLOODRAGE => cast_bloodrage;
    AbilityId::BLOOD_RITE => cast_blood_rite;
    AbilityId::RUPTURE => cast_rupture;
    AbilityId::GUARDIAN_SPRINT => cast_guardian_sprint;
    AbilityId::SLITHEREEN_CRUSH => cast_slithereen_crush;
    AbilityId::CORROSIVE_HAZE => cast_corrosive_haze;
    AbilityId::SPLIT_EARTH => cast_split_earth;
    AbilityId::DIABOLIC_EDICT => cast_diabolic_edict;
    AbilityId::LIGHTNING_STORM => on_cast_lightning_storm, on_blocked on_blocked_lightning_storm;
    AbilityId::GREATER_LIGHTNING_STORM => cast_nihilism;
    AbilityId::PULSE_NOVA => toggle_pulse_nova;
    AbilityId::VISCOUS_NASAL_GOO => cast_viscous_nasal_goo;
    AbilityId::QUILL_SPRAY => cast_quill_spray;
    AbilityId::BRISTLEBACK => cast_bristleback_scepter;
    AbilityId::HAIRBALL => cast_hairball;
    AbilityId::DEAD_SHOT => cast_dead_shot;
    AbilityId::THE_CALLING => cast_the_calling;
    AbilityId::GUNSLINGER => toggle_gunslinger;
    AbilityId::SPECTRAL_SLUG => cast_spectral_slug;
    AbilityId::PIERCE_THE_VEIL => cast_pierce_the_veil;
    AbilityId::ACID_SPRAY => cast_acid_spray;
    AbilityId::UNSTABLE_CONCOCTION => cast_unstable_concoction;
    AbilityId::UNSTABLE_CONCOCTION_THROW => cast_unstable_concoction_throw;
    AbilityId::BERSERK_POTION => cast_berserk_potion;
    AbilityId::LIQUID_COURAGE => cast_liquid_courage;
    AbilityId::CHEMICAL_RAGE => cast_chemical_rage;
    AbilityId::SHACKLESHOT => cast_shackleshot;
    AbilityId::POWERSHOT => powershot_begins, on_during powershot_during,
        on_cancel powershot_fires, on_complete powershot_fires;
    AbilityId::WINDRUN => cast_windrun;
    AbilityId::GALE_FORCE => cast_gale_force;
    // Its button is hidden, and does nothing for whoever orders it all the same.
    AbilityId::FOCUSFIRE_CANCEL;
    AbilityId::FOCUSFIRE => cast_focusfire;
    AbilityId::RAGE => cast_rage;
    AbilityId::OPEN_WOUNDS => cast_open_wounds;
    AbilityId::INFEST => cast_infest;
    AbilityId::CONSUME => cast_consume;
    AbilityId::SHOCKWAVE => cast_shockwave;
    AbilityId::EMPOWER => cast_empower;
    AbilityId::SKEWER => cast_skewer;
    AbilityId::HORN_TOSS => cast_horn_toss;
    AbilityId::REVERSE_POLARITY => cast_reverse_polarity;
    AbilityId::NYX_IMPALE => cast_nyx_impale;
    AbilityId::MIND_FLARE => cast_mind_flare;
    AbilityId::SPIKED_CARAPACE => cast_spiked_carapace;
    AbilityId::BURROW => cast_burrow;
    AbilityId::UNBURROW => cast_unburrow;
    AbilityId::VENDETTA => cast_vendetta;
    AbilityId::COLD_FEET => cast_cold_feet;
    AbilityId::ICE_VORTEX => cast_ice_vortex;
    AbilityId::CHILLING_TOUCH => cast_chilling_touch;
    AbilityId::ICE_BLAST => cast_ice_blast;
    AbilityId::ICE_BLAST_RELEASE => cast_ice_blast_release;
    AbilityId::THUNDER_STRIKE => cast_thunder_strike;
    AbilityId::GLIMPSE => cast_glimpse;
    AbilityId::KINETIC_FIELD => cast_kinetic_field;
    AbilityId::KINETIC_FENCE => cast_kinetic_fence;
    AbilityId::STATIC_STORM => cast_static_storm;
    AbilityId::TINY_AVALANCHE => cast_tiny_avalanche;
    AbilityId::TINY_TOSS => cast_tiny_toss;
    AbilityId::TINY_TREE_GRAB => cast_tiny_tree_grab;
    AbilityId::TINY_TOSS_TREE => cast_tiny_toss_tree;
    AbilityId::TINY_TREE_CHANNEL => tiny_tree_channel_begins, on_during tiny_tree_channel_holds,
        on_cancel tiny_tree_channel_ends, on_complete tiny_tree_channel_ends;
    AbilityId::HOODWINK_ACORN_SHOT => cast_acorn_shot;
    AbilityId::HOODWINK_BUSHWHACK => cast_bushwhack;
    AbilityId::HOODWINK_SCURRY => cast_scurry;
    AbilityId::HOODWINK_DECOY => cast_decoy;
    AbilityId::HOODWINK_HUNTERS_BOOMERANG => cast_hunters_boomerang;
    AbilityId::HOODWINK_SHARPSHOOTER => cast_sharpshooter;
    AbilityId::HOODWINK_SHARPSHOOTER_RELEASE => cast_sharpshooter_release;
    AbilityId::TORRENT => cast_torrent;
    AbilityId::TIDEBRINGER => cast_tidebringer;
    AbilityId::X_MARKS_THE_SPOT => cast_x_marks_the_spot;
    AbilityId::TIDAL_WAVE => cast_tidal_wave;
    AbilityId::GHOSTSHIP => cast_ghostship;
    AbilityId::KUNKKA_RETURN => cast_kunkka_return;
    AbilityId::BURROWSTRIKE => cast_burrowstrike;
    AbilityId::SAND_STORM => cast_sand_storm;
    AbilityId::SCORPION_STRIKE => cast_scorpion_strike;
    AbilityId::EPICENTER => cast_epicenter;
    AbilityId::NETHER_BLAST => cast_nether_blast;
    AbilityId::DECREPIFY => cast_decrepify;
    AbilityId::NETHER_WARD => cast_nether_ward;
    AbilityId::LIFE_DRAIN => life_drain_begins, on_during life_drain_during,
        on_cancel life_drain_ends, on_complete life_drain_ends;
    AbilityId::BRAMBLE_MAZE => cast_bramble_maze;
    AbilityId::SHADOW_REALM => cast_shadow_realm;
    AbilityId::CURSED_CROWN => cast_cursed_crown;
    AbilityId::BEDLAM => cast_bedlam;
    AbilityId::TERRORIZE => cast_terrorize;
    AbilityId::STATIC_REMNANT => cast_static_remnant;
    AbilityId::ELECTRIC_VORTEX => cast_electric_vortex;
    AbilityId::OVERLOAD => cast_overload_shard;
    AbilityId::BALL_LIGHTNING => cast_ball_lightning;
    AbilityId::DEVOUR => cast_devour;
    AbilityId::SCORCHED_EARTH => cast_scorched_earth;
    AbilityId::INFERNAL_BLADE => cast_infernal_blade;
    AbilityId::DOOM => cast_doom;
    AbilityId::STARFALL => cast_starfall;
    AbilityId::SACRED_ARROW => cast_sacred_arrow;
    AbilityId::LEAP => cast_leap;
    AbilityId::CELESTIAL_QUIVER => cast_celestial_quiver;
    AbilityId::MOONLIGHT_SHADOW => cast_moonlight_shadow;
    AbilityId::MALEFICE => cast_malefice;
    AbilityId::DEMONIC_CONVERSION => cast_demonic_conversion;
    AbilityId::MIDNIGHT_PULSE => cast_midnight_pulse;
    AbilityId::BLACK_HOLE => black_hole_begins, on_during black_hole_during,
        on_cancel black_hole_ends, on_complete black_hole_ends;
    AbilityId::WHIRLING_DEATH => cast_whirling_death;
    AbilityId::TIMBER_CHAIN => cast_timber_chain;
    AbilityId::REACTIVE_ARMOR => cast_reactive_armor;
    AbilityId::FLAMETHROWER => cast_flamethrower;
    AbilityId::CHAKRAM => cast_chakram;
    AbilityId::RETURN_CHAKRAM => cast_return_chakram;
    AbilityId::ARCANE_CURSE => cast_arcane_curse;
    AbilityId::GLAIVES_OF_WISDOM => cast_glaives_of_wisdom;
    AbilityId::LAST_WORD => cast_last_word;
    AbilityId::GLOBAL_SILENCE => cast_global_silence;
    AbilityId::ARCANE_ORB => cast_arcane_orb;
    AbilityId::ASTRAL_IMPRISONMENT => cast_astral_imprisonment;
    AbilityId::OBJURGATION => cast_objurgation;
    AbilityId::SANITY_ECLIPSE => cast_sanity_eclipse;
    AbilityId::ARCTIC_BURN => cast_arctic_burn;
    AbilityId::SPLINTER_BLAST => cast_splinter_blast;
    AbilityId::COLD_EMBRACE => cast_cold_embrace;
    AbilityId::WINTERS_CURSE => cast_winters_curse;
    AbilityId::THE_SWARM => cast_the_swarm;
    AbilityId::SHUKUCHI => cast_shukuchi;
    AbilityId::GEMINATE_ATTACK => cast_geminate_attack;
    AbilityId::TIME_LAPSE_ALLY => cast_time_lapse_ally;
    AbilityId::TIME_LAPSE => cast_time_lapse;
    AbilityId::DISRUPTION => cast_disruption;
    AbilityId::DISSEMINATE => cast_disseminate;
    AbilityId::SHADOW_POISON => cast_shadow_poison;
    AbilityId::SHADOW_POISON_RELEASE => cast_shadow_poison_release;
    AbilityId::DEMONIC_CLEANSE => cast_demonic_cleanse;
    AbilityId::DEMONIC_PURGE => cast_demonic_purge;
    AbilityId::TIME_WALK => cast_time_walk;
    AbilityId::TIME_DILATION => cast_time_dilation;
    AbilityId::TIME_WALK_REVERSE => cast_time_walk_reverse;
    AbilityId::CHRONOSPHERE => cast_chronosphere;
    AbilityId::SPROUT => cast_sprout;
    AbilityId::TELEPORTATION => cast_teleportation;
    AbilityId::FORCE_OF_NATURE => cast_force_of_nature;
    AbilityId::WRATH_OF_NATURE => cast_wrath_of_nature;
    AbilityId::STRAFE => cast_strafe;
    AbilityId::SEARING_ARROWS => cast_searing_arrows;
    AbilityId::DEATH_PACT => cast_death_pact;
    AbilityId::BURNING_BARRAGE => cast_burning_barrage, on_during burning_barrage_holds,
        on_cancel burning_barrage_ends, on_complete burning_barrage_ends;
    AbilityId::BURNING_ARMY => cast_burning_army;
    AbilityId::SKELETON_WALK => cast_skeleton_walk;
    AbilityId::BATTERY_ASSAULT => cast_battery_assault;
    AbilityId::POWER_COGS => cast_power_cogs;
    AbilityId::ROCKET_FLARE => cast_rocket_flare;
    AbilityId::OVERCLOCKING => cast_overclocking;
    AbilityId::JETPACK => cast_jetpack;
    AbilityId::HOOKSHOT => cast_hookshot;
    AbilityId::JETPACK_TOGGLE => cast_jetpack_toggle;
    AbilityId::ENFEEBLE => cast_enfeeble;
    AbilityId::BRAIN_SAP => cast_brain_sap;
    AbilityId::NIGHTMARE => cast_nightmare;
    AbilityId::NIGHTMARE_END => cast_nightmare_end;
    AbilityId::FIENDS_GRIP => fiends_grip_begins, on_during fiends_grip_during,
        on_cancel fiends_grip_ends, on_complete fiends_grip_ends;
    AbilityId::SPECTRAL_DAGGER => cast_spectral_dagger;
    AbilityId::SHADOW_STEP => cast_shadow_step;
    AbilityId::DISPERSION => cast_dispersion;
    AbilityId::REALITY => cast_reality;
    AbilityId::HAUNT => cast_haunt;
    AbilityId::REFRACTION => cast_refraction;
    AbilityId::MELD => cast_meld;
    AbilityId::PSIONIC_TRAP_SPRING => cast_psionic_trap_spring;
    AbilityId::PSIONIC_PROJECTION => psionic_projection_begins, on_during psionic_projection_holds,
        on_cancel psionic_projection_cancels, on_complete psionic_projection_completes;
    AbilityId::PSIONIC_TRAP => cast_psionic_trap;
    AbilityId::ILLUSORY_ORB => cast_illusory_orb;
    AbilityId::WANING_RIFT => cast_waning_rift;
    AbilityId::PHASE_SHIFT => phase_shift_begins, on_during phase_shift_holds,
        on_cancel phase_shift_ends, on_complete phase_shift_ends;
    AbilityId::ETHEREAL_JAUNT => cast_ethereal_jaunt;
    AbilityId::DREAM_COIL => cast_dream_coil;
    AbilityId::STICKY_NAPALM => cast_sticky_napalm;
    AbilityId::FLAMEBREAK => cast_flamebreak;
    AbilityId::FIREFLY => cast_firefly;
    AbilityId::FLAMING_LASSO => cast_flaming_lasso;
    AbilityId::NATURES_GRASP => cast_natures_grasp;
    AbilityId::LEECH_SEED => cast_leech_seed;
    AbilityId::LIVING_ARMOR => cast_living_armor;
    AbilityId::EYES_IN_THE_FOREST => cast_eyes_in_the_forest;
    AbilityId::NATURES_GUISE => cast_natures_guise;
    AbilityId::OVERGROWTH => cast_overgrowth;
    // Goes off with the attack it is on (`start_impetus_attack`).
    AbilityId::IMPETUS;
    AbilityId::ENCHANT => cast_enchant;
    AbilityId::NATURES_ATTENDANTS => cast_natures_attendants;
    AbilityId::BUNNY_HOP => cast_bunny_hop;
    AbilityId::LITTLE_FRIENDS => cast_little_friends;
    AbilityId::FIRESTORM => cast_firestorm;
    AbilityId::PIT_OF_MALICE => cast_pit_of_malice;
    AbilityId::DARK_PORTAL => cast_dark_portal;
    AbilityId::SEARING_CHAINS => cast_searing_chains;
    AbilityId::SLEIGHT_OF_FIST => cast_sleight_of_fist;
    AbilityId::FLAME_GUARD => cast_flame_guard;
    AbilityId::ACTIVATE_FIRE_REMNANT => cast_activate_fire_remnant;
    AbilityId::FIRE_REMNANT => cast_fire_remnant;
    AbilityId::AETHER_REMNANT => cast_aether_remnant;
    AbilityId::DISSIMILATE => cast_dissimilate;
    AbilityId::RESONANT_PULSE => cast_resonant_pulse;
    AbilityId::ASTRAL_STEP => cast_astral_step;
    AbilityId::ICARUS_DIVE => cast_icarus_dive;
    AbilityId::ICARUS_DIVE_STOP => cast_icarus_dive_stop;
    AbilityId::FIRE_SPIRITS => cast_fire_spirits;
    AbilityId::LAUNCH_FIRE_SPIRIT => cast_launch_fire_spirit;
    AbilityId::SUN_RAY => cast_sun_ray;
    AbilityId::SUN_RAY_TOGGLE_MOVE => cast_sun_ray_toggle_move;
    AbilityId::SUN_RAY_STOP => cast_sun_ray_stop;
    AbilityId::SUPERNOVA => cast_supernova;
    AbilityId::SWASHBUCKLE => cast_swashbuckle;
    AbilityId::SHIELD_CRASH => cast_shield_crash;
    AbilityId::ROLLUP => cast_rollup;
    AbilityId::ROLLUP_STOP => cast_rollup_stop;
    AbilityId::GYROSHELL => cast_gyroshell;
    AbilityId::GYROSHELL_STOP => cast_gyroshell_stop;
    AbilityId::MARCI_DISPOSE => cast_marci_dispose;
    AbilityId::MARCI_REBOUND => cast_marci_rebound;
    AbilityId::MARCI_BODYGUARD => cast_marci_bodyguard;
    AbilityId::MARCI_SPECIAL_DELIVERY => cast_marci_special_delivery;
    AbilityId::MARCI_UNLEASH => cast_marci_unleash;
    AbilityId::STROKE_OF_FATE => cast_stroke_of_fate;
    AbilityId::PHANTOMS_EMBRACE => cast_phantoms_embrace;
    AbilityId::INK_SWELL => cast_ink_swell;
    AbilityId::DARK_PORTRAIT => cast_dark_portrait;
    AbilityId::SOULBIND => cast_soulbind;
    AbilityId::BOUNDLESS_STRIKE => cast_boundless_strike;
    AbilityId::TREE_DANCE => cast_tree_dance;
    AbilityId::PRIMAL_SPRING => primal_spring_begins, on_during primal_spring_holds,
        on_cancel primal_spring_ends, on_complete primal_spring_ends;
    AbilityId::PRIMAL_SPRING_EARLY => cast_primal_spring_early;
    AbilityId::MISCHIEF => cast_mischief;
    AbilityId::UNTRANSFORM => cast_untransform;
    AbilityId::WUKONGS_COMMAND => cast_wukongs_command;
    AbilityId::TRANSFIGURATION => cast_transfiguration;
    AbilityId::SWITCH_STANCE => cast_switch_stance;
    AbilityId::WHIRLING_AXES_RANGED => cast_whirling_axes_ranged;
    AbilityId::WHIRLING_AXES_MELEE => cast_whirling_axes_melee;
    AbilityId::BATTLE_TRANCE => cast_battle_trance;
    AbilityId::SPIRIT_LANCE => cast_spirit_lance;
    AbilityId::DOPPELGANGER => cast_doppelganger;
    AbilityId::PHANTOM_RUSH => toggle_phantom_rush;
    AbilityId::JUXTAPOSE => cast_juxtapose;
    AbilityId::REFLECTION => cast_reflection;
    AbilityId::CONJURE_IMAGE => cast_conjure_image;
    AbilityId::METAMORPHOSIS => cast_metamorphosis;
    AbilityId::DEMON_ZEAL => cast_demon_zeal;
    AbilityId::TERROR_WAVE => cast_terror_wave;
    AbilityId::SUNDER => cast_sunder;
    AbilityId::MIRROR_IMAGE => cast_mirror_image;
    AbilityId::ENSNARE => cast_ensnare;
    AbilityId::REEL_IN => reel_in_begins, on_during reel_in_holds, on_cancel reel_in_ends,
        on_complete reel_in_ends;
    AbilityId::REEL_IN_AD => reel_in_begins, on_during reel_in_holds, on_cancel reel_in_ends,
        on_complete reel_in_ends;
    AbilityId::SONG_OF_THE_SIREN => cast_song_of_the_siren;
    AbilityId::SONG_OF_THE_SIREN_CANCEL => cast_song_of_the_siren_cancel;
    AbilityId::SUMMON_WOLVES => cast_summon_wolves;
    AbilityId::HOWL => cast_howl;
    AbilityId::WOLF_BITE => cast_wolf_bite;
    AbilityId::SHAPESHIFT => cast_shapeshift;
    AbilityId::LYCAN_WOLF_HIGHTAIL => cast_wolf_hightail;
    AbilityId::WILD_AXES => cast_wild_axes;
    AbilityId::SUMMON_RAZORBACK => cast_summon_razorback;
    AbilityId::SUMMON_RAPTOR => cast_summon_raptor;
    AbilityId::SUMMON_THUNDERHIDE => cast_summon_thunderhide;
    AbilityId::PRIMAL_ROAR => cast_primal_roar;
    AbilityId::INSATIABLE_HUNGER => cast_insatiable_hunger;
    AbilityId::SPIN_WEB => cast_spin_web;
    AbilityId::DESTROY_SPIN_WEB => cast_destroy_spin_web;
    AbilityId::STICKY_SNARE => cast_sticky_snare;
    AbilityId::SPAWN_SPIDERLINGS => cast_spawn_spiderlings;
    AbilityId::STICKY_BOMB => cast_sticky_bomb;
    AbilityId::REACTIVE_TAZER => cast_reactive_tazer;
    AbilityId::BLAST_OFF => cast_blast_off;
    AbilityId::MINEFIELD_SIGN => cast_minefield_sign;
    AbilityId::PROXIMITY_MINES => cast_proximity_mines;
    AbilityId::REACTIVE_TAZER_STOP => cast_reactive_tazer_stop;
    AbilityId::FOCUSED_DETONATE => cast_focused_detonate;
    AbilityId::MUTUALLY_ASSURED_DESTRUCTION => cast_mutually_assured_destruction;
    AbilityId::LASER => cast_laser;
    AbilityId::MARCH_OF_THE_MACHINES => cast_march_of_the_machines;
    AbilityId::DEPLOY_TURRETS => cast_deploy_turrets;
    AbilityId::WARP_GRENADE => cast_warp_grenade;
    AbilityId::KEEN_TELEPORT => keen_teleport_begins, on_during keen_teleport_holds,
        on_cancel keen_teleport_cancels, on_complete keen_teleport_completes;
    AbilityId::REARM => rearm_begins, on_during rearm_holds, on_cancel rearm_cancels,
        on_complete rearm_completes;
    AbilityId::ILLUMINATE => cast_illuminate, on_during illuminate_during,
        on_cancel illuminate_release_channel, on_complete illuminate_release_channel;
    AbilityId::BLINDING_LIGHT => cast_blinding_light;
    AbilityId::CHAKRA_MAGIC => cast_chakra_magic;
    AbilityId::SOLAR_BIND => cast_solar_bind;
    AbilityId::WILL_O_WISP => cast_will_o_wisp;
    AbilityId::SPIRIT_FORM => cast_spirit_form;
    AbilityId::ILLUMINATE_END => cast_illuminate_end;
    AbilityId::ECHO_STOMP => cast_echo_stomp, on_cancel echo_stomp_cancel,
        on_complete echo_stomp_complete;
    AbilityId::ANCESTRAL_SPIRIT => cast_ancestral_spirit;
    AbilityId::MOVE_SPIRIT => cast_move_spirit;
    AbilityId::EARTH_SPLITTER => cast_earth_splitter;
    AbilityId::RETURN_SPIRIT => cast_return_spirit;
    AbilityId::TAME_THE_BEASTS => tame_the_beasts_begins, on_during tame_the_beasts_holds,
        on_cancel tame_the_beasts_ends, on_complete tame_the_beasts_completes;
    AbilityId::TAME_THE_BEASTS_CRACK => cast_tame_the_beasts_crack;
    AbilityId::ESCAPE_ACT => cast_escape_act;
    AbilityId::IMPALEMENT_ARTS => cast_impalement_arts;
    AbilityId::SPOTLIGHT => cast_spotlight;
    AbilityId::WHEEL_OF_WONDER => cast_wheel_of_wonder;
    AbilityId::FUNHOUSE_MIRROR => cast_funhouse_mirror;
    AbilityId::STRONGMAN_TONIC => cast_strongman_tonic;
    AbilityId::WHOOPEE_CUSHION => cast_whoopee_cushion;
    AbilityId::SUMMON_UNICYCLE => cast_summon_unicycle;
    AbilityId::CATCHY_LICK => cast_catchy_lick;
    AbilityId::FROGSTOMP => cast_frogstomp;
    AbilityId::CROAK_OF_GENIUS => cast_croak_of_genius;
    AbilityId::AMPHIBIAN_RHAPSODY => toggle_amphibian_rhapsody;
    AbilityId::LARGO_SONG_FIGHT_SONG => cast_largo_song;
    AbilityId::LARGO_SONG_DOUBLE_TIME => cast_largo_song;
    AbilityId::LARGO_SONG_GOOD_VIBRATIONS => cast_largo_song;
    AbilityId::BEX_COSMIC_HORRORS => cast_bex_cosmic_horrors;
    AbilityId::BEX_ELDRITCH_GRASP => cast_bex_eldritch_grasp;
    AbilityId::BEX_SHRIEK => cast_bex_shriek;
    AbilityId::BEX_SHRIEK_STOP => cast_bex_shriek_stop;
    AbilityId::BEX_TENDRIL => cast_bex_tendril;
    AbilityId::BEX_HOWLING_MASS => cast_bex_howling_mass;
    AbilityId::BEX_ENGORGE => cast_bex_engorge;
    AbilityId::BEX_TENDRIL_STRIKE => cast_bex_tendril_strike;
    AbilityId::FORTUNES_END => fortunes_end_begins, on_during fortunes_end_holds,
        on_cancel fortunes_end_release, on_complete fortunes_end_release;
    AbilityId::FATES_EDICT => cast_fates_edict;
    AbilityId::PURIFYING_FLAMES => cast_purifying_flames;
    AbilityId::RAIN_OF_DESTINY => cast_rain_of_destiny;
    AbilityId::FALSE_PROMISE => cast_false_promise;
    AbilityId::WISP_TETHER => cast_wisp_tether;
    AbilityId::WISP_SPIRITS => cast_wisp_spirits;
    AbilityId::WISP_OVERCHARGE => cast_wisp_overcharge;
    AbilityId::WISP_SPIRITS_IN => toggle_wisp_spirits_in;
    AbilityId::WISP_SPIRITS_OUT => toggle_wisp_spirits_out;
    AbilityId::WISP_RELOCATE => cast_wisp_relocate;
    AbilityId::WISP_TETHER_BREAK => cast_wisp_tether_break;
    AbilityId::BOULDER_SMASH => cast_boulder_smash;
    AbilityId::ROLLING_BOULDER => cast_rolling_boulder;
    AbilityId::GEOMAGNETIC_GRIP => cast_geomagnetic_grip;
    AbilityId::STONE_CALLER => cast_stone_caller;
    AbilityId::PETRIFY => cast_petrify;
    AbilityId::MAGNETIZE => cast_magnetize;
    AbilityId::QUAS => cast_quas;
    AbilityId::WEX => cast_wex;
    AbilityId::EXORT => cast_exort;
    AbilityId::INVOKE => cast_invoke;
    AbilityId::COLD_SNAP => cast_cold_snap;
    AbilityId::GHOST_WALK => cast_ghost_walk;
    AbilityId::TORNADO => cast_tornado;
    AbilityId::EMP => cast_emp;
    AbilityId::ALACRITY => cast_alacrity;
    AbilityId::CHAOS_METEOR => cast_chaos_meteor;
    AbilityId::SUN_STRIKE => cast_sun_strike;
    AbilityId::FORGE_SPIRIT => cast_forge_spirit;
    AbilityId::ICE_WALL => cast_ice_wall;
    AbilityId::DEAFENING_BLAST => cast_deafening_blast;
    AbilityId::ECHO_SLASH => cast_echo_slash;
    AbilityId::GRAPPLING_CLAW => cast_grappling_claw;
    AbilityId::KAZURAI_KATANA => cast_kazurai_katana;
    AbilityId::SWITCH_DISCIPLINE => cast_switch_discipline;
    AbilityId::RAPTOR_DANCE => on_cast_raptor_dance, on_windup_start begin_raptor_dance_windup,
        on_windup_cancel cancel_raptor_dance_windup;
    AbilityId::FALCON_RUSH => cast_falcon_rush;
    AbilityId::TALON_TOSS => cast_talon_toss;
    AbilityId::SHODO_SAI => cast_shodo_sai;
    AbilityId::RAVENS_VEIL => cast_ravens_veil;
    AbilityId::SHODO_SAI_PARRY_CANCEL => cast_parry_cancel;
    AbilityId::WAVEFORM => cast_waveform;
    AbilityId::ADAPTIVE_STRIKE => cast_adaptive_strike;
    AbilityId::ATTRIBUTE_SHIFT_AGI => cast_shift_agility;
    AbilityId::ATTRIBUTE_SHIFT_STR => cast_shift_strength;
    AbilityId::MORPH => cast_morph;
    AbilityId::MORPH_REPLICATE => cast_morph_replicate;
    AbilityId::GRAVE_CHILL => cast_grave_chill;
    AbilityId::SOUL_ASSUMPTION => cast_soul_assumption;
    AbilityId::GRAVEKEEPERS_CLOAK => cast_cloak_stone_form;
    AbilityId::CLOAK_STONE_FORM => cast_cloak_stone_form;
    AbilityId::STONE_FORM_SELF_CAST => cast_stone_form_self_cast;
    AbilityId::SUMMON_FAMILIARS_RECALL => cast_familiar_recall;
    AbilityId::SILENT_AS_THE_GRAVE => cast_silent_as_the_grave;
    AbilityId::SUMMON_FAMILIARS => cast_summon_or_recall_familiars;
    AbilityId::SUMMON_FAMILIARS_STONE_FORM => cast_summon_familiars_stone_form;
    AbilityId::TELEKINESIS => cast_telekinesis;
    AbilityId::TELEKINESIS_LAND => cast_telekinesis_land;
    AbilityId::TELEKINESIS_LAND_SELF => cast_telekinesis_land_self;
    AbilityId::FADE_BOLT => cast_fade_bolt, on_blocked bounce_blocked_fade_bolt;
    AbilityId::SPELL_STEAL => cast_spell_steal;
    AbilityId::FLUX => cast_flux;
    AbilityId::MAGNETIC_FIELD => cast_magnetic_field;
    AbilityId::SPARK_WRAITH => cast_spark_wraith;
    AbilityId::TEMPEST_DOUBLE => cast_tempest_double;
    AbilityId::LONE_DRUID_ENTANGLE => cast_entangle;
    AbilityId::LONE_DRUID_SAVAGE_ROAR => cast_savage_roar;
    AbilityId::SPIRIT_BEAR => cast_spirit_bear;
    AbilityId::LONE_DRUID_TRUE_FORM => cast_true_form;
    AbilityId::SPIRIT_BEAR_RETURN => begin_bear_return, on_during bear_return_holds,
        on_complete bear_returns;
    dotaoss_core::heroes::lone_druid::SPIRIT_BEAR_SUMMON_DRUID.id => cast_summon_lone_druid;
    dotaoss_core::heroes::lone_druid::SPIRIT_BEAR_FETCH.id => cast_spirit_bear_fetch;
    AbilityId::SAVAGE_ROAR_BEAR => cast_savage_roar_bear;
    AbilityId::PENITENCE => cast_penitence;
    AbilityId::HOLY_PERSUASION => cast_holy_persuasion;
    AbilityId::DIVINE_FAVOR => cast_divine_favor;
    AbilityId::ZEALOT => cast_zealot;
    AbilityId::HAND_OF_GOD => hand_of_god_begins, on_during hand_of_god_holds,
        on_cancel hand_of_god_ends, on_complete hand_of_god_ends;
    AbilityId::ANOINT => cast_anoint;
    dotaoss_core::heroes::chen::MARTYRDOM.id => cast_martyrdom;
    AbilityId::THUNDER_CLAP => cast_thunder_clap;
    AbilityId::CINDER_BREW => cast_cinder_brew;
    AbilityId::DRUNKEN_BRAWLER => cast_drunken_brawler;
    AbilityId::PRIMAL_SPLIT => cast_primal_split;
    AbilityId::HURL_BOULDER => cast_hurl_boulder;
    AbilityId::DISPEL_MAGIC => cast_dispel_magic;
    AbilityId::STORM_CYCLONE => cast_storm_cyclone;
    AbilityId::WIND_WALK => cast_wind_walk;
    AbilityId::CINDER_DASH => cast_cinder_dash;
    AbilityId::PRIMAL_SPLIT_CANCEL => cast_primal_split_cancel;
    AbilityId::EARTHBIND => cast_earthbind;
    AbilityId::POOF => cast_poof;
    AbilityId::MEEPO_PETRIFY => cast_meepo_petrify;
    AbilityId::DIVIDED_WE_STAND => cast_divided_we_stand;
    AbilityId::COURIER_GO_TO_SECRET_SHOP => courier_go_to_secret_shop;
    AbilityId::COURIER_AUTODELIVER => courier_toggle_autodeliver;
    AbilityId::COURIER_TAKE_STASH_AND_TRANSFER => courier_take_stash;
    AbilityId::COURIER_RETURN_STASH => courier_return_items;
    AbilityId::COURIER_TRANSFER_TO_OTHER => courier_transfer_to_other;
    AbilityId::FLING_RELEASE => cast_fling_release;
    dotaoss_core::NECRONOMICON_ARCHER_PURGE => cast_necronomicon_archer_purge;
};

/// Builds the full `[AbilityHooks; ABILITY_COUNT]` lookup table from `hooks`, verifying that
/// no ability has duplicate rows, no neutral ability is in `hooks`, and every active
/// (non-passive, non-innate, non-retired) hero/courier/objective ability has a hook while
/// passive, innate, and retired abilities default to [`INERT`].
pub const fn build_ability_hooks(
    hooks: &[(AbilityId, AbilityHooks)],
) -> [AbilityHooks; ABILITY_COUNT] {
    let mut every = [INERT; ABILITY_COUNT];
    let mut hooked = [false; ABILITY_COUNT];
    let mut at = 0;
    while at < hooks.len() {
        let id = hooks[at].0.0 as usize;
        assert!(id < ABILITY_COUNT && !hooked[id], "one row an ability");
        hooked[id] = true;
        every[id] = hooks[at].1;
        at += 1;
    }
    let mut id = 0;
    while id < ABILITY_COUNT {
        let neutral = NeutralAbility::of(AbilityId(id as u16)).is_some();
        let def = &dotaoss_core::ABILITIES[id];
        if let Some(target) = def.delegates_hooks_to {
            assert!(!hooked[id], "a delegated ability uses no HOOKS row");
            assert!(
                hooked[target.0 as usize],
                "delegated hook target must have a HOOKS row"
            );
            every[id] = every[target.0 as usize];
            hooked[id] = true;
        }
        let default_inert = def.passive || def.innate || def.retired;
        if neutral {
            assert!(!hooked[id], "a neutral ability uses no HOOKS row");
        } else if !default_inert {
            assert!(hooked[id], "a row for every active ability but a neutral's");
        }
        id += 1;
    }
    every
}

/// Every ability's hooks, indexed by [`AbilityId`] like
/// [`dotaoss_core::ABILITIES`]: a hero's or courier's from [`HOOKS`] (with
/// passives and innates defaulting to [`INERT`]), a neutral's inert.
static ABILITY_HOOKS: [AbilityHooks; ABILITY_COUNT] = build_ability_hooks(HOOKS);

/// What one ability does, or nothing if no such ability exists. A neutral's
/// goes off through its mechanics, before any hook: what is left to a hook
/// is to run on and end, which none of them does.
pub fn ability_hooks(id: AbilityId) -> Option<&'static AbilityHooks> {
    ABILITY_HOOKS.get(usize::from(id.0))
}
