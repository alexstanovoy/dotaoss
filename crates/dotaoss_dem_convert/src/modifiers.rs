//! Live modifier tracking from Source 2's `ActiveModifiers` string table.
//!
//! Tracks active buff/debuff entries per parent entity for:
//! - side-bound true-sight / reveal grants used in `seen_by`,
//! - `UnitView::effects` (`EffectView` entries validated against visible casters),
//! - hero consumed upgrades (Aghanim's Shard, Scepter Blessing, Moon Shard) and illusion/reincarnation flags.

use std::collections::BTreeMap;

use dotadem::modifiers::{ModifierEntry, ModifierEntryType};
use dotadem::string_tables::Table;
use dotadem::{Handle, StringTables};
use dotaoss_proto::game_limits::MAX_RELOCATE_WARNINGS;
use dotaoss_proto::limits::{MAX_BARRIERS_PER_UNIT, MAX_EFFECTS_PER_UNIT};
use dotaoss_proto::{
    AbilityId, BarrierView, CooldownView, EffectId, EffectView, EntityId, Fixed, GroundZoneView,
    HeroUpgrades, Inflictor, RelocateWarning, StatusFlags, Team, Ticks, ZoneShape,
};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::barriers::{Worn, barrier_beside};
use crate::catalogue::catalogue;
use crate::derived_stats::{CasterFacts, NamedChange};
use crate::effect_terms::{self, Shown};
use crate::fields::{believed, deadline_to_ticks_left, modifier_ticks, source2_to_vec2};
use crate::ground_effects::Spot;

/// Hard bound on `ActiveModifiers` string-table slots to guard against malicious inputs.
const MAX_ACTIVE_MODIFIER_SLOTS: usize = 32_768;

/// Stored metadata for one active modifier slot.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LiveModifier {
    pub parent_index: u32,
    pub parent_handle: u32,
    pub mod_index: i32,
    pub serial_num: i32,
    pub modifier_class: Option<i32>,
    pub ability_level: i32,
    pub stack_count: i32,
    pub damage: Option<i32>,
    pub armor: Option<i32>,
    /// Highest `armor` value observed on this live modifier instance (for shields whose remaining
    /// capacity shrinks in `armor` without a separate maximum field).
    pub peak_armor: Option<i32>,
    pub bonus_health: Option<i32>,
    pub move_slow: Option<f32>,
    /// What Liquid Courage tells its present change of speed with, in percent.
    pub activity: Option<i32>,
    /// What several others tell theirs with.
    pub movement_speed: Option<i32>,
    pub creation_time: f32,
    pub duration: f32,
    pub channel_time: f32,
    pub caster_handle: Option<u32>,
    pub aura_owner_handle: Option<u32>,
    pub aura: bool,
    pub ability_handle: Option<u32>,
    pub custom_entity_handle: Option<u32>,
    pub v_end: Option<(f64, f64)>,
    pub subtle: bool,
    pub has_scepter: bool,
    /// How long the unit takes to fade, for a modifier that hides it.
    pub fade: Option<f32>,
    /// The field of a fade's time, in which others tell a change of speed.
    pub fade_time: Option<f32>,
    /// How much of its own numbers it works with, in percent: less from an illusion's attack.
    pub effectiveness: f32,
}

/// Extracted live `modifier_teleporting` record for `WorldView::teleports`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ActiveTeleportMod {
    pub parent_handle: u32,
    pub destination_s2: (f64, f64),
    pub creation_time: f32,
    pub duration: f32,
    pub custom_entity_handle: Option<u32>,
}

#[derive(Clone, Copy)]
pub(crate) struct IllusionOrigin {
    pub created_at: u32,
    pub caster: u32,
    pub inflictor: Inflictor,
}

fn select_illusion_birth<'a>(
    parent: Handle,
    now_secs: f32,
    modifiers: impl Iterator<Item = (&'a str, &'a LiveModifier)>,
    resolve_inflictor: impl Fn(u32) -> Option<Inflictor>,
) -> Option<(u32, Option<IllusionOrigin>)> {
    let mut generic_birth = None;
    let mut origin = None;
    for (name, modifier) in modifiers {
        if !matches!(
            name,
            "modifier_illusion" | "modifier_terrorblade_conjureimage" | "modifier_manta"
        ) || !modifier.holds(now_secs)
            || !modifier.creation_time.is_finite()
            || modifier.creation_time <= 0.0
        {
            continue;
        }
        let created_at = modifier.creation_time.to_bits();
        if name == "modifier_illusion" {
            generic_birth = generic_birth.max(Some(created_at));
            continue;
        }
        let inflictor = if name == "modifier_manta" {
            Inflictor::Item(dotaoss_proto::ItemId::MANTA)
        } else {
            Inflictor::Ability(AbilityId::CONJURE_IMAGE)
        };
        if let Some(caster) = modifier.caster_handle
            && caster != parent.raw()
            && Handle::from_raw(caster).is_valid()
            && modifier.ability_handle.and_then(&resolve_inflictor) == Some(inflictor)
            && origin.is_none_or(|old: IllusionOrigin| {
                created_at > old.created_at
                    || (created_at == old.created_at && matches!(inflictor, Inflictor::Item(_)))
            })
        {
            origin = Some(IllusionOrigin {
                created_at,
                caster,
                inflictor,
            });
        }
    }
    let created_at = generic_birth.or(origin.map(|origin| origin.created_at))?;
    Some((
        created_at,
        origin.filter(|origin| origin.created_at == created_at),
    ))
}

pub(crate) fn attribute_terrorblade_illusion(
    effects: &mut [EffectView],
    origin: Option<IllusionOrigin>,
    resolve_caster: impl Fn(u32) -> Option<EntityId>,
) {
    for illusion in effects
        .iter_mut()
        .filter(|effect| effect.id == EffectId::ILLUSION)
    {
        if let Some(origin) = origin {
            illusion.inflictor = Some(origin.inflictor);
            illusion.caster = resolve_caster(origin.caster);
        } else if illusion.inflictor == Some(Inflictor::Ability(AbilityId::CONJURE_IMAGE)) {
            // The generic modifier can name a spell used by the original hero.
            // Only the creating modifier makes this body's origin public.
            illusion.inflictor = None;
            illusion.caster = None;
        }
    }
}

#[allow(clippy::float_arithmetic, reason = "Source 2 values are binary32")]
fn hundredths(told: f32) -> i32 {
    (told.clamp(-1_000.0, 1_000.0) * 100.0).round() as i32
}

impl LiveModifier {
    fn projected_stacks(&self, effect: EffectId, now_secs: f32) -> Option<u32> {
        if effect == EffectId::UNHOLY_STRENGTH && self.creation_time.is_finite() {
            #[allow(clippy::float_arithmetic, reason = "Source 2 timestamps are binary32")]
            let age = crate::fields::secs_to_ticks(now_secs - self.creation_time);
            return Some(age.min(u32::from(dotaoss_core::UNHOLY_RAMP_TICKS)));
        }
        if effect == EffectId::SHIELD_OF_THE_SCION_STACK {
            return Some(1);
        }
        if effect == EffectId::MEAT_SHIELD {
            return meat_shield_block(self.ability_level, None);
        }
        if effect == EffectId::RUNE_REGENERATION {
            return Some(dotaoss_core::REGENERATION_PCT as u32);
        }
        (self.stack_count > 0).then_some(self.stack_count as u32)
    }

    /// Whether the modifier lies on its unit from the start and its effect is yet to come: Dota has
    /// one modifier for the passive and for what it gives.
    fn awaits_its_trigger(&self, effect: EffectId) -> bool {
        match effect {
            EffectId::FERVOR_STACKS | EffectId::ARMAGEDDON_SPEED => self.stack_count <= 0,
            EffectId::LIQUID_COURAGE => self.duration <= 0.0,
            _ if effect.key() == Some("modifier_furbolg_enrage_attack_speed") => {
                self.duration <= 0.0
            }
            _ => false,
        }
    }

    /// The change of speed that a modifier of this name tells itself, as it is now: in basis points,
    /// or in hundredths of a unit for the river's.
    pub(crate) fn told_pace(&self, name: &str) -> Option<i32> {
        let whole = |told: i32| told.clamp(-1_000, 1_000) * 100;
        match name {
            "modifier_brewmaster_liquid_courage_passive" => self.activity.map(whole),
            "modifier_spirit_breaker_bull_rush_intrinsic" => Some(whole(self.stack_count)),
            "modifier_keeper_of_the_light_radiant_bind" => Some(-whole(self.stack_count)),
            "modifier_meepo_geostrike_debuff" => self.move_slow.map(|slow| -hundredths(slow)),
            // What all his bodies on dry land give each.
            "modifier_meepo_geomancy" | "modifier_elder_titan_ancestral_spirit_buff" => {
                Some(hundredths(self.channel_time))
            }
            // Told as none by a smoke of the item's too, whose speed is the item's own.
            "modifier_smoke_of_deceit" => self
                .movement_speed
                .filter(|&pct| pct != 0 || self.ability_level <= 0)
                .map(whole),
            "modifier_monkey_king_spring_slow"
            | "modifier_underlord_portal_buff"
            | "modifier_vengefulspirit_wave_of_terror_buff"
            | "modifier_chaos_knight_armageddon_charge" => self.movement_speed.map(whole),
            "modifier_dazzle_poison_touch"
            | "modifier_kunkka_ghost_ship_damage_absorb"
            | "modifier_path_movespeed" => self.fade_time.map(hundredths),
            "modifier_windrunner_powershot_slow" => self.fade_time.map(|slow| -hundredths(slow)),
            "modifier_antimage_persectur_slow" => self.damage.map(|slow| -whole(slow)),
            _ => None,
        }
    }

    /// How much of its own numbers it works with, in basis points, unless all of them.
    pub(crate) fn told_effectiveness(&self) -> Option<i32> {
        let told = hundredths(self.effectiveness);
        (told != dotaoss_core::rules::NOMINAL_BP && told >= 0).then_some(told)
    }

    /// The ticks a Psionic Trap had charged for when it went off.
    pub(crate) fn charged_ticks(&self, name: &str) -> Option<u32> {
        (name == "modifier_templar_assassin_trap_slow")
            .then(|| self.fade_time.map(crate::fields::secs_to_ticks))
            .flatten()
    }

    /// Resolves the modifier name from `"ModifierNames"`.
    pub(crate) fn name<'a>(&self, tables: &'a StringTables) -> Option<&'a str> {
        let idx = usize::try_from(self.modifier_class?).ok()?;
        let bytes = tables.by_name("ModifierNames")?.get(idx)?.key;
        std::str::from_utf8(bytes).ok()
    }

    /// Whether the modifier hides its unit at `now_secs`, revealed or not.
    #[allow(clippy::float_arithmetic, reason = "Source 2 timestamps are binary32")]
    pub(crate) fn hides(&self, now_secs: f32) -> bool {
        self.fade
            .is_some_and(|fade| now_secs >= self.creation_time + fade)
    }

    /// Whether the modifier holds at `now_secs`.
    ///
    /// The live table says when one ends, by taking it out, and not its duration: counters and
    /// auras outlive theirs. It does not say when one begins: the table a delayed broadcast opens
    /// with is of a server minutes ahead, and lists what is still to come.
    pub(crate) fn holds(&self, now_secs: f32) -> bool {
        #[allow(
            clippy::float_arithmetic,
            reason = "comparing Source 2 GameTime_t stamps"
        )]
        let latest_birth = now_secs + CLOCK_SLACK;
        self.creation_time.is_finite() && self.creation_time <= latest_birth
    }

    /// The ticks since it was laid.
    #[allow(clippy::float_arithmetic, reason = "Source 2 timestamps are binary32")]
    pub(crate) fn age(&self, now_secs: f32) -> u32 {
        crate::fields::secs_to_ticks((now_secs - self.creation_time).max(0.0))
    }

    /// The ticks an effect has left and had in all, if it runs on a time. An aura's duration is how
    /// long it lingers on who leaves it, and that much is always left to who has not; a counter that
    /// outlived its own has none left to tell.
    fn timing(&self, now_secs: f32) -> Option<(u32, u32)> {
        if self.aura {
            return modifier_ticks(now_secs, self.duration, now_secs);
        }
        #[allow(
            clippy::float_arithmetic,
            reason = "comparing Source 2 GameTime_t stamps"
        )]
        let outlived = now_secs > self.creation_time + self.duration + CLOCK_SLACK;
        modifier_ticks(self.creation_time, self.duration, now_secs).filter(|_| !outlived)
    }
}

/// How far, in seconds, a modifier's birth may lie past the tick it is first seen on.
const CLOCK_SLACK: f32 = 0.1;

/// Whether an application of this modifier can lie on a unit before it works, told by its `active` bit being clear.
///
/// Any other modifier with the bit clear works all the same (a Tango's healing, a knockback, the life of an illusion): Dota
/// only draws no icon for it.
fn lies_dormant(name: &str) -> bool {
    matches!(
        name,
        "modifier_grimstroke_soul_chain"
            | "modifier_marci_unleash_flurry"
            | "modifier_oracle_prognosticate"
            | "modifier_terrorblade_dark_unity"
    )
}

