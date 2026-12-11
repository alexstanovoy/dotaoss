//! Working out what each entity fights by, from scratch, every tick.

use bota_core::heroes::alchemist::data::{
    ALCHEMIST_CHEMICAL_RAGE_V, ALCHEMIST_CORROSIVE_WEAPONRY_V, ALCHEMIST_GOBLINS_GREED_V,
};
use bota_core::heroes::antimage::data::ANTIMAGE_COUNTERSPELL_V as CS_V;
use bota_core::heroes::batrider::data::BATRIDER_STICKY_NAPALM_V;
use bota_core::heroes::brewmaster::data::BREWMASTER_LIQUID_COURAGE;
use bota_core::heroes::bristleback::data::BRISTLEBACK_VISCOUS_NASAL_GOO_V;
use bota_core::heroes::centaur::data::CENTAUR_HORSEPOWER_V as HORSEPOWER_V;
use bota_core::heroes::dark_seer::data::{
    DARK_SEER_AGGRANDIZE_V as AGGRANDIZE_V, DARK_SEER_SURGE_V as SURGE_V,
};
use bota_core::heroes::dragon_knight::data::{
    DRAGON_KNIGHT_DRAGON_BLOOD_V, DRAGON_KNIGHT_WYRMS_WRATH_V,
};
use bota_core::heroes::earth_spirit::data::EARTH_SPIRIT_STONE_CALLER_V;
use bota_core::heroes::elder_titan::data::ELDER_TITAN_MOMENTUM_V;
use bota_core::heroes::enchantress::data::ENCHANTRESS_ENCHANT_V;
use bota_core::heroes::huskar::data::HUSKAR_BERSERKERS_BLOOD_V as BERSERKERS_BLOOD_V;
use bota_core::heroes::keeper_of_the_light::data::{
    KEEPER_OF_THE_LIGHT_BRIGHT_SPEED_V, KEEPER_OF_THE_LIGHT_SPIRIT_FORM_V,
};
use bota_core::heroes::largo::data::LARGO_SONG_DOUBLE_TIME_V;
use bota_core::heroes::leshrac::data::LESHRAC_DEFILEMENT_V as DEFILEMENT_V;
use bota_core::heroes::life_stealer::data::LIFE_STEALER_GHOUL_FRENZY_V;
use bota_core::heroes::lina::data::LINA_FIERY_SOUL_V as FIERY_SOUL_V;
use bota_core::heroes::luna::data::LUNA_LUNAR_BLESSING_V;
use bota_core::heroes::magnataur::data::{MAGNATAUR_EMPOWER_V, MAGNATAUR_SOLID_CORE_V};
use bota_core::heroes::marci::data::MARCI_BODYGUARD_V;
use bota_core::heroes::medusa::data::MEDUSA_STONE_GAZE_V;
use bota_core::heroes::night_stalker::data::NIGHT_STALKER_HUNTER_IN_THE_NIGHT_V as HUNTER_IN_THE_NIGHT_V;
use bota_core::heroes::nyx_assassin::data::{
    NYX_ASSASSIN_BURROW_V, NYX_ASSASSIN_SCARAB_METABOLISM_V,
};
use bota_core::heroes::obsidian_destroyer::data::{
    OBSIDIAN_DESTROYER_EQUILIBRIUM_V, OBSIDIAN_DESTROYER_OBJURGATION_V,
};
use bota_core::heroes::ogre_magi::data::OGRE_MAGI_DUMB_LUCK_V as DUMB_LUCK_V;
use bota_core::heroes::oracle::data::ORACLE_DIVINERS_DECK_V;
use bota_core::heroes::phantom_assassin::data::PHANTOM_ASSASSIN_IMMATERIAL_V as IMMAT_V;
use bota_core::heroes::primal_beast::data::PRIMAL_BEAST_COLOSSAL_V as COLOSSAL_V;
use bota_core::heroes::pugna::data::PUGNA_OBLIVION_SAVANT_V;
use bota_core::heroes::rattletrap::data::{RATTLETRAP_JETPACK_V, RATTLETRAP_OVERCLOCKING_V};
use bota_core::heroes::snapfire::data::SNAPFIRE_LIL_SHREDDER_V;
use bota_core::heroes::storm_spirit::data::STORM_SPIRIT_OVERLOAD_V;
use bota_core::heroes::techies::data::TECHIES_MUTUALLY_ASSURED_DESTRUCTION_V;
use bota_core::heroes::templar_assassin::data::{
    TEMPLAR_ASSASSIN_PSI_BLADES_V, TEMPLAR_ASSASSIN_REFRACTION_V,
};
use bota_core::heroes::terrorblade::data::TERRORBLADE_METAMORPHOSIS_V;
use bota_core::heroes::tinker::data::{TINKER_LASER_V, TINKER_WARP_GRENADE_V};
use bota_core::heroes::tiny::data::{TINY_GROW_V, TINY_INSURMOUNTABLE_V, TINY_TREE_GRAB_V};
use bota_core::heroes::treant::data::TREANT_OVERGROWTH_V as OVERGROWTH_V;
use bota_core::heroes::troll_warlord::data::{
    TROLL_WARLORD_BATTLE_TRANCE_V, TROLL_WARLORD_BERSERKERS_RAGE_V, TROLL_WARLORD_SWITCH_STANCE_V,
};
use bota_core::heroes::undying::data::UNDYING_FLESH_GOLEM_V;
use bota_core::heroes::ursa::data::URSA_MAUL_V;
use bota_core::heroes::visage::data::VISAGE_SUMMON_FAMILIARS_V;
use bota_core::heroes::void_spirit::data::VOID_SPIRIT_INTRINSIC_EDGE_V;
use bota_core::heroes::warlock::data::WARLOCK_RAIN_OF_CHAOS_V;
use bota_core::heroes::weaver::data::{WEAVER_SHUKUCHI_V, WEAVER_THREADS_OF_FATE_V};
use bota_core::heroes::windrunner::data::WINDRUNNER_TAILWIND_V;
use bota_core::heroes::winter_wyvern::data::WINTER_WYVERN_ARCTIC_BURN_V;
use bota_core::heroes::wisp::data::WISP_EQUILIBRIUM_V as EQUILIBRIUM_V;
use bota_core::heroes::wraith_king::data::SKELETON_KING_VAMPIRIC_SPIRIT_V as VAMPIRIC_SPIRIT_V;
use bota_core::{
    AMPLIFY_DAMAGE_PCT, AMPLIFY_SPELL_AMP_BP, ARCANE_COOLDOWN_CUT_BP, ARCANE_MANA_CUT_BP, Buff,
    Carried, Growth, HASTE_RUNE_SPEED, INVISIBILITY_FADE_TICKS, ModifierKind, NeutralAbility, Odds,
    Regen, Stat, StatTalent, Talent, UnitDef, agility_armor, agility_attack_speed, cut_rate, fixed,
    intelligence_magic_resist_bp, item_def, rules, scaled_primary_damage, soul_damage, spell_buff,
    stat_talent,
};
use bota_proto::{AbilityId, Attributes, EffectId, Fixed, ItemId, ModifierSpec, TalentSlot};

use crate::game::{
    AbilityBook, AppliedModifiers, Def, Entity, EntityAllocator, Health, Illusion, Inventory,
    Level, MAX_COMBINED_MODIFIER_SCALE, Mana, Modifier, Modifiers, StatBonus, Stats, Table,
    Upgrades, disabled_in, has_debuff_immunity, modifier_suppressed_by_immunity,
};

use super::ancient_apparition::{chilling_touch_autocast_ready, chilling_touch_bonus_range};
use super::grenade::grenade_of;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StatCurve {
    Flat,
    LinearFade { fade_ticks: u16 },
    FadeAfterHalf { duration: u32 },
    Alternating { phase_ticks: u32 },
    CarrierHpFrac,
    CasterMaxHp,
}

impl StatCurve {
    fn fade(ticks: u32) -> Self {
        Self::LinearFade {
            fade_ticks: ticks.clamp(1, u32::from(u16::MAX)) as u16,
        }
    }

    pub(crate) fn of(held: &Modifier) -> Self {
        let duration = held.ticks_total.unwrap_or_default();
        if let Some(template) = crate::game::checked_item_modifier(held.kind) {
            if template.move_slow_fades() {
                return Self::fade(duration);
            }
            if template.active_damage_block.is_some() {
                return Self::CasterMaxHp;
            }
        }
        match held.kind.effect_id() {
            EffectId::ONE_MAN_ARMY => Self::fade(u32::from(rules::ONE_MAN_ARMY_LINGER_TICKS)),
            EffectId::SLARDAR_SPRINT => {
                let burst = bota_core::heroes::slardar::data::SLARDAR_SPRINT_V
                    .speed_burst_max_duration
                    .first()
                    .secs()
                    .ticks();
                Self::fade(duration.saturating_sub(burst))
            }
            EffectId::TAILWIND => Self::FadeAfterHalf {
                duration: duration.max(1),
            },
            EffectId::VENOMANCER_VENOMOUS_GALE => Self::fade(duration),
            EffectId::LIQUID_COURAGE => Self::Alternating {
                phase_ticks: BREWMASTER_LIQUID_COURAGE
                    .value("speed_toggle_time")
                    .first()
                    .secs()
                    .ticks(),
            },
            _ if matches!(
                held.kind,
                ModifierKind::UnholyStrength {
                    item: ItemId::BERSERKERS_SABATONS,
                    ..
                }
            ) =>
            {
                Self::CarrierHpFrac
            }
            _ => Self::Flat,
        }
    }

    pub(crate) fn depends_on_elapsed(self) -> bool {
        matches!(
            self,
            Self::LinearFade { .. } | Self::FadeAfterHalf { .. } | Self::Alternating { .. }
        )
    }

    pub(crate) fn changes_this_tick(self, held: &Modifier) -> bool {
        match self {
            Self::LinearFade { .. } => true,
            Self::FadeAfterHalf { duration } => {
                held.ticks_left.unwrap_or_default().saturating_mul(2) < duration
            }
            Self::Alternating { phase_ticks, .. } => {
                let elapsed = held_elapsed(held);
                elapsed > 0 && elapsed.is_multiple_of(phase_ticks)
            }
            _ => false,
        }
    }

    pub(super) fn health_factor(self, health: Fixed, max_hp: Fixed) -> Fixed {
        match self {
            Self::CarrierHpFrac => health.max(Fixed::ZERO).min(max_hp) / max_hp.max(Fixed::ONE),
            Self::CasterMaxHp => max_hp.max(Fixed::ZERO),
            _ => Fixed::ONE,
        }
    }
}

fn held_elapsed(held: &Modifier) -> u32 {
    held.ticks_total
        .unwrap_or_default()
        .saturating_sub(held.ticks_left.unwrap_or_default())
}

/// What working out stats reads and writes.
pub struct StatsCx<'a> {
    pub entities: &'a EntityAllocator,
    pub lairs: &'a [crate::game::Lair],
    pub seats: &'a [crate::game::Seat],
    /// Which bodies are a seat's second heroes, for the consumed upgrades they carry.
    pub hero_body_role: &'a Table<crate::game::HeroBodyRole>,
    pub def: &'a Table<Def>,
    pub level: &'a Table<Level>,
    /// Upgrade intervals a creep spawned after.
    pub upgrades: &'a Table<Upgrades>,
    /// Health and damage a creep was raised with beyond its kind.
    pub bonus: &'a Table<StatBonus>,
    pub inventory: &'a Table<Inventory>,
    pub(crate) inventory_role: &'a Table<crate::game::InventoryRole>,
    pub owner: &'a Table<bota_proto::SlotId>,
    pub team: &'a Table<bota_proto::Team>,
    pub modifiers: &'a crate::game::ModifierTable,
    pub applied: &'a Table<AppliedModifiers>,
    /// What each entity has learned, for what its passives are worth.
    pub abilities: &'a Table<AbilityBook>,
    /// Where the answer goes.
    pub stats: &'a mut Table<Stats>,
    /// Health, which follows its maximum.
    pub health: &'a mut Table<Health>,
    /// Mana, which follows its maximum.
    pub mana: &'a mut Table<Mana>,
    /// What each illusion is: the share of its hero's damage it deals and
    /// of the damage dealt to it that lands.
    pub illusion: &'a Table<Illusion>,
    /// Active Viper Scepter Nethertoxin boost state for Corrosive Skin magic resistance.
    pub viper: &'a crate::game::ViperState,
    pub ability_charges: &'a [crate::game::AbilityChargeSlot],
    pub timed_summons: &'a crate::game::TimedSummons,
    /// Active Outworld Destroyer Astral Imprisonment max-mana steals.
    pub od_mana_steals: &'a [crate::game::AstralManaSteal],
    /// Active Weaver Threads of Fate state for established thread bonus damage.
    pub weaver: &'a crate::game::WeaverState,
    /// Active Clinkz Death Pact bonus max HP state.
    pub clinkz: &'a crate::game::ClinkzState,
    pub(crate) morph_forms: &'a [crate::game::MorphForm],
    pub rattletrap: &'a crate::game::RattletrapState,
    pub meepo: &'a crate::game::MeepoState,
    pub transform: &'a Table<crate::game::Transform>,
    pub ground: &'a crate::game::Ground,
    pub(in crate::game) water_tick: u32,
    pub(in crate::game) ground_zones: &'a crate::game::owned_effect_records::OwnedEffectPool<
        crate::game::GroundZone,
        { crate::game::MAX_GROUND_ZONES },
    >,
    pub water_streams: &'static [&'static [bota_core::StreamNode]],
    /// Whether it is night, which every unit sees by.
    pub night: bool,
    /// Remaining/total ticks of the natural daylight cycle for Break of Dawn vision decay,
    /// or `None` during natural night (when Dawnbreaker's forced day keeps full bonus).
    pub natural_day_share: Option<(u32, u32)>,
    /// Active Dawnbreaker forced solar days (keep Break of Dawn bonus at 100%).
    pub solar_days: &'a [crate::game::SolarDay],
    /// Heroes whose Divine Regalia broke on death (M4).
    pub neutral_items: &'a crate::game::NeutralItemsState,
    /// Lane creep march state, including `off_lane_ticks` for `modifier_Creep_Slow`.
    pub march: &'a Table<crate::game::March>,
    /// The one entity to rewrite, for one whose stats change within a tick (an item used that
    /// turns it ethereal); absent for every entity.
    pub only: Option<&'a [Entity]>,
    pub wtf: bool,
    pub destroyed_towers: u16,
}

impl StatsCx<'_> {
    fn in_water(&self, pos: bota_proto::Vec2) -> bool {
        self.ground
            .in_water(pos, self.water_tick, self.ground_zones.iter())
    }
}

/// Rewrites every entity's [`Stats`] from the kind of unit it is, how far it
/// has been raised, and what is on it.
///
/// A pool follows its maximum: when the maximum moves, the pool keeps its
/// filled fraction, so a full pool stays full and a pool that held anything
/// is never left empty by the move alone. An entity with no stats behind it
/// yet has just been stood up, and stands up full.
pub fn derive_stats(mut cx: StatsCx<'_>) {
    let all = cx
        .only
        .is_none()
        .then(|| cx.entities.iter())
        .into_iter()
        .flatten();
    for entity in cx.only.into_iter().flatten().copied().chain(all) {
        if let Some(Def(kind)) = cx.def.get(entity) {
            derive_one(&mut cx, entity, kind);
        }
    }
}

fn derive_one(cx: &mut StatsCx<'_>, entity: Entity, kind: &'static UnitDef) {
    let journey = cx
        .lairs
        .iter()
        .find(|lair| lair.unit == Some(entity))
        .and_then(|lair| lair.journey)
        .map(|journey| journey.modifier(entity));
    let mut state = Derivation::new(cx, entity, kind, journey.as_ref());
    state.fold_base_inputs();
    state.apply_passives();
    state.settle_combat();
    state.settle_pools();
    state.now.attack_time = state.bat.resolve();
    state.now.magic_resist_bp = bota_core::resist_both(
        state.now.magic_resist_bp,
        state.now.immunity_magic_resist_bp,
    );
    state.cx.stats.insert_untracked(entity, state.now);
}

// BAT follows the rules in their original settlement order. A form or an
// effect can replace the base, and each multiplier keeps its own rounding.
pub(super) struct BatPlan {
    base: u32,
    item_factor: Option<u32>,
    override_base: Option<u32>,
    lycan_cuts: usize,
    hunger_cut: Option<u32>,
    upper_bound: Option<u32>,
}

impl BatPlan {
    fn new(base: u32) -> Self {
        Self {
            base,
            item_factor: None,
            override_base: None,
            lycan_cuts: 0,
            hunger_cut: None,
            upper_bound: None,
        }
    }

    pub(super) fn cut_for_insatiable_hunger(&mut self, milliseconds: u32) {
        self.hunger_cut = Some(self.hunger_cut.unwrap_or(0).saturating_add(milliseconds));
    }

    fn resolve(self) -> u32 {
        let mut bat = self.override_base.unwrap_or(self.base);
        if let Some(cap) = self.upper_bound {
            bat = bat.min(cap);
        }
        if let Some(factor) = self.item_factor {
            bat = ((u64::from(bat) * u64::from(factor)) / 100).max(1) as u32;
        }
        for _ in 0..self.lycan_cuts {
            bat = bat * 75 / 100;
        }
        if let Some(cut) = self.hunger_cut {
            bat = bat.saturating_sub(cut).max(100);
        }
        bat
    }
}

const ABILITY_BUCKETS: usize = 32;

#[derive(Clone, Copy)]
struct IndexedAbility<'a> {
    first: &'a crate::game::AbilityState,
    learned: Option<&'a crate::game::AbilityState>,
}

struct AbilityRanks<'a> {
    entries: [Option<IndexedAbility<'a>>; ABILITY_BUCKETS],
    overflow: &'a [crate::game::AbilityState],
}

impl<'a> AbilityRanks<'a> {
    fn new(book: Option<&'a AbilityBook>) -> Self {
        let slots = book.map_or(&[][..], |book| book.slots.as_slice());
        let mut ranks = Self {
            entries: [None; ABILITY_BUCKETS],
            overflow: &[],
        };
        for slot in slots {
            let Some(bucket) = ranks.bucket(slot.id) else {
                ranks.overflow = slots;
                break;
            };
            let entry = ranks.entries[bucket].get_or_insert(IndexedAbility {
                first: slot,
                learned: None,
            });
            if slot.level > 0 && entry.learned.is_none() {
                entry.learned = Some(slot);
            }
        }
        ranks
    }

    fn bucket(&self, id: AbilityId) -> Option<usize> {
        (0..ABILITY_BUCKETS)
            .map(|probe| (usize::from(id.0) + probe) % ABILITY_BUCKETS)
            .find(|&bucket| self.entries[bucket].is_none_or(|entry| entry.first.id == id))
    }

    fn get(&self, id: AbilityId, learned: bool) -> Option<&'a crate::game::AbilityState> {
        if !self.overflow.is_empty() {
            return self
                .overflow
                .iter()
                .find(|slot| slot.id == id && (!learned || slot.level > 0));
        }
        let entry = self.entries[self.bucket(id)?]?;
        if learned {
            entry.learned
        } else {
            Some(entry.first)
        }
    }

    fn learned(&self, id: AbilityId) -> Option<&'a crate::game::AbilityState> {
        self.get(id, true)
    }

    fn slot(&self, id: AbilityId) -> Option<&'a crate::game::AbilityState> {
        self.get(id, false)
    }
}

struct Derivation<'a, 'data> {
    cx: &'a mut StatsCx<'data>,
    now: Stats,
    base_move_speed: Fixed,
    bat: BatPlan,
    working: WorkingModifiers<'a>,
    modifiers: Option<&'data Modifiers>,
    entity: Entity,
    kind: &'static UnitDef,
    levels: i32,
    steps: i32,
    illusion: bool,
    pace_scale_bp: i32,
    in_dragon_form: bool,
    in_troll_melee: bool,
    holder_slot: Option<bota_proto::SlotId>,
    carried: Option<Carried>,
    item_true_sight: Fixed,
    item_scepter: bool,
    broken: bool,
    has_item_debuff_immunity: bool,
    book: Option<&'data AbilityBook>,
    ranks: AbilityRanks<'data>,
    sums: Sums,
    intermediate: Intermediate,
}

struct Intermediate {
    slow_keep: i32,
    attribute_shift_str: Fixed,
    attribute_secondary_pct: i32,
    attribute_damage_pct: i32,
    extra_mana_regen_amp_pct: i32,
    talent_magic_resist_pct: i32,
    talent_hp_regen_tenths: i32,
    talent_mp_regen_tenths: i32,
    dumb_luck_mp_regen_milli: i32,
    wearer: Wearer,
    berserkers_hp_regen_per_tick: Fixed,
    dragon_blood_regen_milli: i32,
    equilibrium_heal_amp_bp: i32,
    nyx_burrowed: bool,
    scarab_multiplier: Option<i32>,
    pixie_hp_amp_pct: i32,
    pixie_mp_amp_pct: i32,
    regen: Regen,
}

impl Default for Intermediate {
    fn default() -> Self {
        Self {
            slow_keep: 0,
            attribute_shift_str: Fixed::ZERO,
            attribute_secondary_pct: 0,
            attribute_damage_pct: 0,
            extra_mana_regen_amp_pct: 0,
            talent_magic_resist_pct: 0,
            talent_hp_regen_tenths: 0,
            talent_mp_regen_tenths: 0,
            dumb_luck_mp_regen_milli: 0,
            wearer: Wearer::default(),
            berserkers_hp_regen_per_tick: Fixed::ZERO,
            dragon_blood_regen_milli: 0,
            equilibrium_heal_amp_bp: 0,
            nyx_burrowed: false,
            scarab_multiplier: None,
            pixie_hp_amp_pct: 0,
            pixie_mp_amp_pct: 0,
            regen: Regen::NONE,
        }
    }
}

impl<'a, 'data> Derivation<'a, 'data> {
    /// The consumed upgrades this body carries: its seat's, or its main hero's seat's.
    fn seat_upgrades(&self) -> bota_proto::HeroUpgrades {
        let role = self.cx.hero_body_role.get(self.entity);
        crate::game::body_upgrade_seat(self.cx.seats, role, self.entity)
            .map_or_else(bota_proto::HeroUpgrades::default, |seat| seat.upgrades)
    }

    fn fold_base_inputs(&mut self) {
        self.fold_resistances();
        self.apply_inventory_and_moon_shard();
        self.apply_talents();
        self.apply_modifier_attributes();
        self.apply_attribute_overrides_and_turn_rate();
        self.apply_base_defenses();
        self.set_wearer();
        self.apply_insurmountable();
        self.apply_modifier_combat_stats();
    }

    fn apply_passives(&mut self) {
        self.apply_defense_and_lifesteal_passives();
        self.apply_berserkers_blood();
        self.apply_golem_neutrals_and_summons();
        self.apply_hunter_and_fiery_soul();
        self.apply_clockwerk_stats();
        self.apply_combat_passives();
        self.apply_equilibrium();
        self.apply_armor_and_item_debuffs();
        self.settle_restoration_amplification();
        self.settle_reveals();
        self.apply_movement_and_corrosive_passives();
    }

    fn settle_combat(&mut self) {
        self.settle_movement_speed();
        self.apply_momentum_and_damage();
        self.apply_chemical_rage_and_night_vision();
        self.apply_max_mana_and_runes();
        self.settle_item_true_sight_and_attack_speed();
        self.now.damage_taken_bp = (rules::NOMINAL_BP + self.sums.incoming_damage_bp).max(0);
        self.apply_illusion_shares();
        if self.working.has(EffectId::TREE_DANCE_PERCH) {
            let perch = &bota_core::heroes::monkey_king::data::MONKEY_KING_TREE_DANCE_V;
            let radius = if self.cx.night {
                perch.perched_night_vision
            } else {
                perch.perched_day_vision
            };
            self.now.vision = Fixed::from_int(radius.first().int());
        }
        if self.sums.zero_vision {
            self.now.vision = Fixed::ZERO;
        }
        if self.cx.destroyed_towers > 0
            && !self.intermediate.wearer.broken
            && !self.intermediate.wearer.illusion
            && self.ranks.learned(AbilityId::OBLIVION_SAVANT).is_some()
        {
            let rate = PUGNA_OBLIVION_SAVANT_V.tower_scale.at(0);
            self.now.spell_amp_bonus_bp = i32::from(self.cx.destroyed_towers) * (rate.0 / 10);
        }
    }

    fn settle_pools(&mut self) {
        self.start_regeneration();
        self.apply_bonus_regeneration();
        self.clamp_armor_and_rebase_pools();
        self.apply_health_regeneration_shares();
        self.settle_regeneration();
        self.settle_chilling_touch_and_presence();
    }

    fn new(
        cx: &'a mut StatsCx<'data>,
        entity: Entity,
        kind: &'static UnitDef,
        journey: Option<&'a Modifier>,
    ) -> Self {
        let modifiers = cx.modifiers.get(entity);
        let (mut now, levels, steps) = base_stat_block(cx, entity, kind, modifiers);
        if let Some(speed) = modifiers.and_then(|row| {
            row.active().find_map(|held| match held.kind {
                ModifierKind::InfestHost {
                    controller_speed, ..
                } => controller_speed,
                _ => None,
            })
        }) {
            now.move_speed = speed;
        }
        let base_move_speed = now.move_speed;
        let illusion = modifiers
            .is_some_and(|row| row.active().any(|held| held.kind == ModifierKind::Illusion));
        let pace_scale_bp = cx
            .applied
            .get(entity)
            .map_or(rules::NOMINAL_BP, |row| fold_applied(&mut now, row));
        let in_dragon_form = wears_effect(modifiers, EffectId::ELDER_DRAGON_FORM);
        let in_troll_melee = wears_effect(modifiers, EffectId::TROLL_MELEE_STANCE);
        let mut bat = BatPlan::new(now.attack_time);
        apply_morph_attack_form(&mut now, cx.morph_forms, entity);
        apply_attack_forms(
            &mut now,
            &mut bat,
            modifiers,
            cx.modifiers,
            in_dragon_form,
            in_troll_melee,
        );
        let holder_slot = cx.owner.get(entity).copied();
        let debuff_immune = modifiers.is_some_and(has_debuff_immunity);
        now.spell_immune |= debuff_immune;
        let spell_immune = now.spell_immune;
        let broken =
            modifiers.is_some_and(|row| crate::game::break_with_immunity(row, spell_immune));
        let book = cx.abilities.get(entity);
        let ranks = AbilityRanks::new(book);
        let counts_as_melee = now.projectile_speed.is_none()
            || (!broken && super::vengefulspirit::counts_as_melee_book(book));
        now.counts_as_melee = counts_as_melee;
        let (carried, items) = inventory_stats(
            cx,
            entity,
            kind,
            counts_as_melee,
            now.projectile_speed.is_some(),
            illusion,
            holder_slot,
        );
        let has_item_debuff_immunity = modifiers.is_some_and(has_item_debuff_immunity);
        let working = WorkingModifiers::new(
            cx.modifiers,
            modifiers,
            journey,
            cx.inventory.get(entity),
            holder_slot,
            debuff_immune,
            spell_immune,
        );
        Self {
            cx,
            now,
            base_move_speed,
            bat,
            working,
            modifiers,
            entity,
            kind,
            levels,
            steps,
            illusion,
            pace_scale_bp,
            in_dragon_form,
            in_troll_melee,
            holder_slot,
            carried,
            item_true_sight: items.true_sight,
            item_scepter: items.scepter,
            broken,
            has_item_debuff_immunity,
            book,
            ranks,
            sums: Sums::of(modifiers),
            intermediate: Intermediate::default(),
        }
    }

