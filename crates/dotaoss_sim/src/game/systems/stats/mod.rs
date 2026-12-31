//! Working out what each entity fights by, from scratch, every tick.

use dotaoss_core::heroes::alchemist::data::{
    ALCHEMIST_CHEMICAL_RAGE_V, ALCHEMIST_CORROSIVE_WEAPONRY_V,
};
use dotaoss_core::heroes::antimage::data::ANTIMAGE_COUNTERSPELL_V as CS_V;
use dotaoss_core::heroes::batrider::data::BATRIDER_STICKY_NAPALM_V;
use dotaoss_core::heroes::beastmaster::data::{
    BEASTMASTER_INNER_BEAST_V, SPECIAL_BONUS_UNIQUE_BEASTMASTER_5_V,
    SPECIAL_BONUS_UNIQUE_BEASTMASTER_6_V,
};
use dotaoss_core::heroes::brewmaster::data::BREWMASTER_LIQUID_COURAGE;
use dotaoss_core::heroes::centaur::data::CENTAUR_HORSEPOWER_V as HORSEPOWER_V;
use dotaoss_core::heroes::dark_seer::data::DARK_SEER_AGGRANDIZE_V as AGGRANDIZE_V;
use dotaoss_core::heroes::dragon_knight::data::{
    DRAGON_KNIGHT_DRAGON_BLOOD_V, DRAGON_KNIGHT_WYRMS_WRATH_V,
};
use dotaoss_core::heroes::earth_spirit::data::EARTH_SPIRIT_STONE_CALLER_V;
use dotaoss_core::heroes::elder_titan::data::ELDER_TITAN_MOMENTUM_V;
use dotaoss_core::heroes::huskar::data::HUSKAR_BERSERKERS_BLOOD_V as BERSERKERS_BLOOD_V;
use dotaoss_core::heroes::huskar::stats::berserkers_blood;
use dotaoss_core::heroes::keeper_of_the_light::data::KEEPER_OF_THE_LIGHT_SPIRIT_FORM_V;
use dotaoss_core::heroes::leshrac::data::LESHRAC_DEFILEMENT_V as DEFILEMENT_V;
use dotaoss_core::heroes::life_stealer::stats::ghoul_frenzy_attack_speed;
use dotaoss_core::heroes::luna::data::LUNA_LUNAR_BLESSING_V;
use dotaoss_core::heroes::magnataur::data::{MAGNATAUR_EMPOWER_V, MAGNATAUR_SOLID_CORE_V};
use dotaoss_core::heroes::marci::data::MARCI_BODYGUARD_V;
use dotaoss_core::heroes::medusa::data::MEDUSA_STONE_GAZE_V;
use dotaoss_core::heroes::night_stalker::data::NIGHT_STALKER_HUNTER_IN_THE_NIGHT_V as HUNTER_IN_THE_NIGHT_V;
use dotaoss_core::heroes::nyx_assassin::data::{
    NYX_ASSASSIN_BURROW_V, NYX_ASSASSIN_SCARAB_METABOLISM_V,
};
use dotaoss_core::heroes::obsidian_destroyer::data::{
    OBSIDIAN_DESTROYER_EQUILIBRIUM_V, OBSIDIAN_DESTROYER_OBJURGATION_V,
};
use dotaoss_core::heroes::ogre_magi::data::OGRE_MAGI_DUMB_LUCK_V as DUMB_LUCK_V;
use dotaoss_core::heroes::oracle::data::ORACLE_DIVINERS_DECK_V;
use dotaoss_core::heroes::phantom_assassin::data::PHANTOM_ASSASSIN_IMMATERIAL_V as IMMAT_V;
use dotaoss_core::heroes::primal_beast::data::PRIMAL_BEAST_COLOSSAL_V as COLOSSAL_V;
use dotaoss_core::heroes::pugna::data::PUGNA_OBLIVION_SAVANT_V;
use dotaoss_core::heroes::rattletrap::data::{RATTLETRAP_JETPACK_V, RATTLETRAP_OVERCLOCKING_V};
use dotaoss_core::heroes::shadow_fiend::stats::feasting;
use dotaoss_core::heroes::techies::data::TECHIES_MUTUALLY_ASSURED_DESTRUCTION_V;
use dotaoss_core::heroes::templar_assassin::data::TEMPLAR_ASSASSIN_PSI_BLADES_V;
use dotaoss_core::heroes::terrorblade::data::TERRORBLADE_METAMORPHOSIS_V;
use dotaoss_core::heroes::tinker::data::TINKER_WARP_GRENADE_V;
use dotaoss_core::heroes::tiny::data::{TINY_GROW_V, TINY_INSURMOUNTABLE_V, TINY_TREE_GRAB_V};
use dotaoss_core::heroes::treant::data::TREANT_OVERGROWTH_V as OVERGROWTH_V;
use dotaoss_core::heroes::troll_warlord::data::{
    TROLL_WARLORD_BATTLE_TRANCE_V, TROLL_WARLORD_BERSERKERS_RAGE_V, TROLL_WARLORD_SWITCH_STANCE_V,
};
use dotaoss_core::heroes::undying::data::UNDYING_FLESH_GOLEM_V;
use dotaoss_core::heroes::ursa::data::URSA_MAUL_V;
use dotaoss_core::heroes::visage::data::VISAGE_SUMMON_FAMILIARS_V;
use dotaoss_core::heroes::void_spirit::stats::intrinsic_edge;
use dotaoss_core::heroes::warlock::data::WARLOCK_RAIN_OF_CHAOS_V;
use dotaoss_core::heroes::winter_wyvern::data::WINTER_WYVERN_ARCTIC_BURN_V;
use dotaoss_core::heroes::wisp::data::WISP_EQUILIBRIUM_V as EQUILIBRIUM_V;
use dotaoss_core::heroes::wraith_king::data::SKELETON_KING_VAMPIRIC_SPIRIT_V as VAMPIRIC_SPIRIT_V;
use dotaoss_core::passive_policy::{IllusionPolicy, illusion_policy, is_breakable};
use dotaoss_core::{
    ARCANE_COOLDOWN_CUT_BP, ARCANE_MANA_CUT_BP, Buff, Carried, Growth, MagicResist, ModifierKind,
    Odds, Regen, Stat, StatTalent, Talent, UnitDef, agility_armor, agility_attack_speed, cut_rate,
    fixed, item_def, rules, scaled_primary_damage, soul_damage, stat_talent,
};
use dotaoss_proto::{AbilityId, Attributes, EffectId, Fixed, Inflictor, ItemId, TalentSlot};

use super::cadence::{beats, period_of};
use super::morphling::EbbAndFlow;
use crate::game::dirty_stats::reads_pool_share;
use crate::game::{
    AbilityBook, AppliedModifiers, Def, Entity, EntityAllocator, Health, Illusion, Inventory,
    Level, Mana, Modifier, Modifiers, Restoration, StatBonus, Stats, Table, Upgrades, disabled_in,
    has_debuff_immunity, modifier_suppressed_by_immunity,
};

use super::ancient_apparition::{chilling_touch_autocast_ready, chilling_touch_bonus_range};

mod flags;
mod fold;
mod speed;
#[cfg(test)]
mod tests;