/// Ground zone radius, either fixed or scaled by `ability_level` via `dotaoss_core::Lv`.
#[derive(Clone, Copy, Debug)]
enum ZoneRadius {
    Fixed(i32),
    ByLevel(&'static dotaoss_core::Lv),
    /// A Shard-unlocked radius whose base table holds 0 without the Shard bonus.
    ShardByLevel(&'static dotaoss_core::Lv),
}

impl ZoneRadius {
    fn resolve(self, ability_level: i32) -> i32 {
        self.resolve_with_caster(ability_level, None)
    }

    fn resolve_with_caster(self, ability_level: i32, caster: Option<(CasterFacts, i32)>) -> i32 {
        let (lv, force_shard) = match self {
            Self::Fixed(radius) => return radius,
            Self::ByLevel(lv) => (lv, false),
            Self::ShardByLevel(lv) => (lv, true),
        };
        let rank = usize::try_from(ability_level.max(1) - 1).unwrap_or(0);
        let facts = caster.map(|(facts, _)| facts);
        let thousandths = dotaoss_core::edda_value(lv.ranks(), rank, |r| {
            let val = match facts {
                Some(facts) => lv.held_at_hero_level(r, facts.level, |by| {
                    facts.holds(by) || (force_shard && matches!(by, dotaoss_core::BonusRef::Shard))
                }),
                None if force_shard => lv.held(r, |by| matches!(by, dotaoss_core::BonusRef::Shard)),
                None => lv.at(r),
            };
            i64::from(val.0)
        });
        let base = i32::try_from(thousandths / 1_000).unwrap_or(i32::MAX);
        if lv.value.aoe {
            dotaoss_core::widened(base, caster.map_or(0, |(_, aoe)| aoe))
        } else {
            base
        }
    }
}

/// Pre-classified metadata for one `"ModifierNames"` string-table index.
#[derive(Clone, Debug)]
struct CachedModClass {
    name: Box<str>,
    effect: Option<EffectId>,
    is_reveal: bool,
    is_truesight_aura: bool,
    is_teleport: bool,
    is_relocate: bool,
    is_acorn: bool,
    ground_zone: Option<(AbilityId, ZoneRadius)>,
    tactical_thinker: bool,
    lies_dormant: bool,
    never_hides: bool,
    is_a_lifetime: bool,
    shown: Shown,
    change: NamedChange,
    flag_tag: ModFlagTag,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ModFlagTag {
    None,
    Illusion,
    Bauble,
    CloneModifier,
    TruesightImmune,
    LargoRhapsody,
    FlyingVision,
    RavensVeilBlind,
    NightmareBlind,
    ReflectionIllusion,
    Edda,
    Shard,
    ScepterConsumed,
    ScepterActive,
    MoonShardConsumed,
    Reincarnating,
    SongSleep,
    HasteRune,
    PhaseActive,
    WindwalkActive,
    Smoked,
    MomBerserk,
    Overpower,
    FocusFire,
    UrsaEnrage,
    SbBulldoze,
    Windrun,
    PaBlur,
    PaBlurActive,
    /// An enemy near her has broken the Blur, which itself lies on her for a moment more.
    PaBlurRevealed,
    BanishNodrawExempt,
    Ethereal,
    MkHiddenSoldier,
    TrollMelee,
    VengeanceIllusion,
    SummonKill,
    GateWarp,
    ForcedPush,
    ForcedAirborne(AbilityId),
    /// Moved along by whatever ability or item laid it.
    Shoved,
    MeatHookCaught,
    Slow,
}

impl CachedModClass {
    fn from_name(name: &str) -> Self {
        let flag_tag = match name {
            "modifier_illusion" => ModFlagTag::Illusion,
            "modifier_vengefulspirit_hybrid_special" => ModFlagTag::VengeanceIllusion,
            "modifier_kill" => ModFlagTag::SummonKill,
            "modifier_twin_gate_warp_channel" => ModFlagTag::GateWarp,
            "modifier_item_forcestaff_active"
            | "modifier_forcestaff_active"
            | "modifier_item_hurricane_pike_active"
            | "modifier_item_hurricane_pike_active_alternate"
            | "modifier_item_force_boots_active" => ModFlagTag::ForcedPush,
            // From tree to tree, and down from one.
            "modifier_monkey_king_bounce_leap" | "modifier_monkey_king_arc_to_ground" => {
                ModFlagTag::ForcedAirborne(AbilityId::TREE_DANCE)
            }
            "modifier_monkey_king_bounce_spring" => {
                ModFlagTag::ForcedAirborne(AbilityId::PRIMAL_SPRING)
            }
            "modifier_monkey_king_boundless_strike_shard_movement" => {
                ModFlagTag::ForcedAirborne(AbilityId::BOUNDLESS_STRIKE)
            }
            "modifier_marci_lunge_arc" => ModFlagTag::ForcedAirborne(AbilityId::MARCI_REBOUND),
            "modifier_crystal_maiden_crystal_clone" => {
                ModFlagTag::ForcedAirborne(AbilityId::CRYSTAL_CLONE)
            }
            "modifier_flamebreak_knockback" | "modifier_batrider_flamebreak_knockback" => {
                ModFlagTag::ForcedAirborne(AbilityId::FLAMEBREAK)
            }
            "modifier_sniper_concussive_grenade_knockback" => {
                ModFlagTag::ForcedAirborne(AbilityId::CONCUSSIVE_GRENADE)
            }
            "modifier_knockback"
            | "modifier_beastmaster_prima_roar_push"
            | "modifier_bex_howling_mass_ejection_knockback"
            | "modifier_drowranger_wave_of_silence_knockback"
            | "modifier_huskar_inner_fire_knockback"
            | "modifier_invoker_deafening_blast_knockback"
            | "modifier_item_harpoon_pull"
            | "modifier_kez_grappling_claw_movement"
            | "modifier_largo_catchy_lick_knockback"
            | "modifier_pangolier_gyroshell_bounce"
            | "modifier_primal_beast_onslaught_knockback"
            | "modifier_queenofpain_sonic_wave_knockback"
            | "modifier_rattletrap_cog_push"
            | "modifier_ringmaster_wheel_knockback"
            | "modifier_sniper_headshot_knockback"
            | "modifier_spiritbreaker_greater_bash_knockback" => ModFlagTag::Shoved,
            "modifier_pudge_meat_hook" => ModFlagTag::MeatHookCaught,
            "modifier_item_enchanters_bauble" => ModFlagTag::Bauble,
            "modifier_arc_warden_tempest_double"
            | "modifier_dazzle_nothl_projection_soul_clone" => ModFlagTag::CloneModifier,
            "modifier_slark_shadow_dance"
            | "modifier_slark_depth_shroud"
            | "modifier_invisible_truesight_immune" => ModFlagTag::TruesightImmune,
            "modifier_largo_amphibian_rhapsody_self" => ModFlagTag::LargoRhapsody,
            "modifier_night_stalker_darkness"
            | "modifier_rattletrap_jetpack"
            | "modifier_winter_wyvern_arctic_burn_flight" => ModFlagTag::FlyingVision,
            "modifier_kez_ravens_veil_blind" => ModFlagTag::RavensVeilBlind,
            "modifier_bane_nightmare" => ModFlagTag::NightmareBlind,
            "modifier_terrorblade_reflection_invulnerability" => ModFlagTag::ReflectionIllusion,
            "modifier_winter_wyvern_eldwurms_edda" | "modifier_item_eldwurms_edda" => {
                ModFlagTag::Edda
            }
            "modifier_item_aghanims_shard" => ModFlagTag::Shard,
            "modifier_item_ultimate_scepter_consumed"
            | "modifier_item_ultimate_scepter_consumed_alchemist" => ModFlagTag::ScepterConsumed,
            "modifier_item_ultimate_scepter" => ModFlagTag::ScepterActive,
            "modifier_item_moon_shard_consumed" => ModFlagTag::MoonShardConsumed,
            "modifier_reincarnating" => ModFlagTag::Reincarnating,
            "modifier_naga_siren_song_of_the_siren" => ModFlagTag::SongSleep,
            "modifier_rune_haste" => ModFlagTag::HasteRune,
            "modifier_item_phase_boots_active" => ModFlagTag::PhaseActive,
            "modifier_item_silver_edge_windwalk" | "modifier_item_invisibility_edge_windwalk" => {
                ModFlagTag::WindwalkActive
            }
            "modifier_smoke_of_deceit" => ModFlagTag::Smoked,
            "modifier_item_mask_of_madness_berserk" => ModFlagTag::MomBerserk,
            "modifier_ursa_overpower" => ModFlagTag::Overpower,
            "modifier_windrunner_focusfire" => ModFlagTag::FocusFire,
            "modifier_ursa_enrage" => ModFlagTag::UrsaEnrage,
            "modifier_spirit_breaker_bulldoze" => ModFlagTag::SbBulldoze,
            "modifier_windrunner_windrun" => ModFlagTag::Windrun,
            "modifier_phantom_assassin_blur" => ModFlagTag::PaBlur,
            "modifier_phantom_assassin_blur_active" => ModFlagTag::PaBlurActive,
            "modifier_phantom_assassin_blur_revealed" => ModFlagTag::PaBlurRevealed,
            "modifier_morphling_waveform"
            | "modifier_shadow_demon_disruption"
            | "modifier_obsidian_destroyer_astral_imprisonment_prison"
            | "modifier_puck_phase_shift"
            | "modifier_phoenix_supernova_hiding"
            | "modifier_tusk_snowball_movement"
            | "modifier_tusk_snowball_movement_friendly"
            | "modifier_brewmaster_primal_split"
            | "modifier_ember_spirit_sleight_of_fist_caster"
            | "modifier_ember_spirit_sleight_of_fist_caster_invulnerability"
            | "modifier_juggernaut_omnislash"
            | "modifier_phantom_lancer_doppelwalk_phase"
            | "modifier_phantomlancer_dopplewalk_phase"
            | "modifier_riki_tricks_of_the_trade_phase"
            | "modifier_storm_spirit_ball_lightning" => ModFlagTag::BanishNodrawExempt,
            "modifier_ghost_state"
            | "modifier_item_ethereal_blade_ethereal"
            | "modifier_item_crellas_crozier_active"
            | "modifier_pugna_decrepify"
            | "modifier_pugna_decrepify_ally"
            | "modifier_necrolyte_ghost_shroud_active"
            | "modifier_necrophos_death_seeker_ethereal"
            | "modifier_necrolyte_death_seeker"
            | "modifier_muerta_pierce_the_veil_buff"
            | "modifier_muerta_spectral_slug_ethereal"
            | "modifier_item_book_of_shadows_buff"
            | "modifier_leshrac_decrepify"
            | "modifier_leshrac_greater_lightning_storm_debuff" => ModFlagTag::Ethereal,
            "modifier_monkey_king_fur_army_soldier_hidden" => ModFlagTag::MkHiddenSoldier,
            "modifier_troll_warlord_melee" => ModFlagTag::TrollMelee,
            _ if is_slow_modifier_name(name) => ModFlagTag::Slow,
            _ => ModFlagTag::None,
        };
        Self {
            name: name.into(),
            effect: catalogue().effect_by_key(name),
            is_reveal: is_reveal_modifier(name),
            is_truesight_aura: is_truesight_aura_modifier(name),
            is_teleport: name == "modifier_teleporting",
            is_relocate: name == "modifier_wisp_relocate_thinker",
            is_acorn: matches!(
                name,
                "modifer_hoodwink_acorn_shot_tree_thinker"
                    | "modifier_hoodwink_acorn_shot_tree_thinker"
            ),
            ground_zone: ground_zone_spec(name),
            tactical_thinker: is_tactical_thinker(name),
            lies_dormant: lies_dormant(name),
            never_hides: name == "modifier_obsidian_destroyer_equilibrium_barrier",
            is_a_lifetime: effect_terms::is_a_lifetime(name),
            shown: effect_terms::shown(name),
            change: NamedChange::of(name),
            flag_tag,
        }
    }
}

/// Tracks all live modifiers indexed by `ActiveModifiers` slot and grouped by parent entity index.
#[derive(Default)]
pub(crate) struct ModifierTracker {
    slots: Vec<Option<LiveModifier>>,
    by_parent: FxHashMap<u32, Vec<usize>>,
    zone_by_serial: FxHashMap<u32, Vec<usize>>,
    class_cache: Vec<Option<CachedModClass>>,
}

impl ModifierTracker {
    pub(crate) fn new() -> Self {
        Self {
            slots: Vec::new(),
            by_parent: FxHashMap::default(),
            zone_by_serial: FxHashMap::default(),
            class_cache: Vec::new(),
        }
    }

    pub(crate) fn clear(&mut self) {
        self.slots.clear();
        self.by_parent.clear();
        self.zone_by_serial.clear();
        self.class_cache.clear();
    }

    #[inline]
    fn cached_class(&self, modifier_class: Option<i32>) -> Option<&CachedModClass> {
        let idx = usize::try_from(modifier_class?).ok()?;
        self.class_cache.get(idx)?.as_ref()
    }

    /// Whether what the modifier gives its wearer is upon it now.
    pub(crate) fn takes_effect(&self, modifier: &LiveModifier, now_secs: f32) -> bool {
        let effect = self
            .cached_class(modifier.modifier_class)
            .and_then(|class| class.effect);
        modifier.holds(now_secs)
            && !effect.is_some_and(|effect| modifier.awaits_its_trigger(effect))
    }

    /// Resolves a modifier's name via the O(1) `"ModifierNames"` cache, falling back to `tables`.
    #[inline]
    pub(crate) fn modifier_name<'a>(
        &'a self,
        m: &LiveModifier,
        tables: &'a StringTables,
    ) -> Option<&'a str> {
        if let Some(cached) = self.cached_class(m.modifier_class) {
            return Some(&cached.name);
        }
        m.name(tables)
    }

    /// What the `name` of a modifier tells of its change of stats.
    #[inline]
    pub(crate) fn named_change(&self, modifier: &LiveModifier, name: &str) -> NamedChange {
        self.cached_class(modifier.modifier_class)
            .map_or_else(|| NamedChange::of(name), |class| class.change)
    }

    /// Observes one write to any string table; tracks `"ActiveModifiers"` and caches `"ModifierNames"`.
    pub(crate) fn observe(
        &mut self,
        table: &Table,
        index: usize,
    ) -> Option<(EffectId, LiveModifier)> {
        if table.name() == "ModifierNames" {
            self.observe_modifier_name(table, index);
            return None;
        }
        if table.name() != "ActiveModifiers" || index >= MAX_ACTIVE_MODIFIER_SLOTS {
            return None;
        }
        let write = table.get(index)?;
        let Some(bytes) = write.value else {
            self.remove_slot(index);
            return None;
        };
        let entry = ModifierEntry::decode(bytes).ok()?;
        match entry.entry_type.unwrap_or(ModifierEntryType::ACTIVE) {
            ModifierEntryType::ACTIVE => self.observe_active_modifier(index, &entry),
            ModifierEntryType::REMOVED => {
                self.remove_slot(index);
                None
            }
            _ => None,
        }
    }

    fn observe_modifier_name(&mut self, table: &Table, index: usize) {
        if index >= MAX_ACTIVE_MODIFIER_SLOTS {
            return;
        }
        if index >= self.class_cache.len() {
            self.class_cache.resize(index + 1, None);
        }
        self.class_cache[index] = table
            .get(index)
            .and_then(|entry| std::str::from_utf8(entry.key).ok())
            .map(CachedModClass::from_name);
    }

    fn observe_active_modifier(
        &mut self,
        index: usize,
        entry: &ModifierEntry<'_>,
    ) -> Option<(EffectId, LiveModifier)> {
        let cached = self.cached_class(entry.modifier_class);
        if entry.active == Some(false) && cached.is_some_and(|class| class.lies_dormant) {
            self.remove_slot(index);
            return None;
        }
        let key = entry.key()?;
        let parent_handle = Handle::from_raw(key.parent_handle);
        if !parent_handle.is_valid() {
            self.remove_slot(index);
            return None;
        }
        let prior = self.slots.get(index).and_then(Option::as_ref).copied();
        let new_application = prior.is_none_or(|prior| {
            prior.parent_handle != key.parent_handle
                || prior.mod_index != key.index
                || prior.serial_num != key.serial_num
        });
        let never_hides = cached.is_some_and(|class| class.never_hides);
        let tracks_zone = cached.is_none_or(|class| class.ground_zone.is_some());
        let live = build_live_modifier(
            entry,
            key.parent_handle,
            parent_handle.index(),
            key.index,
            key.serial_num,
            prior.filter(|_| !new_application),
            never_hides,
        );
        self.remove_slot(index);
        if index >= self.slots.len() {
            self.slots.resize(index + 1, None);
        }
        self.slots[index] = Some(live);
        self.by_parent
            .entry(live.parent_index)
            .or_default()
            .push(index);
        if tracks_zone {
            self.zone_by_serial
                .entry(zone_serial_id(live.serial_num))
                .or_default()
                .push(index);
        }
        if new_application {
            let effect = self.cached_class(live.modifier_class)?.effect?;
            return (!live.awaits_its_trigger(effect)).then_some((effect, live));
        }
        None
    }

    fn remove_slot(&mut self, index: usize) {
        if let Some(prev) = self.slots.get_mut(index).and_then(Option::take) {
            if let Some(list) = self.by_parent.get_mut(&prev.parent_index) {
                list.retain(|&s| s != index);
                if list.is_empty() {
                    self.by_parent.remove(&prev.parent_index);
                }
            }
            let serial_id = zone_serial_id(prev.serial_num);
            if let Some(list) = self.zone_by_serial.get_mut(&serial_id) {
                list.retain(|&s| s != index);
                if list.is_empty() {
                    self.zone_by_serial.remove(&serial_id);
                }
            }
        }
    }

    /// Iterates live modifiers attached to `parent_index` matching `parent_handle`.
    pub(crate) fn for_entity(
        &self,
        parent_index: u32,
        parent_handle: u32,
    ) -> impl Iterator<Item = &LiveModifier> {
        self.by_parent
            .get(&parent_index)
            .into_iter()
            .flat_map(move |slots| {
                slots.iter().filter_map(move |&idx| {
                    self.slots
                        .get(idx)
                        .and_then(|s| s.as_ref())
                        .filter(|m| m.parent_handle == parent_handle)
                })
            })
    }

    /// The generic modifier identifies the lifetime even if its creator is unknown.
    pub(crate) fn illusion_birth(
        &self,
        parent: Handle,
        now_secs: f32,
        tables: &StringTables,
        resolve_inflictor: impl Fn(u32) -> Option<Inflictor>,
    ) -> Option<(u32, Option<IllusionOrigin>)> {
        select_illusion_birth(
            parent,
            now_secs,
            self.for_entity(parent.index(), parent.raw())
                .filter_map(|modifier| Some((self.modifier_name(modifier, tables)?, modifier))),
            resolve_inflictor,
        )
    }

    /// Checks whether `observer` has an active reveal / true-sight grant on `parent`.
    ///
    /// `team_of_handle(raw_handle, requires_alive)` returns the source's team; when
    /// `requires_alive` is `true` (for aura-based True Sight like `modifier_truesight` from a
    /// Sentry Ward or Gem carrier), dead sources (`m_lifeState != 0`) must return `None` so
    /// decaying ward corpses cannot leak invisible heroes.
    pub(crate) fn is_revealed_to(
        &self,
        parent_index: u32,
        parent_handle: u32,
        observer: Team,
        now_secs: f32,
        tables: &StringTables,
        team_of_handle: impl Fn(u32, bool) -> Option<Team>,
    ) -> bool {
        for m in self.for_entity(parent_index, parent_handle) {
            if !m.holds(now_secs) {
                continue;
            }
            let (is_reveal, is_ts_aura) = if let Some(cached) = self.cached_class(m.modifier_class)
            {
                (cached.is_reveal, cached.is_truesight_aura)
            } else {
                let Some(name) = m.name(tables) else {
                    continue;
                };
                (is_reveal_modifier(name), is_truesight_aura_modifier(name))
            };
            if !is_reveal {
                continue;
            }
            let requires_alive = m.aura && is_ts_aura;
            let caster_team = m
                .caster_handle
                .and_then(|h| team_of_handle(h, requires_alive))
                .or_else(|| {
                    m.aura_owner_handle
                        .and_then(|h| team_of_handle(h, requires_alive))
                });
            if caster_team == Some(observer) {
                return true;
            }
        }
        false
    }

    /// Collects all active `modifier_teleporting` instances across live units.
    pub(crate) fn active_teleports(
        &self,
        now_secs: f32,
        tables: &StringTables,
    ) -> Vec<ActiveTeleportMod> {
        let mut out = Vec::new();
        for m in self.slots.iter().flatten() {
            if !m.holds(now_secs) {
                continue;
            }
            if let Some(cached) = self.cached_class(m.modifier_class) {
                if !cached.is_teleport {
                    continue;
                }
            } else if m.name(tables) != Some("modifier_teleporting") {
                continue;
            }
            let Some(dest) = m.v_end else {
                continue;
            };
            let dur = if m.duration.is_finite() && m.duration > 0.0 {
                m.duration
            } else if m.channel_time.is_finite() && m.channel_time > 0.0 {
                m.channel_time
            } else {
                3.0
            };
            out.push(ActiveTeleportMod {
                parent_handle: m.parent_handle,
                destination_s2: dest,
                creation_time: m.creation_time,
                duration: dur,
                custom_entity_handle: m.custom_entity_handle,
            });
        }
        out
    }

    /// Collects active Io Relocate arrival warnings (`modifier_wisp_relocate_thinker`) for
    /// `WorldView::relocate_warnings`.
    pub(crate) fn active_relocate_warnings(
        &self,
        now_secs: f32,
        tables: &StringTables,
        pos_of_entity: impl Fn(u32) -> Option<(f64, f64)>,
    ) -> Vec<RelocateWarning> {
        let mut out = Vec::new();
        for m in self.slots.iter().flatten() {
            if out.len() >= MAX_RELOCATE_WARNINGS {
                break;
            }
            if !m.holds(now_secs) {
                continue;
            }
            if let Some(cached) = self.cached_class(m.modifier_class) {
                if !cached.is_relocate {
                    continue;
                }
            } else if m.name(tables) != Some("modifier_wisp_relocate_thinker") {
                continue;
            }
            let Some((x, y)) = m.v_end.or_else(|| pos_of_entity(m.parent_index)) else {
                continue;
            };
            let dur = if m.duration.is_finite() && m.duration > 0.0 {
                m.duration
            } else {
                3.5
            };
            #[allow(
                clippy::float_arithmetic,
                reason = "computing Relocate arrival countdown from Source 2 GameTime_t"
            )]
            let ticks_left = deadline_to_ticks_left(m.creation_time + dur, now_secs);
            if ticks_left == 0 {
                continue;
            }
            out.push(RelocateWarning {
                destination: source2_to_vec2(x, y),
                ticks_left: dotaoss_proto::Ticks::new(ticks_left),
            });
        }
        out
    }

    /// Collects active area-of-effect ground zones backed by Source 2 thinker modifiers for
    /// `WorldView::ground_zones`.
    ///
    /// `spot` tells where a thinker lies, given whether its modifier may lie on other units too,
    /// and `drawn` are the zones that rest on no thinker.
    pub(crate) fn active_ground_zones(
        &self,
        now_secs: f32,
        tables: &StringTables,
        mut spot: impl FnMut(&LiveModifier, AbilityId, bool) -> Option<Spot>,
        team_of_handle: impl Fn(u32) -> Option<Team>,
        drawn: Vec<GroundZoneView>,
    ) -> Vec<GroundZoneView> {
        let mut out = drawn;
        let mut seen = FxHashSet::default();
        let mut seen_pos = FxHashSet::default();
        let candidates = self.collect_zone_candidates(now_secs, tables);

        for (m, ability, radius, tactical, remaining_ticks) in candidates {
            let Some(spot) = spot(m, ability, tactical) else {
                continue;
            };
            let radius = spot.radius.unwrap_or(radius);
            let team = m
                .caster_handle
                .and_then(&team_of_handle)
                .or_else(|| m.aura_owner_handle.and_then(&team_of_handle))
                .or_else(|| team_of_handle(m.parent_handle))
                .unwrap_or(Team::Neutral);
            if !seen.insert((m.parent_handle, ability, radius)) {
                continue;
            }
            let center = spot.center;
            // Deduplicate overlapping modifiers for the same `(ability, ability_handle, team)` at
            // the same world location (quantized to 4 world units so distinct thinkers stay kept).
            let pos_key = (
                ability,
                m.ability_handle,
                team,
                center.x.raw >> (Fixed::FRAC_BITS + 2),
                center.y.raw >> (Fixed::FRAC_BITS + 2),
            );
            if !seen_pos.insert(pos_key)
                || is_duplicate_chronosphere_zone(&out, ability, tactical, team, center)
            {
                continue;
            }
            let formation_ticks =
                ground_zone_formation_ticks(ability, m.creation_time, now_secs, remaining_ticks);
            out.push(GroundZoneView {
                id: zone_serial_id(m.serial_num),
                inflictor: Inflictor::Ability(ability),
                team,
                at: center,
                shape: ZoneShape::Circle { radius },
                host: None,
                remaining: Ticks::new(remaining_ticks),
                formation: Ticks::new(formation_ticks),
            });
        }
        dotaoss_core::visibility::finalize_ground_zones(None, &mut out);
        out
    }

    fn collect_zone_candidates<'a>(
        &'a self,
        now_secs: f32,
        tables: &StringTables,
    ) -> Vec<(&'a LiveModifier, AbilityId, i32, bool, u32)> {
        let mut candidates = Vec::new();
        for m in self.slots.iter().flatten() {
            if !m.holds(now_secs) {
                continue;
            }
            let (ability, zone_radius, tactical) =
                if let Some(cached) = self.cached_class(m.modifier_class) {
                    let Some((ability, zone_radius)) = cached.ground_zone else {
                        continue;
                    };
                    (ability, zone_radius, cached.tactical_thinker)
                } else {
                    let Some(name) = m.name(tables) else {
                        continue;
                    };
                    let Some((ability, zone_radius)) = ground_zone_spec(name) else {
                        continue;
                    };
                    (ability, zone_radius, is_tactical_thinker(name))
                };
            let remaining_ticks = told_secs(m).or_else(|| untold_zone_secs(ability)).map_or(
                30,
                |secs| {
                    #[allow(
                        clippy::float_arithmetic,
                        reason = "computing ground zone remaining ticks from Source 2 GameTime_t"
                    )]
                    deadline_to_ticks_left(m.creation_time + secs, now_secs)
                },
            );
            if remaining_ticks == 0 {
                continue;
            }
            let radius = zone_radius.resolve(m.ability_level);
            candidates.push((m, ability, radius, tactical, remaining_ticks));
        }
        // Emit primary ground thinkers before unit-attached tactical fallbacks, timed thinkers
        // before untimed adornments, and fresher recasts before expiring thinkers.
        candidates.sort_by_key(|&(m, _, _, is_secondary, remaining)| {
            (
                is_secondary,
                told_secs(m).is_none(),
                std::cmp::Reverse(remaining),
                std::cmp::Reverse(m.creation_time.to_bits()),
            )
        });
        candidates
    }

    /// The levels of the Quas, Wex and Exort a unit has learned: each lies on it as a modifier.
    pub(crate) fn orb_levels(&self, unit: u32, tables: &StringTables) -> [u8; 3] {
        let mut levels = [0; 3];
        for modifier in self.for_entity(Handle::from_raw(unit).index(), unit) {
            let orb = match self.modifier_name(modifier, tables) {
                Some("modifier_invoker_quas_intrinsic") => 0,
                Some("modifier_invoker_wex_intrinsic") => 1,
                Some("modifier_invoker_exort_intrinsic") => 2,
                _ => continue,
            };
            levels[orb] = modifier.ability_level.clamp(0, i32::from(u8::MAX)) as u8;
        }
        levels
    }

    /// How fast Chaos Knight charges, for an illusion in the line this modifier forms up beside him.
    pub(crate) fn pace_of_the_charge(
        &self,
        held: &LiveModifier,
        name: &str,
        tables: &StringTables,
    ) -> Option<i32> {
        const CHARGE: &str = "modifier_chaos_knight_armageddon_charge";
        if name != "modifier_chaos_knight_armageddon_formation" {
            return None;
        }
        let knight = held.caster_handle?;
        self.for_entity(Handle::from_raw(knight).index(), knight)
            .find(|charge| self.modifier_name(charge, tables) == Some(CHARGE))?
            .told_pace(CHARGE)
    }

    /// Whether the modifier with this serial number still lies on this unit.
    pub(crate) fn stands(&self, parent_handle: u32, serial_num: i32) -> bool {
        self.for_entity(Handle::from_raw(parent_handle).index(), parent_handle)
            .any(|modifier| modifier.serial_num == serial_num)
    }

    /// The units that carry a modifier now.
    pub(crate) fn carriers<'a>(
        &'a self,
        name: &'a str,
        now_secs: f32,
        tables: &'a StringTables,
    ) -> impl Iterator<Item = Handle> + 'a {
        self.slots
            .iter()
            .flatten()
            .filter(move |modifier| {
                self.modifier_name(modifier, tables) == Some(name) && modifier.holds(now_secs)
            })
            .map(|modifier| Handle::from_raw(modifier.parent_handle))
    }

    pub(crate) fn acorn_sites(
        &self,
        now_secs: f32,
        tables: &StringTables,
        position: impl Fn(Handle) -> Option<dotaoss_proto::Vec2>,
    ) -> Vec<dotaoss_proto::Vec2> {
        self.slots
            .iter()
            .flatten()
            .filter(|m| {
                m.holds(now_secs)
                    && if let Some(cached) = self.cached_class(m.modifier_class) {
                        cached.is_acorn
                    } else {
                        matches!(
                            m.name(tables),
                            Some(
                                "modifer_hoodwink_acorn_shot_tree_thinker"
                                    | "modifier_hoodwink_acorn_shot_tree_thinker"
                            )
                        )
                    }
            })
            .filter_map(|m| position(Handle::from_raw(m.parent_handle)))
            .take(dotaoss_proto::limits::MAX_PLANTED_TREES)
            .collect()
    }

    /// Checks if the unit carries `modifier_illusion` or `modifier_reincarnating` and extracts
    /// consumed permanent upgrades (`HeroUpgrades`).
    pub(crate) fn unit_flags(
        &self,
        parent_index: u32,
        parent_handle: u32,
        now_secs: f32,
        tables: &StringTables,
    ) -> UnitModifierFlags {
        let mut flags = UnitModifierFlags::default();
        let mut blur_revealed = false;
        for m in self.for_entity(parent_index, parent_handle) {
            if !m.holds(now_secs) {
                continue;
            }
            let tag = if let Some(cached) = self.cached_class(m.modifier_class) {
                cached.flag_tag
            } else {
                let Some(name) = m.name(tables) else {
                    continue;
                };
                CachedModClass::from_name(name).flag_tag
            };
            match tag {
                ModFlagTag::None => {}
                ModFlagTag::Illusion => flags.is_illusion = true,
                ModFlagTag::Bauble if m.caster_handle == Some(parent_handle) => {
                    flags.bauble_rank = m.stack_count.clamp(0, i32::from(u8::MAX - 1)) as u8 + 1;
                }
                ModFlagTag::Bauble => {}
                ModFlagTag::CloneModifier => flags.is_clone_modifier = true,
                ModFlagTag::TruesightImmune => flags.truesight_immune = true,
                ModFlagTag::LargoRhapsody => flags.largo_rhapsody = true,
                ModFlagTag::FlyingVision => flags.flying_vision = true,
                ModFlagTag::RavensVeilBlind => flags.ravens_veil_blind = true,
                ModFlagTag::NightmareBlind => flags.nightmare_blind = true,
                ModFlagTag::ReflectionIllusion => flags.reflection_illusion = true,
                ModFlagTag::Edda => {
                    if m.ability_handle.is_some() {
                        flags.edda_ability_handle = m.ability_handle;
                    }
                }
                ModFlagTag::Shard => flags.upgrades.shard = true,
                ModFlagTag::ScepterConsumed => {
                    flags.upgrades.scepter_blessing = true;
                    flags.scepter_active = true;
                }
                ModFlagTag::ScepterActive => flags.scepter_active = true,
                ModFlagTag::MoonShardConsumed => flags.upgrades.moon_shard = true,
                ModFlagTag::Reincarnating => flags.reincarnating = true,
                ModFlagTag::SongSleep => flags.song_sleep = true,
                ModFlagTag::HasteRune => flags.haste_rune = true,
                ModFlagTag::PhaseActive => flags.phase_active = true,
                ModFlagTag::WindwalkActive => flags.windwalk_active = true,
                ModFlagTag::Smoked => flags.smoked = true,
                ModFlagTag::MomBerserk => flags.mom_berserk = true,
                ModFlagTag::Overpower => flags.overpower = true,
                ModFlagTag::FocusFire => flags.focus_fire = true,
                ModFlagTag::UrsaEnrage => flags.ursa_enrage = true,
                ModFlagTag::SbBulldoze => flags.sb_bulldoze = true,
                ModFlagTag::Windrun => flags.windrun = true,
                ModFlagTag::PaBlur => {
                    flags.pa_blur = true;
                    flags.pa_blur_level =
                        flags.pa_blur_level.max(m.ability_level.clamp(0, 4) as u8);
                }
                ModFlagTag::PaBlurActive => {
                    flags.pa_blur = true;
                    flags.pa_blur_active = true;
                    flags.pa_blur_level =
                        flags.pa_blur_level.max(m.ability_level.clamp(0, 4) as u8);
                }
                ModFlagTag::PaBlurRevealed => blur_revealed = true,
                ModFlagTag::BanishNodrawExempt => flags.banish_nodraw_exempt = true,
                ModFlagTag::Ethereal => flags.is_ethereal = true,
                ModFlagTag::MkHiddenSoldier => flags.mk_hidden_soldier = true,
                ModFlagTag::TrollMelee => flags.troll_melee = true,
                ModFlagTag::VengeanceIllusion => flags.is_vengeance_illusion = true,
                ModFlagTag::GateWarp => flags.warps_through_gate = true,
                ModFlagTag::SummonKill => {
                    if flags.summon_ability_handle.is_none() {
                        flags.summon_ability_handle = m.ability_handle;
                    }
                }
                ModFlagTag::ForcedPush => {
                    flags.forced_pushed = true;
                    if flags.forced_push_ability.is_none() {
                        flags.forced_push_ability = m.ability_handle;
                    }
                }
                ModFlagTag::ForcedAirborne(ability) => {
                    if flags.forced_airborne.is_none() {
                        flags.forced_airborne = Some((ability, m.creation_time, m.duration));
                    }
                }
                ModFlagTag::Shoved => {
                    if let Some(by) = m.ability_handle {
                        flags.shoved = Some((by, m.creation_time, m.duration));
                    }
                }
                ModFlagTag::MeatHookCaught => {
                    if flags.meat_hook_caster.is_none() {
                        flags.meat_hook_caster = m.caster_handle;
                    }
                }
                ModFlagTag::Slow => flags.has_slow = true,
            }
        }
        flags.pa_blur_active &= !blur_revealed;
        flags
    }

    /// Projects visible `dotaoss_core::EFFECTS` onto a deterministic `Vec<EffectView>`,
    /// returning `(effects, mapped_count, unmapped_count)`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn project_effects(
        &self,
        parent_index: u32,
        parent_handle: u32,
        now_secs: f32,
        tables: &StringTables,
        resolve_caster: impl Fn(u32) -> Option<EntityId>,
        resolve_inflictor: impl Fn(u32) -> Option<Inflictor>,
        is_friend: impl Fn(u32) -> bool,
        force_illusion: bool,
    ) -> (Vec<EffectView>, u64, u64) {
        let mut mapped = 0u64;
        let mut unmapped = 0u64;
        // Deduplicate & sort deterministically by (EffectId, mod_index, serial_num).
        let mut ordered = NamedEffects::new();

        for m in self.for_entity(parent_index, parent_handle) {
            if !m.holds(now_secs) {
                continue;
            }
            let read_now;
            let class = match self.cached_class(m.modifier_class) {
                Some(class) => class,
                None => {
                    let Some(name) = m.name(tables) else {
                        continue;
                    };
                    read_now = CachedModClass::from_name(name);
                    &read_now
                }
            };
            let effect_opt = match class.shown {
                Shown::By(effect) => Some(effect),
                _ => class.effect,
            };
            if class.is_a_lifetime {
                let time = m.timing(now_secs).map(|(left, total)| CooldownView {
                    left: Ticks::new(left),
                    total: Ticks::new(total),
                });
                let life = EffectView {
                    effective_controls: 0,
                    id: EffectId::TIMED_LIFE,
                    key: m.serial_num.unsigned_abs(),
                    time,
                    stacks: None,
                    caster: m.caster_handle.and_then(&resolve_caster),
                    inflictor: m.ability_handle.and_then(&resolve_inflictor),
                };
                ordered.insert(
                    (life.id.0, m.mod_index, m.serial_num),
                    (m.modifier_class, m.aura, life),
                );
                if effect_opt.is_none() {
                    mapped += 1;
                    continue;
                }
            }
            let Some(effect_id) = effect_opt else {
                if !m.subtle {
                    unmapped += 1;
                }
                continue;
            };
            let is_shown = match class.shown {
                Shown::ByNothing => false,
                Shown::OnceCounted => m.stack_count > 0,
                Shown::By(_) | Shown::ByItsName => true,
            };
            if m.awaits_its_trigger(effect_id) || !is_shown {
                continue;
            }
            let laid_by = match m.caster_handle {
                Some(caster) if caster == parent_handle => LaidBy::Itself,
                Some(caster) if is_friend(caster) => LaidBy::Friend,
                _ => LaidBy::Other,
            };
            let Some(effect_id) = worn_as(effect_id, laid_by) else {
                continue;
            };
            let inflictor = m.ability_handle.and_then(&resolve_inflictor).or_else(|| {
                use dotaoss_proto::MapRuleSource;
                match effect_id {
                    EffectId::FOUNTAIN => Some(Inflictor::MapRule(MapRuleSource::FountainAura)),
                    EffectId::GUARDED => Some(Inflictor::MapRule(MapRuleSource::TowerGuard)),
                    EffectId::BACKDOOR_PROTECTION => {
                        Some(Inflictor::MapRule(MapRuleSource::BackdoorProtection))
                    }
                    EffectId::FORTIFIED => Some(Inflictor::MapRule(MapRuleSource::Fortified)),
                    EffectId::CAPTURE_GUARD => {
                        Some(Inflictor::MapRule(MapRuleSource::OutpostGuard))
                    }
                    _ => None,
                }
            });
            mapped += 1;
            let time = m.timing(now_secs).map(|(left, total)| CooldownView {
                left: Ticks::new(left),
                total: Ticks::new(total),
            });
            let stacks = m.projected_stacks(effect_id, now_secs);
            let caster = m.caster_handle.and_then(&resolve_caster);
            let effect = EffectView {
                effective_controls: 0,
                id: effect_id,
                key: m.serial_num.unsigned_abs(),
                time,
                stacks,
                caster,
                inflictor,
            };
            let name = self.modifier_name(m, tables).unwrap_or_default();
            let effect = effect_terms::told_as_the_server_does(effect, name);
            for id in [Some(effect_id), barrier_beside(effect_id, m)] {
                let Some(id) = id else { continue };
                ordered.insert(
                    (id.0, m.mod_index, m.serial_num),
                    (m.modifier_class, m.aura, EffectView { id, ..effect }),
                );
            }
        }

        let mut out = one_of_each_held_in_parts(ordered);
        truncate_effects_fairly(&mut out, MAX_EFFECTS_PER_UNIT);

        // Ensure illusion bodies always carry `EffectId::ILLUSION` (even if the real modifier was
        // truncated past `MAX_EFFECTS_PER_UNIT`) so client validation distinguishes them from the
        // real hero body (`AmbiguousOwnHero`).
        if force_illusion && !out.iter().any(|e| e.id == EffectId::ILLUSION) {
            if out.len() >= MAX_EFFECTS_PER_UNIT {
                out.pop();
            }
            out.push(EffectView {
                effective_controls: 0,
                id: EffectId::ILLUSION,
                key: 0,
                time: None,
                stacks: None,
                caster: None,
                inflictor: None,
            });
        }

        // Grimstroke's Dark Portrait carries `modifier_illusion` without an ability handle
        // alongside `modifier_grimstroke_scepter_buff`; stamp `AbilityId::DARK_PORTRAIT` so
        // side projection discloses it as a public illusion.
        if out.iter().any(|e| e.id == EffectId::DARK_PORTRAIT_BUFF) {
            for illusion in out
                .iter_mut()
                .filter(|e| e.id == EffectId::ILLUSION && e.inflictor.is_none())
            {
                illusion.inflictor = Some(Inflictor::Ability(AbilityId::DARK_PORTRAIT));
            }
        }

        (out, mapped, unmapped)
    }

    /// Marks projected breakable aura effects with `stacks = Some(0)` whenever every active
    /// source providing that aura on the unit is currently Broken (`StatusFlags::BROKEN`).
    pub(crate) fn mark_broken_aura_effects(
        &self,
        units: &mut [dotaoss_proto::UnitView],
        now_secs: f32,
        tables: &StringTables,
    ) {
        let broken_units: FxHashSet<EntityId> = units
            .iter()
            .filter(|u| u.statuses.bits & StatusFlags::BROKEN != 0)
            .map(|u| u.id)
            .collect();
        if broken_units.is_empty() {
            return;
        }
        let unit_by_index: FxHashMap<u32, EntityId> =
            units.iter().map(|u| (u.id.index(), u.id)).collect();
        for unit in units.iter_mut() {
            let parent_index = unit.id.index();
            for effect in &mut unit.effects {
                let Some(caster) = effect.caster else {
                    continue;
                };
                if !broken_units.contains(&caster) {
                    continue;
                }
                let Some(Inflictor::Ability(ability)) = effect.inflictor else {
                    continue;
                };
                if !dotaoss_core::passive_policy::is_breakable(ability)
                    || !self.has_active_aura_effect(
                        parent_index,
                        effect.id,
                        effect.key,
                        now_secs,
                        tables,
                    )
                {
                    continue;
                }
                if merges_across_casters(effect.id)
                    && let Some(unbroken) = self.find_unbroken_aura_source(
                        parent_index,
                        effect.id,
                        now_secs,
                        tables,
                        &unit_by_index,
                        &broken_units,
                    )
                {
                    effect.caster = Some(unbroken);
                    continue;
                }
                effect.stacks = Some(0);
            }
        }
    }

    fn mapped_effect(&self, m: &LiveModifier, tables: &StringTables) -> Option<EffectId> {
        self.cached_class(m.modifier_class)
            .and_then(|c| match c.shown {
                Shown::By(id) => Some(id),
                _ => c.effect,
            })
            .or_else(|| {
                m.name(tables)
                    .and_then(|name| catalogue().effect_by_key(name))
            })
    }

    fn has_active_aura_effect(
        &self,
        parent_index: u32,
        effect_id: EffectId,
        key: u32,
        now_secs: f32,
        tables: &StringTables,
    ) -> bool {
        let Some(slots) = self.by_parent.get(&parent_index) else {
            return false;
        };
        slots.iter().any(|&slot_idx| {
            let Some(m) = self.slots.get(slot_idx).and_then(Option::as_ref) else {
                return false;
            };
            m.aura
                && m.holds(now_secs)
                && (m.serial_num.unsigned_abs() == key
                    || self.mapped_effect(m, tables) == Some(effect_id))
        })
    }

    fn find_unbroken_aura_source(
        &self,
        parent_index: u32,
        effect_id: EffectId,
        now_secs: f32,
        tables: &StringTables,
        unit_by_index: &FxHashMap<u32, EntityId>,
        broken_units: &FxHashSet<EntityId>,
    ) -> Option<EntityId> {
        let slots = self.by_parent.get(&parent_index)?;
        slots.iter().find_map(|&slot_idx| {
            let m = self.slots.get(slot_idx).and_then(Option::as_ref)?;
            if !m.aura || !m.holds(now_secs) || self.mapped_effect(m, tables) != Some(effect_id) {
                return None;
            }
            let source_handle = Handle::from_raw(m.caster_handle.or(m.aura_owner_handle)?);
            if !source_handle.is_valid() {
                return None;
            }
            let entity_id = *unit_by_index.get(&source_handle.index())?;
            (!broken_units.contains(&entity_id)).then_some(entity_id)
        })
    }

    /// Updates projected `EffectId::MEAT_SHIELD` stacks with the caster's learned talents.
    pub(crate) fn enrich_meat_shield_stacks(
        &self,
        units: &mut [dotaoss_proto::UnitView],
        talents: &[dotaoss_proto::TalentView],
        now_secs: f32,
        tables: &StringTables,
        fallback_caster: impl Fn(u32) -> Option<CasterFacts>,
    ) {
        let has_meat_shield = units
            .iter()
            .any(|u| u.effects.iter().any(|e| e.id == EffectId::MEAT_SHIELD));
        if !has_meat_shield {
            return;
        }
        let mut updates = Vec::new();
        for (unit_pos, unit) in units.iter().enumerate() {
            for (eff_pos, effect) in unit.effects.iter().enumerate() {
                if effect.id != EffectId::MEAT_SHIELD {
                    continue;
                }
                let Some(m) = self.find_live_effect_modifier(
                    unit.id.index(),
                    effect.id,
                    effect.key,
                    now_secs,
                    tables,
                ) else {
                    continue;
                };
                let caster_raw = m.caster_handle.unwrap_or(m.parent_handle);
                let caster = resolve_unit_caster_facts(units, talents, caster_raw)
                    .or_else(|| fallback_caster(caster_raw));
                updates.push((
                    unit_pos,
                    eff_pos,
                    meat_shield_block(m.ability_level, caster),
                ));
            }
        }
        for (unit_pos, eff_pos, stacks) in updates {
            units[unit_pos].effects[eff_pos].stacks = stacks;
        }
    }

    fn find_live_effect_modifier(
        &self,
        parent_index: u32,
        effect_id: EffectId,
        key: u32,
        now_secs: f32,
        tables: &StringTables,
    ) -> Option<&LiveModifier> {
        let slots = self.by_parent.get(&parent_index)?;
        let by_key = slots.iter().find_map(|&slot_idx| {
            let m = self.slots.get(slot_idx).and_then(Option::as_ref)?;
            (m.holds(now_secs) && m.serial_num.unsigned_abs() == key).then_some(m)
        });
        by_key.or_else(|| {
            slots.iter().find_map(|&slot_idx| {
                let m = self.slots.get(slot_idx).and_then(Option::as_ref)?;
                (m.holds(now_secs) && self.mapped_effect(m, tables) == Some(effect_id)).then_some(m)
            })
        })
    }

    /// Refines thinker-backed ground zones with caster talents, upgrades, AoE items, and
    /// ability-disambiguated thinker specs (such as Slardar's Corrosive Haze puddles).
    pub(crate) fn enrich_ground_zones(
        &self,
        now_secs: f32,
        tables: &StringTables,
        resolve_inflictor: impl Fn(u32) -> Option<Inflictor>,
        caster_info: impl Fn(u32) -> Option<(CasterFacts, i32)>,
        team_of_handle: impl Fn(u32) -> Option<Team>,
        zones: &mut Vec<GroundZoneView>,
    ) {
        if zones.is_empty() {
            return;
        }
        let mut reordered = false;
        for zone in zones.iter_mut() {
            if zone.id >= 0x8000_0000 {
                continue;
            }
            let Some((m, mut spec_ability, mut zone_radius)) =
                self.find_zone_thinker(zone, now_secs, tables, &team_of_handle)
            else {
                continue;
            };
            let mut switched = false;
            if spec_ability == AbilityId::SLITHEREEN_CRUSH
                && m.ability_handle.and_then(&resolve_inflictor)
                    == Some(Inflictor::Ability(AbilityId::CORROSIVE_HAZE))
            {
                spec_ability = AbilityId::CORROSIVE_HAZE;
                zone_radius = ZoneRadius::ByLevel(
                    &dotaoss_core::heroes::slardar::data::SLARDAR_AMPLIFY_DAMAGE_V.puddle_radius,
                );
                zone.inflictor = Inflictor::Ability(spec_ability);
                switched = true;
                reordered = true;
            }
            let base_radius = zone_radius.resolve(m.ability_level);
            let current_radius = match zone.shape {
                ZoneShape::Circle { radius } => Some(radius),
                _ => None,
            };
            if switched || current_radius == Some(base_radius) {
                let caster = m
                    .caster_handle
                    .or(m.aura_owner_handle)
                    .and_then(&caster_info);
                let upgraded = zone_radius.resolve_with_caster(m.ability_level, caster);
                zone.shape = ZoneShape::Circle {
                    radius: upgraded.max(0),
                };
            }
        }
        if reordered {
            dotaoss_core::visibility::finalize_ground_zones(None, zones);
        }
    }

    fn find_zone_thinker(
        &self,
        zone: &GroundZoneView,
        now_secs: f32,
        tables: &StringTables,
        team_of_handle: &impl Fn(u32) -> Option<Team>,
    ) -> Option<(&LiveModifier, AbilityId, ZoneRadius)> {
        let slots = self.zone_by_serial.get(&zone.id)?;
        slots.iter().find_map(|&slot_idx| {
            let m = self.slots.get(slot_idx).and_then(Option::as_ref)?;
            if !m.holds(now_secs) {
                return None;
            }
            let (ability, radius) = self.cached_class(m.modifier_class).map_or_else(
                || m.name(tables).and_then(ground_zone_spec),
                |cached| cached.ground_zone,
            )?;
            if Inflictor::Ability(ability) != zone.inflictor {
                return None;
            }
            let team = m
                .caster_handle
                .and_then(team_of_handle)
                .or_else(|| m.aura_owner_handle.and_then(team_of_handle))
                .or_else(|| team_of_handle(m.parent_handle))
                .unwrap_or(Team::Neutral);
            (team == zone.team).then_some((m, ability, radius))
        })
    }

    /// Projects active Source 2 damage-absorption barrier modifiers onto `UnitView::barriers`
    /// (`Vec<BarrierView>`, capped at `MAX_BARRIERS_PER_UNIT`, matching `dotaoss_sim::game::ModifierTable::barriers`).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn project_barriers(
        &self,
        parent_index: u32,
        parent_handle: u32,
        unit_max_hp: i32,
        now_secs: f32,
        tables: &StringTables,
        resolve_inflictor: impl Fn(u32) -> Option<Inflictor>,
        facts_of: impl Fn(u32) -> Option<CasterFacts>,
    ) -> Vec<BarrierView> {
        let cat = catalogue();
        let mut mods: Vec<&LiveModifier> = self
            .for_entity(parent_index, parent_handle)
            .filter(|modifier| modifier.holds(now_secs))
            .collect();
        mods.sort_by_key(|modifier| (modifier.mod_index, modifier.serial_num));
        let mut out = Vec::new();
        for modifier in mods {
            if out.len() >= MAX_BARRIERS_PER_UNIT {
                break;
            }
            let Some(name) = self.modifier_name(modifier, tables) else {
                continue;
            };
            let effect = (self.cached_class(modifier.modifier_class))
                .map_or_else(|| cat.effect_by_key(name), |cached| cached.effect);
            let worn = Worn {
                modifier,
                inflictor: &|| modifier.ability_handle.and_then(&resolve_inflictor),
                caster: &|| modifier.caster_handle.and_then(&facts_of),
                max_hp: unit_max_hp,
            };
            if name == "modifier_item_safety_bubble" {
                if let Some(bubble) = worn.safety_bubble() {
                    out.push(bubble);
                }
            } else if let Some(effect) = effect {
                worn.barriers(effect, &mut out, MAX_BARRIERS_PER_UNIT);
            }
        }
        out
    }

    /// Recomputes `EffectView::effective_controls` with live caster facts, team allegiance, and
    /// modifier Scepter flags so upgrade-gated and dynamic-allegiance controls match simulation.
    pub(crate) fn refine_effective_controls(
        &self,
        units: &mut [dotaoss_proto::UnitView],
        talents: &[dotaoss_proto::TalentView],
        now_secs: f32,
        tables: &StringTables,
        fallback_caster: impl Fn(u32) -> Option<CasterFacts>,
    ) {
        let caster_table: FxHashMap<EntityId, (Team, Option<CasterFacts>)> = units
            .iter()
            .map(|u| {
                let facts = u.hero.map(|hero| {
                    let learned = u
                        .owner
                        .and_then(|slot| talents.iter().find(|t| t.slot == slot).map(|t| t.learned))
                        .unwrap_or_default();
                    CasterFacts {
                        hero,
                        talents: learned,
                        level: u.level,
                        scepter: u.upgrades.scepter,
                        shard: u.upgrades.shard,
                    }
                });
                (u.id, (u.team, facts))
            })
            .collect();

        for unit in units.iter_mut() {
            let unit_idx = unit.id.index();
            let unit_team = unit.team;
            let status_bits = unit.statuses.bits;
            populate_effective_controls_with_context(&mut unit.effects, status_bits, |effect| {
                let matched = self
                    .find_live_effect_modifier(unit_idx, effect.id, effect.key, now_secs, tables);
                let modifier_has_scepter = matched.is_some_and(|m| m.has_scepter);
                let (caster, same_team) =
                    match effect.caster.and_then(|id| caster_table.get(&id).copied()) {
                        Some((caster_team, facts)) => (facts, caster_team == unit_team),
                        None => (
                            matched
                                .and_then(|m| m.caster_handle)
                                .and_then(&fallback_caster),
                            false,
                        ),
                    };
                ControlContext {
                    caster,
                    modifier_has_scepter,
                    same_team,
                }
            });
        }
    }

    /// Whether the entity currently carries `modifier_monkey_king_fur_army_soldier_hidden`.
    pub(crate) fn has_mk_hidden_soldier(
        &self,
        parent_index: u32,
        parent_handle: u32,
        now_secs: f32,
        tables: &StringTables,
    ) -> bool {
        self.for_entity(parent_index, parent_handle).any(|m| {
            m.holds(now_secs)
                && if let Some(cached) = self.cached_class(m.modifier_class) {
                    cached.flag_tag == ModFlagTag::MkHiddenSoldier
                } else {
                    m.name(tables) == Some("modifier_monkey_king_fur_army_soldier_hidden")
                }
        })
    }
}