    fn pool_fraction(&self) -> Fixed {
        let max_hp = self
            .cx
            .stats
            .get(self.entity)
            .map_or(self.now.max_hp, |stats| stats.max_hp);
        let hp = self
            .cx
            .health
            .get(self.entity)
            .map_or(max_hp, |pool| pool.hp);
        StatCurve::CarrierHpFrac.health_factor(hp, max_hp)
    }

    fn fold_resistances(&mut self) {
        let carried_slow_keep =
            rules::NOMINAL_BP - self.carried.as_ref().map_or(0, |c| c.slow_resist_bp);
        let item_slow_keep = self
            .working
            .iter()
            .filter_map(|held| {
                let curve = StatCurve::of(held);
                if held.kind.effect_id() == EffectId::SLARDAR_SPRINT {
                    let stat = crate::game::World::effect_stat(
                        held.kind.effect_id(),
                        &bota_core::Laying::unbonused(0)
                            .with_age(held_elapsed(held), held.ticks_total.unwrap_or_default()),
                    );
                    return Some(rules::NOMINAL_BP - stat.slow_resist_bp);
                }
                let (item, key) = match (held.kind, held.inflictor) {
                    (ModifierKind::UnholyStrength { item, .. }, _) => {
                        (item, "unholy_bonus_slow_resistance")
                    }
                    // Build 6997: a fresh Diffusal slow takes the buffed wearer to 399, not 550.
                    (
                        ModifierKind::SuppressBuff { .. },
                        Some(bota_proto::Inflictor::Item(item)),
                    ) => (item, "slow_resist"),
                    (ModifierKind::SuppressBuff { .. }, _) => {
                        (bota_proto::ItemId::DISPERSER, "slow_resist")
                    }
                    _ => return None,
                };
                let pct = item_def(item).map_or(0, |d| d.value_int(key)).clamp(0, 99);
                let mut bp = pct * rules::NOMINAL_BP / 100;
                if curve == StatCurve::CarrierHpFrac {
                    bp = (Fixed::from_int(bp) * self.pool_fraction()).to_int();
                }
                Some(rules::NOMINAL_BP - bp)
            })
            .fold(rules::NOMINAL_BP, |acc, keep| {
                acc * keep / rules::NOMINAL_BP
            });
        let mut slow_keep = self.working.slow_keep * carried_slow_keep / rules::NOMINAL_BP
            * item_slow_keep
            / rules::NOMINAL_BP;
        // Magnus's Solid Core innate: 24% + 1% per hero level slow resistance and 50% knockback resistance.
        if !self.broken && !self.illusion && self.ranks.learned(AbilityId::SOLID_CORE).is_some() {
            let sc = &MAGNATAUR_SOLID_CORE_V;
            let pct = (sc.slow_resistance.first().int() + self.levels + 1).clamp(0, 99);
            let keep = rules::NOMINAL_BP - pct * rules::NOMINAL_BP / 100;
            slow_keep = slow_keep * keep / rules::NOMINAL_BP;
            let kb_bp = (sc.knockback_reduction.first().int().clamp(0, 100) * rules::NOMINAL_BP
                / 100)
                .clamp(0, rules::NOMINAL_BP);
            self.now.enemy_knockback_resist_bp =
                bota_core::resist_both(self.now.enemy_knockback_resist_bp, kb_bp);
        }
        self.intermediate.slow_keep = slow_keep;
        self.now.slow_resist_bp = rules::NOMINAL_BP - slow_keep;
        let carried_status_keep =
            rules::NOMINAL_BP - self.carried.as_ref().map_or(0, |c| c.status_resist_bp);
        let aeon_status_keep = if self
            .working
            .iter()
            .any(|h| h.kind == ModifierKind::ComboBreaker)
        {
            let pct = item_def(bota_proto::ItemId::AEON_DISK)
                .map_or(75, |d| d.value_int("status_resistance"))
                .clamp(0, 99);
            rules::NOMINAL_BP - pct * rules::NOMINAL_BP / 100
        } else {
            rules::NOMINAL_BP
        };
        self.now.status_resist_bp = rules::NOMINAL_BP
            - (rules::NOMINAL_BP - self.now.status_resist_bp) * self.working.status_keep
                / rules::NOMINAL_BP
                * carried_status_keep
                / rules::NOMINAL_BP
                * aeon_status_keep
                / rules::NOMINAL_BP;
        self.now.illusion_attack_taken_bp = self.working.illusion_damage_keep;
        self.sums.pace.slow_keep_bp = slow_keep;
    }

    fn apply_inventory_and_moon_shard(&mut self) {
        let moon_shard = self.seat_upgrades().moon_shard;
        if let Some(carried) = self.carried {
            add_carried(
                &mut self.now,
                &mut self.bat,
                &mut self.sums,
                &carried,
                self.illusion,
                self.cx.night,
                self.kind.kind == bota_proto::UnitKind::Hero,
            );
        }
        if !self.illusion && moon_shard {
            self.now.attack_speed += Fixed::from_int(bota_core::MOON_SHARD_CONSUMED_AS);
            if self.cx.night {
                self.now.vision += Fixed::from_int(bota_core::MOON_SHARD_CONSUMED_NIGHT_VISION);
            }
        }
    }

    fn apply_talents(&mut self) {
        let Some(book) = self.book else { return };
        self.now.attributes +=
            Attributes::all(rules::ATTRIBUTE_BONUS_POINTS * i32::from(book.attribute_bonus));
        if !book.has_tree() {
            return;
        }
        for index in 0..TalentSlot::COUNT {
            let slot = TalentSlot(index);
            if book.talents.has(slot)
                && let Some(bonus) = book.talent_key(slot).and_then(stat_talent)
            {
                self.apply_talent(bonus);
            }
        }
    }

    fn apply_talent(&mut self, bonus: StatTalent) {
        let night = self.cx.night;
        let now = &mut self.now;
        let illusion = self.illusion;
        let sums = &mut self.sums;
        match bonus {
            StatTalent::Hp(v) => now.max_hp += Fixed::from_int(v),
            StatTalent::Mana(v) => now.max_mana += Fixed::from_int(v),
            StatTalent::HpRegen(tenths) => self.intermediate.talent_hp_regen_tenths += tenths,
            StatTalent::MpRegen(tenths) => self.intermediate.talent_mp_regen_tenths += tenths,
            StatTalent::Strength(v) => now.attributes.strength += Fixed::from_int(v),
            StatTalent::Agility(v) => now.attributes.agility += Fixed::from_int(v),
            StatTalent::Intelligence(v) => {
                now.attributes.intelligence += Fixed::from_int(v);
            }
            StatTalent::AllStats(v) => now.attributes += Attributes::all(v),
            StatTalent::Armor(v) => now.armor += kept(illusion, Fixed::from_int(v)),
            StatTalent::MovementSpeed(v) => now.move_speed += Fixed::from_int(v),
            StatTalent::AttackDamage(v) => sums.bonus_damage += kept(illusion, v),
            StatTalent::AttackBaseDamage(v) => now.damage += kept(illusion, v),
            StatTalent::AttackSpeed(v) => now.attack_speed += Fixed::from_int(v),
            StatTalent::AttackRange(v) => now.attack_range += Fixed::from_int(v),
            StatTalent::CastRange(v) => now.cast_range_bonus += v,
            StatTalent::MagicResistance(v) => {
                self.intermediate.talent_magic_resist_pct += kept(illusion, v);
            }
            StatTalent::Evasion(v) => {
                let ev = u8::try_from(v.clamp(0, 100)).unwrap_or(0);
                now.evasion = now.evasion.or(Odds::percent(ev));
            }
            StatTalent::Lifesteal(v) => now.lifesteal_pct += v,
            StatTalent::SpellLifesteal(v) => now.spell_lifesteal_pct += v,
            StatTalent::SpellAmp(v) => now.spell_amp_pct += v,
            StatTalent::SpellAoe(v) => now.aoe_bonus += v,
            StatTalent::CooldownReduction(v) => {
                let cut_bp =
                    (v * rules::NOMINAL_BP / 100).clamp(-rules::NOMINAL_BP, rules::NOMINAL_BP);
                now.cooldown_rate_bp = cut_rate(now.cooldown_rate_bp, cut_bp);
            }
            StatTalent::ManaReduction(v) => {
                let cut_bp =
                    (v * rules::NOMINAL_BP / 100).clamp(-rules::NOMINAL_BP, rules::NOMINAL_BP);
                now.mana_cost_rate_bp = cut_rate(now.mana_cost_rate_bp, cut_bp);
                now.mana_loss_rate_bp = cut_rate(now.mana_loss_rate_bp, cut_bp);
            }
            StatTalent::StatusResistance(v) => {
                let keep = (100 - v.clamp(-100, 100)).max(0);
                now.status_resist_bp =
                    rules::NOMINAL_BP - (rules::NOMINAL_BP - now.status_resist_bp) * keep / 100;
            }
            StatTalent::SlowResistance(v) => {
                let keep = (100 - v.clamp(0, 100)).max(0);
                sums.pace.slow_keep_bp = sums.pace.slow_keep_bp * keep / 100;
                now.slow_resist_bp = rules::NOMINAL_BP - sums.pace.slow_keep_bp;
            }
            StatTalent::NightVision(v) => {
                if night {
                    now.vision += Fixed::from_int(v);
                }
            }
            StatTalent::Cleave(_) => {}
        }
    }

    fn apply_modifier_attributes(&mut self) {
        let held = |of: fn(u32) -> ModifierKind| self.modifiers.map_or(0, |mods| mods.count_of(of));
        // A Break leaves the flesh heap whole, and the souls held work on.
        add_heap(&mut self.now, held(ModifierKind::flesh_heap), self.book);
        for m in self.working.iter() {
            if let Some(crate::game::ModifierRuntime::AttributeShift(points)) =
                self.cx.modifiers.runtime(m)
            {
                self.now.attributes.strength -= points;
                self.now.attributes.agility += points;
                self.intermediate.attribute_shift_str -= points;
            }
            match m.kind {
                ModifierKind::SwiftBlink { bonus_agi, .. } => {
                    self.now.attributes.agility += Fixed::from_int(bonus_agi);
                }
                ModifierKind::UnholyStrength {
                    item, ramp_ticks, ..
                } => {
                    self.now.attributes.strength +=
                        bota_core::unholy_strength_bonus_str(item, ramp_ticks);
                }
                ModifierKind::StatMod { effect, delta, .. } => {
                    add_attributes(&mut self.now.attributes, delta);
                    if effect == bota_proto::EffectId::BREAK_OF_DAWN && !self.cx.night {
                        let max_pct = bota_core::heroes::dawnbreaker::BREAK_OF_DAWN_DATA
                            .find("max_vision_pct")
                            .map_or(15, |v| v.at(0).int());
                        let own_day =
                            self.cx.solar_days.iter().any(|day| {
                                day.owner == self.entity && day.until > self.cx.water_tick
                            });
                        let (left, length) = if own_day {
                            (1u32, 1u32)
                        } else {
                            self.cx.natural_day_share.unwrap_or((1, 1))
                        };
                        let denom = 100 * i64::from(length.max(1));
                        let bonus = ((i64::from(self.now.vision.to_int())
                            * i64::from(max_pct)
                            * i64::from(left)
                            + denom
                            - 1)
                            / denom) as i32;
                        self.now.vision += Fixed::from_int(bonus);
                    }
                }

                ModifierKind::Stacks {
                    effect,
                    stacks,
                    per_stack,
                    ..
                } => {
                    stacked_attributes(
                        &mut self.now,
                        &mut self.sums,
                        effect,
                        stacks,
                        per_stack,
                        self.kind,
                        self.levels,
                        self.broken,
                    );
                }
                ModifierKind::BoneChill {
                    stacks,
                    str_loss_milli,
                    ..
                } => {
                    let loss = Fixed::from_ratio(
                        i32::from(stacks).saturating_mul(i32::from(str_loss_milli)),
                        1000,
                    );
                    self.now.attributes.strength =
                        (self.now.attributes.strength - loss).max(Fixed::ZERO);
                }
                _ => apply_intelligence_modifier(&mut self.now, self.cx, self.entity, m),
            }
        }
    }

    fn apply_attribute_overrides_and_turn_rate(&mut self) {
        add_essence_shift(&mut self.now, self.cx.modifiers.get(self.entity));
        if self.working.has(EffectId::FLESH_GOLEM) {
            let fg_data = &UNDYING_FLESH_GOLEM_V;
            let str_pct = if let Some(book) = self.book {
                let idx = self
                    .ranks
                    .learned(AbilityId::FLESH_GOLEM)
                    .map_or(0, |s| usize::from(s.level - 1).min(2));
                book.lv_talented(&fg_data.str_percentage, idx).int()
            } else {
                fg_data.str_percentage.value.levels[0].int()
            };
            if str_pct != 0 {
                self.now.attributes.strength =
                    self.now.attributes.strength * Fixed::from_ratio(100 + str_pct, 100);
            }
        }
        if let Some(carried) = &self.carried
            && carried.intelligence_pct != 0
        {
            self.now.attributes.intelligence = self.now.attributes.intelligence
                * Fixed::from_ratio(100 + carried.intelligence_pct, 100);
        }
        if !self.illusion && self.working.has(EffectId::ORACLE_DECK_THE_WORLD) {
            let percent = ORACLE_DIVINERS_DECK_V.int_bonus_pct.at(0).int();
            self.now.attributes.intelligence =
                self.now.attributes.intelligence * Fixed::from_ratio(100 + percent, 100);
        }
        // Ogre Magi's Dumb Luck innate: locks Intelligence to 0 and grants max mana/regen from STR.
        if let Some(book) = self.book
            && self.ranks.learned(AbilityId::DUMB_LUCK).is_some()
        {
            self.now.attributes.intelligence = Fixed::ZERO;
            let mana_per_str = book.lv_talented(&DUMB_LUCK_V.mana_per_str, 0).0;
            let regen_per_str = book.lv_talented(&DUMB_LUCK_V.mana_regen_per_str, 0).0;
            let str_pts = self.now.attributes.strength.to_int().max(0);
            self.now.max_mana += Fixed::from_ratio(str_pts * mana_per_str, 1000);
            self.intermediate.dumb_luck_mp_regen_milli = str_pts * regen_per_str;
        }
        if self.working.has(EffectId::SUPER_BLOOM) {
            let percent = super_bloom_value(&OVERGROWTH_V.strength_bonus);
            self.now.attributes.strength =
                self.now.attributes.strength * Fixed::from_ratio(100 + percent, 100);
        }
        let mut turn_rate = i32::from(self.now.turn_rate);
        if turn_rate > 0 {
            let napalm_slow = self
                .working
                .effect(EffectId::STICKY_NAPALM)
                .map(|held| napalm_turn_slow(held, self.cx.abilities))
                .max()
                .unwrap_or(0);
            if napalm_slow != 0 {
                turn_rate = (turn_rate * (100 - napalm_slow) / 100).max(1);
            }
            if self.working.has(EffectId::STONE_GAZE_FACING) {
                let gaze_slow = MEDUSA_STONE_GAZE_V.slow.first().int().clamp(0, 99);
                turn_rate = (turn_rate * (100 - gaze_slow) / 100).max(1);
            }
            if self.working.has(EffectId::FOCUSFIRE) {
                turn_rate = (turn_rate * 3).min(i32::from(u16::MAX));
            }
            self.now.turn_rate = turn_rate as u16;
        }
        let (attribute_secondary_pct, attribute_damage_pct) =
            attribute_scales(self.book, self.broken, self.illusion);
        from_attributes(&mut self.now, attribute_secondary_pct, attribute_damage_pct);
        if self.intermediate.attribute_shift_str != Fixed::ZERO {
            self.now.shift_hp_bonus = bota_core::strength_health(self.now.attributes.strength)
                - bota_core::strength_health(
                    self.now.attributes.strength - self.intermediate.attribute_shift_str,
                );
        }
        self.intermediate.attribute_secondary_pct = attribute_secondary_pct;
        self.intermediate.attribute_damage_pct = attribute_damage_pct;
    }

    fn apply_base_defenses(&mut self) {
        let held = |of: fn(u32) -> ModifierKind| self.modifiers.map_or(0, |mods| mods.count_of(of));
        let wears = |kind| {
            self.modifiers
                .is_some_and(|mods| mods.active().any(|held| held.kind == kind))
        };
        // Elder Titan's Natural Order base magic resistance reduction (before item/talent/modifier MR).
        let no_mr_pct = self
            .working
            .effect(EffectId::NATURAL_ORDER_MAGIC_RESIST)
            .filter_map(|h| self.cx.modifiers.cached_radius(h))
            .max()
            .unwrap_or(0)
            .clamp(0, 100);
        if no_mr_pct > 0 {
            self.now.magic_resist_bp = self.now.magic_resist_bp * (100 - no_mr_pct) / 100;
        }
        self.now.move_speed += bright_speed_bonus(
            self.now.attributes.intelligence,
            self.book,
            self.broken,
            self.working.has(EffectId::SPIRIT_FORM),
        );
        add_magic_resist_pct(
            &mut self.now,
            self.intermediate.talent_magic_resist_pct,
            false,
        );
        let base_armor = Fixed::from_ratio(
            self.kind.armor * 2 + self.kind.per_upgrade.armor_halves * self.steps,
            2,
        ) + agility_armor(self.now.attributes);
        self.now.base_armor = base_armor;
        if let Some(carried) = &self.carried {
            add_carried_shares(
                &mut self.now,
                carried,
                self.illusion,
                self.kind.attack_speed,
            );
        }
        self.sums.bonus_damage += kept(
            self.illusion,
            soul_damage(held(ModifierKind::souls), self.levels + 1),
        );
        if wears(ModifierKind::SpellImmunity) && !self.has_item_debuff_immunity && !self.illusion {
            add_magic_resist_pct(&mut self.now, 60, true);
        }
    }

    fn set_wearer(&mut self) {
        let held = |of: fn(u32) -> ModifierKind| self.modifiers.map_or(0, |mods| mods.count_of(of));
        self.intermediate.wearer = Wearer {
            base_armor: self.now.base_armor_for_damage(),
            health_fraction: self.pool_fraction(),
            hero: self.kind.kind == bota_proto::UnitKind::Hero,
            ranged: self.now.projectile_speed.is_some(),
            illusion: self.illusion,
            sheltered_by_fountain: self.kind.fountain_shelters,
            night: self.cx.night,
            hero_level: (self.levels + 1).clamp(1, i32::from(u8::MAX)) as u8,
            broken: self.broken,
            artifact_potency: super::item_runtime::neutral::artifact_potency(
                self.cx
                    .inventory
                    .get(self.entity)
                    .and_then(|bag| bag.neutral)
                    .map_or(0, |slot| {
                        self.cx.neutral_items.curio_bonus(slot.artifact.owner)
                    }),
                self.now.bonus_potency_pct,
            ),
            melee_range_bonus: self.carried.as_ref().map_or(0, |c| c.melee_range),
            finger_kills: held(ModifierKind::finger_kills),
            finger_per_kill: self.book.map_or(rules::FINGER_DAMAGE_PER_KILL, |b| {
                b.talented(rules::FINGER_DAMAGE_PER_KILL_VALUE, 0).int()
            }),
            culling_level: self
                .ranks
                .slot(AbilityId::CULLING_BLADE)
                .map_or(0, |s| usize::from(s.level.max(1) - 1)),
        };
    }

    fn apply_insurmountable(&mut self) {
        if !self.broken
            && !self.illusion
            && self.ranks.learned(AbilityId::TINY_INSURMOUNTABLE).is_some()
        {
            let str_int = self.now.attributes.strength.to_int().max(0);
            let add_slow_bp = (str_int
                * TINY_INSURMOUNTABLE_V.str_to_slow_resist_pct.value.levels[0].int())
            .clamp(0, rules::NOMINAL_BP);
            let add_status_bp = (str_int
                * TINY_INSURMOUNTABLE_V.str_to_status_resist_pct.value.levels[0].int())
            .clamp(0, rules::NOMINAL_BP);
            self.sums.pace.slow_keep_bp = (i64::from(self.sums.pace.slow_keep_bp)
                * i64::from(rules::NOMINAL_BP - add_slow_bp)
                / i64::from(rules::NOMINAL_BP)) as i32;
            self.now.slow_resist_bp = rules::NOMINAL_BP - self.sums.pace.slow_keep_bp;
            let status_keep = (i64::from(rules::NOMINAL_BP - self.now.status_resist_bp)
                * i64::from(rules::NOMINAL_BP - add_status_bp)
                / i64::from(rules::NOMINAL_BP)) as i32;
            self.now.status_resist_bp = rules::NOMINAL_BP - status_keep;
        }
    }

    fn apply_modifier_combat_stats(&mut self) {
        let wearer = self.intermediate.wearer;
        if let Some(carried) = &self.carried {
            self.sums.pace.change(carried.move_speed_pct);
        }
        add_modifiers(
            &mut self.now,
            &mut self.bat,
            &mut self.sums,
            self.working.iter(),
            wearer,
            self.entity,
            self.cx,
        );
        // Elder Titan's Natural Order base armor reduction aura.
        let no_armor_pct = self
            .working
            .effect(EffectId::NATURAL_ORDER_ARMOR)
            .filter_map(|h| self.cx.modifiers.cached_radius(h))
            .max()
            .unwrap_or(0)
            .clamp(0, 100);
        if no_armor_pct > 0 {
            self.now.set_armor_for_damage(
                self.now.armor_for_damage() - wearer.base_armor * i64::from(no_armor_pct) / 100,
            );
        }
        // Sniper's Take Aim passive attack range bonus (breakable, inherited by illusions).
        if wearer.ranged
            && !wearer.broken
            && let Some(book) = self.book
            && let Some(slot) = self.ranks.learned(AbilityId::TAKE_AIM)
        {
            self.now.attack_range += Fixed::from_int(
                book.talented(
                    rules::TAKE_AIM_PASSIVE_RANGE_VALUE,
                    usize::from(slot.level - 1),
                )
                .trunc(),
            );
        }
    }

    fn apply_defense_and_lifesteal_passives(&mut self) {
        let wearer = self.intermediate.wearer;
        // Viper's Corrosive Skin passive MR (+10/15/20/25%, ramped up to +50% in Nethertoxin).
        if !wearer.broken
            && !wearer.illusion
            && let Some(cs_level) = self
                .ranks
                .learned(AbilityId::CORROSIVE_SKIN)
                .map(|s| usize::from(s.level - 1))
        {
            let base_pct =
                bota_core::ability_rank_value(&rules::CORROSIVE_SKIN_MAGIC_RESIST, cs_level);
            let ramp = u32::from(rules::NETHERTOXIN_MAX_DURATION_TICKS).max(1);
            let boost_ticks = u32::from(self.cx.viper.boost_ticks(self.entity)).min(ramp);
            let resist_bp = (i64::from(base_pct)
                * i64::from(rules::NOMINAL_BP)
                * (100 * i64::from(ramp) + 50 * i64::from(boost_ticks))
                / (10_000 * i64::from(ramp)))
            .clamp(
                i64::from(rules::MIN_MAGIC_RESIST_BP),
                i64::from(rules::NOMINAL_BP),
            ) as i32;
            self.now.magic_resist_bp = bota_core::resist_both(self.now.magic_resist_bp, resist_bp);
        }
        apply_shrink_ray_to_pool(&mut self.now, &self.working);
        if self.working.has(EffectId::TINKER_WARP_GRENADE) {
            apply_warp_flare_range_cut(&mut self.now);
        }
        // Wraith King's Vampiric Spirit innate lifesteal (inherited by skeletons).
        if !wearer.broken
            && !wearer.illusion
            && let Some(book) = self.book
            && self.ranks.learned(AbilityId::VAMPIRIC_SPIRIT).is_some()
        {
            let base = book.talented(VAMPIRIC_SPIRIT_V.vampiric_aura.value, 0);
            self.now.lifesteal_pct += (base.0 + 500 * i32::from(wearer.hero_level)) / 1000;
        }
        if let Some(wk) = self.working.iter().find_map(|h| match h.kind {
            ModifierKind::BoneGuardSummon { .. } => h.source,
            _ => None,
        }) && let Some(wk_book) = self.cx.abilities.get(wk)
            && wk_book
                .slots
                .iter()
                .any(|s| s.id == AbilityId::VAMPIRIC_SPIRIT && s.level > 0)
            && !self
                .cx
                .modifiers
                .get(wk)
                .is_some_and(crate::game::has_break)
        {
            let wk_lvl = i32::from(self.cx.level.get(wk).map_or(1, |l| l.0.max(1)));
            let base = wk_book.talented(VAMPIRIC_SPIRIT_V.vampiric_aura.value, 0);
            self.now.lifesteal_pct += (base.0 + 500 * wk_lvl) / 1000;
        }
        // Marci Bodyguard self & allied lifesteal share, Anti-Mage Counterspell, Dark Seer Aggrandize.
        if !wearer.broken
            && !wearer.illusion
            && let Some(book) = self.book
        {
            if let Some(slot) = self.ranks.learned(AbilityId::MARCI_BODYGUARD) {
                let idx = usize::from(slot.level - 1).min(3);
                self.now.lifesteal_pct += book
                    .lv_talented(&MARCI_BODYGUARD_V.lifesteal_pct, idx)
                    .int();
                self.sums.damage_pct +=
                    book.lv_talented(&MARCI_BODYGUARD_V.bonus_damage, idx).int();
            }
            if let Some(slot) = self.ranks.learned(AbilityId::COUNTERSPELL) {
                let mr_pct = book
                    .lv_talented(&CS_V.magic_resistance, usize::from(slot.level - 1))
                    .int();
                add_magic_resist_pct(&mut self.now, mr_pct, false);
            }
        }
        if let Some(marci) = self.working.iter().find_map(|h| {
            (h.kind.effect_id() == EffectId::MARCI_BODYGUARDED)
                .then_some(h.source)
                .flatten()
        }) && let Some(m_book) = self.cx.abilities.get(marci)
            && let Some(slot) = m_book
                .slots
                .iter()
                .find(|s| s.id == AbilityId::MARCI_BODYGUARD && s.level > 0)
        {
            let idx = usize::from(slot.level - 1).min(3);
            let ls = m_book
                .lv_talented(&MARCI_BODYGUARD_V.lifesteal_pct, idx)
                .int();
            let share = MARCI_BODYGUARD_V.max_partner_penalty.at(0).int().max(0);
            self.now.lifesteal_pct += (ls * share) / 100;
        }
        if !wearer.broken && !wearer.illusion && self.ranks.slot(AbilityId::AGGRANDIZE).is_some() {
            let ratio_milli = AGGRANDIZE_V
                .int_to_atkspd
                .value
                .levels
                .first()
                .map_or(1000, |d| d.0);
            let bonus_as_raw =
                (i64::from(self.now.attributes.intelligence.raw) * i64::from(ratio_milli) / 1000)
                    .clamp(0, i64::from(i32::MAX)) as i32;
            self.now.attack_speed += Fixed { raw: bonus_as_raw };
        }
        // PA Immaterial evasion, Leshrac Defilement & DK Wyrm's Wrath AoE, DK Dragon Blood.
        if !wearer.broken
            && let Some(book) = self.book
            && let Some(slot) = self.ranks.learned(AbilityId::IMMATERIAL)
        {
            let ev_pct = book
                .lv_talented(&IMMAT_V.evasion, usize::from(slot.level - 1))
                .int();
            self.now.evasion = self.now.evasion.or(Odds::percent(
                u8::try_from(ev_pct.clamp(0, 100)).unwrap_or(0),
            ));
        }
        if !wearer.broken && !wearer.illusion {
            if self.ranks.learned(AbilityId::DEFILEMENT).is_some() {
                let bonus = self
                    .now
                    .attributes
                    .intelligence
                    .max(Fixed::ZERO)
                    .mul_ratio(DEFILEMENT_V.aoe_per_int.at(0).0, 1000);
                let whole = bonus.to_int();
                self.now.aoe_bonus = self.now.aoe_bonus.saturating_add(whole);
                self.now.aoe_bonus_fraction = bonus - Fixed::from_int(whole);
            }
            if let Some(book) = self.book {
                if let Some(slot) = self.ranks.learned(AbilityId::WYRMS_WRATH) {
                    let idx = usize::from(slot.level - 1).min(3);
                    self.now.aoe_bonus += book
                        .talented(DRAGON_KNIGHT_WYRMS_WRATH_V.bonus_aoe.value, idx)
                        .int();
                }
                if self.ranks.learned(AbilityId::DRAGON_BLOOD).is_some() {
                    let db = &DRAGON_KNIGHT_DRAGON_BLOOD_V;
                    let mult_pct = if self.in_dragon_form {
                        100 + book
                            .lv_talented(&db.regen_and_armor_multiplier_during_dragon_form, 0)
                            .int()
                    } else {
                        100
                    };
                    let lvl_milli = 500 * i32::from(wearer.hero_level);
                    let armor_base = book.lv_talented(&db.armor, 0).0 + lvl_milli;
                    let regen_base = book.lv_talented(&db.health_regen, 0).0 + lvl_milli;
                    self.now.armor += Fixed::from_ratio(armor_base * mult_pct, 100_000);
                    self.intermediate.dragon_blood_regen_milli = regen_base * mult_pct / 100;
                }
            }
        }
    }

