//! What each Source modifier does to the stats of its wearer: by the stat table of the effect it
//! names, by the item or neutral ability that laid it, or by a hand-written rule.

use dotaoss_core::{
    BreakPolicy, ImmunityPolicy, Lv, ModFlags, ModifierKind, NeutralAbility, Odds, StackPolicy,
    StatDelta, percent_to_bp, rules, stat_points,
};
use dotaoss_proto::{AbilityId, EffectId, Fixed, HeroId, ItemId, Talents, UnitKind};
use rustc_hash::FxHashMap;

use super::{ActiveStats, ModifierContext, Sum, at_hero_level, resist_both};
use crate::catalogue::catalogue;
use crate::fields::told_amount;
use crate::modifiers::is_borne_by_its_giver;

/// The hero behind a modifier: what its values hang on besides their rank.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CasterFacts {
    pub hero: HeroId,
    pub talents: Talents,
    pub level: u8,
    pub scepter: bool,
    pub shard: bool,
}

impl CasterFacts {
    fn learned(&self, key: &str) -> bool {
        dotaoss_core::has_talent_key_of(self.hero, self.talents, key)
    }

    /// Whether the hero has what adds a bonus to a value.
    pub(crate) fn holds(&self, grantor: dotaoss_core::BonusRef) -> bool {
        match grantor {
            dotaoss_core::BonusRef::Talent { key, .. } => self.learned(key),
            dotaoss_core::BonusRef::Scepter => self.scepter,
            dotaoss_core::BonusRef::Shard => self.shard,
            _ => false,
        }
    }
}

/// Timing, rank and stack data from the live modifier table.
#[derive(Clone, Copy, Default)]
pub(crate) struct StatModifier<'a> {
    pub name: &'a str,
    /// What its name tells, when that is at hand.
    pub change: Option<NamedChange>,
    pub level: u8,
    pub stacks: u32,
    pub source_damage: Option<i32>,
    /// Ticks since it was put on.
    pub elapsed: u32,
    pub ticks_left: Option<u32>,
    pub ticks_total: Option<u32>,
    pub inflictor: Option<dotaoss_proto::Inflictor>,
    pub source_tower_tier: Option<usize>,
    /// What the hero that put it on brings to its values.
    pub caster: Option<CasterFacts>,
    /// Whether a summon of that hero's put it on, and not the hero.
    pub laid_by_summon: bool,
    pub tether_caster: Option<dotaoss_proto::EntityId>,
    pub self_cast: bool,
    pub aura: bool,
    /// Whether the aura/caster entity currently has `PASSIVES_DISABLED` (Break).
    pub caster_broken: bool,
    pub caster_ability_rank: Option<u8>,
    pub caster_team_is_enemy: bool,
    pub brew_stance: Option<i32>,
    /// The change of speed the modifier itself tells: in basis points, or in hundredths of a unit
    /// for the river's.
    pub told_pace: Option<i32>,
    /// The flat armor value the modifier itself reports (e.g. Wave of Terror stolen armor).
    pub told_armor: Option<i32>,
    /// How much of its own numbers it works with, in basis points, unless all of them.
    pub effectiveness: Option<i32>,
    /// The ticks the trap that laid it had charged for.
    pub charged: Option<u32>,
    /// Whether its wearer faces away from Axe, for a Battle Hunger.
    pub faces_away: bool,
    /// Whether a Dead in the Water victim is currently beyond chain length from an enemy anchor.
    pub anchor_dragging: bool,
    /// Distance in world units to Lich for Sinister Gaze hypnotic walk speed.
    pub sinister_gaze_dist: Option<i32>,
    /// The levels of the caster's Quas, Wex and Exort, for what Invoker lays.
    pub orb_levels: Option<[u8; 3]>,
}

/// The effects whose attack damage Dota leaves out of the bonus an entity tells.
const TOLD_BY_NO_ENTITY: [EffectId; 1] = [EffectId::JINGU_MASTERY_BUFF];

/// The Source modifiers the hand list below still works out itself, not from an effect's stat
/// table: each needs state a stat table cannot give (a speed floor, an unbounded or an uncapped
/// speed, a base range), a number the replay holds otherwise than the table reads it, or has no
/// effect of its own to name.
const HAND_LISTED: &[&str] = &[
    "modifier_muerta_dead_shot_fear",
    "modifier_naga_siren_eelskin",
    "modifier_death_prophet_spirit_siphon",
    "modifier_death_prophet_spirit_siphon_slow",
    "modifier_death_prophet_exorcism",
    "modifier_storm_spirit_electric_rave",
    "modifier_legion_commander_moment_of_courage_lifesteal",
    "modifier_dominated",
    "modifier_tidehunter_dead_in_the_water",
    "modifier_snapfire_mortimer_kisses",
    "modifier_lich_sinister_gaze",
    "modifier_largo_song_speed_burst_slowres",
    "modifier_warlock_golem_permanent_immolation",
    "modifier_invisible",
    "modifier_chen_zealot_creep",
    "modifier_bloodseeker_thirst",
    "modifier_necronomicon_archer_aura",
    "modifier_gyrocopter_afterburner",
    "modifier_earthshaker_enchant_totem",
    "modifier_kunkka_ghost_ship_damage_absorb",
    "modifier_path_movespeed",
    "modifier_chaos_knight_armageddon_charge",
    "modifier_chaos_knight_armageddon_formation",
    "modifier_monkey_king_fur_army_soldier",
    "modifier_templar_assassin_refraction_damage",
    "modifier_silver_edge_debuff",
    "modifier_alchemist_corrosive_weaponry_debuff",
    "modifier_item_meteor_hammer_burn",
    "modifier_satyr_trickster_purge",
    "modifier_troll_warlord_berserkers_rage",
    "modifier_enchantress_enchant_intrinsic_aura",
    "modifier_hoodwink_hunters_mark",
    "modifier_drow_ranger_multishot",
    "modifier_treant_super_bloom",
    "modifier_phoenix_sun_ray",
    "modifier_primal_beast_onslaught_movement_adjustable",
    "modifier_razor_plasma_field_slow",
    "modifier_venomancer_noxious_plague_secondary",
    "modifier_life_stealer_open_wounds_attack_speed_bonus",
    "modifier_lion_mana_drain",
    "modifier_hexxed",
    "modifier_nevermore_presence",
    "modifier_ghost_state",
    "modifier_item_ethereal_blade_ethereal",
    "modifier_item_crellas_crozier_active",
    "modifier_necrolyte_ghost_shroud_active",
    "modifier_riki_smoke_screen",
    "modifier_razor_eye_of_the_storm_armor",
    "modifier_underlord_portal_warp_channel",
    "modifier_tidehunter_leviathans_catch_stacks",
    "modifier_slark_saltwater_shiv_effect",
    "modifier_neutral_upgrade",
    "modifier_elder_titan_ancestral_spirit_buff",
    "modifier_elder_titan_natural_order_armor",
    "modifier_elder_titan_natural_order_magic_resistance",
    "modifier_item_consecrated_wraps_speed_buff",
    "modifier_disperser_movespeed_buff",
    "modifier_item_disperser_movespeed_buff",
    "modifier_item_diffusal_blade_slow",
    "modifier_item_disperser_slow",
    "modifier_chaos_knight_armageddon",
    "modifier_night_stalker_hunter_in_the_night",
    "modifier_lina_fiery_soul",
    "dotaoss_lina_fiery_soul",
    "modifier_largo_song_speed_burst",
    "modifier_slark_shadow_dance_passive_regen",
    "modifier_nyx_assassin_scarab_metabolism",
    "modifier_death_prophet_witchcraft",
    "modifier_tower_armor_bonus",
    "modifier_tower_aura_bonus",
    "modifier_flagbearer_creep_aura_effect",
    "modifier_razor_unstable_current",
    "modifier_special_bonus_unique_beastmaster_5",
    "modifier_special_bonus_unique_beastmaster_5_aura",
    "modifier_courier_burst",
    "modifier_fountain_aura_buff",
    "modifier_rune_haste",
    "modifier_centaur_stampede",
    "modifier_rune_arcane",
    "modifier_dark_seer_surge",
    "modifier_windrunner_focusfire",
    "modifier_troll_warlord_switch_stance",
    "modifier_lycan_shapeshift",
    "modifier_lycan_wolf_bite",
    "modifier_lycan_shapeshift_speed",
    "modifier_kez_ravens_veil_blind",
    "modifier_bane_nightmare",
    "modifier_lion_voodoo",
    "modifier_shadow_shaman_voodoo",
    "modifier_item_polliwog_charm_buff",
    "modifier_underlord_portal_buff",
    "modifier_vengefulspirit_wave_of_terror_buff",
    "modifier_meepo_geomancy",
    "modifier_spirit_breaker_bull_rush_intrinsic",
];

/// What the values of a modifier hang on besides their rank: of the hero that put it on, or of the
/// wearer where the replay tells no such hero.
struct Grants<'a> {
    caster: Option<CasterFacts>,
    wearer: &'a dyn Fn(&str) -> bool,
    level: u8,
    scepter: bool,
    shard: bool,
}

impl Grants<'_> {
    fn learned(&self, key: &str) -> bool {
        self.caster
            .map_or_else(|| (self.wearer)(key), |caster| caster.learned(key))
    }
}

impl StatModifier<'_> {
    fn change(&self) -> NamedChange {
        self.change.unwrap_or_else(|| NamedChange::of(self.name))
    }

    pub(crate) fn mark(&self) -> Option<Mark> {
        self.change().mark
    }

    /// How much of an item's own numbers it works with.
    fn potency(&self) -> dotaoss_core::ItemPotency {
        self.effectiveness
            .and_then(|share| u16::try_from(share).ok())
            .map_or(
                dotaoss_core::ItemPotency::FULL,
                dotaoss_core::ItemPotency::from_bp,
            )
    }

    fn grants<'a>(&self, context: &ModifierContext<'a>) -> Grants<'a> {
        let (level, scepter, shard) = self
            .caster
            .map_or((context.level, context.scepter, context.shard), |caster| {
                (caster.level, caster.scepter, caster.shard)
            });
        Grants {
            caster: self.caster,
            wearer: context.learned,
            level,
            scepter,
            shard,
        }
    }
}

/// The modifiers the rules ask after by name: passives whose modifiers tell nothing of what they do,
/// and forms that change what something else does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mark {
    Aggrandize,
    BrewedUp,
    BrightSpeed,
    Colossal,
    DragonForm,
    EbbAndFlow,
    Equilibrium,
    GhoulFrenzy,
    Horsepower,
    Illusion,
    Insurmountable,
    IntrinsicEdge,
    Invisible,
    KezKatana,
    KezSai,
    Metamorphosis,
    Overclocking,
    Shapeshift,
    SolidCore,
    SpiritForm,
    Tether,
    TetherHaste,
    Trample,
    TreeGrab,
    UnstableCurrent,
    Vendetta,
    VendettaFast,
    WolfBite,
}

impl Mark {
    fn of(name: &str) -> Option<Self> {
        Some(match name {
            "modifier_dark_seer_aggrandize" => Self::Aggrandize,
            "modifier_brewmaster_drunken_brawler_brewed_up" => Self::BrewedUp,
            "modifier_keeper_of_the_light_bright_speed" => Self::BrightSpeed,
            "modifier_primal_beast_colossal" => Self::Colossal,
            "modifier_dragon_knight_dragon_form" => Self::DragonForm,
            "modifier_morphling_ebb_and_flow_intrinsic" => Self::EbbAndFlow,
            "modifier_obsidian_destroyer_equilibrium" => Self::Equilibrium,
            "modifier_life_stealer_ghoul_frenzy" => Self::GhoulFrenzy,
            "modifier_centaur_horsepower" => Self::Horsepower,
            "modifier_illusion" => Self::Illusion,
            "modifier_tiny_insurmountable" => Self::Insurmountable,
            "modifier_void_spirit_intrinsic_edge" => Self::IntrinsicEdge,
            "modifier_invisible" => Self::Invisible,
            "modifier_kez_katana" => Self::KezKatana,
            "modifier_kez_sai" => Self::KezSai,
            "modifier_terrorblade_metamorphosis" => Self::Metamorphosis,
            "modifier_rattletrap_overclocking" => Self::Overclocking,
            "modifier_lycan_shapeshift" => Self::Shapeshift,
            "modifier_magnataur_solid_core" => Self::SolidCore,
            "modifier_keeper_of_the_light_spirit_form" => Self::SpiritForm,
            "modifier_wisp_tether" => Self::Tether,
            "modifier_wisp_tether_haste" => Self::TetherHaste,
            "modifier_primal_beast_trample" => Self::Trample,
            "modifier_tiny_tree_grab" => Self::TreeGrab,
            "modifier_razor_unstable_current" => Self::UnstableCurrent,
            "modifier_nyx_assassin_vendetta" => Self::Vendetta,
            "modifier_nyx_assassin_vendetta_fast" => Self::VendettaFast,
            "modifier_lycan_wolf_bite" => Self::WolfBite,
            _ => return None,
        })
    }
}