fn build_live_modifier(
    entry: &ModifierEntry<'_>,
    parent_handle: u32,
    parent_index: u32,
    mod_index: i32,
    serial_num: i32,
    same_instance: Option<LiveModifier>,
    never_hides: bool,
) -> LiveModifier {
    let creation_time = entry.creation_time.unwrap_or(0.0);
    let armor = entry.armor.map(believed);
    let peak_armor = match same_instance
        .filter(|prior| prior.creation_time.to_bits() == creation_time.to_bits())
    {
        Some(prior) => match (prior.peak_armor, armor) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        },
        None => armor,
    };
    let v_end = entry
        .v_end()
        .ok()
        .flatten()
        .and_then(|v| Some((f64::from(v.x?), f64::from(v.y?))))
        .filter(|&(x, y)| x.is_finite() && y.is_finite());
    LiveModifier {
        parent_index,
        parent_handle,
        mod_index,
        serial_num,
        modifier_class: entry.modifier_class,
        ability_level: believed(entry.ability_level.unwrap_or(0)),
        stack_count: believed(entry.stack_count.unwrap_or(0)),
        damage: entry.damage.map(believed),
        armor,
        peak_armor,
        bonus_health: entry.bonus_health.map(believed),
        move_slow: entry.move_slow,
        activity: entry.activity.map(believed),
        movement_speed: entry.movement_speed.map(believed),
        creation_time,
        duration: entry.duration.unwrap_or(-1.0),
        channel_time: entry.channel_time.unwrap_or(0.0),
        caster_handle: entry.caster,
        aura_owner_handle: entry.aura_owner,
        aura: entry.aura == Some(true),
        ability_handle: entry.ability,
        custom_entity_handle: entry.custom_entity,
        v_end,
        subtle: entry.subtle.unwrap_or(false),
        has_scepter: entry.has_scepter.unwrap_or(false),
        fade: entry.subtle.and(entry.fade_time).filter(|_| !never_hides),
        fade_time: entry.fade_time,
        effectiveness: entry.effectiveness.unwrap_or(100.0),
    }
}