    fn apply_berserkers_blood(&mut self) {
        let wearer = self.intermediate.wearer;
        let mut berserkers_hp_regen_per_tick = Fixed::ZERO;
        if !wearer.broken
            && !wearer.illusion
            && let Some(book) = self.book
            && let Some(slot) = self.ranks.learned(AbilityId::BERSERKERS_BLOOD)
            && self.now.max_hp > Fixed::ZERO
        {
            let idx = usize::from(slot.level - 1);
            let bb = BERSERKERS_BLOOD_V;
            let hp_now = self
                .cx
                .health
                .get(self.entity)
                .map_or(self.now.max_hp, |h| {
                    h.hp.clamp(Fixed::ZERO, self.now.max_hp)
                });
            let thresh_pct = book
                .lv_talented(&bb.hp_threshold_max, idx)
                .int()
                .clamp(0, 99);
            let missing_raw = (self.now.max_hp.raw - hp_now.raw).max(0);
            let denom_raw =
                (i64::from(self.now.max_hp.raw) * i64::from(100 - thresh_pct) / 100).max(1);
            let ratio_bp = bota_core::heroes::huskar::berserkers_blood_scale_bp(
                i64::from(missing_raw),
                denom_raw,
            );
            let max_as = book.lv_talented(&bb.maximum_attack_speed, idx).int();
            self.now.attack_speed += Fixed::from_ratio(
                (i64::from(max_as) * ratio_bp).clamp(0, i64::from(i32::MAX)) as i32,
                10_000,
            );
            let max_mr_pct = book.lv_talented(&bb.maximum_magic_resist, idx).int();
            let mr_bp = (i64::from(max_mr_pct) * i64::from(rules::NOMINAL_BP) / 100 * ratio_bp
                / 10_000)
                .clamp(0, i64::from(rules::NOMINAL_BP)) as i32;
            if mr_bp > 0 {
                self.now.magic_resist_bp = bota_core::resist_both(self.now.magic_resist_bp, mr_bp);
            }
            let max_regen_pct = book.lv_talented(&bb.maximum_health_regen, idx).int();
            let per_sec_raw =
                i64::from(self.now.attributes.strength.raw) * i64::from(max_regen_pct) / 100
                    * ratio_bp
                    / 10_000;
            berserkers_hp_regen_per_tick = Fixed {
                raw: (per_sec_raw / i64::from(rules::TICKS_PER_SECOND))
                    .clamp(0, i64::from(i32::MAX)) as i32,
            };
        }
        self.intermediate.berserkers_hp_regen_per_tick = berserkers_hp_regen_per_tick;
    }

    fn apply_golem_neutrals_and_summons(&mut self) {
        let wearer = self.intermediate.wearer;
        if self.kind.kind == bota_proto::UnitKind::Hero || bota_core::kind_def(self.kind.kind).creep
        {
            let controller = self
                .holder_slot
                .and_then(|slot| self.cx.seats.iter().find(|seat| seat.slot == slot))
                .and_then(|seat| seat.unit)
                .and_then(|hero| self.cx.abilities.get(hero));
            beastmaster_talents(
                &mut self.now,
                &mut self.sums,
                controller.or(self.book),
                wearer,
                self.kind.damage > 0,
            );
        }
        super::broodmother::apply_broodmother_stats(
            &mut self.now,
            &mut self.bat,
            self.working.iter(),
            self.book,
            self.cx.modifiers,
        );
        self.now.damage +=
            visage_damage_bonus(self.entity, self.cx.abilities, self.cx.timed_summons);
        if !wearer.broken {
            self.sums.fractional_damage_bp = stone_caller_damage_bp(
                self.entity,
                self.book,
                wearer.hero_level,
                self.cx.ability_charges,
                self.working.has(EffectId::STONE_CALLER_BUFF),
            );
        }
    }

    fn apply_hunter_and_fiery_soul(&mut self) {
        let wearer = self.intermediate.wearer;
        if self.cx.night
            && !wearer.broken
            && let Some(book) = self.book
            && self.ranks.learned(AbilityId::HUNTER_IN_THE_NIGHT).is_some()
        {
            let has_scepter = self.seat_upgrades().scepter_blessing || self.item_scepter;
            let data = &HUNTER_IN_THE_NIGHT_V;
            let eval = |v: &bota_core::Lv| {
                eval_hero_level_milli(v.value, wearer.hero_level, Some(book), has_scepter) / 1000
            };
            let ms_pct = eval(&data.bonus_movement_speed_pct_night);
            let bonus_as = eval(&data.bonus_attack_speed_night);
            let sr_pct = eval(&data.bonus_status_resist_night).clamp(0, 99);
            if ms_pct != 0 {
                self.sums.pace.change(ms_pct);
            }
            if bonus_as != 0 {
                self.now.attack_speed += Fixed::from_int(bonus_as);
            }
            if sr_pct > 0 {
                let keep = rules::NOMINAL_BP - sr_pct * rules::NOMINAL_BP / 100;
                self.now.status_resist_bp = rules::NOMINAL_BP
                    - (rules::NOMINAL_BP - self.now.status_resist_bp) * keep / rules::NOMINAL_BP;
            }
        }
        if self.working.has(EffectId::GLACIER_HILLTOP) {
            self.now.glacier_high_ground = true;
        }
        if !wearer.broken
            && let Some(book) = self.book
            && let Some(slot) = self.ranks.learned(AbilityId::FIERY_SOUL)
            && let Some(stacks) = self
                .working
                .effect(EffectId::LINA_FIERY_SOUL)
                .find_map(|h| match h.kind {
                    ModifierKind::Stacks { stacks, .. } => Some(stacks),
                    _ => None,
                })
        {
            let lvl = usize::from(slot.level - 1);
            let as_per = book
                .lv_talented(&FIERY_SOUL_V.fiery_soul_attack_speed_bonus, lvl)
                .int();
            self.now.attack_speed += Fixed::from_int(as_per * i32::from(stacks));
            let ms_milli = book
                .lv_talented(&FIERY_SOUL_V.fiery_soul_move_speed_bonus, lvl)
                .0;
            self.sums.pace.change_bp(ms_milli * i32::from(stacks) / 10);
        }
        // Clinkz Death Pact bonus max HP.
        if !wearer.illusion
            && wears_effect(self.modifiers, EffectId::CLINKZ_DEATH_PACT)
            && let Some(entry) = self
                .cx
                .clinkz
                .death_pact_hp
                .iter()
                .find(|e| e.unit == self.entity)
            && entry.bonus_hp > 0
        {
            self.now.max_hp += Fixed::from_int(entry.bonus_hp);
        }
    }

    fn apply_clockwerk_stats(&mut self) {
        let wearer = self.intermediate.wearer;
        let overclocking = &RATTLETRAP_OVERCLOCKING_V;
        let cog_proximity = self.cx.rattletrap.cog_rings.iter().any(|ring| {
            ring.owner == self.entity
                && self.cx.transform.get(self.entity).is_some_and(|at| {
                    ring.cogs.iter().any(|cog| {
                        self.cx
                            .health
                            .get(cog.unit)
                            .is_some_and(|hp| hp.hp > Fixed::ZERO)
                            && self.cx.transform.get(cog.unit).is_some_and(|cog| {
                                at.pos.within(
                                    cog.pos,
                                    rules::units(overclocking.cogs_radius.first().int()),
                                )
                            })
                    })
                })
        });
        if cog_proximity
            && !wearer.illusion
            && wears_effect(self.modifiers, EffectId::OVERCLOCKING)
            && self.now.armor > Fixed::ZERO
        {
            let pct = overclocking.bonus_armor_pct.first().int();
            if pct > 0 {
                self.now.set_armor_for_damage(
                    self.now.armor_for_damage() * (100 + i64::from(pct)) / 100,
                );
            }
        }
        if !wearer.broken
            && !wearer.illusion
            && self.ranks.learned(AbilityId::ARMOR_POWER).is_some()
        {
            let bonus_bp = (i64::from(self.now.armor.raw)
                * bota_core::heroes::rattletrap::ARMOR_POWER_PER_ARMOR
                / (i64::from(Fixed::ONE.raw) * 1_000)) as i32;
            self.now.physical_amp_bp = self.now.physical_amp_bp.saturating_add(bonus_bp);
            self.now.magic_amp_bp = self.now.magic_amp_bp.saturating_add(bonus_bp);
            self.now.pure_amp_bp = self.now.pure_amp_bp.saturating_add(bonus_bp);
        }
        if self.modifiers.is_some_and(|mods| {
            mods.active().any(|held| {
                matches!(
                    held.kind,
                    ModifierKind::StatMod {
                        effect: EffectId::JETPACK,
                        flags,
                        ..
                    } if flags.has(bota_core::ModFlags::FLIES)
                )
            })
        }) {
            let rate = RATTLETRAP_JETPACK_V.turn_rate.first().int();
            self.now.turn_rate = (i32::from(self.now.turn_rate) * (100 - rate) / 100).max(1) as u16;
        }
    }

    fn apply_combat_passives(&mut self) {
        let wearer = self.intermediate.wearer;
        // Templar Assassin's Psi Blades & Refraction.
        if wearer.ranged
            && !wearer.broken
            && let Some(book) = self.book
            && let Some(slot) = self.ranks.learned(AbilityId::PSI_BLADES)
        {
            let idx = usize::from(slot.level - 1).min(3);
            self.now.attack_range += Fixed::from_int(
                book.lv_talented(&TEMPLAR_ASSASSIN_PSI_BLADES_V.bonus_attack_range, idx)
                    .int(),
            );
        }
        if !wearer.illusion
            && self
                .working
                .effect(EffectId::REFRACTION_DAMAGE)
                .any(|h| matches!(h.kind, ModifierKind::Stacks { stacks, .. } if stacks > 0))
        {
            let idx = self
                .ranks
                .slot(AbilityId::REFRACTION)
                .map_or(0, |s| usize::from(s.level.max(1) - 1).min(3));
            let has_shard = self.seat_upgrades().shard;
            self.now.damage += TEMPLAR_ASSASSIN_REFRACTION_V
                .bonus_damage
                .value
                .talented(idx, |k| {
                    (k == "special_bonus_shard" && has_shard)
                        || self.book.is_some_and(|b| b.has_talent_key(k))
                })
                .int();
        }
        if !wearer.illusion {
            apply_enchant_talents(&mut self.now, self.book);
        }
        if self.in_troll_melee
            && !wearer.broken
            && let Some(book) = self.book
            && let Some(slot) = self.ranks.learned(AbilityId::BERSERKERS_RAGE)
        {
            let idx = usize::from(slot.level - 1).min(3);
            self.now.move_speed += Fixed::from_int(
                book.lv_talented(&TROLL_WARLORD_BERSERKERS_RAGE_V.bonus_move_speed, idx)
                    .int(),
            );
        }
        if self.working.has(EffectId::BATTLE_TRANCE) {
            let idx = self
                .ranks
                .slot(AbilityId::BATTLE_TRANCE)
                .map_or(0, |s| usize::from(s.level.max(1) - 1).min(2));
            self.now.lifesteal_pct += TROLL_WARLORD_BATTLE_TRANCE_V.lifesteal.at(idx).int();
        }
    }

    fn apply_equilibrium(&mut self) {
        let wearer = self.intermediate.wearer;
        let mut equilibrium_heal_amp_bp = 0;
        if !wearer.broken
            && !wearer.illusion
            && self.ranks.learned(AbilityId::WISP_EQUILIBRIUM).is_some()
        {
            let max_dmg_milli = eval_hero_level_milli(
                EQUILIBRIUM_V.damage_amplification.value,
                wearer.hero_level,
                None,
                false,
            );
            let max_heal_milli = eval_hero_level_milli(
                EQUILIBRIUM_V.heal_amplification.value,
                wearer.hero_level,
                None,
                false,
            );
            let hp_raw = self
                .cx
                .health
                .get(self.entity)
                .map_or(self.now.max_hp.raw, |h| h.hp.raw);
            let max_raw = self.now.max_hp.raw.max(1);
            let hp_frac_bp =
                ((i64::from(hp_raw) * 10_000) / i64::from(max_raw)).clamp(0, 10_000) as i32;
            let dmg_amp_bp = ((i64::from(max_dmg_milli) * i64::from(hp_frac_bp)) / 100_000) as i32;
            self.now.physical_amp_bp += dmg_amp_bp;
            self.now.magic_amp_bp += dmg_amp_bp;
            self.now.pure_amp_bp += dmg_amp_bp;
            equilibrium_heal_amp_bp =
                ((i64::from(max_heal_milli) * i64::from(10_000 - hp_frac_bp)) / 100_000) as i32;
        }
        self.intermediate.equilibrium_heal_amp_bp = equilibrium_heal_amp_bp;
    }

    fn apply_armor_and_item_debuffs(&mut self) {
        let wearer = self.intermediate.wearer;
        // Tier 4 tower Barracks Reinforcement (Dota 7.40+): +4 bonus armor per standing allied barracks.
        if self.kind.kind == bota_proto::UnitKind::Tower
            && self.kind.max_hp == bota_core::TOWERS[3].max_hp
            && self.kind.armor == bota_core::TOWERS[3].armor
            && let Some(side) = self.cx.team.get(self.entity)
        {
            let standing = self
                .cx
                .entities
                .iter()
                .filter(|&e| {
                    self.cx
                        .def
                        .get(e)
                        .is_some_and(|d| d.0.kind == bota_proto::UnitKind::Barracks)
                        && self.cx.team.get(e) == Some(side)
                        && self.cx.health.get(e).is_some_and(|h| h.hp > Fixed::ZERO)
                })
                .count()
                .min(6) as i32;
            if standing > 0 {
                self.now.armor += Fixed::from_int(standing * 4);
            }
        }
        // Axe's One Man Army innate: +50% of final total armor as bonus Strength while solo.
        if !wearer.broken && !wearer.illusion {
            let bonus_str = self
                .working
                .iter()
                .filter_map(|held| {
                    let ModifierKind::OneManArmy { linger_ticks } = held.kind else {
                        return None;
                    };
                    let lingers = u32::from(rules::ONE_MAN_ARMY_LINGER_TICKS);
                    let laying = bota_core::Laying::unbonused(0)
                        .with_wearer_armor(self.now.armor)
                        .with_age(lingers.saturating_sub(u32::from(linger_ticks)), lingers);
                    Some(crate::game::World::effect_stat(held.kind.effect_id(), &laying).strength)
                })
                .max()
                .unwrap_or_default();
            if bonus_str > Fixed::ZERO {
                let old_attr = self.now.attributes;
                self.now.attributes.strength += bonus_str;
                self.now.max_hp += Fixed::from_int(
                    bota_core::strength_health(self.now.attributes.strength)
                        - bota_core::strength_health(old_attr.strength),
                );
                self.now.damage += scaled_primary_damage(
                    self.now.attributes,
                    self.kind.primary,
                    self.intermediate.attribute_damage_pct,
                ) - scaled_primary_damage(
                    old_attr,
                    self.kind.primary,
                    self.intermediate.attribute_damage_pct,
                );
            }
        }
        // Tiny's Grow passive: armor, damage, move speed, and percentage attack speed reduction (-35%).
        // Grow is not breakable in Dota 7.42a (no IsBreakable flag in KV).
        if let Some(slot) = self.ranks.learned(AbilityId::TINY_GROW) {
            let idx = usize::from(slot.level - 1).min(2);
            let grow = &TINY_GROW_V;
            self.now.armor += Fixed::from_int(grow.bonus_armor.value.levels[idx].int());
            self.sums.bonus_damage +=
                kept(wearer.illusion, grow.bonus_damage.value.levels[idx].int());
            self.sums.attack_speed_pct += grow.attack_speed_reduction.value.levels[0].int();
            self.now.move_speed += Fixed::from_int(grow.move_speed.value.levels[idx].int());
        }
        // Tiny's Tree Grab held-tree bonus damage and melee attack range.
        if self.working.has(EffectId::TINY_TREE_GRAB)
            && let Some(book) = self.book
            && let Some(slot) = self.ranks.learned(AbilityId::TINY_TREE_GRAB)
        {
            let idx = usize::from(slot.level - 1).min(3);
            let tg = &TINY_TREE_GRAB_V;
            self.sums.bonus_damage += book.lv_talented(&tg.bonus_damage, idx).int();
            if self.kind.projectile_speed.is_none() {
                self.now.attack_range = self
                    .now
                    .attack_range
                    .max(Fixed::from_int(tg.attack_range.value.levels[0].int()));
            }
        }
        self.now.armor -= effective_blight_armor_cut(self.working.iter());
        self.sums.pace.change_bp(-self.sums.laid_slow_bp);
        if let Some(march) = self.cx.march.get(self.entity) {
            let slow_bp = rules::lane_creep_out_of_lane_slow_bp(march.off_lane_ticks);
            if slow_bp > 0 {
                self.sums.pace.change_bp(-slow_bp);
            }
        }
        let resists_as_slow = !self.broken
            && !self.illusion
            && super::tiny::has_insurmountable_book(self.cx.abilities.get(self.entity));
        let laid_as_slow = if resists_as_slow {
            (i64::from(self.sums.laid_attack_slow)
                * i64::from(
                    (rules::NOMINAL_BP - self.now.slow_resist_bp).clamp(0, rules::NOMINAL_BP),
                )
                / i64::from(rules::NOMINAL_BP)) as i32
        } else {
            self.sums.laid_attack_slow
        };
        self.sums.attack_speed_pct -= laid_as_slow;
        if let Some(pct) = self.sums.ethereal_pct.filter(|_| !self.now.spell_immune) {
            self.now.ethereal = true;
            let_more_magic_through(&mut self.now, pct);
        }
    }

    fn settle_restoration_amplification(&mut self) {
        let mut pos_bp = self.sums.restoration_amp_bp;
        let mut neg_bp = self.sums.restoration_neg_bp;
        if let Some(carried) = &self.carried {
            if carried.restoration_amp_bp > 0 {
                pos_bp = bota_core::diminishing_both(pos_bp, carried.restoration_amp_bp);
            }
            if carried.outgoing_heal_amp_bp > 0 {
                self.now.outgoing_heal_bp =
                    scale_restoration(self.now.outgoing_heal_bp, carried.outgoing_heal_amp_bp);
            }
        }
        if self.sums.restoration_cut_bp > 0 {
            neg_bp = bota_core::diminishing_both(neg_bp, self.sums.restoration_cut_bp);
        }
        let eq_bp = self.intermediate.equilibrium_heal_amp_bp;
        if eq_bp > 0 {
            pos_bp = bota_core::diminishing_both(pos_bp, eq_bp);
        }
        self.now.outgoing_ally_heal_amp_bp = eq_bp;
        // Dota 7.42: couriers outside the fountain have DISABLE_HEALING.
        if self.kind.kind == bota_proto::UnitKind::Courier
            && !self
                .working
                .iter()
                .any(|h| matches!(h.kind, ModifierKind::Fountain { .. }))
        {
            self.sums.restoration_blocked = true;
        }
        let before_redirect = if self.sums.restoration_blocked {
            0
        } else {
            (rules::NOMINAL_BP + pos_bp - neg_bp).clamp(0, 2 * rules::NOMINAL_BP)
        };
        let redirect_pct = self.sums.restoration_redirect_pct.clamp(0, 100);
        self.now.restoration_bp = (i64::from(before_redirect) * i64::from(100 - redirect_pct) / 100)
            .clamp(0, i64::from(2 * rules::NOMINAL_BP)) as i32;
        self.now.restoration_redirect_bp = (before_redirect - self.now.restoration_bp).max(0);
        if self.sums.incoming_heal_amp_bp > 0 {
            self.now.incoming_heal_bp =
                scale_restoration(rules::NOMINAL_BP, self.sums.incoming_heal_amp_bp);
            let heal_before_redirect = if self.sums.restoration_blocked {
                0
            } else {
                let pos_heal_bp =
                    bota_core::diminishing_both(pos_bp, self.sums.incoming_heal_amp_bp);
                let keep_bp = (rules::NOMINAL_BP - neg_bp).max(0);
                (i64::from(rules::NOMINAL_BP + pos_heal_bp) * i64::from(keep_bp)
                    / i64::from(rules::NOMINAL_BP))
                .clamp(0, i64::from(2 * rules::NOMINAL_BP)) as i32
            };
            self.now.heal_restoration_bp = Some(
                (i64::from(heal_before_redirect) * i64::from(100 - redirect_pct) / 100)
                    .clamp(0, i64::from(2 * rules::NOMINAL_BP)) as i32,
            );
        }
    }

    fn settle_reveals(&mut self) {
        if self.sums.dust_slow_pct != 0 && self.now.hides && !self.now.true_sight_immune {
            self.sums.pace.change(-self.sums.dust_slow_pct);
        }
        if !self.now.true_sight_immune && self.working.reveals {
            self.now.hides = false;
        }
    }

    fn apply_movement_and_corrosive_passives(&mut self) {
        let wearer = self.intermediate.wearer;
        // Lifestealer's Ghoul Frenzy innate: level-scaling attack speed only (0% passive MS in 7.42a).
        if !self.broken && !self.illusion && self.ranks.learned(AbilityId::GHOUL_FRENZY).is_some() {
            let hero_lvl = self.cx.level.get(self.entity).map_or(1, |l| l.0);
            let as_milli = eval_hero_level_milli(
                LIFE_STEALER_GHOUL_FRENZY_V.attack_speed_bonus.value,
                hero_lvl,
                None,
                false,
            );
            self.now.attack_speed += Fixed::from_int(as_milli / 1000);
        }
        if let Some(on_it) = self.modifiers {
            for held in on_it.active() {
                if let ModifierKind::Counter {
                    effect: EffectId::FEAST,
                    count,
                } = held.kind
                {
                    self.now.max_hp += Fixed::from_int(i32::try_from(count).unwrap_or(i32::MAX));
                }
            }
            add_feast(&mut self.now, &mut self.sums.pace, on_it, self.book);
        }
        if self.working.has(EffectId::GORGON_GRASP_ROOT) {
            self.now.turn_rate = 0;
        }
        // Centaur Horsepower (MOVESPEED_BONUS_UNIQUE — does not stack with Boots) & Nyx Scarab Metabolism.
        if !wearer.broken && self.ranks.learned(AbilityId::HORSEPOWER).is_some() {
            let pct = HORSEPOWER_V.strength_to_movement_pct.at(0).int();
            if pct > 0 {
                self.sums.boots_speed = self
                    .sums
                    .boots_speed
                    .max(self.now.attributes.strength * Fixed::from_ratio(pct, 100));
            }
        }
        let scarab_multiplier =
            (!self.broken && !self.illusion && self.working.has(EffectId::NYX_SCARAB_METABOLISM))
                .then(|| scarab_metabolism_multiplier(self.book));
        if let Some(mult) = scarab_multiplier {
            let base_ms = NYX_ASSASSIN_SCARAB_METABOLISM_V
                .bonus_movement_speed
                .first()
                .int();
            self.now.move_speed += Fixed::from_int((base_ms + i32::from(wearer.hero_level)) * mult);
        }
        self.now.move_speed += self.sums.boots_speed;
        if let Some(hex_ms) = self.sums.hex_base_speed {
            self.now.move_speed =
                (self.now.move_speed - self.base_move_speed) + Fixed::from_int(hex_ms);
        }
        self.intermediate.scarab_multiplier = scarab_multiplier;
        // Alchemist's Corrosive Weaponry: stacking slow & BASE attack damage reduction.
        if let Some(held) = self.working.effect(EffectId::CORROSIVE_WEAPONRY).next()
            && let ModifierKind::Stacks { stacks, .. } = held.kind
            && stacks > 0
        {
            let src_book = held.source.and_then(|s| self.cx.abilities.get(s));
            let cw_lvl = src_book
                .and_then(|b| {
                    b.slots
                        .iter()
                        .find(|s| s.id == AbilityId::CORROSIVE_WEAPONRY)
                        .map(|s| s.level.max(1))
                })
                .unwrap_or(1);
            let has_tal = |key: &str| src_book.is_some_and(|b| b.has_talent_key(key));
            let slow_milli = ALCHEMIST_CORROSIVE_WEAPONRY_V
                .slow_per_stack
                .value
                .talented(usize::from(cw_lvl - 1), has_tal)
                .0;
            let dmg_milli = ALCHEMIST_CORROSIVE_WEAPONRY_V
                .attack_dmg_per_stack
                .value
                .talented(usize::from(cw_lvl - 1), has_tal)
                .0;
            let slow_pct =
                ((i64::from(slow_milli) * i64::from(stacks)) / 1000).clamp(0, 100) as i32;
            let dmg_cut = ((i64::from(dmg_milli) * i64::from(stacks)) / 1000).clamp(0, 100) as i32;
            if slow_pct > 0 {
                self.sums.pace.change(-slow_pct);
            }
            if dmg_cut > 0 {
                self.sums.damage_pct -= dmg_cut;
            }
        }
    }