/// Which [`Mark`]s a unit wears.
#[derive(Clone, Copy)]
pub(super) struct Marks(u32);

impl Marks {
    pub(super) fn of(modifiers: &[StatModifier<'_>]) -> Self {
        let worn = modifiers.iter().filter_map(StatModifier::mark);
        Self(worn.fold(0, |marks, mark| marks | 1 << mark as u32))
    }

    pub(super) fn has(self, mark: Mark) -> bool {
        self.0 & 1 << mark as u32 != 0
    }
}

/// What the name of a Source modifier tells of the change it makes, the same whoever wears it:
/// worked out once a name, and not for every modifier at every tick.
#[derive(Clone, Copy, Debug)]
pub(crate) struct NamedChange {
    /// The effects whose stat change it makes on whoever laid it, on a friend and on a foe.
    effects: [Option<EffectId>; 3],
    /// With how many stacks it starts to.
    least_stacks: u32,
    hand_listed: bool,
    pub(crate) mark: Option<Mark>,
}

impl NamedChange {
    pub(crate) fn of(name: &str) -> Self {
        let laid = [(true, false), (false, false), (false, true)];
        let changes_stats = |&effect: &EffectId| {
            stat_modifier_catalogue().contains_key(&effect)
                || dotaoss_core::effect_def(effect).is_some_and(|row| row.stat.is_some())
        };
        Self {
            effects: laid.map(|(by_itself, by_foe)| {
                effect_named(name, by_itself, by_foe).filter(changes_stats)
            }),
            // It hides him by a tree from its first stack on, and speeds him up with the second.
            least_stacks: match name {
                "modifier_treant_natures_guise_tree_walking" => 2,
                _ => 0,
            },
            hand_listed: HAND_LISTED.contains(&name),
            mark: Mark::of(name),
        }
    }

    /// Whether a modifier of this name leaves every stat as it is, as most of them do.
    pub(crate) fn changes_nothing(&self) -> bool {
        self.effects == [None; 3] && !self.hand_listed && self.mark.is_none()
    }
}

/// The effect whose stat change a Source modifier makes: the one it names, but for the few that
/// are one modifier in Dota and several effects here, or the other way round.
fn effect_named(name: &str, by_itself: bool, by_foe: bool) -> Option<EffectId> {
    let name = match name {
        // Dota burns the enemies Scorched Earth reaches with the modifier that hastens Doom.
        "modifier_doom_bringer_scorched_earth_effect" if !by_itself => return None,
        // Viper's Scepter Nethertoxin aura stays on Viper to ramp Corrosive Skin without slowing him.
        "modifier_viper_nethertoxin" if by_itself => return None,
        "modifier_spectre_spectral_dagger_in_path" if by_itself => {
            "modifier_spectre_spectral_dagger_haste"
        }
        "modifier_bounty_hunter_wind_walk_ally" => "modifier_bounty_hunter_wind_walk",
        // Dota lays one modifier on friend and foe alike, and it slows the foe alone.
        "modifier_shadow_demon_purge_slow" if !by_foe => return None,
        // Source 2 applies modifier_bex_eldritch_grasp on enemy victims too; latch carries the slow.
        "modifier_bex_eldritch_grasp" if by_foe => "modifier_bex_eldritch_grasp_latch",
        // Whoever faces Medusa wears both, and is slowed by one of them.
        "modifier_medusa_stone_gaze_facing" => return None,
        "modifier_medusa_stone_gaze_slow" => "modifier_medusa_stone_gaze_facing",
        // The intrinsic one tells what all of its hastes come to.
        "modifier_spirit_breaker_bull_rush" => return None,
        // The orb learned, not one of those that circle him.
        "modifier_invoker_quas_intrinsic"
        | "modifier_invoker_wex_intrinsic"
        | "modifier_invoker_exort_intrinsic" => return None,
        // It counts the others, which slow one by one.
        "modifier_furion_curse_of_the_forest" => return None,
        "modifier_furion_curse_of_the_forest_instance" => "modifier_furion_curse_of_the_forest",
        name => name,
    };
    let shown = catalogue().effects_by_key.get(name);
    // No view tells of a hidden one, but what it does to its wearer shows.
    let effect = shown.or_else(|| catalogue().hidden_effects_by_key.get(name));
    effect
        .copied()
        .filter(|&effect| !(by_itself && is_borne_by_its_giver(effect)))
}

/// Whether an effect is of one of Invoker's orbs. Dota has a modifier for each that circles him, and
/// DotaOSS one that counts them.
fn is_an_orb(effect: EffectId) -> bool {
    matches!(
        effect,
        EffectId::INVOKER_QUAS_INSTANCE
            | EffectId::INVOKER_WEX_INSTANCE
            | EffectId::INVOKER_EXORT_INSTANCE
    )
}

/// Whether a modifier lies on its wearer and does nothing: a passive's own while the wearer is
/// broken, or one its debuff immunity holds off.
fn held_back(
    row: &dotaoss_core::EffectDef,
    modifier: &StatModifier<'_>,
    context: &ModifierContext<'_>,
) -> bool {
    if context.broken && row.break_policy == BreakPolicy::SuppressEffect {
        return true;
    }
    if modifier.aura
        && modifier.caster_broken
        && matches!(
            modifier.inflictor,
            Some(dotaoss_proto::Inflictor::Ability(ability))
                if dotaoss_core::passive_policy::is_breakable(ability)
        )
    {
        return true;
    }
    context.debuff_immune
        && match row.immunity {
            ImmunityPolicy::Pierces | ImmunityPolicy::StatesHeldOff => false,
            ImmunityPolicy::HeldOff => true,
            ImmunityPolicy::AsInflictor => {
                row.harmful
                    && modifier.caster_team_is_enemy
                    && !matches!(
                        modifier.inflictor,
                        Some(dotaoss_proto::Inflictor::Ability(ability))
                            if dotaoss_core::ability_def(ability)
                                .is_some_and(|def| def.pierces != dotaoss_core::Pierces::No)
                    )
            }
        }
}

/// The laying in the form its effect is worn in, for an effect whose form the replay tells.
fn in_known_form<'a>(
    effect: EffectId,
    laying: dotaoss_core::Laying<'a>,
    modifier: &StatModifier<'_>,
    context: &ModifierContext<'_>,
) -> Option<dotaoss_core::Laying<'a>> {
    use dotaoss_core::heroes::{
        abaddon::stats::MistCoilForm,
        brewmaster::stats::{DrunkenBrawlerForm, LiquidCourageForm},
        centaur::stats::CartForm,
        clinkz::stats::StrafeForm,
        dawnbreaker::stats::{CelestialHammerForm, StarbreakerForm},
        dazzle::stats::WeaveForm,
        drow_ranger::stats::PrecisionAuraForm,
        furion::stats::CurseForm,
        lone_druid::stats::{SavageRoarForm, SpiritLinkForm},
        luna::stats::LunarBlessingForm,
        mirana::stats::MoonlightForm,
        obsidian_destroyer::stats::PrisonForm,
        ogre_magi::stats::BloodlustForm,
        oracle::stats::RainOfDestinyForm,
        rattletrap::stats::JetpackForm,
        snapfire::stats::ScatterblastForm,
        terrorblade::stats::DarkUnityForm,
        undying::stats::DeathlustForm,
        warlock::stats::ShadowWordForm,
        winter_wyvern::stats::ArcticBurnForm,
    };
    use dotaoss_core::item_stats::PhaseBootsForm;
    let own = modifier.self_cast;
    let ally = !modifier.caster_team_is_enemy;
    let hero = context.kind == UnitKind::Hero;
    // The number of the form that holds, of the two an effect has.
    let either = |holds: bool, form: dotaoss_core::Laying<'a>, other: dotaoss_core::Laying<'a>| {
        if holds { form } else { other }
    };
    let of_side = |allied, hostile| either(ally, allied, hostile);
    let of_wearer = |owners, others| either(own, owners, others);
    Some(match effect {
        EffectId::PHASE_BOOTS_ACTIVE
        | EffectId::UNHOLY_STRENGTH
        | EffectId::BERSERKERS_SABATONS_ACTIVE => either(
            !context.counts_as_melee,
            laying.with_form(PhaseBootsForm::Ranged),
            laying.with_form(PhaseBootsForm::Melee),
        ),
        EffectId::CENTAUR_CART => either(
            context.launches_missile,
            laying.with_form(CartForm::RangedPassenger),
            laying.with_form(CartForm::MeleePassenger),
        ),
        EffectId::BLOODLUST => of_wearer(
            laying.with_form(BloodlustForm::Own),
            laying.with_form(BloodlustForm::Ally),
        ),
        EffectId::LUNAR_BLESSING => of_wearer(
            laying.with_form(LunarBlessingForm::Own),
            laying.with_form(LunarBlessingForm::Ally),
        ),
        EffectId::MOONLIGHT_SHADOW => of_wearer(
            laying.with_form(MoonlightForm::Own),
            laying.with_form(MoonlightForm::Ally),
        ),
        EffectId::PRECISION_AURA_BUFF => of_wearer(
            laying.with_form(PrecisionAuraForm::Owner),
            laying.with_form(PrecisionAuraForm::Ally),
        ),
        EffectId::TOMBSTONE_ZOMBIE_DEATHLUST => laying.with_form(DeathlustForm::Chill),
        EffectId::PUGNA_DECREPIFY => of_side(
            laying.with_form(dotaoss_core::heroes::pugna::stats::DecrepifyForm::Ally),
            laying.with_form(dotaoss_core::heroes::pugna::stats::DecrepifyForm::Enemy),
        ),
        EffectId::MIST_COIL_EFFECT => of_side(
            laying.with_form(MistCoilForm::Ally),
            laying.with_form(MistCoilForm::Enemy),
        ),
        EffectId::CELESTIAL_HAMMER_BURN => of_side(
            laying.with_form(CelestialHammerForm::Ally),
            laying.with_form(CelestialHammerForm::Enemy),
        ),
        EffectId::INNATE_WEAVE_ARMOR => of_side(
            laying.with_form(WeaveForm::Ally),
            laying.with_form(WeaveForm::Enemy),
        ),
        EffectId::ASTRAL_IMPRISONMENT_PRISON => of_side(
            laying.with_form(PrisonForm::Ally),
            laying.with_form(PrisonForm::Enemy),
        ),
        EffectId::ORACLE_RAIN_OF_DESTINY => of_side(
            laying.with_form(RainOfDestinyForm::Ally),
            laying.with_form(RainOfDestinyForm::Enemy),
        ),
        EffectId::SHADOW_WORD => laying.with_form(ShadowWordForm::on(ally)),
        EffectId::ARCTIC_BURN_FLIGHT => {
            laying.with_form(ArcticBurnForm::of_scepter(modifier.grants(context).scepter))
        }
        EffectId::LONE_DRUID_SPIRIT_LINK_SPEED => either(
            hero,
            laying.with_form(SpiritLinkForm::Druid),
            laying.with_form(SpiritLinkForm::Bear),
        ),
        EffectId::LONE_DRUID_SAVAGE_ROAR_FEAR => of_side(
            laying.with_form(SavageRoarForm::ShardHaste),
            either(
                modifier.laid_by_summon,
                laying.with_form(SavageRoarForm::BearFear),
                laying.with_form(SavageRoarForm::DruidFear),
            ),
        ),
        EffectId::CURSE_OF_THE_FOREST => either(
            modifier.laid_by_summon,
            laying.with_form(CurseForm::Treant),
            laying.with_form(CurseForm::Prophet),
        ),
        EffectId::CLINKZ_STRAFE => {
            let clinkz = laying.with_form(StrafeForm::Clinkz);
            let speed = dotaoss_core::effect_stat(effect, &clinkz)?
                .delta
                .attack_speed;
            either(
                hero,
                clinkz,
                laying
                    .with_form(StrafeForm::Archer)
                    .with_stacks(speed.max(0) as u16),
            )
        }
        EffectId::JETPACK => either(
            context.overclocked,
            laying.with_form(JetpackForm::Overclocked),
            laying.with_form(JetpackForm::Plain),
        ),
        // An illusion away from its caster lies dormant.
        EffectId::DARK_UNITY => laying.with_form(DarkUnityForm::Near),
        // How near the blast was, and whether the swing met its floor, the replay does not tell:
        // each is told in its lesser form.
        EffectId::SNAPFIRE_SCATTERBLAST_SLOW => laying.with_form(ScatterblastForm::Far),
        EffectId::STARBREAKER_CASTER => laying.with_form(StarbreakerForm::Slowed),
        EffectId::DRUNKEN_BRAWLER => laying.with_form(DrunkenBrawlerForm::stance(
            u8::try_from(modifier.brew_stance?).ok()?,
            context.brewed_up,
        )),
        // The other form differs in its regeneration alone, which the replay itself tells.
        EffectId::LIQUID_COURAGE => laying.with_form(LiquidCourageForm::Triggered),
        _ => return None,
    })
}