use flags::banish_out_of_world;
pub(super) use fold::active_item_present;
use fold::{add_magic_resistance, add_modifiers, fold_applied, item_buff_outranked};
use speed::scaled;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatCurve {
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

    pub fn of(held: &Modifier) -> Self {
        let duration = held.ticks_total.unwrap_or_default();
        if let Some(template) = crate::game::checked_item_modifier(held.kind) {
            if template.move_slow_fades() {
                return Self::fade(duration);
            }
            if template.active_damage_block.is_some() {
                return Self::CasterMaxHp;
            }
        }
        match held.effect_id() {
            EffectId::SLARDAR_SPRINT => {
                let burst = dotaoss_core::heroes::slardar::data::SLARDAR_SPRINT_V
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

    pub fn depends_on_elapsed(self) -> bool {
        matches!(
            self,
            Self::LinearFade { .. } | Self::FadeAfterHalf { .. } | Self::Alternating { .. }
        )
    }

    pub fn changes_this_tick(self, held: &Modifier) -> bool {
        match self {
            Self::LinearFade { .. } => true,
            Self::FadeAfterHalf { duration } => {
                held.ticks_left.unwrap_or_default().saturating_mul(2) < duration
            }
            Self::Alternating { phase_ticks, .. } => {
                let elapsed = held_elapsed(held);
                elapsed > 0 && beats(elapsed, period_of(phase_ticks))
            }
            _ => false,
        }
    }

    pub fn health_factor(self, health: Fixed, max_hp: Fixed) -> Fixed {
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
    pub hero_body_role: &'a crate::engine::SparseTable<crate::game::HeroBodyRole>,
    /// 128-bit active-hero presence bitset for O(1) absent-hero passive skips.
    pub active_heroes: crate::game::carriers::HeroBitset,
    pub def: &'a Table<Def>,
    pub level: &'a Table<Level>,
    /// Upgrade intervals a creep spawned after.
    pub upgrades: &'a Table<Upgrades>,
    /// Health and damage a creep was raised with beyond its kind.
    pub bonus: &'a Table<StatBonus>,
    pub inventory: &'a Table<Inventory>,
    pub inventory_role: &'a crate::engine::SparseTable<crate::game::InventoryRole>,
    pub owner: &'a Table<dotaoss_proto::SlotId>,
    pub team: &'a Table<dotaoss_proto::Team>,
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
    pub morph_forms: &'a [crate::game::MorphForm],
    pub rattletrap: &'a crate::game::RattletrapState,
    pub meepo: &'a crate::game::MeepoState,
    pub grimstroke: &'a crate::game::GrimstrokeState,
    pub invoker_choices: &'a [crate::game::UpgradeChoice],
    pub transform: &'a Table<crate::game::Transform>,
    pub ground: &'a crate::game::Ground,
    pub water_tick: u32,
    pub ground_zones: &'a crate::game::owned_effect_records::OwnedEffectPool<
        crate::game::GroundZone,
        { crate::game::MAX_GROUND_ZONES },
    >,
    pub water_streams: &'static [&'static [dotaoss_core::StreamNode]],
    /// Whether it is night, which every unit sees by.
    pub night: bool,
    /// Remaining/total ticks of the natural daylight cycle for Break of Dawn vision decay,
    /// or `None` during natural night (when Dawnbreaker's forced day keeps full bonus).
    pub natural_day_share: Option<(u32, u32)>,
    /// Active Dawnbreaker forced solar days (keep Break of Dawn bonus at 100%).
    pub solar_days: &'a [crate::game::SolarDay],
    /// Brewmaster Primal Split delays (invulnerable and out-of-game during split delay).
    pub pending_splits: &'a [crate::game::PendingSplit],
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
    fn in_water(&self, pos: dotaoss_proto::Vec2) -> bool {
        self.ground
            .in_water(pos, self.water_tick, self.ground_zones.iter())
    }

    fn stream_flow(&self, pos: dotaoss_proto::Vec2) -> Option<dotaoss_proto::Vec2> {
        self.ground.stream_flow(self.water_streams, pos)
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
    let mut bex_horrors = Vec::new();
    for entity in cx.only.into_iter().flatten().copied().chain(all) {
        if let Some(Def(kind, _)) = cx.def.get(entity)
            && derive_one(&mut cx, entity, kind)
        {
            bex_horrors.push(entity);
        }
    }
    for horror in bex_horrors {
        super::bex::apply_bex_horror_shared_resistances(cx.modifiers, cx.stats, horror);
    }
}

fn derive_one(cx: &mut StatsCx<'_>, entity: Entity, kind: &'static UnitDef) -> bool {
    let journey = cx
        .lairs
        .iter()
        .find(|lair| lair.unit == Some(entity))
        .and_then(|lair| lair.journey)
        .map(|journey| journey.modifier(entity));
    let maximums =
        |cx: &StatsCx<'_>| Some((cx.stats.get(entity)?.max_hp, cx.stats.get(entity)?.max_mana));
    let before = maximums(cx);
    let is_bex_horror = settle_one(cx, entity, kind, journey.as_ref());
    // A new maximum moves the pool, and what goes by the share the pool holds with it.
    if maximums(cx) != before && cx.abilities.get(entity).is_some_and(reads_pool_share) {
        settle_one(cx, entity, kind, journey.as_ref());
    }
    is_bex_horror
}

fn settle_one(
    cx: &mut StatsCx<'_>,
    entity: Entity,
    kind: &'static UnitDef,
    journey: Option<&Modifier>,
) -> bool {
    let mut state = Derivation::new(cx, entity, kind, journey);
    state.fold_base_inputs();
    state.apply_passives();
    state.settle_combat();
    state.settle_pools();
    state.now.attack_time = state.bat.resolve();
    state.now.magic_resist = state.now.magic_resist.both(state.now.immunity_magic_resist);
    let is_bex_horror = super::bex::post_derive_bex_stats(&mut state.now, state.modifiers);
    state.cx.stats.insert_untracked(entity, state.now);
    is_bex_horror
}

// BAT follows the rules in their original settlement order. A form or an
// effect can replace the base, and each multiplier keeps its own rounding.
pub struct BatPlan {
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

    pub fn cut_for_insatiable_hunger(&mut self, milliseconds: u32) {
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
    holder_slot: Option<dotaoss_proto::SlotId>,
    carried: Option<Carried>,
    item_true_sight: Fixed,
    item_scepter: bool,
    carries_moon_shard: bool,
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
    /// How far below zero its drains brought Strength.
    strength_owed: Fixed,
    attribute_secondary_pct: i32,
    attribute_damage_pct: i32,
    extra_mana_regen_amp_pct: i32,
    talent_magic_resist_pct: i32,
    talent_hp_regen_milli: i32,
    talent_mp_regen_milli: i32,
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
            strength_owed: Fixed::ZERO,
            attribute_secondary_pct: 0,
            attribute_damage_pct: 0,
            extra_mana_regen_amp_pct: 0,
            talent_magic_resist_pct: 0,
            talent_hp_regen_milli: 0,
            talent_mp_regen_milli: 0,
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
    /// Whether `ability` works for this body: [`World::passive_active`](crate::game::World::passive_active)
    /// by what the derivation has read of it already.
    fn passive_active(&self, ability: AbilityId) -> bool {
        (!self.broken || !is_breakable(ability))
            && (!self.illusion || illusion_policy(ability) == IllusionPolicy::Inherits)
    }

    /// The rank `ability` works at for this body, if it is learned and works.
    fn active_rank(&self, ability: AbilityId) -> Option<usize> {
        let slot = self.ranks.learned(ability)?;
        self.passive_active(ability)
            .then(|| usize::from(slot.level - 1))
    }

    /// Whether it has Tiny's Insurmountable, whose slow resistance goes for slows of attack speed too.
    fn is_insurmountable(&self) -> bool {
        self.active_rank(AbilityId::TINY_INSURMOUNTABLE).is_some()
    }

    /// The seat whose consumed upgrades this body carries: its own, or its main hero's.
    fn upgrade_seat(&self) -> Option<&'a crate::game::Seat> {
        let role = self.cx.hero_body_role.get(self.entity);
        crate::game::body_upgrade_seat(self.cx.seats, role, self.entity)
    }

    /// The consumed upgrades this body carries: its seat's, or its main hero's seat's.
    fn seat_upgrades(&self) -> dotaoss_proto::HeroUpgrades {
        self.upgrade_seat()
            .map_or_else(dotaoss_proto::HeroUpgrades::default, |seat| seat.upgrades)
    }

    fn fold_base_inputs(&mut self) {
        self.fold_resistances();
        self.apply_inventory_and_moon_shard();
        self.apply_talents();
        self.apply_invoker_orb_attributes();
        self.apply_modifier_attributes();
        self.apply_attribute_overrides_and_turn_rate();
        self.apply_base_defenses();
        self.set_wearer();
        self.apply_insurmountable();
        self.apply_ebb_and_flow();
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
            self.now.tree_perched = true;
            let perch = &dotaoss_core::heroes::monkey_king::data::MONKEY_KING_TREE_DANCE_V;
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
        if self.cx.destroyed_towers > 0 && self.active_rank(AbilityId::OBLIVION_SAVANT).is_some() {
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
        self.apply_demo_no_damage();
    }

    fn new(
        cx: &'a mut StatsCx<'data>,
        entity: Entity,
        kind: &'static UnitDef,
        journey: Option<&'a Modifier>,
    ) -> Self {
        let modifiers = cx.modifiers.get(entity);
        let (mut now, levels, steps) = base_stat_block(cx, entity, kind, modifiers);
        apply_morph_attack_form(&mut now, cx.morph_forms, entity);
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
        let counts_as_melee =
            now.projectile_speed.is_none() || super::vengefulspirit::counts_as_melee_book(book);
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
            WearerForm {
                counts_as_melee,
                debuff_immune,
                spell_immune,
            },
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
            carries_moon_shard: items.moon_shard,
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
                if held.effect_id() == EffectId::SLARDAR_SPRINT {
                    let stat = crate::game::World::effect_stat(
                        held.effect_id(),
                        &dotaoss_core::Laying::unbonused(0)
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
                        Some(dotaoss_proto::Inflictor::Item(item)),
                    ) => (item, "slow_resist"),
                    (ModifierKind::SuppressBuff { .. }, _) => {
                        (dotaoss_proto::ItemId::DISPERSER, "slow_resist")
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
                dotaoss_core::resist_both(self.now.enemy_knockback_resist_bp, kb_bp);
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
            let pct = item_def(dotaoss_proto::ItemId::AEON_DISK)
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
        let moon_shard =
            self.seat_upgrades().moon_shard || self.working.has(dotaoss_core::MOON_SHARD_EFFECT);
        if let Some(carried) = self.carried {
            add_carried(
                &mut self.now,
                &mut self.bat,
                &mut self.sums,
                &carried,
                self.illusion,
                self.cx.night,
                self.kind.kind == dotaoss_proto::UnitKind::Hero,
            );
        }
        self.apply_gifted_scepter();
        if !self.illusion && moon_shard {
            self.now.attack_speed += Fixed::from_int(dotaoss_core::MOON_SHARD_CONSUMED_AS);
            // Of a carried and an eaten one only the greater night vision counts: the carried.
            if self.cx.night && !self.carries_moon_shard {
                self.now.vision += Fixed::from_int(dotaoss_core::MOON_SHARD_CONSUMED_NIGHT_VISION);
            }
        }
    }

    /// Dota 7.42a (build 7029): a Scepter that Alchemist gave keeps its bonuses once it is
    /// consumed. An Aghanim's Blessing from the shop has none.
    fn apply_gifted_scepter(&mut self) {
        let gifted = self
            .upgrade_seat()
            .is_some_and(|seat| seat.scepter_gifted && seat.upgrades.scepter_blessing);
        let Some(scepter) = dotaoss_core::item_def(dotaoss_core::SCEPTER_ITEM).filter(|_| gifted)
        else {
            return;
        };
        self.now.attributes += scepter.carried.attributes;
        self.now.max_hp += Fixed::from_int(scepter.carried.hp);
        self.now.max_mana += Fixed::from_int(scepter.carried.mana);
    }

    fn apply_talents(&mut self) {
        let Some(book) = self.book else { return };
        self.now.attributes +=
            Attributes::all(rules::ATTRIBUTE_BONUS_POINTS * i32::from(book.attribute_bonus));
        if !book.has_tree() {
            return;
        }
        for slot in (0..TalentSlot::COUNT).filter_map(TalentSlot::new) {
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
            StatTalent::HpRegen(milli) => self.intermediate.talent_hp_regen_milli += milli,
            StatTalent::MpRegen(milli) => self.intermediate.talent_mp_regen_milli += milli,
            StatTalent::Strength(v) => now.attributes.strength += Fixed::from_int(v),
            StatTalent::Agility(v) => now.attributes.agility += Fixed::from_int(v),
            StatTalent::Intelligence(v) => {
                now.attributes.intelligence += Fixed::from_int(v);
            }
            StatTalent::AllStats(v) => now.attributes += Attributes::all(v),
            StatTalent::Armor(v) => add_flat_armor(now, sums, illusion, Fixed::from_int(v)),
            StatTalent::MovementSpeed(v) => now.move_speed += Fixed::from_int(v),
            StatTalent::AttackDamage(v) => sums.bonus_damage += v,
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
            StatTalent::Lifesteal(v) => now.lifesteal_bp += v * 100,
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

    fn apply_invoker_orb_attributes(&mut self) {
        let scepter_owner = self
            .cx
            .illusion
            .get(self.entity)
            .map_or(self.entity, |ill| ill.of);
        let has_scepter = self.item_scepter || self.seat_upgrades().scepter_blessing;
        let (str_bonus, agi_bonus, int_bonus) = super::invoker::orb_attribute_bonuses(
            self.cx.abilities.get(self.entity),
            self.cx.invoker_choices,
            scepter_owner,
            has_scepter,
        );
        self.now.attributes.strength += Fixed::from_int(str_bonus);
        self.now.attributes.agility += Fixed::from_int(agi_bonus);
        self.now.attributes.intelligence += Fixed::from_int(int_bonus);
    }

    fn apply_modifier_attributes(&mut self) {
        let held = |of: fn(u32) -> ModifierKind| self.modifiers.map_or(0, |mods| mods.count_of(of));
        // A Break leaves the flesh heap whole, and the souls held work on.
        add_heap(&mut self.now, held(ModifierKind::flesh_heap), self.book);
        let mut own_share = None;
        for m in self.working.iter() {
            match self.cx.modifiers.runtime(m) {
                Some(crate::game::ModifierRuntime::AttributeShift(points)) => {
                    self.now.attributes.strength -= points;
                    self.now.attributes.agility += points;
                    self.intermediate.attribute_shift_str -= points;
                }
                Some(crate::game::ModifierRuntime::Strength(points)) => {
                    self.now.attributes.strength += points;
                }
                _ => {}
            }
            match m.kind {
                ModifierKind::SwiftBlink { bonus_agi, .. } => {
                    self.now.attributes.agility += Fixed::from_int(bonus_agi);
                }
                ModifierKind::UnholyStrength {
                    item, ramp_ticks, ..
                } => {
                    self.now.attributes.strength +=
                        dotaoss_core::unholy_strength_bonus_str(item, ramp_ticks);
                }
                // An effect a unit lays on itself as a share of its own agility (Drow's
                // Precision Aura) takes it of what everything else adds up to: below.
                ModifierKind::StatMod { effect, .. }
                    if m.source == Some(self.entity)
                        && let Some(share) = dotaoss_core::own_agility_share(effect) =>
                {
                    own_share = Some(share);
                }
                // The share of it another unit gets is told to the last bit beside the delta.
                ModifierKind::StatMod { effect, .. }
                    if dotaoss_core::own_agility_share(effect).is_some() =>
                {
                    let raw = self.cx.modifiers.cached_radius(m).unwrap_or(0);
                    self.now.attributes.agility += Fixed { raw };
                }
                ModifierKind::StatMod { effect, .. } => {
                    let delta = self.cx.modifiers.delta(m);
                    add_attributes(&mut self.now.attributes, delta);
                    if effect == dotaoss_proto::EffectId::BREAK_OF_DAWN && !self.cx.night {
                        let max_pct = dotaoss_core::heroes::dawnbreaker::BREAK_OF_DAWN_DATA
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

                ModifierKind::Stacks { effect, stacks, .. } => {
                    let per_stack = self.cx.modifiers.delta(m);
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
        if let Some(share) = own_share {
            self.now.attributes.agility += self.own_agility_share(share);
        }
    }

    /// The agility an effect the unit laid on itself gives it, of the agility it has without it.
    fn own_agility_share(&self, share: fn(&dotaoss_core::Laying<'_>, Fixed) -> Fixed) -> Fixed {
        let hero_level = (self.levels + 1).clamp(1, i32::from(u8::MAX)) as u8;
        let book = self.book;
        let values = |value: &dotaoss_core::Lv, rank: usize| {
            value.held_at_hero_level(rank, hero_level, |bonus| match bonus {
                dotaoss_core::BonusRef::Talent { key, .. } => {
                    book.is_some_and(|book| book.has_talent_key(key))
                }
                _ => false,
            })
        };
        share(
            &dotaoss_core::Laying::new(0, &values),
            self.now.attributes.agility,
        )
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
                book.lv_talented(&fg_data.str_percentage, idx).trunc()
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
            match self.active_rank(AbilityId::INTRINSIC_EDGE) {
                Some(_) => intrinsic_edge(),
                None => (100, 100),
            };
        self.intermediate.strength_owed = floor_attributes(&mut self.now.attributes);
        from_attributes(&mut self.now, attribute_secondary_pct, attribute_damage_pct);
        if self.intermediate.attribute_shift_str != Fixed::ZERO {
            self.now.shift_hp_bonus = dotaoss_core::strength_health(self.now.attributes.strength)
                - dotaoss_core::strength_health(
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
            self.now.magic_resist = self.now.magic_resist.scaled(100 - no_mr_pct);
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
        self.sums.bonus_damage += soul_damage(held(ModifierKind::souls), self.levels + 1);
        if wears(ModifierKind::SpellImmunity) && !self.has_item_debuff_immunity && !self.illusion {
            add_magic_resist_pct(&mut self.now, 60, true);
        }
    }

    fn set_wearer(&mut self) {
        let held = |of: fn(u32) -> ModifierKind| self.modifiers.map_or(0, |mods| mods.count_of(of));
        self.intermediate.wearer = Wearer {
            base_armor: self.now.base_armor_for_damage(),
            health_fraction: self.pool_fraction(),
            hero: self.kind.kind == dotaoss_proto::UnitKind::Hero,
            creep_hero: self.kind.creep_hero,
            ranged: self.now.projectile_speed.is_some(),
            counts_as_melee: self.now.counts_as_melee,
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
            // The talent that has a kill add more counts for the spell alone, not for the fist.
            finger_per_kill: rules::FINGER_DAMAGE_PER_KILL,
        };
    }

    fn apply_insurmountable(&mut self) {
        if !self
            .cx
            .active_heroes
            .may_have(dotaoss_core::heroes::tiny::HERO.kit_mask())
        {
            return;
        }
        if self.is_insurmountable() {
            let str_int = self.now.attributes.strength.to_int().max(0);
            let add_slow_bp = (str_int
                * TINY_INSURMOUNTABLE_V.str_to_slow_resist_pct.value.levels[0].int())
            .clamp(0, rules::NOMINAL_BP);
            let add_status_bp = (str_int
                * TINY_INSURMOUNTABLE_V.str_to_status_resist_pct.value.levels[0].int())
            .clamp(0, rules::NOMINAL_BP);
            self.resist_slows(add_slow_bp);
            let status_keep = (i64::from(rules::NOMINAL_BP - self.now.status_resist_bp)
                * i64::from(rules::NOMINAL_BP - add_status_bp)
                / i64::from(rules::NOMINAL_BP)) as i32;
            self.now.status_resist_bp = rules::NOMINAL_BP - status_keep;
        }
    }

    fn apply_ebb_and_flow(&mut self) {
        if self.active_rank(EbbAndFlow::ABILITY).is_none() {
            return;
        }
        let made = EbbAndFlow::of(self.now.attributes);
        if self.now.projectile_speed.is_some() {
            self.now.attack_range += made.attack_range;
        }
        self.now.move_speed += made.move_speed;
        self.now.cast_range_bonus += made.cast_range;
        self.resist_slows(made.slow_resist_bp);
    }

    /// Takes one more slow resistance into the slows still to come.
    fn resist_slows(&mut self, basis_points: i32) {
        let keep = i64::from(self.sums.pace.slow_keep_bp)
            * i64::from(rules::NOMINAL_BP - basis_points)
            / i64::from(rules::NOMINAL_BP);
        self.sums.pace.slow_keep_bp = keep as i32;
        self.now.slow_resist_bp = rules::NOMINAL_BP - self.sums.pace.slow_keep_bp;
    }

    fn apply_modifier_combat_stats(&mut self) {
        let wearer = self.intermediate.wearer;
        if let Some(carried) = &self.carried {
            self.sums.pace.change_bp(carried.total_move_speed_bp());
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
        // Sniper's Take Aim passive attack range bonus.
        if wearer.ranged
            && let Some(book) = self.book
            && let Some(rank) = self.active_rank(AbilityId::TAKE_AIM)
        {
            self.now.attack_range += Fixed::from_int(
                book.talented(rules::TAKE_AIM_PASSIVE_RANGE_VALUE, rank)
                    .trunc(),
            );
        }
    }

    fn apply_defense_and_lifesteal_passives(&mut self) {
        const HERO_MASK: dotaoss_core::KitMask = dotaoss_core::KitMask::of_all(&[
            &dotaoss_core::heroes::viper::HERO,
            &dotaoss_core::heroes::tinker::HERO,
            &dotaoss_core::heroes::wraith_king::HERO,
            &dotaoss_core::heroes::marci::HERO,
            &dotaoss_core::heroes::antimage::HERO,
            &dotaoss_core::heroes::dark_seer::HERO,
            &dotaoss_core::heroes::phantom_assassin::HERO,
            &dotaoss_core::heroes::leshrac::HERO,
            &dotaoss_core::heroes::dragon_knight::HERO,
        ]);
        apply_shrink_ray_to_pool(&mut self.now, &self.working);
        if !self.cx.active_heroes.may_have(HERO_MASK) {
            return;
        }
        let wearer = self.intermediate.wearer;
        // Viper's Corrosive Skin passive MR (+10/15/20/25%, ramped up to +50% in Nethertoxin).
        if let Some(cs_level) = self.active_rank(AbilityId::CORROSIVE_SKIN) {
            let base_pct =
                dotaoss_core::ability_rank_value(&rules::CORROSIVE_SKIN_MAGIC_RESIST, cs_level);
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
            add_magic_resistance(&mut self.now, resist_bp, false);
        }
        if self.working.has(EffectId::TINKER_WARP_GRENADE) {
            apply_warp_flare_range_cut(&mut self.now);
        }
        // Wraith King's Vampiric Spirit innate lifesteal (inherited by skeletons).
        if !wearer.illusion
            && let Some(book) = self.book
            && self.active_rank(AbilityId::VAMPIRIC_SPIRIT).is_some()
        {
            let base = book.talented(VAMPIRIC_SPIRIT_V.vampiric_aura.value, 0);
            self.now.lifesteal_bp += (base.0 + 500 * i32::from(wearer.hero_level)) / 10;
        }
        if let Some(wk) = self.working.iter().find_map(|h| match h.kind {
            ModifierKind::BoneGuardSummon { .. } => h.source,
            _ => None,
        }) && let Some(wk_book) = self.cx.abilities.get(wk)
            && wk_book
                .slots
                .iter()
                .any(|s| s.id == AbilityId::VAMPIRIC_SPIRIT && s.level > 0)
        {
            let wk_lvl = i32::from(self.cx.level.get(wk).map_or(1, |l| l.0.max(1)));
            let base = wk_book.talented(VAMPIRIC_SPIRIT_V.vampiric_aura.value, 0);
            self.now.lifesteal_bp += (base.0 + 500 * wk_lvl) / 10;
        }
        // Marci Bodyguard self & allied lifesteal share, Anti-Mage Counterspell, Dark Seer Aggrandize.
        if let Some(book) = self.book {
            if let Some(rank) = self.active_rank(AbilityId::MARCI_BODYGUARD) {
                let idx = rank.min(3);
                let lifesteal = book.lv_talented(&MARCI_BODYGUARD_V.lifesteal_pct, idx);
                self.now.lifesteal_bp += kept(wearer.illusion, lifesteal.trunc() * 100);
                self.sums.damage_bp +=
                    book.lv_talented(&MARCI_BODYGUARD_V.bonus_damage, idx).0 / 10;
            }
            if let Some(rank) = self.active_rank(AbilityId::COUNTERSPELL) {
                let mr_pct = book.lv_talented(&CS_V.magic_resistance, rank).trunc();
                add_magic_resist_pct(&mut self.now, mr_pct, false);
            }
        }
        if let Some(marci) = self.working.iter().find_map(|h| {
            (h.effect_id() == EffectId::MARCI_BODYGUARDED && h.source != Some(self.entity))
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
                .trunc();
            let share = MARCI_BODYGUARD_V.max_partner_penalty.at(0).int().max(0);
            self.now.lifesteal_bp += ls * share;
        }
        let aggrandize = self.ranks.slot(AbilityId::AGGRANDIZE);
        if aggrandize.is_some_and(|slot| self.passive_active(slot.id)) {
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
                .trunc();
            self.now.evasion = self.now.evasion.or(Odds::percent(
                u8::try_from(ev_pct.clamp(0, 100)).unwrap_or(0),
            ));
        }
        // Break silences the damage of Wyrm's Wrath, not what it adds to every radius.
        if !wearer.illusion
            && let Some(book) = self.book
            && let Some(slot) = self.ranks.learned(AbilityId::WYRMS_WRATH)
        {
            let idx = usize::from(slot.level - 1).min(3);
            self.now.aoe_bonus += book
                .talented(DRAGON_KNIGHT_WYRMS_WRATH_V.bonus_aoe.value, idx)
                .trunc();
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
            if let Some(book) = self.book
                && self.ranks.learned(AbilityId::DRAGON_BLOOD).is_some()
            {
                let db = &DRAGON_KNIGHT_DRAGON_BLOOD_V;
                let mult_pct = if self.in_dragon_form {
                    100 + book
                        .lv_talented(&db.regen_and_armor_multiplier_during_dragon_form, 0)
                        .trunc()
                } else {
                    100
                };
                let lvl_milli = 500 * i32::from(wearer.hero_level);
                let armor_base = book.lv_talented(&db.armor, 0).0 + lvl_milli;
                let regen_base = book.lv_talented(&db.health_regen, 0).0 + lvl_milli;
                let armor = Fixed::from_ratio(armor_base * mult_pct, 100_000);
                add_flat_armor(&mut self.now, &mut self.sums, wearer.illusion, armor);
                self.intermediate.dragon_blood_regen_milli = regen_base * mult_pct / 100;
            }
        }
    }

    fn apply_berserkers_blood(&mut self) {
        if !self
            .cx
            .active_heroes
            .may_have(dotaoss_core::heroes::huskar::HERO.kit_mask())
        {
            self.intermediate.berserkers_hp_regen_per_tick = Fixed::ZERO;
            return;
        }
        let wearer = self.intermediate.wearer;
        let mut berserkers_hp_regen_per_tick = Fixed::ZERO;
        if let Some(book) = self.book
            && let Some(idx) = self.active_rank(AbilityId::BERSERKERS_BLOOD)
            && self.now.max_hp > Fixed::ZERO
        {
            let hp_now = self
                .cx
                .health
                .get(self.entity)
                .map_or(self.now.max_hp, |h| {
                    h.hp.clamp(Fixed::ZERO, self.now.max_hp)
                });
            let blood = berserkers_blood(hp_now, self.now.max_hp, |value| {
                book.lv_talented(value, idx)
            });
            self.now.attack_speed += blood.attack_speed;
            // Dota 7.42a (build 7029): an illusion has the attack speed and the regeneration, and
            // not the magic resistance, which is a bonus.
            let resist_bp = kept(wearer.illusion, blood.magic_resist_bp);
            if resist_bp > 0 {
                add_magic_resistance(&mut self.now, resist_bp, false);
            }
            let max_regen_pct = book
                .lv_talented(&BERSERKERS_BLOOD_V.maximum_health_regen, idx)
                .trunc();
            let per_sec_raw =
                i64::from(self.now.attributes.strength.raw) * i64::from(max_regen_pct) / 100
                    * blood.share_bp
                    / 10_000;
            berserkers_hp_regen_per_tick = Fixed {
                raw: (per_sec_raw / i64::from(rules::TICKS_PER_SECOND))
                    .clamp(0, i64::from(i32::MAX)) as i32,
            };
        }
        self.intermediate.berserkers_hp_regen_per_tick = berserkers_hp_regen_per_tick;
    }

    fn apply_golem_neutrals_and_summons(&mut self) {
        const HERO_MASK: dotaoss_core::KitMask = dotaoss_core::KitMask::of_all(&[
            &dotaoss_core::heroes::beastmaster::HERO,
            &dotaoss_core::heroes::broodmother::HERO,
            &dotaoss_core::heroes::visage::HERO,
            &dotaoss_core::heroes::earth_spirit::HERO,
        ]);
        if !self.cx.active_heroes.may_have(HERO_MASK) {
            return;
        }
        let wearer = self.intermediate.wearer;
        if self.kind.kind == dotaoss_proto::UnitKind::Hero
            || dotaoss_core::kind_def(self.kind.kind).creep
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
            self.sums.damage_bp += stone_caller_damage_bp(
                self.entity,
                self.book,
                wearer.hero_level,
                self.cx.ability_charges,
                self.working.has(EffectId::STONE_CALLER_BUFF),
            );
        }
    }

    fn apply_hunter_and_fiery_soul(&mut self) {
        const HERO_MASK: dotaoss_core::KitMask = dotaoss_core::KitMask::of_all(&[
            &dotaoss_core::heroes::night_stalker::HERO,
            &dotaoss_core::heroes::drow_ranger::HERO,
            &dotaoss_core::heroes::lina::HERO,
            &dotaoss_core::heroes::clinkz::HERO,
        ]);
        if !self.cx.active_heroes.may_have(HERO_MASK) {
            return;
        }
        let wearer = self.intermediate.wearer;
        if self.cx.night
            && !wearer.broken
            && let Some(book) = self.book
            && self.ranks.learned(AbilityId::HUNTER_IN_THE_NIGHT).is_some()
        {
            let has_scepter = self.seat_upgrades().scepter_blessing || self.item_scepter;
            let data = &HUNTER_IN_THE_NIGHT_V;
            let eval = |v: &dotaoss_core::Lv| {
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
        // Break keeps Lina from new stacks and leaves her those she has.
        if let Some(book) = self.book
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
            let delta = super::lina::fiery_soul_stat_delta(book, lvl);
            self.now.attack_speed +=
                Fixed::from_int(i32::from(delta.attack_speed) * i32::from(stacks));
            self.sums
                .pace
                .change_bp(delta.move_speed_bp * i32::from(stacks));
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
        if !self
            .cx
            .active_heroes
            .may_have(dotaoss_core::heroes::rattletrap::HERO.kit_mask())
        {
            return;
        }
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
                * dotaoss_core::heroes::rattletrap::ARMOR_POWER_PER_ARMOR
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
                    } if flags.has(dotaoss_core::ModFlags::FLIES)
                )
            })
        }) {
            let rate = RATTLETRAP_JETPACK_V.turn_rate.first().int();
            self.now.turn_rate = (i32::from(self.now.turn_rate) * (100 - rate) / 100).max(1) as u16;
        }
    }

    fn apply_combat_passives(&mut self) {
        const HERO_MASK: dotaoss_core::KitMask = dotaoss_core::KitMask::of_all(&[
            &dotaoss_core::heroes::templar_assassin::HERO,
            &dotaoss_core::heroes::troll_warlord::HERO,
        ]);
        if !self.cx.active_heroes.may_have(HERO_MASK) {
            return;
        }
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
                    .trunc(),
            );
        }
        let refraction = EffectId::REFRACTION_DAMAGE;
        if !wearer.illusion
            && self
                .working
                .effect(refraction)
                .any(|h| matches!(h.kind, ModifierKind::Stacks { stacks, .. } if stacks > 0))
        {
            let idx = self.ranks.slot(AbilityId::REFRACTION).map_or(0, |s| {
                dotaoss_core::Rank::learned(s.level)
                    .map_or(0, dotaoss_core::Rank::index)
                    .min(3)
            });
            let has_shard = self.seat_upgrades().shard;
            let book = self.book;
            let values = |lv: &dotaoss_core::Lv, rank: usize| {
                lv.value.talented(rank, |k| {
                    (k == "special_bonus_shard" && has_shard)
                        || book.is_some_and(|b| b.has_talent_key(k))
                })
            };
            let laying = dotaoss_core::Laying::new(idx, &values);
            self.now.damage += i32::from(
                crate::game::World::effect_stat(refraction, &laying)
                    .delta
                    .damage,
            );
        }
        if self.in_troll_melee
            && !wearer.broken
            && let Some(book) = self.book
            && let Some(slot) = self.ranks.learned(AbilityId::BERSERKERS_RAGE)
        {
            let idx = usize::from(slot.level - 1).min(3);
            self.now.move_speed += Fixed::from_int(
                book.lv_talented(&TROLL_WARLORD_BERSERKERS_RAGE_V.bonus_move_speed, idx)
                    .trunc(),
            );
        }
        if self.working.has(EffectId::BATTLE_TRANCE) {
            let idx = self.ranks.slot(AbilityId::BATTLE_TRANCE).map_or(0, |s| {
                dotaoss_core::Rank::learned(s.level)
                    .map_or(0, dotaoss_core::Rank::index)
                    .min(2)
            });
            self.now.lifesteal_bp += TROLL_WARLORD_BATTLE_TRANCE_V.lifesteal.at(idx).int() * 100;
        }
    }

    fn apply_equilibrium(&mut self) {
        if !self
            .cx
            .active_heroes
            .may_have(dotaoss_core::heroes::wisp::HERO.kit_mask())
        {
            self.intermediate.equilibrium_heal_amp_bp = 0;
            return;
        }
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
        if self.kind.kind == dotaoss_proto::UnitKind::Tower
            && self.kind.max_hp == dotaoss_core::TOWERS[3].max_hp
            && self.kind.armor == dotaoss_core::TOWERS[3].armor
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
                        .is_some_and(|d| d.0.kind == dotaoss_proto::UnitKind::Barracks)
                        && self.cx.team.get(e) == Some(side)
                        && self.cx.health.get(e).is_some_and(|h| h.hp > Fixed::ZERO)
                })
                .count()
                .min(6) as i32;
            if standing > 0 {
                let armor = Fixed::from_int(standing * 4);
                add_flat_armor(&mut self.now, &mut self.sums, wearer.illusion, armor);
            }
        }
        // Axe's One Man Army innate: +50% of final total armor as bonus Strength while solo.
        if !wearer.broken
            && !wearer.illusion
            && self
                .cx
                .active_heroes
                .may_have(dotaoss_core::heroes::axe::HERO.kit_mask())
        {
            let bonus_str = self
                .working
                .iter()
                .filter_map(|held| {
                    let ModifierKind::OneManArmy { linger_ticks: 1.. } = held.kind else {
                        return None;
                    };
                    let laying =
                        dotaoss_core::Laying::unbonused(0).with_wearer_armor(self.now.armor);
                    Some(crate::game::World::effect_stat(held.effect_id(), &laying).strength)
                })
                .max()
                .unwrap_or_default();
            // What was drained beyond all other Strength comes off this one.
            let owed = self.intermediate.strength_owed;
            let bonus_str = bonus_str - owed.min(bonus_str.max(Fixed::ZERO));
            if bonus_str != Fixed::ZERO {
                let old_attr = self.now.attributes;
                self.now.attributes.strength += bonus_str;
                self.now.max_hp += Fixed::from_int(
                    dotaoss_core::strength_health(self.now.attributes.strength)
                        - dotaoss_core::strength_health(old_attr.strength),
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
        if self
            .cx
            .active_heroes
            .may_have(dotaoss_core::heroes::tiny::HERO.kit_mask())
        {
            if let Some(slot) = self.ranks.learned(AbilityId::TINY_GROW) {
                let idx = usize::from(slot.level - 1).min(2);
                let grow = &TINY_GROW_V;
                // Dota 7.42a (build 7029): an illusion has the damage, which is base damage, and
                // not the armor, which is a bonus.
                let armor = Fixed::from_int(grow.bonus_armor.value.levels[idx].int());
                add_flat_armor(&mut self.now, &mut self.sums, wearer.illusion, armor);
                self.now.damage += grow.bonus_damage.value.levels[idx].int();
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
                self.sums.bonus_damage += book.lv_talented(&tg.bonus_damage, idx).trunc();
                if self.kind.projectile_speed.is_none() {
                    self.now.attack_range = self
                        .now
                        .attack_range
                        .max(Fixed::from_int(tg.attack_range.value.levels[0].int()));
                }
            }
        }
        let blight = effective_blight_armor_cut(self.working.iter());
        add_flat_armor(&mut self.now, &mut self.sums, wearer.illusion, -blight);
        self.sums.pace.change_bp(-self.sums.laid_slow_bp);
        if let Some(march) = self.cx.march.get(self.entity) {
            let slow_bp = rules::lane_creep_out_of_lane_slow_bp(march.off_lane_ticks);
            if slow_bp > 0 {
                self.sums.pace.change_bp(-slow_bp);
            }
        }
        let resists_as_slow = self.is_insurmountable();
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

    /// Dota 7.42a (build 7029), over 42 combinations of sources: the amplifications of what a unit
    /// restores come to `P = 1 - prod(1 - p)`, the cuts to `N = 1 - prod(1 - n)`, and it all scales
    /// by `1 + R` with `R = P - N`. A heal also takes the amplification `G` of heals alone (Shallow
    /// Grave's), as `2 - (1 - G)(1 - R)`.
    fn settle_restoration_amplification(&mut self) {
        let either = dotaoss_core::diminishing_both;
        let whole = rules::NOMINAL_BP;
        let mut amplified = self.sums.restoration_amp_bp;
        if let Some(carried) = &self.carried {
            amplified = either(amplified, carried.restoration_amp_bp);
            if carried.outgoing_heal_amp_bp > 0 {
                self.now.outgoing_heal_bp =
                    scale_restoration(self.now.outgoing_heal_bp, carried.outgoing_heal_amp_bp);
            }
        }
        let equilibrium = self.intermediate.equilibrium_heal_amp_bp;
        self.now.outgoing_ally_heal_amp_bp = equilibrium;
        amplified = either(amplified, equilibrium);
        let cut = either(self.sums.restoration_neg_bp, self.sums.restoration_cut_bp);
        let net = amplified - cut;
        // Dota 7.42: couriers outside the fountain have DISABLE_HEALING.
        let blocked = self.sums.restoration_blocked
            || self.kind.kind == dotaoss_proto::UnitKind::Courier
                && !self
                    .working
                    .iter()
                    .any(|h| matches!(h.kind, ModifierKind::Fountain { .. }));
        let (restored, healed) = if blocked {
            (0, 0)
        } else {
            let unhealed = whole - self.sums.incoming_heal_amp_bp;
            let short = i64::from(unhealed) * i64::from(whole - net) / i64::from(whole);
            (whole + net, 2 * whole - short as i32)
        };
        let redirect_pct = self.sums.restoration_redirect_pct.clamp(0, 100);
        self.now.restoration = Restoration::split(restored, redirect_pct);
        self.now.heal_restoration = Restoration::split(healed, redirect_pct);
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
            self.now.attack_speed += Fixed::from_int(ghoul_frenzy_attack_speed(hero_lvl));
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
        if self.working.has(EffectId::GORGON_GRASP_ROOT)
            || self.modifiers.is_some_and(|m| {
                m.active()
                    .any(|held| matches!(held.kind, ModifierKind::HookFollowthrough))
            })
        {
            self.now.turn_rate = 0;
        }
        // Centaur Horsepower (MOVESPEED_BONUS_UNIQUE — does not stack with Boots) & Nyx Scarab Metabolism.
        if !wearer.broken && self.ranks.learned(AbilityId::HORSEPOWER).is_some() {
            let pct = HORSEPOWER_V.strength_to_movement_pct.at(0).int();
            if pct > 0 {
                self.sums.boots_speed = self
                    .sums
                    .boots_speed
                    .max(self.now.attributes.strength.scale_pct(pct));
            }
        }
        self.intermediate.nyx_burrowed = self.working.has(EffectId::NYX_BURROW);
        let scarab_multiplier = self
            .working
            .effect(EffectId::NYX_SCARAB_METABOLISM)
            .any(|held| matches!(held.inflictor, Some(Inflictor::Ability(by)) if self.passive_active(by)))
            .then(|| scarab_metabolism_multiplier(self.book, self.intermediate.nyx_burrowed));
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
                self.sums.damage_bp -= dmg_cut * 100;
            }
        }
    }

    fn apply_momentum_and_damage(&mut self) {
        let wearer = self.intermediate.wearer;
        // Elder Titan's Momentum innate: bonus armor (and L25L attack speed) from bonus MS.
        if let Some(book) = self.book
            && self.active_rank(AbilityId::MOMENTUM).is_some()
        {
            let data = &ELDER_TITAN_MOMENTUM_V;
            let bonus_ms = (self.now.shown_move_speed() - Fixed::from_int(self.kind.move_speed))
                .max(Fixed::ZERO);
            if bonus_ms > Fixed::ZERO {
                let armor_pct_milli = eval_hero_level_milli(
                    data.armor_from_movespeed.value,
                    wearer.hero_level,
                    None,
                    false,
                );
                if armor_pct_milli > 0 {
                    let share = i64::from(bonus_ms.raw) * i64::from(armor_pct_milli);
                    self.now.set_armor_for_damage(
                        self.now.armor_for_damage() + share * Stats::ARMOR_SUBUNITS / 100_000,
                    );
                }
                let as_pct = book
                    .lv_talented(&data.attack_speed_from_movespeed, 0)
                    .trunc();
                if as_pct > 0 {
                    self.now.attack_speed += bonus_ms.scale_pct(as_pct);
                }
            }
        }
        // Magnus's Empower innate passive self-bonus when not already wearing active Empower.
        if !self.working.has(EffectId::MAGNATAUR_EMPOWER)
            && let Some(lvl) = self.active_rank(AbilityId::EMPOWER)
        {
            let base_pct = MAGNATAUR_EMPOWER_V.bonus_damage_pct.at(lvl).int();
            let self_mult = MAGNATAUR_EMPOWER_V.self_multiplier.at(lvl).int();
            self.sums.damage_bp += base_pct * (100 + self_mult);
        }
        // Break leaves a thread that is tied, and it keeps the damage it was tied with.
        let threads = self.cx.weaver.threads.iter();
        self.sums.damage_bp += threads
            .filter(|thread| thread.caster == self.entity && thread.setup_left == 0)
            .map(|thread| thread.damage_pct * 100)
            .sum::<i32>();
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
        // Ursa's Maul innate: bonus attack damage equal to a percentage of current HP.
        if let Some(book) = self.book
            && self.active_rank(AbilityId::MAUL).is_some()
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
            self.sums.bonus_damage += ((i64::from(cur_hp) * i64::from(pct_milli)) / 100_000) as i32;
        }
        // Jakiro's two heads share his attack, whatever is on it.
        if self.now.projectile_speed.is_some() {
            self.sums.outgoing_attack_pct -= super::jakiro::double_trouble_reduction_pct(
                |ability| self.active_rank(ability),
                self.levels + 1,
            );
        }
        attack_damage(&mut self.now, &self.sums, self.illusion);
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
        // Outworld Destroyer: Objurgation passive bonus max mana, Astral max-mana steals, L15L MS.
        if let Some(rank) = self.active_rank(AbilityId::OBJURGATION) {
            let bonus_mana = OBSIDIAN_DESTROYER_OBJURGATION_V
                .bonus_mana
                .value
                .talented_at_rank(rank, |_| false)
                .trunc();
            self.now.max_mana += Fixed::from_int(bonus_mana);
        }
        if !self.cx.od_mana_steals.is_empty() {
            let debuff_immune = self.modifiers.is_some_and(has_debuff_immunity);
            let delta_mp: i32 = self
                .cx
                .od_mana_steals
                .iter()
                .filter(|steal| steal.wearer == self.entity)
                .filter(|steal| steal.amount > 0 || !debuff_immune)
                .map(|steal| steal.amount)
                .sum();
            if delta_mp != 0 {
                self.now.astral_mana_delta = delta_mp;
                self.now.max_mana =
                    (self.now.max_mana + Fixed::from_int(delta_mp)).max(Fixed::ZERO);
            }
        }
        if self.active_rank(AbilityId::EQUILIBRIUM).is_some() {
            let ms_milli = OBSIDIAN_DESTROYER_EQUILIBRIUM_V
                .mana_as_ms
                .value
                .talented(0, |k| {
                    stat_talent_learned(self.cx.seats, self.entity, self.book, k)
                })
                .0;
            if ms_milli > 0 {
                let mana = self.cx.mana.get(self.entity);
                let held = mana.map_or(self.now.max_mana, |pool| pool.mana);
                self.now.move_speed += held.mul_ratio(ms_milli, 100_000);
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
        if self.intermediate.nyx_burrowed {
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
        let hero_items = self.kind.kind == dotaoss_proto::UnitKind::Hero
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
            let flat = dotaoss_core::widened(self.item_true_sight.to_int(), self.now.aoe_bonus);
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
                let resists_as_slow = self.is_insurmountable();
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
            let stance = super::troll_warlord::battle_stance_armor(
                self.book,
                self.now.attack_speed,
                base_as,
            );
            add_flat_armor(&mut self.now, &mut self.sums, self.illusion, stance);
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
                dotaoss_core::ability_rank_value(
                    &rules::BRILLIANCE_AURA_MANA_REGEN_AMP_PCT,
                    usize::from(s.level - 1),
                )
            } else {
                0
            };
        let regen = settled_regen(
            self.kind,
            self.carried,
            self.sums.extra_regen,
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
            self.working.iter().map(|held| {
                (
                    held.kind,
                    self.cx.modifiers.stat_buff(held),
                    self.cx.modifiers.delta(held),
                )
            }),
            self.sums.mana_regen_amp_pct + extra_mana_regen_amp_pct,
        );
        self.intermediate.extra_mana_regen_amp_pct = extra_mana_regen_amp_pct;
        self.intermediate.pixie_hp_amp_pct = pixie_hp_amp_pct;
        self.intermediate.pixie_mp_amp_pct = pixie_mp_amp_pct;
        self.intermediate.regen = regen;
    }

    fn apply_bonus_regeneration(&mut self) {
        let regen = &mut self.intermediate.regen;
        if self.intermediate.talent_hp_regen_milli != 0 {
            regen.hp += Fixed::from_ratio(
                self.intermediate.talent_hp_regen_milli,
                1000 * rules::TICKS_PER_SECOND as i32,
            );
        }
        if self.intermediate.dragon_blood_regen_milli != 0 {
            regen.hp += Fixed::from_ratio(
                self.intermediate.dragon_blood_regen_milli,
                1000 * rules::TICKS_PER_SECOND as i32,
            );
        }
        if let Some(total_mult) = self.intermediate.scarab_multiplier {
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
        if self.intermediate.talent_mp_regen_milli != 0
            || self.intermediate.dumb_luck_mp_regen_milli != 0
        {
            let mut mp = Fixed::from_ratio(
                self.intermediate.talent_mp_regen_milli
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
            self.now.temp_mana_room = None;
            regen.mana = Fixed::ZERO;
        }
    }

    fn clamp_armor_and_rebase_pools(&mut self) {
        if self.sums.total_armor_pct != 0 {
            // Dota 7.42a (build 7029): the share (Metamorphic Mandible's) is one of the armor a unit
            // has, not of what is taken off it: 6.17 less 20 comes to -15.68.
            let cut = i64::from(self.sums.armor_cut.raw) * Stats::ARMOR_SUBUNITS;
            let held = self.now.armor_for_damage() + cut;
            let factor = (i64::from(self.sums.total_armor_pct) + 100).max(0);
            let share = if held > 0 {
                held.saturating_mul(factor) / 100
            } else {
                held
            };
            self.now.set_armor_for_damage(share - cut);
        }
        if let Some(floor) = self.now.min_armor {
            self.now.set_armor_for_damage(
                self.now
                    .armor_for_damage()
                    .max(i64::from(floor.raw) * Stats::ARMOR_SUBUNITS),
            );
        }
        let before = self.cx.stats.get(self.entity).copied();
        if let (Some(before), Some(pool)) = (before, self.cx.mana.get(self.entity)) {
            self.now.overflow_mana = overflow_mana(&before, &self.now, pool.mana);
            self.now.max_mana += self.now.overflow_mana;
        }
        follow_pools(
            before,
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
            regen.hp += dotaoss_core::share_regen(carried, self.now.max_hp, self.now.max_hp - hp);
        }
        if self.intermediate.pixie_hp_amp_pct != 0 && regen.hp > Fixed::ZERO {
            regen.hp = scaled(regen.hp, 100 + self.intermediate.pixie_hp_amp_pct);
        }
        for held in self.working.iter() {
            let milli_pct = if held.effect_id() == EffectId::WISP_OVERCHARGE
                && let Some(crate::game::ModifierRuntime::OverchargeRegen(mp)) =
                    self.cx.modifiers.runtime(held)
            {
                Some(mp)
            } else if held.effect_id() == EffectId::MINIBOSS_ALLEVIATION_ACTIVE {
                Some(dotaoss_core::TORMENTOR_ALLEVIATION_REGEN_MILLI_PCT)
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
        let mad_regen = self
            .active_rank(AbilityId::MUTUALLY_ASSURED_DESTRUCTION)
            .map_or(Fixed::ZERO, |_| {
                mad_mana_regen(self.intermediate.wearer.hero_level, self.now.max_mana)
            });
        let regen = &mut self.intermediate.regen;
        if self.sums.hp_regen_amp_pct != 0 && regen.hp > Fixed::ZERO {
            regen.hp = scaled(regen.hp, (100 + self.sums.hp_regen_amp_pct).max(0));
        }
        regen.hp = regen.hp.max(Fixed::ZERO);
        let health = super::restoration::gain(regen.hp, self.now.restoration);
        self.now.hp_regen = health.amount;
        self.now.hp_regen_redirect = health.redirected;
        self.now.mana_regen = if self.working.has(EffectId::EMPOWERED_MANA_BREAK_DEBUFF) {
            Fixed::ZERO
        } else {
            regen.mana + mad_regen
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
        if self
            .cx
            .pending_splits
            .iter()
            .any(|split| split.hero == self.entity)
        {
            self.now.invulnerable = true;
            self.now.out_of_world = true;
        }
    }

    fn apply_demo_no_damage(&mut self) {
        if self
            .cx
            .seats
            .iter()
            .any(|seat| seat.invulnerable && seat.unit == Some(self.entity))
        {
            self.now.take_no_damage = true;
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
    let levels = cx.level.get(entity).map_or(0, |level| {
        dotaoss_core::Rank::learned(level.0).map_or(0, |rank| rank.index() as i32)
    });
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
    moon_shard: bool,
}

impl InventoryTraits {
    fn observe(&mut self, stack: &crate::game::ItemStack) {
        self.scepter |= stack.id == dotaoss_core::SCEPTER_ITEM;
        self.moon_shard |= stack.id == dotaoss_core::MOON_SHARD_ITEM;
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
    holder_slot: Option<dotaoss_proto::SlotId>,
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
                .is_some_and(|seat| dotaoss_core::has_talent_key_of(seat.hero, book.talents, key))
    })
}

fn has_item_debuff_immunity(modifiers: &Modifiers) -> bool {
    modifiers.active().any(|held| {
        crate::game::checked_item_modifier(held.kind).is_some_and(|template| template.debuff_immune)
    })
}

fn wears_effect(modifiers: Option<&Modifiers>, effect: EffectId) -> bool {
    modifiers.is_some_and(|row| row.active().any(|held| held.effect_id() == effect))
}

fn apply_morph_attack_form(now: &mut Stats, forms: &[crate::game::MorphForm], entity: Entity) {
    if let Some(form) = forms.iter().find(|form| form.owner == entity && form.worn) {
        now.primary = match form.primary_attribute {
            Some(0) => Some(dotaoss_proto::Attribute::Strength),
            Some(1) => Some(dotaoss_proto::Attribute::Agility),
            Some(2) => Some(dotaoss_proto::Attribute::Intelligence),
            _ => None,
        };
        now.projectile_speed = form.projectile_speed;
        now.attack_range = form.attack_range;
        now.move_speed = form.move_speed;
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
            dotaoss_core::heroes::dragon_knight::data::NPC_DOTA_HERO_DRAGON_KNIGHT.projectile_speed,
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
            (h.effect_id() == EffectId::METAMORPHOSIS)
                .then(|| table.cached_radius(h).unwrap_or(0).max(0) as usize)
        })
    });
    if let Some(meta_lvl) = meta_level {
        if now.projectile_speed.is_none() {
            now.projectile_speed = Some(Fixed::from_int(
                dotaoss_core::heroes::terrorblade::data::NPC_DOTA_HERO_TERRORBLADE.projectile_speed,
            ));
        }
        let meta_data = &TERRORBLADE_METAMORPHOSIS_V;
        let meta_bat_ms = meta_data.base_attack_time.at(meta_lvl).0;
        if meta_bat_ms > 0 {
            bat.base = meta_bat_ms as u32;
        }
    }
    crate::game::true_form_melee_stats(now, modifiers, table);
    super::undying::apply_bite_attack_form(now, modifiers);
}

/// Leaves no attribute below zero. Returns how far below it Strength stood.
fn floor_attributes(attributes: &mut Attributes) -> Fixed {
    let owed = (Fixed::ZERO - attributes.strength).max(Fixed::ZERO);
    for attribute in [
        &mut attributes.strength,
        &mut attributes.agility,
        &mut attributes.intelligence,
    ] {
        *attribute = (*attribute).max(Fixed::ZERO);
    }
    owed
}

fn add_attributes(attributes: &mut Attributes, delta: dotaoss_core::StatDelta) {
    for (attribute, value) in [
        (&mut attributes.strength, delta.str_tenths),
        (&mut attributes.agility, delta.agi_tenths),
        (&mut attributes.intelligence, delta.int_tenths),
    ] {
        *attribute += Fixed::from_ratio(i32::from(value), 10);
    }
}

#[allow(clippy::too_many_arguments)]
fn stacked_attributes(
    now: &mut Stats,
    sums: &mut Sums,
    effect: EffectId,
    stacks: u16,
    per_stack: dotaoss_core::StatDelta,
    kind: &UnitDef,
    levels: i32,
    broken: bool,
) {
    if effect == dotaoss_proto::EffectId::COLOSSAL {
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
        && dotaoss_core::effect_def(effect)
            .is_some_and(|row| row.break_policy == dotaoss_core::BreakPolicy::SuppressEffect);
    if super::is_bladeform_effect(effect) && stacks > 0 && !suppress_on_break {
        let base_agi = kind.attributes.agility + kind.per_level.attributes.over(levels).agility;
        let hero_level = (levels + 1).clamp(1, i32::from(u8::MAX)) as u8;
        let values = |value: &dotaoss_core::Lv, rank: usize| {
            value.held_at_hero_level(rank, hero_level, |_| false)
        };
        let laying = dotaoss_core::Laying::new(0, &values)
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

/// What of a wearer decides which modifiers work on it, and how strongly.
#[derive(Clone, Copy)]
struct WearerForm {
    counts_as_melee: bool,
    debuff_immune: bool,
    spell_immune: bool,
}

impl<'a> WorkingModifiers<'a> {
    fn new(
        table: &crate::game::ModifierTable,
        row: Option<&'a Modifiers>,
        journey: Option<&'a Modifier>,
        bag: Option<&crate::game::Inventory>,
        holder: Option<dotaoss_proto::SlotId>,
        WearerForm {
            counts_as_melee,
            debuff_immune,
            spell_immune,
        }: WearerForm,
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
                let values = resistance_values(held, table, !counts_as_melee);
                for (sources, value) in resistance.iter_mut().zip(values) {
                    sources.add(value);
                }
            }
            working.reveals |= held.kind.reveals();
            working.silences |= held.kind.controls(dotaoss_core::Control::Silence);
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
        let effect = held.effect_id();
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
        now.move_speed +=
            Fixed::from_int(SPECIAL_BONUS_UNIQUE_BEASTMASTER_5_V.bonus_ms.first().int());
    }
    if book.has_talent_key("special_bonus_unique_beastmaster_6") {
        now.max_hp += Fixed::from_int(SPECIAL_BONUS_UNIQUE_BEASTMASTER_6_V.bonus_hp.first().int());
    }
    // His beasts take theirs as they are summoned; Break takes no talent away.
    if can_attack && wearer.hero && !wearer.illusion {
        sums.bonus_damage += book
            .lv_talented(&BEASTMASTER_INNER_BEAST_V.bonus_damage, 0)
            .trunc();
    }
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
                            if flags.has(dotaoss_core::ModFlags::UNSLOWABLE)
                    ) || crate::game::checked_item_modifier(held.kind).is_some_and(|t| {
                        t.flags.has(dotaoss_core::ModFlags::UNSLOWABLE)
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

    /// A change in percent finer than a basis point: a slow part way through its fade.
    fn change_fraction(&mut self, pct: Fixed) {
        if pct >= Fixed::ZERO {
            self.fractional_pct += pct;
        } else if !self.hasted {
            self.fractional_pct += scaled_bp(pct, self.slow_keep_bp);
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

fn scarab_metabolism_multiplier(book: Option<&AbilityBook>, burrowed: bool) -> i32 {
    let talent_mult = book
        .map_or(1, |book| {
            NYX_ASSASSIN_SCARAB_METABOLISM_V
                .multiplier
                .value
                .talented(0, |key| book.has_talent_key(key))
                .int()
        })
        .max(1);
    let burrow_mult = if burrowed {
        NYX_ASSASSIN_BURROW_V
            .scarab_metabolism_multiplier
            .first()
            .int()
            .max(1)
    } else {
        1
    };
    talent_mult.max(burrow_mult)
}

/// Health and mana mended each tick by a unit's kind, what it carries, its
/// attributes and the modifiers on it that work.
fn settled_regen(
    kind: &UnitDef,
    carried: Option<Carried>,
    per_second: Regen,
    attributes: Attributes,
    max: Regen,
    working: impl Iterator<Item = (ModifierKind, Option<(Buff, u8)>, dotaoss_core::StatDelta)>,
    extra_mana_regen_amp_pct: i32,
) -> Regen {
    let mut extra = carried.map_or(Regen::NONE, |carried| Regen {
        hp: carried.hp_regen,
        mana: carried.mana_regen,
    });
    extra.hp += dotaoss_core::per_tick(per_second.hp);
    extra.mana += dotaoss_core::per_tick(per_second.mana);
    let mut regen = dotaoss_core::regen_with_buffs(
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

/// Moves the pools with their maximums: by default each keeps its filled
/// fraction, and a unit with no stats behind it yet stands up full.
/// `extra_hp_bonus` (Infest, Shapeshift, Wolf Bite) is added flat on gain and
/// clamps current HP to the new maximum on loss; Morphling's Attribute Shift
/// adds/removes flat HP per Strength; OD's Astral Imprisonment preserves current
/// mana; and Soul Ring's temporary overflow mana survives `max_mana` changes.
fn follow_pools(
    before: Option<Stats>,
    now: &Stats,
    health: Option<&mut Health>,
    mana: Option<&mut Mana>,
) {
    if let Some(hp) = health {
        hp.hp = before.map_or(now.max_hp, |before| {
            let mut cur_hp = hp.hp;
            let mut cur_max = before.max_hp;
            let shift_delta = now.shift_hp_bonus - before.shift_hp_bonus;
            if shift_delta != 0 {
                let delta = Fixed::from_int(shift_delta);
                cur_max = (cur_max + delta).max(Fixed::ONE);
                cur_hp = if cur_hp > Fixed::ZERO {
                    (cur_hp + delta).clamp(Fixed::ONE.min(cur_hp), cur_max)
                } else {
                    Fixed::ZERO
                };
            }
            let extra_delta = now.extra_hp_bonus - before.extra_hp_bonus;
            if extra_delta != 0 {
                let delta = Fixed::from_int(extra_delta);
                cur_max = (cur_max + delta).max(Fixed::ONE);
                if cur_hp > Fixed::ZERO {
                    cur_hp = if delta > Fixed::ZERO {
                        (cur_hp + delta).min(cur_max)
                    } else {
                        cur_hp.min(cur_max)
                    };
                }
            }
            follow(cur_hp, cur_max, now.max_hp)
        });
    }
    if let Some(mp) = mana {
        // The whole pool, what overflows included, keeps to the maximum that lasts.
        mp.mana = before.map_or(now.max_mana, |before| {
            let (was, is) = (lasting_before(&before, now), now.lasting_max_mana());
            let held = if was == is || was <= Fixed::ZERO {
                mp.mana
            } else {
                mp.mana.mul_ratio(is.raw, was.raw)
            };
            held.clamp(Fixed::ZERO, now.max_mana)
        });
    }
}

/// The maximum mana that lasted before, with what Astral Imprisonment has taken or given since:
/// that leaves the mana held as it is.
fn lasting_before(before: &Stats, now: &Stats) -> Fixed {
    let astral = Fixed::from_int(now.astral_mana_delta - before.astral_mana_delta);
    (before.lasting_max_mana() + astral).max(Fixed::ZERO)
}

/// The room in the maximum for temporary mana (Soul Ring's) the pool had none left for, `now` still
/// without it. Dota 7.42a (build 7029) makes it as the mana comes and keeps it until the grant is
/// over, however much is spent; of two grants, the one that is over takes its own room alone, and
/// with it whatever was regained there. A maximum that changes meanwhile has it made again out of
/// what is still held past the old one.
///
/// It never exceeds the room of the grants that are on, so no change of the mana held within the
/// maximum changes it: the stat cache need not follow one.
fn overflow_mana(before: &Stats, now: &Stats, mana: Fixed) -> Fixed {
    let Some(room) = now.temp_mana_room else {
        return Fixed::ZERO;
    };
    let past = (mana - before.lasting_max_mana()).max(Fixed::ZERO);
    let made = if lasting_before(before, now) == now.max_mana {
        past.max(before.overflow_mana)
    } else {
        past
    };
    made.min(room)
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
    let feast = feasting(&dotaoss_core::Laying::unbonused(level)).delta;
    now.attack_speed += Fixed::from_int(i32::from(feast.attack_speed));
    if book.is_some_and(|book| book.has_talent(Talent::FeastAttackSpeed)) {
        now.attack_speed += Fixed::from_int(rules::TALENT_FEAST_ATTACK_SPEED);
    }
    pace.change_bp(feast.move_speed_bp);
}

/// Adds what the inventory proper carries as shares of what the attributes
/// already brought: of the maximum mana, of the base pace and what agility
/// adds to it, and of the magic the base resistance (intelligence's
/// included) lets through.
fn add_carried_shares(now: &mut Stats, carried: &Carried, illusion: bool, base_attack_speed: i32) {
    add_magic_resistance(now, kept(illusion, carried.magic_resist_bp), false);
    if carried.mana_pct != 0 {
        now.max_mana += now.max_mana * Fixed::from_ratio(carried.mana_pct, 100);
    }
    if carried.hp_pct != 0 {
        // The whole points of the share its tooltip tells. Dota 7.42a (build 7029) adds the share of
        // what the maximum comes to with it: 1778 out of 1690 by 5 %, not 1774.
        now.max_hp = Fixed::from_int(scaled(now.max_hp, 100 + carried.hp_pct).to_int());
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
    /// What the effects on the unit set its pace to outright, hold it above or below: Dota's
    /// `MOVESPEED_ABSOLUTE`, `MOVESPEED_ABSOLUTE_MIN` and `MOVESPEED_LIMIT`.
    move_rule: dotaoss_core::MoveRule,
    /// Base movement speed override set by Hex (`MODIFIER_PROPERTY_MOVESPEED_BASE_OVERRIDE`).
    hex_base_speed: Option<i32>,
    /// Added to the base attack damage, in basis points of it.
    damage_bp: i32,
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
    /// The points of armor taken off, which no such percentage scales.
    armor_cut: Fixed,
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
    /// Health and mana a second that modifiers give.
    extra_regen: Regen,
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
            move_rule: dotaoss_core::MoveRule::NONE,
            hex_base_speed: None,
            damage_bp: 0,
            outgoing_attack_pct: 0,
            bonus_damage: 0,
            bonus_spread: 0,
            attack_speed_pct: 0,
            total_armor_pct: 0,
            armor_cut: Fixed::ZERO,
            incoming_damage_bp: 0,
            zero_vision: false,
            restoration_cut_bp: 0,
            restoration_amp_bp: 0,
            incoming_heal_amp_bp: 0,
            restoration_neg_bp: 0,
            restoration_blocked: false,
            restoration_redirect_pct: 0,
            extra_regen: Regen::NONE,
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

    /// Amplifies heals alone by a percentage.
    fn add_heal_amp(&mut self, percent: i32) {
        self.incoming_heal_amp_bp = dotaoss_core::diminishing_both(
            self.incoming_heal_amp_bp,
            percent.clamp(0, 100) * (rules::NOMINAL_BP / 100),
        );
    }

    fn add_restoration_mod(&mut self, mod_bp: i32) {
        if mod_bp > 0 {
            self.restoration_amp_bp =
                dotaoss_core::diminishing_both(self.restoration_amp_bp, mod_bp);
        } else if mod_bp < 0 {
            self.restoration_neg_bp =
                dotaoss_core::diminishing_both(self.restoration_neg_bp, -mod_bp);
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
        return book.lv_talented(&data.visage_base_damage, level).trunc();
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
        book.talented(damage, level).trunc() - damage.at(level).int()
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

pub fn effective_blight_armor_cut<'a>(mods: impl Iterator<Item = &'a Modifier>) -> Fixed {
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

/// The attack damage as Dota 7.42a (build 7029) works it out. A percentage of base damage (Empower,
/// Howl) scales each roll of the base and no bonus; one of outgoing damage (Breathe Fire, Enfeeble)
/// scales the roll with every bonus. An illusion deals its base damage, its greatest roll with what
/// raises that alone (Weighted Dice), and only the latter changes it.
///
/// More than all of the base damage can be taken off, and what is then below nothing comes off the
/// bonuses; of such a base the greatest roll makes the least hit.
///
/// The number shown is none of these: it is the average base damage with the whole points either
/// percentage makes of it and every bonus as it is, an illusion's like its hero's. With a Rapier on
/// 83 to 283, Breathe Fire shows 502 for 560 and takes 32 % off every hit.
fn attack_damage(now: &mut Stats, sums: &Sums, illusion: bool) {
    let share = |base: i32, bp: i32| {
        (i64::from(base) * i64::from(bp) / i64::from(rules::NOMINAL_BP)) as i32
    };
    let least = now.damage;
    let most = least + now.damage_spread;
    let average = least + now.damage_spread / 2;
    now.shown_attack_damage = average
        + share(average, sums.damage_bp)
        + share(average, sums.outgoing_attack_pct * 100)
        + sums.bonus_damage
        + sums.bonus_spread / 2;
    let (base_bp, bonus_least) = if illusion {
        (0, 0)
    } else {
        (sums.damage_bp, sums.bonus_damage)
    };
    let bonus_most = bonus_least + sums.bonus_spread;
    let keep = (100 + sums.outgoing_attack_pct).max(0);
    let outgoing = |damage: i32| (i64::from(damage) * i64::from(keep) / 100) as i32;
    let hit = |roll: i32, bonus: i32| outgoing(roll + share(roll, base_bp) + bonus);
    now.panel_base_attack_damage = least;
    now.panel_base_attack_spread = now.damage_spread;
    now.base_attack_damage = outgoing(least);
    now.base_attack_spread = outgoing(now.damage_spread);
    let ends = [hit(least, bonus_least), hit(most, bonus_most)];
    now.damage = ends[0].min(ends[1]);
    now.damage_spread = ends[0].max(ends[1]) - now.damage;
}

/// Who wears what is on a unit, as its modifiers read it: `base_armor`, what
/// a share of its base armor is taken of, whether it is a hero, whether it is
/// an illusion, and whether the fountain's buff shelters it.
#[derive(Clone, Copy, Default)]
struct Wearer {
    base_armor: i64,
    health_fraction: Fixed,
    hero: bool,
    creep_hero: bool,
    /// Whether its attacks launch a missile.
    ranged: bool,
    /// Whether items treat it as melee: those it uses, and those it is hit with.
    counts_as_melee: bool,
    illusion: bool,
    sheltered_by_fountain: bool,
    night: bool,
    hero_level: u8,
    broken: bool,
    artifact_potency: i32,
    melee_range_bonus: i32,
    finger_kills: u32,
    finger_per_kill: i32,
}

/// A bonus as a unit keeps it: an illusion keeps none of a bonus of attack
/// damage or magic resistance, but every cut of them.
fn kept<T: Ord + Default>(illusion: bool, bonus: T) -> T {
    if illusion {
        bonus.min(T::default())
    } else {
        bonus
    }
}

/// Adds to a unit's armor, or takes off it, so many points. An illusion has its base armor alone:
/// no points raise or cut it, only shares do.
fn add_flat_armor(now: &mut Stats, sums: &mut Sums, illusion: bool, armor: Fixed) {
    if illusion {
        return;
    }
    now.armor += armor;
    sums.armor_cut += (-armor).max(Fixed::ZERO);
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
            Some(dotaoss_proto::Attribute::Strength) => {
                now.attributes.strength += Fixed::from_int(carried.primary_stat);
            }
            Some(dotaoss_proto::Attribute::Agility) => {
                now.attributes.agility += Fixed::from_int(carried.primary_stat);
            }
            Some(dotaoss_proto::Attribute::Intelligence) => {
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
        dotaoss_core::resist_both(now.enemy_knockback_resist_bp, carried.knockback_resist_bp);
    now.all_knockback_resist_bp =
        dotaoss_core::resist_both(now.all_knockback_resist_bp, carried.all_knockback_resist_bp);
    if carried.incoming_damage_pct != 0 {
        sums.incoming_damage_bp += carried.incoming_damage_pct * 100;
    }
    if carried.outgoing_damage_pct != 0 {
        let delta = carried.outgoing_damage_pct * rules::NOMINAL_BP / 100;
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
    sums.bonus_damage += carried.damage;
    sums.damage_bp += carried.base_damage_pct * 100;
    now.damage_to_creeps += kept(illusion, carried.damage_to_creeps);
    now.attack_speed += Fixed::from_int(carried.attack_speed);
    sums.attack_speed_pct += carried.attack_speed_pct;
    add_flat_armor(now, sums, illusion, carried.armor);
    sums.boots_speed = sums.boots_speed.max(Fixed::from_int(carried.move_speed));
    now.move_speed += Fixed::from_int(carried.lace_speed + carried.flat_move_speed);
    // Dota 7.42a (build 7029): the share comes off the vision of the unit's own, 800 by night with a
    // Moon Shard and Manic to 1040.
    if carried.vision_reduce_pct != 0 {
        let keep = (100 - carried.vision_reduce_pct).clamp(0, 100);
        now.vision = now.vision * Fixed::from_ratio(keep, 100);
    }
    if night && carried.night_vision != 0 {
        now.vision += Fixed::from_int(carried.night_vision);
    }
    now.evasion = carried.evasion;
    now.lifesteal_bp += carried.lifesteal_pct * 100;
    now.attack_heal += carried.attack_heal;
    now.roll_count = now.roll_count.max(kept(illusion, carried.roll_count));
    sums.bonus_spread += carried.max_damage;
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

/// The speed Keeper of the Light's Bright Speed gives, which his Spirit Form amplifies.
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
                .any(|slot| slot.id == dotaoss_proto::AbilityId::BRIGHT_SPEED && slot.level > 0)
    }) else {
        return Fixed::ZERO;
    };
    let bonus = dotaoss_core::heroes::keeper_of_the_light::stats::bright_speed_pace(intelligence);
    if spirit_form {
        let amp = book
            .lv_talented(&KEEPER_OF_THE_LIGHT_SPIRIT_FORM_V.movement_speed, 0)
            .trunc();
        bonus * Fixed::from_ratio(100 + amp, 100)
    } else {
        bonus
    }
}

fn add_magic_resist_pct(now: &mut Stats, pct: i32, immunity: bool) {
    if pct != 0 {
        let resist_bp =
            (pct * rules::NOMINAL_BP / 100).clamp(rules::MIN_MAGIC_RESIST_BP, rules::NOMINAL_BP);
        add_magic_resistance(now, resist_bp, immunity);
    }
}

fn eval_hero_level_milli(
    val: &dotaoss_core::AbilityValue,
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
        if let dotaoss_core::Bonus::HeroLevels { add, every } = bonus
            && hero_level > 0
            && every > 0
        {
            out = out.saturating_add(add.0.saturating_mul(i32::from(hero_level / every)));
        }
    }
    out
}

/// Folds a restoration amplification (`mod_bp > 0`) or reduction (`mod_bp < 0`)
/// multiplicatively onto `factor_bp` in fixed-point basis points, clamped `>= 0`.
pub fn scale_restoration(factor_bp: i32, mod_bp: i32) -> i32 {
    let mult = i64::from(rules::NOMINAL_BP)
        .saturating_add(i64::from(mod_bp))
        .max(0);
    (i64::from(factor_bp) * mult / i64::from(rules::NOMINAL_BP)).clamp(0, i64::from(i32::MAX))
        as i32
}

/// A value at a basis-point scale, where [`rules::NOMINAL_BP`] leaves it as
/// it is.
pub fn scaled_bp(value: Fixed, bp: i32) -> Fixed {
    let raw = i64::from(value.raw) * i64::from(bp) / i64::from(rules::NOMINAL_BP);
    Fixed {
        raw: raw.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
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

/// What the three attributes are worth, added to whatever already stands.
///
/// Read after everything that adds attributes and before anything that reads
/// what they pay for.
fn from_attributes(now: &mut Stats, secondary_pct: i32, damage_pct: i32) {
    let has = now.attributes;
    now.max_hp = sat_fixed_add(
        now.max_hp,
        sat_fixed_int(dotaoss_core::strength_health(has.strength)),
    );
    now.max_mana = sat_fixed_add(
        now.max_mana,
        sat_fixed_int(dotaoss_core::intelligence_mana(has.intelligence)),
    );
    // Into the base resistance, which what multiplies resistance reads; the
    // base with what is applied to it is held between none and all.
    now.magic_resist = now
        .magic_resist
        .plus(MagicResist::of_intelligence(has.intelligence))
        .clamp(MagicResist::NONE, MagicResist::FULL);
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
        ..Growth::default()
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
        attributes: kind.attributes
            + kind.per_level.attributes.over(levels)
            + kind.per_upgrade.attributes.over(steps),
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
        magic_resist: MagicResist::basis_points(kind.magic_resist_pct * 100),
        move_speed: sat_fixed_int(kind.move_speed.saturating_add(up.move_speed)),
        turn_rate: if dotaoss_core::unit_facing_policy(kind.kind, kind.facing_class)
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

#[cfg(test)]
pub(crate) const fn empty_for_test() -> Stats {
    BASE_STATS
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
    panel_base_attack_damage: 0,
    panel_base_attack_spread: 0,
    shown_attack_damage: 0,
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
    magic_resist: MagicResist::NONE,
    immunity_magic_resist: MagicResist::NONE,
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
    lifesteal_bp: 0,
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
    temp_mana_room: None,
    overflow_mana: Fixed::ZERO,
    shift_hp_bonus: 0,
    extra_hp_bonus: 0,
    astral_mana_delta: 0,
    damage_taken_bp: rules::NOMINAL_BP,
    restoration: Restoration::WHOLE,
    heal_restoration: Restoration::WHOLE,
    outgoing_heal_bp: rules::NOMINAL_BP,
    outgoing_ally_heal_amp_bp: 0,
    counts_as_melee: true,
    illusion_attack_taken_bp: rules::NOMINAL_BP,
    slow_resist_bp: 0,
    accuracy: Odds::NEVER,
    move_speed: Fixed::ZERO,
    speed_outside_cyclone: None,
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
    tree_perched: false,
    unobstructed_movement: false,
    tree_walking: false,
    forced_move_immune: false,
    phased: false,
    out_of_world: false,
    banished_hull: false,
    disrupted: false,
    cyclone: false,
    invulnerable: false,
    take_no_damage: false,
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
    damage_blocks: [None; dotaoss_core::MAX_DAMAGE_BLOCKS],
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

fn resistance_values(
    held: &Modifier,
    modifiers: &crate::game::ModifierTable,
    ranged: bool,
) -> [i32; 3] {
    let mut values = match held.kind {
        ModifierKind::Spell { .. }
        | ModifierKind::ItemBuff { .. }
        | ModifierKind::StatBuff { .. } => {
            let stats = [
                Stat::SlowResistPct,
                Stat::StatusResistPct,
                Stat::IllusionAttackReductionPct,
            ];
            modifiers
                .stat_buff_for(held, ranged)
                .map_or([0; 3], |(buff, level)| {
                    stats.map(|stat| buff.get(stat, level) * 100)
                })
        }
        ModifierKind::Journey { ability, .. } => [
            dotaoss_core::migration_of(ability).map_or(0, |policy| policy.slow_resist_pct * 100),
            0,
            0,
        ],
        ModifierKind::StatMod { effect, .. } => {
            let delta = modifiers.delta(held);
            let slow = match effect {
                EffectId::WARLOCK_GOLEM_IMMOLATION => {
                    WARLOCK_RAIN_OF_CHAOS_V.bonus_slow_resistance.at(0).int()
                }
                _ => 0,
            };
            [slow * 100, i32::from(delta.status_resist_pct) * 100, 0]
        }
        ModifierKind::Stacks { effect, stacks, .. } => {
            let per_stack = modifiers.delta(held);
            let slow_bp = if effect == EffectId::OVERPOWER {
                crate::game::World::effect_stat(
                    effect,
                    &dotaoss_core::Laying::unbonused(0).with_stacks(stacks),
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

fn super_bloom_value(value: &dotaoss_core::Lv) -> i32 {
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
                .find(|slot| slot.id == dotaoss_proto::AbilityId::STICKY_NAPALM)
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
        now.shown_attack_damage = now.shown_attack_damage.max(now.damage);
    }
}

fn apply_shrink_ray_to_pool(now: &mut Stats, working: &WorkingModifiers<'_>) {
    let shrink_ray = EffectId::TINKER_SHRINK_RAY;
    let stacks: i32 = working
        .effect(shrink_ray)
        .filter_map(|held| match held.kind {
            ModifierKind::Stacks { stacks, .. } => Some(i32::from(stacks)),
            _ => None,
        })
        .sum();
    let per_stack = -i32::from(
        crate::game::World::effect_stat(shrink_ray, &dotaoss_core::Laying::unbonused(0)).max_hp_pct,
    );
    if stacks > 0 && per_stack > 0 {
        // Each takes its share of what those before it left.
        for _ in 0..stacks {
            now.max_hp = scaled(now.max_hp, 100 - per_stack.min(99));
            if now.max_hp <= Fixed::ONE {
                break;
            }
        }
        now.max_hp = now.max_hp.max(Fixed::ONE);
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

fn mad_mana_regen(hero_level: u8, max_mana: Fixed) -> Fixed {
    let pct_milli = eval_hero_level_milli(
        TECHIES_MUTUALLY_ASSURED_DESTRUCTION_V
            .bonus_mana_as_mana_regen
            .value,
        hero_level,
        None,
        false,
    );
    Fixed {
        raw: (i64::from(max_mana.raw) * i64::from(pct_milli)
            / (100_000 * i64::from(rules::TICKS_PER_SECOND)))
        .max(0) as i32,
    }
}