    fn settle_movement_speed(&mut self) {
        let wearer = self.intermediate.wearer;
        let tailwind_cap =
            tailwind_speed_cap(self.ranks.learned(AbilityId::TAILWIND).is_some(), self.book);
        let max_ms = rules::MAX_MOVE_SPEED;
        let transform = self.cx.transform.get(self.entity);
        let in_water = transform.is_some_and(|t| self.cx.in_water(t.pos));
        let stream_bonus = if in_water
            && self.kind.move_speed > 0
            && let Some(t) = transform
            && let Some(dir) = bota_core::stream_dir(self.cx.water_streams, t.pos, true)
        {
            bota_core::wandering_waters_bonus_speed(t.facing, dir)
        } else {
            0
        };
        self.now.move_speed += Fixed::from_int(stream_bonus);
        if in_water
            && self.working.effect(EffectId::MENDING).any(|held| {
                held.inflictor == Some(bota_proto::Inflictor::Item(bota_proto::ItemId(170)))
            })
        {
            let pct = bota_core::item_def(bota_proto::ItemId(170))
                .map_or(10, |def| def.value_int("water_movespeed"));
            self.sums.pace.change(pct);
        }
        if !wearer.broken
            && self.ranks.learned(AbilityId::GEOMANCY).is_some()
            && transform.is_some()
            && !in_water
        {
            let pct = bota_core::heroes::meepo::data::MEEPO_GEOMANCY_V
                .dirt_move_speed
                .at(0)
                .int();
            self.sums.pace.change(pct);
        }
        if !wearer.broken && self.cx.meepo.near_trees.contains(&self.entity) {
            self.sums.extra_hp_regen += Fixed::from_int(
                bota_core::heroes::meepo::data::MEEPO_GEOMANCY_V
                    .tree_regen
                    .at(0)
                    .int(),
            );
        }
        let rush_speed = self
            .working
            .effect(EffectId::PHANTOM_RUSH_BOOST)
            .next()
            .and_then(|held| self.cx.modifiers.cached_radius(held));
        self.now.move_speed = match rush_speed.or(self.sums.absolute_pace) {
            Some(pace) => Fixed::from_int(pace),
            None => paced(
                self.now.move_speed,
                &self.sums.pace,
                self.pace_scale_bp,
                self.kind.unbounded_pace
                    || self.working.iter().any(|m| {
                        matches!(m.kind, ModifierKind::Journey { .. })
                            || matches!(
                                m.kind,
                                ModifierKind::StatMod { flags, .. }
                                    | ModifierKind::Periodic { flags, .. }
                                    if flags.has(bota_core::ModFlags::UNBOUNDED_SPEED)
                            )
                    })
                    || (!wearer.broken && self.ranks.learned(AbilityId::THIRST).is_some()),
                self.now.slow_resist_bp,
                max_ms.max(tailwind_cap) + stream_bonus,
            ),
        };
        let mut floor = self.sums.min_pace_floor;
        if self.working.has(EffectId::DARK_SEER_SURGE) {
            let surge = SURGE_V
                .speed_boost
                .value
                .levels
                .first()
                .map_or(550, |d| d.int());
            floor = floor.max(surge);
        }
        if self.working.has(EffectId::WEAVER_SHUKUCHI) {
            let shukuchi = WEAVER_SHUKUCHI_V
                .min_movespeed_override
                .value
                .talented(0, |key| {
                    stat_talent_learned(self.cx.seats, self.entity, self.book, key)
                })
                .int();
            floor = floor.max(shukuchi);
        }
        if floor > 0 {
            self.now.move_speed = self
                .now
                .move_speed
                .max(scaled_bp(Fixed::from_int(floor), self.pace_scale_bp));
        }
        self.now.hasted = self.sums.pace.hasted || floor >= bota_core::HASTE_RUNE_SPEED;
        if self.working.has(EffectId::SUPER_BLOOM) {
            self.now.move_speed = Fixed::from_int(super_bloom_value(&OVERGROWTH_V.movement_speed));
        }
        super::lycan::apply_lycan_form(
            &mut self.now,
            self.working.iter(),
            self.cx.night,
            self.pace_scale_bp,
            self.cx.modifiers,
        );
        for held in self.working.iter() {
            match held.kind {
                ModifierKind::DeadInTheWater {
                    max_speed,
                    dragging: true,
                    ..
                } => self.now.move_speed = self.now.move_speed.min(Fixed::from_int(max_speed)),
                ModifierKind::SilverEdgeBreak => {
                    let cap = item_def(bota_proto::ItemId::SILVER_EDGE)
                        .map_or(200, |d| d.value_int("max_movement_speed"))
                        .max(1);
                    self.now.move_speed = self.now.move_speed.min(Fixed::from_int(cap));
                }
                _ => {}
            }
        }
        if super::phoenix::sun_ray_locks_move_speed(self.modifiers) {
            self.now.move_speed = Fixed::ZERO;
        }
    }

    fn apply_momentum_and_damage(&mut self) {
        let wearer = self.intermediate.wearer;
        // Elder Titan's Momentum innate: bonus armor (and L25L attack speed) from bonus MS.
        if !self.broken
            && let Some(book) = self.book
            && self.ranks.learned(AbilityId::MOMENTUM).is_some()
        {
            let data = &ELDER_TITAN_MOMENTUM_V;
            let bonus_ms =
                (self.now.move_speed - Fixed::from_int(self.kind.move_speed)).max(Fixed::ZERO);
            if bonus_ms > Fixed::ZERO {
                let armor_pct_milli = eval_hero_level_milli(
                    data.armor_from_movespeed.value,
                    wearer.hero_level,
                    None,
                    false,
                );
                if armor_pct_milli > 0 {
                    self.now.armor += bonus_ms * Fixed::from_ratio(armor_pct_milli, 100_000);
                }
                let as_pct = book.lv_talented(&data.attack_speed_from_movespeed, 0).int();
                if as_pct > 0 {
                    self.now.attack_speed += bonus_ms * Fixed::from_ratio(as_pct, 100);
                }
            }
        }
        // Magnus's Empower innate passive self-bonus when not already wearing active Empower.
        if !self.broken
            && !self.illusion
            && !self.working.has(EffectId::MAGNATAUR_EMPOWER)
            && let Some(slot) = self.ranks.learned(AbilityId::EMPOWER)
        {
            let lvl = usize::from(slot.level - 1);
            let base_pct = MAGNATAUR_EMPOWER_V.bonus_damage_pct.at(lvl).int();
            let self_mult = MAGNATAUR_EMPOWER_V.self_multiplier.at(lvl).int();
            self.sums.damage_pct += base_pct * (100 + self_mult) / 100;
        }
        if !self.broken
            && !self.illusion
            && !self.cx.weaver.threads.is_empty()
            && self.ranks.learned(AbilityId::THREADS_OF_FATE).is_some()
        {
            let count = self
                .cx
                .weaver
                .threads
                .iter()
                .filter(|t| t.caster == self.entity && t.setup_left == 0)
                .count() as i32;
            if count > 0 {
                let per_thread = WEAVER_THREADS_OF_FATE_V
                    .damage_per_thread_hero
                    .value
                    .talented(0, |key| {
                        stat_talent_learned(self.cx.seats, self.entity, self.book, key)
                    })
                    .int();
                self.sums.damage_pct += count.saturating_mul(per_thread);
            }
        }
        if let Some(stacks) = self
            .working
            .effect(EffectId::THUNDERHIDE_DRUM)
            .find_map(|held| match held.kind {
                ModifierKind::Stacks { stacks, .. } => Some(stacks),
                _ => None,
            })
        {
            self.now.max_hp = scaled(self.now.max_hp, 100 + i32::from(stacks));
        }
        attack_damage(&mut self.now, &self.sums);
        // Ursa's Maul innate: bonus attack damage equal to a percentage of current HP.
        if !self.broken
            && !self.illusion
            && let Some(book) = self.book
            && self.ranks.learned(AbilityId::MAUL).is_some()
        {
            let pct_milli = URSA_MAUL_V
                .health_as_damage_pct
                .value
                .talented(0, |key| book.has_talent_key(key))
                .0;
            let cur_hp = self
                .cx
                .health
                .get(self.entity)
                .map_or(self.now.max_hp, |h| h.hp)
                .to_int()
                .max(0);
            self.now.damage += ((i64::from(cur_hp) * i64::from(pct_milli)) / 100_000) as i32;
        }
    }

    fn apply_chemical_rage_and_night_vision(&mut self) {
        if self.working.has(EffectId::CHEMICAL_RAGE)
            && let Some(book) = self.book
        {
            let cr_lvl = self
                .ranks
                .slot(AbilityId::CHEMICAL_RAGE)
                .map_or(1, |s| s.level.max(1));
            let bat_ms = ALCHEMIST_CHEMICAL_RAGE_V
                .base_attack_time
                .value
                .talented(usize::from(cr_lvl - 1), |key| book.has_talent_key(key))
                .0
                .max(100) as u32;
            self.bat.upper_bound = Some(bat_ms);
        }
        if self.cx.night
            && self
                .working
                .effect(EffectId::LUNAR_BLESSING)
                .any(|held| held.source == Some(self.entity))
        {
            let lvl = self.cx.level.get(self.entity).map_or(1, |l| l.0);
            let bonus = eval_hero_level_milli(
                LUNA_LUNAR_BLESSING_V.bonus_night_vision.value,
                lvl,
                None,
                false,
            ) / 1000;
            self.now.vision += Fixed::from_int(bonus);
        }
        if let Some(carried) = &self.carried {
            self.now.mana_cost_rate_bp =
                cut_rate(self.now.mana_cost_rate_bp, carried.mana_cost_cut_bp);
            self.now.mana_loss_rate_bp =
                cut_rate(self.now.mana_loss_rate_bp, carried.mana_cost_cut_bp);
            self.now.cooldown_rate_bp =
                cut_rate(self.now.cooldown_rate_bp, carried.cooldown_cut_bp);
        }
    }

    fn apply_max_mana_and_runes(&mut self) {
        let wearer = self.intermediate.wearer;
        // Outworld Destroyer: Objurgation passive bonus max mana, Astral max-mana steals, L15L MS.
        if !wearer.broken
            && !wearer.illusion
            && let Some(slot) = self.ranks.learned(AbilityId::OBJURGATION)
        {
            let bonus_mana = OBSIDIAN_DESTROYER_OBJURGATION_V
                .bonus_mana
                .value
                .talented_at_rank(usize::from(slot.level - 1), |_| false)
                .trunc();
            self.now.max_mana += Fixed::from_int(bonus_mana);
        }
        if !self.cx.od_mana_steals.is_empty() {
            let mut delta_mp = 0i32;
            for steal in self.cx.od_mana_steals {
                if steal.caster == self.entity {
                    delta_mp = delta_mp.saturating_add(steal.amount);
                }
                if steal.victim == self.entity {
                    delta_mp = delta_mp.saturating_sub(steal.amount);
                }
            }
            if delta_mp != 0 {
                self.now.astral_mana_delta = delta_mp;
                self.now.max_mana =
                    (self.now.max_mana + Fixed::from_int(delta_mp)).max(Fixed::ZERO);
            }
        }
        if !wearer.broken
            && !wearer.illusion
            && self.ranks.learned(AbilityId::EQUILIBRIUM).is_some()
        {
            let ms_milli = OBSIDIAN_DESTROYER_EQUILIBRIUM_V
                .mana_as_ms
                .value
                .talented(0, |k| {
                    stat_talent_learned(self.cx.seats, self.entity, self.book, k)
                })
                .0;
            if ms_milli > 0 {
                let cur_mp = self
                    .cx
                    .mana
                    .get(self.entity)
                    .map_or(self.now.max_mana.to_int(), |m| m.mana.to_int());
                self.now.move_speed +=
                    Fixed::from_int((i64::from(cur_mp) * i64::from(ms_milli) / 100_000) as i32);
            }
        }
        if self.working.has(EffectId::ARCTIC_BURN_FLIGHT) {
            let proj_bonus = WINTER_WYVERN_ARCTIC_BURN_V
                .projectile_speed_bonus
                .first()
                .int();
            if let Some(speed) = &mut self.now.projectile_speed {
                *speed += Fixed::from_int(proj_bonus);
            }
            self.now.attack_point = 100;
        }
        if self.working.has(EffectId::NYX_BURROW) {
            self.intermediate.nyx_burrowed = true;
            self.now.cast_range_bonus += NYX_ASSASSIN_BURROW_V.cast_range.first().int();
            let cdr_pct = NYX_ASSASSIN_BURROW_V
                .cooldown_reduction
                .first()
                .int()
                .clamp(0, 99);
            if cdr_pct > 0 {
                self.now.cooldown_rate_bp =
                    cut_rate(self.now.cooldown_rate_bp, cdr_pct * rules::NOMINAL_BP / 100);
            }
        }
        if self
            .working
            .iter()
            .any(|held| held.kind == ModifierKind::RuneArcane)
        {
            self.now.cooldown_rate_bp = cut_rate(self.now.cooldown_rate_bp, ARCANE_COOLDOWN_CUT_BP);
            self.now.mana_cost_rate_bp = cut_rate(self.now.mana_cost_rate_bp, ARCANE_MANA_CUT_BP);
        }
    }

    fn settle_item_true_sight_and_attack_speed(&mut self) {
        let hero_items = self.kind.kind == bota_proto::UnitKind::Hero
            || matches!(
                self.cx.hero_body_role.get(self.entity),
                Some(crate::game::HeroBodyRole::SpiritBear { .. })
            );
        if self.item_true_sight > Fixed::ZERO
            && !self.illusion
            && hero_items
            && self
                .cx
                .inventory_role
                .get(self.entity)
                .is_none_or(|role| role.owns_items())
        {
            let flat = bota_core::widened(self.item_true_sight.to_int(), self.now.aoe_bonus);
            let widened = if self.now.aoe_bonus_fraction != Fixed::ZERO {
                (rules::units(flat) + self.now.aoe_bonus_fraction)
                    .scale_pct(100 + self.now.aoe_pct.max(0))
            } else if self.now.aoe_pct > 0 {
                rules::units(
                    (i64::from(flat) * i64::from(100 + self.now.aoe_pct) / 100)
                        .clamp(0, i64::from(i32::MAX)) as i32,
                )
            } else {
                rules::units(flat)
            };
            self.now.true_sight = self.now.true_sight.max(widened);
        }
        if self.kind.attack_speed > 0 {
            if self.sums.enemy_as_slow > Fixed::ZERO {
                let resists_as_slow = !self.broken
                    && !self.illusion
                    && super::tiny::has_insurmountable_book(self.cx.abilities.get(self.entity));
                let effective = if resists_as_slow {
                    scaled_bp(
                        self.sums.enemy_as_slow,
                        (rules::NOMINAL_BP - self.now.slow_resist_bp).clamp(0, rules::NOMINAL_BP),
                    )
                } else {
                    self.sums.enemy_as_slow
                };
                self.now.attack_speed -= effective;
            }
            let base_as = Fixed::from_int(self.kind.attack_speed);
            let ias = (self.now.attack_speed - base_as).max(Fixed::from_int(rules::MIN_IAS));
            let mut settled_as = (base_as + ias).max(Fixed::from_int(rules::MIN_ATTACK_SPEED));
            if self.sums.attack_speed_pct != 0 {
                settled_as = scaled(settled_as, (100 + self.sums.attack_speed_pct).max(0))
                    .max(Fixed::from_int(rules::MIN_ATTACK_SPEED));
            }
            self.now.attack_speed = settled_as;
            self.now.armor += super::troll_warlord::battle_stance_armor(
                self.book,
                self.now.attack_speed,
                base_as,
            );
        }
    }

    fn apply_illusion_shares(&mut self) {
        if let Some(illusion) = self.cx.illusion.get(self.entity) {
            self.now.illusion_spell_amp_bp = Some([
                self.now.physical_amp_bp,
                self.now.magic_amp_bp,
                self.now.pure_amp_bp,
            ]);
            let dealt_bp = illusion.dealt_bp
                + super::spectre::illusion_damage_bonus(self.cx.abilities.get(illusion.owner()));
            // Dota 7.40+ (COMB-07): illusions have fixed 800 day / 400 night vision unless a
            // per-source full-vision rule preserves hero vision (e.g. Dark Portrait, Vengeance).
            if !illusion.full_vision {
                self.now.vision = Fixed::from_int(rules::standard_illusion_vision(self.cx.night));
            }
            if let Some(vision) = super::spectre::spectre_illusion_vision(self.modifiers) {
                self.now.vision = vision;
            }
            if let Some(floor) = self
                .working
                .effect(EffectId::ILLUSORY_ARMAMENTS_BUFF)
                .next()
                .and_then(|held| self.cx.modifiers.cached_radius(held))
            {
                apply_armaments_floor(&mut self.now, floor, illusion.dealt_bp);
            }
            let dealt = |amp: i32| {
                (i64::from(amp) * i64::from(dealt_bp) / i64::from(rules::NOMINAL_BP)) as i32
            };
            self.now.physical_amp_bp = dealt(self.now.physical_amp_bp);
            self.now.magic_amp_bp = dealt(self.now.magic_amp_bp);
            self.now.pure_amp_bp = dealt(self.now.pure_amp_bp);
            self.now.damage_taken_bp = (i64::from(self.now.damage_taken_bp)
                * i64::from(illusion.taken_bp)
                / i64::from(rules::NOMINAL_BP))
            .clamp(0, i32::MAX.into()) as i32;
        }
        if self.working.has(EffectId::REFLECTION_ILLUSION) {
            self.now.vision = Fixed::ZERO;
            self.now.true_sight = Fixed::ZERO;
            self.now.vision_grant = None;
        }
    }

    fn start_regeneration(&mut self) {
        let wearer = self.intermediate.wearer;
        let max = Regen {
            hp: self.now.max_hp,
            mana: self.now.max_mana,
        };
        let (pixie_hp_amp_pct, pixie_mp_amp_pct) = crate::game::World::pixie_dust_regen_amp(
            self.book,
            self.modifiers,
            wearer.broken,
            wearer.illusion,
            self.now.out_of_world || self.now.invulnerable,
        );
        let extra_mana_regen_amp_pct = pixie_mp_amp_pct
            + if !wearer.broken
                && !wearer.illusion
                && let Some(s) = self.ranks.learned(AbilityId::BRILLIANCE_AURA)
            {
                bota_core::ability_rank_value(
                    &rules::BRILLIANCE_AURA_MANA_REGEN_AMP_PCT,
                    usize::from(s.level - 1),
                )
            } else {
                0
            };
        let regen = settled_regen(
            self.kind,
            self.carried,
            self.sums.extra_hp_regen,
            Attributes {
                strength: scaled(
                    self.now.attributes.strength,
                    self.intermediate.attribute_secondary_pct,
                ),
                intelligence: scaled(
                    self.now.attributes.intelligence,
                    self.intermediate.attribute_secondary_pct,
                ),
                ..self.now.attributes
            },
            max,
            self.working
                .iter()
                .map(|held| (held.kind, self.cx.modifiers.stat_buff(held))),
            self.sums.mana_regen_amp_pct + extra_mana_regen_amp_pct,
        );
        self.intermediate.extra_mana_regen_amp_pct = extra_mana_regen_amp_pct;
        self.intermediate.pixie_hp_amp_pct = pixie_hp_amp_pct;
        self.intermediate.pixie_mp_amp_pct = pixie_mp_amp_pct;
        self.intermediate.regen = regen;
    }

    fn apply_bonus_regeneration(&mut self) {
        let regen = &mut self.intermediate.regen;
        if self.intermediate.talent_hp_regen_tenths != 0 {
            regen.hp += Fixed::from_ratio(
                self.intermediate.talent_hp_regen_tenths,
                10 * rules::TICKS_PER_SECOND as i32,
            );
        }
        if self.intermediate.dragon_blood_regen_milli != 0 {
            regen.hp += Fixed::from_ratio(
                self.intermediate.dragon_blood_regen_milli,
                1000 * rules::TICKS_PER_SECOND as i32,
            );
        }
        if let Some(mult) = self.intermediate.scarab_multiplier {
            let burrow_mult = if self.intermediate.nyx_burrowed {
                NYX_ASSASSIN_BURROW_V
                    .scarab_metabolism_multiplier
                    .first()
                    .int()
                    .max(1)
            } else {
                1
            };
            let total_mult = mult.max(burrow_mult);
            let denom = 100_000_i64 * i64::from(rules::TICKS_PER_SECOND);
            regen.hp += Fixed {
                raw: (i64::from(self.now.max_hp.raw)
                    * i64::from(
                        NYX_ASSASSIN_SCARAB_METABOLISM_V.health_regen_pct.first().0 * total_mult,
                    )
                    / denom) as i32,
            };
            regen.mana += Fixed {
                raw: (i64::from(self.now.max_mana.raw)
                    * i64::from(
                        NYX_ASSASSIN_SCARAB_METABOLISM_V.mana_regen_pct.first().0 * total_mult,
                    )
                    / denom) as i32,
            };
        }
        if self.intermediate.talent_mp_regen_tenths != 0
            || self.intermediate.dumb_luck_mp_regen_milli != 0
        {
            let mut mp = Fixed::from_ratio(
                self.intermediate.talent_mp_regen_tenths * 100
                    + self.intermediate.dumb_luck_mp_regen_milli,
                1000 * rules::TICKS_PER_SECOND as i32,
            );
            let amp_pct = self.carried.map_or(0, |c| c.mana_regen_amp_pct)
                + self.sums.mana_regen_amp_pct
                + self.intermediate.extra_mana_regen_amp_pct;
            if amp_pct != 0 && mp > Fixed::ZERO {
                mp = scaled(mp, 100 + amp_pct);
            }
            regen.mana += mp;
        }
        if self.intermediate.berserkers_hp_regen_per_tick > Fixed::ZERO {
            regen.hp += self.intermediate.berserkers_hp_regen_per_tick;
        }
        if self.ranks.slot(AbilityId::BLOOD_MAGIC).is_some() {
            self.now.max_mana = Fixed::ZERO;
            self.now.temp_mana = 0;
            regen.mana = Fixed::ZERO;
        }
    }

    fn clamp_armor_and_rebase_pools(&mut self) {
        if self.sums.total_armor_pct != 0 {
            let factor = (i64::from(self.sums.total_armor_pct) + 100).max(0);
            self.now
                .set_armor_for_damage(self.now.armor_for_damage().saturating_mul(factor) / 100);
        }
        if let Some(floor) = self.now.min_armor {
            self.now.set_armor_for_damage(
                self.now
                    .armor_for_damage()
                    .max(i64::from(floor.raw) * Stats::ARMOR_SUBUNITS),
            );
        }
        follow_pools(
            self.cx.stats.get(self.entity).copied(),
            &self.now,
            self.cx.health.get_mut_untracked(self.entity),
            self.cx.mana.get_mut_untracked(self.entity),
        );
    }

    fn apply_health_regeneration_shares(&mut self) {
        let regen = &mut self.intermediate.regen;
        if let Some(carried) = &self.carried {
            let hp = self
                .cx
                .health
                .get(self.entity)
                .map_or(self.now.max_hp, |health| health.hp);
            regen.hp += bota_core::share_regen(carried, self.now.max_hp, self.now.max_hp - hp);
        }
        if self.intermediate.pixie_hp_amp_pct != 0 && regen.hp > Fixed::ZERO {
            regen.hp = scaled(regen.hp, 100 + self.intermediate.pixie_hp_amp_pct);
        }
        for held in self.working.iter() {
            let milli_pct = if held.kind.effect_id() == EffectId::WISP_OVERCHARGE
                && let Some(crate::game::ModifierRuntime::OverchargeRegen(mp)) =
                    self.cx.modifiers.runtime(held)
            {
                Some(mp)
            } else if held.kind.effect_id() == EffectId::MINIBOSS_ALLEVIATION_ACTIVE {
                Some(bota_core::TORMENTOR_ALLEVIATION_REGEN_MILLI_PCT)
            } else {
                None
            };
            if let Some(milli_pct) = milli_pct {
                let per_tick_raw = (i64::from(self.now.max_hp.raw) * i64::from(milli_pct)
                    / (100_000 * i64::from(rules::TICKS_PER_SECOND)))
                .clamp(0, i64::from(i32::MAX)) as i32;
                regen.hp += Fixed { raw: per_tick_raw };
            }
        }
    }

    fn settle_regeneration(&mut self) {
        let regen = &mut self.intermediate.regen;
        if self.sums.hp_regen_amp_pct != 0 && regen.hp > Fixed::ZERO {
            regen.hp = scaled(regen.hp, (100 + self.sums.hp_regen_amp_pct).max(0));
        }
        regen.hp = regen.hp.max(Fixed::ZERO);
        let health = super::restoration::gain(regen.hp, &self.now);
        self.now.hp_regen = health.amount;
        self.now.hp_regen_redirect = health.redirected;
        self.now.mana_regen = if self.working.has(EffectId::EMPOWERED_MANA_BREAK_DEBUFF) {
            Fixed::ZERO
        } else {
            regen.mana + mad_mana_regen(&self.intermediate.wearer, self.book, self.now.max_mana)
        };
    }

    fn settle_chilling_touch_and_presence(&mut self) {
        if let (Some(book), Some(pool)) = (self.book, self.cx.mana.get(self.entity))
            && !self.illusion
            && let Some((level, _)) = chilling_touch_autocast_ready(
                book,
                pool.mana,
                if self.cx.wtf {
                    0
                } else {
                    self.now.mana_cost_rate_bp.max(1)
                },
            )
            && !self.working.silences
        {
            self.now.chilling_touch_range =
                Fixed::from_int(chilling_touch_bonus_range(Some(book), level));
            self.now.attack_range += self.now.chilling_touch_range;
        }
        self.now.disrupted &= !self.now.invulnerable && !self.now.out_of_world;
        if self.now.disrupted {
            banish_out_of_world(&mut self.now, false);
        }
    }
}

fn apply_intelligence_modifier(now: &mut Stats, cx: &StatsCx<'_>, entity: Entity, m: &Modifier) {
    let modifiers = cx.modifiers;
    let entities = cx.entities;
    match m.kind {
        ModifierKind::GlaivesTransfer { amount, .. }
            if super::silencer::glaives_transfer_active(entity, m, modifiers, entities) =>
        {
            now.attributes.intelligence += Fixed::from_int(i32::from(amount));
        }
        ModifierKind::Counter {
            effect: EffectId::BRAIN_DRAIN_GAIN,
            count,
        } => {
            now.attributes.intelligence += Fixed::from_int(count.min(i32::MAX as u32) as i32);
        }
        ModifierKind::Counter {
            effect: EffectId::BRAIN_DRAIN_LOSS,
            count,
        } => {
            now.attributes.intelligence = (now.attributes.intelligence
                - Fixed::from_int(count.min(i32::MAX as u32) as i32))
            .max(Fixed::ONE);
        }
        _ => {}
    }
}

fn base_stat_block(
    cx: &StatsCx<'_>,
    entity: Entity,
    kind: &UnitDef,
    modifiers: Option<&Modifiers>,
) -> (Stats, i32, i32) {
    let held = |of: fn(u32) -> ModifierKind| modifiers.map_or(0, |row| row.count_of(of));
    let levels = cx
        .level
        .get(entity)
        .map_or(0, |level| i32::from(level.0.max(1) - 1));
    let upgrades = cx.upgrades.get(entity).map_or(0, |upgrades| upgrades.0)
        + held(ModifierKind::neutral_upgrade);
    let steps = i32::try_from(upgrades).unwrap_or(i32::MAX);
    let mut now = raised(kind, levels, steps, cx.night);
    if let Some(bonus) = cx.bonus.get(entity) {
        now.max_hp = sat_fixed_add(now.max_hp, sat_fixed_int(bonus.max_hp));
        now.damage = now.damage.saturating_add(bonus.damage);
        now.armor += Fixed::from_int(bonus.armor);
        if let Some(speed) = bonus.move_speed {
            now.move_speed = Fixed::from_int(speed);
        }
    }
    (now, levels, steps)
}

#[derive(Default)]
struct InventoryTraits {
    true_sight: Fixed,
    scepter: bool,
}

impl InventoryTraits {
    fn observe(&mut self, stack: &crate::game::ItemStack) {
        self.scepter |= stack.id == bota_core::SCEPTER_ITEM;
        if let Some(def) = item_def(stack.id)
            && def.passive_true_sight > 0
        {
            self.true_sight = self.true_sight.max(rules::units(def.passive_true_sight));
        }
    }
}

fn inventory_stats(
    cx: &StatsCx<'_>,
    entity: Entity,
    kind: &UnitDef,
    melee: bool,
    ranged: bool,
    illusion: bool,
    holder_slot: Option<bota_proto::SlotId>,
) -> (Option<Carried>, InventoryTraits) {
    let mut items = InventoryTraits::default();
    let Some(bag) = cx.inventory.get(entity) else {
        return (None, items);
    };
    let carried = if kind.porter {
        for stack in bag
            .slots
            .iter()
            .take(rules::INVENTORY_SLOTS)
            .flatten()
            .filter(|stack| stack.mute == 0)
        {
            items.observe(stack);
        }
        None
    } else {
        let mut bonus = super::gear::carried_bonus_with_inventory_potency(
            bag,
            melee,
            ranged,
            illusion,
            holder_slot,
            cx.neutral_items.broken_regalia.contains(&entity),
            bag.neutral
                .map_or(0, |slot| cx.neutral_items.curio_bonus(slot.artifact.owner)),
            |stack| items.observe(stack),
        );
        if !illusion {
            super::meepo::apportion_carried_items(&mut bonus, cx.abilities.get(entity));
        }
        Some(bonus)
    };
    (carried, items)
}