#[inline]
fn zone_serial_id(serial_num: i32) -> u32 {
    u32::try_from(serial_num).unwrap_or(0).max(1)
}

fn is_duplicate_chronosphere_zone(
    existing: &[GroundZoneView],
    ability: AbilityId,
    tactical: bool,
    team: Team,
    center: dotaoss_proto::Vec2,
) -> bool {
    ability == AbilityId::CHRONOSPHERE
        && tactical
        && existing.iter().any(|zone| {
            let existing_radius = match zone.shape {
                ZoneShape::Circle { radius } => radius,
                ZoneShape::Ring { outer, .. } => outer,
                ZoneShape::Wall { half_width, .. } => half_width,
            };
            zone.inflictor == Inflictor::Ability(AbilityId::CHRONOSPHERE)
                && zone.team == team
                && center.within(zone.at, Fixed::from_int(existing_radius.max(500)))
        })
}

fn meat_shield_block(ability_level: i32, caster: Option<CasterFacts>) -> Option<u32> {
    let lv = &dotaoss_core::heroes::pudge::data::PUDGE_FLESH_HEAP_V.damage_block;
    let rank = usize::try_from(ability_level.max(1) - 1).unwrap_or(0);
    let thousandths = dotaoss_core::edda_value(lv.ranks(), rank, |r| {
        let val = match caster {
            Some(facts) => lv.held_at_hero_level(r, facts.level, |by| facts.holds(by)),
            None => lv.at(r),
        };
        i64::from(val.0)
    });
    u32::try_from(thousandths / 1_000).ok().filter(|&b| b > 0)
}

fn merges_across_casters(id: EffectId) -> bool {
    !matches!(
        dotaoss_core::effect_def(id).map(dotaoss_core::EffectDef::stack_policy),
        Some(
            dotaoss_core::StackPolicy::Multiple
                | dotaoss_core::StackPolicy::PerSource
                | dotaoss_core::StackPolicy::PerInflictor
        )
    )
}

fn resolve_unit_caster_facts(
    units: &[dotaoss_proto::UnitView],
    talents: &[dotaoss_proto::TalentView],
    raw: u32,
) -> Option<CasterFacts> {
    let handle = Handle::from_raw(raw);
    if !handle.is_valid() {
        return None;
    }
    let unit = units.iter().find(|u| u.id.index() == handle.index())?;
    let hero = unit.hero?;
    let learned = unit
        .owner
        .and_then(|slot| talents.iter().find(|t| t.slot == slot).map(|t| t.learned))
        .unwrap_or_default();
    Some(CasterFacts {
        hero,
        talents: learned,
        level: unit.level,
        scepter: unit.upgrades.scepter,
        shard: unit.upgrades.shard,
    })
}

/// Caster and allegiance context used when projecting `EffectView::effective_controls`.
#[derive(Clone, Copy, Default)]
struct ControlContext {
    caster: Option<CasterFacts>,
    modifier_has_scepter: bool,
    same_team: bool,
}

fn effect_uses_caster_allegiance(id: EffectId, def: Option<&dotaoss_core::EffectDef>) -> bool {
    def.is_some_and(|d| d.dynamic_allegiance)
        || matches!(
            id,
            EffectId::BANE_NIGHTMARE
                | EffectId::BANE_NIGHTMARE_INVULN
                | EffectId::SHADOW_DEMON_DISRUPTION
                | EffectId::SHADOW_DEMON_DISSEMINATE
                | EffectId::ASTRAL_IMPRISONMENT_PRISON
                | EffectId::X_MARKS_THE_SPOT
                | EffectId::TINY_TOSS
        )
}

fn effect_is_hostile(id: EffectId, def: Option<&dotaoss_core::EffectDef>, same_team: bool) -> bool {
    if effect_uses_caster_allegiance(id, def) {
        !same_team
    } else {
        def.is_some_and(|d| d.harmful)
    }
}

/// Populates [`EffectView::effective_controls`] for every projected effect on a unit, bounded
/// strictly by the unit's live post-immunity `StatusFlags::CONTROLS` bits (`dotaoss_proto::contract`).
pub(crate) fn populate_effective_controls(effects: &mut [EffectView], unit_status_bits: u32) {
    populate_effective_controls_with_context(effects, unit_status_bits, |_| {
        ControlContext::default()
    });
}

fn populate_effective_controls_with_context(
    effects: &mut [EffectView],
    unit_status_bits: u32,
    context_of: impl Fn(&EffectView) -> ControlContext,
) {
    let active_controls = unit_status_bits & StatusFlags::CONTROLS;
    if active_controls == 0 {
        for effect in effects {
            effect.effective_controls = 0;
        }
        return;
    }
    let debuff_immune = unit_status_bits & StatusFlags::DEBUFF_IMMUNE != 0;
    for effect in effects {
        let ctx = context_of(effect);
        let intrinsic = effect_intrinsic_controls(effect.id, debuff_immune, ctx);
        if intrinsic == 0 {
            effect.effective_controls = 0;
            continue;
        }
        let def = dotaoss_core::effect_def(effect.id);
        let held_off = def.is_some_and(|d| d.immunity == dotaoss_core::ImmunityPolicy::HeldOff)
            || (effect_is_hostile(effect.id, def, ctx.same_team)
                && !effect_pierces_debuff_immunity(effect.id, effect.inflictor, ctx));
        effect.effective_controls = if debuff_immune && held_off {
            0
        } else {
            intrinsic & active_controls
        };
    }
}

fn effect_pierces_debuff_immunity(
    id: EffectId,
    inflictor: Option<Inflictor>,
    ctx: ControlContext,
) -> bool {
    match dotaoss_core::effect_def(id).map(|def| def.immunity) {
        Some(dotaoss_core::ImmunityPolicy::Pierces) => return true,
        Some(
            dotaoss_core::ImmunityPolicy::HeldOff | dotaoss_core::ImmunityPolicy::StatesHeldOff,
        ) => return false,
        Some(dotaoss_core::ImmunityPolicy::AsInflictor) | None => {}
    }
    if id == EffectId::ENSNARE {
        return ctx.modifier_has_scepter
            || ctx.caster.is_some_and(|caster| {
                dotaoss_core::heroes::naga_siren::data::NAGA_SIREN_ENSNARE_V
                    .can_target_magic_immune
                    .held(0, |by| caster.holds(by))
                    .0
                    > 0
            });
    }
    if let Some(Inflictor::Ability(ab)) = inflictor
        && dotaoss_core::ability_def(ab).is_some_and(|d| d.pierces != dotaoss_core::Pierces::No)
    {
        return true;
    }
    if let Some(Inflictor::Item(item)) = inflictor
        && item_pierces_debuff_immunity(item, id)
    {
        return true;
    }
    is_always_piercing_effect(id)
}

fn item_pierces_debuff_immunity(item: dotaoss_proto::ItemId, id: EffectId) -> bool {
    dotaoss_core::item_def(item).is_some_and(|d| {
        d.modifiers
            .iter()
            .any(|m| m.effect == id && m.pierces_immunity)
            || d.on_attack.is_some_and(|l| l.pierces_immunity)
            || matches!(
                d.effect,
                dotaoss_core::UseSpec::TargetEffect(dotaoss_core::TargetEffectSpec {
                    pierces_immunity: true,
                    ..
                }) | dotaoss_core::UseSpec::AreaEffect(dotaoss_core::AreaEffectSpec {
                    pierces_immunity: true,
                    ..
                })
            )
            || d.carried
                .strikes
                .iter()
                .any(|s| matches!(s, dotaoss_core::Strike::Bash { .. }))
    })
}

fn is_always_piercing_effect(id: EffectId) -> bool {
    matches!(
        id,
        EffectId::DOOM
            | EffectId::DUEL
            | EffectId::BERSERKERS_CALL
            | EffectId::HUSKAR_LIFE_BREAK_TAUNT
            | EffectId::NYX_VENDETTA_BREAK
            | EffectId::VIPER_STRIKE_SLOW
            | EffectId::WINTERS_CURSE_AURA
            | EffectId::CHRONOSPHERE_FREEZE
            | EffectId::ENIGMA_BLACK_HOLE
            | EffectId::BANE_FIENDS_GRIP
            | EffectId::DISMEMBERED
            | EffectId::FLAMING_LASSO
            | EffectId::MAGNATAUR_RP_STUN
            | EffectId::PULVERIZE_TARGET
            | EffectId::ABYSSAL_BLADE_STUN
            | EffectId::HOOKSHOT
            | EffectId::SOULBIND
            | EffectId::OVERGROWTH
            | EffectId::TUSK_WALRUS_PUNCH_AIR
            | EffectId::TUSK_WALRUS_KICK_AIR
            | EffectId::GREATER_BASH_KNOCKBACK
            | EffectId::TIME_LOCK_FREEZE
            | EffectId::STONE_GAZE_STONE
            | EffectId::SHADOW_DEMON_PURGE_SLOW
    )
}

