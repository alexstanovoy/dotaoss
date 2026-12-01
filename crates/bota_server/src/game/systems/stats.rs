//! Working out what each entity fights by, from scratch, every tick.

use bota_core::heroes::alchemist::data::{
    ALCHEMIST_CHEMICAL_RAGE_V, ALCHEMIST_CORROSIVE_WEAPONRY_V, ALCHEMIST_GOBLINS_GREED_V,
};
use bota_core::heroes::antimage::data::ANTIMAGE_COUNTERSPELL_V as CS_V;
use bota_core::heroes::batrider::data::BATRIDER_STICKY_NAPALM_V;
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
use bota_core::heroes::ursa::data::{URSA_MAUL_V, URSA_OVERPOWER_V};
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
    intelligence_magic_resist_bp, item_def, regen, rules, scaled_primary_damage, soul_damage,
    spell_buff, stat_talent,
};
use bota_proto::{AbilityId, Attributes, EffectId, Fixed, ModifierSpec, TalentSlot};

use crate::game::{
    AbilityBook, AppliedModifiers, Def, Entity, EntityAllocator, Health, Illusion, Inventory,
    Level, MAX_COMBINED_MODIFIER_SCALE, Mana, Modifier, Modifiers, StatBonus, Stats, Table,
    Upgrades, disabled_in, has_debuff_immunity, modifier_suppressed_by_immunity,
};

use super::ancient_apparition::{chilling_touch_autocast_ready, chilling_touch_bonus_range};
use super::grenade::grenade_of;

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
    pub modifiers: &'a Table<Modifiers>,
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
    pub transform: &'a Table<crate::game::Transform>,
    pub ground: &'a crate::game::Ground,
    pub water_streams: &'static [&'static [bota_core::StreamNode]],
    /// Whether it is night, which every unit sees by.
    pub night: bool,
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
        let mut bat = self.override_base.unwrap_or_else(|| {
            self.item_factor.map_or(self.base, |factor| {
                ((u64::from(self.base) * u64::from(factor)) / 100).max(1) as u32
            })
        });
        for _ in 0..self.lycan_cuts {
            bat = bat * 75 / 100;
        }
        if let Some(cut) = self.hunger_cut {
            bat = bat.saturating_sub(cut).max(100);
        }
        self.upper_bound.map_or(bat, |cap| bat.min(cap))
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
    horsepower_cap: bool,
    scarab_multiplier: Option<i32>,
    pixie_hp_amp_pct: i32,
    pixie_mp_amp_pct: i32,
    regen: Regen,
}

impl Default for Intermediate {
    fn default() -> Self {
        Self {
            slow_keep: 0,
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
            horsepower_cap: false,
            scarab_multiplier: None,
            pixie_hp_amp_pct: 0,
            pixie_mp_amp_pct: 0,
            regen: Regen {
                hp: Fixed::ZERO,
                mana: Fixed::ZERO,
            },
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
        self.fold_slow_resistance();
        self.apply_solid_core();
        self.fold_status_resistance();
        self.apply_inventory_and_moon_shard();
        self.apply_talents();
        self.apply_modifier_attributes();
        self.apply_attribute_overrides();
        self.apply_dumb_luck();
        self.apply_attributes_and_turn_rate();
        self.apply_base_defenses();
        self.set_wearer();
        self.apply_insurmountable();
        self.apply_modifier_combat_stats();
    }

    fn apply_passives(&mut self) {
        self.apply_viper_and_range_debuffs();
        self.apply_vampiric_spirit();
        self.apply_counterspell();
        self.apply_bodyguard_and_debilitation();
        self.apply_aggrandize();
        self.apply_berserkers_blood();
        self.apply_evasion_and_spell_radius();
        self.apply_dragon_blood();
        self.apply_golem_neutrals_and_summons();
        self.apply_hunter_in_the_night();
        self.apply_glacier_and_fiery_soul();
        self.apply_death_pact();
        self.apply_clockwerk_stats();
        self.apply_psi_blades();
        self.apply_refraction();
        self.apply_melee_and_trance();
        self.apply_equilibrium();
        self.apply_armor_passives();
        self.apply_tree_grab_and_item_debuffs();
        self.settle_restoration_amplification();
        self.settle_reveals();
        self.apply_ghoul_frenzy();
        self.apply_feast_and_grasp();
        self.apply_movement_innates();
        self.apply_corrosive_weaponry();
    }

    fn settle_combat(&mut self) {
        self.settle_movement_speed();
        self.apply_haste_and_surge();
        self.apply_shukuchi_and_form_speed();
        self.apply_momentum();
        self.apply_empower();
        self.apply_thread_and_fissure_damage();
        self.apply_maul();
        self.apply_chemical_rage();
        self.apply_creature_of_the_night();
        self.apply_item_cast_rates();
        self.apply_max_mana_passives();
        self.apply_mana_movement();
        self.apply_arctic_burn_and_arcane_rune();
        self.apply_illusion_shares();
        self.apply_oblivion_savant();
    }

    fn settle_pools(&mut self) {
        self.start_regeneration();
        self.apply_health_and_scarab_regeneration();
        self.apply_regeneration_deltas();
        self.apply_mana_and_berserker_regeneration();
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
            in_dragon_form,
            in_troll_melee,
        );
        let holder_slot = cx.owner.get(entity).copied();
        let (carried, items) = inventory_stats(cx, entity, kind, &now, illusion, holder_slot);
        let debuff_immune = modifiers.is_some_and(has_debuff_immunity);
        now.spell_immune |= debuff_immune;
        let spell_immune = now.spell_immune;
        let broken =
            modifiers.is_some_and(|row| crate::game::break_with_immunity(row, spell_immune));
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
        let book = cx.abilities.get(entity);
        Self {
            cx,
            now,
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
            ranks: AbilityRanks::new(book),
            sums: Sums::of(modifiers),
            intermediate: Intermediate::default(),
        }
    }

    fn fold_slow_resistance(&mut self) {
        let working = || self.working.iter();
        let carried = self.carried;
        let carried_slow_keep =
            rules::NOMINAL_BP - carried.as_ref().map_or(0, |carried| carried.slow_resist_bp);
        let item_slow_keep = working()
            .filter_map(|held| {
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
                Some(rules::NOMINAL_BP - pct * rules::NOMINAL_BP / 100)
            })
            .fold(rules::NOMINAL_BP, |acc, keep| {
                acc * keep / rules::NOMINAL_BP
            });
        let slow_keep = self.working.slow_keep * carried_slow_keep / rules::NOMINAL_BP
            * item_slow_keep
            / rules::NOMINAL_BP;
        self.intermediate.slow_keep = slow_keep;
    }

    fn apply_solid_core(&mut self) {
        let mut slow_keep = self.intermediate.slow_keep;
        let now = &mut self.now;
        let levels = self.levels;
        let illusion = self.illusion;
        let broken = self.broken;
        // Magnus's Solid Core innate: 24% + 1% per hero level slow resistance and 50% knockback
        // resistance (respects Break).
        if !broken && !illusion && self.ranks.learned(AbilityId::SOLID_CORE).is_some() {
            let sc = &MAGNATAUR_SOLID_CORE_V;
            let base = sc.slow_resistance.first().int();
            let pct = (base + levels + 1).clamp(0, 99);
            let keep = rules::NOMINAL_BP - pct * rules::NOMINAL_BP / 100;
            slow_keep = slow_keep * keep / rules::NOMINAL_BP;
            let kb_bp = (sc.knockback_reduction.first().int().clamp(0, 100) * rules::NOMINAL_BP
                / 100)
                .clamp(0, rules::NOMINAL_BP);
            now.knockback_resist_bp = bota_core::resist_both(now.knockback_resist_bp, kb_bp);
        }
        self.intermediate.slow_keep = slow_keep;
    }

    fn fold_status_resistance(&mut self) {
        let working = || self.working.iter();
        let now = &mut self.now;
        let carried = self.carried;
        let sums = &mut self.sums;
        let slow_keep = self.intermediate.slow_keep;
        now.slow_resist_bp = rules::NOMINAL_BP - slow_keep;
        let carried_status_keep = rules::NOMINAL_BP
            - carried
                .as_ref()
                .map_or(0, |carried| carried.status_resist_bp);
        let aeon_status_keep = if working().any(|h| h.kind == ModifierKind::ComboBreaker) {
            let pct = item_def(bota_proto::ItemId::AEON_DISK)
                .map_or(75, |d| d.value_int("status_resistance"))
                .clamp(0, 99);
            rules::NOMINAL_BP - pct * rules::NOMINAL_BP / 100
        } else {
            rules::NOMINAL_BP
        };
        now.status_resist_bp = rules::NOMINAL_BP
            - (rules::NOMINAL_BP - now.status_resist_bp) * self.working.status_keep
                / rules::NOMINAL_BP
                * carried_status_keep
                / rules::NOMINAL_BP
                * aeon_status_keep
                / rules::NOMINAL_BP;
        now.illusion_attack_taken_bp = self.working.illusion_damage_keep;
        sums.pace.slow_keep_bp = slow_keep;
    }