fn stat_talent_learned(
    seats: &[crate::game::Seat],
    entity: Entity,
    book: Option<&AbilityBook>,
    key: &str,
) -> bool {
    book.is_some_and(|book| {
        book.has_talent_key(key)
            || seats
                .iter()
                .find(|seat| seat.unit == Some(entity))
                .is_some_and(|seat| bota_core::has_talent_key_of(seat.hero, book.talents, key))
    })
}

fn has_item_debuff_immunity(modifiers: &Modifiers) -> bool {
    modifiers.active().any(|held| {
        crate::game::checked_item_modifier(held.kind).is_some_and(|template| template.debuff_immune)
    })
}

fn wears_effect(modifiers: Option<&Modifiers>, effect: EffectId) -> bool {
    modifiers.is_some_and(|row| row.active().any(|held| held.kind.effect_id() == effect))
}

fn apply_morph_attack_form(now: &mut Stats, forms: &[crate::game::MorphForm], entity: Entity) {
    if let Some(form) = forms.iter().find(|form| form.owner == entity && form.worn) {
        now.primary = match form.primary_attribute {
            Some(0) => Some(bota_proto::Attribute::Strength),
            Some(1) => Some(bota_proto::Attribute::Agility),
            Some(2) => Some(bota_proto::Attribute::Intelligence),
            _ => None,
        };
        now.projectile_speed = form.projectile_speed;
        now.attack_range = form.attack_range;
    }
}

fn apply_attack_forms(
    now: &mut Stats,
    bat: &mut BatPlan,
    modifiers: Option<&Modifiers>,
    table: &crate::game::ModifierTable,
    in_dragon_form: bool,
    in_troll_melee: bool,
) {
    if in_dragon_form && now.projectile_speed.is_none() {
        now.projectile_speed = Some(Fixed::from_int(
            bota_core::heroes::dragon_knight::data::NPC_DOTA_HERO_DRAGON_KNIGHT.projectile_speed,
        ));
    }
    if in_troll_melee {
        let sw = &TROLL_WARLORD_SWITCH_STANCE_V;
        now.projectile_speed = None;
        now.attack_range = (now.attack_range - Fixed::from_int(sw.bonus_range.at(0).int()))
            .max(Fixed::from_int(150));
        bat.base = sw.base_attack_time.at(0).secs().0;
    }
    super::lycan::apply_lycan_attack_form(now, modifiers);
    let meta_level = modifiers.and_then(|on_it| {
        on_it.active().find_map(|h| {
            (h.kind.effect_id() == EffectId::METAMORPHOSIS)
                .then(|| table.cached_radius(h).unwrap_or(0).max(0) as usize)
        })
    });
    if let Some(meta_lvl) = meta_level {
        if now.projectile_speed.is_none() {
            now.projectile_speed = Some(Fixed::from_int(
                bota_core::heroes::terrorblade::data::NPC_DOTA_HERO_TERRORBLADE.projectile_speed,
            ));
        }
        let meta_data = &TERRORBLADE_METAMORPHOSIS_V;
        let meta_bat_ms = meta_data.base_attack_time.at(meta_lvl).0;
        if meta_bat_ms > 0 {
            bat.base = meta_bat_ms as u32;
        }
        now.damage += meta_data.bonus_damage.at(meta_lvl).int();
    }
    crate::game::true_form_melee_stats(now, modifiers, table);
    super::undying::apply_bite_attack_form(now, modifiers);
}

fn add_attributes(attributes: &mut Attributes, delta: bota_core::StatDelta) {
    for (attribute, value) in [
        (&mut attributes.strength, delta.str_tenths),
        (&mut attributes.agility, delta.agi_tenths),
        (&mut attributes.intelligence, delta.int_tenths),
    ] {
        let changed = *attribute + Fixed::from_ratio(i32::from(value), 10);
        *attribute = if value < 0 && *attribute >= Fixed::ONE {
            changed.max(Fixed::ONE)
        } else {
            changed
        };
    }
}

#[allow(clippy::too_many_arguments)]
fn stacked_attributes(
    now: &mut Stats,
    sums: &mut Sums,
    effect: EffectId,
    stacks: u16,
    per_stack: bota_core::StatDelta,
    kind: &UnitDef,
    levels: i32,
    broken: bool,
) {
    if effect == bota_proto::EffectId::COLOSSAL {
        let row = COLOSSAL_V;
        let base = row.base_slow_resist.at(0).0;
        let per_stack = row.slow_resistance_per_threshold.at(0).0;
        let sr_bp = ((base + i32::from(stacks) * per_stack) / 10).clamp(0, 9900);
        sums.pace.slow_keep_bp =
            sums.pace.slow_keep_bp * (rules::NOMINAL_BP - sr_bp) / rules::NOMINAL_BP;
        now.slow_resist_bp = rules::NOMINAL_BP - sums.pace.slow_keep_bp;
        now.aoe_pct += i32::from(stacks) / 2;
    }
    let delta = per_stack.scaled(stacks);
    add_attributes(&mut now.attributes, delta);
    let suppress_on_break = broken
        && bota_core::effect_def(effect)
            .is_some_and(|row| row.break_policy == bota_core::BreakPolicy::SuppressEffect);
    if effect == EffectId::BLADEFORM && stacks > 0 && !suppress_on_break {
        let base_agi =
            kind.attributes.agility + kind.per_level.attributes.agility * Fixed::from_int(levels);
        let hero_level = (levels + 1).clamp(1, i32::from(u8::MAX)) as u8;
        let values = |value: &bota_core::Lv, rank: usize| {
            value.held_at_hero_level(rank, hero_level, |_| false)
        };
        let laying = bota_core::Laying::new(0, &values)
            .with_stacks(stacks)
            .with_wearer_base_agility(base_agi);
        now.attributes.agility += crate::game::World::effect_stat(effect, &laying).agility;
    }
}

const INLINE_MODIFIERS: usize = 12;
const EFFECT_BUCKETS: usize = 32;

#[derive(Clone, Copy)]
struct IndexedModifier<'a> {
    held: &'a Modifier,
    next: u32,
    effect: EffectId,
}

struct WorkingModifiers<'a> {
    inline: [Option<IndexedModifier<'a>>; INLINE_MODIFIERS],
    len: usize,
    overflow: Vec<IndexedModifier<'a>>,
    heads: [u32; EFFECT_BUCKETS],
    slow_keep: i32,
    status_keep: i32,
    illusion_damage_keep: i32,
    reveals: bool,
    silences: bool,
}

impl<'a> WorkingModifiers<'a> {
    fn new(
        table: &crate::game::ModifierTable,
        row: Option<&'a Modifiers>,
        journey: Option<&'a Modifier>,
        bag: Option<&crate::game::Inventory>,
        holder: Option<bota_proto::SlotId>,
        debuff_immune: bool,
        spell_immune: bool,
    ) -> Self {
        let mut working = Self {
            inline: [None; INLINE_MODIFIERS],
            len: 0,
            overflow: Vec::new(),
            heads: [0; EFFECT_BUCKETS],
            slow_keep: rules::NOMINAL_BP,
            status_keep: rules::NOMINAL_BP,
            illusion_damage_keep: rules::NOMINAL_BP,
            reveals: false,
            silences: false,
        };
        let mut tails = [0; EFFECT_BUCKETS];
        let mut resistance = [ResistanceSources::new(); 3];
        for held in row
            .into_iter()
            .flat_map(|on_it| on_it.working(debuff_immune))
            .chain(
                journey
                    .into_iter()
                    .filter(|held| !modifier_suppressed_by_immunity(held, debuff_immune)),
            )
        {
            if disabled_in(table, held)
                || !super::support::item_works(held.kind, spell_immune)
                || (held.requires_active_item()
                    && !active_item_present(bag, holder, held.inflictor))
                || held.kind.seal_slow_suppressed(spell_immune)
                || super::silencer::scepter_curse_overlapped(held, row)
                || item_buff_outranked(held, row, spell_immune, table)
            {
                continue;
            }
            if working.len < rules::MAX_EFFECTS_PER_UNIT {
                for (sources, value) in resistance.iter_mut().zip(resistance_values(held, table)) {
                    sources.add(value);
                }
            }
            working.reveals |= held.kind.reveals();
            working.silences |= held.kind.controls(bota_core::Control::Silence);
            working.push(held, &mut tails);
        }
        let [slow, status, illusion] = resistance.map(ResistanceSources::keep);
        working.slow_keep = slow;
        working.status_keep = status;
        working.illusion_damage_keep = illusion;
        working
    }

    fn push(&mut self, held: &'a Modifier, tails: &mut [u32; EFFECT_BUCKETS]) {
        let index = u32::try_from(self.len + 1).expect("modifier count fits an index");
        let effect = held.kind.effect_id();
        let bucket = Self::effect_bucket(effect);
        let previous = tails[bucket] as usize;
        match previous {
            0 => self.heads[bucket] = index,
            1..=INLINE_MODIFIERS => {
                self.inline[previous - 1]
                    .as_mut()
                    .expect("bucket tail exists")
                    .next = index;
            }
            _ => self.overflow[previous - INLINE_MODIFIERS - 1].next = index,
        }
        tails[bucket] = index;
        let entry = IndexedModifier {
            held,
            next: 0,
            effect,
        };
        if self.len < INLINE_MODIFIERS {
            self.inline[self.len] = Some(entry);
        } else {
            self.overflow.push(entry);
        }
        self.len += 1;
    }

    fn iter(&self) -> impl Iterator<Item = &'a Modifier> + '_ {
        self.inline[..self.len.min(INLINE_MODIFIERS)]
            .iter()
            .flatten()
            .chain(&self.overflow)
            .map(|entry| entry.held)
    }

    fn has(&self, effect: EffectId) -> bool {
        self.effect(effect).next().is_some()
    }

    fn effect(&self, effect: EffectId) -> impl Iterator<Item = &'a Modifier> + '_ {
        let mut index = self.heads[Self::effect_bucket(effect)];
        std::iter::from_fn(move || {
            let entry = match index as usize {
                0 => return None,
                index @ 1..=INLINE_MODIFIERS => {
                    self.inline[index - 1].expect("indexed modifier exists")
                }
                index => self.overflow[index - INLINE_MODIFIERS - 1],
            };
            index = entry.next;
            Some(entry)
        })
        .filter_map(move |entry| (entry.effect == effect).then_some(entry.held))
    }

    const fn effect_bucket(effect: EffectId) -> usize {
        effect.0 as usize % EFFECT_BUCKETS
    }
}

fn beastmaster_talents(
    now: &mut Stats,
    sums: &mut Sums,
    book: Option<&AbilityBook>,
    wearer: Wearer,
    can_attack: bool,
) {
    let Some(book) = book else { return };
    if book.has_talent_key("special_bonus_unique_beastmaster_5") {
        now.move_speed += Fixed::from_int(15);
    }
    if book.has_talent_key("special_bonus_unique_beastmaster_6") {
        now.max_hp += Fixed::from_int(300);
    }
    if can_attack && !wearer.broken && book.has_talent_key("special_bonus_unique_beastmaster_2") {
        sums.bonus_damage += kept(wearer.illusion, 30);
    }
}

/// Enchant talents also grant their bonuses to the caster.
fn apply_enchant_talents(now: &mut Stats, book: Option<&AbilityBook>) {
    let Some(book) = book.filter(|b| {
        b.slots
            .iter()
            .any(|s| s.id == bota_proto::AbilityId::ENCHANT && s.level > 0)
    }) else {
        return;
    };
    let enchant = &ENCHANTRESS_ENCHANT_V;
    now.armor += Fixed::from_int(book.lv_talented(&enchant.bonus_armor, 0).int());
    now.attack_speed += Fixed::from_int(book.lv_talented(&enchant.bonus_attackspeed, 0).int());
    now.max_hp += Fixed::from_int(book.lv_talented(&enchant.bonus_health, 0).int());
    now.damage += book.lv_talented(&enchant.bonus_damage, 0).int();
}

/// The percent changes of a unit's pace, summed as Dota sums them. A unit
/// under hasted movement ([`ModifierKind::Haste`]) takes none of the slows.
struct Pace {
    pct_bp: i32,
    fractional_pct: Fixed,
    hasted: bool,
    slow_keep_bp: i32,
}

impl Pace {
    fn of(on_it: Option<&Modifiers>) -> Pace {
        Pace {
            pct_bp: 0,
            fractional_pct: Fixed::ZERO,
            slow_keep_bp: rules::NOMINAL_BP,
            hasted: on_it.is_some_and(|on_it| {
                on_it.active().any(|held| {
                    matches!(
                        held.kind,
                        ModifierKind::Haste { .. }
                            | ModifierKind::Exorcism {
                                unslowable: true,
                                ..
                            }
                    ) || matches!(
                        held.kind,
                        ModifierKind::StatMod { flags, .. } | ModifierKind::Periodic { flags, .. }
                            if flags.has(bota_core::ModFlags::UNSLOWABLE)
                    ) || crate::game::checked_item_modifier(held.kind).is_some_and(|t| {
                        t.flags.has(bota_core::ModFlags::UNSLOWABLE)
                            || (t.unslowable_ticks > 0
                                && held.ticks_total.zip(held.ticks_left).is_some_and(
                                    |(total, left)| total.saturating_sub(left) < t.unslowable_ticks,
                                ))
                    })
                })
            }),
        }
    }

    /// One more percent change: a haste added, a slow taken off unless the
    /// movement is hasted.
    fn change(&mut self, pct: i32) {
        self.change_bp(pct * 100);
    }

    fn change_bp(&mut self, basis_points: i32) {
        if basis_points >= 0 || !self.hasted {
            self.pct_bp += if basis_points < 0 {
                basis_points * self.slow_keep_bp / rules::NOMINAL_BP
            } else {
                basis_points
            };
        }
    }

    fn flat_delta(&self, flat: i32) -> Fixed {
        self.flat_value(Fixed::from_int(flat))
    }

    fn flat_value(&self, flat: Fixed) -> Fixed {
        if flat >= Fixed::ZERO {
            flat
        } else if self.hasted {
            Fixed::ZERO
        } else {
            scaled_bp(flat, self.slow_keep_bp)
        }
    }
}

fn scarab_metabolism_multiplier(book: Option<&AbilityBook>) -> i32 {
    book.map_or(1, |book| {
        NYX_ASSASSIN_SCARAB_METABOLISM_V
            .multiplier
            .value
            .talented(0, |key| book.has_talent_key(key))
            .int()
    })
    .max(1)
}

/// Health and mana mended each tick by a unit's kind, what it carries, its
/// attributes and the modifiers on it that work.
fn settled_regen(
    kind: &UnitDef,
    carried: Option<Carried>,
    extra_hp_regen: Fixed,
    attributes: Attributes,
    max: Regen,
    working: impl Iterator<Item = (ModifierKind, Option<(Buff, u8)>)>,
    extra_mana_regen_amp_pct: i32,
) -> Regen {
    let mut extra = carried.map_or(Regen::NONE, |carried| Regen {
        hp: carried.hp_regen,
        mana: carried.mana_regen,
    });
    extra.hp += bota_core::per_tick(extra_hp_regen);
    let mut regen = bota_core::regen_with_buffs(
        Regen {
            hp: kind.hp_regen,
            mana: kind.mana_regen,
        },
        extra,
        attributes,
        max,
        working,
    );
    // A mana regeneration amplification takes its share of all the mana regenerated, never of a
    // loss.
    let amp_pct =
        carried.map_or(0, |carried| carried.mana_regen_amp_pct) + extra_mana_regen_amp_pct;
    if amp_pct != 0 && regen.mana > Fixed::ZERO {
        regen.mana = scaled(regen.mana, 100 + amp_pct);
    }
    regen
}

/// Moves the pools with their maximums: each keeps its filled fraction, and
/// a unit with no stats behind it yet stands up full. Morphling's Attribute Shift
/// adds/removes flat HP per Strength, OD's Astral Imprisonment preserves current
/// mana, and Soul Ring's temporary overflow mana survives `max_mana` changes.
fn follow_pools(
    before: Option<Stats>,
    now: &Stats,
    health: Option<&mut Health>,
    mana: Option<&mut Mana>,
) {
    if let Some(hp) = health {
        hp.hp = before.map_or(now.max_hp, |before| {
            let shift_delta = now.shift_hp_bonus - before.shift_hp_bonus;
            if shift_delta != 0 {
                let delta = Fixed::from_int(shift_delta);
                let after_shift_max = (before.max_hp + delta).max(Fixed::ONE);
                let after_shift_hp = if hp.hp > Fixed::ZERO {
                    (hp.hp + delta).clamp(Fixed::ONE.min(hp.hp), after_shift_max)
                } else {
                    Fixed::ZERO
                };
                follow(after_shift_hp, after_shift_max, now.max_hp)
            } else {
                follow(hp.hp, before.max_hp, now.max_hp)
            }
        });
    }
    if let Some(mp) = mana {
        mp.mana = before.map_or(now.max_mana, |before| {
            let cap = now.max_mana + Fixed::from_int(now.temp_mana);
            let astral_delta = now.astral_mana_delta - before.astral_mana_delta;
            let was_adj = (before.max_mana + Fixed::from_int(astral_delta)).max(Fixed::ZERO);
            if was_adj == now.max_mana {
                mp.mana.clamp(Fixed::ZERO, cap)
            } else {
                let overflow = if now.temp_mana > 0 {
                    (mp.mana - before.max_mana).clamp(Fixed::ZERO, Fixed::from_int(now.temp_mana))
                } else {
                    Fixed::ZERO
                };
                let base_held = (mp.mana - overflow).clamp(Fixed::ZERO, was_adj);
                (follow(base_held, was_adj, now.max_mana) + overflow).clamp(Fixed::ZERO, cap)
            }
        });
    }
}

/// Adds Slark's Essence Shift temporary/permanent Agility gains and enemy all-attribute drains
/// (clamped `>= 1` per attribute for heroes) before `from_attributes`.
fn add_essence_shift(now: &mut Stats, on_it: Option<&Modifiers>) {
    let Some(on_it) = on_it else {
        return;
    };
    let mut agi_gain: i32 = 0;
    let mut drain_stacks: i32 = 0;
    for held in on_it.active() {
        match held.kind {
            ModifierKind::EssenceShiftBuff { agi } => {
                agi_gain = agi_gain.saturating_add(i32::from(agi));
            }
            ModifierKind::Counter {
                effect: EffectId::ESSENCE_SHIFT_PERMANENT,
                count,
            } => {
                agi_gain = agi_gain.saturating_add(i32::try_from(count).unwrap_or(i32::MAX));
            }
            ModifierKind::EssenceShiftDebuff => {
                drain_stacks = drain_stacks.saturating_add(1);
            }
            _ => {}
        }
    }
    if agi_gain > 0 {
        now.attributes.agility += Fixed::from_int(agi_gain);
    }
    if drain_stacks > 0 {
        let loss = Fixed::from_int(drain_stacks.saturating_mul(rules::ESSENCE_SHIFT_STAT_LOSS));
        let clamp_attr = |attr: Fixed| {
            if attr >= Fixed::ONE {
                (attr - loss).max(Fixed::ONE)
            } else {
                attr
            }
        };
        now.attributes.strength = clamp_attr(now.attributes.strength);
        now.attributes.agility = clamp_attr(now.attributes.agility);
        now.attributes.intelligence = clamp_attr(now.attributes.intelligence);
    }
}

/// Adds the haste of a feast that is running, the talent's attack speed
/// with it when its caster has learned it; its pace goes to `pace`.
fn add_feast(now: &mut Stats, pace: &mut Pace, on_it: &Modifiers, book: Option<&AbilityBook>) {
    let Some(level) = on_it.active().find_map(|held| match held.kind {
        ModifierKind::Feasting { level, .. } => Some(usize::from(level)),
        _ => None,
    }) else {
        return;
    };
    now.attack_speed += Fixed::from_int(rules::FEAST_ATTACK_SPEED[level]);
    if book.is_some_and(|book| book.has_talent(Talent::FeastAttackSpeed)) {
        now.attack_speed += Fixed::from_int(rules::TALENT_FEAST_ATTACK_SPEED);
    }
    pace.change(rules::FEAST_MOVE_PCT[level]);
}

/// Adds what the inventory proper carries as shares of what the attributes
/// already brought: of the maximum mana, of the base pace and what agility
/// adds to it, and of the magic the base resistance (intelligence's
/// included) lets through.
fn add_carried_shares(now: &mut Stats, carried: &Carried, illusion: bool, base_attack_speed: i32) {
    now.magic_resist_bp =
        bota_core::resist_both(now.magic_resist_bp, kept(illusion, carried.magic_resist_bp));
    if carried.mana_pct != 0 {
        now.max_mana += now.max_mana * Fixed::from_ratio(carried.mana_pct, 100);
    }
    if carried.hp_pct != 0 {
        now.max_hp += now.max_hp * Fixed::from_ratio(carried.hp_pct, 100);
    }
    if carried.base_attack_speed_pct != 0 {
        let base = Fixed::from_int(base_attack_speed) + agility_attack_speed(now.attributes);
        now.attack_speed += base * Fixed::from_ratio(carried.base_attack_speed_pct, 100);
    }
}

/// What the modifiers and the items on a unit add up to before they are
/// taken of what the unit has of its own.
struct Sums {
    /// Percent added to the pace; a slow takes off.
    pace: Pace,
    /// Non-stacking `MOVESPEED_BONUS_UNIQUE` speed (Boots, Fleetfooted, Centaur Horsepower).
    boots_speed: Fixed,
    /// Minimum move speed floor (`MOVESPEED_ABSOLUTE_MIN`: Fountain aura on couriers, Haste, Surge, Shukuchi).
    min_pace_floor: i32,
    /// The pace something sets outright, as Dota's
    /// `MODIFIER_PROPERTY_MOVESPEED_ABSOLUTE`: what else changes the pace
    /// counts for nothing while it holds.
    absolute_pace: Option<i32>,
    /// Base movement speed override set by Hex (`MODIFIER_PROPERTY_MOVESPEED_BASE_OVERRIDE`).
    hex_base_speed: Option<i32>,
    /// Percent added to the main attack damage.
    damage_pct: i32,
    fractional_damage_bp: i32,
    /// Percent added to total outgoing attack damage (e.g. Counter Helix Scepter, Breathe Fire).
    outgoing_attack_pct: i32,
    /// Flat bonus attack damage: the items', the souls', the buffs'.
    bonus_damage: i32,
    /// Flat addition to the most a roll of the attack damage gives, after the percent bonuses.
    bonus_spread: i32,
    /// Percentage modification to total attack speed (Hulking, Skadi, Tiny Grow).
    attack_speed_pct: i32,
    /// Percentage modification to total armor (base + bonus), e.g. Metamorphic Mandible.
    total_armor_pct: i32,
    /// Additive sum of incoming damage manipulation in basis points (illusion scaling applies on top).
    incoming_damage_bp: i32,
    zero_vision: bool,
    /// Basis points of Health Restoration taken off by the strongest of what
    /// attacks laid: Dota's Frost-based items do not stack, "the highest
    /// values take priority" (7.39).
    restoration_cut_bp: i32,
    /// Diminishing positive Health Restoration amplification accumulated from active modifiers.
    restoration_amp_bp: i32,
    /// Diminishing positive Incoming Heal amplification accumulated from active modifiers.
    incoming_heal_amp_bp: i32,
    /// Diminishing negative Health Restoration reduction accumulated from active modifiers.
    restoration_neg_bp: i32,
    /// Absolute restoration block (Ice Blast, Wraith Delay, Doom, Courier outside fountain).
    restoration_blocked: bool,
    restoration_redirect_pct: i32,
    extra_hp_regen: Fixed,
    hp_regen_amp_pct: i32,
    mana_regen_amp_pct: i32,
    /// Basis points of pace lost to the strongest of what attacks laid, added to other slows.
    laid_slow_bp: i32,
    laid_attack_slow: i32,
    /// Flat enemy attack speed slows accumulated from hostile modifiers, reduced by
    /// Tiny's unbroken Insurmountable slow resistance before clamping IAS.
    enemy_as_slow: Fixed,
    kill_stack_cap: i32,
    /// The magic resistance cut of the strongest ethereal form worn: several do not stack
    /// (Liquipedia, Ghost Scepter: "the one with higher value takes priority"). Absent for one
    /// that wears none.
    ethereal_pct: Option<i32>,
    /// Movement slow percent from Dust of Appearance, applied only when the unit is invisible.
    dust_slow_pct: i32,
}

impl Sums {
    fn of(on_it: Option<&Modifiers>) -> Sums {
        Sums {
            pace: Pace::of(on_it),
            boots_speed: Fixed::ZERO,
            min_pace_floor: 0,
            absolute_pace: None,
            hex_base_speed: None,
            damage_pct: 0,
            fractional_damage_bp: 0,
            outgoing_attack_pct: 0,
            bonus_damage: 0,
            bonus_spread: 0,
            attack_speed_pct: 0,
            total_armor_pct: 0,
            incoming_damage_bp: 0,
            zero_vision: false,
            restoration_cut_bp: 0,
            restoration_amp_bp: 0,
            incoming_heal_amp_bp: 0,
            restoration_neg_bp: 0,
            restoration_blocked: false,
            restoration_redirect_pct: 0,
            extra_hp_regen: Fixed::ZERO,
            hp_regen_amp_pct: 0,
            mana_regen_amp_pct: 0,
            laid_slow_bp: 0,
            laid_attack_slow: 0,
            enemy_as_slow: Fixed::ZERO,
            kill_stack_cap: 0,
            ethereal_pct: None,
            dust_slow_pct: 0,
        }
    }

    fn add_restoration_mod(&mut self, mod_bp: i32) {
        if mod_bp > 0 {
            self.restoration_amp_bp = bota_core::diminishing_both(self.restoration_amp_bp, mod_bp);
        } else if mod_bp < 0 {
            self.restoration_neg_bp = bota_core::diminishing_both(self.restoration_neg_bp, -mod_bp);
        }
    }
}

fn visage_damage_bonus(
    entity: Entity,
    abilities: &Table<AbilityBook>,
    summons: &crate::game::TimedSummons,
) -> i32 {
    let Some(book) = abilities.get(entity) else {
        return 0;
    };
    let level = |book: &AbilityBook, id| {
        book.slots
            .iter()
            .find(|s| s.id == id)?
            .level
            .checked_sub(1)
            .map(usize::from)
    };
    let data = &VISAGE_SUMMON_FAMILIARS_V;
    if let Some(level) = level(book, AbilityId::SUMMON_FAMILIARS) {
        return book.lv_talented(&data.visage_base_damage, level).int();
    }
    let Some(level) = level(book, AbilityId::SUMMON_FAMILIARS_STONE_FORM) else {
        return 0;
    };
    let owner = summons
        .0
        .iter()
        .find(|s| s.entity == entity && s.ability == AbilityId::SUMMON_FAMILIARS)
        .and_then(|s| abilities.get(s.owner));
    let damage = data.familiar_attack_damage.value;
    owner.map_or(0, |book| {
        book.talented(damage, level).int() - damage.at(level).int()
    })
}