fn resolve_catalogued(
    candidates: &[CataloguedModifier],
    modifier: &StatModifier<'_>,
) -> CataloguedModifier {
    let source_item = match modifier.inflictor {
        Some(dotaoss_proto::Inflictor::Item(item)) => Some(item),
        _ => None,
    };
    let source_ability = match modifier.inflictor {
        Some(dotaoss_proto::Inflictor::Ability(ability)) => NeutralAbility::of(ability),
        _ => None,
    };
    let mut fitting = candidates
        .iter()
        .filter(|candidate| candidate.is_for(modifier.self_cast));
    *fitting
        .clone()
        .find(|candidate| match candidate {
            CataloguedModifier::Item(item, _)
            | CataloguedModifier::Hit(item)
            | CataloguedModifier::MagicCut(item)
            | CataloguedModifier::Active(item) => source_item == Some(*item),
            CataloguedModifier::Neutral(ability) => source_ability == Some(*ability),
        })
        .or_else(|| fitting.next())
        .or_else(|| candidates.first())
        .expect("catalogued modifier has a source")
}

impl ActiveStats {
    fn set_pace_base(&mut self, speed: i32) {
        self.pace_base = Some(self.pace_base.map_or(speed, |had| had.min(speed)));
    }

    pub(super) fn record_buff_families(
        &mut self,
        modifiers: &[StatModifier<'_>],
        context: &ModifierContext<'_>,
    ) {
        for modifier in modifiers {
            let change = modifier.change();
            let [on_itself, on_a_friend, on_a_foe] = change.effects;
            let effect = if modifier.self_cast {
                on_itself
            } else if modifier.caster_team_is_enemy {
                on_a_foe
            } else {
                on_a_friend
            };
            let Some(effect) = effect.filter(|_| modifier.stacks >= change.least_stacks) else {
                continue;
            };
            let Some(candidates) = stat_modifier_catalogue().get(&effect) else {
                continue;
            };
            let choice = resolve_catalogued(candidates, modifier);
            if context.debuff_immune && modifier.caster_team_is_enemy && !choice.pierces_immunity()
            {
                continue;
            }
            let CataloguedModifier::Item(item, index) = choice else {
                continue;
            };
            let template = &dotaoss_core::ITEMS[usize::from(item.0)].modifiers[usize::from(index)];
            let Some(family) = template.buff_family else {
                continue;
            };
            let rank = (template.priority, item.0, index);
            if let Some((_, best)) = self.buff_families.iter_mut().find(|(f, _)| *f == family) {
                if rank > *best {
                    *best = rank;
                }
            } else {
                self.buff_families.push((family, rank));
            }
        }
        // Nyx Assassin's Burrow raises Scarab Metabolism's flat move-speed multiplier to 3x
        // before percentage speed modifiers apply (matching `scarab_metabolism_multiplier`).
        if !self.illusion
            && !context.broken
            && modifiers
                .iter()
                .any(|m| m.name == "modifier_nyx_assassin_burrow")
            && modifiers
                .iter()
                .any(|m| m.name == "modifier_nyx_assassin_scarab_metabolism")
        {
            use dotaoss_core::heroes::nyx_assassin::data::{
                NYX_ASSASSIN_BURROW_V as BURROW,
                NYX_ASSASSIN_SCARAB_METABOLISM_V as SCARAB_METABOLISM,
            };
            let talent_mult = SCARAB_METABOLISM
                .multiplier
                .value
                .talented(0, context.learned)
                .trunc()
                .max(1);
            let burrow_mult = BURROW.scarab_metabolism_multiplier.first().int().max(1);
            let extra_mult = burrow_mult.saturating_sub(talent_mult);
            if extra_mult > 0 {
                let base = at_hero_level(
                    SCARAB_METABOLISM.bonus_movement_speed.value,
                    context.level,
                    context.learned,
                ) / 1_000;
                self.pace_flat += base * extra_mult;
            }
        }
    }

    pub(super) fn finish_laid(&mut self) {
        if self.laid_blight_armor > Fixed::ZERO {
            self.add_armor(-self.laid_blight_armor);
        }
        if self.laid_move_slow_bp > 0 {
            self.pace_slow += -self.laid_move_slow_bp;
        }
        if self.laid_attack_slow_pct > 0 {
            if self.laid_attack_slow_is_enemy {
                self.enemy_as_pct_slow = self
                    .enemy_as_pct_slow
                    .saturating_add(self.laid_attack_slow_pct);
            } else {
                self.attack_speed_pct -= self.laid_attack_slow_pct;
            }
        }
        if self.plasma_field_slow_pct > 0 {
            self.pace_slow += -(self.plasma_field_slow_pct * 100);
        }
    }

    pub(super) fn add_modifier(
        &mut self,
        modifier: StatModifier<'_>,
        context: &ModifierContext<'_>,
    ) {
        let hero = context.kind == UnitKind::Hero;
        if context.debuff_immune
            && modifier.caster_team_is_enemy
            && matches!(
                modifier.name,
                "modifier_ogre_seal_pup_disapproval"
                    | "modifier_visage_grave_chill_debuff"
                    | "modifier_mud_golem_rock_destroy"
                    | "modifier_elder_titan_natural_order_armor"
                    | "modifier_elder_titan_natural_order_magic_resistance"
            )
        {
            return;
        }
        let change = modifier.change();
        let [on_itself, on_a_friend, on_a_foe] = change.effects;
        let effect = if modifier.self_cast {
            on_itself
        } else if modifier.caster_team_is_enemy {
            on_a_foe
        } else {
            on_a_friend
        };
        let effect = effect.filter(|_| modifier.stacks >= change.least_stacks);
        let row = effect.and_then(dotaoss_core::effect_def);
        let by_effect = row.and_then(|row| stat_modifier_catalogue().get(&row.id));
        if let Some(row) = row
            && (by_effect.is_some() || row.stat.is_some())
        {
            let alone = !matches!(
                row.stack_policy(),
                StackPolicy::Multiple | StackPolicy::PerSource | StackPolicy::PerInflictor
            ) && !is_an_orb(row.id)
                // Dota lays one for each blow, where DotaOSS counts the blows.
                && row.id != EffectId::TOMBSTONE_ZOMBIE_DEATHLUST
                // The druid and his bear roar together, and each hastens whom it frightens.
                && row.id != EffectId::LONE_DRUID_SAVAGE_ROAR_FEAR
                // Each Proximity Mine applies an independent magic-resistance debuff.
                && row.id != EffectId::PROXIMITY_MINE_BURN;
            if alone && self.applied.contains(&row.id) {
                return;
            }
            self.applied.push(row.id);
        }
        if let Some(candidates) = by_effect {
            let choice = resolve_catalogued(candidates, &modifier);
            if context.debuff_immune && modifier.caster_team_is_enemy && !choice.pierces_immunity()
            {
                return;
            }
            match choice {
                CataloguedModifier::Item(item, index) => {
                    let amount = if dotaoss_core::potency_scaled_buff(item) {
                        if modifier.level > 1 || modifier.caster_ability_rank.is_some_and(|r| r > 1)
                        {
                            super::curio_potency()
                        } else {
                            100
                        }
                    } else {
                        modifier.stacks.min(i16::MAX as u32) as i32
                    };
                    let kind = ModifierKind::ItemBuff {
                        item,
                        index,
                        amount,
                        since: 0,
                    };
                    let template = dotaoss_core::item_modifier(kind)
                        .expect("catalogued item modifier has a template");
                    if let Some(family) = template.buff_family
                        && self.buff_families.iter().any(|&(f, best)| {
                            f == family && best > (template.priority, item.0, index)
                        })
                    {
                        return;
                    }
                    let timing = modifier.ticks_left.zip(modifier.ticks_total);
                    self.unslowable |= template.flags.has(ModFlags::UNSLOWABLE)
                        || timing.is_some_and(|(left, total)| {
                            total.saturating_sub(left) < template.unslowable_ticks
                        });
                    self.unbounded |= template.flags.has(ModFlags::UNBOUNDED_SPEED);
                    if let Some(speed) = template.hex_movespeed {
                        self.set_pace_base(speed);
                    }
                    if let Some(delta) = template.delta {
                        self.add_delta(delta);
                    }
                    if let Some((buff, level)) = kind.stat_buff_for(!context.counts_as_melee) {
                        self.add_buff(
                            buff,
                            level,
                            hero,
                            timing.filter(|_| template.move_slow_fades()),
                        );
                    }
                }
                CataloguedModifier::Hit(item) => {
                    let hit = dotaoss_core::item_def(item)
                        .and_then(|def| def.on_attack)
                        .expect("catalogued attack debuff");
                    let potency = modifier.potency();
                    let armor = hit.armor.mul_ratio(
                        i32::from(potency.for_value(hit.armor_uses_potency).basis_points()),
                        rules::NOMINAL_BP,
                    );
                    self.laid_blight_armor = self.laid_blight_armor.max(armor.max(Fixed::ZERO));
                    let slow_bp = hit.slow_bp_at(!context.counts_as_melee, potency);
                    self.laid_move_slow_bp = self
                        .laid_move_slow_bp
                        .max(slow_bp.clamp(0, rules::NOMINAL_BP));
                    let attack_slow = hit.attack_slow_at(!context.counts_as_melee, potency);
                    if attack_slow > self.laid_attack_slow_pct {
                        self.laid_attack_slow_pct = attack_slow;
                        self.laid_attack_slow_is_enemy = modifier.caster_team_is_enemy;
                    } else if attack_slow > 0 && attack_slow == self.laid_attack_slow_pct {
                        self.laid_attack_slow_is_enemy |= modifier.caster_team_is_enemy;
                    }
                }
                CataloguedModifier::MagicCut(item) => {
                    let hit = dotaoss_core::item_def(item)
                        .and_then(|def| def.on_attack)
                        .expect("catalogued attack debuff");
                    self.add_delta(StatDelta {
                        magic_resist_pct: -hit.magic_resist_cut_pct_at(modifier.potency()) as i16,
                        ..StatDelta::ZERO
                    });
                }
                CataloguedModifier::Active(item) => {
                    use dotaoss_core::UseSpec;
                    let speed = dotaoss_core::item_def(item).map_or(0, |def| match def.effect {
                        // Glimmer Cape's speed is flat, and comes only once the initial fade has
                        // completed and while the wearer remains invisible/faded.
                        UseSpec::Invisibility(spec)
                            if spec.effect == EffectId::GLIMMER_CAPE_FADE =>
                        {
                            if modifier.elapsed >= spec.fade_ticks
                                && (context.hides || context.faded)
                            {
                                self.pace_flat += spec.move_pct;
                            }
                            0
                        }
                        UseSpec::Invisibility(spec) => spec.move_pct,
                        UseSpec::Smoke { move_pct, .. } => {
                            modifier.told_pace.map_or(move_pct, |told| told / 100)
                        }
                        UseSpec::Blink {
                            on_land: Some(dotaoss_core::BlinkLand::Swift { move_pct, .. }),
                            ..
                        } => move_pct,
                        UseSpec::Phase {
                            pct, ranged_pct, ..
                        } => {
                            if context.counts_as_melee {
                                pct
                            } else {
                                ranged_pct
                            }
                        }
                        _ => 0,
                    });
                    self.add_delta(StatDelta {
                        move_speed_bp: percent_to_bp(speed as i16),
                        ..StatDelta::ZERO
                    });
                }
                CataloguedModifier::Neutral(ability) => {
                    let breakable = match *ability.spell() {
                        dotaoss_core::Spell::Aura(spec) => spec.breakable,
                        dotaoss_core::Spell::Storm { breakable, .. }
                        | dotaoss_core::Spell::Block { breakable, .. } => breakable,
                        dotaoss_core::Spell::Intrinsic { aura, .. } => {
                            aura.is_some_and(|a| a.breakable)
                        }
                        _ => dotaoss_core::passive_policy::is_breakable(ability.id()),
                    };
                    if breakable
                        && (modifier.caster_broken || (modifier.self_cast && context.broken))
                    {
                        return;
                    }
                    if let Some(buff) = dotaoss_core::spell_buff(ability) {
                        self.add_buff(buff, modifier.level.max(1), hero, None);
                    }
                }
            }
        }
        if change.hand_listed {
            self.add_scripted_modifier(modifier, context);
        } else if by_effect.is_none()
            && let Some(row) = row
        {
            self.add_tabled(row, modifier, context);
        }
    }

    /// What a Source modifier does to its wearer, from the stat table of the effect it names:
    /// the one table the live server lays the effect with.
    fn add_tabled(
        &mut self,
        row: &dotaoss_core::EffectDef,
        modifier: StatModifier<'_>,
        context: &ModifierContext<'_>,
    ) {
        let effect = row.id;
        let Some(table) = row.stat else {
            return;
        };
        if held_back(row, &modifier, context) {
            return;
        }
        match effect {
            EffectId::DUST_OF_APPEARANCE if !context.hides => return,
            EffectId::BATTLE_HUNGER if !modifier.faces_away => return,
            // The Surge that draws it reaches allies immune to magic, and its trail no enemy who is.
            EffectId::DARK_SEER_SURGE_TRAIL if context.debuff_immune => return,
            _ => {}
        }
        let ability = match modifier.inflictor {
            Some(dotaoss_proto::Inflictor::Ability(ability)) => Some(ability),
            _ => None,
        };
        let rank = if modifier.level > 0 {
            modifier.level
        } else if let Some(rank) = modifier.caster_ability_rank {
            rank
        } else {
            ability.map_or(1, |ability| (context.ability_rank)(ability))
        };
        let grants = modifier.grants(context);
        let values = |value: &Lv, at: usize| {
            use dotaoss_core::heroes::invoker;
            // An invoked spell has no level of its own: each of its numbers goes by an orb's.
            let at = invoker::orb_of(value.value.level_key)
                .and_then(|orb| invoker::ORBS.iter().position(|&other| other == orb))
                .zip(modifier.orb_levels)
                .map_or(at, |(orb, levels)| usize::from(levels[orb].max(1) - 1));
            dotaoss_core::Dec::edda_at(value.value.ranks(), at, |rank| {
                value.held_at_hero_level(rank, grants.level, |grantor| match grantor {
                    dotaoss_core::BonusRef::Talent { key, .. } => grants.learned(key),
                    dotaoss_core::BonusRef::Scepter => grants.scepter,
                    dotaoss_core::BonusRef::Shard => grants.shard,
                    _ => false,
                })
            })
        };
        let mut laying = dotaoss_core::Laying::new(usize::from(rank.max(1) - 1), &values)
            .with_stacks(modifier.stacks.clamp(1, u32::from(u16::MAX)) as u16)
            .with_on_caster(modifier.self_cast)
            .with_caster_level(i32::from(grants.level))
            .with_wearer_mana(context.mana.0, context.mana.1)
            .with_age(modifier.elapsed, modifier.ticks_total.unwrap_or(0));
        match effect {
            // It slows by the health its wearer misses.
            EffectId::CHAKRAM_DEBUFF => {
                laying = laying.with_stacks(context.missing_health_pct);
            }
            // Source 2 leaves Swarm's stack count at zero; beetles bite on latch and every interval.
            EffectId::WEAVER_SWARM_DEBUFF if modifier.stacks == 0 => {
                let interval = laying
                    .value(&dotaoss_core::heroes::weaver::data::WEAVER_THE_SWARM_V.attack_rate)
                    .secs()
                    .ticks()
                    .max(1);
                let bites = 1 + modifier.elapsed / interval;
                laying = laying.with_stacks(bites.min(u32::from(u16::MAX)) as u16);
            }
            EffectId::PSIONIC_TRAP_SLOW => {
                let full =
                    &dotaoss_core::heroes::templar_assassin::data::TEMPLAR_ASSASSIN_PSIONIC_TRAP_V
                        .trap_max_charge_duration;
                let full = laying.value(full).secs().ticks();
                laying = laying.with_age(modifier.charged.unwrap_or(0).min(full), full);
            }
            _ => {}
        }
        laying = match dotaoss_core::effect_source(effect) {
            Some(dotaoss_core::EffectSource::Item(item)) => laying.with_item(item, rank.max(1), 1),
            Some(dotaoss_core::EffectSource::Neutral(ability)) => {
                laying.with_neutral(ability, rank.max(1))
            }
            None => match modifier.inflictor {
                Some(dotaoss_proto::Inflictor::Item(item)) => {
                    laying.with_item(item, rank.max(1), 1)
                }
                _ => laying,
            },
        };
        let laying = match in_known_form(effect, laying, &modifier, context) {
            Some(laying) => laying,
            None if dotaoss_core::depends_on_form(effect, &laying) => return,
            None => laying,
        };
        let mut stat = table(&laying);
        // A stack count of none is of an effect that does not stack, or of one waiting for its
        // first stack.
        if modifier.stacks == 0
            && !matches!(
                effect,
                EffectId::CLINKZ_STRAFE | EffectId::CHAKRAM_DEBUFF | EffectId::WEAVER_SWARM_DEBUFF
            )
            && !is_an_orb(effect)
            && row.stack_policy() != StackPolicy::Multiple
            && stat != table(&laying.with_stacks(2))
        {
            return;
        }
        match effect {
            // Its table gives one stack's worth beside what is left of all of them.
            EffectId::TAILWIND => stat.delta.move_speed_bp = 0,
            EffectId::MOONLIGHT_SHADOW if !context.faded => stat.delta.move_speed_bp = 0,
            // Armlet ramps bonus armor over its initial 0.6s; Sabatons scales slow resist by HP%.
            EffectId::UNHOLY_STRENGTH | EffectId::BERSERKERS_SABATONS_ACTIVE => {
                let item = match modifier.inflictor {
                    Some(dotaoss_proto::Inflictor::Item(item)) => item,
                    _ if effect == EffectId::BERSERKERS_SABATONS_ACTIVE
                        || modifier.name == "modifier_item_berserkers_sabatons_active" =>
                    {
                        ItemId::BERSERKERS_SABATONS
                    }
                    _ => ItemId::ARMLET,
                };
                stat.armor = dotaoss_core::unholy_strength_bonus_armor(
                    item,
                    modifier.elapsed.min(u32::from(u8::MAX)) as u8,
                );
                if item == ItemId::BERSERKERS_SABATONS && stat.slow_resist_bp > 0 {
                    let (hp, max_hp) = context.health;
                    let frac = if max_hp > Fixed::ZERO {
                        hp.max(Fixed::ZERO).min(max_hp) / max_hp.max(Fixed::ONE)
                    } else {
                        Fixed::ONE
                    };
                    stat.slow_resist_bp = (Fixed::from_int(stat.slow_resist_bp) * frac).to_int();
                }
                // Of Berserker's Sabatons an illusion gets no speed.
                if self.illusion {
                    stat.delta.move_speed_bp = 0;
                }
            }
            // Its table gives the first step.
            EffectId::OPEN_WOUNDS => {
                use dotaoss_core::heroes::life_stealer::data::LIFE_STEALER_OPEN_WOUNDS_V as WOUNDS;
                let step = (modifier.elapsed / rules::TICKS_PER_SECOND) as usize;
                stat.delta.move_speed_bp = WOUNDS.slow_steps.at(step).int() * 100;
            }
            // Its aura lays it anew every moment, and it tells how much it has grown to.
            EffectId::UPHEAVAL => {
                let slow = modifier.source_damage.unwrap_or(0).clamp(-100, 100);
                stat.delta.move_speed_bp = slow * -100;
            }
            EffectId::UPHEAVAL_ALLY => {
                stat.delta.attack_speed = stat_points(modifier.source_damage.unwrap_or(0));
            }
            // The passive lies on Brewmaster with no time of its own until damage triggers it.
            EffectId::LIQUID_COURAGE => {
                let Some(told) = modifier.told_pace.filter(|_| modifier.ticks_left.is_some())
                else {
                    return;
                };
                stat.delta.move_speed_bp = told;
            }
            // It tells what the attacks on its wearer have added.
            EffectId::POISON_TOUCH => {
                let added = modifier.told_pace.unwrap_or(0);
                stat.delta.move_speed_bp = stat.delta.move_speed_bp.saturating_add(added);
            }
            EffectId::PUGNA_DECREPIFY => {
                let amp = -i32::from(stat.delta.magic_resist_pct);
                self.ethereal_pct = self.ethereal_pct.max(amp);
                stat.delta.magic_resist_pct = 0;
            }
            EffectId::BRISTLEBACK_VISCOUS_NASAL_GOO => {
                use dotaoss_core::heroes::bristleback::data::BRISTLEBACK_VISCOUS_NASAL_GOO_V as GOO;
                let slow = laying.int(&GOO.base_move_slow) * 100;
                stat.delta.move_speed_bp = stat.delta.move_speed_bp.saturating_sub(slow);
                let armor = stat_points(laying.int(&GOO.base_armor) * 10);
                stat.delta.armor_tenths = stat.delta.armor_tenths.saturating_sub(armor);
            }
            _ => {
                if let Some(told) = modifier.told_pace {
                    stat.delta.move_speed_bp = told;
                    stat.pace = Fixed::ZERO;
                }
            }
        }
        if TOLD_BY_NO_ENTITY.contains(&effect) {
            let gained = i32::from(stat.delta.damage);
            self.damage.untold.add(gained, stat.delta.damage_bp);
        }
        self.add_stat(stat);
        self.add_rules(effect, &laying, context);
    }

    fn add_stat(&mut self, stat: dotaoss_core::EffectStat) {
        let delta = if stat.armor != Fixed::ZERO {
            StatDelta {
                armor_tenths: 0,
                ..stat.delta
            }
        } else {
            stat.delta
        };
        self.add_delta(delta);
        self.vision += i32::from(stat.vision);
        self.attack_speed_fraction += stat.attack_speed;
        self.slow_resist = resist_both(self.slow_resist, stat.slow_resist_bp);
        self.add_armor(if self.illusion {
            stat.armor.min(Fixed::ZERO)
        } else {
            stat.armor
        });
        self.pace_bonus_fraction += stat.pace.max(Fixed::ZERO);
        self.pace_slow_fraction += stat.pace.min(Fixed::ZERO);
        if stat.magic_resist_bp != 0 && (!self.illusion || stat.magic_resist_bp < 0) {
            self.magic_resist = resist_both(self.magic_resist, stat.magic_resist_bp);
        }
    }

    /// What an effect with a stat table does beyond the numbers a table holds.
    fn add_rules(
        &mut self,
        effect: EffectId,
        laying: &dotaoss_core::Laying<'_>,
        context: &ModifierContext<'_>,
    ) {
        use dotaoss_core::heroes::{
            alchemist::data::ALCHEMIST_CHEMICAL_RAGE_V as CHEMICAL_RAGE,
            broodmother::data::{
                BROODMOTHER_INSATIABLE_HUNGER_V as INSATIABLE_HUNGER,
                BROODMOTHER_SPIN_WEB_V as SPIN_WEB,
            },
            lycan::data::LYCAN_SUMMON_WOLVES_HIGHTAIL_V as HIGHTAIL,
            phantom_lancer::data::PHANTOM_LANCER_PHANTOM_EDGE_V as PHANTOM_RUSH,
            snapfire::data::SNAPFIRE_LIL_SHREDDER_V as LIL_SHREDDER,
            terrorblade::data::TERRORBLADE_METAMORPHOSIS_V as METAMORPHOSIS,
            tinker::data::TINKER_WARP_GRENADE_V as WARP_GRENADE,
            weaver::data::WEAVER_SHUKUCHI_V as SHUKUCHI,
        };
        self.move_rule = self
            .move_rule
            .and(dotaoss_core::move_speed::effect_move_rule(effect));
        match effect {
            EffectId::SPIN_WEB => self.unbounded |= laying.int(&SPIN_WEB.break_move_cap) > 0,
            EffectId::CHARGE_OF_DARKNESS => self.unbounded = true,
            EffectId::WEAVER_SHUKUCHI => {
                self.unslowable = true;
                self.floor = self.floor.max(laying.int(&SHUKUCHI.min_movespeed_override));
            }
            EffectId::RINGMASTER_ESCAPE_ACT => self.unslowable = true,
            EffectId::GYROSHELL => self.settled_pace = Some(Fixed::from_ratio(1, 1_000)),
            EffectId::PHANTOM_RUSH_BOOST => {
                self.pace_override = Some(laying.int(&PHANTOM_RUSH.bonus_speed));
            }
            EffectId::LYCAN_WOLF_HIGHTAIL => {
                self.floor = self.floor.max(laying.int(&HIGHTAIL.min_movespeed));
            }
            EffectId::OVERPOWER | EffectId::MARCI_UNLEASH_FLURRY => {
                self.uncapped_attack_speed = true;
            }
            EffectId::LION_FINGER_PUNCH => {
                self.base_range = Some(rules::FINGER_PUNCH_ATTACK_RANGE);
            }
            EffectId::TINKER_WARP_GRENADE => {
                self.range_cut_pct = laying.int(&WARP_GRENADE.range_reduction).clamp(0, 100);
            }
            EffectId::CHEMICAL_RAGE => {
                let cap = laying.value(&CHEMICAL_RAGE.base_attack_time).secs().0;
                self.bat_upper_bound = Some(self.bat_upper_bound.map_or(cap, |had| had.min(cap)));
            }
            EffectId::INSATIABLE_HUNGER => {
                let cut = laying.value(&INSATIABLE_HUNGER.bat_bonus).0.max(0) as u32;
                self.bat_hunger_cut = self.bat_hunger_cut.saturating_add(cut);
            }
            EffectId::METAMORPHOSIS => {
                let bat = laying.value(&METAMORPHOSIS.base_attack_time).0 as u32;
                if bat > 0 {
                    self.bat_override = Some(bat);
                }
            }
            EffectId::SNAPFIRE_LIL_SHREDDER_BUFF => {
                self.bat_override = Some(laying.value(&LIL_SHREDDER.base_attack_time).secs().0);
            }
            EffectId::LONE_DRUID_TRUE_FORM if !context.launches_missile => {
                self.range_cap = Some(150);
            }
            _ => {}
        }
    }

    // The Source 2 names identify scripted modifiers whose values live in the hero ability rows.
    pub(super) fn add_scripted_modifier(
        &mut self,
        modifier: StatModifier<'_>,
        context: &ModifierContext<'_>,
    ) {
        use dotaoss_core::heroes::{
            alchemist::data::ALCHEMIST_CORROSIVE_WEAPONRY_V as CORROSION,
            bloodseeker::data::BLOODSEEKER_THIRST_V as THIRST,
            chaos_knight::data::CHAOS_KNIGHT_ARMAGEDDON_V as ARMAGEDDON,
            chen::data::CHEN_ZEALOT_V as ZEALOT,
            dark_seer::data::DARK_SEER_SURGE_V as SURGE,
            death_prophet::data::{
                DEATH_PROPHET_SPIRIT_SIPHON_V as SPIRIT_SIPHON,
                DEATH_PROPHET_WITCHCRAFT_V as WITCHCRAFT,
            },
            drow_ranger::data::DROW_RANGER_MULTISHOT_V as MULTISHOT,
            elder_titan::data::ELDER_TITAN_NATURAL_ORDER_V as NATURAL_ORDER,
            enchantress::data::ENCHANTRESS_ENCHANT_V as ENCHANT,
            hoodwink::data::HOODWINK_HUNTERS_BOOMERANG_V as BOOMERANG,
            largo::data::LARGO_SONG_DOUBLE_TIME_V as DOUBLE_TIME,
            lich::data::LICH_SINISTER_GAZE_V as SINISTER_GAZE,
            life_stealer::data::LIFE_STEALER_OPEN_WOUNDS_V as OPEN_WOUNDS,
            lina::data::LINA_FIERY_SOUL_V as FIERY_SOUL,
            lion::data::LION_MANA_DRAIN_V as MANA_DRAIN,
            lycan::data::{LYCAN_SHAPESHIFT_V as SHAPESHIFT, LYCAN_WOLF_BITE_V as WOLF_BITE},
            monkey_king::data::MONKEY_KING_WUKONGS_COMMAND_V as WUKONGS_COMMAND,
            naga_siren::data::NAGA_SIREN_EELSKIN_V as EELSKIN,
            necrophos::data::NECROLYTE_GHOST_SHROUD_V as GHOST_SHROUD,
            night_stalker::data::NIGHT_STALKER_HUNTER_IN_THE_NIGHT_V as HUNTER_IN_THE_NIGHT,
            nyx_assassin::data::NYX_ASSASSIN_SCARAB_METABOLISM_V as SCARAB_METABOLISM,
            razor::data::{
                RAZOR_EYE_OF_THE_STORM_V as EYE, RAZOR_UNSTABLE_CURRENT_V as UNSTABLE_CURRENT,
            },
            riki::data::RIKI_SMOKE_SCREEN_V as SMOKE,
            shadow_fiend::data::NEVERMORE_DARK_LORD_V as DARK_LORD,
            shadow_shaman::data::SHADOW_SHAMAN_VOODOO_V as SHAMAN_VOODOO,
            slark::data::SLARK_SHADOW_DANCE_V as SHADOW_DANCE,
            storm_spirit::data::STORM_SPIRIT_OVERLOAD_V as OVERLOAD,
            templar_assassin::data::TEMPLAR_ASSASSIN_REFRACTION_V as REFRACTION,
            tidehunter::data::TIDEHUNTER_DEAD_IN_THE_WATER_V as DEAD_IN_THE_WATER,
            treant::data::TREANT_OVERGROWTH_V as OVERGROWTH,
            troll_warlord::data::{
                TROLL_WARLORD_BERSERKERS_RAGE_V as BERSERKERS_RAGE,
                TROLL_WARLORD_SWITCH_STANCE_V as SWITCH_STANCE,
            },
            venomancer::data::VENOMANCER_NOXIOUS_PLAGUE_V as NOXIOUS_PLAGUE,
            warlock::data::WARLOCK_RAIN_OF_CHAOS_V as RAIN_OF_CHAOS,
            windrunner::data::WINDRUNNER_FOCUSFIRE_V as FOCUS_FIRE,
        };
        let rank = |id| {
            usize::from(
                if modifier.level > 0 {
                    modifier.level
                } else if let Some(rank) = modifier.caster_ability_rank {
                    rank
                } else {
                    (context.ability_rank)(id)
                }
                .saturating_sub(1),
            )
        };
        let grants = modifier.grants(context);
        let grown = |key: &str| {
            grants.learned(key)
                || (key == "special_bonus_scepter" && grants.scepter)
                || (key == "special_bonus_shard" && grants.shard)
        };
        let value = |stat: &Lv, id| stat.value.talented(rank(id), grown);
        let hero_level_value = |stat: &Lv| at_hero_level(stat.value, grants.level, grown);
        let mut delta = StatDelta::ZERO;
        match modifier.name {
            "modifier_invisible"
                if modifier.self_cast
                    && !context.broken
                    && !self.cloak_speed
                    && modifier.inflictor
                        == Some(dotaoss_proto::Inflictor::Ability(
                            AbilityId::CLOAK_AND_DAGGER,
                        )) =>
            {
                self.cloak_speed = true;
                let speed = dotaoss_core::heroes::riki::numbers::CLOAK_AND_DAGGER_INVIS_MS_VALUE;
                delta.move_speed_bp = speed
                    .talented(rank(AbilityId::CLOAK_AND_DAGGER), context.learned)
                    .0
                    / 10;
            }
            "modifier_chen_zealot_creep" => {
                let Some(level) = modifier.caster.map(|caster| caster.level) else {
                    return;
                };
                let speed = ZEALOT.movement_speed_bonus.value;
                let mut milli = speed.at(0).0;
                for &(_, bonus) in speed.bonuses {
                    if let dotaoss_core::Bonus::HeroLevels { add, every: 1 } = bonus {
                        milli += add.0 * i32::from(level);
                    }
                }
                delta.move_speed = (milli / 1_000) as i16;
            }
            "modifier_bloodseeker_thirst" if modifier.self_cast && !context.broken => {
                // Source stacks expose the summed missing HP percentage points.
                let max = value(&THIRST.bonus_movement_speed, AbilityId::THIRST).0;
                let span = THIRST.min_bonus_pct.first().int() - THIRST.max_bonus_pct.first().int();
                let pace = i64::from(max) * i64::from(modifier.stacks) / (10 * i64::from(span));
                delta.move_speed_bp = pace.clamp(0, i64::from(i16::MAX)) as i32;
                self.unbounded = true;
            }
            "modifier_necronomicon_archer_aura" => {
                delta = dotaoss_core::necronomicon_archer_aura(
                    modifier.caster_ability_rank.unwrap_or(modifier.level),
                );
                // Heroes under it are seen to strike no faster.
                if context.kind == UnitKind::Hero {
                    delta.attack_speed = 0;
                }
            }
            "modifier_gyrocopter_afterburner" => {
                self.pace_flat += told_amount(Some(modifier.stacks));
            }
            "modifier_earthshaker_enchant_totem" => {
                self.attack_range += rules::ENCHANT_TOTEM_BONUS_RANGE;
            }
            "modifier_tidehunter_leviathans_catch_stacks" => {
                let (_, range, _) = dotaoss_core::leviathans_catch_bonuses(modifier.stacks);
                self.attack_range += range;
            }
            // On Slark himself, what it has stolen.
            "modifier_slark_saltwater_shiv_effect" => {
                if !modifier.self_cast && context.debuff_immune {
                    return;
                }
                let level = usize::from(modifier.level.max(1) - 1);
                let steals = rules::SALTWATER_SHIV_MS_STEAL;
                let stolen = steals[level.min(steals.len() - 1)];
                self.pace_flat += if modifier.self_cast { stolen } else { -stolen };
            }
            "modifier_neutral_upgrade" if modifier.self_cast => {
                let steps = modifier.stacks.min(rules::NEUTRAL_UPGRADE_CAP as u32) as i32;
                self.add_armor(Fixed::from_ratio(
                    rules::NEUTRAL_UPGRADE_ARMOR_HALVES * steps,
                    2,
                ));
                self.attack_speed += rules::NEUTRAL_UPGRADE_ATTACK_SPEED * steps;
            }
            "modifier_elder_titan_ancestral_spirit_buff"
                if modifier.self_cast
                    && modifier.inflictor
                        == Some(dotaoss_proto::Inflictor::Ability(
                            AbilityId::ANCESTRAL_SPIRIT,
                        )) =>
            {
                let level = rank(AbilityId::ANCESTRAL_SPIRIT);
                delta.move_speed_bp = modifier
                    .told_pace
                    .or_else(|| {
                        ancestral_spirit_speed_bonus(
                            modifier.source_damage?,
                            level,
                            context.learned,
                        )
                    })
                    .unwrap_or(0);
            }
            "modifier_elder_titan_natural_order_armor" if !modifier.caster_broken => {
                let cut = value(&NATURAL_ORDER.armor_reduction_pct, AbilityId::NATURAL_ORDER).int();
                self.base_armor_cut = self.base_armor_cut.max(Sum(cut));
            }
            "modifier_elder_titan_natural_order_magic_resistance" if !modifier.caster_broken => {
                self.base_magic_resist_cut = self.base_magic_resist_cut.max(
                    value(
                        &NATURAL_ORDER.magic_resistance_pct,
                        AbilityId::NATURAL_ORDER,
                    )
                    .int(),
                );
            }
            "modifier_item_consecrated_wraps_speed_buff" => {
                delta.move_speed_bp = percent_to_bp(
                    dotaoss_core::item_def(ItemId::CONSECRATED_WRAPS)
                        .and_then(|item| item.charge_barrier)
                        .map_or(0, |barrier| i16::from(barrier.move_speed_pct)),
                );
            }
            "modifier_disperser_movespeed_buff"
            | "modifier_item_disperser_movespeed_buff"
            | "modifier_item_diffusal_blade_slow"
            | "modifier_item_disperser_slow" => {
                let Some(dotaoss_proto::Inflictor::Item(item)) = modifier.inflictor else {
                    return;
                };
                let Some(dotaoss_core::UseSpec::Purge(spec)) =
                    dotaoss_core::item_def(item).map(|item| item.effect)
                else {
                    return;
                };
                let allied = modifier.name.ends_with("_buff");
                let (amount, rate) = if allied {
                    if item == ItemId::DISPERSER {
                        let slow_resist = dotaoss_core::item_def(ItemId::DISPERSER)
                            .map_or(0, |def| def.value_int("slow_resist"))
                            .clamp(0, 99);
                        self.slow_resist = resist_both(self.slow_resist, slow_resist * 100);
                    }
                    (spec.ally_speed_pct, spec.ally_rate)
                } else if context.debuff_immune {
                    return;
                } else {
                    (-100, spec.enemy_rate)
                };
                delta.move_speed_bp = percent_to_bp(dotaoss_core::decaying_step_pct(
                    amount,
                    rate,
                    modifier.ticks_left,
                    modifier.ticks_total,
                ) as i16);
            }
            "modifier_chaos_knight_armageddon" if !context.broken => {
                // The live modifier's stack count is the current flat speed bonus.
                let cap = hero_level_value(&ARMAGEDDON.max_bonus_speed) / 1_000;
                delta.move_speed = modifier.stacks.min(cap.max(0) as u32) as i16;
            }
            "modifier_night_stalker_hunter_in_the_night" if context.is_night && !context.broken => {
                delta.move_speed_bp =
                    hero_level_value(&HUNTER_IN_THE_NIGHT.bonus_movement_speed_pct_night) / 10;
                delta.attack_speed =
                    (hero_level_value(&HUNTER_IN_THE_NIGHT.bonus_attack_speed_night) / 1_000)
                        as i16;
                delta.status_resist_pct =
                    (hero_level_value(&HUNTER_IN_THE_NIGHT.bonus_status_resist_night) / 1_000)
                        as i16;
            }
            "modifier_lina_fiery_soul" | "dotaoss_lina_fiery_soul" if !context.broken => {
                // Dota holds them to the cap of the moment, which Supercharged raises.
                let stacks = modifier.stacks.min(100);
                delta.move_speed_bp = value(
                    &FIERY_SOUL.fiery_soul_move_speed_bonus,
                    AbilityId::FIERY_SOUL,
                )
                .0 * stacks as i32
                    / 10;
                delta.attack_speed = (value(
                    &FIERY_SOUL.fiery_soul_attack_speed_bonus,
                    AbilityId::FIERY_SOUL,
                )
                .trunc()
                    * stacks as i32) as i16;
            }
            // With a Scepter she steals from each she siphons, one modifier a victim.
            "modifier_death_prophet_spirit_siphon" => {
                delta.attack_speed =
                    value(&SPIRIT_SIPHON.attack_slow, AbilityId::SPIRIT_SIPHON).trunc() as i16;
            }
            "modifier_death_prophet_spirit_siphon_slow" => {
                delta.attack_speed =
                    -value(&SPIRIT_SIPHON.attack_slow, AbilityId::SPIRIT_SIPHON).trunc() as i16;
            }
            "modifier_death_prophet_exorcism" => {
                if dotaoss_core::heroes::death_prophet::numbers::EXORCISM_UNSLOWABLE_VALUE
                    .talented(rank(AbilityId::EXORCISM), grown)
                    .int()
                    > 0
                {
                    self.unslowable = true;
                }
            }
            "modifier_storm_spirit_electric_rave" if modifier.stacks > 0 => {
                delta.attack_speed = OVERLOAD
                    .shard_attack_speed_bonus
                    .value
                    .talented(0, |key| key == "special_bonus_shard")
                    .int() as i16;
            }
            "modifier_legion_commander_moment_of_courage_lifesteal" => {
                delta.attack_speed = 1_000;
            }
            "modifier_dominated" => {
                let item = match modifier.inflictor {
                    Some(dotaoss_proto::Inflictor::Item(ItemId::HELM_OF_THE_OVERLORD)) => {
                        ItemId::HELM_OF_THE_OVERLORD
                    }
                    _ => ItemId::HELM_OF_THE_DOMINATOR,
                };
                if let Some(def) = dotaoss_core::item_def(item) {
                    self.add_armor(Fixed::from_int(def.value_int("creep_bonus_armor")));
                }
            }
            "modifier_tidehunter_dead_in_the_water"
                if !context.debuff_immune && modifier.anchor_dragging =>
            {
                let cap = DEAD_IN_THE_WATER.max_movement_speed.first().int();
                self.most_pace = Some(self.most_pace.map_or(cap, |had| had.min(cap)));
            }
            "modifier_snapfire_mortimer_kisses" => {
                let pct = dotaoss_core::ability_def(AbilityId::MORTIMER_KISSES)
                    .map_or(1, |def| def.channel.move_speed_pct);
                if pct > 0 {
                    self.pace_share = Some(self.pace_share.map_or(pct, |had| had.min(pct)));
                }
            }
            "modifier_lich_sinister_gaze" if !context.debuff_immune => {
                if let Some(dist) = modifier.sinister_gaze_dist {
                    let dur = modifier
                        .ticks_total
                        .unwrap_or_else(|| {
                            value(&SINISTER_GAZE.channel_duration, AbilityId::SINISTER_GAZE)
                                .secs()
                                .ticks()
                        })
                        .max(1);
                    let dest_pct =
                        value(&SINISTER_GAZE.destination, AbilityId::SINISTER_GAZE).int();
                    let speed = ((i64::from(dist)
                        * i64::from(dest_pct)
                        * i64::from(rules::TICKS_PER_SECOND))
                        / (100 * i64::from(dur)))
                    .clamp(0, i64::from(i16::MAX)) as i32;
                    self.move_rule = self.move_rule.and(
                        dotaoss_core::MoveRule::absolute(speed)
                            .and(dotaoss_core::MoveRule::limit(speed)),
                    );
                }
            }
            "modifier_largo_song_speed_burst_slowres" => {
                let slow_resist = value(
                    &DOUBLE_TIME.slow_resistance,
                    AbilityId::LARGO_SONG_DOUBLE_TIME,
                )
                .int()
                .clamp(0, 99);
                self.slow_resist = resist_both(self.slow_resist, slow_resist * 100);
            }
            "modifier_warlock_golem_permanent_immolation" => {
                let slow_resist = RAIN_OF_CHAOS
                    .bonus_slow_resistance
                    .first()
                    .int()
                    .clamp(0, 99);
                self.slow_resist = resist_both(self.slow_resist, slow_resist * 100);
            }
            // Its table holds whole percents, and a talent makes this one a fraction.
            "modifier_largo_song_speed_burst" => {
                delta.move_speed_bp = value(
                    &DOUBLE_TIME.movespeed_bonus_burst,
                    AbilityId::LARGO_SONG_DOUBLE_TIME,
                )
                .0 / 10;
            }
            "modifier_slark_shadow_dance_passive_regen" if !context.broken => {
                delta.move_speed_bp =
                    value(&SHADOW_DANCE.bonus_movement_speed, AbilityId::SHADOW_DANCE).0 / 10;
            }
            "modifier_nyx_assassin_scarab_metabolism" if !context.broken => {
                let multiplier = SCARAB_METABOLISM
                    .multiplier
                    .value
                    .talented(0, context.learned)
                    .trunc();
                delta.move_speed = (hero_level_value(&SCARAB_METABOLISM.bonus_movement_speed)
                    / 1_000
                    * multiplier) as i16;
            }
            "modifier_death_prophet_witchcraft" if !context.broken => {
                delta.move_speed_bp = hero_level_value(&WITCHCRAFT.movement_speed_pct) / 10;
            }
            "modifier_tower_armor_bonus" | "modifier_tower_aura_bonus" => {
                let tier = modifier
                    .source_tower_tier
                    .unwrap_or(0)
                    .min(rules::TOWER_AURA_ARMOR.len() - 1);
                delta.armor_tenths = rules::TOWER_AURA_ARMOR[tier] as i16 * 10;
            }
            "modifier_flagbearer_creep_aura_effect" => {
                let steps = modifier.stacks.min(rules::FLAGBEARER_AURA_MAGIC_RESIST_CAP);
                delta.magic_resist_pct =
                    (rules::FLAGBEARER_AURA_MAGIC_RESIST_PCT * steps as i32) as i16;
                delta.hp_regen_hundredths = rules::FLAGBEARER_AURA_REGEN;
            }
            "modifier_razor_unstable_current" if !context.broken => {
                delta.move_speed_bp = hero_level_value(&UNSTABLE_CURRENT.movespeed_pct) / 10;
            }
            "modifier_special_bonus_unique_beastmaster_5"
            | "modifier_special_bonus_unique_beastmaster_5_aura"
                if !self.beastmaster_speed =>
            {
                // The talent and its aura can both appear on the same body.
                self.beastmaster_speed = true;
                delta.move_speed = 15;
            }
            "modifier_courier_burst" if context.kind == UnitKind::Courier => {
                delta.move_speed_bp = percent_to_bp(rules::COURIER_BURST_PCT as i16)
            }
            "modifier_fountain_aura_buff" if context.kind == UnitKind::Courier => {
                self.floor = self.floor.max(rules::COURIER_FOUNTAIN_SPEED)
            }
            "modifier_muerta_dead_shot_fear" => {
                self.unslowable = true;
            }
            // It counts her and those of her illusions that are near.
            "modifier_naga_siren_eelskin" if !context.broken => {
                let each = i64::from(hero_level_value(&EELSKIN.evasion_per_naga));
                let of_whole = i64::from(Odds::WHOLE) / 100_000;
                let parts = each.max(0) * i64::from(modifier.stacks) * of_whole;
                let evasion = Odds::parts(parts.min(i64::from(Odds::WHOLE)) as u32);
                self.evasion = self.evasion.or(evasion);
            }
            "modifier_rune_haste" => {
                self.floor = self.floor.max(dotaoss_core::HASTE_RUNE_SPEED);
            }
            "modifier_centaur_stampede" => {
                self.floor = self.floor.max(dotaoss_core::HASTE_RUNE_SPEED);
                self.unslowable = true;
            }
            "modifier_rune_arcane" => {
                self.cooldown_cut = dotaoss_core::diminishing_both(
                    self.cooldown_cut,
                    dotaoss_core::ARCANE_COOLDOWN_CUT_BP,
                );
                self.mana_cut =
                    dotaoss_core::diminishing_both(self.mana_cut, dotaoss_core::ARCANE_MANA_CUT_BP);
            }
            "modifier_dark_seer_surge" => {
                self.floor = self
                    .floor
                    .max(value(&SURGE.speed_boost, AbilityId::SURGE).trunc());
                self.unslowable = true;
            }
            "modifier_windrunner_focusfire" => {
                delta.attack_speed =
                    value(&FOCUS_FIRE.bonus_attack_speed, AbilityId::FOCUSFIRE).trunc() as i16;
                self.uncapped_attack_speed = true;
            }
            "modifier_troll_warlord_switch_stance" if context.troll_melee_stance => {
                self.bat_override = Some(SWITCH_STANCE.base_attack_time.first().secs().0);
                let cut = Fixed::from_int(SWITCH_STANCE.bonus_range.first().int());
                let fallback = Fixed::from_int(
                    dotaoss_core::heroes::troll_warlord::data::NPC_DOTA_HERO_TROLL_WARLORD
                        .attack_range,
                );
                let start = if context.base_range > Fixed::ZERO {
                    context.base_range
                } else {
                    fallback
                };
                self.base_range = Some(
                    (start - cut)
                        .max(Fixed::from_int(super::MELEE_FORM_BASE_RANGE))
                        .to_int(),
                );
            }
            "modifier_troll_warlord_berserkers_rage"
                if context.troll_melee_stance && !context.broken =>
            {
                delta.move_speed = value(
                    &BERSERKERS_RAGE.bonus_move_speed,
                    AbilityId::BERSERKERS_RAGE,
                )
                .trunc() as i16;
            }
            // Dota leaves it out of the bonus the entity tells.
            "modifier_templar_assassin_refraction_damage"
                if !self.illusion && modifier.stacks > 0 =>
            {
                let gained = value(&REFRACTION.bonus_damage, AbilityId::REFRACTION).trunc();
                self.damage.whole.add(gained, 0);
                self.damage.untold.add(gained, 0);
            }
            "modifier_monkey_king_fur_army_soldier" => {
                let speed = &WUKONGS_COMMAND.move_speed;
                self.pace_override = Some(value(speed, AbilityId::WUKONGS_COMMAND).trunc());
            }
            "modifier_treant_super_bloom" => {
                let speed = OVERGROWTH
                    .movement_speed
                    .value
                    .talented(0, |bonus| bonus == "special_bonus_scepter");
                self.settled_pace = Some(Fixed::from_int(speed.trunc()));
            }
            // Each carries its hero along at a speed of its own.
            "modifier_phoenix_sun_ray" => self.settled_pace = Some(Fixed::ZERO),
            "modifier_primal_beast_onslaught_movement_adjustable" => {
                self.settled_pace = Some(Fixed::from_ratio(1, 1_000));
            }
            "modifier_enchantress_enchant_intrinsic_aura" => {
                delta.attack_speed =
                    value(&ENCHANT.bonus_attackspeed, AbilityId::ENCHANT).trunc() as i16;
                delta.armor_tenths =
                    (value(&ENCHANT.bonus_armor, AbilityId::ENCHANT).trunc() * 10) as i16;
            }
            "modifier_hoodwink_hunters_mark" if !context.debuff_immune => {
                let slow = value(&BOOMERANG.slow_pct, AbilityId::HOODWINK_HUNTERS_BOOMERANG);
                delta.move_speed_bp = slow.trunc() * -100;
            }
            "modifier_drow_ranger_multishot" => {
                delta.move_speed_bp =
                    value(&MULTISHOT.multishot_movespeed, AbilityId::MULTISHOT).trunc() * -100;
            }
            "modifier_razor_plasma_field_slow" if !context.debuff_immune => {
                // Expanding and contracting rings do not stack; keep the strongest slow.
                self.plasma_field_slow_pct = self
                    .plasma_field_slow_pct
                    .max(modifier.stacks.min(100) as i32);
            }
            "modifier_venomancer_noxious_plague_secondary" if !context.debuff_immune => {
                let slow = value(&NOXIOUS_PLAGUE.movement_slow, AbilityId::NOXIOUS_PLAGUE);
                delta.move_speed_bp = slow.trunc() * -100;
            }
            "modifier_lycan_shapeshift" | "modifier_lycan_wolf_bite" => {
                self.base_range = Some(WOLF_BITE.attack_range.first().int());
                self.floor = self
                    .floor
                    .max(value(&SHAPESHIFT.speed, AbilityId::SHAPESHIFT).trunc());
                self.unslowable = true;
                self.unbounded = true;
                if context.is_night {
                    self.vision +=
                        value(&SHAPESHIFT.bonus_night_vision, AbilityId::SHAPESHIFT).trunc();
                }
            }
            "modifier_lycan_shapeshift_speed" => {
                self.floor = self
                    .floor
                    .max(value(&SHAPESHIFT.speed, AbilityId::SHAPESHIFT).trunc());
                self.unslowable = true;
                self.unbounded = true;
            }
            "modifier_path_movespeed" => {
                self.stream = Fixed::from_ratio(modifier.told_pace.unwrap_or(0), 100);
            }
            // The illusions that charge in line with him go as fast as he does.
            "modifier_chaos_knight_armageddon_charge"
            | "modifier_chaos_knight_armageddon_formation" => {
                self.pace_override = modifier.told_pace.map(|told| told / 100);
            }
            "modifier_silver_edge_debuff" if !context.debuff_immune => {
                if let Some(cap) = dotaoss_core::item_def(ItemId::SILVER_EDGE)
                    .map(|edge| edge.value_int("max_movement_speed"))
                {
                    self.most_pace = Some(self.most_pace.map_or(cap, |had| had.min(cap)));
                }
            }
            "modifier_alchemist_corrosive_weaponry_debuff" if !context.debuff_immune => {
                let slow_milli = value(&CORROSION.slow_per_stack, AbilityId::CORROSIVE_WEAPONRY).0;
                let slow_pct = (i64::from(slow_milli) * i64::from(modifier.stacks) / 1_000)
                    .clamp(0, 100) as i32;
                delta.move_speed_bp = -(slow_pct * 100);
                let dmg_milli = value(
                    &CORROSION.attack_dmg_per_stack,
                    AbilityId::CORROSIVE_WEAPONRY,
                )
                .0;
                let dmg_pct = (i64::from(dmg_milli) * i64::from(modifier.stacks) / 1_000)
                    .clamp(0, 100) as i32;
                delta.damage_bp = -(dmg_pct * 100);
            }
            "modifier_item_meteor_hammer_burn" if !context.debuff_immune => {
                let item = match modifier.inflictor {
                    Some(dotaoss_proto::Inflictor::Item(item)) => item,
                    _ => ItemId::METEOR_HAMMER,
                };
                let slow = dotaoss_core::item_def(item).map_or(0, |def| def.value_int("burn_slow"));
                delta.move_speed_bp = -slow * 100;
            }
            "modifier_satyr_trickster_purge" if !context.debuff_immune => {
                let dotaoss_core::Spell::Cast {
                    act:
                        dotaoss_core::Act::Purge {
                            start_pct, rate, ..
                        },
                    ..
                } = *NeutralAbility::Purge.spell()
                else {
                    return;
                };
                let slow = dotaoss_core::decaying_step_pct(
                    start_pct,
                    u8::try_from(rate).unwrap_or(1),
                    modifier.ticks_left,
                    modifier.ticks_total,
                );
                delta.move_speed_bp = -slow * 100;
            }
            "modifier_lion_mana_drain" => {
                let drawn = value(&MANA_DRAIN.movespeed, AbilityId::MANA_DRAIN).0 / 10;
                delta.move_speed_bp = if !modifier.caster_team_is_enemy {
                    drawn * MANA_DRAIN.ally_pct.first().int() / 100
                } else if context.debuff_immune {
                    0
                } else if context.out_of_mana {
                    -drawn - MANA_DRAIN.movespeed_bonus_when_empty_pct.first().int() * 100
                } else {
                    -drawn
                };
            }
            "modifier_life_stealer_open_wounds_attack_speed_bonus" => {
                let gained = value(&OPEN_WOUNDS.attack_speed_on_target, AbilityId::OPEN_WOUNDS);
                delta.attack_speed = gained.int() as i16;
            }
            // The hex of a Poison Touch. No script holds the number.
            "modifier_hexxed" if !context.debuff_immune => self.set_pace_base(100),
            "modifier_nevermore_presence" if !modifier.caster_broken => {
                let cut = |stat| value(stat, AbilityId::PRESENCE);
                let armor = cut(&DARK_LORD.presence_armor_reduction).0;
                self.add_armor(Fixed::from_ratio(armor, 1_000));
                delta.magic_resist_pct =
                    cut(&DARK_LORD.presence_magic_resistance_reduction).int() as i16;
            }
            "modifier_ghost_state"
            | "modifier_item_ethereal_blade_ethereal"
            | "modifier_item_crellas_crozier_active"
            | "modifier_necrolyte_ghost_shroud_active"
                if !context.debuff_immune =>
            {
                let of_item = |item| {
                    let def = dotaoss_core::item_def(item);
                    ["extra_spell_damage_percent", "ethereal_damage_bonus"]
                        .into_iter()
                        .find_map(|key| Some(def?.value_int(key)).filter(|&pct| pct != 0))
                };
                let taken = match modifier.inflictor {
                    Some(dotaoss_proto::Inflictor::Item(item)) => of_item(item),
                    Some(dotaoss_proto::Inflictor::Ability(AbilityId::GHOST_SHROUD)) => {
                        Some(GHOST_SHROUD.bonus_damage.first().int())
                    }
                    _ => match modifier.name {
                        "modifier_ghost_state" => {
                            dotaoss_core::item_by_key("item_ghost").and_then(of_item)
                        }
                        "modifier_item_ethereal_blade_ethereal" => {
                            dotaoss_core::item_by_key("item_ethereal_blade").and_then(of_item)
                        }
                        "modifier_item_crellas_crozier_active" => {
                            dotaoss_core::item_by_key("item_crellas_crozier").and_then(of_item)
                        }
                        "modifier_necrolyte_ghost_shroud_active" => {
                            Some(GHOST_SHROUD.bonus_damage.first().int())
                        }
                        _ => None,
                    },
                };
                self.ethereal_pct = self.ethereal_pct.max(-taken.unwrap_or(0));
            }
            "modifier_riki_smoke_screen" if !context.debuff_immune => {
                let armor = hero_level_value(&SMOKE.armor_reduction);
                self.add_armor(-Fixed::from_ratio(armor, 1_000));
            }
            "modifier_razor_eye_of_the_storm_armor" => {
                let each = value(&EYE.armor_reduction, AbilityId::EYE_OF_THE_STORM).int();
                self.add_armor(-Fixed::from_int(each * modifier.stacks.min(1_000) as i32));
            }
            // While he walks to the gate. No script holds the number.
            "modifier_underlord_portal_warp_channel" => self.pace_share = Some(25),
            "modifier_kez_ravens_veil_blind" => self.ravens_blind = true,
            "modifier_bane_nightmare" => self.nightmare = true,
            "modifier_lion_voodoo" if !context.debuff_immune => {
                self.set_pace_base(dotaoss_core::heroes::lion::numbers::HEX_MOVESPEED);
            }
            "modifier_shadow_shaman_voodoo" if !context.debuff_immune => {
                self.set_pace_base(
                    value(&SHAMAN_VOODOO.movespeed, AbilityId::SHADOW_SHAMAN_VOODOO).trunc(),
                );
            }
            "modifier_item_polliwog_charm_buff" if context.in_water => {
                delta.move_speed_bp = dotaoss_core::item_def(ItemId::POLLIWOG_CHARM)
                    .map_or(0, |charm| charm.value_int("water_movespeed") * 100);
            }
            "modifier_meepo_geomancy" if !context.broken => {
                delta.move_speed_bp = modifier.told_pace.unwrap_or(0);
            }
            "modifier_vengefulspirit_wave_of_terror_buff" => {
                if let Some(armor) = modifier.told_armor {
                    self.add_armor(Fixed::from_int(armor));
                }
            }
            "modifier_spirit_breaker_bull_rush_intrinsic" => {
                let pace = modifier.told_pace.unwrap_or(0);
                delta.move_speed_bp = pace;
                if pace > 0 {
                    self.unbounded = true;
                }
            }
            "modifier_underlord_portal_buff" | "modifier_kunkka_ghost_ship_damage_absorb" => {
                delta.move_speed_bp = modifier.told_pace.unwrap_or(0);
            }
            _ => return,
        }
        self.add_delta(delta);
    }
}

fn ancestral_spirit_speed_bonus(
    damage: i32,
    rank: usize,
    learned: &dyn Fn(&str) -> bool,
) -> Option<i32> {
    use dotaoss_core::heroes::elder_titan::data::ELDER_TITAN_ANCESTRAL_SPIRIT_V as SPIRIT;
    let damage = i64::from(damage.max(0));
    let creep_damage = i64::from(SPIRIT.damage_creeps.value.at(rank).int());
    let hero_damage = i64::from(SPIRIT.damage_heroes.value.talented(rank, learned).int());
    let creep_speed = i64::from(SPIRIT.move_pct_creeps.first().0 / 10);
    let hero_speed = i64::from(SPIRIT.move_pct_heroes.value.talented(rank, learned).0 / 10);
    let cap = i64::from(SPIRIT.move_pct_cap.first().int()) * 100;
    // Above this damage, even the least movement per point reaches the cap. Below
    // it, only a small number of hero counts can yield the recorded damage.
    if damage * creep_speed >= cap * creep_damage && damage * hero_speed >= cap * hero_damage {
        return Some(cap as i32);
    }
    let mut known = None;
    for heroes in 0..=damage / hero_damage {
        let remaining = damage - heroes * hero_damage;
        if remaining % creep_damage != 0 {
            continue;
        }
        let speed = (heroes * hero_speed + (remaining / creep_damage) * creep_speed).min(cap);
        if known.is_some_and(|other| other != speed) {
            return None;
        }
        known = Some(speed);
    }
    known.map(|speed| speed as i32)
}

#[derive(Clone, Copy)]
enum CataloguedModifier {
    Item(ItemId, u8),
    Hit(ItemId),
    /// The cut of magic resistance an attack leaves, an effect apart from its slow.
    MagicCut(ItemId),
    Active(ItemId),
    Neutral(NeutralAbility),
}

impl CataloguedModifier {
    /// Whether the modifier is one its item lays on whoever used it, or else one it lays on the
    /// allies around: the two may differ.
    fn is_for(self, user: bool) -> bool {
        let Self::Item(item, index) = self else {
            return true;
        };
        let (grants, self_grants) = match dotaoss_core::item_def(item).map(|def| def.effect) {
            Some(dotaoss_core::UseSpec::Support(spec)) => (spec.grants, spec.self_grants),
            Some(dotaoss_core::UseSpec::TargetEffect(spec)) => (spec.ally_grants, spec.self_grants),
            _ => return true,
        };
        let (laid, spared) = if user && !self_grants.is_empty() {
            (self_grants, grants)
        } else {
            (grants, self_grants)
        };
        laid.contains(&index) || !spared.contains(&index)
    }