fn effect_intrinsic_controls(id: EffectId, debuff_immune: bool, ctx: ControlContext) -> u32 {
    use StatusFlags as F;
    use dotaoss_core::ModFlags;
    const HEX_BITS: u32 = F::HEXED | F::SILENCED | F::DISARMED | F::MUTED;
    const FEAR_BITS: u32 = F::FEARED | F::SILENCED | F::DISARMED | F::MUTED;

    let mut bits = 0u32;
    let projected = dotaoss_core::projected_order_controls(id);
    if projected.has(ModFlags::STUNNED) {
        bits |= F::STUNNED;
    }
    if projected.has(ModFlags::FEARED) {
        bits |= FEAR_BITS;
    }
    if projected.has(ModFlags::SILENCED) {
        bits |= F::SILENCED;
    }
    if projected.has(ModFlags::ROOTED) {
        bits |= F::ROOTED;
    }
    if projected.has(ModFlags::DISARMED) {
        bits |= F::DISARMED;
    }
    if projected.has(ModFlags::MUTED) {
        bits |= F::MUTED;
    }
    if projected.has(ModFlags::HEXED) {
        bits |= HEX_BITS;
    }
    if projected.has(ModFlags::BROKEN) {
        bits |= F::BROKEN;
    }
    if projected.has(ModFlags::TAUNTED) {
        bits |= F::TAUNTED;
    }
    if projected.has(ModFlags::LEASHED) {
        bits |= F::LEASHED;
    }
    if dotaoss_core::control::is_taunt_effect(id) {
        bits |= F::TAUNTED;
    }
    if dotaoss_core::control::is_grip_effect(id) {
        bits |= F::STUNNED;
    }
    if dotaoss_core::control::proves_leash(id, debuff_immune) {
        bits |= F::LEASHED;
    }

    bits |= match id {
        EffectId::STUNNED
        | EffectId::BASHED
        | EffectId::NECROPHOS_REAPERS_SCYTHE
        | EffectId::BANE_FIENDS_GRIP
        | EffectId::BANE_NIGHTMARE
        | EffectId::DISMEMBERED
        | EffectId::ABYSSAL_BLADE_STUN
        | EffectId::SHACKLESHOT
        | EffectId::SHADOW_SHAMAN_SHACKLES
        | EffectId::DREAM_COIL_BREAK_STUN
        | EffectId::VOODOO_SWITCHEROO
        | EffectId::ICE_PATH_STUN
        | EffectId::TORRENT_STUN
        | EffectId::BOUNDLESS_STRIKE_STUN
        | EffectId::BURROWSTRIKE_STUN
        | EffectId::COLD_EMBRACE
        | EffectId::COLD_FEET_FREEZE
        | EffectId::ECHO_STOMP_SLEEP
        | EffectId::ELECTRIC_VORTEX_PULL
        | EffectId::FLAMING_LASSO
        | EffectId::GYROSHELL_STUNNED
        | EffectId::MAGNATAUR_HORN_TOSS
        | EffectId::MAGNATAUR_RP_STUN
        | EffectId::MAGNATAUR_SKEWER_IMPACT
        | EffectId::MARS_SPEAR_IMPALE
        | EffectId::MARS_SPEAR_STUN
        | EffectId::MEEPO_PETRIFY
        | EffectId::DOPPELGANGER_PHASE
        | EffectId::TIME_WALK
        | EffectId::NYX_IMPALE
        | EffectId::PULVERIZE_TARGET
        | EffectId::SHADOW_DEMON_DISRUPTION
        | EffectId::SNAPFIRE_GOBBLE_UP_UNIT
        | EffectId::SOLAR_GUARDIAN_STUN
        | EffectId::SONG_OF_THE_SIREN
        | EffectId::STARBREAKER_SMASH_STUN
        | EffectId::STONE_GAZE_STONE
        | EffectId::TIME_LOCK_FREEZE
        | EffectId::TINY_AVALANCHE_STUN
        | EffectId::TINY_TOSS
        | EffectId::TREE_DANCE_UNPERCHED_STUN
        | EffectId::TUSK_WALRUS_KICK_AIR
        | EffectId::TUSK_WALRUS_PUNCH_AIR
        | EffectId::DARK_SEER_NORMAL_PUNCH_STUN
        | EffectId::DARK_SEER_VACUUM
        | EffectId::GREATER_BASH_KNOCKBACK
        | EffectId::POWER_COG_PUSH
        | EffectId::WINTERS_CURSE_AURA
        | EffectId::MIRROR_IMAGE_INVULN
        | EffectId::PHANTASM_INVULN
        | EffectId::NOTHL_PROJECTION_BODY => F::STUNNED,
        EffectId::CHRONOSPHERE_FREEZE => F::STUNNED | F::LEASHED,
        EffectId::ENIGMA_BLACK_HOLE => F::STUNNED | F::SILENCED | F::LEASHED,
        EffectId::LICH_SINISTER_GAZE => F::STUNNED | FEAR_BITS,
        EffectId::HOOK_FOLLOWTHROUGH => F::STUNNED | F::ROOTED | F::DISARMED | F::MUTED,
        EffectId::HOOKSHOT => F::STUNNED | F::SILENCED | F::DISARMED,
        EffectId::RINGMASTER_ESCAPE_ACT => F::SILENCED | F::DISARMED | F::MUTED,
        EffectId::FLING_CARRIED | EffectId::FLING_CARRIER => F::STUNNED | F::DISARMED,
        EffectId::TELEKINESIS => F::STUNNED | F::ROOTED | F::DISARMED,
        EffectId::VISAGE_STONE_FORM | EffectId::FAMILIAR_STONE_FORM => F::STUNNED | F::DISARMED,
        EffectId::ASTRAL_IMPRISONMENT_PRISON => F::STUNNED | F::MUTED,
        EffectId::CYCLONE | EffectId::WIND_WAKER | EffectId::STORM_CYCLONE => {
            F::STUNNED | F::SILENCED | F::DISARMED | F::MUTED
        }
        EffectId::DOOM => F::SILENCED,
        EffectId::DUEL => F::TAUNTED | F::SILENCED | F::MUTED | F::LEASHED,
        EffectId::RINGMASTER_WHEEL_MESMERIZE => F::TAUNTED | F::SILENCED | F::DISARMED | F::MUTED,
        EffectId::SILENCED
        | EffectId::AETHER_REMNANT_PULL
        | EffectId::ANCIENT_SEAL
        | EffectId::BLOODTHORN_DEBUFF
        | EffectId::ORCHID_MALEVOLENCE_DEBUFF
        | EffectId::CRIPPLING_FEAR
        | EffectId::DEATH_PROPHET_SILENCE
        | EffectId::GUST_SILENCE
        | EffectId::FEL_BEAST_HAUNT
        | EffectId::GEOMAGNETIC_GRIP_SILENCE
        | EffectId::GLOBAL_SILENCE
        | EffectId::LAST_WORD_SILENCE
        | EffectId::MARCI_UNLEASH_PULSE_SILENCE
        | EffectId::MASK_OF_MADNESS_BERSERK
        | EffectId::PHANTOMS_EMBRACE_DEBUFF
        | EffectId::RESONANT_PULSE_SILENCE
        | EffectId::RIKI_SMOKE_SCREEN
        | EffectId::TALON_TOSS_SILENCE
        | EffectId::THE_CALLING_SILENCE => F::SILENCED,
        EffectId::ROOTED
        | EffectId::BRAMBLE_MAZE_ROOT
        | EffectId::EARTHBIND
        | EffectId::ROD_OF_ATOS_DEBUFF
        | EffectId::GUNGIR_DEBUFF
        | EffectId::PIT_OF_MALICE_ROOT
        | EffectId::ORACLE_FORTUNES_END
        | EffectId::BERSERKERS_RAGE_ENSNARE
        | EffectId::DISSIMILATE_ROOT
        | EffectId::LITTLE_FRIENDS_ROOT
        | EffectId::RAPTOR_ROOT
        | EffectId::WRATH_OF_NATURE_ENTANGLE
        | EffectId::LONE_DRUID_ENTANGLED
        | EffectId::ENSNARE => F::ROOTED,
        EffectId::FROSTBITE
        | EffectId::OVERGROWTH
        | EffectId::LEECH_SEED
        | EffectId::NYX_BURROW
        | EffectId::HOODWINK_SHARPSHOOTER_WINDUP
        | EffectId::BLAST_OFF_LEAP
        | EffectId::ROLLING_BOULDER_CASTER => F::ROOTED | F::DISARMED,
        EffectId::WUKONGS_COMMAND_SOLDIER | EffectId::TRANSFIGURATION_HIDDEN => {
            F::ROOTED | F::DISARMED | F::SILENCED | F::MUTED
        }
        EffectId::STARBREAKER_CASTER | EffectId::CRYSTAL_CLONE_STATUE => F::DISARMED | F::SILENCED,
        EffectId::DISARMED
        | EffectId::FOUNTAIN_INVULNERABLE
        | EffectId::TREE_DANCE_PERCH
        | EffectId::HEAVENS_HALBERD_DEBUFF
        | EffectId::SKYPIERCER_DEBUFF
        | EffectId::DEAFENING_BLAST_DISARM
        | EffectId::REACTIVE_TAZER_DISARMED
        | EffectId::CHAKRAM_DISARM
        | EffectId::LUCKY_SHOT
        | EffectId::LESHRAC_NIHILISM_DEBUFF
        | EffectId::BRISTLEBACK_ACTIVE
        | EffectId::FLAMING_LASSO_SELF
        | EffectId::HARPY_TAKE_OFF
        | EffectId::JETPACK
        | EffectId::HOOF_STOMP_WINDUP
        | EffectId::LARGO_AMPHIBIAN_RHAPSODY
        | EffectId::MARS_BULWARK_ACTIVE
        | EffectId::ONSLAUGHT_RUSH
        | EffectId::ONSLAUGHT_WINDUP
        | EffectId::PULVERIZE_SELF
        | EffectId::SHODO_SAI_PARRY
        | EffectId::SUN_RAY
        | EffectId::TIMBER_CHAIN
        | EffectId::GHOST_FORM
        | EffectId::NECROPHOS_GHOST_SHROUD
        | EffectId::PUGNA_DECREPIFY
        | EffectId::PUGNA_DECREPIFY_ALLY
        | EffectId::TRAMPLE
        | EffectId::MULTISHOT_CHANNEL
        | EffectId::SLEIGHT_OF_FIST_CASTER
        | EffectId::RINGMASTER_UNICYCLE
        | EffectId::ARMAGEDDON_CHARGE => F::DISARMED,
        EffectId::MUTED => F::MUTED,
        EffectId::LION_VOODOO
        | EffectId::SHADOW_SHAMAN_VOODOO
        | EffectId::FOWL_PLAY_CHICKEN
        | EffectId::POISON_TOUCH_HEX => HEX_BITS,
        EffectId::BROKEN
        | EffectId::HOODWINK_SHARPSHOOTER_DEBUFF
        | EffectId::NYX_VENDETTA_BREAK
        | EffectId::UPROAR_BREAK
        | EffectId::VIPER_NETHERTOXIN
        | EffectId::VIPER_STRIKE_SLOW => F::BROKEN,
        EffectId::FEARED
        | EffectId::DARK_WILLOW_FEAR
        | EffectId::DEAD_SHOT_FEAR
        | EffectId::HAUNT_FEAR
        | EffectId::LONE_DRUID_SAVAGE_ROAR_FEAR
        | EffectId::RINGMASTER_WHIP_FEAR
        | EffectId::TERROR_WAVE_FEAR => FEAR_BITS,
        EffectId::DREAM_COIL
        | EffectId::POUNCE_LEASH
        | EffectId::TIDEHUNTER_DEAD_IN_THE_WATER
        | EffectId::SOULBIND => F::LEASHED,
        _ => 0,
    };

    if let Some(key) = dotaoss_core::effect_def(id).map(|def| def.key) {
        bits |= match key {
            "modifier_kez_raptor_dance" => F::SILENCED | F::DISARMED | F::MUTED,
            "modifier_roshan_revengeroar" => FEAR_BITS,
            "modifier_roshan_revengeroar_disarm" => F::DISARMED,
            "modifier_spawnlord_master_freeze_root" => F::ROOTED | F::DISARMED,
            "modifier_ember_spirit_searing_chains" => F::ROOTED,
            "modifier_hoodwink_bushwhack_trap"
            | "modifier_viper_nose_dive"
            | "modifier_roshan_grab"
            | "modifier_roshan_grab_thrown"
            | "modifier_knockback"
            | "modifier_pudge_swallow_hide"
            | "modifier_earth_spirit_petrify"
            | "modifier_earth_spirit_petrify_enemy" => F::STUNNED,
            "modifier_hexxed" => HEX_BITS,
            "modifier_disruptor_static_storm" => F::SILENCED,
            "modifier_oracle_fates_edict"
            | "modifier_juggernaut_blade_fury"
            | "modifier_pangolier_gyroshell"
            | "modifier_snapfire_mortimer_kisses" => F::DISARMED,
            "modifier_void_spirit_dissimilate_phase" => {
                F::ROOTED | F::SILENCED | F::DISARMED | F::MUTED
            }
            "modifier_kunkka_tidal_wave_knockback"
            | "modifier_pangolier_shield_crash_jump"
            | "modifier_pangolier_rollup" => F::STUNNED | F::DISARMED,
            "modifier_juggernaut_omnislash" => F::STUNNED | F::ROOTED | F::DISARMED,
            "modifier_tusk_snowball_movement" => F::STUNNED | F::ROOTED | F::DISARMED | F::MUTED,
            "modifier_invoker_tornado" => F::STUNNED | F::SILENCED | F::DISARMED | F::MUTED,
            "modifier_life_stealer_infest" | "modifier_phoenix_supernova_hiding" => {
                F::STUNNED | F::ROOTED | F::SILENCED | F::DISARMED | F::MUTED
            }
            "modifier_keeper_of_the_light_will_o_wisp" => {
                F::STUNNED | F::ROOTED | F::DISARMED | F::SILENCED | F::MUTED
            }
            _ => 0,
        };
        if bits == 0 {
            if key.ends_with("_stun")
                || key.ends_with("_stunned")
                || key.ends_with("_bashed")
                || key.ends_with("_sleep")
                || key == "modifier_lion_impale"
                || key == "modifier_tidehunter_ravage"
            {
                bits |= F::STUNNED;
            }
            if key.ends_with("_silence") || key.ends_with("_silenced") {
                bits |= F::SILENCED;
            }
            if key.ends_with("_root")
                || key.ends_with("_rooted")
                || key.ends_with("_ensnare")
                || key.ends_with("_entangle")
            {
                bits |= F::ROOTED;
            }
            if key.ends_with("_disarm") || key.ends_with("_disarmed") {
                bits |= F::DISARMED;
            }
            if key.ends_with("_mute") || key.ends_with("_muted") {
                bits |= F::MUTED;
            }
            if key.ends_with("_hex")
                || key.ends_with("_voodoo")
                || key.ends_with("_sheepstick_debuff")
            {
                bits |= HEX_BITS;
            }
            if key.ends_with("_break") || key.ends_with("_broken") {
                bits |= F::BROKEN;
            }
            if key.ends_with("_fear") || key.ends_with("_feared") {
                bits |= FEAR_BITS;
            }
            if key.ends_with("_taunt") || key.ends_with("_taunted") {
                bits |= F::TAUNTED;
            }
            if key.ends_with("_leash") || key.ends_with("_leashed") {
                bits |= F::LEASHED;
            }
            if key.ends_with("_cyclone") {
                bits |= F::STUNNED | F::SILENCED | F::DISARMED | F::MUTED;
            }
        }
    }
    apply_conditional_controls(id, bits, ctx)
}

#[inline]
fn set_control_flag(bits: &mut u32, flag: u32, enabled: bool) {
    if enabled {
        *bits |= flag;
    } else {
        *bits &= !flag;
    }
}

/// Applies caster-upgrade, talent, and allegiance rules to `EffectView::effective_controls` so
/// speculative bits from `projected_order_controls` are granted only when earned.
fn apply_conditional_controls(id: EffectId, mut bits: u32, ctx: ControlContext) -> u32 {
    use StatusFlags as F;
    let has_scepter = ctx.modifier_has_scepter || ctx.caster.is_some_and(|caster| caster.scepter);
    let caster_holds = |lv: &dotaoss_core::Lv| {
        ctx.caster
            .is_some_and(|c| lv.held(0, |by| c.holds(by)).0 > 0)
    };
    match id {
        EffectId::SHADOW_SHAMAN_VOODOO => {
            let breaks = ctx.caster.is_some_and(|c| {
                dotaoss_core::has_talent_key_of(
                    c.hero,
                    c.talents,
                    "special_bonus_unique_shadow_shaman_7",
                )
            });
            set_control_flag(&mut bits, F::BROKEN, breaks);
        }
        EffectId::STATIC_STORM => set_control_flag(&mut bits, F::MUTED, has_scepter),
        EffectId::DOOM => {
            let data = &dotaoss_core::heroes::doom_bringer::data::DOOM_BRINGER_DOOM_V;
            bits |= F::SILENCED;
            set_control_flag(&mut bits, F::MUTED, caster_holds(&data.does_mute));
            set_control_flag(
                &mut bits,
                F::BROKEN,
                has_scepter || caster_holds(&data.does_break),
            );
        }
        EffectId::SHADOW_DEMON_PURGE_SLOW => set_control_flag(&mut bits, F::BROKEN, has_scepter),
        EffectId::ENSNARE => {
            let data = &dotaoss_core::heroes::naga_siren::data::NAGA_SIREN_ENSNARE_V;
            set_control_flag(
                &mut bits,
                F::BROKEN,
                has_scepter || caster_holds(&data.does_break),
            );
        }
        EffectId::COLD_FEET => {
            let data =
                &dotaoss_core::heroes::ancient_apparition::data::ANCIENT_APPARITION_COLD_FEET_V;
            set_control_flag(&mut bits, F::LEASHED, caster_holds(&data.leash));
        }
        EffectId::LONE_DRUID_SAVAGE_ROAR_FEAR if ctx.same_team => return 0,
        _ => {}
    }
    bits & F::CONTROLS
}

/// Summary flags derived from a unit's active modifiers.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct UnitModifierFlags {
    pub is_illusion: bool,
    pub bauble_rank: u8,
    pub is_clone_modifier: bool,
    pub truesight_immune: bool,
    pub largo_rhapsody: bool,
    pub flying_vision: bool,
    pub ravens_veil_blind: bool,
    pub nightmare_blind: bool,
    pub reflection_illusion: bool,
    pub edda_ability_handle: Option<u32>,
    pub reincarnating: bool,
    pub upgrades: HeroUpgrades,
    pub scepter_active: bool,
    pub song_sleep: bool,
    pub has_slow: bool,
    pub haste_rune: bool,
    pub phase_active: bool,
    pub windwalk_active: bool,
    pub smoked: bool,
    pub mom_berserk: bool,
    pub overpower: bool,
    pub focus_fire: bool,
    pub ursa_enrage: bool,
    pub sb_bulldoze: bool,
    pub windrun: bool,
    pub pa_blur: bool,
    pub pa_blur_active: bool,
    pub pa_blur_level: u8,
    pub passives_disabled: bool,
    /// Active banish / phase / dash ability that sets Source 2 `EF_NODRAW` on a visible hero
    /// (Waveform, Disruption, Dissimilate, Astral Imprisonment, Phase Shift, Sleight of Fist, etc.).
    pub banish_nodraw_exempt: bool,
    /// Active ethereal modifier (`Ghost Form`, `Decrepify`, `Ghost Shroud`, `Pierce the Veil`, etc.).
    pub is_ethereal: bool,
    /// Pre-allocated dormant Monkey King Wukong's Command soldier (`modifier_monkey_king_fur_army_soldier_hidden`).
    pub mk_hidden_soldier: bool,
    /// Troll Warlord fights in melee. His illusions' stance ability does not tell it.
    pub troll_melee: bool,
    /// Vengeful Spirit Scepter illusion (`modifier_vengefulspirit_hybrid_special`), which may cast.
    pub is_vengeance_illusion: bool,
    /// It channels a warp through a Twin Gate.
    pub warps_through_gate: bool,
    /// Source 2 ability handle carried by `modifier_kill` on a timed summon or ward.
    pub summon_ability_handle: Option<u32>,
    /// Active Force Staff / Hurricane Pike / Force Boots horizontal push modifier.
    pub forced_pushed: bool,
    /// Optional Source 2 item/ability handle behind the active push modifier.
    pub forced_push_ability: Option<u32>,
    /// Active forced-airborne movement `(ability, creation_time, duration)` from a Source 2 modifier.
    pub forced_airborne: Option<(AbilityId, f32, f32)>,
    /// What moves this unit along: `(ability or item handle, creation_time, duration)`.
    pub shoved: Option<(u32, f32, f32)>,
    /// Source 2 handle of the caster dragging this unit via `modifier_pudge_meat_hook`.
    pub meat_hook_caster: Option<u32>,
}