fn stone_caller_damage_bp(
    entity: Entity,
    book: Option<&AbilityBook>,
    level: u8,
    charges: &[crate::game::AbilityChargeSlot],
    used: bool,
) -> i32 {
    if !book.is_some_and(|b| {
        b.slots
            .iter()
            .any(|s| s.id == AbilityId::STONE_CALLER && s.level > 0)
    }) {
        return 0;
    }
    let data = &EARTH_SPIRIT_STONE_CALLER_V;
    let limit = data.ability_charges.at(0).int() + i32::from(level / 5);
    let unused = charges
        .iter()
        .find(|c| c.owner == entity && c.ability == AbilityId::STONE_CALLER)
        .map_or(limit, |c| {
            (limit + i32::from(c.charges) - i32::from(c.max_charges)).clamp(0, limit)
        });
    let per_stone = data.attack_damage_per_stone.at(0).0;
    let refreshed = if used {
        data.attack_damage_per_stone_used.at(0).0
    } else {
        0
    };
    (unused * per_stone + refreshed) / 10
}

pub(super) fn effective_blight_armor_cut<'a>(mods: impl Iterator<Item = &'a Modifier>) -> Fixed {
    mods.filter_map(|held| {
        let ModifierKind::Laid { item, potency, .. } = held.kind else {
            return None;
        };
        item_def(item)?.on_attack.map(|laid| laid.armor_at(potency))
    })
    .max()
    .unwrap_or(Fixed::ZERO)
    .max(Fixed::ZERO)
}

/// The attack damage as Dota adds it up (Liquipedia, *Attack Damage*: the
/// base and main value times the percent bonus multiplier, plus the flat
/// bonuses): the main damage, its base and what the primary attribute pays,
/// is taken once by the sum of every percent bonus, its spread with it, and
/// every flat bonus comes after.
fn attack_damage(now: &mut Stats, sums: &Sums) {
    let main = now.damage;
    now.base_attack_damage = main;
    now.base_attack_spread = now.damage_spread;
    let damage_bp = sums.damage_pct * (rules::NOMINAL_BP / 100) + sums.fractional_damage_bp;
    let bonus =
        |base| (i64::from(base) * i64::from(damage_bp) / i64::from(rules::NOMINAL_BP)) as i32;
    now.damage = main + bonus(main) + sums.bonus_damage;
    now.damage_spread += bonus(now.damage_spread) + sums.bonus_spread;
    if sums.outgoing_attack_pct != 0 {
        let keep = (100 + sums.outgoing_attack_pct).max(0);
        now.damage = now.damage * keep / 100;
        now.damage_spread = now.damage_spread * keep / 100;
        now.base_attack_damage = now.base_attack_damage * keep / 100;
        now.base_attack_spread = now.base_attack_spread * keep / 100;
    }
}

/// Who wears what is on a unit, as its modifiers read it: `base_armor`, what
/// a share of its base armor is taken of, whether it is a hero, whether it is
/// an illusion, and whether the fountain's buff shelters it.
#[derive(Clone, Copy, Default)]
struct Wearer {
    base_armor: i64,
    health_fraction: Fixed,
    hero: bool,
    ranged: bool,
    illusion: bool,
    sheltered_by_fountain: bool,
    night: bool,
    hero_level: u8,
    broken: bool,
    artifact_potency: i32,
    melee_range_bonus: i32,
    finger_kills: u32,
    finger_per_kill: i32,
    culling_level: usize,
}

/// A bonus as a unit keeps it: an illusion keeps none of a bonus of attack
/// damage, armor or magic resistance, but every cut of them.
fn kept<T: Ord + Default>(illusion: bool, bonus: T) -> T {
    if illusion {
        bonus.min(T::default())
    } else {
        bonus
    }
}

/// Adds what the inventory proper carries; its flat damage is a bonus, and
/// an illusion keeps none of it nor of the armor.
fn add_carried(
    now: &mut Stats,
    bat: &mut BatPlan,
    sums: &mut Sums,
    carried: &Carried,
    illusion: bool,
    night: bool,
    is_hero: bool,
) {
    now.attributes += carried.attributes;
    if carried.primary_stat != 0 || carried.primary_stat_universal != 0 {
        match now.primary {
            Some(bota_proto::Attribute::Strength) => {
                now.attributes.strength += Fixed::from_int(carried.primary_stat);
            }
            Some(bota_proto::Attribute::Agility) => {
                now.attributes.agility += Fixed::from_int(carried.primary_stat);
            }
            Some(bota_proto::Attribute::Intelligence) => {
                now.attributes.intelligence += Fixed::from_int(carried.primary_stat);
            }
            None if is_hero => {
                now.attributes += Attributes::all(carried.primary_stat_universal);
            }
            None => {}
        }
    }
    now.aoe_bonus = carried.aoe_bonus;
    now.aoe_pct = carried.aoe_pct;
    now.cast_range_bonus = carried.cast_range_bonus;
    now.bonus_gpm = kept(illusion, carried.bonus_gpm);
    now.bonus_potency_pct = carried.bonus_potency_pct;
    now.debuff_amp_pct = now.debuff_amp_pct.saturating_add(carried.debuff_amp_pct);
    now.attack_magic_damage = kept(illusion, carried.attack_magic_damage);
    now.enemy_knockback_resist_bp =
        bota_core::resist_both(now.enemy_knockback_resist_bp, carried.knockback_resist_bp);
    now.all_knockback_resist_bp =
        bota_core::resist_both(now.all_knockback_resist_bp, carried.all_knockback_resist_bp);
    if carried.incoming_damage_pct != 0 {
        sums.incoming_damage_bp += carried.incoming_damage_pct * 100;
    }
    if carried.outgoing_damage_pct != 0 {
        let delta = kept(illusion, carried.outgoing_damage_pct) * rules::NOMINAL_BP / 100;
        now.physical_amp_bp += delta;
        now.magic_amp_bp += delta;
        now.pure_amp_bp += delta;
    }
    add_carried_combat(now, bat, sums, carried, illusion, night);
}

fn add_carried_combat(
    now: &mut Stats,
    bat: &mut BatPlan,
    sums: &mut Sums,
    carried: &Carried,
    illusion: bool,
    night: bool,
) {
    if carried.bat_reduce_pct != 0 {
        let factor = (100 - carried.bat_reduce_pct).clamp(1, 200) as u32;
        bat.item_factor = Some(factor);
    }
    if carried.unobstructed {
        now.unobstructed_movement = true;
        now.tree_walking = true;
        now.phased = true;
    }
    now.max_hp = sat_fixed_add(now.max_hp, sat_fixed_int(carried.hp));
    now.max_mana = sat_fixed_add(now.max_mana, sat_fixed_int(carried.mana));
    sums.bonus_damage += kept(illusion, carried.damage);
    sums.damage_pct += carried.base_damage_pct;
    now.damage_to_creeps += kept(illusion, carried.damage_to_creeps);
    now.attack_speed += Fixed::from_int(carried.attack_speed);
    sums.attack_speed_pct += carried.attack_speed_pct;
    now.armor += kept(illusion, carried.armor);
    sums.boots_speed = sums.boots_speed.max(Fixed::from_int(carried.move_speed));
    now.move_speed += Fixed::from_int(carried.lace_speed + carried.flat_move_speed);
    if night && carried.night_vision != 0 {
        now.vision += Fixed::from_int(carried.night_vision);
    }
    if carried.vision_reduce_pct != 0 {
        let keep = (100 - carried.vision_reduce_pct).clamp(0, 100);
        now.vision = now.vision * Fixed::from_ratio(keep, 100);
    }
    now.evasion = carried.evasion;
    now.lifesteal_pct += carried.lifesteal_pct;
    now.attack_heal += kept(illusion, carried.attack_heal);
    now.roll_count = now.roll_count.max(kept(illusion, carried.roll_count));
    sums.bonus_spread += kept(illusion, carried.max_damage);
    now.spell_lifesteal_pct += carried.spell_lifesteal_pct;
    now.spell_amp_pct += carried.spell_amp_pct;
    now.cast_speed_pct += carried.cast_speed_pct;
    now.cast_time_reduction_pct += carried.cast_time_reduction_pct;
    now.damage_block = carried.damage_block;
    now.damage_blocks = carried.damage_blocks;
    let range = if now.projectile_speed.is_none() {
        carried.melee_range
    } else {
        carried.ranged_range
    };
    now.attack_range += Fixed::from_int(range);
    if let Some(speed) = &mut now.projectile_speed {
        *speed += Fixed::from_int(carried.projectile_speed_bonus);
    }
    sums.kill_stack_cap = carried.kill_stack_cap;
}

/// What the flesh heap has kept, worth strength by the stack, what the
/// keeper's talents make of it. Only a hero whose innate it is keeps any.
fn add_heap(now: &mut Stats, kept: u32, book: Option<&AbilityBook>) {
    if kept == 0 {
        return;
    }
    let per_stack = book.map_or(rules::FLESH_HEAP_STRENGTH_PER_STACK, |book| {
        fixed(book.talented(rules::FLESH_HEAP_STRENGTH_VALUE, 0))
    });
    let kept = i32::try_from(kept).unwrap_or(i32::MAX);
    now.attributes.strength =
        sat_fixed_add(now.attributes.strength, sat_fixed_mul_int(per_stack, kept));
}

/// Adds what every working modifier on a unit is worth to its stats, each
/// percent change of its pace and of its main attack damage, and its flat
/// bonus damage, to `sums` (a slow taken off, a haste added). What holds a
/// unit still, what burns it and what it hands out are read where they are
/// acted on, not here.
fn bright_speed_bonus(
    intelligence: Fixed,
    book: Option<&AbilityBook>,
    broken: bool,
    spirit_form: bool,
) -> Fixed {
    let Some(book) = book.filter(|book| {
        !broken
            && book
                .slots
                .iter()
                .any(|slot| slot.id == bota_proto::AbilityId::BRIGHT_SPEED && slot.level > 0)
    }) else {
        return Fixed::ZERO;
    };
    let per_speed = KEEPER_OF_THE_LIGHT_BRIGHT_SPEED_V
        .intelligence_per_speed
        .at(0)
        .int();
    let bonus = Fixed::from_ratio(intelligence.to_int().max(0) / per_speed, 1);
    if spirit_form {
        let amp = book
            .lv_talented(&KEEPER_OF_THE_LIGHT_SPIRIT_FORM_V.movement_speed, 0)
            .int();
        bonus * Fixed::from_ratio(100 + amp, 100)
    } else {
        bonus
    }
}

fn hide_body(now: &mut Stats) {
    now.hidden_body = true;
    now.hides = true;
    now.true_sight_immune = true;
}

fn banish_out_of_world(now: &mut Stats, phased: bool) {
    now.out_of_world = true;
    now.invulnerable = true;
    hide_body(now);
    now.phased |= phased;
}

fn add_magic_resist_pct(now: &mut Stats, pct: i32, immunity: bool) {
    if pct != 0 {
        let resist_bp =
            (pct * rules::NOMINAL_BP / 100).clamp(rules::MIN_MAGIC_RESIST_BP, rules::NOMINAL_BP);
        add_magic_resistance(now, resist_bp, immunity);
    }
}