    /// Whether what it does to an enemy goes on while that enemy is immune to debuffs.
    fn pierces_immunity(self) -> bool {
        match self {
            Self::Item(item, index) => {
                dotaoss_core::ITEMS[usize::from(item.0)].modifiers[usize::from(index)]
                    .pierces_immunity
            }
            Self::Hit(item) | Self::MagicCut(item) => dotaoss_core::item_def(item)
                .and_then(|def| def.on_attack)
                .is_some_and(|hit| hit.pierces_immunity),
            Self::Active(_) => false,
            Self::Neutral(ability) => dotaoss_core::ability_def(ability.id())
                .is_some_and(|def| def.pierces != dotaoss_core::Pierces::No),
        }
    }
}

fn stat_modifier_catalogue() -> &'static FxHashMap<EffectId, Vec<CataloguedModifier>> {
    static CATALOGUE: std::sync::OnceLock<FxHashMap<EffectId, Vec<CataloguedModifier>>> =
        std::sync::OnceLock::new();
    CATALOGUE.get_or_init(|| {
        let mut modifiers = FxHashMap::<_, Vec<_>>::default();
        let mut insert = |effect, modifier| {
            if let Some(def) = dotaoss_core::effect_def(effect) {
                modifiers.entry(def.id).or_default().push(modifier);
            }
        };
        for item in &dotaoss_core::ITEMS {
            for (index, modifier) in item.modifiers.iter().enumerate() {
                insert(
                    modifier.effect,
                    CataloguedModifier::Item(item.id, index as u8),
                );
            }
            if let Some(hit) = item.on_attack {
                insert(hit.effect, CataloguedModifier::Hit(item.id));
                if let Some(cut) = hit.magic_resist_cut_effect {
                    insert(cut, CataloguedModifier::MagicCut(item.id));
                }
            }
            let effect = match item.effect {
                dotaoss_core::UseSpec::Invisibility(spec) => Some(spec.effect),
                dotaoss_core::UseSpec::Phase { .. } => Some(EffectId::PHASE_BOOTS_ACTIVE),
                dotaoss_core::UseSpec::Blink {
                    on_land: Some(dotaoss_core::BlinkLand::Swift { .. }),
                    ..
                } => Some(EffectId::SWIFT_BLINK),
                dotaoss_core::UseSpec::Smoke { .. } => Some(EffectId::RUNE_DISGUISE),
                _ => None,
            };
            if let Some(effect) = effect {
                insert(effect, CataloguedModifier::Active(item.id));
            }
        }
        for entry in dotaoss_core::NEUTRAL_ABILITIES {
            if let Some(ability) = NeutralAbility::of(entry.def.id)
                && let Some(effect) = dotaoss_core::spell_effect(ability)
            {
                insert(effect, CataloguedModifier::Neutral(ability));
            }
        }
        modifiers
    })
}