/// Maps well-known Source 2 ground-zone thinker modifiers to `(AbilityId, ZoneRadius)`.
fn ground_zone_spec(name: &str) -> Option<(AbilityId, ZoneRadius)> {
    use AbilityId as A;
    use ZoneRadius::{ByLevel, Fixed};
    use dotaoss_core::heroes as h;
    Some(match name {
        "modifier_faceless_void_chronosphere"
        | "modifier_faceless_void_chronosphere_freeze"
        | "modifier_faceless_void_chronosphere_selfbuff" => (
            A::CHRONOSPHERE,
            ByLevel(&h::faceless_void::data::FACELESS_VOID_CHRONOSPHERE_V.radius),
        ),
        "modifier_enigma_black_hole_thinker" => (
            A::BLACK_HOLE,
            ByLevel(&h::enigma::data::ENIGMA_BLACK_HOLE_V.radius),
        ),
        "modifier_enigma_midnight_pulse_thinker" => (
            A::MIDNIGHT_PULSE,
            ByLevel(&h::enigma::data::ENIGMA_MIDNIGHT_PULSE_V.radius),
        ),
        "modifier_warlock_upheaval" => (
            A::UPHEAVAL,
            ByLevel(&h::warlock::data::WARLOCK_UPHEAVAL_V.aoe),
        ),
        "modifier_warlock_rain_of_chaos_thinker" => (
            A::CHAOTIC_OFFERING,
            ByLevel(&h::warlock::data::WARLOCK_RAIN_OF_CHAOS_V.aoe),
        ),
        "modifier_sandking_sand_storm" | "modifier_sandking_sand_storm_slow_aura_thinker" => (
            A::SAND_STORM,
            ByLevel(&h::sand_king::data::SANDKING_SAND_STORM_V.sand_storm_radius),
        ),
        "modifier_sniper_shrapnel_thinker" => (
            A::SHRAPNEL,
            ByLevel(&h::sniper::data::SNIPER_SHRAPNEL_V.radius),
        ),
        "modifier_mars_arena_of_blood"
        | "modifier_mars_arena_of_blood_animation_aura"
        | "modifier_mars_arena_of_blood_thinker" => (
            A::ARENA_OF_BLOOD,
            ByLevel(&h::mars::data::MARS_ARENA_OF_BLOOD_V.radius),
        ),
        "modifier_mars_spear_shard_fire_trail" => (
            A::MARS_SPEAR,
            ZoneRadius::ShardByLevel(&h::mars::data::MARS_SPEAR_V.shard_trail_radius),
        ),
        "modifier_luna_eclipse" => (A::ECLIPSE, ByLevel(&h::luna::data::LUNA_ECLIPSE_V.radius)),
        "modifier_disruptor_static_storm_thinker" => (
            A::STATIC_STORM,
            ByLevel(&h::disruptor::data::DISRUPTOR_STATIC_STORM_V.radius),
        ),
        "modifier_riki_smoke_screen_thinker" => (
            A::SMOKE_SCREEN,
            ByLevel(&h::riki::data::RIKI_SMOKE_SCREEN_V.radius),
        ),
        "modifier_abyssal_underlord_pit_of_malice_thinker" => (
            A::PIT_OF_MALICE,
            ByLevel(&h::abyssal_underlord::data::ABYSSAL_UNDERLORD_PIT_OF_MALICE_V.radius),
        ),
        "modifier_abyssal_underlord_firestorm_thinker" => (
            A::FIRESTORM,
            ByLevel(&h::abyssal_underlord::data::ABYSSAL_UNDERLORD_FIRESTORM_V.radius),
        ),
        "modifier_alchemist_acid_spray_thinker" => (
            A::ACID_SPRAY,
            ByLevel(&h::alchemist::data::ALCHEMIST_ACID_SPRAY_V.radius),
        ),
        "modifier_ancient_apparition_ice_vortex_thinker" => (
            A::ICE_VORTEX,
            ByLevel(&h::ancient_apparition::data::ANCIENT_APPARITION_ICE_VORTEX_V.radius),
        ),
        "modifier_kunkka_torrent_thinker" => (
            A::TORRENT,
            ByLevel(&h::kunkka::data::KUNKKA_TORRENT_V.radius),
        ),
        "modifier_ringmaster_spotlight_thinker" => (
            A::SPOTLIGHT,
            ByLevel(&h::ringmaster::data::RINGMASTER_SPOTLIGHT_V.radius),
        ),
        "modifier_ringmaster_whoopee_cushion_thinker" => (
            A::WHOOPEE_CUSHION,
            ByLevel(&h::ringmaster::data::RINGMASTER_WHOOPEE_CUSHION_V.fart_cloud_radius),
        ),
        "modifier_skywrath_mage_mystic_flare" => (
            A::MYSTIC_FLARE,
            ByLevel(&h::skywrath_mage::data::SKYWRATH_MAGE_MYSTIC_FLARE_V.radius),
        ),
        "modifier_viper_nethertoxin_thinker" => (
            A::NETHERTOXIN,
            ByLevel(&h::viper::data::VIPER_NETHERTOXIN_V.radius),
        ),
        "modifier_bloodseeker_bloodbath_thinker" => (
            A::BLOOD_RITE,
            ByLevel(&h::bloodseeker::data::BLOODSEEKER_BLOOD_BATH_V.radius),
        ),
        "modifier_dragon_knight_fireball" => (
            A::FIREBALL,
            ByLevel(&h::dragon_knight::data::DRAGON_KNIGHT_FIREBALL_V.radius),
        ),
        "modifier_snapfire_ground_magma_thinker" => (
            A::MORTIMER_KISSES,
            ByLevel(&h::snapfire::data::SNAPFIRE_MORTIMER_KISSES_V.impact_radius),
        ),
        "modifier_crystal_maiden_freezing_field" => (
            A::FREEZING_FIELD,
            ByLevel(&h::crystal_maiden::data::CRYSTAL_MAIDEN_FREEZING_FIELD_V.radius),
        ),
        "modifier_pudge_rot" => (A::ROT, ByLevel(&h::pudge::data::PUDGE_ROT_V.rot_radius)),
        "modifier_largo_frogstomp_treeshake" | "modifier_largo_frogstomp_thinker" => (
            A::FROGSTOMP,
            ByLevel(&h::largo::data::LARGO_FROGSTOMP_V.radius),
        ),
        "modifier_tinker_march_thinker" => (
            A::MARCH_OF_THE_MACHINES,
            ByLevel(&h::tinker::data::TINKER_MARCH_OF_THE_MACHINES_V.radius),
        ),
        "modifier_dark_willow_bramble_maze_thinker" => (
            A::BRAMBLE_MAZE,
            ByLevel(&h::dark_willow::data::DARK_WILLOW_BRAMBLE_MAZE_V.latch_range),
        ),
        "modifier_dark_willow_bramble_maze_creation_thinker" => (A::BRAMBLE_MAZE, Fixed(500)),
        "modifier_rattletrap_rocket_flare" | "modifier_clockwerk_rocket_flare_thinker" => (
            A::ROCKET_FLARE,
            ByLevel(&h::rattletrap::data::RATTLETRAP_ROCKET_FLARE_V.radius),
        ),
        "modifier_rattletrap_cog_thinker" | "modifier_rattletrap_cog_thinker_self_bonuses" => (
            A::POWER_COGS,
            ByLevel(&h::rattletrap::data::RATTLETRAP_POWER_COGS_V.cogs_radius),
        ),
        "modifier_slardar_puddle_thinker" => (
            A::SLITHEREEN_CRUSH,
            ByLevel(&h::slardar::data::SLARDAR_SLITHEREEN_CRUSH_V.puddle_radius),
        ),
        "modifier_void_spirit_aether_remnant_watch_thinker" => (
            A::AETHER_REMNANT,
            ByLevel(&h::void_spirit::data::VOID_SPIRIT_AETHER_REMNANT_V.remnant_watch_radius),
        ),
        "modifier_zuus_lightningbolt_vision_thinker" => (
            A::LIGHTNING_BOLT,
            ByLevel(&h::zeus::data::ZUUS_LIGHTNING_BOLT_V.true_sight_radius),
        ),
        "modifier_zuus_thundergodswrath_vision_thinker" => (
            A::THUNDERGODS_WRATH,
            ByLevel(&h::zeus::data::ZUUS_THUNDERGODS_WRATH_V.sight_radius_day),
        ),
        "modifier_arc_warden_spark_wraith_thinker" => (
            A::SPARK_WRAITH,
            ByLevel(&h::arc_warden::data::ARC_WARDEN_SPARK_WRAITH_V.radius),
        ),
        "modifier_arc_warden_magnetic_field_thinker_attack_speed"
        | "modifier_arc_warden_magnetic_field_thinker_evasion" => (
            A::MAGNETIC_FIELD,
            ByLevel(&h::arc_warden::data::ARC_WARDEN_MAGNETIC_FIELD_V.radius),
        ),
        "modifier_treant_natures_grasp_latch_thinker"
        | "modifier_treant_natures_grasp_creation_thinker" => (
            A::NATURES_GRASP,
            ByLevel(&h::treant::data::TREANT_NATURES_GRASP_V.latch_range),
        ),
        "modifier_earthshaker_fissure_shard" => (
            A::FISSURE,
            ByLevel(&h::earthshaker::data::EARTHSHAKER_FISSURE_V.fissure_radius),
        ),
        "modifier_razor_plasma_field_thinker" => (
            A::PLASMA_FIELD,
            ByLevel(&h::razor::data::RAZOR_PLASMA_FIELD_V.radius),
        ),
        "modifier_keeper_of_the_light_illuminate" => (
            A::ILLUMINATE,
            ByLevel(&h::keeper_of_the_light::data::KEEPER_OF_THE_LIGHT_ILLUMINATE_V.radius),
        ),
        "modifier_invoker_sun_strike" => (
            A::SUN_STRIKE,
            ByLevel(&h::invoker::data::INVOKER_SUN_STRIKE_V.area_of_effect),
        ),
        "modifier_shredder_chakram_thinker" => (
            A::CHAKRAM,
            ByLevel(&h::shredder::data::SHREDDER_CHAKRAM_V.radius),
        ),
        "modifier_celestial_hammer_thinker" => (
            A::CELESTIAL_HAMMER,
            ByLevel(&h::dawnbreaker::data::DAWNBREAKER_CELESTIAL_HAMMER_V.hammer_aoe_radius),
        ),
        "modifier_dawnbreaker_solar_guardian_thinker" => (
            A::SOLAR_GUARDIAN,
            ByLevel(&h::dawnbreaker::data::DAWNBREAKER_SOLAR_GUARDIAN_V.radius),
        ),
        "modifier_monkey_king_spring_thinker" => (
            A::PRIMAL_SPRING,
            ByLevel(&h::monkey_king::data::MONKEY_KING_PRIMAL_SPRING_V.impact_radius),
        ),
        "modifier_windrunner_gale_force_aura" => (
            A::GALE_FORCE,
            ByLevel(&h::windrunner::data::WINDRUNNER_GALE_FORCE_V.radius),
        ),
        "modifier_slark_depth_shroud_thinker" => (
            A::DEPTH_SHROUD,
            ByLevel(&h::slark::data::SLARK_DEPTH_SHROUD_V.radius),
        ),
        "modifier_dream_coil_thinker" => (
            A::DREAM_COIL,
            ByLevel(&h::puck::data::PUCK_DREAM_COIL_V.coil_radius),
        ),
        "modifier_kunkka_ghost_ship_fire_cannons" => (
            A::GHOSTSHIP,
            ByLevel(&h::kunkka::data::KUNKKA_GHOSTSHIP_V.ghostship_width),
        ),
        "modifier_oracle_rain_of_destiny_aura" => (
            A::RAIN_OF_DESTINY,
            ByLevel(&h::oracle::data::ORACLE_RAIN_OF_DESTINY_V.radius),
        ),
        "modifier_leshrac_split_earth_thinker" => (
            A::SPLIT_EARTH,
            ByLevel(&h::leshrac::data::LESHRAC_SPLIT_EARTH_V.radius),
        ),
        "modifier_warlock_imp_explode_thinker" => (A::IMP_EXPLODE, Fixed(400)),
        "modifier_wisp_relocate_thinker" => (A::WISP_RELOCATE, Fixed(0)),
        "modifier_miniboss_alleviation_active_aura" => (A::MINIBOSS_ALLEVIATION, Fixed(900)),
        "modifier_item_dustofappearance_thinker" => (A::ITEM_DUST, Fixed(1050)),
        "modifier_item_seeds_of_serenity_active_aura" => (A::ITEM_SEEDS_OF_SERENITY, Fixed(400)),
        "modifier_item_essence_distiller_thinker"
        | "modifier_item_essence_distiller_thinker_vfx" => (A::ITEM_ESSENCE_DISTILLER, Fixed(450)),
        "modifier_gem_active_truesight" => (A::ITEM_GEM, Fixed(300)),
        "modifier_item_meteor_hammer_land" => (A::ITEM_METEOR_HAMMER, Fixed(400)),
        // The only one of a creep: its fires lie along the loop the dragon flies.
        "modifier_black_dragon_fireball" => (
            catalogue().ability_by_key("black_dragon_fireball")?,
            Fixed(150),
        ),
        _ => return None,
    })
}

/// Who put a modifier on its wearer.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LaidBy {
    Itself,
    Friend,
    /// An enemy, or no unit at all.
    Other,
}

/// The effect a modifier is on the unit that wears it. Dota lays one modifier on both sides of some
/// spells, and DotaOSS an effect of its own on each, or none on one of them.
fn worn_as(effect: EffectId, laid_by: LaidBy) -> Option<EffectId> {
    if laid_by == LaidBy::Itself && is_borne_by_its_giver(effect) {
        return None;
    }
    match (effect, laid_by) {
        (EffectId::SALTWATER_SHIV_DEBUFF, LaidBy::Itself) => Some(EffectId::SALTWATER_SHIV_BUFF),
        (EffectId::SPECTRAL_DAGGER_PATH, LaidBy::Itself) => Some(EffectId::SPECTRAL_DAGGER_HASTE),
        (EffectId::PUGNA_DECREPIFY, LaidBy::Itself | LaidBy::Friend) => {
            Some(EffectId::PUGNA_DECREPIFY_ALLY)
        }
        (EffectId::SHADOW_DEMON_PURGE_SLOW, LaidBy::Itself | LaidBy::Friend) => {
            Some(EffectId::SHADOW_DEMON_DEMONIC_CLEANSE)
        }
        (EffectId::SCORCHED_EARTH, LaidBy::Friend | LaidBy::Other) => None,
        _ => Some(effect),
    }
}

/// Whether Dota has whoever gives a debuff bear, for good, a modifier that comes out as the debuff
/// itself, and means only that it may give it.
pub(crate) fn is_borne_by_its_giver(debuff: EffectId) -> bool {
    matches!(
        debuff.key(),
        Some(
            "modifier_beastmaster_boar_poison_effect"
                | "modifier_earthshaker_aftershock"
                | "modifier_lycan_summon_wolves_critical_strike"
                | "modifier_mud_golem_rock_destroy"
                | "modifier_odobenus_blight_debuff"
                | "modifier_treant_natures_grasp_damage"
                | "modifier_undying_bite"
        )
    )
}

/// The effects a unit shows, each beside the name of the modifier it comes from and whether it is
/// an aura, in the order of their ids, their places and their serial numbers.
type NamedEffects = BTreeMap<(u16, i32, i32), (Option<i32>, bool, EffectView)>;

/// Caps `effects` at `max_len` via round-robin across `EffectId` runs so a burst of duplicate
/// instances of one effect never evicts unrelated higher-ID effects while preserving order.
fn truncate_effects_fairly(effects: &mut Vec<EffectView>, max_len: usize) {
    if effects.len() <= max_len {
        return;
    }
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut idx = 0;
    while idx < effects.len() {
        let id = effects[idx].id;
        let start = idx;
        while idx < effects.len() && effects[idx].id == id {
            idx += 1;
        }
        runs.push((start, idx));
    }
    let mut taken = vec![0usize; runs.len()];
    let mut total = 0usize;
    while total < max_len {
        let mut progressed = false;
        for (run_idx, &(start, end)) in runs.iter().enumerate() {
            if total >= max_len {
                break;
            }
            if taken[run_idx] < end - start {
                taken[run_idx] += 1;
                total += 1;
                progressed = true;
            }
        }
        if !progressed {
            break;
        }
    }
    let mut kept = Vec::with_capacity(total);
    for (run_idx, &(start, _)) in runs.iter().enumerate() {
        kept.extend_from_slice(&effects[start..start + taken[run_idx]]);
    }
    *effects = kept;
}

/// Dota holds some effects in parts, each a modifier of its own name: the effect and a counter of
/// it, say, or its armor and its speed. DotaOSS lays one, so the parts of an effect — or
/// overlapping non-stacking aura instances — that its own rule of stacking keeps to one become
/// one, with the most stacks any of them tells and the time of the last to go. Non-aura effects
/// that are one modifier in Dota too are left as they are, however many lie.
fn one_of_each_held_in_parts(effects: NamedEffects) -> Vec<EffectView> {
    let ids = effects.keys().map(|&(id, ..)| id);
    if ids.clone().zip(ids.skip(1)).all(|(one, next)| one != next) {
        return effects.into_values().map(|(_, _, effect)| effect).collect();
    }
    let effects: Vec<_> = effects.into_values().collect();
    let in_parts = |id: EffectId| {
        let mut parts = effects.iter().filter(|(_, _, effect)| effect.id == id);
        let first = parts.next().map(|(name, ..)| name);
        parts.any(|(name, ..)| Some(name) != first)
    };
    let mut kept: Vec<(bool, EffectView)> = Vec::with_capacity(effects.len());
    for (_, is_aura, effect) in &effects {
        let whole = kept.iter_mut().find(|(other_aura, other)| {
            keeps_to_one(other, effect) && (in_parts(effect.id) || (*other_aura && *is_aura))
        });
        let Some((_, whole)) = whole else {
            kept.push((*is_aura, *effect));
            continue;
        };
        whole.stacks = whole.stacks.max(effect.stacks);
        let forever = dotaoss_proto::Ticks::new(u32::MAX);
        if effect.time.map_or(forever, |t| t.left) > whole.time.map_or(forever, |t| t.left) {
            whole.time = effect.time;
        }
    }
    kept.into_iter().map(|(_, effect)| effect).collect()
}

/// Whether one of two instances of an effect would take the other's place.
fn keeps_to_one(one: &EffectView, other: &EffectView) -> bool {
    use dotaoss_core::StackPolicy;
    let policy = dotaoss_core::effect_def(one.id).map(dotaoss_core::EffectDef::stack_policy);
    one.id == other.id
        && match policy {
            Some(StackPolicy::Multiple) => false,
            Some(StackPolicy::PerSource) => one.caster == other.caster,
            Some(StackPolicy::PerInflictor) => {
                one.caster == other.caster && one.inflictor == other.inflictor
            }
            _ => true,
        }
}

/// How long a zone lasts whose thinker does not tell it.
fn untold_zone_secs(ability: AbilityId) -> Option<f32> {
    (ability == AbilityId::CHAOTIC_OFFERING)
        .then(|| lv_secs(&dotaoss_core::heroes::warlock::data::WARLOCK_RAIN_OF_CHAOS_V.stun_delay))
}

/// How long the ground a modifier marks stands, where the modifier tells it. One with an aura tells
/// the time the aura clings to who leaves it.
fn told_secs(modifier: &LiveModifier) -> Option<f32> {
    Some(modifier.duration).filter(|secs| !modifier.aura && secs.is_finite() && *secs > 0.0)
}

/// The ticks until a zone takes hold.
fn ground_zone_formation_ticks(
    ability: AbilityId,
    creation_time: f32,
    now_secs: f32,
    remaining_ticks: u32,
) -> u32 {
    let forms_in = match ability {
        AbilityId::ARENA_OF_BLOOD => {
            &dotaoss_core::heroes::mars::data::MARS_ARENA_OF_BLOOD_V.formation_time
        }
        AbilityId::SHRAPNEL => &dotaoss_core::heroes::sniper::data::SNIPER_SHRAPNEL_V.damage_delay,
        // The whole of the rite is the wait for it.
        AbilityId::BLOOD_RITE => return remaining_ticks,
        _ => return 0,
    };
    if !creation_time.is_finite() {
        return 0;
    }
    #[allow(
        clippy::float_arithmetic,
        reason = "computing a zone's formation deadline from Source 2 GameTime_t"
    )]
    deadline_to_ticks_left(creation_time + lv_secs(forms_in), now_secs).min(remaining_ticks)
}

/// A duration every level of a spell shares, in seconds.
#[allow(
    clippy::float_arithmetic,
    reason = "counting the script's milliseconds in Source 2 GameTime_t seconds"
)]
fn lv_secs(value: &dotaoss_core::Lv) -> f32 {
    value.first().secs().0 as f32 / 1000.0
}

fn is_tactical_thinker(name: &str) -> bool {
    // Valve uses these names both on a ground thinker and on affected units.
    matches!(
        name,
        "modifier_rattletrap_rocket_flare"
            | "modifier_keeper_of_the_light_illuminate"
            | "modifier_skywrath_mage_mystic_flare"
            | "modifier_luna_eclipse"
            | "modifier_gem_active_truesight"
            | "modifier_faceless_void_chronosphere_freeze"
            | "modifier_faceless_void_chronosphere_selfbuff"
    )
}

/// True Sight aura modifiers whose source must remain alive (`m_lifeState == 0` or a thinker)
/// so a destroyed Sentry Ward or dead Gem carrier cannot leak invisible heroes via stale aura
/// entries in Source 2's `ActiveModifiers`.
fn is_truesight_aura_modifier(name: &str) -> bool {
    matches!(
        name,
        "modifier_truesight"
            | "modifier_truesight_all"
            | "modifier_truesight_aura"
            | "modifier_item_ward_true_sight"
            | "modifier_gem_active_truesight"
            | "modifier_tower_truesight_aura"
            | "modifier_crystal_ball_truesight_aura"
            | "modifier_ringmaster_crystal_ball_truesight"
            | "modifier_seer_stone_truesight"
    )
}