fn eval_hero_level_milli(
    val: &bota_core::AbilityValue,
    hero_level: u8,
    book: Option<&AbilityBook>,
    has_scepter: bool,
) -> i32 {
    let mut out = val
        .talented(0, |b| {
            (b == "special_bonus_scepter" && has_scepter)
                || book.is_some_and(|book| book.has_talent_key(b))
        })
        .0;
    for &(_, bonus) in val.bonuses {
        if let bota_core::Bonus::HeroLevels { add, every } = bonus
            && hero_level > 0
            && every > 0
        {
            out = out.saturating_add(add.0.saturating_mul(i32::from(hero_level / every)));
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn add_modifiers<'a>(
    now: &mut Stats,
    bat: &mut BatPlan,
    sums: &mut Sums,
    working: impl Iterator<Item = &'a Modifier>,
    wearer: Wearer,
    entity: Entity,
    cx: &StatsCx<'_>,
) {
    let (modifiers, abilities, teams) = (cx.modifiers, cx.abilities, cx.team);
    let mut asleep = false;
    for held in working {
        let as_before = now.attack_speed;
        if held.flags.has(crate::game::ModifierFlags::HASTED) {
            sums.min_pace_floor = sums.min_pace_floor.max(HASTE_RUNE_SPEED);
        }
        let extra = modifiers.extra(held);
        sums.pace.change_bp(i32::from(extra.move_speed_bp));
        sums.extra_hp_regen += extra.hp_regen;
        now.attack_speed += extra.attack_speed_flat;
        now.move_speed += sums.pace.flat_value(extra.move_speed_flat);
        let effect = held.kind.effect_id();
        if bota_core::effect_def(effect).is_some_and(|def| def.true_sight_target)
            && let Some(side) = super::visibility::effect_caster_team(held, teams, cx.entities)
        {
            now.target_reveal.add(side);
        }
        if bota_core::item_modifier(held.kind).is_some_and(|item| item.reveals_invis)
            && let Some(side) = super::visibility::effect_caster_team(held, teams, cx.entities)
        {
            now.target_detected.add(side);
        }
        match effect {
            EffectId::SONG_OF_THE_SIREN => asleep = true,
            EffectId::NAGA_EELSKIN => {
                let milli_pct = modifiers.cached_radius(held).unwrap_or(0).clamp(0, 100_000) as u32;
                now.evasion = now
                    .evasion
                    .or(Odds::parts(milli_pct * (Odds::WHOLE / 100_000)));
            }
            EffectId::INK_TRAIL_DEBUFF => {
                if let Some(&side) = held.source.and_then(|s| teams.get(s)) {
                    now.target_reveal.add(side);
                }
            }
            EffectId::PACK_HUNTER_MARKED => {
                if let ModifierKind::PackHunterMark { side, .. } = held.kind {
                    now.target_reveal.add(side);
                }
            }
            EffectId::LYCAN_WOLF => {
                if let Some(source) = held.source {
                    bat.lycan_cuts += usize::from(
                        abilities
                            .get(source)
                            .is_some_and(|b| b.has_talent_key("special_bonus_unique_lycan_2")),
                    );
                }
            }
            EffectId::CURIOSITY => {
                if let ModifierKind::Stacks { stacks, .. } = held.kind {
                    let (damage, aoe, amp_milli) =
                        super::rubick_curiosity::curiosity_bonuses(stacks, abilities.get(entity));
                    now.damage += damage;
                    now.aoe_bonus += aoe;
                    now.debuff_amp_pct += amp_milli / 1000;
                }
            }
            _ => {}
        }
        fold_modifier(now, bat, sums, held, wearer, modifiers);
        if held.is_hostile() && now.attack_speed < as_before {
            sums.enemy_as_slow += as_before - now.attack_speed;
            now.attack_speed = as_before;
        }
    }
    now.song_sleep_only = asleep && !now.invulnerable && !now.out_of_world;
    now.invulnerable |= asleep;
}

fn fold_modifier(
    now: &mut Stats,
    bat: &mut BatPlan,
    sums: &mut Sums,
    held: &Modifier,
    wearer: Wearer,
    modifiers: &crate::game::ModifierTable,
) {
    match held.kind {
        ModifierKind::Spell {
            ability: NeutralAbility::Purge,
            amount,
            ..
        } => sums.pace.change(-i32::from(amount).min(100)),
        ModifierKind::Spell { ability, level, .. } => {
            if let Some(buff) = spell_buff(ability) {
                add_buff(now, sums, &buff, level, wearer, false);
            }
        }
        ModifierKind::ItemBuff { item, amount, .. } => {
            let template = crate::game::checked_item_modifier(held.kind);
            if let Some((mut buff, level)) = held.kind.stat_buff_for(wearer.ranged) {
                if item == bota_core::HELM_OF_THE_HIVEMIND {
                    for (_, ranks) in buff
                        .stats
                        .iter_mut()
                        .filter(|(stat, _)| *stat == Stat::CastRangeBonus)
                    {
                        *ranks = ranks.map(|bonus| bonus * wearer.artifact_potency / 100);
                    }
                }
                if let Some(potency) = modifiers.cached_radius(held)
                    && let Some(def) = item_def(item)
                    && def.curio_scaled("heal_reduce")
                {
                    let cut_bp = def.curio_value_bp("heal_reduce", potency);
                    sums.add_restoration_mod(-cut_bp.clamp(0, rules::NOMINAL_BP));
                    for (_, ranks) in buff
                        .stats
                        .iter_mut()
                        .filter(|(stat, _)| *stat == Stat::RestorationCutPct)
                    {
                        *ranks = [0; 4];
                    }
                }
                if let StatCurve::LinearFade { fade_ticks } = StatCurve::of(held) {
                    for (_, ranks) in buff
                        .stats
                        .iter_mut()
                        .filter(|(stat, _)| *stat == Stat::MovePct)
                    {
                        *ranks = ranks.map(|slow| {
                            bota_core::faded(
                                slow,
                                held.ticks_left.unwrap_or_default(),
                                u32::from(fade_ticks),
                            )
                        });
                    }
                }
                add_buff(
                    now,
                    sums,
                    &buff,
                    level,
                    wearer,
                    template.is_some_and(|t| t.debuff_immune),
                );
            }
            if let Some(template) = template {
                if let Some(delta) = template.delta {
                    add_stat_delta(now, sums, delta, bota_core::ModFlags::NONE, wearer);
                }
                apply_presence_flags(now, sums, template.flags);
                if template.temp_mana > 0 && amount > 0 {
                    now.temp_mana = now.temp_mana.saturating_add(amount);
                }
            }
            match super::restoration::effect(held, modifiers) {
                Some(super::restoration::Effect::Cut(pct)) => {
                    sums.add_restoration_mod(-(pct.clamp(0, 100) * rules::NOMINAL_BP / 100));
                }
                Some(super::restoration::Effect::Redirect { pct, .. }) => {
                    sums.restoration_redirect_pct =
                        sums.restoration_redirect_pct.saturating_add(pct);
                }
                None => {}
            }
        }
        ModifierKind::StatBuff { .. } => {
            if let Some((buff, level)) = modifiers.stat_buff(held) {
                add_buff(now, sums, &buff, level, wearer, false);
            }
        }
        ModifierKind::Track { damage_amp_pct, .. } => {
            sums.incoming_damage_bp += i32::from(damage_amp_pct) * 100;
        }
        ModifierKind::StatMod {
            effect,
            mut delta,
            flags,
            ..
        } => {
            if effect == EffectId::WITHERING_MIST
                && let Some(most) = modifiers.cached_radius(held)
            {
                let kept = [-i32::from(delta.heal_amp_pct), most];
                let laying = bota_core::Laying::unbonused(0)
                    .with_kept(&kept)
                    .with_wearer_health(wearer.health_fraction);
                let cut = crate::game::World::effect_stat(effect, &laying);
                sums.add_restoration_mod(-cut.restoration_cut_bp);
                delta.heal_amp_pct = 0;
            }
            fold_stat_mod(now, bat, sums, held, effect, delta, flags, wearer);
        }
        ModifierKind::Periodic {
            effect,
            mut delta,
            flags,
            ..
        } => {
            if effect == EffectId::LICH_FROST_SHIELD {
                delta.incoming_damage_pct = 0;
            }
            if matches!(StatCurve::of(held), StatCurve::LinearFade { .. }) {
                let kept = [i32::from(delta.move_speed_pct)];
                let laying = bota_core::Laying::unbonused(0)
                    .with_kept(&kept)
                    .with_age(held_elapsed(held), held.ticks_total.unwrap_or_default());
                delta.move_speed_pct = crate::game::World::effect_stat(effect, &laying)
                    .delta
                    .move_speed_pct;
            }
            if effect == EffectId::BANE_ENFEEBLE {
                sums.outgoing_attack_pct += i32::from(std::mem::take(&mut delta.damage_pct));
            }
            add_stat_delta(now, sums, delta.delta(), flags, wearer);
        }
        ModifierKind::Stacks {
            effect,
            stacks,
            per_stack,
            ..
        } => {
            if !(wearer.broken
                && bota_core::effect_def(effect)
                    .is_some_and(|row| row.break_policy == bota_core::BreakPolicy::SuppressEffect))
            {
                let mut scaled = per_stack.scaled(stacks);
                if effect == EffectId::TAILWIND {
                    let kept = [i32::from(per_stack.move_speed_pct)];
                    let laying = bota_core::Laying::unbonused(0)
                        .with_stacks(stacks)
                        .with_kept(&kept)
                        .with_age(held_elapsed(held), held.ticks_total.unwrap_or_default());
                    scaled.move_speed_pct = 0;
                    scaled.move_speed_bp = 0;
                    sums.pace.fractional_pct +=
                        crate::game::World::effect_stat(effect, &laying).pace;
                }
                if effect == EffectId::BRISTLEBACK_VISCOUS_NASAL_GOO && stacks > 0 {
                    scaled.armor_tenths =
                        scaled.armor_tenths.saturating_add(per_stack.armor_tenths);
                    let base_slow = BRISTLEBACK_VISCOUS_NASAL_GOO_V.base_move_slow.first().int();
                    scaled.move_speed_pct = scaled
                        .move_speed_pct
                        .saturating_sub(base_slow.clamp(0, i32::from(i16::MAX)) as i16);
                }
                add_stat_delta(now, sums, scaled, bota_core::ModFlags::NONE, wearer);
            }
            if effect == EffectId::OVERPOWER {
                let stat = crate::game::World::effect_stat(
                    effect,
                    &bota_core::Laying::unbonused(0).with_stacks(stacks),
                );
                now.attack_speed +=
                    Fixed::from_int(i32::from(stat.delta.attack_speed)) + stat.attack_speed;
            } else if effect == EffectId::ELECTRIC_RAVE && stacks > 0 {
                let bonus_as = STORM_SPIRIT_OVERLOAD_V
                    .shard_attack_speed_bonus
                    .value
                    .talented(0, |k| k == "special_bonus_shard")
                    .int();
                now.attack_speed += Fixed::from_int(bonus_as);
            }
        }
        ModifierKind::Haste { pct } => sums.pace.change(pct.max(0)),
        ModifierKind::Shadowraze { stacks, slow_pct } if slow_pct > 0 => {
            sums.pace.change(
                -i32::from(stacks)
                    .saturating_mul(i32::from(slow_pct))
                    .min(100),
            );
        }
        ModifierKind::Rotting {
            slow_pct,
            regen_cut_pct,
            ..
        } => {
            sums.pace.change(-i32::from(slow_pct).clamp(0, 100));
            if regen_cut_pct > 0 {
                sums.add_restoration_mod(
                    -(i32::from(regen_cut_pct).clamp(0, 100) * rules::NOMINAL_BP / 100),
                );
            }
        }
        ModifierKind::Swallowed { .. }
        | ModifierKind::StormboltHide
        | ModifierKind::VoodooSwitcheroo
        | ModifierKind::DeathSeekerHide
        | ModifierKind::MantaPhase
        | ModifierKind::TricksOfTheTradePhase => banish_out_of_world(now, true),
        ModifierKind::SmokeScreen {
            miss_pct,
            armor_reduction,
            ..
        } => {
            now.blind = now.blind.or(Odds::percent(miss_pct));
            if armor_reduction > 0 {
                now.armor -= Fixed::from_int(i32::from(armor_reduction));
            }
        }
        ModifierKind::CloakAndDagger {
            faded: true,
            bonus_ms_pct,
            ..
        } if !wearer.broken => {
            now.hides = true;
            if bonus_ms_pct > 0 {
                sums.pace.change(i32::from(bonus_ms_pct));
            }
        }
        ModifierKind::Afterburner { half_ms } => {
            now.move_speed += Fixed::from_ratio(i32::from(half_ms), 2);
        }
        ModifierKind::WrathOfGod if !wearer.broken => {
            sums.bonus_damage += kept(
                wearer.illusion,
                bota_core::wrath_of_god_damage(now.attributes.strength, wearer.hero_level),
            );
        }
        ModifierKind::Witchcraft if !wearer.broken => {
            sums.pace
                .change_bp(bota_core::witchcraft_move_speed_bp(wearer.hero_level));
        }
        ModifierKind::SpiritSiphon { attack_slow, .. } if attack_slow > 0 => {
            now.attack_speed -= Fixed::from_int(i32::from(attack_slow));
        }
        ModifierKind::Hexed { movespeed, .. } => {
            sums.hex_base_speed = Some(
                sums.hex_base_speed
                    .map_or(movespeed, |had| had.min(movespeed)),
            );
        }
        ModifierKind::Dismembered { pulling: true, .. } => {
            now.phased = true;
        }
        ModifierKind::ManaDrain { move_pct, ally } => {
            sums.pace.change(if ally {
                move_pct.max(0)
            } else {
                -move_pct.clamp(0, 100)
            });
        }
        ModifierKind::ManaDrainImmunity { magic_resist_pct } => {
            add_magic_resist_pct(now, kept(wearer.illusion, magic_resist_pct), true);
        }
        ModifierKind::FingerPunch { level, .. } => {
            now.projectile_speed = None;
            now.attack_range =
                Fixed::from_int(rules::FINGER_PUNCH_ATTACK_RANGE + wearer.melee_range_bonus);
            now.move_speed += Fixed::from_int(rules::FINGER_PUNCH_BONUS_MS);
            let idx = usize::from(level).min(rules::FINGER_PUNCH_BONUS_DAMAGE.len() - 1);
            let extra = i32::try_from(wearer.finger_kills)
                .unwrap_or(i32::MAX)
                .saturating_mul(wearer.finger_per_kill);
            sums.bonus_damage += kept(
                wearer.illusion,
                rules::FINGER_PUNCH_BONUS_DAMAGE[idx].saturating_add(extra),
            );
        }
        ModifierKind::EnchantTotem { damage_pct, .. } => {
            sums.damage_pct += damage_pct;
            now.attack_range += Fixed::from_int(rules::ENCHANT_TOTEM_BONUS_RANGE);
        }
        ModifierKind::BloodGrenade { .. } => {
            sums.pace
                .change(-grenade_of(held.inflictor).map_or(0, |spec| spec.slow_pct));
        }
        ModifierKind::BonusArmor { armor, .. } => now.armor += kept(wearer.illusion, armor),
        ModifierKind::ArmorBroken { armor, magic_pct } => {
            now.armor -= armor;
            if magic_pct != 0 {
                let_more_magic_through(now, magic_pct);
            }
        }
        ModifierKind::Laid { item, potency, .. } => {
            if let Some(laid) = item_def(item).and_then(|def| def.on_attack) {
                let slow = laid.slow_bp_at(wearer.ranged, potency);
                sums.laid_slow_bp = sums.laid_slow_bp.max(slow.clamp(0, rules::NOMINAL_BP));
                let as_slow = laid.attack_slow_at(wearer.ranged, potency);
                sums.laid_attack_slow = sums.laid_attack_slow.max(as_slow.max(0));
                let cut = laid.restoration_cut_bp_at(potency);
                sums.restoration_cut_bp =
                    sums.restoration_cut_bp.max(cut.clamp(0, rules::NOMINAL_BP));
                let spell_cut = laid.spell_amp_debuff_bp_at(potency);
                now.spell_amp_debuff_bp = now.spell_amp_debuff_bp.max(spell_cut.max(0));
            }
        }
        ModifierKind::LaidMagicResist { item, potency } => {
            if let Some(cut) = item_def(item)
                .and_then(|def| def.on_attack)
                .map(|laid| laid.magic_resist_cut_pct_at(potency))
                .filter(|&cut| cut > 0)
            {
                let_more_magic_through(now, cut);
            }
        }
        ModifierKind::PurgeSlow { rate } => {
            let pct = super::item_runtime::decaying_step_pct(
                100,
                rate,
                held.ticks_left,
                held.ticks_total,
            );
            sums.pace.change(-pct.clamp(0, 100));
        }
        ModifierKind::SuppressBuff { speed_pct, rate } => {
            now.phased = true;
            let pct = super::item_runtime::decaying_step_pct(
                speed_pct,
                rate,
                held.ticks_left,
                held.ticks_total,
            );
            sums.pace.change(pct.max(0));
        }
        ModifierKind::Ethereal { pct } => {
            sums.ethereal_pct = Some(sums.ethereal_pct.map_or(pct, |had| had.max(pct)));
        }
        ModifierKind::Control {
            control: bota_core::Control::Hex,
            ..
        } => {
            sums.hex_base_speed = Some(sums.hex_base_speed.map_or(140, |had| had.min(140)));
        }
        ModifierKind::Control {
            control: bota_core::Control::Ethereal,
            ..
        } => {
            sums.ethereal_pct = Some(sums.ethereal_pct.unwrap_or(0));
        }
        ModifierKind::GhostShroud {
            heal_bonus_pct,
            magic_resist_cut_pct,
            ..
        } => {
            let cut = i32::from(magic_resist_cut_pct);
            sums.ethereal_pct = Some(sums.ethereal_pct.map_or(cut, |had| had.max(cut)));
            sums.add_restoration_mod(i32::from(heal_bonus_pct) * 100);
            sums.mana_regen_amp_pct += i32::from(heal_bonus_pct);
        }
        ModifierKind::HeartstopperAura {
            heal_reduction_pct, ..
        } if heal_reduction_pct > 0 => {
            sums.add_restoration_mod(
                -(i32::from(heal_reduction_pct).clamp(0, 100) * rules::NOMINAL_BP / 100),
            );
        }
        ModifierKind::Guarded { armor, .. } => {
            now.armor += kept(wearer.illusion, Fixed::from_int(armor));
        }
        ModifierKind::Inspired {
            magic_resist_pct, ..
        } => add_magic_resist_pct(now, kept(wearer.illusion, magic_resist_pct), false),
        ModifierKind::Shielded | ModifierKind::FountainInvulnerable => now.invulnerable = true,
        ModifierKind::Fountain { .. } if wearer.sheltered_by_fountain => {
            now.invulnerable = true;
            sums.min_pace_floor = sums.min_pace_floor.max(rules::COURIER_FOUNTAIN_SPEED);
        }
        ModifierKind::Phased => now.phased = true,
        ModifierKind::Flying => {
            now.flies = true;
            now.flying_vision = true;
        }
        ModifierKind::FountainPassive => {
            now.accuracy = now.accuracy.or(Odds::percent(rules::FOUNTAIN_ACCURACY_PCT));
        }
        ModifierKind::Fortified => now.glyph = true,
        ModifierKind::RuneAmplifyDamage => {
            sums.damage_pct += kept(wearer.illusion, AMPLIFY_DAMAGE_PCT);
            now.physical_amp_bp += AMPLIFY_SPELL_AMP_BP;
            now.magic_amp_bp += AMPLIFY_SPELL_AMP_BP;
            now.pure_amp_bp += AMPLIFY_SPELL_AMP_BP;
        }
        ModifierKind::RuneHaste => {
            sums.min_pace_floor = sums.min_pace_floor.max(HASTE_RUNE_SPEED);
        }
        ModifierKind::RuneInvisibility => {
            now.hides |= held
                .ticks_total
                .zip(held.ticks_left)
                .is_some_and(|(total, left)| total.saturating_sub(left) >= INVISIBILITY_FADE_TICKS);
        }
        ModifierKind::RuneDisguise => {
            now.hides = true;
            now.true_sight_immune = true;
        }
        ModifierKind::LastWord { side, .. } => {
            now.vision_grant = Some((side, Fixed::from_int(300)));
        }
        ModifierKind::VisionGrant { side, day, night } => {
            now.vision_grant = Some((
                side,
                Fixed::from_int(if wearer.night { night } else { day }),
            ));
        }
        ModifierKind::Journey { ability, stops, .. } => {
            if let Some(policy) = bota_core::migration_of(ability) {
                now.move_speed += Fixed::from_int(
                    (i32::from(stops) * policy.speed_per_stop).min(policy.max_speed_bonus),
                );
            }
        }
        ModifierKind::ShadowStrike { slow_pct, .. } => {
            let left = held.ticks_left.unwrap_or(0);
            let total = held
                .ticks_total
                .unwrap_or(rules::SHADOW_STRIKE_DURATION_TICKS);
            sums.pace.change_bp(-bota_core::shadow_strike_slow_bp(
                i32::from(slow_pct),
                left,
                total,
            ));
        }
        ModifierKind::BattleHunger {
            slow_pct,
            facing_away: true,
            ..
        } => sums.pace.change(-i32::from(slow_pct)),
        ModifierKind::Counter { effect, count } => match effect {
            EffectId::CULLING_BLADE_PERMANENT => {
                now.armor += kept(
                    wearer.illusion,
                    bota_core::culling_blade_armor_bonus(count, wearer.culling_level),
                );
            }
            EffectId::DUEL_DAMAGE_BOOST if !wearer.illusion => {
                sums.bonus_damage += count.min(i32::MAX as u32) as i32;
            }
            EffectId::ALCHEMIST_SCEPTER_SYNTH if !wearer.illusion && !wearer.broken => {
                let per = ALCHEMIST_GOBLINS_GREED_V.scepter_bonus_damage.first().int();
                sums.bonus_damage += per.saturating_mul(count.min(100) as i32);
            }
            EffectId::TIDEHUNTER_LEVIATHANS_CATCH if !wearer.illusion => {
                let (hp, range, _) = bota_core::leviathans_catch_bonuses(count);
                now.max_hp += Fixed::from_int(hp);
                now.attack_range += Fixed::from_int(range);
            }
            EffectId::EYE_OF_THE_STORM_ARMOR => {
                let stacks = i32::try_from(count).unwrap_or(i32::MAX);
                now.armor -=
                    Fixed::from_int(stacks.saturating_mul(rules::EYE_OF_THE_STORM_ARMOR_REDUCTION));
            }
            _ => {}
        },
        ModifierKind::SwiftBlink { move_pct, .. } => {
            now.phased = true;
            sums.pace.change(move_pct);
        }
        ModifierKind::OverwhelmingBlink {
            move_slow,
            attack_slow,
            ..
        } => {
            sums.pace.change(-move_slow);
            now.attack_speed -= Fixed::from_int(attack_slow);
        }
        ModifierKind::Cyclone { movable_speed, .. } => {
            now.cyclone = true;
            now.invulnerable = true;
            now.phased = true;
            if movable_speed > 0 {
                now.unobstructed_movement = true;
                sums.absolute_pace = Some(movable_speed);
            }
        }
        ModifierKind::ItemInvis {
            effect,
            fade_left,
            move_pct,
            phased,
            ..
        } => {
            let glimmer = effect == EffectId::GLIMMER_CAPE_FADE;
            if fade_left == 0 {
                now.hides = true;
                now.phased |= phased;
                if glimmer && move_pct != 0 {
                    now.move_speed += Fixed::from_int(move_pct);
                }
            }
            if !glimmer && move_pct != 0 {
                sums.pace.change(move_pct);
            }
        }
        ModifierKind::DustRevealed { slow_pct } if slow_pct != 0 => {
            sums.dust_slow_pct = sums.dust_slow_pct.max(slow_pct);
        }
        ModifierKind::SmokeOfDeceit { move_pct, .. } => {
            now.hides = true;
            now.true_sight_immune = true;
            if move_pct != 0 {
                sums.pace.change(move_pct);
            }
        }
        ModifierKind::CaduceusSlow { slow_pct, .. } => sums.pace.change(-slow_pct),
        ModifierKind::EchoSabreSlow {
            slow_pct,
            attack_slow,
        } => {
            sums.pace.change(-slow_pct);
            now.attack_speed -= Fixed::from_int(attack_slow);
        }
        ModifierKind::CaduceusHaste { move_pct } => sums.pace.change(move_pct),
        ModifierKind::SoulDamage {
            restoration_cut_pct,
            ..
        } => {
            let cut_bp = modifiers
                .cached_radius(held)
                .unwrap_or(i32::from(restoration_cut_pct) * 100);
            sums.add_restoration_mod(-cut_bp.clamp(0, rules::NOMINAL_BP));
        }
        ModifierKind::HealAmpBuff { amp_pct, .. } => {
            if amp_pct > 0 {
                sums.incoming_heal_amp_bp = bota_core::diminishing_both(
                    sums.incoming_heal_amp_bp,
                    (amp_pct * 100).clamp(0, rules::NOMINAL_BP),
                );
            }
        }
        ModifierKind::BloodslingerDebuff {
            slow_min_pct,
            slow_max_pct,
            total_ticks,
            ..
        } => {
            let (min_s, max_s) = (i32::from(slow_min_pct), i32::from(slow_max_pct));
            let total = i32::from(total_ticks).max(1);
            let left = (held.ticks_left.unwrap_or(0) as i32).clamp(0, total);
            sums.pace.change(-(min_s + (max_s - min_s) * left / total));
        }
        ModifierKind::ConsecratedSpeed { move_pct } if move_pct > 0 => {
            sums.pace.change(i32::from(move_pct));
        }
        ModifierKind::UnholyStrength { item, .. } => {
            if let Some(def) = item_def(item) {
                sums.bonus_damage += kept(wearer.illusion, def.value_int("unholy_bonus_damage"));
                now.armor += kept(
                    wearer.illusion,
                    Fixed::from_int(def.value_int("unholy_bonus_armor")),
                );
                if item == bota_proto::ItemId::BERSERKERS_SABATONS {
                    now.phased = true;
                    if !wearer.ranged && now.turn_rate > 0 {
                        now.turn_rate = rules::TOWER_TURN_RATE_BRADS;
                    }
                    let key = if wearer.ranged {
                        "phase_movement_speed_range"
                    } else {
                        "phase_movement_speed"
                    };
                    sums.pace.change(def.value_int(key));
                }
            }
        }
        ModifierKind::Dominated { overlord } => {
            let item = if overlord {
                bota_proto::ItemId::HELM_OF_THE_OVERLORD
            } else {
                bota_proto::ItemId::HELM_OF_THE_DOMINATOR
            };
            if let Some(def) = item_def(item) {
                now.max_hp = now.max_hp.max(Fixed::from_int(def.value_int("health_min")));
                now.move_speed = now
                    .move_speed
                    .max(Fixed::from_int(def.value_int("speed_base")));
                now.damage += def.value_int("creep_bonus_damage");
                now.armor += Fixed::from_int(def.value_int("creep_bonus_armor"));
                now.hp_regen += Fixed::from_ratio(
                    def.value_int("creep_bonus_hp_regen"),
                    rules::TICKS_PER_SECOND as i32,
                );
                now.mana_regen += Fixed::from_ratio(
                    def.value_int("creep_bonus_mp_regen"),
                    rules::TICKS_PER_SECOND as i32,
                );
            }
        }
        ModifierKind::MeteorBurn { slow_pct, .. }
        | ModifierKind::StarforgeFrostfireBurn { slow_pct, .. }
        | ModifierKind::ColdFeet { slow_pct, .. }
            if slow_pct > 0 =>
        {
            sums.pace.change(-i32::from(slow_pct));
        }
        ModifierKind::AstralStepMark { slow_pct, .. } if slow_pct > 0 => {
            sums.pace.change(-i32::from(slow_pct));
        }
        ModifierKind::ViperPoisonAttack {
            stacks,
            slow_milli,
            magic_resist_pct,
            armor_shred,
            ..
        } => {
            let s = i32::from(stacks);
            sums.pace.change(-(slow_milli * s / 1000));
            if magic_resist_pct > 0 {
                let_more_magic_through(now, i32::from(magic_resist_pct) * s);
            }
            if armor_shred > 0 {
                now.armor -= Fixed::from_int(i32::from(armor_shred) * s);
            }
        }
        ModifierKind::ViperNethertoxin { attack_slow, .. } => {
            now.attack_speed -= Fixed::from_int(i32::from(attack_slow));
        }
        ModifierKind::CorrosiveSkinSlow { attack_slow, .. } => {
            now.attack_speed -= Fixed::from_int(i32::from(attack_slow));
        }
        ModifierKind::ViperStrike {
            move_slow_pct,
            attack_slow,
            ..
        } => {
            let left = held.ticks_left.unwrap_or(0);
            let total = held.ticks_total.unwrap_or(1);
            sums.pace.change(-bota_core::viper_strike_slow(
                i32::from(move_slow_pct),
                left,
                total,
            ));
            now.attack_speed -= Fixed::from_int(bota_core::viper_strike_slow(
                i32::from(attack_slow),
                left,
                total,
            ));
        }
        ModifierKind::ShadowDance { bonus_as } => {
            now.hides = true;
            now.true_sight_immune = true;
            now.attack_speed += Fixed::from_int(i32::from(bonus_as));
        }
        ModifierKind::UnstableCurrent if !wearer.broken => {
            sums.pace
                .change(bota_core::unstable_current_move_pct(wearer.hero_level));
        }
        ModifierKind::FreezingField { scepter: true, .. } => {
            sums.pace.change(
                rules::FREEZING_FIELD_SELF_SLOW_VALUE
                    .talented(0, |k| k == "special_bonus_scepter")
                    .int(),
            );
        }
        ModifierKind::BoneGuardSummon { respawn_ticks, .. } if respawn_ticks > 0 => {
            banish_out_of_world(now, true);
        }
        ModifierKind::WraithDelay {
            attack_speed,
            move_speed_pct,
            ..
        } => {
            now.attack_speed += Fixed::from_int(i32::from(attack_speed));
            sums.pace.change(i32::from(move_speed_pct));
            sums.restoration_blocked = true;
            now.phased = true;
            now.unobstructed_movement = true;
        }
        ModifierKind::BladeFury { move_speed, .. } => {
            if move_speed != 0 {
                now.move_speed += Fixed::from_int(i32::from(move_speed));
            }
            if !wearer.illusion {
                add_magic_resist_pct(now, 80, true);
            }
        }
        ModifierKind::Omnislash {
            bonus_damage,
            bonus_as,
            ..
        } => {
            now.invulnerable = true;
            now.phased = true;
            sums.bonus_damage += kept(wearer.illusion, i32::from(bonus_damage));
            now.attack_speed += Fixed::from_int(i32::from(bonus_as));
        }
        ModifierKind::BoneChill {
            stacks, slow_pct, ..
        } if stacks > 0 && slow_pct > 0 => {
            sums.pace
                .change(-(i32::from(stacks) * i32::from(slow_pct)).min(100));
        }
        ModifierKind::IceBlast { .. } => sums.restoration_blocked = true,
        ModifierKind::InfestHost {
            bonus_hp,
            bonus_ms_pct,
            ..
        } => {
            if bonus_hp > 0 {
                now.max_hp += Fixed::from_int(i32::from(bonus_hp));
            }
            if bonus_ms_pct > 0 {
                sums.pace.pct_bp += i32::from(bonus_ms_pct) * 100;
            }
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn fold_stat_mod(
    now: &mut Stats,
    bat: &mut BatPlan,
    sums: &mut Sums,
    held: &Modifier,
    effect: EffectId,
    mut delta: bota_core::StatDelta,
    flags: bota_core::ModFlags,
    wearer: Wearer,
) {
    if effect == EffectId::LIQUID_COURAGE {
        let kept = [
            i32::from(delta.status_resist_pct),
            i32::from(delta.move_speed_pct),
            i32::from(delta.hp_regen_pct),
        ];
        let laying = bota_core::Laying::unbonused(0)
            .with_kept(&kept)
            .with_age(held_elapsed(held), held.ticks_total.unwrap_or_default());
        delta = crate::game::World::effect_stat(effect, &laying).delta;
    }
    if held.inflictor == Some(bota_proto::Inflictor::Item(ItemId::PHASE_BOOTS))
        && flags.has(bota_core::ModFlags::PHASED)
        && !wearer.ranged
        && now.turn_rate > 0
    {
        now.turn_rate = now.turn_rate.max(rules::TOWER_TURN_RATE_BRADS);
    }
    match effect {
        EffectId::PHANTASM_INVULN | EffectId::INFEST => {
            banish_out_of_world(now, true);
            return;
        }
        EffectId::SHADOW_DEMON_DISRUPTION => {
            if flags.has(bota_core::ModFlags::STUNNED) {
                now.disrupted = true;
            } else if wearer.illusion {
                now.damage += i32::from(std::mem::take(&mut delta.damage));
            }
        }
        EffectId::PUGNA_DECREPIFY => {
            let amp = -i32::from(delta.magic_resist_pct);
            sums.ethereal_pct = Some(sums.ethereal_pct.map_or(amp, |had| had.max(amp)));
            delta.magic_resist_pct = 0;
        }
        EffectId::PUGNA_DECREPIFY_ALLY => {
            sums.ethereal_pct = Some(sums.ethereal_pct.unwrap_or(0));
        }
        EffectId::MOONLIGHT_SHADOW => {
            let bonus =
                i32::from(std::mem::take(&mut delta.outgoing_damage_pct)) * rules::NOMINAL_BP / 100;
            now.physical_amp_bp += bonus;
            now.magic_amp_bp += bonus;
            now.pure_amp_bp += bonus;
        }
        EffectId::TIME_DILATION_SELFBUFF => {
            let left = held.ticks_left.unwrap_or(0);
            let total = held.ticks_total.unwrap_or(1).max(1);
            let kept = [
                i32::from(delta.move_speed_pct),
                i32::from(delta.attack_speed),
            ];
            let laying = bota_core::Laying::unbonused(0)
                .with_kept(&kept)
                .with_age(total.saturating_sub(left), total);
            delta = crate::game::World::effect_stat(effect, &laying).delta;
        }
        EffectId::FIREFLY => {
            if let (Some(left), Some(total)) = (held.ticks_left, held.ticks_total) {
                let kept = [i32::from(delta.move_speed_pct)];
                let laying = bota_core::Laying::unbonused(0)
                    .with_kept(&kept)
                    .with_age(total.saturating_sub(left), total.max(1));
                delta = crate::game::World::effect_stat(effect, &laying).delta;
            }
        }
        EffectId::PHASE_SHIFT => {
            // Phase Shift's 6997 tooltip explicitly retains Puck's collision size.
            banish_out_of_world(now, false);
            now.banished_hull = true;
        }
        EffectId::DISSIMILATE_PHASE | EffectId::DOPPELGANGER_PHASE | EffectId::SUPERNOVA_HIDING => {
            banish_out_of_world(now, false);
        }
        EffectId::SLEIGHT_OF_FIST_CASTER => {
            now.invulnerable = true;
            hide_body(now);
        }
        EffectId::TUSK_SNOWBALL_MOVEMENT | EffectId::SNAPFIRE_GOBBLE_UP_UNIT => {
            now.out_of_world = true;
            now.phased = true;
            hide_body(now);
        }
        EffectId::CENTAUR_STAMPEDE => {
            sums.min_pace_floor = sums.min_pace_floor.max(HASTE_RUNE_SPEED);
        }
        EffectId::SNAPFIRE_LIL_SHREDDER_BUFF => {
            bat.override_base = Some(SNAPFIRE_LIL_SHREDDER_V.base_attack_time.first().secs().0);
        }
        EffectId::MOMENT_OF_COURAGE_LIFESTEAL => now.attack_speed += Fixed::from_int(1000),
        other => {
            if let Some(delta) = super::drow_ranger::multishot_move_speed_delta(other) {
                sums.pace.change(delta);
            }
        }
    }
    if matches!(
        effect,
        EffectId::PIERCE_THE_VEIL | EffectId::SPECTRAL_SLUG_ETHEREAL
    ) {
        let clean_flags = bota_core::ModFlags(flags.0 & !bota_core::ModFlags::ETHEREAL.0);
        add_stat_delta(now, sums, delta, clean_flags, wearer);
        now.ethereal = true;
    } else {
        add_stat_delta(now, sums, delta, flags, wearer);
    }
}

fn active_item_present(
    bag: Option<&crate::game::Inventory>,
    holder: Option<bota_proto::SlotId>,
    inflictor: Option<bota_proto::Inflictor>,
) -> bool {
    let Some(bota_proto::Inflictor::Item(item)) = inflictor else {
        return true;
    };
    bag.is_some_and(|bag| {
        bag.slots
            .iter()
            .take(rules::INVENTORY_SLOTS)
            .flatten()
            .any(|stack| {
                stack.id == item
                    && stack.mute == 0
                    && !super::gear::item_muted_for_foreign_owner(holder, stack)
            })
    })
}

fn item_buff_outranked(
    held: &Modifier,
    on_it: Option<&Modifiers>,
    spell_immune: bool,
    modifiers: &crate::game::ModifierTable,
) -> bool {
    let rank = |modifier: &Modifier| {
        let template = crate::game::checked_item_modifier(modifier.kind)?;
        let family = template.buff_family?;
        let ModifierKind::ItemBuff { item, index, .. } = modifier.kind else {
            return None;
        };
        Some((family, (template.priority, modifier.source, item.0, index)))
    };
    let Some(template) = crate::game::checked_item_modifier(held.kind) else {
        return false;
    };
    let ours = rank(held);
    on_it.is_some_and(|on_it| {
        on_it.active().any(|other| {
            !disabled_in(modifiers, other)
                && super::support::item_works(other.kind, spell_immune)
                && (template.superseded_by.contains(&other.kind.effect_id())
                    || crate::game::checked_item_modifier(other.kind)
                        .is_some_and(|ot| ot.supersedes.contains(&held.kind.effect_id()))
                    || ours.zip(rank(other)).is_some_and(
                        |((our_family, ours), (their_family, theirs))| {
                            our_family == their_family && theirs > ours
                        },
                    ))
        })
    })
}

/// What a spell's buff is worth at a level: everything of it but what it
/// does to regeneration, which [`bota_core::regen`] reads.
fn add_buff(
    now: &mut Stats,
    sums: &mut Sums,
    buff: &Buff,
    level: u8,
    wearer: Wearer,
    immunity: bool,
) {
    let of = |stat| buff.get(stat, level);
    sums.pace.change(of(Stat::MovePct));
    now.attack_speed += Fixed::from_int(of(Stat::AttackSpeed));
    let flat_ms = of(Stat::MoveFlat);
    if flat_ms != 0 {
        now.move_speed += sums.pace.flat_delta(flat_ms);
    }
    let restoration_cut = of(Stat::RestorationCutPct).clamp(0, 100);
    if restoration_cut != 0 {
        sums.add_restoration_mod(-(restoration_cut * rules::NOMINAL_BP / 100));
    }
    let restoration_amp = of(Stat::RestorationAmpPct);
    if restoration_amp != 0 {
        sums.add_restoration_mod(restoration_amp * rules::NOMINAL_BP / 100);
    }
    let out_heal = of(Stat::OutgoingHealAmpPct);
    if out_heal != 0 {
        now.outgoing_heal_bp =
            scale_restoration(now.outgoing_heal_bp, out_heal * rules::NOMINAL_BP / 100);
    }
    sums.outgoing_attack_pct += of(Stat::OutgoingAttackPct);
    now.armor += kept(wearer.illusion, Fixed::from_int(of(Stat::Armor)));
    let base_change = kept(
        wearer.illusion,
        wearer.base_armor * i64::from(of(Stat::BaseArmorPct)) / 100,
    );
    now.set_armor_for_damage(now.armor_for_damage() + base_change);
    let raw_resist = if wearer.hero {
        of(Stat::MagicResistPct)
    } else {
        let creep = of(Stat::MagicResistCreepPct);
        if creep != 0 {
            creep
        } else {
            of(Stat::MagicResistPct)
        }
    };
    add_magic_resist_pct(now, kept(wearer.illusion, raw_resist), immunity);
    sums.damage_pct += of(Stat::DamagePct);
    sums.bonus_damage += kept(wearer.illusion, of(Stat::Damage));
    let outgoing = of(Stat::OutgoingPct) * rules::NOMINAL_BP / 100;
    now.physical_amp_bp += outgoing;
    now.magic_amp_bp += outgoing;
    now.pure_amp_bp += outgoing;
    now.lifesteal_pct += of(Stat::LifestealPct);
    now.spell_lifesteal_pct += of(Stat::SpellLifestealPct);
    if of(Stat::MaxHpPct) != 0 {
        now.max_hp = scaled(now.max_hp, 100 + of(Stat::MaxHpPct));
    }
    now.magic_taken_pct += of(Stat::MagicTakenPct);
    now.spell_amp_taken_pct += of(Stat::SpellAmpTakenPct);
    now.damage_return_pct += of(Stat::DamageReturnPct);
    if of(Stat::TrueStrikeTaken) != 0 {
        now.true_strike_taken = true;
    }
    now.attack_proc_hero_magic += of(Stat::AttackProcHeroMagic);
    now.attack_proc_creep_magic += of(Stat::AttackProcCreepMagic);
    sums.incoming_damage_bp += of(Stat::IncomingDamagePct) * 100;
    add_buff_rates_and_range(now, of);
}

fn add_magic_resistance(now: &mut Stats, amount: i32, immunity: bool) {
    let total = if immunity {
        &mut now.immunity_magic_resist_bp
    } else {
        &mut now.magic_resist_bp
    };
    *total = bota_core::resist_both(*total, amount);
}

fn add_buff_rates_and_range(now: &mut Stats, of: impl Fn(Stat) -> i32) {
    let cdr = of(Stat::CooldownPct);
    if cdr != 0 {
        let cut_bp = (cdr * rules::NOMINAL_BP / 100).clamp(-rules::NOMINAL_BP, rules::NOMINAL_BP);
        now.cooldown_rate_bp = cut_rate(now.cooldown_rate_bp, cut_bp);
    }
    let accuracy = u8::try_from(of(Stat::AccuracyPct).clamp(0, 100)).unwrap_or(0);
    now.accuracy = now.accuracy.or(Odds::percent(accuracy));
    let evasion = u8::try_from(of(Stat::EvasionPct).clamp(0, 100)).unwrap_or(0);
    now.evasion = now.evasion.or(Odds::percent(evasion));
    now.cast_range_bonus = now
        .cast_range_bonus
        .saturating_add(of(Stat::CastRangeBonus));
    now.debuff_amp_pct = now.debuff_amp_pct.saturating_add(of(Stat::DebuffAmpPct));
    now.spell_amp_pct = now.spell_amp_pct.saturating_add(of(Stat::SpellAmpPct));
    now.attack_range += Fixed::from_int(of(Stat::AttackRange));
    now.vision += Fixed::from_int(of(Stat::Vision));
}

fn add_stat_delta(
    now: &mut Stats,
    sums: &mut Sums,
    delta: bota_core::StatDelta,
    flags: bota_core::ModFlags,
    wearer: Wearer,
) {
    if delta == bota_core::StatDelta::ZERO {
        apply_presence_flags(now, sums, flags);
        return;
    }
    if delta.move_speed != 0 {
        now.move_speed += sums.pace.flat_delta(i32::from(delta.move_speed));
    }
    if delta.move_speed_pct != 0 {
        sums.pace.change(i32::from(delta.move_speed_pct));
    }
    if delta.move_speed_bp != 0 {
        sums.pace.change_bp(i32::from(delta.move_speed_bp));
    }
    if delta.attack_speed != 0 {
        now.attack_speed += Fixed::from_int(i32::from(delta.attack_speed));
    }
    if delta.damage != 0 {
        sums.bonus_damage += kept(wearer.illusion, i32::from(delta.damage));
    }
    if delta.damage_pct != 0 {
        sums.damage_pct += i32::from(delta.damage_pct);
    }
    if delta.armor_tenths != 0 {
        now.armor += kept(
            wearer.illusion,
            Fixed::from_ratio(i32::from(delta.armor_tenths), 10),
        );
    }
    if delta.total_armor_pct != 0 {
        sums.total_armor_pct += kept(wearer.illusion, i32::from(delta.total_armor_pct));
    }
    if delta.magic_resist_pct > 0 {
        add_magic_resist_pct(
            now,
            kept(wearer.illusion, i32::from(delta.magic_resist_pct)),
            flags.has(bota_core::ModFlags::DEBUFF_IMMUNE),
        );
    } else if delta.magic_resist_pct < 0 {
        let_more_magic_through(now, -i32::from(delta.magic_resist_pct));
    }
    if delta.spell_amp_pct != 0 {
        now.spell_amp_pct = now
            .spell_amp_pct
            .saturating_add(i32::from(delta.spell_amp_pct));
    }
    if delta.evasion_pct > 0 {
        let ev = u8::try_from(delta.evasion_pct.clamp(0, 100)).unwrap_or(0);
        now.evasion = now.evasion.or(Odds::percent(ev));
    } else if delta.evasion_pct < 0 {
        let blind = u8::try_from((-i32::from(delta.evasion_pct)).clamp(0, 100)).unwrap_or(0);
        now.blind = now.blind.or(Odds::percent(blind));
    }
    if delta.attack_range != 0 {
        now.attack_range += Fixed::from_int(i32::from(delta.attack_range));
    }
    if delta.cast_range != 0 {
        now.cast_range_bonus = now
            .cast_range_bonus
            .saturating_add(i32::from(delta.cast_range));
    }
    sums.incoming_damage_bp +=
        i32::from(delta.incoming_damage_pct) * 100 + delta.incoming_damage_bp;
    sums.outgoing_attack_pct += i32::from(delta.outgoing_damage_pct);
    if delta.heal_amp_pct != 0 {
        sums.add_restoration_mod(i32::from(delta.heal_amp_pct) * rules::NOMINAL_BP / 100);
    }
    if delta.outgoing_heal_amp_pct != 0 {
        now.outgoing_heal_bp = scale_restoration(
            now.outgoing_heal_bp,
            i32::from(delta.outgoing_heal_amp_pct) * rules::NOMINAL_BP / 100,
        );
    }
    if delta.hp_regen_amp_pct != 0 {
        sums.hp_regen_amp_pct += i32::from(delta.hp_regen_amp_pct);
    }
    apply_presence_flags(now, sums, flags);
}

fn apply_presence_flags(now: &mut Stats, sums: &mut Sums, flags: bota_core::ModFlags) {
    if flags == bota_core::ModFlags::NONE {
        return;
    }
    now.tree_walking |= flags.has(bota_core::ModFlags::TREE_WALKING);
    now.phased |= flags.has(bota_core::ModFlags::PHASED);
    sums.zero_vision |= flags.has(bota_core::ModFlags::ZERO_VISION);
    now.invulnerable |= flags.has(bota_core::ModFlags::INVULNERABLE);
    if flags.has(bota_core::ModFlags::ETHEREAL) {
        sums.ethereal_pct = Some(sums.ethereal_pct.map_or(40, |had| had.max(40)));
    }
    now.hides |= flags.has(bota_core::ModFlags::INVISIBLE);
    now.true_sight_immune |= flags.has(bota_core::ModFlags::TRUE_SIGHT_IMMUNE);
    if flags.has(bota_core::ModFlags::TRUE_STRIKE) {
        now.accuracy = now.accuracy.or(Odds::percent(100));
    }
    now.flies |= flags.has(bota_core::ModFlags::FLIES);
    now.flying_vision |= flags.has(bota_core::ModFlags::FLYING_VISION);
    if flags.has(bota_core::ModFlags::FREE_PATHING) {
        now.unobstructed_movement = true;
        now.tree_walking = true;
        now.phased = true;
    }
    if flags.has(bota_core::ModFlags::OUT_OF_WORLD) {
        now.out_of_world = true;
        now.invulnerable = true;
        if !flags.has(bota_core::ModFlags::VISIBLE_OUT_OF_WORLD) {
            hide_body(now);
        }
        now.phased = true;
    }
    if flags.has(bota_core::ModFlags::DISABLE_HEALING) {
        sums.restoration_blocked = true;
    }
}

/// Folds everything applied to a unit into a freshly raised stat block.
///
/// Every family is summed as a delta first and written once, so several
/// sources never compound. Resistances are added in their own units and
/// scales as deltas of the nominal.
fn fold_applied(now: &mut Stats, applied: &AppliedModifiers) -> i32 {
    let nominal = rules::NOMINAL_BP;
    let mut sums = [0i32; 10];
    for held in applied.iter() {
        let spec = held.spec;
        let deltas = [
            spec.magic_resist,
            spec.status_resist,
            spec.physical_damage - nominal,
            spec.magic_damage - nominal,
            spec.pure_damage - nominal,
            spec.cooldown_rate - nominal,
            spec.mana_cost_rate - nominal,
            spec.move_speed - nominal,
            spec.max_hp - nominal,
            spec.max_mana - nominal,
        ];
        for (sum, delta) in sums.iter_mut().zip(deltas) {
            *sum = sum.saturating_add(delta);
        }
    }
    let [
        magic_resist,
        status_resist,
        physical,
        magical,
        pure,
        cooldown,
        mana_cost,
        move_speed,
        max_hp,
        max_mana,
    ] = sums;
    let add = |value: i32, delta: i32, least: i32, most: i32| {
        value.saturating_add(delta).clamp(least, most)
    };
    let most = MAX_COMBINED_MODIFIER_SCALE;
    // Held to its bounds once intelligence is in (`from_attributes`): what
    // is applied adds to the base resistance the attribute adds to.
    now.magic_resist_bp = now.magic_resist_bp.saturating_add(magic_resist);
    now.status_resist_bp = add(now.status_resist_bp, status_resist, -nominal, nominal - 1);
    now.physical_amp_bp = add(now.physical_amp_bp, physical, 0, most);
    now.magic_amp_bp = add(now.magic_amp_bp, magical, 0, most);
    now.pure_amp_bp = add(now.pure_amp_bp, pure, 0, most);
    now.cooldown_rate_bp = add(now.cooldown_rate_bp, cooldown, 1, most);
    now.mana_cost_rate_bp = add(now.mana_cost_rate_bp, mana_cost, 1, most);
    let attack_speed = applied
        .iter()
        .fold(0i32, |sum, held| sum.saturating_add(held.spec.attack_speed));
    now.attack_speed += Fixed::from_int(attack_speed);
    let pace_scale = combined_scale(move_speed);
    now.move_speed = scaled_bp(now.move_speed, pace_scale);
    now.max_hp = scaled_bp(now.max_hp, combined_scale(max_hp));
    now.max_mana = scaled_bp(now.max_mana, combined_scale(max_mana));
    pace_scale
}

/// What several additive scale deltas come to, kept inside the bounds one
/// source may carry.
fn combined_scale(total_delta: i32) -> i32 {
    rules::NOMINAL_BP
        .saturating_add(total_delta)
        .clamp(ModifierSpec::MIN_SCALE, ModifierSpec::MAX_SCALE)
}

/// Folds a restoration amplification (`mod_bp > 0`) or reduction (`mod_bp < 0`)
/// multiplicatively onto `factor_bp` in fixed-point basis points, clamped `>= 0`.
pub(super) fn scale_restoration(factor_bp: i32, mod_bp: i32) -> i32 {
    let mult = i64::from(rules::NOMINAL_BP)
        .saturating_add(i64::from(mod_bp))
        .max(0);
    (i64::from(factor_bp) * mult / i64::from(rules::NOMINAL_BP)).clamp(0, i64::from(i32::MAX))
        as i32
}

/// A value at a basis-point scale, where [`rules::NOMINAL_BP`] leaves it as
/// it is.
pub(super) fn scaled_bp(value: Fixed, bp: i32) -> Fixed {
    let raw = i64::from(value.raw) * i64::from(bp) / i64::from(rules::NOMINAL_BP);
    Fixed {
        raw: raw.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
    }
}

fn attribute_scales(book: Option<&AbilityBook>, broken: bool, illusion: bool) -> (i32, i32) {
    if !broken
        && !illusion
        && book.is_some_and(|book| {
            book.slots
                .iter()
                .any(|s| s.id == bota_proto::AbilityId::INTRINSIC_EDGE && s.level > 0)
        })
    {
        let data = &VOID_SPIRIT_INTRINSIC_EDGE_V;
        (
            100 + data.secondary_stat_bonus_pct.first().int(),
            100 + data.damage_stat_bonus_pct.first().int(),
        )
    } else {
        (100, 100)
    }
}

fn sat_fixed_int(value: i32) -> Fixed {
    let raw = (i64::from(value) << Fixed::FRAC_BITS).clamp(i64::from(i32::MIN), i64::from(i32::MAX))
        as i32;
    Fixed { raw }
}

fn sat_fixed_add(a: Fixed, b: Fixed) -> Fixed {
    Fixed {
        raw: a.raw.saturating_add(b.raw),
    }
}

fn sat_fixed_mul_int(value: Fixed, factor: i32) -> Fixed {
    let raw = i64::from(value.raw)
        .saturating_mul(i64::from(factor))
        .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
    Fixed { raw }
}

fn sat_fixed_ratio(num: i64, den: i64) -> Fixed {
    let raw = (num.saturating_mul(i64::from(Fixed::ONE.raw)) / den)
        .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
    Fixed { raw }
}

fn sat_scale_attributes(attr: Attributes, factor: i32) -> Attributes {
    Attributes {
        strength: sat_fixed_mul_int(attr.strength, factor),
        agility: sat_fixed_mul_int(attr.agility, factor),
        intelligence: sat_fixed_mul_int(attr.intelligence, factor),
    }
}

fn sat_add_attributes(a: Attributes, b: Attributes) -> Attributes {
    Attributes {
        strength: sat_fixed_add(a.strength, b.strength),
        agility: sat_fixed_add(a.agility, b.agility),
        intelligence: sat_fixed_add(a.intelligence, b.intelligence),
    }
}

/// What the three attributes are worth, added to whatever already stands.
///
/// Read after everything that adds attributes and before anything that reads
/// what they pay for.
fn from_attributes(now: &mut Stats, secondary_pct: i32, damage_pct: i32) {
    let has = now.attributes;
    now.max_hp = sat_fixed_add(
        now.max_hp,
        sat_fixed_int(bota_core::strength_health(has.strength)),
    );
    now.max_mana = sat_fixed_add(
        now.max_mana,
        sat_fixed_int(bota_core::intelligence_mana(has.intelligence)),
    );
    // Into the base resistance, which what multiplies resistance reads; the
    // base with what is applied to it is held between none and all.
    now.magic_resist_bp = now
        .magic_resist_bp
        .saturating_add(intelligence_magic_resist_bp(has))
        .clamp(0, rules::NOMINAL_BP);
    now.set_armor_for_damage(
        now.armor_for_damage() + i64::from(has.agility.raw) * (Stats::ARMOR_SUBUNITS / 6),
    );
    now.attack_speed = sat_fixed_add(
        now.attack_speed,
        scaled(agility_attack_speed(has), secondary_pct),
    );
    now.damage = now
        .damage
        .saturating_add(scaled_primary_damage(has, now.primary, damage_pct));
}

fn combine_growth(g: &Growth, per: &Growth, levels: i32, steps: i32) -> Growth {
    let mix = |a: i32, b: i32| {
        a.saturating_mul(levels)
            .saturating_add(b.saturating_mul(steps))
    };
    Growth {
        attributes: sat_add_attributes(
            sat_scale_attributes(g.attributes, levels),
            sat_scale_attributes(per.attributes, steps),
        ),
        hp: mix(g.hp, per.hp),
        mana: mix(g.mana, per.mana),
        damage: mix(g.damage, per.damage),
        armor_halves: mix(g.armor_halves, per.armor_halves),
        attack_speed: mix(g.attack_speed, per.attack_speed),
        gold_halves: mix(g.gold_halves, per.gold_halves),
        gold_alternates: g.gold_alternates || per.gold_alternates,
        xp: mix(g.xp, per.xp),
        move_speed: mix(g.move_speed, per.move_speed),
        team_gold: mix(g.team_gold, per.team_gold),
    }
}

/// The plain form of a kind raised by `levels` levels and `steps` upgrades,
/// seeing by night or by day.
fn raised(kind: &UnitDef, levels: i32, steps: i32, night: bool) -> Stats {
    let up = combine_growth(&kind.per_level, &kind.per_upgrade, levels, steps);
    let armor = sat_fixed_ratio(
        i64::from(kind.armor)
            .saturating_mul(2)
            .saturating_add(i64::from(up.armor_halves)),
        2,
    );
    Stats {
        attributes: sat_add_attributes(kind.attributes, up.attributes),
        primary: kind.primary,
        max_hp: sat_fixed_int(kind.max_hp.saturating_add(up.hp)),
        max_mana: sat_fixed_int(kind.max_mana.saturating_add(up.mana)),
        damage: kind.damage.saturating_add(up.damage),
        damage_spread: kind.damage_spread,
        attack_range: Fixed::from_int(kind.attack_range),
        acquisition: Fixed::from_int(kind.acquisition),
        attack_time: kind.attack_time,
        attack_speed: sat_fixed_int(kind.attack_speed.saturating_add(up.attack_speed)),
        attack_point: kind.attack_point,
        attack_backswing: kind.attack_backswing,
        projectile_speed: kind.projectile_speed.map(Fixed::from_int),
        armor,
        base_armor: armor,
        min_armor: kind.min_armor.map(Fixed::from_int),
        magic_resist_bp: kind.magic_resist_pct * 100,
        move_speed: sat_fixed_int(kind.move_speed.saturating_add(up.move_speed)),
        turn_rate: if bota_core::unit_facing_policy(kind.kind, kind.facing_class)
            .is_some_and(|class| !class.turns_to_target)
        {
            0
        } else {
            kind.turn_rate
        },
        vision: Fixed::from_int(if night {
            kind.night_vision
        } else {
            kind.day_vision
        }),
        true_sight: Fixed::from_int(kind.true_sight),
        hides: kind.hides,
        pit_blind: kind.pit_blind,
        neutral_ward_target: kind.neutral_ward_target,
        flies: kind.flies,
        flying_vision: kind.flies,
        tree_walking: kind.tree_walking,
        forced_move_immune: kind.forced_move_immune,
        invulnerable: kind.invulnerable,
        spell_immune: kind.spell_immune,
        hit_count: kind.hit_count,
        ..BASE_STATS
    }
}

const BASE_STATS: Stats = Stats {
    attributes: Attributes::all(0),
    primary: None,
    max_hp: Fixed::ZERO,
    max_mana: Fixed::ZERO,
    hp_regen: Fixed::ZERO,
    hp_regen_redirect: Fixed::ZERO,
    mana_regen: Fixed::ZERO,
    damage: 0,
    damage_spread: 0,
    base_attack_damage: 0,
    base_attack_spread: 0,
    damage_to_creeps: 0,
    attack_range: Fixed::ZERO,
    chilling_touch_range: Fixed::ZERO,
    acquisition: Fixed::ZERO,
    attack_time: 0,
    attack_speed: Fixed::ZERO,
    attack_point: 0,
    attack_backswing: 0,
    projectile_speed: None,
    armor: Fixed::ZERO,
    armor_subunits: 0,
    base_armor: Fixed::ZERO,
    min_armor: None,
    glacier_high_ground: false,
    magic_resist_bp: 0,
    immunity_magic_resist_bp: 0,
    status_resist_bp: 0,
    debuff_amp_pct: 0,
    physical_amp_bp: rules::NOMINAL_BP,
    magic_amp_bp: rules::NOMINAL_BP,
    pure_amp_bp: rules::NOMINAL_BP,
    illusion_spell_amp_bp: None,
    cooldown_rate_bp: rules::NOMINAL_BP,
    mana_cost_rate_bp: rules::NOMINAL_BP,
    mana_loss_rate_bp: rules::NOMINAL_BP,
    evasion: Odds::NEVER,
    blind: Odds::NEVER,
    lifesteal_pct: 0,
    attack_heal: 0,
    roll_count: 1,
    spell_lifesteal_pct: 0,
    spell_amp_pct: 0,
    spell_amp_bonus_bp: 0,
    spell_amp_debuff_bp: 0,
    cast_speed_pct: 0,
    cast_time_reduction_pct: 0,
    magic_taken_pct: 0,
    spell_amp_taken_pct: 0,
    damage_return_pct: 0,
    true_strike_taken: false,
    attack_proc_hero_magic: 0,
    attack_proc_creep_magic: 0,
    temp_mana: 0,
    shift_hp_bonus: 0,
    astral_mana_delta: 0,
    damage_taken_bp: rules::NOMINAL_BP,
    restoration_bp: rules::NOMINAL_BP,
    outgoing_heal_bp: rules::NOMINAL_BP,
    outgoing_ally_heal_amp_bp: 0,
    incoming_heal_bp: rules::NOMINAL_BP,
    heal_restoration_bp: None,
    counts_as_melee: true,
    restoration_redirect_bp: 0,
    illusion_attack_taken_bp: rules::NOMINAL_BP,
    slow_resist_bp: 0,
    accuracy: Odds::NEVER,
    move_speed: Fixed::ZERO,
    hasted: false,
    turn_rate: 0,
    vision: Fixed::ZERO,
    true_sight: Fixed::ZERO,
    hides: false,
    hidden_body: false,
    true_sight_immune: false,
    pit_blind: false,
    neutral_ward_target: false,
    flies: false,
    flying_vision: false,
    unobstructed_movement: false,
    tree_walking: false,
    forced_move_immune: false,
    phased: false,
    out_of_world: false,
    banished_hull: false,
    disrupted: false,
    cyclone: false,
    invulnerable: false,
    song_sleep_only: false,
    target_reveal: crate::game::Visibility::NONE,
    target_detected: crate::game::Visibility::NONE,
    spell_immune: false,
    aoe_bonus: 0,
    aoe_bonus_fraction: Fixed::ZERO,
    aoe_pct: 0,
    bonus_gpm: 0,
    bonus_potency_pct: 0,
    attack_magic_damage: 0,
    enemy_knockback_resist_bp: 0,
    all_knockback_resist_bp: 0,
    cast_range_bonus: 0,
    damage_block: None,
    damage_blocks: [None; bota_core::MAX_DAMAGE_BLOCKS],
    ethereal: false,
    hit_count: None,
    glyph: false,
    vision_grant: None,
};

/// What a pool holds once its maximum has moved.
///
/// The filled fraction is kept, worked out wide in raw units: a pool times a
/// pool is past what a [`Fixed`] holds. The result stays within
/// `Fixed::EPSILON..=now` when anything was held, and within `0..=now`
/// otherwise.
fn follow(held: Fixed, was: Fixed, now: Fixed) -> Fixed {
    if now <= Fixed::ZERO {
        return Fixed::ZERO;
    }
    if held <= Fixed::ZERO || was <= Fixed::ZERO {
        return held.clamp(Fixed::ZERO, now);
    }
    let kept = i64::from(held.raw) * i64::from(now.raw) / i64::from(was.raw);
    Fixed {
        raw: kept.clamp(i64::from(Fixed::EPSILON.raw), i64::from(now.raw)) as i32,
    }
}

/// Lets `pct` percent more of magic damage through a unit's resistance, down to the least
/// resistance there is.
fn let_more_magic_through(now: &mut Stats, pct: i32) {
    add_magic_resist_pct(now, -pct, false);
}

/// Movement speed as Dota works it out: the flat pace (the unit's own, its
/// boots and what else adds whole units) times one plus every percent change
/// summed, held within [`rules::MIN_MOVE_SPEED`] and
/// [`rules::MAX_MOVE_SPEED`], both at the pace scale applied to the unit
/// (nominal unless its world's paces are scaled); a unit whose pace is
/// `unbounded` (Dota's courier) keeps only the lower limit. A unit with no
/// pace of its own (a building, a ward) stays still.
fn paced(
    flat: Fixed,
    pace: &Pace,
    scale_bp: i32,
    unbounded: bool,
    slow_resist_bp: i32,
    max_move_speed: i32,
) -> Fixed {
    if flat <= Fixed::ZERO {
        return flat;
    }
    let limit = |speed: i32| scaled_bp(Fixed::from_int(speed), scale_bp);
    let minimum = scaled_bp(
        limit(rules::MIN_MOVE_SPEED),
        rules::NOMINAL_BP + slow_resist_bp,
    );
    let multiplier_bp = rules::NOMINAL_BP + pace.pct_bp;
    let speed = if pace.fractional_pct == Fixed::ZERO {
        scaled_bp(flat, multiplier_bp.max(0))
    } else {
        // Keep the fractional percentage through multiplication. An odd number
        // of duration ticks still has a midpoint at exactly half the duration.
        let one = i64::from(Fixed::ONE.raw);
        let multiplier =
            (i64::from(multiplier_bp) * one + i64::from(pace.fractional_pct.raw) * 100).max(0);
        let raw = i128::from(flat.raw) * i128::from(multiplier)
            / i128::from(i64::from(rules::NOMINAL_BP) * one);
        Fixed {
            raw: raw.min(i128::from(i32::MAX)) as i32,
        }
    };
    let pace = speed.max(minimum);
    if unbounded {
        pace
    } else {
        pace.min(limit(max_move_speed))
    }
}

/// A speed taken to a percent of itself, worked out in `i64` and clamped
/// to what a [`Fixed`] holds.
fn scaled(speed: Fixed, pct: i32) -> Fixed {
    let raw = i64::from(speed.raw) * i64::from(pct) / 100;
    Fixed {
        raw: raw.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
    }
}

// Order affects fixed-point rounding. Keep the original sorted fold in every lane.
#[derive(Clone, Copy)]
struct ResistanceSources {
    values: [i16; rules::MAX_EFFECTS_PER_UNIT],
    count: usize,
}

impl ResistanceSources {
    const fn new() -> Self {
        Self {
            values: [0; rules::MAX_EFFECTS_PER_UNIT],
            count: 0,
        }
    }

    fn add(&mut self, basis_points: i32) {
        if basis_points != 0 {
            self.values[self.count] =
                basis_points.clamp(-rules::NOMINAL_BP, rules::NOMINAL_BP) as i16;
            self.count += 1;
        }
    }

    fn keep(mut self) -> i32 {
        let values = &mut self.values[..self.count];
        values.sort_unstable();
        let scale = 1u128 << 64;
        let keep = values.iter().fold(scale, |keep, &basis_points| {
            keep * u128::from((rules::NOMINAL_BP - i32::from(basis_points)).max(0) as u32)
                / rules::NOMINAL_BP as u128
        });
        ((keep * rules::NOMINAL_BP as u128 + scale / 2) / scale) as i32
    }
}

fn resistance_values(held: &Modifier, modifiers: &crate::game::ModifierTable) -> [i32; 3] {
    let mut values = match held.kind {
        ModifierKind::Spell { .. }
        | ModifierKind::ItemBuff { .. }
        | ModifierKind::StatBuff { .. } => {
            let stats = [
                Stat::SlowResistPct,
                Stat::StatusResistPct,
                Stat::IllusionAttackReductionPct,
            ];
            modifiers.stat_buff(held).map_or([0; 3], |(buff, level)| {
                stats.map(|stat| buff.get(stat, level) * 100)
            })
        }
        ModifierKind::Journey { ability, .. } => [
            bota_core::migration_of(ability).map_or(0, |policy| policy.slow_resist_pct * 100),
            0,
            0,
        ],
        ModifierKind::StatMod { effect, delta, .. } => {
            let slow = match effect {
                EffectId::LARGO_DOUBLE_TIME_SLOWRES => LARGO_SONG_DOUBLE_TIME_V
                    .slow_resistance
                    .at(modifiers.cached_radius(held).unwrap_or(0).clamp(0, 2) as usize)
                    .int(),
                EffectId::WARLOCK_GOLEM_IMMOLATION => {
                    WARLOCK_RAIN_OF_CHAOS_V.bonus_slow_resistance.at(0).int()
                }
                _ => 0,
            };
            [slow * 100, i32::from(delta.status_resist_pct) * 100, 0]
        }
        ModifierKind::Stacks {
            effect,
            stacks,
            per_stack,
            ..
        } => {
            let slow_bp = if effect == EffectId::OVERPOWER {
                crate::game::World::effect_stat(
                    effect,
                    &bota_core::Laying::unbonused(0).with_stacks(stacks),
                )
                .slow_resist_bp
            } else {
                0
            };
            let delta = per_stack.scaled(stacks);
            [slow_bp, i32::from(delta.status_resist_pct) * 100, 0]
        }
        _ => [0; 3],
    };
    values[0] += i32::from(modifiers.extra(held).slow_resist_bp);
    values
}

fn tailwind_speed_cap(has_tailwind: bool, book: Option<&AbilityBook>) -> i32 {
    if !has_tailwind {
        return rules::MAX_MOVE_SPEED;
    }
    WINDRUNNER_TAILWIND_V
        .max_movespeed
        .value
        .talented(0, |key| book.is_some_and(|b| b.has_talent_key(key)))
        .int()
}

fn super_bloom_value(value: &bota_core::Lv) -> i32 {
    value
        .value
        .talented(0, |bonus| bonus == "special_bonus_scepter")
        .int()
}

fn napalm_turn_slow(held: &Modifier, abilities: &Table<AbilityBook>) -> i32 {
    let level = held
        .source
        .and_then(|unit| abilities.get(unit))
        .and_then(|book| {
            book.slots
                .iter()
                .find(|slot| slot.id == bota_proto::AbilityId::STICKY_NAPALM)
        })
        .map_or(0, |slot| usize::from(slot.level.saturating_sub(1)));
    BATRIDER_STICKY_NAPALM_V
        .turn_rate_pct
        .value
        .talented(level, |_| false)
        .int()
}

fn apply_armaments_floor(now: &mut Stats, floor: i32, dealt_bp: i32) {
    if dealt_bp > 0 {
        let minimum = (i64::from(floor) * i64::from(rules::NOMINAL_BP) + i64::from(dealt_bp) - 1)
            / i64::from(dealt_bp);
        let previous_max = now.damage.saturating_add(now.damage_spread);
        now.damage = now.damage.max(minimum as i32);
        now.damage_spread = previous_max.saturating_sub(now.damage).max(0);
    }
}

fn apply_shrink_ray_to_pool(now: &mut Stats, working: &WorkingModifiers<'_>) {
    let stacks: i32 = working
        .effect(EffectId::TINKER_SHRINK_RAY)
        .filter_map(|held| match held.kind {
            ModifierKind::Stacks { stacks, .. } => Some(i32::from(stacks)),
            _ => None,
        })
        .sum();
    if stacks > 0 {
        let per_stack = TINKER_LASER_V
            .scepter_reduction_pct
            .value
            .talented(0, |key| key == "special_bonus_scepter")
            .int();
        now.max_hp = scaled(now.max_hp, 100 - (stacks * per_stack).clamp(0, 99)).max(Fixed::ONE);
    }
}

fn apply_warp_flare_range_cut(now: &mut Stats) {
    let red = TINKER_WARP_GRENADE_V
        .range_reduction
        .first()
        .int()
        .clamp(0, 100);
    now.attack_range = Fixed {
        raw: (i64::from(now.attack_range.raw) * i64::from(100 - red) / 100) as i32,
    };
}

fn mad_mana_regen(wearer: &Wearer, book: Option<&AbilityBook>, max_mana: Fixed) -> Fixed {
    if wearer.broken
        || wearer.illusion
        || !book.is_some_and(|book| {
            book.slots.iter().any(|slot| {
                slot.id == bota_proto::AbilityId::MUTUALLY_ASSURED_DESTRUCTION && slot.level > 0
            })
        })
    {
        return Fixed::ZERO;
    }
    let pct_milli = eval_hero_level_milli(
        TECHIES_MUTUALLY_ASSURED_DESTRUCTION_V
            .bonus_mana_as_mana_regen
            .value,
        wearer.hero_level,
        None,
        false,
    );
    Fixed {
        raw: (i64::from(max_mana.raw) * i64::from(pct_milli)
            / (100_000 * i64::from(rules::TICKS_PER_SECOND)))
        .max(0) as i32,
    }
}