#[cfg(test)]
mod tests {
    use dotaoss_proto::{AbilityView, Attributes, ItemView, UnitKind};

    use super::super::{DerivedUnit, SourceStatFacts, StatInputs, compute_derived_stats};
    use super::*;
    use crate::fields::MOST;
    use crate::kit::tests::{equipped_stat_item, stub_ability};
    use crate::modifiers::UnitModifierFlags;

    /// The Source names the arms of the hand list match.
    fn hand_arm_names() -> Vec<String> {
        let source = include_str!("scripted_modifiers.rs");
        let from = source
            .find("fn add_scripted_modifier")
            .expect("the hand list");
        let to = source
            .find("fn ancestral_spirit_speed_bonus")
            .expect("its end");
        let list = &source[from..to];
        let arms = &list[list.find("match modifier.name {").expect("its match")..];
        let mut names = Vec::new();
        for line in arms.lines() {
            let indent = line.len() - line.trim_start().len();
            if indent == 12
                && (line.trim_start().starts_with('"') || line.trim_start().starts_with("| \""))
            {
                let pattern = line.split("=>").next().unwrap_or(line);
                let pattern = pattern.split(" if ").next().unwrap_or(pattern);
                names.extend(pattern.split('"').skip(1).step_by(2).map(str::to_owned));
            }
        }
        names
    }