/// Side-bound reveal / true-sight modifier names, plus every registered `true_sight_target` effect.
fn is_reveal_modifier(name: &str) -> bool {
    if catalogue()
        .effect_by_key(name)
        .and_then(dotaoss_core::effect_def)
        .is_some_and(|def| def.true_sight_target)
    {
        return true;
    }
    matches!(
        name,
        "modifier_truesight"
            | "modifier_truesight_f"
            | "modifier_truesight_fow"
            | "modifier_truesight_all"
            | "modifier_truesight_aura"
            | "modifier_item_dustofappearance"
            | "modifier_item_dustofappearance_thinker"
            | "modifier_item_essence_distiller_damage"
            | "modifier_item_ward_true_sight"
            | "modifier_slardar_amplify_damage"
            | "modifier_bounty_hunter_track"
            | "modifier_earth_spirit_petrify_enemy"
            | "modifier_gem_active_truesight"
            | "modifier_tower_truesight_aura"
            | "modifier_fountain_truesight_aura"
            | "modifier_item_seer_stone_truesight"
            | "modifier_seer_stone_truesight"
            | "modifier_crystal_ball_truesight_aura"
            | "modifier_ringmaster_crystal_ball_truesight"
            | "modifier_bloodseeker_thirst_vision"
            | "modifier_spirit_breaker_charge_of_darkness_vision"
            | "modifier_spirit_breaker_nether_strike_vision"
            | "modifier_void_spirit_aether_remnant_unit_truesight"
            | "modifier_zeus_thundergods_wrath_vision"
            | "modifier_zuus_thundergodswrath_vision_thinker"
            | "modifier_zuus_cloud_truesight"
            | "modifier_zuus_lightning_bolt_vision_thinker"
            | "modifier_zuus_lightningbolt_vision_thinker"
            | "modifier_beastmaster_hawk_reveal"
            | "modifier_phantom_assassin_blur_revealed"
            | "modifier_pudge_meat_hook_reveal"
            | "modifier_orb_of_revelations_reveal"
            | "modifier_faceless_void_chronosphere_freeze"
            | "modifier_naga_siren_ensnare"
            | "modifier_meepo_earthbind"
            | "modifier_treant_overgrowth"
            | "modifier_crystal_maiden_frostbite"
            | "modifier_ember_spirit_searing_chains"
            | "modifier_rod_of_atos_debuff"
            | "modifier_gungnir_debuff"
            | "modifier_ringmaster_spotlight_debuff"
            | "modifier_drowranger_wave_of_silence"
            | "modifier_medusa_gorgon_grasp_root"
            | "modifier_mars_spear_stun"
            | "modifier_lone_druid_spirit_bear_entangle_effect"
            | "modifier_pudge_dismember"
            | "modifier_lion_mana_drain"
    )
}