    fn apply_inventory_and_moon_shard(&mut self) {
        let moon_shard = self.seat_upgrades().moon_shard;
        let night = self.cx.night;
        let now = &mut self.now;
        let kind = self.kind;
        let illusion = self.illusion;
        let carried = self.carried;
        let sums = &mut self.sums;
        if let Some(carried) = carried {
            add_carried(
                now,
                &mut self.bat,
                sums,
                &carried,
                illusion,
                night,
                kind.kind == bota_proto::UnitKind::Hero,
            );
        }
        if !illusion && moon_shard {
            now.attack_speed += Fixed::from_int(bota_core::MOON_SHARD_CONSUMED_AS);
            if night {
                now.vision += Fixed::from_int(bota_core::MOON_SHARD_CONSUMED_NIGHT_VISION);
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
        let working = || self.working.iter();
        let held = |of: fn(u32) -> ModifierKind| self.modifiers.map_or(0, |mods| mods.count_of(of));
        let night = self.cx.night;
        let now = &mut self.now;
        let kind = self.kind;
        let levels = self.levels;
        let broken = self.broken;
        let book = self.book;
        let sums = &mut self.sums;
        // A Break leaves the flesh heap whole, and the souls held work on:
        // it only stops new souls from being gathered (Liquipedia, Break).
        add_heap(now, held(ModifierKind::flesh_heap), book);
        for m in working() {
            if let Some(crate::game::ModifierRuntime::AttributeShift(points)) = m.runtime {
                now.attributes.strength -= points;
                now.attributes.agility += points;
            }
            match m.kind {
                ModifierKind::SwiftBlink { bonus_agi, .. } => {
                    now.attributes.agility += Fixed::from_int(bonus_agi);
                }
                ModifierKind::UnholyStrength {
                    item, ramp_ticks, ..
                } => {
                    now.attributes.strength +=
                        bota_core::unholy_strength_bonus_str(item, ramp_ticks);
                }
                ModifierKind::StatMod { effect, delta, .. } => {
                    add_attributes(&mut now.attributes, delta);
                    if effect == bota_proto::EffectId::BREAK_OF_DAWN && !night {
                        let pct = bota_core::heroes::dawnbreaker::BREAK_OF_DAWN_DATA
                            .find("max_vision_pct")
                            .map_or(15, |v| v.at(0).int());
                        now.vision += Fixed::from_int((now.vision.to_int() * pct) / 100);
                    }
                }
                ModifierKind::Periodic { delta, .. } => {
                    add_attributes(&mut now.attributes, delta);
                }
                ModifierKind::Stacks {
                    effect,
                    stacks,
                    per_stack,
                    ..
                } => {
                    stacked_attributes(now, sums, effect, stacks, per_stack, kind, levels, broken);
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
                    now.attributes.strength = (now.attributes.strength - loss).max(Fixed::ZERO);
                }
                _ => apply_intelligence_modifier(now, self.cx, self.entity, m),
            }
        }
    }

    fn apply_attribute_overrides(&mut self) {
        let modifiers = self.cx.modifiers;
        let now = &mut self.now;
        let entity = self.entity;
        let kind = self.kind;
        let illusion = self.illusion;
        let carried = self.carried;
        let book = self.book;
        let hero_items = kind.kind == bota_proto::UnitKind::Hero
            || matches!(
                self.cx.hero_body_role.get(entity),
                Some(crate::game::HeroBodyRole::SpiritBear { .. })
            );
        if !illusion
            && hero_items
            && self
                .cx
                .inventory_role
                .get(entity)
                .is_none_or(|role| role.owns_items())
        {
            now.true_sight = now.true_sight.max(self.item_true_sight);
        }
        add_essence_shift(now, modifiers.get(entity));
        if self.working.has(EffectId::FLESH_GOLEM) {
            let fg_data = &UNDYING_FLESH_GOLEM_V;
            let str_pct = if let Some(book) = book {
                let idx = self
                    .ranks
                    .learned(AbilityId::FLESH_GOLEM)
                    .map_or(0, |s| usize::from(s.level - 1).min(2));
                book.lv_talented(&fg_data.str_percentage, idx).int()
            } else {
                fg_data.str_percentage.value.levels[0].int()
            };
            if str_pct != 0 {
                now.attributes.strength =
                    now.attributes.strength * Fixed::from_ratio(100 + str_pct, 100);
            }
        }
        if let Some(carried) = &carried
            && carried.intelligence_pct != 0
        {
            now.attributes.intelligence = now.attributes.intelligence
                * Fixed::from_ratio(100 + carried.intelligence_pct, 100);
        }
        if !illusion && self.working.has(EffectId::ORACLE_DECK_THE_WORLD) {
            let percent = ORACLE_DIVINERS_DECK_V.int_bonus_pct.at(0).int();
            now.attributes.intelligence =
                now.attributes.intelligence * Fixed::from_ratio(100 + percent, 100);
        }
    }

    fn apply_dumb_luck(&mut self) {
        let now = &mut self.now;
        let book = self.book;
        // Ogre Magi's Dumb Luck innate (AD-ready: keyed on AbilityId::DUMB_LUCK):
        // locks Intelligence to 0 and grants max mana and mana regen from Strength.
        let mut dumb_luck_mp_regen_milli = 0;
        if let Some(book) = book
            && self.ranks.learned(AbilityId::DUMB_LUCK).is_some()
        {
            now.attributes.intelligence = Fixed::ZERO;
            let mana_per_str = book.lv_talented(&DUMB_LUCK_V.mana_per_str, 0).0;
            let regen_per_str = book.lv_talented(&DUMB_LUCK_V.mana_regen_per_str, 0).0;
            let str_pts = now.attributes.strength.to_int().max(0);
            now.max_mana += Fixed::from_ratio(str_pts * mana_per_str, 1000);
            dumb_luck_mp_regen_milli = str_pts * regen_per_str;
        }
        self.intermediate.dumb_luck_mp_regen_milli = dumb_luck_mp_regen_milli;
    }

    fn apply_attributes_and_turn_rate(&mut self) {
        let abilities = self.cx.abilities;
        let now = &mut self.now;
        let illusion = self.illusion;
        let broken = self.broken;
        let book = self.book;
        if self.working.has(EffectId::SUPER_BLOOM) {
            let percent = super_bloom_value(&OVERGROWTH_V.strength_bonus);
            now.attributes.strength =
                now.attributes.strength * Fixed::from_ratio(100 + percent, 100);
        }
        let turn_slow = self
            .working
            .effect(EffectId::STICKY_NAPALM)
            .map(|held| napalm_turn_slow(held, abilities))
            .max()
            .unwrap_or(0);
        now.turn_rate = (i32::from(now.turn_rate) * (100 - turn_slow) / 100)
            .max(i32::from(now.turn_rate > 0)) as u16;
        let (attribute_secondary_pct, attribute_damage_pct) =
            attribute_scales(book, broken, illusion);
        from_attributes(now, attribute_secondary_pct, attribute_damage_pct);
        self.intermediate.attribute_secondary_pct = attribute_secondary_pct;
        self.intermediate.attribute_damage_pct = attribute_damage_pct;
    }

    fn apply_base_defenses(&mut self) {
        let held = |of: fn(u32) -> ModifierKind| self.modifiers.map_or(0, |mods| mods.count_of(of));
        let wears = |kind| {
            self.modifiers
                .is_some_and(|mods| mods.active().any(|held| held.kind == kind))
        };
        let now = &mut self.now;
        let kind = self.kind;
        let levels = self.levels;
        let illusion = self.illusion;
        let carried = self.carried;
        let broken = self.broken;
        let has_item_debuff_immunity = self.has_item_debuff_immunity;
        let book = self.book;
        let sums = &mut self.sums;
        let talent_magic_resist_pct = self.intermediate.talent_magic_resist_pct;
        // Elder Titan's Natural Order base magic resistance reduction (before item/talent/modifier MR).
        let no_mr_pct = self
            .working
            .effect(EffectId::NATURAL_ORDER_MAGIC_RESIST)
            .filter_map(|h| h.cached_radius)
            .max()
            .unwrap_or(0)
            .clamp(0, 100);
        if no_mr_pct > 0 {
            now.magic_resist_bp = now.magic_resist_bp * (100 - no_mr_pct) / 100;
        }
        now.move_speed += bright_speed_bonus(
            now.attributes.intelligence,
            book,
            broken,
            self.working.has(EffectId::SPIRIT_FORM),
        );
        if talent_magic_resist_pct != 0 {
            let resist_bp = (talent_magic_resist_pct * rules::NOMINAL_BP / 100)
                .clamp(rules::MIN_MAGIC_RESIST_BP, rules::NOMINAL_BP);
            now.magic_resist_bp = bota_core::resist_both(now.magic_resist_bp, resist_bp);
        }
        let base_armor = Fixed::from_ratio(
            kind.armor * 2 + kind.per_upgrade.armor_halves * self.steps,
            2,
        ) + agility_armor(now.attributes);
        now.base_armor = base_armor;
        if let Some(carried) = &carried {
            add_carried_shares(now, carried, illusion, kind.attack_speed);
        }
        sums.bonus_damage += kept(illusion, soul_damage(held(ModifierKind::souls), levels + 1));
        // What a breakable aura put on does nothing while its source is
        // broken.
        if wears(ModifierKind::SpellImmunity) && !has_item_debuff_immunity && !illusion {
            let bkb_mr_bp = 60 * rules::NOMINAL_BP / 100;
            add_magic_resistance(now, bkb_mr_bp, true);
        }
    }

    fn set_wearer(&mut self) {
        let held = |of: fn(u32) -> ModifierKind| self.modifiers.map_or(0, |mods| mods.count_of(of));
        let night = self.cx.night;
        let kind = self.kind;
        let levels = self.levels;
        let illusion = self.illusion;
        let carried = self.carried;
        let broken = self.broken;
        let book = self.book;
        let wearer = Wearer {
            base_armor: self.now.base_armor,
            hero: kind.kind == bota_proto::UnitKind::Hero,
            ranged: self.now.projectile_speed.is_some(),
            illusion,
            sheltered_by_fountain: kind.fountain_shelters,
            night,
            hero_level: (levels + 1).clamp(1, i32::from(u8::MAX)) as u8,
            broken,
            melee_range_bonus: carried.as_ref().map_or(0, |c| c.melee_range),
            finger_kills: held(ModifierKind::finger_kills),
            finger_per_kill: book.map_or(rules::FINGER_DAMAGE_PER_KILL, |b| {
                b.talented(rules::FINGER_DAMAGE_PER_KILL_VALUE, 0).int()
            }),
            culling_level: book.map_or(0, |b| {
                usize::from(
                    b.slots
                        .iter()
                        .find(|s| s.id == bota_proto::AbilityId::CULLING_BLADE)
                        .map_or(1, |s| s.level.max(1))
                        - 1,
                )
            }),
        };
        self.intermediate.wearer = wearer;
    }

    fn apply_insurmountable(&mut self) {
        let now = &mut self.now;
        let illusion = self.illusion;
        let broken = self.broken;
        let sums = &mut self.sums;
        // Tiny's Insurmountable innate: Status Resistance & Slow Resistance scaling with Strength.
        if !broken && !illusion && self.ranks.learned(AbilityId::TINY_INSURMOUNTABLE).is_some() {
            let str_int = now.attributes.strength.to_int().max(0);
            let slow_pct = TINY_INSURMOUNTABLE_V.str_to_slow_resist_pct.value.levels[0].int();
            let status_pct = TINY_INSURMOUNTABLE_V.str_to_status_resist_pct.value.levels[0].int();
            let add_slow_bp = (str_int * slow_pct).clamp(0, rules::NOMINAL_BP);
            let add_status_bp = (str_int * status_pct).clamp(0, rules::NOMINAL_BP);
            sums.pace.slow_keep_bp = (i64::from(sums.pace.slow_keep_bp)
                * i64::from(rules::NOMINAL_BP - add_slow_bp)
                / i64::from(rules::NOMINAL_BP)) as i32;
            now.slow_resist_bp = rules::NOMINAL_BP - sums.pace.slow_keep_bp;
            let status_keep = (i64::from(rules::NOMINAL_BP - now.status_resist_bp)
                * i64::from(rules::NOMINAL_BP - add_status_bp)
                / i64::from(rules::NOMINAL_BP)) as i32;
            now.status_resist_bp = rules::NOMINAL_BP - status_keep;
        }
    }

    fn apply_modifier_combat_stats(&mut self) {
        let working = || self.working.iter();
        let team = self.cx.team;
        let modifiers = self.cx.modifiers;
        let abilities = self.cx.abilities;
        let now = &mut self.now;
        let entity = self.entity;
        let carried = self.carried;
        let book = self.book;
        let sums = &mut self.sums;
        let wearer = self.intermediate.wearer;
        if let Some(carried) = &carried {
            sums.pace.change(carried.move_speed_pct);
        }
        add_modifiers(now, &mut self.bat, sums, working(), wearer, modifiers);
        apply_wave_modifiers(now, &mut self.bat, working(), entity, abilities, team);
        // Elder Titan's Natural Order base armor reduction aura.
        let no_armor_pct = self
            .working
            .effect(EffectId::NATURAL_ORDER_ARMOR)
            .filter_map(|h| h.cached_radius)
            .max()
            .unwrap_or(0)
            .clamp(0, 100);
        if no_armor_pct > 0 {
            now.armor -= wearer.base_armor * Fixed::from_ratio(no_armor_pct, 100);
        }
        // Sniper's Take Aim passive attack range bonus (breakable, inherited by illusions).
        if wearer.ranged
            && !wearer.broken
            && let Some(book) = book
            && let Some(slot) = self.ranks.learned(AbilityId::TAKE_AIM)
        {
            let idx = usize::from(slot.level - 1);
            now.attack_range += Fixed::from_int(
                book.talented(rules::TAKE_AIM_PASSIVE_RANGE_VALUE, idx)
                    .trunc(),
            );
        }
        // The crosshair reveals invisible targets while marked and in the world.
        if !now.out_of_world && self.working.has(EffectId::ASSASSINATE_TARGET) {
            now.hides = false;
        }
    }

    fn apply_viper_and_range_debuffs(&mut self) {
        let viper = self.cx.viper;
        let now = &mut self.now;
        let entity = self.entity;
        let wearer = self.intermediate.wearer;
        // Viper's Corrosive Skin passive Magic Resistance (+10/15/20/25%, ramped up to +50%
        // with Scepter while standing in Nethertoxin). Breakable, not granted to illusions.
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
            let boost_ticks = u32::from(viper.boost_ticks(entity)).min(ramp);
            let resist_bp = (i64::from(base_pct)
                * i64::from(rules::NOMINAL_BP)
                * (100 * i64::from(ramp) + 50 * i64::from(boost_ticks))
                / (10_000 * i64::from(ramp)))
            .clamp(
                i64::from(rules::MIN_MAGIC_RESIST_BP),
                i64::from(rules::NOMINAL_BP),
            ) as i32;
            now.magic_resist_bp = bota_core::resist_both(now.magic_resist_bp, resist_bp);
        }
        apply_shrink_ray_to_pool(now, &self.working);
        if self.working.has(EffectId::TINKER_WARP_GRENADE) {
            apply_warp_flare_range_cut(now);
        }
    }

    fn apply_vampiric_spirit(&mut self) {
        let working = || self.working.iter();
        let level = self.cx.level;
        let modifiers = self.cx.modifiers;
        let abilities = self.cx.abilities;
        let now = &mut self.now;
        let book = self.book;
        let wearer = self.intermediate.wearer;
        // Wraith King's Vampiric Spirit innate lifesteal (breakable on WK, inherited by his skeletons).
        if !wearer.broken
            && !wearer.illusion
            && let Some(book) = book
            && self.ranks.learned(AbilityId::VAMPIRIC_SPIRIT).is_some()
        {
            let val = VAMPIRIC_SPIRIT_V.vampiric_aura.value;
            let base = book.talented(val, 0);
            now.lifesteal_pct += (base.0 + 500 * i32::from(wearer.hero_level)) / 1000;
        }
        if let Some(wk) = working().find_map(|h| match h.kind {
            ModifierKind::BoneGuardSummon { .. } => h.source,
            _ => None,
        }) && let Some(wk_book) = abilities.get(wk)
            && wk_book
                .slots
                .iter()
                .any(|s| s.id == bota_proto::AbilityId::VAMPIRIC_SPIRIT && s.level > 0)
        {
            let wk_broken = modifiers.get(wk).is_some_and(crate::game::has_break);
            if !wk_broken {
                let wk_lvl = i32::from(level.get(wk).map_or(1, |l| l.0.max(1)));
                let val = VAMPIRIC_SPIRIT_V.vampiric_aura.value;
                let base = wk_book.talented(val, 0);
                now.lifesteal_pct += (base.0 + 500 * wk_lvl) / 1000;
            }
        }
    }

    fn apply_counterspell(&mut self) {
        let now = &mut self.now;
        let book = self.book;
        let sums = &mut self.sums;
        let wearer = self.intermediate.wearer;
        // Anti-Mage's Counterspell passive Magic Resistance (+14/21/28/35%, +10% talent).
        if !wearer.broken
            && !wearer.illusion
            && let Some(book) = book
            && let Some(slot) = self.ranks.learned(AbilityId::MARCI_BODYGUARD)
        {
            let idx = usize::from(slot.level - 1).min(3);
            let bd = &MARCI_BODYGUARD_V;
            now.lifesteal_pct += book.lv_talented(&bd.lifesteal_pct, idx).int();
            sums.damage_pct += book.lv_talented(&bd.bonus_damage, idx).int();
        }
    }

    fn apply_bodyguard_and_debilitation(&mut self) {
        let working = || self.working.iter();
        let abilities = self.cx.abilities;
        let now = &mut self.now;
        let book = self.book;
        let wearer = self.intermediate.wearer;
        // Marci's Bodyguard allied lifesteal share (75% of Marci's passive lifesteal).
        if let Some(marci) = working().find_map(|h| {
            (h.kind.effect_id() == EffectId::MARCI_BODYGUARDED)
                .then_some(h.source)
                .flatten()
        }) && let Some(m_book) = abilities.get(marci)
            && let Some(slot) = m_book
                .slots
                .iter()
                .find(|s| s.id == bota_proto::AbilityId::MARCI_BODYGUARD && s.level > 0)
        {
            let idx = usize::from(slot.level - 1).min(3);
            let bd = &MARCI_BODYGUARD_V;
            let ls = m_book.lv_talented(&bd.lifesteal_pct, idx).int();
            let share = bd.max_partner_penalty.at(0).int().max(0);
            now.lifesteal_pct += (ls * share) / 100;
        }
        if !wearer.broken
            && !wearer.illusion
            && let Some(book) = book
            && let Some(slot) = self.ranks.learned(AbilityId::COUNTERSPELL)
        {
            let mr_pct = book
                .lv_talented(&CS_V.magic_resistance, usize::from(slot.level - 1))
                .int();
            let resist_bp = (mr_pct * rules::NOMINAL_BP / 100)
                .clamp(rules::MIN_MAGIC_RESIST_BP, rules::NOMINAL_BP);
            now.magic_resist_bp = bota_core::resist_both(now.magic_resist_bp, resist_bp);
        }
    }

    fn apply_aggrandize(&mut self) {
        let now = &mut self.now;
        let wearer = self.intermediate.wearer;
        // Dark Seer's Aggrandize innate: +1 Attack Speed per point of Intelligence (breakable).
        if !wearer.broken && !wearer.illusion && self.ranks.slot(AbilityId::AGGRANDIZE).is_some() {
            let ratio_milli = AGGRANDIZE_V
                .int_to_atkspd
                .value
                .levels
                .first()
                .map_or(1000, |d| d.0);
            let bonus_as_raw = (i64::from(now.attributes.intelligence.raw) * i64::from(ratio_milli)
                / 1000)
                .clamp(0, i64::from(i32::MAX)) as i32;
            now.attack_speed += Fixed { raw: bonus_as_raw };
        }
    }

    fn apply_berserkers_blood(&mut self) {
        let now = &mut self.now;
        let entity = self.entity;
        let book = self.book;
        let wearer = self.intermediate.wearer;
        // Huskar's Berserker's Blood passive missing-HP scaling (Attack Speed, Magic Resistance,
        // and Strength-% HP Regen). Keyed on AbilityId::BERSERKERS_BLOOD for Ability Draft.
        let mut berserkers_hp_regen_per_tick = Fixed::ZERO;
        if !wearer.broken
            && !wearer.illusion
            && let Some(book) = book
            && let Some(slot) = self.ranks.learned(AbilityId::BERSERKERS_BLOOD)
            && now.max_hp > Fixed::ZERO
        {
            let idx = usize::from(slot.level - 1);
            let bb = BERSERKERS_BLOOD_V;
            let hp_now = self
                .cx
                .health
                .get(entity)
                .map_or(now.max_hp, |h| h.hp.clamp(Fixed::ZERO, now.max_hp));
            let thresh_pct = book
                .lv_talented(&bb.hp_threshold_max, idx)
                .int()
                .clamp(0, 99);
            let missing_raw = (now.max_hp.raw - hp_now.raw).max(0);
            let denom_raw = (i64::from(now.max_hp.raw) * i64::from(100 - thresh_pct) / 100).max(1);
            let ratio_bp = (i64::from(missing_raw) * 10_000 / denom_raw).clamp(0, 10_000);
            let max_as = book.lv_talented(&bb.maximum_attack_speed, idx).int();
            let bonus_as = (i64::from(max_as) * ratio_bp / 10_000) as i32;
            now.attack_speed += Fixed::from_int(bonus_as);
            let max_mr_pct = book.lv_talented(&bb.maximum_magic_resist, idx).int();
            let mr_bp = (i64::from(max_mr_pct) * i64::from(rules::NOMINAL_BP) / 100 * ratio_bp
                / 10_000)
                .clamp(0, i64::from(rules::NOMINAL_BP)) as i32;
            if mr_bp > 0 {
                now.magic_resist_bp = bota_core::resist_both(now.magic_resist_bp, mr_bp);
            }
            let max_regen_pct = book.lv_talented(&bb.maximum_health_regen, idx).int();
            let per_sec_raw =
                i64::from(now.attributes.strength.raw) * i64::from(max_regen_pct) / 100 * ratio_bp
                    / 10_000;
            berserkers_hp_regen_per_tick = Fixed {
                raw: (per_sec_raw / i64::from(rules::TICKS_PER_SECOND))
                    .clamp(0, i64::from(i32::MAX)) as i32,
            };
        }
        self.intermediate.berserkers_hp_regen_per_tick = berserkers_hp_regen_per_tick;
    }

    fn apply_evasion_and_spell_radius(&mut self) {
        let now = &mut self.now;
        let book = self.book;
        let wearer = self.intermediate.wearer;
        // Phantom Assassin's Immaterial passive Evasion (20/30/40/50%, +15% talent).
        if !wearer.broken
            && let Some(book) = book
            && let Some(slot) = self.ranks.learned(AbilityId::IMMATERIAL)
        {
            let ev_pct = book
                .lv_talented(&IMMAT_V.evasion, usize::from(slot.level - 1))
                .int();
            let ev = u8::try_from(ev_pct.clamp(0, 100)).unwrap_or(0);
            now.evasion = now.evasion.or(Odds::percent(ev));
        }
        // Leshrac's Defilement innate: +0.6 AoE radius per point of Intelligence (breakable).
        if !wearer.broken && !wearer.illusion && self.ranks.learned(AbilityId::DEFILEMENT).is_some()
        {
            let aoe_per_int_milli = DEFILEMENT_V.aoe_per_int.at(0).0;
            let total_int = now.attributes.intelligence.to_int().max(0);
            let bonus = (i64::from(total_int) * i64::from(aoe_per_int_milli) / 1000) as i32;
            now.aoe_bonus = now.aoe_bonus.saturating_add(bonus);
        }
        if self.working.has(EffectId::BLUR_ACTIVE) {
            now.true_sight_immune = true;
        }
        // Dragon Knight's Wyrm's Wrath passive AoE radius bonus (breakable, not on illusions).
        if !wearer.broken
            && !wearer.illusion
            && let Some(book) = book
            && let Some(slot) = self.ranks.learned(AbilityId::WYRMS_WRATH)
        {
            let idx = usize::from(slot.level - 1).min(3);
            let val = DRAGON_KNIGHT_WYRMS_WRATH_V.bonus_aoe.value;
            now.aoe_bonus += book.talented(val, idx).int();
        }
    }

    fn apply_dragon_blood(&mut self) {
        let now = &mut self.now;
        let in_dragon_form = self.in_dragon_form;
        let book = self.book;
        let wearer = self.intermediate.wearer;
        // Dragon Knight's Dragon Blood innate passive armor and HP regen (1.5x during Elder Dragon Form).
        let mut dragon_blood_regen_milli = 0i32;
        if !wearer.broken
            && !wearer.illusion
            && let Some(book) = book
            && self.ranks.learned(AbilityId::DRAGON_BLOOD).is_some()
        {
            let db_data = &DRAGON_KNIGHT_DRAGON_BLOOD_V;
            let mult_pct = if in_dragon_form {
                100 + book
                    .lv_talented(&db_data.regen_and_armor_multiplier_during_dragon_form, 0)
                    .int()
            } else {
                100
            };
            let lvl_milli = 500 * i32::from(wearer.hero_level);
            let armor_base = book.lv_talented(&db_data.armor, 0).0 + lvl_milli;
            let regen_base = book.lv_talented(&db_data.health_regen, 0).0 + lvl_milli;
            now.armor += Fixed::from_ratio(armor_base * mult_pct, 100_000);
            dragon_blood_regen_milli = regen_base * mult_pct / 100;
        }
        self.intermediate.dragon_blood_regen_milli = dragon_blood_regen_milli;
    }

    fn apply_golem_neutrals_and_summons(&mut self) {
        let working = || self.working.iter();
        let seats = self.cx.seats;
        let abilities = self.cx.abilities;
        let ability_charges = self.cx.ability_charges;
        let timed_summons = self.cx.timed_summons;
        let now = &mut self.now;
        let entity = self.entity;
        let kind = self.kind;
        let holder_slot = self.holder_slot;
        let book = self.book;
        let sums = &mut self.sums;
        let wearer = self.intermediate.wearer;
        // Warlock Golem 60% slow resistance (from Chaotic Offering `bonus_slow_resistance`).
        if self.working.has(EffectId::WARLOCK_GOLEM_IMMOLATION) {
            let sr = WARLOCK_RAIN_OF_CHAOS_V
                .bonus_slow_resistance
                .at(0)
                .int()
                .clamp(0, 99);
            let keep = rules::NOMINAL_BP - sr * rules::NOMINAL_BP / 100;
            sums.pace.slow_keep_bp = sums.pace.slow_keep_bp * keep / rules::NOMINAL_BP;
            now.slow_resist_bp = rules::NOMINAL_BP - sums.pace.slow_keep_bp;
        }
        if kind.kind == bota_proto::UnitKind::Hero || bota_core::kind_def(kind.kind).creep {
            let controller = holder_slot
                .and_then(|slot| seats.iter().find(|seat| seat.slot == slot))
                .and_then(|seat| seat.unit)
                .and_then(|hero| abilities.get(hero));
            beastmaster_talents(now, sums, controller.or(book), wearer, kind.damage > 0);
        }
        super::broodmother::apply_broodmother_stats(now, &mut self.bat, working(), book);
        now.damage += visage_damage_bonus(entity, abilities, timed_summons);
        if !wearer.broken {
            sums.fractional_damage_bp = stone_caller_damage_bp(
                entity,
                book,
                wearer.hero_level,
                ability_charges,
                self.working.has(EffectId::STONE_CALLER_BUFF),
            );
        }
    }

    fn apply_hunter_in_the_night(&mut self) {
        let seat_scepter = self.seat_upgrades().scepter_blessing;
        let night = self.cx.night;
        let now = &mut self.now;
        let book = self.book;
        let sums = &mut self.sums;
        let wearer = self.intermediate.wearer;
        // Night Stalker's Hunter in the Night innate: bonus MS%, AS, and L15 Status Resistance
        // during Night (breakable, AD-ready, scales with hero level and Aghanim's Scepter).
        if night
            && !wearer.broken
            && let Some(book) = book
            && self.ranks.learned(AbilityId::HUNTER_IN_THE_NIGHT).is_some()
        {
            let has_scepter = seat_scepter || self.item_scepter;
            let data = &HUNTER_IN_THE_NIGHT_V;
            let eval = |val: &bota_core::Lv| -> i32 {
                let val = val.value;
                let mut out = val.talented(0, |b| {
                    (b == "special_bonus_scepter" && has_scepter) || book.has_talent_key(b)
                });
                for &(_, bonus) in val.bonuses {
                    if let bota_core::Bonus::HeroLevels { add, every } = bonus
                        && wearer.hero_level > 0
                        && every > 0
                    {
                        let steps = i32::from(wearer.hero_level / every);
                        out = bota_core::Dec(out.0.saturating_add(add.0.saturating_mul(steps)));
                    }
                }
                out.int()
            };
            let ms_pct = eval(&data.bonus_movement_speed_pct_night);
            let bonus_as = eval(&data.bonus_attack_speed_night);
            let sr_pct = eval(&data.bonus_status_resist_night).clamp(0, 99);
            if ms_pct != 0 {
                sums.pace.change(ms_pct);
            }
            if bonus_as != 0 {
                now.attack_speed += Fixed::from_int(bonus_as);
            }
            if sr_pct > 0 {
                let keep = rules::NOMINAL_BP - sr_pct * rules::NOMINAL_BP / 100;
                now.status_resist_bp = rules::NOMINAL_BP
                    - (rules::NOMINAL_BP - now.status_resist_bp) * keep / rules::NOMINAL_BP;
            }
        }
    }

    fn apply_glacier_and_fiery_soul(&mut self) {
        let working = || self.working.iter();
        let now = &mut self.now;
        let book = self.book;
        let sums = &mut self.sums;
        let wearer = self.intermediate.wearer;
        if self.working.has(EffectId::GLACIER_HILLTOP) {
            now.glacier_high_ground = true;
        }
        // Lina's Fiery Soul dynamic attack speed and fractional move speed per stack
        // (7/14/21/28 AS +10 talent; 1/1.5/2/2.5% MS +1% talent).
        if !wearer.broken
            && let Some(book) = book
            && let Some(slot) = self.ranks.learned(AbilityId::FIERY_SOUL)
            && let Some(stacks) = working().find_map(|h| match h.kind {
                ModifierKind::Stacks {
                    effect: EffectId::LINA_FIERY_SOUL,
                    stacks,
                    ..
                } => Some(stacks),
                _ => None,
            })
        {
            let lvl = usize::from(slot.level - 1);
            let as_per = book
                .lv_talented(&FIERY_SOUL_V.fiery_soul_attack_speed_bonus, lvl)
                .int();
            now.attack_speed += Fixed::from_int(as_per * i32::from(stacks));
            let ms_milli = book
                .lv_talented(&FIERY_SOUL_V.fiery_soul_move_speed_bonus, lvl)
                .0;
            // ms_milli is in thousandths of a percent; 1% = 100 bp, so bp = ms_milli * stacks / 10.
            sums.pace.change_bp(ms_milli * i32::from(stacks) / 10);
        }
    }

    fn apply_death_pact(&mut self) {
        let modifiers = self.cx.modifiers;
        let clinkz = self.cx.clinkz;
        let now = &mut self.now;
        let entity = self.entity;
        let wearer = self.intermediate.wearer;
        // Clinkz Death Pact bonus max HP.
        if !wearer.illusion
            && modifiers.get(entity).is_some_and(|m| {
                m.active()
                    .any(|h| h.kind.effect_id() == EffectId::CLINKZ_DEATH_PACT)
            })
            && let Some(entry) = clinkz.death_pact_hp.iter().find(|e| e.unit == entity)
            && entry.bonus_hp > 0
        {
            now.max_hp += Fixed::from_int(entry.bonus_hp);
        }
    }

    fn apply_clockwerk_stats(&mut self) {
        let modifiers = self.cx.modifiers;
        let health = &mut *self.cx.health;
        let rattletrap = self.cx.rattletrap;
        let transform = self.cx.transform;
        let now = &mut self.now;
        let entity = self.entity;
        let wearer = self.intermediate.wearer;
        let overclocking = &RATTLETRAP_OVERCLOCKING_V;
        let cog_proximity = rattletrap.cog_rings.iter().any(|ring| {
            ring.owner == entity
                && transform.get(entity).is_some_and(|at| {
                    ring.cogs.iter().any(|cog| {
                        health.get(cog.unit).is_some_and(|hp| hp.hp > Fixed::ZERO)
                            && transform.get(cog.unit).is_some_and(|cog| {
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
            && modifiers.get(entity).is_some_and(|m| {
                m.active()
                    .any(|h| h.kind.effect_id() == EffectId::OVERCLOCKING)
            })
            && now.armor > Fixed::ZERO
        {
            let pct = RATTLETRAP_OVERCLOCKING_V.bonus_armor_pct.first().int();
            if pct > 0 {
                now.armor += Fixed {
                    raw: (i64::from(now.armor.raw) * i64::from(pct) / 100) as i32,
                };
            }
        }
        if !wearer.broken
            && !wearer.illusion
            && self.ranks.learned(AbilityId::ARMOR_POWER).is_some()
        {
            let coefficient = bota_core::heroes::rattletrap::ARMOR_POWER_PER_ARMOR;
            let bonus_bp = (i64::from(now.armor.raw) * coefficient
                / (i64::from(Fixed::ONE.raw) * 1_000)) as i32;
            now.physical_amp_bp = now.physical_amp_bp.saturating_add(bonus_bp);
            now.magic_amp_bp = now.magic_amp_bp.saturating_add(bonus_bp);
            now.pure_amp_bp = now.pure_amp_bp.saturating_add(bonus_bp);
        }
        if modifiers.get(entity).is_some_and(|mods| {
            mods.active().any(|held| {
                matches!(held.kind, ModifierKind::StatMod {
                effect: EffectId::JETPACK, flags, ..
            } if flags.has(bota_core::ModFlags::FLIES))
            })
        }) {
            let rate = RATTLETRAP_JETPACK_V.turn_rate.first().int();
            now.turn_rate = (i32::from(now.turn_rate) * (100 - rate) / 100).max(1) as u16;
        }
    }

    fn apply_psi_blades(&mut self) {
        let now = &mut self.now;
        let book = self.book;
        let wearer = self.intermediate.wearer;
        // Templar Assassin's Psi Blades passive: bonus attack range (respects Break).
        if wearer.ranged
            && !wearer.broken
            && let Some(book) = book
            && let Some(slot) = self.ranks.learned(AbilityId::PSI_BLADES)
        {
            let idx = usize::from(slot.level - 1).min(3);
            let bonus_range = book
                .lv_talented(&TEMPLAR_ASSASSIN_PSI_BLADES_V.bonus_attack_range, idx)
                .int();
            now.attack_range += Fixed::from_int(bonus_range);
        }
    }

    fn apply_refraction(&mut self) {
        let seat_shard = self.seat_upgrades().shard;
        let working = || self.working.iter();
        let now = &mut self.now;
        let book = self.book;
        let wearer = self.intermediate.wearer;
        // Templar Assassin's Refraction bonus attack damage when active stacks > 0.
        if !wearer.illusion
            && working().any(|h| {
                matches!(
                    h.kind,
                    ModifierKind::Stacks {
                        effect: EffectId::REFRACTION_DAMAGE,
                        stacks,
                        ..
                    } if stacks > 0
                )
            })
        {
            let ref_lvl = book
                .and_then(|b| {
                    b.slots
                        .iter()
                        .find(|s| s.id == bota_proto::AbilityId::REFRACTION)
                })
                .map_or(1, |s| s.level.max(1));
            let idx = usize::from(ref_lvl - 1).min(3);
            let has_shard = seat_shard;
            let bonus_dmg = TEMPLAR_ASSASSIN_REFRACTION_V
                .bonus_damage
                .value
                .talented(idx, |k| {
                    (k == "special_bonus_shard" && has_shard)
                        || book.is_some_and(|b| b.has_talent_key(k))
                })
                .int();
            now.damage += bonus_dmg;
        }
    }

    fn apply_melee_and_trance(&mut self) {
        let now = &mut self.now;
        let in_troll_melee = self.in_troll_melee;
        let book = self.book;
        let wearer = self.intermediate.wearer;
        if !wearer.illusion {
            apply_enchant_talents(now, book);
        }
        if in_troll_melee
            && !wearer.broken
            && let Some(book) = book
            && let Some(slot) = self.ranks.learned(AbilityId::BERSERKERS_RAGE)
        {
            let idx = usize::from(slot.level - 1).min(3);
            let br = &TROLL_WARLORD_BERSERKERS_RAGE_V;
            let ms = book.lv_talented(&br.bonus_move_speed, idx).int();
            now.move_speed += Fixed::from_int(ms);
        }
        // Troll Warlord Battle Trance lifesteal (40/60/80%).
        if self.working.has(EffectId::BATTLE_TRANCE) {
            let lvl = book
                .and_then(|b| {
                    b.slots
                        .iter()
                        .find(|s| s.id == bota_proto::AbilityId::BATTLE_TRANCE)
                        .map(|s| s.level)
                })
                .unwrap_or(1)
                .max(1);
            let idx = usize::from(lvl - 1).min(2);
            let ls = TROLL_WARLORD_BATTLE_TRANCE_V.lifesteal.at(idx).int();
            now.lifesteal_pct += ls;
        }
    }

    fn apply_equilibrium(&mut self) {
        let health = &mut *self.cx.health;
        let now = &mut self.now;
        let entity = self.entity;
        let wearer = self.intermediate.wearer;
        // Io's Equilibrium innate: outgoing damage amp at high HP, heal amp at low HP.
        let mut equilibrium_heal_amp_bp: i32 = 0;
        if !wearer.broken
            && !wearer.illusion
            && self.ranks.learned(AbilityId::WISP_EQUILIBRIUM).is_some()
        {
            let eq = &EQUILIBRIUM_V;
            let eval_milli = |val: &bota_core::Lv| -> i32 {
                let val = val.value;
                let mut out = val.at(0).0;
                for &(_, bonus) in val.bonuses {
                    if let bota_core::Bonus::HeroLevels { add, every } = bonus
                        && wearer.hero_level > 0
                        && every > 0
                    {
                        out = out.saturating_add(
                            add.0.saturating_mul(i32::from(wearer.hero_level / every)),
                        );
                    }
                }
                out
            };
            let max_dmg_milli = eval_milli(&eq.damage_amplification);
            let max_heal_milli = eval_milli(&eq.heal_amplification);
            let hp_raw = health.get(entity).map_or(now.max_hp.raw, |h| h.hp.raw);
            let max_raw = now.max_hp.raw.max(1);
            let hp_frac_bp =
                ((i64::from(hp_raw) * 10_000) / i64::from(max_raw)).clamp(0, 10_000) as i32;
            let dmg_amp_bp = ((i64::from(max_dmg_milli) * i64::from(hp_frac_bp)) / 100_000) as i32;
            now.physical_amp_bp += dmg_amp_bp;
            now.magic_amp_bp += dmg_amp_bp;
            now.pure_amp_bp += dmg_amp_bp;
            equilibrium_heal_amp_bp =
                ((i64::from(max_heal_milli) * i64::from(10_000 - hp_frac_bp)) / 100_000) as i32;
        }
        self.intermediate.equilibrium_heal_amp_bp = equilibrium_heal_amp_bp;
    }

    fn apply_armor_passives(&mut self) {
        let working = || self.working.iter();
        let now = &mut self.now;
        let kind = self.kind;
        let sums = &mut self.sums;
        let wearer = self.intermediate.wearer;
        // Axe's One Man Army innate: +50% of final total armor as bonus Strength while solo
        // (or lingering for 3.0s). Strength does not grant armor, so there is no feedback loop.
        if !wearer.broken
            && !wearer.illusion
            && working().any(
                |h| matches!(h.kind, ModifierKind::OneManArmy { linger_ticks } if linger_ticks > 0),
            )
        {
            let bonus_str = bota_core::one_man_army_strength(now.armor);
            if bonus_str > Fixed::ZERO {
                let old_attr = now.attributes;
                now.attributes.strength += bonus_str;
                let hp_delta = bota_core::strength_health(now.attributes.strength)
                    - bota_core::strength_health(old_attr.strength);
                now.max_hp += Fixed::from_int(hp_delta);
                let dmg_delta = scaled_primary_damage(
                    now.attributes,
                    kind.primary,
                    self.intermediate.attribute_damage_pct,
                ) - scaled_primary_damage(
                    old_attr,
                    kind.primary,
                    self.intermediate.attribute_damage_pct,
                );
                now.damage += dmg_delta;
            }
        }
        // Tiny's Grow passive: bonus armor, bonus attack damage, bonus move speed, reduced attack speed.
        if !wearer.broken
            && let Some(slot) = self.ranks.learned(AbilityId::TINY_GROW)
        {
            let idx = usize::from(slot.level - 1).min(2);
            let grow = &TINY_GROW_V;
            now.armor += Fixed::from_int(grow.bonus_armor.value.levels[idx].int());
            sums.bonus_damage += kept(wearer.illusion, grow.bonus_damage.value.levels[idx].int());
            now.attack_speed += Fixed::from_int(grow.attack_speed_reduction.value.levels[0].int());
            now.move_speed += Fixed::from_int(grow.move_speed.value.levels[idx].int());
        }
    }

    fn apply_tree_grab_and_item_debuffs(&mut self) {
        let march = self.cx.march;
        let now = &mut self.now;
        let entity = self.entity;
        let kind = self.kind;
        let book = self.book;
        let sums = &mut self.sums;
        // Tiny's Tree Grab held-tree bonus damage and melee attack range.
        if self.working.has(EffectId::TINY_TREE_GRAB)
            && let Some(book) = book
            && let Some(slot) = self.ranks.learned(AbilityId::TINY_TREE_GRAB)
        {
            let idx = usize::from(slot.level - 1).min(3);
            let tg = &TINY_TREE_GRAB_V;
            sums.bonus_damage += book.lv_talented(&tg.bonus_damage, idx).int();
            if kind.projectile_speed.is_none() {
                let tree_range = tg.attack_range.value.levels[0].int();
                now.attack_range = now.attack_range.max(Fixed::from_int(tree_range));
            }
        }
        sums.pace.change_bp(-sums.laid_slow_bp);
        if let Some(march) = march.get(entity) {
            let slow_bp = rules::lane_creep_out_of_lane_slow_bp(march.off_lane_ticks);
            if slow_bp > 0 {
                sums.pace.change_bp(-slow_bp);
            }
        }
        now.attack_speed -= Fixed::from_int(sums.laid_attack_slow);
        // Ethereal form does nothing while its wearer is spell immune (Dota 7.39e: "Ghost Form is
        // no longer active while the wearer is Debuff Immune"); its cut stacks multiplicatively
        // with every other.
        if let Some(pct) = sums.ethereal_pct.filter(|_| !now.spell_immune) {
            now.ethereal = true;
            let_more_magic_through(now, pct);
        }
    }

    fn settle_restoration_amplification(&mut self) {
        let now = &mut self.now;
        let carried = self.carried;
        let sums = &mut self.sums;
        let equilibrium_heal_amp_bp = self.intermediate.equilibrium_heal_amp_bp;
        // Dota 7.42: positive and negative restoration modifiers stack diminishingly within their
        // own sign (`1 - prod(1 - x_i)`), then add together against nominal.
        let mut pos_bp = sums.restoration_amp_bp;
        let mut neg_bp = sums.restoration_neg_bp;
        if let Some(carried) = &carried {
            if carried.restoration_amp_bp > 0 {
                pos_bp = bota_core::diminishing_both(pos_bp, carried.restoration_amp_bp);
            }
            if carried.outgoing_heal_amp_bp > 0 {
                now.outgoing_heal_bp =
                    scale_restoration(now.outgoing_heal_bp, carried.outgoing_heal_amp_bp);
            }
        }
        if sums.restoration_cut_bp > 0 {
            neg_bp = bota_core::diminishing_both(neg_bp, sums.restoration_cut_bp);
        }
        if equilibrium_heal_amp_bp > 0 {
            pos_bp = bota_core::diminishing_both(pos_bp, equilibrium_heal_amp_bp);
        }
        now.outgoing_ally_heal_amp_bp = equilibrium_heal_amp_bp;
        if self.working.has(EffectId::ORACLE_DECK_THE_LOVERS) {
            let percent = ORACLE_DIVINERS_DECK_V.heal_amplification.at(0).int();
            now.outgoing_heal_bp =
                scale_restoration(now.outgoing_heal_bp, percent * rules::NOMINAL_BP / 100);
        }
        let before_redirect = if sums.restoration_blocked {
            0
        } else {
            (rules::NOMINAL_BP + pos_bp - neg_bp).clamp(0, 2 * rules::NOMINAL_BP)
        };
        let redirect_pct = sums.restoration_redirect_pct.clamp(0, 100);
        now.restoration_bp = (i64::from(before_redirect) * i64::from(100 - redirect_pct) / 100)
            .clamp(0, i64::from(2 * rules::NOMINAL_BP)) as i32;
        now.restoration_redirect_bp = (before_redirect - now.restoration_bp).max(0);
    }

    fn settle_reveals(&mut self) {
        let now = &mut self.now;
        let sums = &mut self.sums;
        // Dust of Appearance slows only units that are currently invisible (and revealable),
        // evaluated before `reveals()` clears `now.hides`.
        if sums.dust_slow_pct != 0 && now.hides && !now.true_sight_immune {
            sums.pace.change(-sums.dust_slow_pct);
        }
        // Disguise masks the wearer even when ordinary invisibility is revealed.
        if !now.true_sight_immune && self.working.reveals {
            now.hides = false;
        }
    }

    fn apply_ghoul_frenzy(&mut self) {
        let level = self.cx.level;
        let now = &mut self.now;
        let entity = self.entity;
        let illusion = self.illusion;
        let broken = self.broken;
        let sums = &mut self.sums;
        // Lifestealer's Ghoul Frenzy innate: level-scaling move speed % and attack speed.
        if !broken && !illusion && self.ranks.learned(AbilityId::GHOUL_FRENZY).is_some() {
            let hero_lvl = i32::from(level.get(entity).map_or(1, |l| l.0));
            let eval_hero_levelup = |val: &bota_core::AbilityValue| -> i32 {
                let mut total = val.at(0).0;
                for &(key, bonus) in val.bonuses {
                    if key == bota_core::HERO_LEVELUP
                        && let bota_core::Bonus::HeroLevels { add, every } = bonus
                    {
                        let steps = hero_lvl / i32::from(every.max(1));
                        total = total.saturating_add(add.0.saturating_mul(steps));
                    }
                }
                total
            };
            let ms_milli =
                eval_hero_levelup(LIFE_STEALER_GHOUL_FRENZY_V.movement_speed_bonus.value);
            let as_milli = eval_hero_levelup(LIFE_STEALER_GHOUL_FRENZY_V.attack_speed_bonus.value);
            sums.pace.pct_bp += ms_milli / 10;
            now.attack_speed += Fixed::from_int(as_milli / 1000);
        }
    }

    fn apply_feast_and_grasp(&mut self) {
        let modifiers = self.cx.modifiers;
        let abilities = self.cx.abilities;
        let now = &mut self.now;
        let entity = self.entity;
        let sums = &mut self.sums;
        // Lifestealer's Feast permanent bonus max HP counter.
        if let Some(on_it) = modifiers.get(entity) {
            for held in on_it.active() {
                if let ModifierKind::Counter {
                    effect: EffectId::FEAST,
                    count,
                } = held.kind
                {
                    now.max_hp += Fixed::from_int(i32::try_from(count).unwrap_or(i32::MAX));
                }
            }
        }
        if let Some(on_it) = modifiers.get(entity) {
            add_feast(now, &mut sums.pace, on_it, abilities.get(entity));
        }
        if self.working.has(EffectId::GORGON_GRASP_ROOT) {
            now.turn_rate = 0;
        }
    }

    fn apply_movement_innates(&mut self) {
        let now = &mut self.now;
        let illusion = self.illusion;
        let broken = self.broken;
        let book = self.book;
        let sums = &mut self.sums;
        let wearer = self.intermediate.wearer;
        // Centaur Warrunner's Horsepower innate (breakable): gains 40% of Strength as flat
        // movement speed and raises max movement speed cap to 600.
        let mut horsepower_cap = false;
        if !wearer.broken && self.ranks.learned(AbilityId::HORSEPOWER).is_some() {
            let pct = HORSEPOWER_V.strength_to_movement_pct.at(0).int();
            if pct > 0 {
                now.move_speed += now.attributes.strength * Fixed::from_ratio(pct, 100);
            }
            horsepower_cap = true;
        }
        // Nyx Assassin's Scarab Metabolism innate: dynamic `(5 + hero_level) * multiplier` flat MS
        // computed live so hero level-ups and L25R immediately update movement speed.
        let scarab = &NYX_ASSASSIN_SCARAB_METABOLISM_V;
        let scarab_multiplier =
            (!broken && !illusion && self.working.has(EffectId::NYX_SCARAB_METABOLISM))
                .then(|| scarab_metabolism_multiplier(book));
        if let Some(mult) = scarab_multiplier {
            let base_ms = scarab.bonus_movement_speed.first().int();
            let bonus_ms = (base_ms + i32::from(wearer.hero_level)) * mult;
            now.move_speed += Fixed::from_int(bonus_ms);
        }
        if let Some(hex_ms) = sums.hex_base_speed {
            now.move_speed = Fixed::from_int(hex_ms);
        }
        self.intermediate.horsepower_cap = horsepower_cap;
        self.intermediate.scarab_multiplier = scarab_multiplier;
    }

    fn apply_corrosive_weaponry(&mut self) {
        let abilities = self.cx.abilities;
        let sums = &mut self.sums;
        // Alchemist's Corrosive Weaponry: stacking move speed slow & outgoing attack damage reduction.
        if let Some(held) = self.working.effect(EffectId::CORROSIVE_WEAPONRY).next()
            && let ModifierKind::Stacks { stacks, .. } = held.kind
            && stacks > 0
        {
            let src_book = held.source.and_then(|s| abilities.get(s));
            let cw_lvl = src_book
                .and_then(|b| {
                    b.slots
                        .iter()
                        .find(|s| s.id == bota_proto::AbilityId::CORROSIVE_WEAPONRY)
                        .map(|s| s.level.max(1))
                })
                .unwrap_or(1);
            let has_tal = |key: &str| {
                src_book.is_some_and(|b| {
                    (0..TalentSlot::COUNT).any(|idx| {
                        let slot = TalentSlot(idx);
                        b.talents.has(slot) && b.talent_key(slot) == Some(key)
                    })
                })
            };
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
                sums.pace.change(-slow_pct);
            }
            if dmg_cut > 0 {
                sums.outgoing_attack_pct -= dmg_cut;
            }
        }
    }

    fn settle_movement_speed(&mut self) {
        let working = || self.working.iter();
        let now = &mut self.now;
        let kind = self.kind;
        let pace_scale_bp = self.pace_scale_bp;
        let book = self.book;
        let sums = &mut self.sums;
        let wearer = self.intermediate.wearer;
        let horsepower_cap = self.intermediate.horsepower_cap;
        let tailwind_cap = tailwind_speed_cap(self.working.has(EffectId::TAILWIND), book);
        let max_ms = if horsepower_cap {
            600
        } else {
            rules::MAX_MOVE_SPEED
        };
        let stream_bonus = if !self.cx.water_streams.is_empty() && kind.move_speed > 0 {
            self.cx
                .transform
                .get(self.entity)
                .filter(|t| self.cx.ground.water(t.pos))
                .and_then(|t| {
                    bota_core::stream_dir(self.cx.water_streams, t.pos, true)
                        .map(|dir| bota_core::wandering_waters_bonus_speed(t.facing, dir))
                })
                .unwrap_or(0)
        } else {
            0
        };
        if stream_bonus > 0 {
            now.move_speed += Fixed::from_int(stream_bonus);
        }
        let rush_speed = self
            .working
            .effect(EffectId::PHANTOM_RUSH_BOOST)
            .next()
            .and_then(|held| held.cached_radius);
        now.move_speed = match rush_speed.or(sums.absolute_pace) {
            Some(pace) => Fixed::from_int(pace),
            None => paced(
                now.move_speed,
                sums.pace.pct_bp,
                pace_scale_bp,
                kind.unbounded_pace
                    || working().any(|m| {
                        matches!(m.kind, ModifierKind::Journey { .. })
                            || matches!(
                                m.kind,
                                ModifierKind::StatMod { flags, .. }
                                    | ModifierKind::Periodic { flags, .. }
                                    if flags.has(bota_core::ModFlags::UNBOUNDED_SPEED)
                            )
                    })
                    || (!wearer.broken && self.ranks.learned(AbilityId::THIRST).is_some()),
                now.slow_resist_bp,
                max_ms.max(tailwind_cap) + stream_bonus,
            ),
        };
    }

    fn apply_haste_and_surge(&mut self) {
        let working = || self.working.iter();
        let now = &mut self.now;
        let pace_scale_bp = self.pace_scale_bp;
        // A Haste Rune or Centaur Stampede moves its wearer at max haste speed at least, and
        // what slows it cannot take it below.
        if working().any(|held| {
            held.kind == ModifierKind::RuneHaste
                || held.kind.effect_id() == EffectId::CENTAUR_STAMPEDE
        }) {
            now.move_speed = now
                .move_speed
                .max(scaled_bp(Fixed::from_int(HASTE_RUNE_SPEED), pace_scale_bp));
        }
        // Dark Seer's Surge enforces a 550 move speed floor (unslowable + phased).
        if self.working.has(bota_proto::EffectId::DARK_SEER_SURGE) {
            let surge_speed = SURGE_V
                .speed_boost
                .value
                .levels
                .first()
                .map_or(550, |d| d.int());
            now.move_speed = now.move_speed.max(Fixed::from_int(surge_speed));
        }
    }

    fn apply_shukuchi_and_form_speed(&mut self) {
        let working = || self.working.iter();
        let night = self.cx.night;
        let now = &mut self.now;
        let pace_scale_bp = self.pace_scale_bp;
        // Weaver's Shukuchi enforces a minimum move speed floor (550, +50 with L10R talent).
        if self.working.has(bota_proto::EffectId::WEAVER_SHUKUCHI) {
            let val = WEAVER_SHUKUCHI_V.min_movespeed_override.value;
            let floor = val
                .talented(0, |key| {
                    stat_talent_learned(self.cx.seats, self.entity, self.book, key)
                })
                .int();
            now.move_speed = now
                .move_speed
                .max(scaled_bp(Fixed::from_int(floor), pace_scale_bp));
        }
        if self.working.has(EffectId::SUPER_BLOOM) {
            now.move_speed = Fixed::from_int(super_bloom_value(&OVERGROWTH_V.movement_speed));
        }
        super::lycan::apply_lycan_form(now, working(), night, pace_scale_bp);
        // Dead in the Water anchor drag and Silver Edge Break movement speed caps.
        for held in working() {
            match held.kind {
                ModifierKind::DeadInTheWater {
                    max_speed,
                    dragging: true,
                    ..
                } => {
                    now.move_speed = now.move_speed.min(Fixed::from_int(max_speed));
                }
                ModifierKind::SilverEdgeBreak => {
                    let cap = item_def(bota_proto::ItemId::SILVER_EDGE)
                        .map_or(200, |d| d.value_int("max_movement_speed"))
                        .max(1);
                    now.move_speed = now.move_speed.min(Fixed::from_int(cap));
                }
                _ => {}
            }
        }
    }

    fn apply_momentum(&mut self) {
        let now = &mut self.now;
        let kind = self.kind;
        let broken = self.broken;
        let book = self.book;
        let wearer = self.intermediate.wearer;
        // Elder Titan's Momentum innate: bonus armor (and L25L attack speed) from bonus MS.
        if !broken
            && let Some(book) = book
            && self.ranks.learned(AbilityId::MOMENTUM).is_some()
        {
            let data = &ELDER_TITAN_MOMENTUM_V;
            let bonus_ms = (now.move_speed - Fixed::from_int(kind.move_speed)).max(Fixed::ZERO);
            if bonus_ms > Fixed::ZERO {
                let armor_val = data.armor_from_movespeed.value;
                let mut armor_pct_milli = armor_val.at(0).0;
                for &(_, bonus) in armor_val.bonuses {
                    if let bota_core::Bonus::HeroLevels { add, every } = bonus
                        && wearer.hero_level > 0
                        && every > 0
                    {
                        let steps = i32::from(wearer.hero_level / every);
                        armor_pct_milli =
                            armor_pct_milli.saturating_add(add.0.saturating_mul(steps));
                    }
                }
                if armor_pct_milli > 0 {
                    now.armor += bonus_ms * Fixed::from_ratio(armor_pct_milli, 100_000);
                }
                let as_pct = book.lv_talented(&data.attack_speed_from_movespeed, 0).int();
                if as_pct > 0 {
                    now.attack_speed += bonus_ms * Fixed::from_ratio(as_pct, 100);
                }
            }
        }
    }

    fn apply_empower(&mut self) {
        let illusion = self.illusion;
        let broken = self.broken;
        let sums = &mut self.sums;
        // Magnus's Empower innate passive self-bonus (`always_on = 1`, +30% self multiplier)
        // when not already wearing the active Empower buff (avoids double-stacking).
        if !broken
            && !illusion
            && !self.working.has(EffectId::MAGNATAUR_EMPOWER)
            && let Some(slot) = self.ranks.learned(AbilityId::EMPOWER)
        {
            let lvl = usize::from(slot.level - 1);
            let emp = &MAGNATAUR_EMPOWER_V;
            let base_pct = emp.bonus_damage_pct.at(lvl).int();
            let self_mult = emp.self_multiplier.at(lvl).int();
            sums.damage_pct += base_pct * (100 + self_mult) / 100;
        }
    }

    fn apply_thread_and_fissure_damage(&mut self) {
        let working = || self.working.iter();
        let weaver = self.cx.weaver;
        let now = &mut self.now;
        let entity = self.entity;
        let illusion = self.illusion;
        let broken = self.broken;
        let sums = &mut self.sums;
        if !broken
            && !illusion
            && !weaver.threads.is_empty()
            && self.ranks.learned(AbilityId::THREADS_OF_FATE).is_some()
        {
            let count = weaver
                .threads
                .iter()
                .filter(|t| t.caster == entity && t.setup_left == 0)
                .count() as i32;
            if count > 0 {
                let val = WEAVER_THREADS_OF_FATE_V.damage_per_thread_hero.value;
                let per_thread = val
                    .talented(0, |key| {
                        stat_talent_learned(self.cx.seats, self.entity, self.book, key)
                    })
                    .int();
                sums.damage_pct += count.saturating_mul(per_thread);
            }
        }
        if let Some(stacks) = working().find_map(|held| match held.kind {
            ModifierKind::Stacks {
                effect: EffectId::THUNDERHIDE_DRUM,
                stacks,
                ..
            } => Some(stacks),
            _ => None,
        }) {
            now.max_hp = scaled(now.max_hp, 100 + i32::from(stacks));
        }
        attack_damage(now, sums);
    }

    fn apply_maul(&mut self) {
        let abilities = self.cx.abilities;
        let now = &mut self.now;
        let entity = self.entity;
        let illusion = self.illusion;
        let broken = self.broken;
        // Ursa's Maul innate: bonus attack damage equal to a percentage of current HP.
        if !broken
            && !illusion
            && let Some(book) = abilities.get(entity)
            && self.ranks.learned(AbilityId::MAUL).is_some()
        {
            let val = URSA_MAUL_V.health_as_damage_pct.value;
            let pct_milli = val
                .talented(0, |key| {
                    (0..TalentSlot::COUNT).any(|idx| {
                        let slot = TalentSlot(idx);
                        book.talents.has(slot) && book.talent_key(slot) == Some(key)
                    })
                })
                .0;
            let cur_hp = self
                .cx
                .health
                .get(entity)
                .map_or(now.max_hp, |h| h.hp)
                .to_int()
                .max(0);
            now.damage += ((i64::from(cur_hp) * i64::from(pct_milli)) / 100_000) as i32;
        }
    }

    fn apply_chemical_rage(&mut self) {
        let abilities = self.cx.abilities;
        let entity = self.entity;
        // Alchemist's Chemical Rage: reduced Base Attack Time (1.2 / 1.1 / 1.0s, L20R -0.1s).
        if self.working.has(EffectId::CHEMICAL_RAGE)
            && let Some(book) = abilities.get(entity)
        {
            let cr_lvl = self
                .ranks
                .slot(AbilityId::CHEMICAL_RAGE)
                .map_or(1, |s| s.level.max(1));
            let bat_ms = ALCHEMIST_CHEMICAL_RAGE_V
                .base_attack_time
                .value
                .talented(usize::from(cr_lvl - 1), |key| {
                    (0..TalentSlot::COUNT).any(|idx| {
                        let slot = TalentSlot(idx);
                        book.talents.has(slot) && book.talent_key(slot) == Some(key)
                    })
                })
                .0
                .max(100) as u32;
            self.bat.upper_bound = Some(bat_ms);
        }
    }

    fn apply_creature_of_the_night(&mut self) {
        let working = || self.working.iter();
        let level = self.cx.level;
        let night = self.cx.night;
        let now = &mut self.now;
        let entity = self.entity;
        if night
            && working().any(|held| {
                held.kind.effect_id() == bota_proto::EffectId::LUNAR_BLESSING
                    && held.source == Some(entity)
            })
        {
            let lvl = i32::from(level.get(entity).map_or(1, |l| l.0));
            let val = LUNA_LUNAR_BLESSING_V.bonus_night_vision.value;
            let base = val.levels.first().map_or(225, |d| d.int());
            let per_lvl = val
                .bonuses
                .iter()
                .find_map(|(_, b)| match b {
                    bota_core::Bonus::HeroLevels { add, .. } => Some(add.int()),
                    _ => None,
                })
                .unwrap_or(25);
            now.vision += Fixed::from_int(base + per_lvl * lvl);
        }
    }

    fn apply_item_cast_rates(&mut self) {
        let now = &mut self.now;
        let carried = self.carried;
        // What the items carried cut off the mana costs and the cooldowns multiplies with every
        // other source (Dota 7.31: cooldown reduction stacks multiplicatively), so it is taken
        // once the modifiers (a Time Warp aura) have had their say.
        if let Some(carried) = &carried {
            now.mana_cost_rate_bp = cut_rate(now.mana_cost_rate_bp, carried.mana_cost_cut_bp);
            now.cooldown_rate_bp = cut_rate(now.cooldown_rate_bp, carried.cooldown_cut_bp);
        }
    }

    fn apply_max_mana_passives(&mut self) {
        let od_mana_steals = self.cx.od_mana_steals;
        let now = &mut self.now;
        let entity = self.entity;
        let book = self.book;
        let wearer = self.intermediate.wearer;
        // Outworld Destroyer: Objurgation passive bonus max mana (respects Break), Astral
        // Imprisonment max-mana steals, and L15L Equilibrium `mana_as_ms` bonus move speed.
        if !wearer.broken
            && !wearer.illusion
            && let Some(b) = book
            && let Some(slot) = b
                .slots
                .iter()
                .find(|s| s.id == bota_proto::AbilityId::OBJURGATION && s.level > 0)
        {
            let rank = usize::from(slot.level - 1);
            let bonus_mana = OBSIDIAN_DESTROYER_OBJURGATION_V
                .bonus_mana
                .value
                .talented_at_rank(rank, |_| false)
                .trunc();
            now.max_mana += Fixed::from_int(bonus_mana);
        }
        if !od_mana_steals.is_empty() {
            let mut delta_mp = 0i32;
            for steal in od_mana_steals {
                if steal.caster == entity {
                    delta_mp = delta_mp.saturating_add(steal.amount);
                }
                if steal.victim == entity {
                    delta_mp = delta_mp.saturating_sub(steal.amount);
                }
            }
            if delta_mp != 0 {
                now.max_mana = (now.max_mana + Fixed::from_int(delta_mp)).max(Fixed::ZERO);
            }
        }
    }

    fn apply_mana_movement(&mut self) {
        let seats = self.cx.seats;
        let now = &mut self.now;
        let entity = self.entity;
        let book = self.book;
        let wearer = self.intermediate.wearer;
        if !wearer.broken
            && !wearer.illusion
            && let Some(b) = book
            && b.slots
                .iter()
                .any(|s| s.id == bota_proto::AbilityId::EQUILIBRIUM && s.level > 0)
        {
            let ms_milli = OBSIDIAN_DESTROYER_EQUILIBRIUM_V
                .mana_as_ms
                .value
                .talented(0, |k| {
                    if b.has_tree() {
                        b.has_talent_key(k)
                    } else {
                        seats
                            .iter()
                            .find(|s| s.unit == Some(entity))
                            .is_some_and(|s| bota_core::has_talent_key_of(s.hero, b.talents, k))
                    }
                })
                .0;
            if ms_milli > 0 {
                let cur_mp = self
                    .cx
                    .mana
                    .get(entity)
                    .map_or(now.max_mana.to_int(), |m| m.mana.to_int());
                let bonus_ms = (i64::from(cur_mp) * i64::from(ms_milli) / 100_000) as i32;
                now.move_speed += Fixed::from_int(bonus_ms);
            }
        }
    }

    fn apply_arctic_burn_and_arcane_rune(&mut self) {
        let working = || self.working.iter();
        let now = &mut self.now;
        // Winter Wyvern: Arctic Burn flight bonus projectile speed (+500) and faster attack point.
        if self.working.has(EffectId::ARCTIC_BURN_FLIGHT) {
            let proj_bonus = WINTER_WYVERN_ARCTIC_BURN_V
                .projectile_speed_bonus
                .first()
                .int();
            if let Some(speed) = &mut now.projectile_speed {
                *speed += Fixed::from_int(proj_bonus);
            }
            now.attack_point = 100;
        }
        // An Arcane Rune shortens what is left once every other source has
        // had its say: its cut stacks multiplicatively [LIQ Runes].
        if working().any(|held| held.kind == ModifierKind::RuneArcane) {
            now.cooldown_rate_bp = cut_rate(now.cooldown_rate_bp, ARCANE_COOLDOWN_CUT_BP);
            now.mana_cost_rate_bp = cut_rate(now.mana_cost_rate_bp, ARCANE_MANA_CUT_BP);
        }
    }

    fn apply_illusion_shares(&mut self) {
        let modifiers = self.cx.modifiers;
        let abilities = self.cx.abilities;
        let illusions = self.cx.illusion;
        let now = &mut self.now;
        let entity = self.entity;
        // An illusion deals a share of its hero's damage and takes more of
        // what is dealt to it.
        if let Some(illusion) = illusions.get(entity) {
            now.illusion_spell_amp_bp =
                Some([now.physical_amp_bp, now.magic_amp_bp, now.pure_amp_bp]);
            let dealt_bp = illusion.dealt_bp
                + super::spectre::illusion_damage_bonus(abilities.get(illusion.owner()));
            if let Some(vision) = super::spectre::spectre_illusion_vision(modifiers.get(entity)) {
                now.vision = vision;
            }
            if let Some(floor) = self
                .working
                .effect(EffectId::ILLUSORY_ARMAMENTS_BUFF)
                .next()
                .and_then(|held| held.cached_radius)
            {
                apply_armaments_floor(now, floor, illusion.dealt_bp);
            }
            let dealt = |amp: i32| {
                (i64::from(amp) * i64::from(dealt_bp) / i64::from(rules::NOMINAL_BP)) as i32
            };
            now.physical_amp_bp = dealt(now.physical_amp_bp);
            now.magic_amp_bp = dealt(now.magic_amp_bp);
            now.pure_amp_bp = dealt(now.pure_amp_bp);
            now.damage_taken_bp = (i64::from(now.damage_taken_bp) * i64::from(illusion.taken_bp)
                / i64::from(rules::NOMINAL_BP))
            .clamp(0, i32::MAX.into()) as i32;
        }
        if self.working.has(EffectId::REFLECTION_ILLUSION) {
            now.vision = Fixed::ZERO;
            now.true_sight = Fixed::ZERO;
            now.vision_grant = None;
        }
    }

    fn apply_oblivion_savant(&mut self) {
        let destroyed_towers = self.cx.destroyed_towers;
        let now = &mut self.now;
        let wearer = self.intermediate.wearer;
        if destroyed_towers > 0
            && !wearer.broken
            && !wearer.illusion
            && self.ranks.learned(AbilityId::OBLIVION_SAVANT).is_some()
        {
            let rate = PUGNA_OBLIVION_SAVANT_V.tower_scale.at(0);
            now.spell_amp_bonus_bp = i32::from(destroyed_towers) * (rate.0 / 10);
        }
    }

    fn start_regeneration(&mut self) {
        let working = || self.working.iter();
        let modifiers = self.cx.modifiers;
        let now = &mut self.now;
        let entity = self.entity;
        let kind = self.kind;
        let carried = self.carried;
        let book = self.book;
        let sums = &mut self.sums;
        let wearer = self.intermediate.wearer;
        let max = Regen {
            hp: now.max_hp,
            mana: now.max_mana,
        };
        let (pixie_hp_amp_pct, pixie_mp_amp_pct) = crate::game::World::pixie_dust_regen_amp(
            book,
            modifiers.get(entity),
            wearer.broken,
            wearer.illusion,
            now.out_of_world || now.invulnerable,
        );
        let extra_mana_regen_amp_pct = pixie_mp_amp_pct
            + if !wearer.broken && !wearer.illusion {
                book.and_then(|b| {
                    b.slots
                        .iter()
                        .find(|s| s.id == bota_proto::AbilityId::BRILLIANCE_AURA && s.level > 0)
                        .map(|s| {
                            bota_core::ability_rank_value(
                                &rules::BRILLIANCE_AURA_MANA_REGEN_AMP_PCT,
                                usize::from(s.level - 1),
                            )
                        })
                })
                .unwrap_or(0)
            } else {
                0
            };
        let kinds = working().map(|held| held.kind);
        let regen = settled_regen(
            kind,
            carried,
            Attributes {
                strength: scaled(
                    now.attributes.strength,
                    self.intermediate.attribute_secondary_pct,
                ),
                intelligence: scaled(
                    now.attributes.intelligence,
                    self.intermediate.attribute_secondary_pct,
                ),
                ..now.attributes
            },
            max,
            kinds,
            sums.mana_regen_amp_pct + extra_mana_regen_amp_pct,
        );
        self.intermediate.extra_mana_regen_amp_pct = extra_mana_regen_amp_pct;
        self.intermediate.pixie_hp_amp_pct = pixie_hp_amp_pct;
        self.intermediate.pixie_mp_amp_pct = pixie_mp_amp_pct;
        self.intermediate.regen = regen;
    }

    fn apply_health_and_scarab_regeneration(&mut self) {
        let now = &mut self.now;
        let talent_hp_regen_tenths = self.intermediate.talent_hp_regen_tenths;
        let dragon_blood_regen_milli = self.intermediate.dragon_blood_regen_milli;
        let scarab_multiplier = self.intermediate.scarab_multiplier;
        let regen = &mut self.intermediate.regen;
        if talent_hp_regen_tenths != 0 {
            regen.hp +=
                Fixed::from_ratio(talent_hp_regen_tenths, 10 * rules::TICKS_PER_SECOND as i32);
        }
        if dragon_blood_regen_milli != 0 {
            regen.hp += Fixed::from_ratio(
                dragon_blood_regen_milli,
                1000 * rules::TICKS_PER_SECOND as i32,
            );
        }
        // Nyx Assassin's Scarab Metabolism innate: 0.35% max HP & MP regen/sec while active,
        // doubled by L25R talent and tripled while Burrowed.
        if let Some(mult) = scarab_multiplier {
            let burrow_mult = if self.working.has(EffectId::NYX_BURROW) {
                NYX_ASSASSIN_BURROW_V
                    .scarab_metabolism_multiplier
                    .first()
                    .int()
                    .max(1)
            } else {
                1
            };
            let total_mult = mult * burrow_mult;
            let hp_pct_milli =
                NYX_ASSASSIN_SCARAB_METABOLISM_V.health_regen_pct.first().0 * total_mult;
            let mp_pct_milli =
                NYX_ASSASSIN_SCARAB_METABOLISM_V.mana_regen_pct.first().0 * total_mult;
            let denom = 100_000_i64 * i64::from(rules::TICKS_PER_SECOND);
            regen.hp += Fixed {
                raw: (i64::from(now.max_hp.raw) * i64::from(hp_pct_milli) / denom) as i32,
            };
            regen.mana += Fixed {
                raw: (i64::from(now.max_mana.raw) * i64::from(mp_pct_milli) / denom) as i32,
            };
        }
    }

    fn apply_regeneration_deltas(&mut self) {
        let working = || self.working.iter();
        let pixie_mp_amp_pct = self.intermediate.pixie_mp_amp_pct;
        let regen = &mut self.intermediate.regen;
        for held in working() {
            let delta = match held.kind {
                ModifierKind::StatMod { delta, .. } | ModifierKind::Periodic { delta, .. } => delta,
                ModifierKind::Stacks {
                    stacks, per_stack, ..
                } => per_stack.scaled(stacks),
                _ => continue,
            };
            // Reactive Armor's complete per-stack regen is already included by core regen.
            if delta.hp_regen_tenths != 0 && held.kind.effect_id() != EffectId::REACTIVE_ARMOR_STACK
            {
                regen.hp += Fixed::from_ratio(
                    i32::from(delta.hp_regen_tenths),
                    10 * rules::TICKS_PER_SECOND as i32,
                );
            }
            if delta.mana_regen_tenths != 0 {
                let amount = Fixed::from_ratio(
                    i32::from(delta.mana_regen_tenths),
                    10 * rules::TICKS_PER_SECOND as i32,
                );
                regen.mana += if pixie_mp_amp_pct != 0 && amount > Fixed::ZERO {
                    scaled(amount, 100 + pixie_mp_amp_pct)
                } else {
                    amount
                };
            }
        }
    }

    fn apply_mana_and_berserker_regeneration(&mut self) {
        let now = &mut self.now;
        let carried = self.carried;
        let sums = &mut self.sums;
        let talent_mp_regen_tenths = self.intermediate.talent_mp_regen_tenths;
        let dumb_luck_mp_regen_milli = self.intermediate.dumb_luck_mp_regen_milli;
        let berserkers_hp_regen_per_tick = self.intermediate.berserkers_hp_regen_per_tick;
        let regen = &mut self.intermediate.regen;
        if talent_mp_regen_tenths != 0 || dumb_luck_mp_regen_milli != 0 {
            let mut mp = Fixed::from_ratio(
                talent_mp_regen_tenths * 100 + dumb_luck_mp_regen_milli,
                1000 * rules::TICKS_PER_SECOND as i32,
            );
            let amp_pct = carried.map_or(0, |c| c.mana_regen_amp_pct)
                + sums.mana_regen_amp_pct
                + self.intermediate.extra_mana_regen_amp_pct;
            if amp_pct != 0 && mp > Fixed::ZERO {
                mp = scaled(mp, 100 + amp_pct);
            }
            regen.mana += mp;
        }
        if berserkers_hp_regen_per_tick > Fixed::ZERO {
            regen.hp += berserkers_hp_regen_per_tick;
        }
        // Huskar's Blood Magic innate: 0 max mana and 0 mana regen (AD-ready, keyed on AbilityId).
        if self.ranks.slot(AbilityId::BLOOD_MAGIC).is_some() {
            now.max_mana = Fixed::ZERO;
            now.temp_mana = 0;
            regen.mana = Fixed::ZERO;
        }
    }

    fn clamp_armor_and_rebase_pools(&mut self) {
        let stats = &mut *self.cx.stats;
        let health = &mut *self.cx.health;
        let mana = &mut *self.cx.mana;
        let now = &mut self.now;
        let entity = self.entity;
        if let Some(floor) = now.min_armor {
            now.armor = now.armor.max(floor);
        }
        follow_pools(
            stats.get(entity).copied(),
            now,
            health.get_mut_untracked(entity),
            mana.get_mut_untracked(entity),
        );
    }

    fn apply_health_regeneration_shares(&mut self) {
        let working = || self.working.iter();
        let health = &mut *self.cx.health;
        let now = &mut self.now;
        let entity = self.entity;
        let carried = self.carried;
        let pixie_hp_amp_pct = self.intermediate.pixie_hp_amp_pct;
        let regen = &mut self.intermediate.regen;
        // A share of the missing health reads the pool as it follows the new maximum.
        if let Some(carried) = &carried {
            let hp = health.get(entity).map_or(now.max_hp, |health| health.hp);
            regen.hp += bota_core::share_regen(carried, now.max_hp, now.max_hp - hp);
        }
        if pixie_hp_amp_pct != 0 && regen.hp > Fixed::ZERO {
            regen.hp = scaled(regen.hp, 100 + pixie_hp_amp_pct);
        }
        // Io's Overcharge and Tormentor's Alleviation add milli-percent max HP regeneration per second.
        for held in working() {
            let milli_pct = if held.kind.effect_id() == EffectId::WISP_OVERCHARGE
                && let Some(crate::game::ModifierRuntime::OverchargeRegen(mp)) = held.runtime
            {
                Some(mp)
            } else if held.kind.effect_id() == EffectId::MINIBOSS_ALLEVIATION_ACTIVE {
                Some(bota_core::TORMENTOR_ALLEVIATION_REGEN_MILLI_PCT)
            } else {
                None
            };
            if let Some(milli_pct) = milli_pct {
                let per_tick_raw = (i64::from(now.max_hp.raw) * i64::from(milli_pct)
                    / (100_000 * i64::from(rules::TICKS_PER_SECOND)))
                .clamp(0, i64::from(i32::MAX)) as i32;
                regen.hp += Fixed { raw: per_tick_raw };
            }
        }
    }

    fn settle_regeneration(&mut self) {
        let now = &mut self.now;
        let book = self.book;
        let wearer = self.intermediate.wearer;
        let regen = &mut self.intermediate.regen;
        if self.sums.hp_regen_amp_pct != 0 && regen.hp > Fixed::ZERO {
            regen.hp = scaled(regen.hp, (100 + self.sums.hp_regen_amp_pct).max(0));
        }
        // Health Restoration takes its share of what is regenerated, never of
        // a loss.
        let health = super::restoration::gain(regen.hp, now);
        now.hp_regen = health.amount;
        now.hp_regen_redirect = health.redirected;
        now.mana_regen = if self.working.has(EffectId::EMPOWERED_MANA_BREAK_DEBUFF) {
            Fixed::ZERO
        } else {
            regen.mana + mad_mana_regen(&wearer, book, now.max_mana)
        };
    }

    fn settle_chilling_touch_and_presence(&mut self) {
        let mana = &mut *self.cx.mana;
        let wtf = self.cx.wtf;
        let now = &mut self.now;
        let entity = self.entity;
        let illusion = self.illusion;
        let book = self.book;
        if let (Some(book), Some(pool)) = (book, mana.get(entity))
            && !illusion
            && let Some((level, _)) = chilling_touch_autocast_ready(
                book,
                pool.mana,
                if wtf { 0 } else { now.mana_cost_rate_bp.max(1) },
            )
            && !self.working.silences
        {
            now.chilling_touch_range =
                Fixed::from_int(chilling_touch_bonus_range(Some(book), level));
            now.attack_range += now.chilling_touch_range;
        }
        now.disrupted &= !now.invulnerable && !now.out_of_world;
        now.out_of_world |= now.disrupted;
        now.invulnerable |= now.disrupted;
        now.hides |= now.disrupted;
        now.true_sight_immune |= now.disrupted;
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
    now: &Stats,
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
            now.projectile_speed.is_some(),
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
                .then(|| h.cached_radius.unwrap_or(0).max(0) as usize)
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
    crate::game::true_form_melee_stats(now, modifiers);
}

fn add_attributes(attributes: &mut Attributes, delta: bota_core::StatDelta) {
    for (attribute, value) in [
        (&mut attributes.strength, delta.str_delta),
        (&mut attributes.agility, delta.agi_delta),
        (&mut attributes.intelligence, delta.int_delta),
    ] {
        let changed = *attribute + Fixed::from_int(i32::from(value));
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
    if !broken && effect == EffectId::BLADEFORM && stacks > 0 {
        let base_agi =
            kind.attributes.agility + kind.per_level.attributes.agility * Fixed::from_int(levels);
        let hero_lvl = (levels + 1).max(1);
        let pct_milli = (2500 + 100 * hero_lvl) * i32::from(stacks);
        now.attributes.agility += base_agi * Fixed::from_ratio(pct_milli, 100_000);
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
        table: &Table<Modifiers>,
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
                for (sources, value) in resistance.iter_mut().zip(resistance_values(held)) {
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
            .any(|s| s.id == bota_proto::AbilityId::ENCHANT)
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
    hasted: bool,
    slow_keep_bp: i32,
}

impl Pace {
    fn of(on_it: Option<&Modifiers>) -> Pace {
        Pace {
            pct_bp: 0,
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
    attributes: Attributes,
    max: Regen,
    working: impl Iterator<Item = ModifierKind>,
    extra_mana_regen_amp_pct: i32,
) -> Regen {
    let mut regen = regen(
        Regen {
            hp: kind.hp_regen,
            mana: kind.mana_regen,
        },
        carried.map_or(Regen::NONE, |carried| Regen {
            hp: carried.hp_regen,
            mana: carried.mana_regen,
        }),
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
/// a unit with no stats behind it yet stands up full.
fn follow_pools(
    before: Option<Stats>,
    now: &Stats,
    health: Option<&mut Health>,
    mana: Option<&mut Mana>,
) {
    if let Some(hp) = health {
        hp.hp = before.map_or(now.max_hp, |before| {
            follow(hp.hp, before.max_hp, now.max_hp)
        });
    }
    if let Some(mp) = mana {
        mp.mana = before.map_or(now.max_mana, |before| {
            if before.max_mana == now.max_mana && now.temp_mana > 0 {
                let cap = now.max_mana + Fixed::from_int(now.temp_mana);
                mp.mana.clamp(Fixed::ZERO, cap)
            } else {
                follow(mp.mana, before.max_mana, now.max_mana)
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
    /// The pace something sets outright, as Dota's
    /// `MODIFIER_PROPERTY_MOVESPEED_ABSOLUTE`: what else changes the pace
    /// counts for nothing while it holds.
    absolute_pace: Option<i32>,
    /// Base movement speed override set by Hex (`MODIFIER_PROPERTY_MOVESPEED_BASE_OVERRIDE`).
    hex_base_speed: Option<i32>,
    /// Percent added to the main attack damage.
    damage_pct: i32,
    fractional_damage_bp: i32,
    /// Percent added to total outgoing attack damage (e.g. Counter Helix Scepter `-12%` per stack).
    outgoing_attack_pct: i32,
    /// Flat bonus attack damage: the items', the souls', the buffs'.
    bonus_damage: i32,
    /// Flat addition to the most a roll of the attack damage gives, after the percent bonuses.
    bonus_spread: i32,
    /// Basis points of Health Restoration taken off by the strongest of what
    /// attacks laid: Dota's Frost-based items do not stack, "the highest
    /// values take priority" (7.39).
    restoration_cut_bp: i32,
    /// Diminishing positive Health Restoration amplification accumulated from active modifiers.
    restoration_amp_bp: i32,
    /// Diminishing negative Health Restoration reduction accumulated from active modifiers.
    restoration_neg_bp: i32,
    /// Absolute restoration block (Ice Blast, Wraith Delay).
    restoration_blocked: bool,
    restoration_redirect_pct: i32,
    hp_regen_amp_pct: i32,
    mana_regen_amp_pct: i32,
    /// Basis points of pace lost to the strongest of what attacks laid, added to other slows.
    laid_slow_bp: i32,
    laid_attack_slow: i32,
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
            absolute_pace: None,
            hex_base_speed: None,
            damage_pct: 0,
            fractional_damage_bp: 0,
            outgoing_attack_pct: 0,
            bonus_damage: 0,
            bonus_spread: 0,
            restoration_cut_bp: 0,
            restoration_amp_bp: 0,
            restoration_neg_bp: 0,
            restoration_blocked: false,
            restoration_redirect_pct: 0,
            hp_regen_amp_pct: 0,
            mana_regen_amp_pct: 0,
            laid_slow_bp: 0,
            laid_attack_slow: 0,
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
    base_armor: Fixed,
    hero: bool,
    ranged: bool,
    illusion: bool,
    sheltered_by_fountain: bool,
    night: bool,
    hero_level: u8,
    broken: bool,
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
    now.bonus_potency_pct = kept(illusion, carried.bonus_potency_pct);
    now.debuff_amp_pct = now.debuff_amp_pct.saturating_add(carried.debuff_amp_pct);
    now.attack_magic_damage = kept(illusion, carried.attack_magic_damage);
    now.knockback_resist_bp =
        bota_core::resist_both(now.knockback_resist_bp, carried.knockback_resist_bp);
    if carried.incoming_damage_pct != 0 {
        now.damage_taken_bp =
            (i64::from(now.damage_taken_bp) * i64::from(100 + carried.incoming_damage_pct) / 100)
                .clamp(0, i32::MAX.into()) as i32;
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
    now.armor += kept(illusion, carried.armor);
    now.move_speed +=
        Fixed::from_int(carried.move_speed + carried.lace_speed + carried.flat_move_speed);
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

fn add_modifiers<'a>(
    now: &mut Stats,
    bat: &mut BatPlan,
    sums: &mut Sums,
    working: impl Iterator<Item = &'a Modifier>,
    wearer: Wearer,
    modifiers: &Table<Modifiers>,
) {
    let mut fold = ModifierFold {
        now,
        bat,
        sums,
        wearer,
        modifiers,
    };
    for held in working {
        fold.apply(held);
    }
}

struct ModifierFold<'a> {
    now: &'a mut Stats,
    bat: &'a mut BatPlan,
    sums: &'a mut Sums,
    wearer: Wearer,
    modifiers: &'a Table<Modifiers>,
}

impl ModifierFold<'_> {
    fn apply(&mut self, held: &Modifier) {
        self.sums.pace.change_bp(i32::from(held.move_speed_bp));
        let _ = self.fold_item_and_neutral_buffs(held)
            || self.fold_slows_and_control(held)
            || self.fold_intrinsic_buffs(held)
            || self.fold_channel_and_recovery_buffs(held)
            || self.fold_attack_modifiers(held)
            || self.fold_decaying_movement_and_magic_defense(held)
            || self.fold_shelter_and_vision(held)
            || self.fold_journey_and_stacks(held)
            || self.fold_item_movement_and_stealth(held)
            || self.fold_item_slows_and_haste(held)
            || self.fold_restoration_and_armlet(held)
            || self.fold_dominated_and_burns(held)
            || self.fold_venom_and_hero_effects(held)
            || self.fold_hero_guards_and_charges(held)
            || self.fold_stat_modifiers(held)
            || self.fold_stat_stacks(held)
            || self.fold_unit_states(held)
            || self.fold_last_effects(held);
    }

    fn fold_item_and_neutral_buffs(&mut self, held: &Modifier) -> bool {
        let now = &mut *self.now;
        let sums = &mut *self.sums;
        let wearer = self.wearer;
        let modifiers = self.modifiers;
        match held.kind {
            ModifierKind::Spell {
                ability: NeutralAbility::Purge,
                amount,
                ..
            } => {
                sums.pace.change(-i32::from(amount).min(100));
            }
            ModifierKind::Spell { ability, level, .. } => {
                if let Some(buff) = spell_buff(ability) {
                    add_buff(now, sums, &buff, level, wearer, false);
                }
            }
            ModifierKind::ItemBuff { amount, .. } => {
                let template = crate::game::checked_item_modifier(held.kind);
                if let Some((buff, level)) = held.kind.stat_buff_for(wearer.ranged) {
                    add_buff(
                        now,
                        sums,
                        &buff,
                        level,
                        Wearer {
                            illusion: false,
                            ..wearer
                        },
                        template.is_some_and(|template| template.debuff_immune),
                    );
                }
                if let Some(template) = template {
                    if let Some(delta) = template.delta {
                        add_stat_delta(
                            now,
                            sums,
                            delta,
                            bota_core::ModFlags::NONE,
                            Wearer {
                                illusion: false,
                                ..wearer
                            },
                        );
                    }
                    if template.flags != bota_core::ModFlags::NONE {
                        apply_presence_flags(now, sums, template.flags);
                    }
                    if template.active_damage_block.is_some() && amount > 0 {
                        bota_core::push_damage_block(
                            &mut now.damage_blocks,
                            bota_core::DamageBlock {
                                chance: Odds::ALWAYS,
                                amount,
                            },
                        );
                        now.damage_block = now.damage_blocks[0];
                    }
                    if template.temp_mana > 0 && amount > 0 {
                        now.temp_mana = now.temp_mana.saturating_add(amount);
                    }
                }
                match super::restoration::effect(held, modifiers) {
                    Some(super::restoration::Effect::Cut(pct)) => {
                        let cut_bp = pct.clamp(0, 100) * rules::NOMINAL_BP / 100;
                        sums.add_restoration_mod(-cut_bp);
                    }
                    Some(super::restoration::Effect::Redirect { pct, .. }) => {
                        sums.restoration_redirect_pct =
                            sums.restoration_redirect_pct.saturating_add(pct);
                    }
                    None => {}
                }
            }
            _ => return false,
        }
        true
    }

    fn fold_slows_and_control(&mut self, held: &Modifier) -> bool {
        let now = &mut *self.now;
        let sums = &mut *self.sums;
        let wearer = self.wearer;
        match held.kind {
            ModifierKind::Slowed { pct } => sums.pace.change(-pct.clamp(0, 100)),
            ModifierKind::Shadowraze { stacks, slow_pct } if slow_pct > 0 => {
                let slow = i32::from(stacks)
                    .saturating_mul(i32::from(slow_pct))
                    .min(100);
                sums.pace.change(-slow);
            }
            ModifierKind::Rotting {
                slow_pct,
                regen_cut_pct,
                ..
            } => {
                sums.pace.change(-i32::from(slow_pct).clamp(0, 100));
                if regen_cut_pct > 0 {
                    let cut_bp = i32::from(regen_cut_pct).clamp(0, 100) * rules::NOMINAL_BP / 100;
                    sums.add_restoration_mod(-cut_bp);
                }
            }
            ModifierKind::Swallowed { .. }
            | ModifierKind::StormboltHide
            | ModifierKind::VoodooSwitcheroo
            | ModifierKind::DeathSeekerHide
            | ModifierKind::MantaPhase
            | ModifierKind::TricksOfTheTradePhase
            | ModifierKind::StatMod {
                effect: EffectId::PHANTASM_INVULN | EffectId::INFEST,
                ..
            } => {
                now.out_of_world = true;
                now.invulnerable = true;
                now.hides = true;
                now.true_sight_immune = true;
                now.phased = true;
            }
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
                faded,
                bonus_ms_pct,
                ..
            } => {
                if faded && !wearer.broken {
                    now.hides = true;
                    if bonus_ms_pct > 0 {
                        sums.pace.change(i32::from(bonus_ms_pct));
                    }
                }
            }
            _ => return false,
        }
        true
    }

    fn fold_intrinsic_buffs(&mut self, held: &Modifier) -> bool {
        let now = &mut *self.now;
        let sums = &mut *self.sums;
        let wearer = self.wearer;
        match held.kind {
            ModifierKind::StatBuff { buff, .. } => {
                add_buff(now, sums, &buff, 1, wearer, false);
            }
            ModifierKind::Afterburner { half_ms } => {
                now.move_speed += Fixed::from_ratio(i32::from(half_ms), 2);
            }
            ModifierKind::RocketBarrage { .. } | ModifierKind::FlakCannon { .. } => {}
            ModifierKind::WrathOfGod => {
                if !wearer.broken {
                    sums.bonus_damage += kept(
                        wearer.illusion,
                        bota_core::wrath_of_god_damage(now.attributes.strength, wearer.hero_level),
                    );
                }
            }
            ModifierKind::Witchcraft => {
                if !wearer.broken {
                    sums.pace
                        .change_bp(bota_core::witchcraft_move_speed_bp(wearer.hero_level));
                }
            }
            ModifierKind::SpiritSiphon { attack_slow, .. } => {
                if attack_slow > 0 {
                    now.attack_speed -= Fixed::from_int(i32::from(attack_slow));
                }
            }
            ModifierKind::Hexed { movespeed, .. } => {
                sums.hex_base_speed = Some(
                    sums.hex_base_speed
                        .map_or(movespeed, |had| had.min(movespeed)),
                );
            }
            _ => return false,
        }
        true
    }

    fn fold_channel_and_recovery_buffs(&mut self, held: &Modifier) -> bool {
        let now = &mut *self.now;
        let sums = &mut *self.sums;
        let wearer = self.wearer;
        match held.kind {
            ModifierKind::ManaDrain { move_pct, ally } => {
                if ally {
                    sums.pace.change(move_pct.max(0));
                } else {
                    sums.pace.change(-move_pct.clamp(0, 100));
                }
            }
            ModifierKind::ManaDrainImmunity { magic_resist_pct } => {
                let pct = kept(wearer.illusion, magic_resist_pct);
                if pct != 0 {
                    let resist_bp = (pct * rules::NOMINAL_BP / 100)
                        .clamp(rules::MIN_MAGIC_RESIST_BP, rules::NOMINAL_BP);
                    add_magic_resistance(now, resist_bp, true);
                }
            }
            ModifierKind::FingerPunch { level, .. } => {
                now.projectile_speed = None;
                now.attack_range =
                    Fixed::from_int(rules::FINGER_PUNCH_ATTACK_RANGE + wearer.melee_range_bonus);
                now.move_speed += Fixed::from_int(rules::FINGER_PUNCH_BONUS_MS);
                let idx = usize::from(level).min(rules::FINGER_PUNCH_BONUS_DAMAGE.len() - 1);
                let base_punch = rules::FINGER_PUNCH_BONUS_DAMAGE[idx];
                let extra = i32::try_from(wearer.finger_kills)
                    .unwrap_or(i32::MAX)
                    .saturating_mul(wearer.finger_per_kill);
                sums.bonus_damage += kept(wearer.illusion, base_punch.saturating_add(extra));
            }
            ModifierKind::EnchantTotem { damage_pct, .. } => {
                sums.damage_pct += damage_pct;
                now.attack_range += Fixed::from_int(rules::ENCHANT_TOTEM_BONUS_RANGE);
                now.accuracy = now.accuracy.or(Odds::percent(100));
            }
            ModifierKind::BloodGrenade { .. } => {
                let slow = grenade_of(held.inflictor).map_or(0, |spec| spec.slow_pct);
                sums.pace.change(-slow);
            }
            _ => return false,
        }
        true
    }

    fn fold_attack_modifiers(&mut self, held: &Modifier) -> bool {
        let now = &mut *self.now;
        let sums = &mut *self.sums;
        let wearer = self.wearer;
        match held.kind {
            ModifierKind::Hastened { pct } | ModifierKind::Haste { pct } => {
                sums.pace.change(pct.max(0));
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
                    now.armor -= laid.armor_at(potency);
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
            ModifierKind::DesolatorSouls { damage } => {
                if sums.kill_stack_cap > 0 {
                    sums.bonus_damage +=
                        kept(wearer.illusion, damage.clamp(0, sums.kill_stack_cap));
                }
            }
            ModifierKind::LaidMagicResist { item, potency } => {
                if let Some(laid) = item_def(item).and_then(|def| def.on_attack) {
                    let cut = laid.magic_resist_cut_pct_at(potency);
                    if cut > 0 {
                        let_more_magic_through(now, cut);
                    }
                }
            }
            _ => return false,
        }
        true
    }

    fn fold_decaying_movement_and_magic_defense(&mut self, held: &Modifier) -> bool {
        let now = &mut *self.now;
        let sums = &mut *self.sums;
        match held.kind {
            ModifierKind::PurgeSlow { rate } => {
                let pct = super::item_wave_b::decaying_step_pct(
                    100,
                    rate,
                    held.ticks_left,
                    held.ticks_total,
                );
                sums.pace.change(-pct.clamp(0, 100));
            }
            ModifierKind::SuppressBuff { speed_pct, rate } => {
                now.phased = true;
                let pct = super::item_wave_b::decaying_step_pct(
                    speed_pct,
                    rate,
                    held.ticks_left,
                    held.ticks_total,
                );
                sums.pace.change(pct.max(0));
            }
            ModifierKind::MagicBroken { pct } => let_more_magic_through(now, pct),
            ModifierKind::Ethereal { pct } => {
                sums.ethereal_pct = Some(sums.ethereal_pct.map_or(pct, |had| had.max(pct)));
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
                let cut_bp = i32::from(heal_reduction_pct).clamp(0, 100) * rules::NOMINAL_BP / 100;
                sums.add_restoration_mod(-cut_bp);
            }
            _ => return false,
        }
        true
    }

    fn fold_shelter_and_vision(&mut self, held: &Modifier) -> bool {
        let now = &mut *self.now;
        let sums = &mut *self.sums;
        let wearer = self.wearer;
        match held.kind {
            ModifierKind::Guarded { armor, .. } => {
                now.armor += kept(wearer.illusion, Fixed::from_int(armor));
            }
            ModifierKind::Inspired {
                magic_resist_pct, ..
            } => {
                let pct = kept(wearer.illusion, magic_resist_pct);
                if pct != 0 {
                    let resist_bp = (pct * rules::NOMINAL_BP / 100)
                        .clamp(rules::MIN_MAGIC_RESIST_BP, rules::NOMINAL_BP);
                    now.magic_resist_bp = bota_core::resist_both(now.magic_resist_bp, resist_bp);
                }
            }
            ModifierKind::Shielded => now.invulnerable = true,
            // The Rejuvenation Aura's buff (modifier_fountain_aura_buff)
            // makes a unit whose row says so invulnerable and moves it at an
            // absolute pace, as Dota's courier at its fountain.
            ModifierKind::Fountain { .. } if wearer.sheltered_by_fountain => {
                now.invulnerable = true;
                sums.absolute_pace = Some(rules::COURIER_FOUNTAIN_SPEED);
            }
            ModifierKind::Phased => now.phased = true,
            ModifierKind::Flying => {
                now.flies = true;
                now.flying_vision = true;
            }
            ModifierKind::FountainInvulnerable => now.invulnerable = true,
            ModifierKind::FountainPassive => {
                now.accuracy = now.accuracy.or(Odds::percent(rules::FOUNTAIN_ACCURACY_PCT));
            }
            ModifierKind::Fortified => now.glyph = true,
            // An Amplify Damage Rune: more main attack damage, and spells
            // that deal more, added to every other source of either.
            ModifierKind::RuneAmplifyDamage => {
                sums.damage_pct += kept(wearer.illusion, AMPLIFY_DAMAGE_PCT);
                now.magic_amp_bp += AMPLIFY_SPELL_AMP_BP;
                now.pure_amp_bp += AMPLIFY_SPELL_AMP_BP;
            }
            // An Invisibility Rune hides its wearer once it has faded.
            ModifierKind::RuneInvisibility => {
                let faded = held
                    .ticks_total
                    .zip(held.ticks_left)
                    .is_some_and(|(total, left)| {
                        total.saturating_sub(left) >= INVISIBILITY_FADE_TICKS
                    });
                now.hides |= faded;
            }
            ModifierKind::RuneDisguise => {
                now.hides = true;
                now.true_sight_immune = true;
            }
            ModifierKind::LastWord { side, .. } => {
                now.vision_grant = Some((side, Fixed::from_int(300)));
            }
            ModifierKind::VisionGrant { side, day, night } => {
                let radius = if wearer.night { night } else { day };
                now.vision_grant = Some((side, Fixed::from_int(radius)));
            }
            _ => return false,
        }
        true
    }

    fn fold_journey_and_stacks(&mut self, held: &Modifier) -> bool {
        let now = &mut *self.now;
        let sums = &mut *self.sums;
        let wearer = self.wearer;
        match held.kind {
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
                let cur = bota_core::shadow_strike_slow_pct(i32::from(slow_pct), left, total);
                sums.pace.change(-cur);
            }
            ModifierKind::BattleHunger {
                slow_pct,
                facing_away,
                ..
            } => {
                if facing_away {
                    sums.pace.change(-i32::from(slow_pct));
                }
            }
            ModifierKind::CounterHelixDamageReduction { stacks } => {
                sums.outgoing_attack_pct -=
                    i32::from(stacks) * rules::COUNTER_HELIX_SCEPTER_DAMAGE_REDUCTION_PCT;
            }
            ModifierKind::Counter {
                effect: EffectId::CULLING_BLADE_PERMANENT,
                count,
            } => {
                now.armor += kept(
                    wearer.illusion,
                    bota_core::culling_blade_armor_bonus(count, wearer.culling_level),
                );
            }
            ModifierKind::Counter {
                effect: EffectId::DUEL_DAMAGE_BOOST,
                count,
            } => {
                if !wearer.illusion {
                    sums.bonus_damage += count.min(i32::MAX as u32) as i32;
                }
            }
            ModifierKind::Counter {
                effect: EffectId::ALCHEMIST_SCEPTER_SYNTH,
                count,
            } => {
                if !wearer.illusion && !wearer.broken {
                    let per = ALCHEMIST_GOBLINS_GREED_V.scepter_bonus_damage.first().int();
                    sums.bonus_damage += per.saturating_mul(count.min(100) as i32);
                }
            }
            _ => return false,
        }
        true
    }

    fn fold_item_movement_and_stealth(&mut self, held: &Modifier) -> bool {
        let now = &mut *self.now;
        let sums = &mut *self.sums;
        match held.kind {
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
            ModifierKind::HurricanePikeRange { bonus_as, .. } => {
                now.attack_speed += Fixed::from_int(bonus_as);
            }
            ModifierKind::Cyclone { movable_speed, .. } => {
                now.cyclone = true;
                now.invulnerable = true;
                now.phased = true;
                if movable_speed > 0 {
                    sums.absolute_pace = Some(movable_speed);
                }
            }
            ModifierKind::ItemInvis {
                fade_left,
                move_pct,
                phased,
                ..
            } => {
                if fade_left == 0 {
                    now.hides = true;
                    if phased {
                        now.phased = true;
                    }
                }
                if move_pct != 0 {
                    sums.pace.change(move_pct);
                }
            }
            ModifierKind::DustRevealed { slow_pct } => {
                if slow_pct != 0 {
                    sums.dust_slow_pct = sums.dust_slow_pct.max(slow_pct);
                }
            }
            ModifierKind::SmokeOfDeceit { move_pct, .. } => {
                now.hides = true;
                now.true_sight_immune = true;
                if move_pct != 0 {
                    sums.pace.change(move_pct);
                }
            }
            _ => return false,
        }
        true
    }

    fn fold_item_slows_and_haste(&mut self, held: &Modifier) -> bool {
        let now = &mut *self.now;
        let sums = &mut *self.sums;
        match held.kind {
            ModifierKind::CaduceusSlow { slow_pct, .. } => {
                sums.pace.change(-slow_pct);
            }
            ModifierKind::EchoSabreSlow {
                slow_pct,
                attack_slow,
            } => {
                sums.pace.change(-slow_pct);
                now.attack_speed -= Fixed::from_int(attack_slow);
            }
            ModifierKind::CaduceusHaste { move_pct } => {
                sums.pace.change(move_pct);
            }
            _ => return false,
        }
        true
    }

    fn fold_restoration_and_armlet(&mut self, held: &Modifier) -> bool {
        let now = &mut *self.now;
        let sums = &mut *self.sums;
        let wearer = self.wearer;
        match held.kind {
            ModifierKind::SoulDamage {
                restoration_cut_pct,
                ..
            } => {
                if restoration_cut_pct > 0 {
                    let cut = i32::from(restoration_cut_pct).clamp(0, 100) * 100;
                    sums.add_restoration_mod(-cut);
                }
            }
            ModifierKind::HealAmpBuff { amp_pct, .. } => {
                now.incoming_heal_bp = scale_restoration(now.incoming_heal_bp, amp_pct * 100);
            }
            ModifierKind::BloodslingerDebuff {
                slow_min_pct,
                slow_max_pct,
                total_ticks,
                ..
            } => {
                let min_s = i32::from(slow_min_pct);
                let max_s = i32::from(slow_max_pct);
                let total = i32::from(total_ticks).max(1);
                let left = (held.ticks_left.unwrap_or(0) as i32).clamp(0, total);
                let slow = min_s + (max_s - min_s) * left / total;
                sums.pace.change(-slow);
            }
            ModifierKind::ConsecratedSpeed { move_pct } => {
                if move_pct > 0 {
                    sums.pace.change(i32::from(move_pct));
                }
            }
            ModifierKind::ConsecratedBarrier { .. } => {}
            ModifierKind::UnholyStrength { item, .. } => {
                if let Some(def) = item_def(item) {
                    let dmg = def.value_int("unholy_bonus_damage");
                    let arm = def.value_int("unholy_bonus_armor");
                    sums.bonus_damage += kept(wearer.illusion, dmg);
                    now.armor += kept(wearer.illusion, Fixed::from_int(arm));
                    if item == bota_proto::ItemId::BERSERKERS_SABATONS {
                        now.phased = true;
                        let ms_pct = if wearer.ranged {
                            def.value_int("phase_movement_speed_range")
                        } else {
                            def.value_int("phase_movement_speed")
                        };
                        sums.pace.change(ms_pct);
                    }
                }
            }
            _ => return false,
        }
        true
    }

    fn fold_dominated_and_burns(&mut self, held: &Modifier) -> bool {
        let now = &mut *self.now;
        let sums = &mut *self.sums;
        let wearer = self.wearer;
        match held.kind {
            ModifierKind::Dominated { overlord } => {
                let item = if overlord {
                    bota_proto::ItemId::HELM_OF_THE_OVERLORD
                } else {
                    bota_proto::ItemId::HELM_OF_THE_DOMINATOR
                };
                if let Some(def) = item_def(item) {
                    let min_hp = Fixed::from_int(def.value_int("health_min"));
                    if now.max_hp < min_hp {
                        now.max_hp = min_hp;
                    }
                    let base_ms = Fixed::from_int(def.value_int("speed_base"));
                    if now.move_speed < base_ms {
                        now.move_speed = base_ms;
                    }
                    sums.bonus_damage += def.value_int("creep_bonus_damage");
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
            | ModifierKind::StarforgeFrostfireBurn { slow_pct, .. } => {
                if slow_pct > 0 {
                    sums.pace.change(-i32::from(slow_pct));
                }
            }
            ModifierKind::Counter {
                effect: EffectId::TIDEHUNTER_LEVIATHANS_CATCH,
                count,
            } => {
                if !wearer.illusion {
                    let (hp, range, _) = bota_core::leviathans_catch_bonuses(count);
                    now.max_hp += Fixed::from_int(hp);
                    now.attack_range += Fixed::from_int(range);
                }
            }
            _ => return false,
        }
        true
    }

    fn fold_venom_and_hero_effects(&mut self, held: &Modifier) -> bool {
        let now = &mut *self.now;
        let sums = &mut *self.sums;
        match held.kind {
            ModifierKind::ViperPoisonAttack {
                stacks,
                slow_milli,
                magic_resist_pct,
                armor_shred,
                ..
            } => {
                let s = i32::from(stacks);
                sums.pace.change(-(slow_milli * s / 1000));
                let mr = i32::from(magic_resist_pct) * s;
                if mr > 0 {
                    let_more_magic_through(now, mr);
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
                let ms = bota_core::viper_strike_slow(i32::from(move_slow_pct), left, total);
                let as_slow = bota_core::viper_strike_slow(i32::from(attack_slow), left, total);
                sums.pace.change(-ms);
                now.attack_speed -= Fixed::from_int(as_slow);
            }
            _ => return false,
        }
        true
    }

    fn fold_hero_guards_and_charges(&mut self, held: &Modifier) -> bool {
        let wearer = self.wearer;
        let now = &mut *self.now;
        let sums = &mut *self.sums;
        match held.kind {
            ModifierKind::ShadowDance { bonus_as } => {
                now.hides = true;
                now.true_sight_immune = true;
                now.attack_speed += Fixed::from_int(i32::from(bonus_as));
            }
            ModifierKind::Counter {
                effect: EffectId::EYE_OF_THE_STORM_ARMOR,
                count,
            } => {
                let stacks = i32::try_from(count).unwrap_or(i32::MAX);
                now.armor -=
                    Fixed::from_int(stacks.saturating_mul(rules::EYE_OF_THE_STORM_ARMOR_REDUCTION));
            }
            ModifierKind::UnstableCurrent => {
                if !wearer.broken {
                    sums.pace
                        .change(bota_core::unstable_current_move_pct(wearer.hero_level));
                }
            }
            ModifierKind::FreezingField { scepter: true, .. } => {
                sums.pace.change(
                    rules::FREEZING_FIELD_SELF_SLOW_VALUE
                        .talented(0, |k| k == "special_bonus_scepter")
                        .int(),
                );
            }
            ModifierKind::AstralStepMark { slow_pct, .. } => {
                sums.pace.change(-i32::from(slow_pct));
            }
            _ => return false,
        }
        true
    }

    fn fold_stat_modifiers(&mut self, held: &Modifier) -> bool {
        let now = &mut *self.now;
        let sums = &mut *self.sums;
        let wearer = self.wearer;
        match held.kind {
            ModifierKind::StatMod {
                effect,
                delta,
                flags,
                ..
            } => {
                self.add_stat_modifier(held, effect, delta, flags);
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
                if effect == EffectId::BANE_ENFEEBLE {
                    sums.outgoing_attack_pct += i32::from(std::mem::take(&mut delta.damage_pct));
                }
                add_stat_delta(now, sums, delta, flags, wearer);
            }
            _ => return false,
        }
        true
    }

    fn fold_stat_stacks(&mut self, held: &Modifier) -> bool {
        let now = &mut *self.now;
        let sums = &mut *self.sums;
        let wearer = self.wearer;
        match held.kind {
            ModifierKind::Stacks {
                effect,
                stacks,
                per_stack,
                ..
            } => {
                if !(matches!(
                    effect,
                    EffectId::BLADEFORM | EffectId::LINA_FIERY_SOUL | EffectId::BRISTLEBACK_WARPATH
                ) && wearer.broken)
                {
                    let mut scaled = per_stack.scaled(stacks);
                    if effect == EffectId::BRISTLEBACK_VISCOUS_NASAL_GOO && stacks > 0 {
                        // Base armor equals armor_per_stack (1/2/3/4); base move slow is 12%.
                        scaled.armor_tenths =
                            scaled.armor_tenths.saturating_add(per_stack.armor_tenths);
                        scaled.move_speed_pct = scaled.move_speed_pct.saturating_sub(12);
                    }
                    add_stat_delta(now, sums, scaled, bota_core::ModFlags::NONE, wearer);
                }
                if effect == EffectId::OVERPOWER && stacks > 0 {
                    let bonus_as = URSA_OVERPOWER_V.attack_speed_bonus_pct.first().int();
                    now.attack_speed += Fixed::from_int(bonus_as);
                }
                if effect == EffectId::ELECTRIC_RAVE && stacks > 0 {
                    let bonus_as = STORM_SPIRIT_OVERLOAD_V
                        .shard_attack_speed_bonus
                        .value
                        .talented(0, |k| k == "special_bonus_shard")
                        .int();
                    now.attack_speed += Fixed::from_int(bonus_as);
                }
            }
            _ => return false,
        }
        true
    }

    fn fold_unit_states(&mut self, held: &Modifier) -> bool {
        let now = &mut *self.now;
        let sums = &mut *self.sums;
        let wearer = self.wearer;
        match held.kind {
            ModifierKind::BoneGuardSummon { respawn_ticks, .. } => {
                if respawn_ticks > 0 {
                    now.out_of_world = true;
                    now.invulnerable = true;
                    now.hides = true;
                    now.true_sight_immune = true;
                    now.phased = true;
                }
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
                    let resist_bp = 80 * rules::NOMINAL_BP / 100;
                    add_magic_resistance(now, resist_bp, true);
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
            _ => return false,
        }
        true
    }

    fn fold_last_effects(&mut self, held: &Modifier) -> bool {
        let now = &mut *self.now;
        let sums = &mut *self.sums;
        match held.kind {
            ModifierKind::BoneChill {
                stacks, slow_pct, ..
            } => {
                if stacks > 0 && slow_pct > 0 {
                    let total = (i32::from(stacks) * i32::from(slow_pct)).min(100);
                    sums.pace.change(-total);
                }
            }
            ModifierKind::ColdFeet { slow_pct, .. } => {
                if slow_pct > 0 {
                    sums.pace.change(-i32::from(slow_pct));
                }
            }
            ModifierKind::IceBlast { .. } => {
                sums.restoration_blocked = true;
            }
            ModifierKind::ThunderStrike { .. } => {}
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
            _ => return false,
        }
        true
    }

    fn add_stat_modifier(
        &mut self,
        held: &Modifier,
        effect: EffectId,
        mut delta: bota_core::StatDelta,
        flags: bota_core::ModFlags,
    ) {
        let now = &mut *self.now;
        let sums = &mut *self.sums;
        let wearer = self.wearer;
        if effect == EffectId::SHADOW_DEMON_DISRUPTION {
            if flags.has(bota_core::ModFlags::STUNNED) {
                now.disrupted = true;
            } else if wearer.illusion {
                // Disruption adds to the copy's base damage.
                now.damage += i32::from(std::mem::take(&mut delta.damage));
            }
        }
        if effect == EffectId::PUGNA_DECREPIFY {
            let amp = -i32::from(delta.magic_resist_pct);
            sums.ethereal_pct = Some(sums.ethereal_pct.map_or(amp, |had| had.max(amp)));
            delta.magic_resist_pct = 0;
        } else if effect == EffectId::PUGNA_DECREPIFY_ALLY {
            sums.ethereal_pct = Some(sums.ethereal_pct.unwrap_or(0));
        }
        if effect == EffectId::MOONLIGHT_SHADOW {
            let bonus =
                i32::from(std::mem::take(&mut delta.outgoing_damage_pct)) * rules::NOMINAL_BP / 100;
            now.physical_amp_bp += bonus;
            now.magic_amp_bp += bonus;
            now.pure_amp_bp += bonus;
        }
        if effect == EffectId::TIME_DILATION_SELFBUFF {
            let left = held.ticks_left.unwrap_or(0) as i32;
            let total = held.ticks_total.unwrap_or(1).max(1) as i32;
            delta.move_speed_pct = (i32::from(delta.move_speed_pct) * left / total) as i16;
            delta.attack_speed = (i32::from(delta.attack_speed) * left / total) as i16;
        }
        if effect == EffectId::FIREFLY
            && let (Some(left), Some(total)) = (held.ticks_left, held.ticks_total)
        {
            delta.move_speed_pct = (i32::from(delta.move_speed_pct)
                * total.saturating_sub(left) as i32
                / total.max(1) as i32) as i16;
        }
        self.add_stat_modifier_presence(effect, delta, flags);
    }

    fn add_stat_modifier_presence(
        &mut self,
        effect: EffectId,
        delta: bota_core::StatDelta,
        flags: bota_core::ModFlags,
    ) {
        let now = &mut *self.now;
        let sums = &mut *self.sums;
        let wearer = self.wearer;
        let bat = &mut *self.bat;
        if matches!(
            effect,
            EffectId::TOMBSTONE_BUNKER
                | EffectId::PHASE_SHIFT
                | EffectId::DISSIMILATE_PHASE
                | EffectId::DOPPELGANGER_PHASE
                | EffectId::SUPERNOVA_HIDING
        ) {
            now.out_of_world = true;
            now.invulnerable = true;
            now.hides = true;
            now.true_sight_immune = true;
            now.phased |= effect == EffectId::TOMBSTONE_BUNKER;
        } else if effect == EffectId::SLEIGHT_OF_FIST_CASTER {
            now.invulnerable = true;
            now.hides = true;
            now.true_sight_immune = true;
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
        if effect == EffectId::MOMENT_OF_COURAGE_LIFESTEAL {
            now.attack_speed += Fixed::from_int(1000);
        } else if matches!(
            effect,
            EffectId::TUSK_SNOWBALL_MOVEMENT | EffectId::SNAPFIRE_GOBBLE_UP_UNIT
        ) {
            now.out_of_world = true;
            now.hides = true;
            now.phased = true;
        } else if effect == EffectId::SNAPFIRE_LIL_SHREDDER_BUFF {
            bat.override_base = Some(1000);
        }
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
    modifiers: &Table<Modifiers>,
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
    now.move_speed += Fixed::from_int(of(Stat::MoveFlat));
    let restoration_cut = of(Stat::RestorationCutPct).clamp(0, 100);
    if restoration_cut != 0 {
        sums.add_restoration_mod(-(restoration_cut * rules::NOMINAL_BP / 100));
    }
    let restoration_amp = of(Stat::RestorationAmpPct);
    if restoration_amp != 0 {
        sums.add_restoration_mod(restoration_amp * rules::NOMINAL_BP / 100);
    }
    now.armor += kept(wearer.illusion, Fixed::from_int(of(Stat::Armor)));
    now.armor += kept(
        wearer.illusion,
        wearer.base_armor * Fixed::from_ratio(of(Stat::BaseArmorPct), 100),
    );
    let resist = kept(
        wearer.illusion,
        of(if wearer.hero {
            Stat::MagicResistPct
        } else {
            Stat::MagicResistCreepPct
        }),
    );
    if resist != 0 {
        let resist_bp =
            (resist * rules::NOMINAL_BP / 100).clamp(rules::MIN_MAGIC_RESIST_BP, rules::NOMINAL_BP);
        add_magic_resistance(now, resist_bp, immunity);
    }
    sums.damage_pct += kept(wearer.illusion, of(Stat::DamagePct));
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
    now.damage_taken_bp =
        (i64::from(now.damage_taken_bp) * i64::from(100 + of(Stat::IncomingDamagePct)) / 100)
            .clamp(0, i32::MAX.into()) as i32;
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

fn apply_wave_modifiers<'a>(
    now: &mut Stats,
    bat: &mut BatPlan,
    working: impl Iterator<Item = &'a Modifier>,
    entity: Entity,
    abilities: &Table<AbilityBook>,
    teams: &Table<bota_proto::Team>,
) {
    let mut asleep = false;
    for held in working {
        match held.kind.effect_id() {
            EffectId::SONG_OF_THE_SIREN => asleep = true,
            EffectId::NAGA_EELSKIN => {
                let milli_pct = held.cached_radius.unwrap_or(0).clamp(0, 100_000) as u32;
                now.evasion = now
                    .evasion
                    .or(Odds::parts(milli_pct * (Odds::WHOLE / 100_000)));
            }
            EffectId::INK_TRAIL_DEBUFF => {
                if let Some(&side) = held.source.and_then(|s| teams.get(s)) {
                    now.pack_hunter_reveal.add(side);
                }
            }
            EffectId::PACK_HUNTER_MARKED => {
                if let ModifierKind::PackHunterMark { side, .. } = held.kind {
                    now.pack_hunter_reveal.add(side);
                }
            }
            EffectId::LYCAN_WOLF => {
                if let Some(source) = held.source {
                    bat.lycan_cuts += usize::from(lycan_bat_talent(abilities.get(source)));
                }
            }
            EffectId::CURIOSITY => {
                if let ModifierKind::Stacks { stacks, .. } = held.kind {
                    let book = abilities.get(entity);
                    let (damage, aoe, amp_milli) =
                        super::rubick_curiosity::curiosity_bonuses(stacks, book);
                    now.damage += damage;
                    now.aoe_bonus += aoe;
                    now.debuff_amp_pct += amp_milli / 1000;
                }
            }
            _ => {}
        }
    }
    if abilities.get(entity).is_some_and(|book| {
        book.slots
            .iter()
            .any(|slot| slot.id == bota_proto::AbilityId::SUMMON_WOLVES)
    }) {
        bat.lycan_cuts += usize::from(lycan_bat_talent(abilities.get(entity)));
    }
    now.song_sleep_only = asleep && !now.invulnerable && !now.out_of_world;
    now.invulnerable |= asleep;
}

fn lycan_bat_talent(abilities: Option<&AbilityBook>) -> bool {
    abilities.is_some_and(|book| book.has_talent_key("special_bonus_unique_lycan_2"))
}

fn add_stat_delta(
    now: &mut Stats,
    sums: &mut Sums,
    delta: bota_core::StatDelta,
    flags: bota_core::ModFlags,
    wearer: Wearer,
) {
    if delta.move_speed != 0 {
        now.move_speed += Fixed::from_int(i32::from(delta.move_speed));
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
        sums.damage_pct += kept(wearer.illusion, i32::from(delta.damage_pct));
    }
    if delta.armor_tenths != 0 {
        now.armor += kept(
            wearer.illusion,
            Fixed::from_ratio(i32::from(delta.armor_tenths), 10),
        );
    }
    if delta.magic_resist_pct > 0 {
        let pct = kept(wearer.illusion, i32::from(delta.magic_resist_pct));
        if pct != 0 {
            let resist_bp = (pct * rules::NOMINAL_BP / 100)
                .clamp(rules::MIN_MAGIC_RESIST_BP, rules::NOMINAL_BP);
            add_magic_resistance(
                now,
                resist_bp,
                flags.has(bota_core::ModFlags::DEBUFF_IMMUNE),
            );
        }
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
    add_damage_and_healing_delta(now, sums, delta);
    apply_presence_flags(now, sums, flags);
}

fn add_damage_and_healing_delta(now: &mut Stats, sums: &mut Sums, delta: bota_core::StatDelta) {
    let incoming_bp = i32::from(delta.incoming_damage_pct) * 100 + delta.incoming_damage_bp;
    if incoming_bp != 0 {
        now.damage_taken_bp = (i64::from(now.damage_taken_bp)
            * i64::from(rules::NOMINAL_BP + incoming_bp)
            / i64::from(rules::NOMINAL_BP))
        .clamp(0, i32::MAX.into()) as i32;
    }
    sums.outgoing_attack_pct += i32::from(delta.outgoing_damage_pct);
    if delta.heal_amp_pct != 0 {
        sums.add_restoration_mod(i32::from(delta.heal_amp_pct) * rules::NOMINAL_BP / 100);
    }
    if delta.hp_regen_amp_pct != 0 {
        sums.hp_regen_amp_pct += i32::from(delta.hp_regen_amp_pct);
    }
}

fn apply_presence_flags(now: &mut Stats, sums: &mut Sums, flags: bota_core::ModFlags) {
    if flags.has(bota_core::ModFlags::TREE_WALKING) {
        now.tree_walking = true;
    }
    if flags.has(bota_core::ModFlags::PHASED) {
        now.phased = true;
    }
    if flags.has(bota_core::ModFlags::INVULNERABLE) {
        now.invulnerable = true;
    }
    if flags.has(bota_core::ModFlags::ETHEREAL) {
        sums.ethereal_pct = Some(sums.ethereal_pct.map_or(40, |had| had.max(40)));
    }
    if flags.has(bota_core::ModFlags::INVISIBLE) {
        now.hides = true;
    }
    if flags.has(bota_core::ModFlags::TRUE_SIGHT_IMMUNE) {
        now.true_sight_immune = true;
    }
    if flags.has(bota_core::ModFlags::TRUE_STRIKE) {
        now.accuracy = now.accuracy.or(Odds::percent(100));
    }
    if flags.has(bota_core::ModFlags::FLIES) {
        now.flies = true;
    }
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
            now.hides = true;
            now.true_sight_immune = true;
        }
        now.phased = true;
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
    now.armor = sat_fixed_add(now.armor, agility_armor(has));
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
    magic_taken_pct: 0,
    spell_amp_taken_pct: 0,
    damage_return_pct: 0,
    true_strike_taken: false,
    attack_proc_hero_magic: 0,
    attack_proc_creep_magic: 0,
    temp_mana: 0,
    damage_taken_bp: rules::NOMINAL_BP,
    restoration_bp: rules::NOMINAL_BP,
    outgoing_heal_bp: rules::NOMINAL_BP,
    outgoing_ally_heal_amp_bp: 0,
    incoming_heal_bp: rules::NOMINAL_BP,
    restoration_redirect_bp: 0,
    illusion_attack_taken_bp: rules::NOMINAL_BP,
    slow_resist_bp: 0,
    accuracy: Odds::NEVER,
    move_speed: Fixed::ZERO,
    turn_rate: 0,
    vision: Fixed::ZERO,
    true_sight: Fixed::ZERO,
    hides: false,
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
    disrupted: false,
    cyclone: false,
    invulnerable: false,
    song_sleep_only: false,
    pack_hunter_reveal: crate::game::Visibility::NONE,
    spell_immune: false,
    aoe_bonus: 0,
    aoe_pct: 0,
    bonus_gpm: 0,
    bonus_potency_pct: 0,
    attack_magic_damage: 0,
    knockback_resist_bp: 0,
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
    let reduction_bp =
        (-pct * rules::NOMINAL_BP / 100).clamp(rules::MIN_MAGIC_RESIST_BP, rules::NOMINAL_BP);
    now.magic_resist_bp = bota_core::resist_both(now.magic_resist_bp, reduction_bp)
        .clamp(rules::MIN_MAGIC_RESIST_BP, rules::NOMINAL_BP);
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
    pct: i32,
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
    let pace = scaled_bp(flat, (rules::NOMINAL_BP + pct).max(0)).max(minimum);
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

    fn add(&mut self, percent: i32) {
        if percent != 0 {
            self.values[self.count] = percent.clamp(-100, 100) as i16;
            self.count += 1;
        }
    }

    fn keep(mut self) -> i32 {
        let values = &mut self.values[..self.count];
        values.sort_unstable();
        let scale = 1u128 << 64;
        let keep = values.iter().fold(scale, |keep, &pct| {
            keep * u128::from((100i32 - i32::from(pct)).max(0) as u32) / 100
        });
        ((keep * rules::NOMINAL_BP as u128 + scale / 2) / scale) as i32
    }
}

fn resistance_values(held: &Modifier) -> [i32; 3] {
    match held.kind {
        ModifierKind::Spell { .. }
        | ModifierKind::ItemBuff { .. }
        | ModifierKind::StatBuff { .. } => {
            let stats = [
                Stat::SlowResistPct,
                Stat::StatusResistPct,
                Stat::IllusionAttackReductionPct,
            ];
            held.kind.stat_buff().map_or([0; 3], |(buff, level)| {
                stats.map(|stat| buff.get(stat, level))
            })
        }
        ModifierKind::Journey { ability, .. } => [
            bota_core::migration_of(ability).map_or(0, |policy| policy.slow_resist_pct),
            0,
            0,
        ],
        ModifierKind::StatMod { effect, delta, .. } => {
            let slow = if effect == EffectId::LARGO_DOUBLE_TIME_SLOWRES {
                LARGO_SONG_DOUBLE_TIME_V
                    .slow_resistance
                    .at(held.cached_radius.unwrap_or(0).clamp(0, 2) as usize)
                    .int()
            } else {
                0
            };
            [slow, i32::from(delta.status_resist_pct), 0]
        }
        ModifierKind::Periodic { delta, .. } => [0, i32::from(delta.status_resist_pct), 0],
        ModifierKind::Stacks {
            effect,
            stacks,
            per_stack,
            ..
        } => {
            let slow = if effect == EffectId::OVERPOWER && stacks > 0 {
                URSA_OVERPOWER_V.slow_resist.first().int()
            } else {
                0
            };
            [
                slow,
                i32::from(per_stack.scaled(stacks).status_resist_pct),
                0,
            ]
        }
        _ => [0; 3],
    }
}

fn tailwind_speed_cap(has_tailwind: bool, book: Option<&AbilityBook>) -> i32 {
    if !has_tailwind {
        return rules::MAX_MOVE_SPEED;
    }
    WINDRUNNER_TAILWIND_V
        .max_movespeed
        .value
        .talented(0, |key| {
            book.is_some_and(|book| {
                (0..TalentSlot::COUNT).any(|idx| {
                    let slot = TalentSlot(idx);
                    book.talents.has(slot) && book.talent_key(slot) == Some(key)
                })
            })
        })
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
    let value = TECHIES_MUTUALLY_ASSURED_DESTRUCTION_V
        .bonus_mana_as_mana_regen
        .value;
    let mut pct_milli = value.first().0;
    for &(_, bonus) in value.bonuses {
        if let bota_core::Bonus::HeroLevels { add, every } = bonus
            && every > 0
        {
            pct_milli += add.0 * i32::from(wearer.hero_level / every);
        }
    }
    Fixed {
        raw: (i64::from(max_mana.raw) * i64::from(pct_milli)
            / (100_000 * i64::from(rules::TICKS_PER_SECOND)))
        .max(0) as i32,
    }
}