    #[test]
    fn every_arm_of_the_hand_list_is_listed_and_every_listed_name_has_an_arm() {
        let arms = hand_arm_names();
        for name in &arms {
            assert!(
                HAND_LISTED.contains(&name.as_str()),
                "{name} has an arm but is not in HAND_LISTED: a stat table would take it first"
            );
        }
        for name in HAND_LISTED {
            assert!(
                arms.iter().any(|arm| arm == name),
                "{name} is in HAND_LISTED but has no arm"
            );
        }
    }

    #[test]
    fn ancestral_spirit_buff_uses_only_movement_bonuses_determined_by_source_damage() {
        let damage = |amount| ancestral_spirit_speed_bonus(amount, 3, &|_| false);
        assert_eq!(damage(80), Some(700));
        assert_eq!(damage(160), Some(1_400));
        assert_eq!(damage(240), None);
        assert_eq!(damage(560), Some(4_000));
        assert_eq!(damage(83), None);
    }

    /// Picks in an order that is fixed by where it starts.
    struct Picks(u64);

    impl Picks {
        fn of<T: Clone>(&mut self, held: &[T]) -> T {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            held[(self.0 % held.len() as u64) as usize].clone()
        }

        fn whole(&mut self) -> i32 {
            self.of(&[0, 1, -1, 100, 40_000, -40_000, MOST, -MOST])
        }