/// Whether a Source 2 modifier name represents a movement slow debuff rather than a
/// slow-resistance/immunity buff (such as `modifier_largo_song_speed_burst_slowres`).
pub(crate) fn is_slow_modifier_name(name: &str) -> bool {
    (name.contains("slow")
        && !name.contains("unslow")
        && !name.contains("slowres")
        && !name.contains("slow_res")
        && !name.contains("slow_immun")
        && !matches!(
            name,
            // A fire that burns slowly, a pure DoT, and modifiers that slow only attack speed.
            "modifier_death_prophet_spirit_siphon_slow"
                | "modifier_enchantress_untouchable_slow"
                | "modifier_item_orb_of_venom_slow"
                | "modifier_lina_slow_burn"
                | "modifier_tusk_tag_team_attack_slow"
        ))
        || matches!(
            name,
            "modifier_orb_of_frost_debuff"
                | "modifier_item_orb_of_corrosion_debuff"
                | "modifier_item_blood_grenade_debuff"
                | "modifier_batrider_sticky_napalm"
                | "modifier_sandking_caustic_finale_orb"
                | "modifier_phoenix_icarus_dive_burn"
                | "modifier_ringmaster_impalement_arts_bleed"
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn march_thinker_projects_a_ground_zone() {
        assert!(matches!(
            ground_zone_spec("modifier_tinker_march_thinker"),
            Some((AbilityId::MARCH_OF_THE_MACHINES, _))
        ));
    }

    #[test]
    fn unholy_strength_stacks_measure_the_visible_ramp() {
        let modifier = LiveModifier {
            modifier_class: Some(0),
            creation_time: 100.0,
            duration: -1.0,
            ..blank_modifier()
        };
        assert_eq!(
            modifier.projected_stacks(EffectId::UNHOLY_STRENGTH, 100.3),
            Some(9)
        );
        assert_eq!(
            modifier.projected_stacks(EffectId::UNHOLY_STRENGTH, 101.0),
            Some(u32::from(dotaoss_core::UNHOLY_RAMP_TICKS))
        );
    }

    fn blank_modifier() -> LiveModifier {
        LiveModifier {
            parent_index: 10,
            parent_handle: 10,
            mod_index: 1,
            serial_num: 1,
            modifier_class: None,
            ability_level: 1,
            stack_count: 0,
            damage: None,
            armor: None,
            peak_armor: None,
            bonus_health: None,
            move_slow: None,
            activity: None,
            movement_speed: None,
            creation_time: 0.0,
            duration: 0.0,
            channel_time: 0.0,
            caster_handle: None,
            aura_owner_handle: None,
            aura: false,
            ability_handle: None,
            custom_entity_handle: None,
            v_end: None,
            subtle: false,
            has_scepter: false,
            fade: None,
            fade_time: None,
            effectiveness: 100.0,
        }
    }

    #[test]
    fn a_furbolg_champion_is_quicker_only_once_its_rage_has_a_time() {
        let mut tracker = ModifierTracker::new();
        tracker.class_cache = vec![Some(CachedModClass::from_name(
            "modifier_furbolg_enrage_attack_speed",
        ))];
        let rage = |duration| LiveModifier {
            modifier_class: Some(0),
            creation_time: 100.0,
            duration,
            ..blank_modifier()
        };
        assert!(!tracker.takes_effect(&rage(-1.0), 101.0));
        assert!(tracker.takes_effect(&rage(8.0), 101.0));
    }

    #[test]
    fn live_aura_holds_after_its_linger_duration() {
        let aura = LiveModifier {
            creation_time: 100.0,
            duration: 3.0,
            aura: true,
            ..blank_modifier()
        };
        assert!(aura.holds(200.0));
        // Whoever stands in it has the whole of its linger left, for as long as it stands there.
        assert_eq!(aura.timing(101.0), Some((90, 90)));
        assert_eq!(aura.timing(200.0), Some((90, 90)));
    }

    #[test]
    fn a_modifier_holds_from_its_birth_until_the_table_takes_it_out() {
        let counter = LiveModifier {
            creation_time: 100.0,
            duration: 3.0,
            ..blank_modifier()
        };
        assert!(!counter.holds(60.0), "a broadcast's opening table is ahead");
        assert!(!counter.holds(99.8));
        assert!(counter.holds(100.0));
        assert_eq!(counter.timing(101.0), Some((60, 90)));
        assert!(counter.holds(200.0), "the table still lists it");
        assert_eq!(counter.timing(200.0), None);
    }

    #[test]
    fn newer_generic_illusion_never_inherits_a_stale_conjure_image_modifier() {
        let parent = Handle::new(42, 10);
        let conjure = LiveModifier {
            parent_index: parent.index(),
            parent_handle: parent.raw(),
            creation_time: 100.0,
            duration: 34.0,
            caster_handle: Some(Handle::new(50, 2).raw()),
            ability_handle: Some(1234),
            ..blank_modifier()
        };
        let rune = LiveModifier {
            mod_index: 2,
            creation_time: 102.0,
            ability_handle: None,
            ..conjure
        };
        let modifiers = [
            ("modifier_terrorblade_conjureimage", &conjure),
            ("modifier_illusion", &rune),
        ];
        let (created_at, origin) =
            select_illusion_birth(parent, 103.0, modifiers.into_iter(), |_| {
                Some(Inflictor::Ability(AbilityId::CONJURE_IMAGE))
            })
            .expect("the generic modifier identifies the new body");
        assert_eq!(created_at, 102.0f32.to_bits());
        assert!(origin.is_none());
    }

    #[test]
    fn terrorblade_illusion_needs_creation_evidence_to_keep_conjure_image_inflictor() {
        let mut effects = [EffectView {
            effective_controls: 0,
            id: EffectId::ILLUSION,
            key: 0,
            time: Some(CooldownView {
                left: Ticks::new(30),
                total: Ticks::new(30),
            }),
            stacks: None,
            caster: None,
            inflictor: Some(Inflictor::Ability(AbilityId::CONJURE_IMAGE)),
        }];
        attribute_terrorblade_illusion(&mut effects, None, |_| None);
        assert_eq!(effects[0].inflictor, None);
    }

    #[test]
    fn has_shard_flag_on_enemy_debuff_never_marks_victim_as_shard_owner() {
        let mut tracker = ModifierTracker::new();
        // Insert a regular debuff on entity 10 — even if the Source 2 modifier packet carries
        // `has_shard = true` (indicating the caster's ability was shard-upgraded), `unit_flags`
        // must only set `upgrades.shard` from `modifier_item_aghanims_shard`.
        tracker.slots.push(Some(LiveModifier {
            modifier_class: Some(0),
            ability_level: 0,
            creation_time: 100.0,
            duration: 5.0,
            caster_handle: Some(20),
            ..blank_modifier()
        }));
        // Active `modifier_item_aghanims_shard` on entity 20.
        tracker.slots.push(Some(LiveModifier {
            parent_index: 20,
            parent_handle: 20,
            modifier_class: Some(1),
            ability_level: 0,
            creation_time: 90.0,
            duration: -1.0,
            caster_handle: Some(20),
            mod_index: 2,
            serial_num: 2,
            ..blank_modifier()
        }));
        tracker.by_parent.insert(10, vec![0]);
        tracker.by_parent.insert(20, vec![1]);

        assert!(is_reveal_modifier("modifier_truesight"));
        assert!(is_reveal_modifier("modifier_tower_truesight_aura"));
        assert!(!is_reveal_modifier("modifier_item_aghanims_shard"));
        assert!(!tracker.slots[0].as_ref().unwrap().holds(99.0));
        assert!(tracker.slots[0].as_ref().unwrap().holds(102.0));
        assert!(tracker.slots[1].as_ref().unwrap().holds(999.0));
    }

    #[test]
    fn reveal_modifiers_cover_fow_and_ward_truesight() {
        assert!(is_reveal_modifier("modifier_truesight_fow"));
        assert!(is_reveal_modifier("modifier_item_ward_true_sight"));
        assert!(is_reveal_modifier(
            "modifier_spirit_breaker_nether_strike_vision"
        ));
        assert!(is_reveal_modifier(
            "modifier_void_spirit_aether_remnant_unit_truesight"
        ));
    }

    #[test]
    fn reveal_modifiers_cover_chronosphere_roots_and_spotlight() {
        for key in [
            "modifier_faceless_void_chronosphere_freeze",
            "modifier_naga_siren_ensnare",
            "modifier_meepo_earthbind",
            "modifier_crystal_maiden_frostbite",
            "modifier_ember_spirit_searing_chains",
            "modifier_ringmaster_spotlight_debuff",
            "modifier_zuus_cloud_truesight",
        ] {
            assert!(
                is_reveal_modifier(key),
                "{key} must count as an enemy reveal modifier"
            );
        }
    }

    #[test]
    fn an_inactive_modifier_holds_unless_its_kind_lies_dormant_first() {
        use dotadem::{Limits, StringTables};

        // Construct an ActiveModifiers table entry whose protobuf payload has
        // entry_type = ACTIVE (1), parent = 0x0000_4005 (valid handle, idx=5),
        // index = 0, serial_num = 1 and the `active` bit.
        fn varint(mut v: u64, out: &mut Vec<u8>) {
            loop {
                let mut b = (v & 0x7f) as u8;
                v >>= 7;
                if v != 0 {
                    b |= 0x80;
                }
                out.push(b);
                if v == 0 {
                    break;
                }
            }
        }
        fn field_varint(f: u32, v: u64, out: &mut Vec<u8>) {
            varint(u64::from(f) << 3, out);
            varint(v, out);
        }
        fn field_bytes(f: u32, b: &[u8], out: &mut Vec<u8>) {
            varint((u64::from(f) << 3) | 2, out);
            varint(b.len() as u64, out);
            out.extend_from_slice(b);
        }

        for (name, active, holds) in [
            ("modifier_tango_heal", false, true),
            ("modifier_monkey_king_transform", false, true),
            ("modifier_hoodwink_bushwhack_trap", false, true),
            ("modifier_grimstroke_soul_chain", false, false),
            ("modifier_grimstroke_soul_chain", true, true),
        ] {
            let mut mod_payload = Vec::new();
            field_varint(1, 1, &mut mod_payload); // entry_type = ACTIVE (1)
            field_varint(2, 0x0000_4005, &mut mod_payload); // parent handle (idx=5, serial=1)
            field_varint(3, 0, &mut mod_payload); // index = 0
            field_varint(4, 1, &mut mod_payload); // serial_num = 1
            field_varint(5, 0, &mut mod_payload); // modifier_class = 0
            field_varint(10, 0x0000_4005, &mut mod_payload); // self-cast stat carrier
            field_varint(11, 0x0000_4020, &mut mod_payload); // ability handle
            field_varint(22, 8, &mut mod_payload); // movement-speed payload
            field_varint(30, u64::from(active), &mut mod_payload);

            let decoded = ModifierEntry::decode(&mod_payload).expect("decode modifier");
            assert_eq!(decoded.active, Some(active));

            // Build uncompressed CreateStringTable for "ActiveModifiers" with 1 entry holding `mod_payload`.
            let mut bits: Vec<bool> = Vec::new();
            let push_bits = |bits: &mut Vec<bool>, val: u32, count: u32| {
                for i in 0..count {
                    bits.push(((val >> i) & 1) != 0);
                }
            };
            bits.push(true); // incremental index (0)
            bits.push(true); // has key
            bits.push(false); // no history reuse
            push_bits(&mut bits, b'0' as u32, 8);
            push_bits(&mut bits, 0, 8);
            bits.push(true); // has value
            push_bits(&mut bits, mod_payload.len() as u32, 17); // variable value byte len (17 bits in S2)
            for &b in &mod_payload {
                push_bits(&mut bits, u32::from(b), 8);
            }
            let mut raw = Vec::new();
            let mut cur = 0u8;
            let total_bits = bits.len();
            for (i, bit) in bits.into_iter().enumerate() {
                if bit {
                    cur |= 1 << (i % 8);
                }
                if i % 8 == 7 {
                    raw.push(cur);
                    cur = 0;
                }
            }
            if !total_bits.is_multiple_of(8) || raw.is_empty() {
                raw.push(cur);
            }
            let mut st_proto = Vec::new();
            field_bytes(1, b"ActiveModifiers", &mut st_proto);
            field_varint(2, 1, &mut st_proto); // num_entries
            field_varint(3, 0, &mut st_proto); // user_data_fixed_size = false
            field_varint(4, 0, &mut st_proto);
            field_varint(5, 0, &mut st_proto);
            field_varint(6, 0, &mut st_proto);
            field_bytes(7, &raw, &mut st_proto);
            field_varint(8, 0, &mut st_proto);

            let mut tables = StringTables::new(Limits::default());
            let msg = dotadem::Message::CreateStringTable(
                dotadem::message::net::CreateStringTable::decode(&st_proto).expect("decode table"),
            );
            let mut tracker = ModifierTracker::new();
            tracker.class_cache = vec![Some(CachedModClass::from_name(name))];
            tables
                .apply_message(&msg, |tbl, idx| {
                    tracker.observe(tbl, idx);
                })
                .expect("apply table");

            assert_eq!(
                tracker.for_entity(5, 0x0000_4005).count(),
                usize::from(holds),
                "{name}, active {active}"
            );
            assert_eq!(tracker.for_entity(5, 0x0000_8005).count(), 0);
        }
    }

    #[test]
    fn a11_slow_modifier_name_excludes_slow_resistance_buffs() {
        for buff in [
            "modifier_largo_song_speed_burst_slowres",
            "modifier_slow_resist_buff",
            "modifier_slow_resistance",
            "modifier_slow_immunity",
            "modifier_unslowable",
            "modifier_lina_slow_burn",
            "modifier_tusk_tag_team_attack_slow",
            "modifier_axe_battle_hunger",
        ] {
            assert!(
                !is_slow_modifier_name(buff),
                "{buff} must NOT classify as a movement slow"
            );
        }
        for debuff in [
            "modifier_viper_poison_attack_slow",
            "modifier_crystal_maiden_crystal_nova_slow",
            "modifier_orb_of_frost_debuff",
            "modifier_item_orb_of_corrosion_debuff",
        ] {
            assert!(
                is_slow_modifier_name(debuff),
                "{debuff} must classify as a movement slow"
            );
        }
    }

    fn modifier_names_tables(names: &[&str]) -> StringTables {
        use dotadem::{Limits, StringTables};
        fn varint(mut v: u64, out: &mut Vec<u8>) {
            loop {
                let mut b = (v & 0x7f) as u8;
                v >>= 7;
                if v != 0 {
                    b |= 0x80;
                }
                out.push(b);
                if v == 0 {
                    break;
                }
            }
        }
        fn field_varint(f: u32, v: u64, out: &mut Vec<u8>) {
            varint(u64::from(f) << 3, out);
            varint(v, out);
        }
        fn field_bytes(f: u32, b: &[u8], out: &mut Vec<u8>) {
            varint((u64::from(f) << 3) | 2, out);
            varint(b.len() as u64, out);
            out.extend_from_slice(b);
        }
        let mut bits: Vec<bool> = Vec::new();
        let push_byte = |bits: &mut Vec<bool>, val: u8| {
            for i in 0..8 {
                bits.push(((val >> i) & 1) != 0);
            }
        };
        for name in names {
            bits.push(true); // incremental index
            bits.push(true); // has key
            bits.push(false); // no history reuse
            for &b in name.as_bytes() {
                push_byte(&mut bits, b);
            }
            push_byte(&mut bits, 0); // null terminator
            bits.push(false); // no value
        }
        let mut raw = Vec::new();
        let mut cur = 0u8;
        let total_bits = bits.len();
        for (i, bit) in bits.into_iter().enumerate() {
            if bit {
                cur |= 1 << (i % 8);
            }
            if i % 8 == 7 {
                raw.push(cur);
                cur = 0;
            }
        }
        if !total_bits.is_multiple_of(8) || raw.is_empty() {
            raw.push(cur);
        }
        let mut st_proto = Vec::new();
        field_bytes(1, b"ModifierNames", &mut st_proto);
        field_varint(2, names.len() as u64, &mut st_proto);
        field_varint(3, 0, &mut st_proto);
        field_varint(4, 0, &mut st_proto);
        field_varint(5, 0, &mut st_proto);
        field_varint(6, 0, &mut st_proto);
        field_bytes(7, &raw, &mut st_proto);
        field_varint(8, 0, &mut st_proto);

        let mut tables = StringTables::new(Limits::default());
        let msg = dotadem::Message::CreateStringTable(
            dotadem::message::net::CreateStringTable::decode(&st_proto).expect("decode table"),
        );
        tables.apply_message(&msg, |_, _| {}).expect("apply table");
        for (i, name) in names.iter().enumerate() {
            assert_eq!(
                tables.by_name("ModifierNames").unwrap().get(i).unwrap().key,
                name.as_bytes()
            );
        }
        tables
    }

    #[test]
    fn active_ground_zones_prioritizes_public_zones_and_sets_arena_formation_ticks() {
        let tables = modifier_names_tables(&[
            "modifier_alchemist_acid_spray_thinker",
            "modifier_mars_arena_of_blood",
            "modifier_leshrac_split_earth_thinker",
        ]);
        let mut tracker = ModifierTracker::new();
        let push_mod = |tracker: &mut ModifierTracker, idx: u32, class_idx: i32, dur: f32| {
            let h = Handle::new(100 + idx, 1);
            tracker.slots.push(Some(LiveModifier {
                parent_index: h.index(),
                parent_handle: h.raw(),
                mod_index: 0,
                serial_num: idx as i32 + 1,
                modifier_class: Some(class_idx),
                creation_time: 100.0,
                duration: dur,
                caster_handle: Some(h.raw()),
                ..blank_modifier()
            }));
        };
        // Fill past MAX_GROUND_ZONES_VIEW with Acid Spray first, then Arena and Split Earth.
        for i in 0..dotaoss_proto::limits::MAX_GROUND_ZONES_VIEW as u32 {
            push_mod(&mut tracker, i, 0, 10.0);
        }
        let arena_idx = dotaoss_proto::limits::MAX_GROUND_ZONES_VIEW as u32;
        let split_idx = arena_idx + 1;
        push_mod(&mut tracker, arena_idx, 1, 20.0);
        push_mod(&mut tracker, split_idx, 2, 0.35);

        let zones = tracker.active_ground_zones(
            100.03,
            &tables,
            |thinker, _, _| {
                Some(Spot {
                    center: source2_to_vec2(f64::from(thinker.parent_index) * 10.0, 0.0),
                    radius: None,
                })
            },
            |_| Some(Team::Radiant),
            Vec::new(),
        );
        assert_eq!(zones.len(), dotaoss_proto::limits::MAX_GROUND_ZONES_VIEW);
        let split_pos = zones
            .iter()
            .position(|z| z.inflictor == Inflictor::Ability(AbilityId::SPLIT_EARTH))
            .expect("public Split Earth zone must survive MAX_GROUND_ZONES_VIEW cap");
        let arena_pos = zones
            .iter()
            .position(|z| z.inflictor == Inflictor::Ability(AbilityId::ARENA_OF_BLOOD))
            .expect("Arena of Blood must be emitted");
        assert!(
            split_pos < arena_pos,
            "public Split Earth must sort before non-public Arena of Blood"
        );
        let arena = &zones[arena_pos];
        assert!(
            !arena.formation.is_zero(),
            "Arena of Blood must report remaining formation ticks during wind-up"
        );
    }

    /// The zones a thinker's modifiers, told as `(name, seconds)`, make a tenth of a second after
    /// they were laid.
    fn zones_of(modifiers: &[(&str, f32)]) -> Vec<GroundZoneView> {
        let names: Vec<&str> = modifiers.iter().map(|&(name, _)| name).collect();
        let tables = modifier_names_tables(&names);
        let thinker = Handle::new(100, 1);
        let mut tracker = ModifierTracker::new();
        for (class, &(_, duration)) in (0..).zip(modifiers) {
            tracker.slots.push(Some(LiveModifier {
                parent_index: thinker.index(),
                parent_handle: thinker.raw(),
                mod_index: class,
                serial_num: class + 1,
                modifier_class: Some(class),
                creation_time: 100.0,
                duration,
                caster_handle: Some(thinker.raw()),
                ..blank_modifier()
            }));
        }
        let spot = Spot {
            center: source2_to_vec2(0.0, 0.0),
            radius: None,
        };
        tracker.active_ground_zones(
            100.1,
            &tables,
            |_, _, _| Some(spot),
            |_| Some(Team::Radiant),
            Vec::new(),
        )
    }

    fn zone_of(modifier: &str, duration: f32) -> GroundZoneView {
        let [zone] = zones_of(&[(modifier, duration)])[..] else {
            panic!("{modifier} makes one zone");
        };
        zone
    }

    #[test]
    fn a_soul_bottle_lies_until_its_own_end_whatever_adorns_it() {
        let zones = zones_of(&[
            ("modifier_item_essence_distiller_thinker_vfx", -1.0),
            ("modifier_item_essence_distiller_thinker", 15.0),
        ]);
        let [bottle] = zones[..] else {
            panic!("one bottle, not {zones:?}");
        };
        assert_eq!(
            bottle.inflictor,
            Inflictor::Ability(AbilityId::ITEM_ESSENCE_DISTILLER)
        );
        assert_eq!(bottle.remaining.count(), 447);
    }

    #[test]
    fn a_magnetic_field_ends_with_its_shelter_and_not_with_its_pull_on_runes() {
        let [field] = zones_of(&[
            (
                "modifier_arc_warden_magnetic_field_thinker_rune_magnet",
                8.0,
            ),
            ("modifier_arc_warden_magnetic_field_thinker_evasion", 4.0),
        ])[..] else {
            panic!("one field");
        };
        assert_eq!(field.remaining.count(), 117);
        assert_eq!(
            zones_of(&[(
                "modifier_arc_warden_magnetic_field_thinker_rune_magnet",
                8.0
            )]),
            []
        );
    }

    /// The effects that modifiers told as `(name, stacks, seconds)`, all by one caster, make.
    fn effects_of(modifiers: &[(&str, i32, f32)]) -> Vec<(EffectId, Option<u32>, Option<u32>)> {
        let names: Vec<&str> = modifiers.iter().map(|&(name, ..)| name).collect();
        let tables = modifier_names_tables(&names);
        let wearer = Handle::new(12, 1);
        let mut tracker = ModifierTracker::new();
        for (slot, &(name, stack_count, duration)) in modifiers.iter().enumerate() {
            let class = names.iter().position(|&other| other == name).unwrap() as i32;
            tracker.slots.push(Some(LiveModifier {
                parent_index: wearer.index(),
                parent_handle: wearer.raw(),
                mod_index: slot as i32,
                serial_num: slot as i32 + 1,
                modifier_class: Some(class),
                stack_count,
                creation_time: 100.0,
                duration,
                caster_handle: Some(wearer.raw()),
                ..blank_modifier()
            }));
            tracker
                .by_parent
                .entry(wearer.index())
                .or_default()
                .push(slot);
        }
        let (effects, ..) = tracker.project_effects(
            wearer.index(),
            wearer.raw(),
            100.0,
            &tables,
            |_| None,
            |_| None,
            |_| false,
            false,
        );
        effects
            .iter()
            .map(|effect| {
                (
                    effect.id,
                    effect.stacks,
                    effect.time.map(|t| t.left.count()),
                )
            })
            .collect()
    }

    #[test]
    fn a_modifier_laid_on_both_sides_of_a_spell_is_an_effect_of_each() {
        let own = |name| effects_of(&[(name, 0, 5.0)])[0].0;
        assert_eq!(
            own("modifier_slark_saltwater_shiv_effect"),
            EffectId::SALTWATER_SHIV_BUFF
        );
        assert_eq!(
            own("modifier_spectre_spectral_dagger_in_path"),
            EffectId::SPECTRAL_DAGGER_HASTE
        );
        let on_enemies = |effect| worn_as(effect, LaidBy::Other);
        assert_eq!(
            on_enemies(EffectId::SALTWATER_SHIV_DEBUFF),
            Some(EffectId::SALTWATER_SHIV_DEBUFF)
        );
        assert_eq!(on_enemies(EffectId::SCORCHED_EARTH), None);
    }

    #[test]
    fn whoever_poisons_others_is_not_told_as_poisoned_itself() {
        for giver in [
            "modifier_beastmaster_boar_poison",
            "modifier_earthshaker_aftershock",
            "modifier_lycan_summon_wolves_crit_maim",
            "modifier_mud_golem_rock_destroy",
            "modifier_odobenus_blight",
            "modifier_treant_natures_grasp_damage",
            "modifier_undying_bite",
        ] {
            let debuff = crate::catalogue::catalogue().effect_by_key(giver);
            let debuff = debuff.expect("an effect of ours");
            assert_eq!(worn_as(debuff, LaidBy::Itself), None, "{giver}");
            assert_eq!(worn_as(debuff, LaidBy::Other), Some(debuff), "{giver}");
        }
    }

    #[test]
    fn what_slows_an_enemy_is_another_effect_on_a_friend() {
        for (hostile, friendly) in [
            (EffectId::PUGNA_DECREPIFY, EffectId::PUGNA_DECREPIFY_ALLY),
            (
                EffectId::SHADOW_DEMON_PURGE_SLOW,
                EffectId::SHADOW_DEMON_DEMONIC_CLEANSE,
            ),
        ] {
            assert_eq!(worn_as(hostile, LaidBy::Other), Some(hostile));
            assert_eq!(worn_as(hostile, LaidBy::Friend), Some(friendly));
            assert_eq!(worn_as(hostile, LaidBy::Itself), Some(friendly));
        }
    }

    #[test]
    fn what_is_raised_for_a_while_wears_the_time_it_has_left() {
        assert_eq!(
            effects_of(&[("modifier_item_buff_ward", 0, 360.0)]),
            [(EffectId::TIMED_LIFE, None, Some(10_800))]
        );
        let cog = effects_of(&[("modifier_rattletrap_cog", 0, 8.0)]);
        let told: Vec<_> = cog
            .iter()
            .map(|&(effect, _, left)| (effect.key(), left))
            .collect();
        assert_eq!(
            told,
            [
                (Some("modifier_kill"), Some(240)),
                (Some("modifier_rattletrap_cog"), Some(240)),
            ]
        );
    }

    #[test]
    fn a_buff_that_is_a_barrier_too_is_told_as_both_until_the_barrier_is_spent() {
        let tables = modifier_names_tables(&["modifier_underlord_portal_buff"]);
        let parent = Handle::new(12, 1);
        let told = |left| {
            let mut tracker = ModifierTracker::new();
            tracker.slots.push(Some(LiveModifier {
                parent_index: parent.index(),
                parent_handle: parent.raw(),
                armor: Some(left),
                damage: Some(91),
                ..crate::barriers::tests::NOTHING_TOLD
            }));
            tracker.by_parent.insert(parent.index(), vec![0]);
            let (effects, _, _) = tracker.project_effects(
                parent.index(),
                parent.raw(),
                11.0,
                &tables,
                |_| None,
                |_| None,
                |_| false,
                false,
            );
            effects.iter().map(|effect| effect.id).collect::<Vec<_>>()
        };
        assert_eq!(
            told(47),
            [EffectId::RAID_BOSS_BUFF, EffectId::RAID_BOSS_BARRIER]
        );
        assert_eq!(told(0), [EffectId::RAID_BOSS_BUFF]);
    }

    #[test]
    fn an_effect_held_in_parts_is_told_once() {
        assert_eq!(
            effects_of(&[
                ("modifier_item_assault_positive_aura", 0, -1.0),
                ("modifier_item_assault_positive", 0, 0.5),
            ]),
            [(EffectId::ASSAULT_POSITIVE_ARMOR, None, None)]
        );
    }

    #[test]
    fn a_counter_gives_its_stacks_to_the_effect_it_counts() {
        let rally = "modifier_hill_troll_rally";
        let effects = effects_of(&[
            (rally, 0, 0.5),
            (rally, 0, 0.4),
            ("modifier_hill_troll_rally_stack", 2, -1.0),
        ]);
        let [(_, stacks, _)] = effects[..] else {
            panic!("one rally, not {effects:?}");
        };
        assert_eq!(stacks, Some(2));
    }

    #[test]
    fn two_modifiers_of_one_name_stay_two_effects() {
        let burn = "modifier_techies_land_mine_burn";
        assert_eq!(effects_of(&[(burn, 0, 3.0), (burn, 0, 4.0)]).len(), 2);
    }

    #[test]
    fn effects_that_stack_on_their_own_are_told_without_their_counter() {
        let bonus = "modifier_skywrath_mage_shard_bonus";
        assert_eq!(
            effects_of(&[
                (bonus, 0, 24.0),
                (bonus, 0, 25.0),
                ("modifier_skywrath_mage_shard_bonus_counter", 2, 25.0),
            ]),
            [
                (EffectId::SHIELD_OF_THE_SCION_STACK, Some(1), Some(720)),
                (EffectId::SHIELD_OF_THE_SCION_STACK, Some(1), Some(750)),
            ]
        );
    }

    #[test]
    fn blood_rite_is_forming_until_it_lands() {
        let rite = zone_of("modifier_bloodseeker_bloodbath_thinker", 2.6);
        assert_eq!(rite.inflictor, Inflictor::Ability(AbilityId::BLOOD_RITE));
        assert_eq!(rite.remaining.count(), 75);
        assert_eq!(rite.formation, rite.remaining);
    }

    #[test]
    fn chaotic_offering_lasts_until_the_golem_lands() {
        let offering = zone_of("modifier_warlock_rain_of_chaos_thinker", -1.0);
        assert_eq!(
            offering.inflictor,
            Inflictor::Ability(AbilityId::CHAOTIC_OFFERING)
        );
        assert_eq!(offering.remaining.count(), 12);
    }

    #[test]
    fn project_effects_tells_an_inactive_mischief_transform() {
        let tables = modifier_names_tables(&[
            "modifier_monkey_king_transform",
            "modifier_item_aghanims_shard",
        ]);
        let mut tracker = ModifierTracker::new();
        let parent = Handle::new(12, 1);
        for (slot, class_idx) in [(0usize, 0i32), (1, 1)] {
            tracker.slots.push(Some(LiveModifier {
                parent_index: parent.index(),
                parent_handle: parent.raw(),
                mod_index: slot as i32,
                serial_num: slot as i32 + 1,
                modifier_class: Some(class_idx),
                creation_time: 100.0,
                caster_handle: Some(parent.raw()),
                ..blank_modifier()
            }));
            tracker
                .by_parent
                .entry(parent.index())
                .or_default()
                .push(slot);
        }

        let (effects, _, _) = tracker.project_effects(
            parent.index(),
            parent.raw(),
            101.0,
            &tables,
            |_| None,
            |_| None,
            |_| false,
            false,
        );
        assert_eq!(effects.len(), 1);
        assert_eq!(effects[0].id, EffectId::MISCHIEF_TRANSFORM);
    }

    #[test]
    fn aura_truesight_linger_does_not_expire_while_present_in_active_modifiers() {
        let tables = modifier_names_tables(&["modifier_truesight"]);
        let mut tracker = ModifierTracker::new();
        let ward = Handle::new(40, 1);
        let sentry = Handle::new(41, 1);
        tracker.slots.push(Some(LiveModifier {
            parent_index: ward.index(),
            parent_handle: ward.raw(),
            mod_index: 0,
            modifier_class: Some(0),
            creation_time: 100.0,
            duration: 0.5,
            caster_handle: Some(sentry.raw()),
            aura_owner_handle: Some(sentry.raw()),
            aura: true,
            ..blank_modifier()
        }));
        tracker.by_parent.insert(ward.index(), vec![0]);

        let team_of = |h: u32, _req_alive: bool| (h == sentry.raw()).then_some(Team::Radiant);
        // 30 seconds after entering the Sentry aura, `modifier_truesight` is still present in
        // `ActiveModifiers`; its 0.5s `duration` is the aura linger, not total lifetime.
        assert!(tracker.is_revealed_to(
            ward.index(),
            ward.raw(),
            Team::Radiant,
            130.0,
            &tables,
            team_of
        ));
        assert!(!tracker.is_revealed_to(
            ward.index(),
            ward.raw(),
            Team::Dire,
            130.0,
            &tables,
            team_of
        ));
    }

    #[test]
    fn the_line_beside_chaos_knight_goes_at_the_pace_of_his_charge() {
        const FORMATION: &str = "modifier_chaos_knight_armageddon_formation";
        let tables = modifier_names_tables(&["modifier_chaos_knight_armageddon_charge", FORMATION]);
        let [knight, illusion] = [Handle::new(50, 1), Handle::new(51, 1)];
        let mut tracker = ModifierTracker::new();
        let lined_up = LiveModifier {
            parent_index: illusion.index(),
            parent_handle: illusion.raw(),
            caster_handle: Some(knight.raw()),
            modifier_class: Some(1),
            ..blank_modifier()
        };
        let pace =
            |tracker: &ModifierTracker| tracker.pace_of_the_charge(&lined_up, FORMATION, &tables);
        assert_eq!(pace(&tracker), None, "he has not set off yet");
        tracker.slots.push(Some(LiveModifier {
            parent_index: knight.index(),
            parent_handle: knight.raw(),
            modifier_class: Some(0),
            movement_speed: Some(864),
            ..blank_modifier()
        }));
        tracker.by_parent.insert(knight.index(), vec![0]);
        assert_eq!(pace(&tracker), Some(86_400));
    }

    #[test]
    fn aura_effects_and_flags_persist_past_linger_with_all_of_it_left() {
        let tables =
            modifier_names_tables(&["modifier_fountain_aura_buff", "modifier_slark_depth_shroud"]);
        let mut tracker = ModifierTracker::new();
        let hero = Handle::new(50, 1);
        for (slot, class_idx) in [(0usize, 0i32), (1, 1)] {
            tracker.slots.push(Some(LiveModifier {
                parent_index: hero.index(),
                parent_handle: hero.raw(),
                mod_index: slot as i32,
                serial_num: slot as i32 + 1,
                modifier_class: Some(class_idx),
                creation_time: 100.0,
                duration: 0.5,
                caster_handle: Some(hero.raw()),
                aura_owner_handle: Some(hero.raw()),
                aura: true,
                ..blank_modifier()
            }));
            tracker
                .by_parent
                .entry(hero.index())
                .or_default()
                .push(slot);
        }

        let flags = tracker.unit_flags(hero.index(), hero.raw(), 115.0, &tables);
        assert!(flags.truesight_immune);

        let (effects, _, _) = tracker.project_effects(
            hero.index(),
            hero.raw(),
            115.0,
            &tables,
            |_| None,
            |_| None,
            |_| false,
            false,
        );
        let fountain = effects
            .iter()
            .find(|e| e.id == EffectId::FOUNTAIN)
            .expect("fountain aura effect must persist past 0.5s linger");
        let linger = Some(CooldownView {
            left: Ticks::new(15),
            total: Ticks::new(15),
        });
        assert_eq!(fountain.time, linger);
        let shroud = effects
            .iter()
            .find(|e| e.id == EffectId::SHADOW_DANCE)
            .expect("depth shroud aura effect must persist past 0.5s linger");
        assert_eq!(shroud.time, linger);
    }

    #[test]
    fn same_team_debuff_immunity_exemption_matches_allegiance_policy() {
        let make = |id: EffectId| EffectView {
            effective_controls: 0,
            id,
            key: 1,
            time: None,
            stacks: None,
            caster: None,
            inflictor: None,
        };
        let run = |id: EffectId, bits: u32, same_team: bool| -> u32 {
            let mut effects = [make(id)];
            populate_effective_controls_with_context(&mut effects, bits, |_| ControlContext {
                caster: None,
                modifier_has_scepter: false,
                same_team,
            });
            effects[0].effective_controls
        };

        // Non-dynamic harmful debuffs remain held off by Debuff Immunity even if same_team is set.
        assert_eq!(
            run(
                EffectId::FROSTBITE,
                StatusFlags::DEBUFF_IMMUNE | StatusFlags::ROOTED,
                true
            ),
            0
        );
        // Dynamic-allegiance Cyclone and explicit-allegiance Nightmare bypass Debuff Immunity on
        // allies/self, while enemy applications remain held off.
        assert_eq!(
            run(
                EffectId::CYCLONE,
                StatusFlags::DEBUFF_IMMUNE | StatusFlags::STUNNED,
                true
            ),
            StatusFlags::STUNNED
        );
        assert_eq!(
            run(
                EffectId::CYCLONE,
                StatusFlags::DEBUFF_IMMUNE | StatusFlags::STUNNED,
                false
            ),
            0
        );
        assert_eq!(
            run(
                EffectId::BANE_NIGHTMARE,
                StatusFlags::DEBUFF_IMMUNE | StatusFlags::STUNNED,
                true
            ),
            StatusFlags::STUNNED
        );
        assert_eq!(
            run(
                EffectId::BANE_NIGHTMARE,
                StatusFlags::DEBUFF_IMMUNE | StatusFlags::STUNNED,
                false
            ),
            0
        );
        // Allied Shard Savage Roar never claims FEARED effective controls.
        assert_eq!(
            run(
                EffectId::LONE_DRUID_SAVAGE_ROAR_FEAR,
                StatusFlags::FEARED,
                true
            ),
            0
        );
    }

    #[test]
    fn reveal_modifiers_cover_742a_zuus_and_truesight_variants() {
        for key in [
            "modifier_zuus_thundergodswrath_vision_thinker",
            "modifier_zuus_lightningbolt_vision_thinker",
            "modifier_truesight_all",
            "modifier_truesight_aura",
            "modifier_crystal_ball_truesight_aura",
            "modifier_ringmaster_crystal_ball_truesight",
            "modifier_seer_stone_truesight",
            "modifier_phantom_assassin_blur_revealed",
            "modifier_pudge_meat_hook_reveal",
            "modifier_orb_of_revelations_reveal",
        ] {
            assert!(
                is_reveal_modifier(key),
                "{key} must count as an enemy reveal modifier"
            );
        }
    }
}