        fn count(&mut self) -> u32 {
            self.of(&[0, 1, 2, 99, 40_000, MOST as u32])
        }

        fn fixed(&mut self) -> Fixed {
            self.of(&[
                Fixed::ZERO,
                Fixed::ONE,
                Fixed::from_int(400),
                Fixed::MAX,
                Fixed::MIN,
            ])
        }

        fn number(&mut self) -> Option<f32> {
            self.of(&[
                None,
                Some(0.0),
                Some(1.7),
                Some(-1.0),
                Some(f32::MAX),
                Some(f32::MIN),
                Some(f32::NAN),
            ])
        }

        fn modifier(&mut self, name: &'static str) -> StatModifier<'static> {
            let inflictors = [
                None,
                Some(dotaoss_proto::Inflictor::Item(ItemId::SKADI)),
                Some(dotaoss_proto::Inflictor::Item(ItemId::DIFFUSAL_BLADE)),
                Some(dotaoss_proto::Inflictor::Ability(AbilityId::THIRST)),
            ];
            let caster = CasterFacts {
                hero: self.of(&dotaoss_core::HEROES).id,
                talents: Talents::default(),
                scepter: self.of(&[false, true]),
                shard: self.of(&[false, true]),
                level: self.of(&[0, 1, rules::HERO_MAX_LEVEL]),
            };
            StatModifier {
                name,
                change: None,
                level: self.of(&[0, 1, 4, 255]),
                stacks: self.count(),
                source_damage: self.of(&[None, Some(()), Some(())]).map(|()| self.whole()),
                elapsed: self.count(),
                ticks_left: self.of(&[None, Some(())]).map(|()| self.count()),
                ticks_total: self.of(&[None, Some(())]).map(|()| self.count()),
                inflictor: self.of(&inflictors),
                source_tower_tier: self.of(&[None, Some(0), Some(usize::MAX)]),
                caster: self.of(&[None, Some(caster)]),
                laid_by_summon: self.of(&[false, true]),
                tether_caster: None,
                self_cast: self.of(&[false, true]),
                aura: self.of(&[false, true]),
                caster_broken: self.of(&[false, true]),
                caster_ability_rank: self.of(&[None, Some(0), Some(255)]),
                caster_team_is_enemy: self.of(&[false, true]),
                brew_stance: self.of(&[None, Some(1), Some(MOST), Some(-MOST)]),
                told_pace: self.of(&[None, Some(100_000), Some(-100_000)]),
                told_armor: self.of(&[None, Some(6), Some(-6), Some(MOST)]),
                effectiveness: self.of(&[None, Some(0), Some(100_000)]),
                charged: self.of(&[None, Some(MOST as u32)]),
                faces_away: self.of(&[false, true]),
                anchor_dragging: self.of(&[false, true]),
                sinister_gaze_dist: self.of(&[None, Some(0), Some(500), Some(MOST)]),
                orb_levels: self.of(&[None, Some([0; 3]), Some([255; 3])]),
            }
        }
    }

    /// The abilities whose passives a unit has of themselves, each at `level`.
    fn passives(level: u8) -> Vec<AbilityView> {
        [
            AbilityId::TINY_GROW,
            AbilityId::TINY_INSURMOUNTABLE,
            AbilityId::IMMATERIAL,
            AbilityId::EQUILIBRIUM,
            AbilityId::PSI_BLADES,
            AbilityId::TAKE_AIM,
            AbilityId::COLOSSAL,
            AbilityId::SOLID_CORE,
            AbilityId::EBB_AND_FLOW,
            AbilityId::DRAGON_BLOOD,
            AbilityId::COUNTERSPELL,
            AbilityId::CORROSIVE_SKIN,
            AbilityId::GHOUL_FRENZY,
            AbilityId::BERSERKERS_BLOOD,
            AbilityId::INTRINSIC_EDGE,
            AbilityId::AGGRANDIZE,
            AbilityId::HORSEPOWER,
            AbilityId::BRIGHT_SPEED,
            AbilityId::MOMENTUM,
            AbilityId::SWITCH_STANCE,
            AbilityId::TAILWIND,
            AbilityId::DIVIDED_WE_STAND,
        ]
        .map(|id| AbilityView {
            level: Some(level),
            ..stub_ability(id)
        })
        .into()
    }

    /// The numbers a recording tells are cut to what is [`believed`] as they are read; whatever
    /// they are within that, and however many modifiers tell them, the stats come out.
    #[test]
    fn no_modifier_breaks_the_stats_whatever_it_tells() {
        const ROUNDS: usize = 40;
        const MANY: usize = 300;
        let mut names = HAND_LISTED.to_vec();
        names.extend(catalogue().effects_by_key.keys());
        names.extend(catalogue().hidden_effects_by_key.keys());
        names.sort_unstable();
        names.dedup();
        assert!(names.len() > 1_000, "only {} modifiers", names.len());
        let abilities = [Vec::new(), passives(1), passives(255)];
        let items: Vec<_> = [ItemId::SKADI, ItemId::POWER_TREADS, ItemId::HAND_OF_MIDAS]
            .map(|id| {
                Some(ItemView {
                    charges: Some(255),
                    level: 255,
                    ..equipped_stat_item(id)
                })
            })
            .into();
        let mut broken = Vec::new();
        for (index, &name) in names.iter().enumerate() {
            let mut picks = Picks(index as u64 + 1);
            let stood = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                for _ in 0..ROUNDS {
                    let mut worn = vec![picks.modifier(name); picks.of(&[1, 1, 1, MANY])];
                    for _ in 0..2 {
                        let other = picks.of(&names);
                        worn.push(picks.modifier(other));
                    }
                    let hero = picks.of(&dotaoss_core::HEROES).id;
                    let creep = DerivedUnit::Other {
                        kind: UnitKind::CreepNeutral,
                        def: None,
                    };
                    let inputs = StatInputs {
                        body: if picks.of(&[true, true, false]) {
                            DerivedUnit::Hero(hero)
                        } else {
                            creep
                        },
                        level: picks.of(&[0, 1, rules::HERO_MAX_LEVEL]),
                        is_ranged: picks.of(&[false, true]),
                        is_illusion: picks.of(&[false, false, true]),
                        is_night: picks.of(&[false, true]),
                        attributes: Attributes {
                            strength: picks.fixed(),
                            agility: picks.fixed(),
                            intelligence: picks.fixed(),
                        },
                        base_armor_s2: picks.number(),
                        base_mr_pct_s2: picks.number(),
                        base_ms_s2: picks.whole(),
                        base_range: picks.fixed(),
                        base_vision_s2: picks.whole(),
                        base_true_sight: picks.whole(),
                        bat_s2: picks.number(),
                        items: picks.of(&[&[][..], &items[..]]),
                        neutral: None,
                        talents: None,
                        abilities: picks.of(&[&abilities[0], &abilities[1], &abilities[2]]),
                        hidden_abilities: &[],
                        mod_flags: UnitModifierFlags::default(),
                        source: SourceStatFacts {
                            current_mana: picks.fixed(),
                            max_mana: picks.fixed(),
                            health: (picks.fixed(), picks.fixed()),
                            debuff_immune: picks.of(&[false, false, true]),
                            hides: picks.of(&[false, true]),
                            in_water: picks.of(&[false, true]),
                            roshan_stops: picks.of(&[None, Some(255)]),
                        },
                    };
                    let stats = compute_derived_stats(inputs, &worn);
                    assert!(stats.attack_time > 0, "{name}: {}", stats.attack_time);
                    let least = stats.move_speed.min(stats.vision_radius);
                    assert!(least >= Fixed::ZERO, "{name}: {least:?}");
                }
            }));
            if stood.is_err() {
                broken.push(name);
            }
        }
        assert!(broken.is_empty(), "{broken:#?}");
    }
}
