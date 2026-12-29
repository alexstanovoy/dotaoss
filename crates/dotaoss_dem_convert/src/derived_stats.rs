//! The combat stats of a unit, worked out of what it is, holds, has learned and wears.

mod scripted_modifiers;

use dotaoss_core::heroes::kez::data::KEZ_SWITCH_WEAPONS_V as KEZ_WEAPONS;
use dotaoss_core::{
    Buff, CarriedItem, MagicResist, MoveFold, MoveRule, Odds, Stat, StatDelta, StatTalent, UnitDef,
    percent_to_bp, rules, stat_points,
};
use dotaoss_proto::limits::INVENTORY_SLOTS;
use dotaoss_proto::{
    AbilityId, AbilityView, Attributes, EffectId, Fixed, HeroId, ItemId, ItemView,
    NeutralEquipmentView, SlotId, TalentSlot, Talents, Team, UnitKind,
};

use crate::attack_damage::DamageChange;
use crate::fields::{MOST, believed, f32_to_fixed};
use crate::kit::fights_with_sai;
use crate::modifiers::UnitModifierFlags;

use scripted_modifiers::Marks;
pub(crate) use scripted_modifiers::{CasterFacts, Mark, NamedChange, StatModifier};

const DIVINE_REGALIA: ItemId = ItemId(214);
const MELEE_FORM_BASE_RANGE: i32 = 150;

/// Modifier names inspected directly by `compute_derived_stats_with` even when `NamedChange`
/// carries no tabled or hand-listed stat entry, so `collect_stat_modifiers` preserves them.
pub(crate) const EXTRA_STAT_MODIFIERS: &[&str] = &[
    "modifier_monkey_king_bounce_perch",
    "modifier_hoodwink_bushwhack_trap",
    "modifier_dawnbreaker_break_of_dawn",
    "modifier_armor_per_barracks",
    "modifier_bex_madness_debuff",
    "modifier_vengefulspirit_hybrid_special",
    "modifier_grimstroke_scepter_buff",
    "modifier_winter_wyvern_arctic_burn_flight",
    "modifier_razor_static_link_buff",
    "modifier_razor_static_link_debuff",
    "modifier_viper_nethertoxin",
    "modifier_nyx_assassin_burrow",
    "modifier_item_aeon_disk_buff",
    "modifier_lycan_summon_wolves_health",
];

/// The percentage potency an artifact works at once Dormant Curio boosts it.
pub(crate) fn curio_potency() -> i32 {
    100 + dotaoss_core::item_by_key("item_dormant_curio")
        .and_then(dotaoss_core::item_def)
        .map_or(30, |def| def.value_int("item_potency"))
}

fn curio_carried(
    def: &dotaoss_core::ItemDef,
    mut carried: dotaoss_core::Carried,
    potency: i32,
) -> dotaoss_core::Carried {
    let scale = |key, value| def.curio_value(key, value, potency);
    carried.outgoing_damage_pct = scale("outgoing_damage", carried.outgoing_damage_pct);
    carried.outgoing_damage_pct = scale("bonus_damage_pct", carried.outgoing_damage_pct);
    carried.aoe_pct = scale("aoe_pct", carried.aoe_pct);
    let cast_range_key = if def.value("bonus_cast_range").is_some() {
        "bonus_cast_range"
    } else {
        "cast_range"
    };
    carried.cast_range_bonus = scale(cast_range_key, carried.cast_range_bonus);
    carried.mana_cost_cut_bp = scale("manacost_reduction", carried.mana_cost_cut_bp);
    carried.spell_lifesteal_pct = scale("spell_lifesteal", carried.spell_lifesteal_pct);
    carried
}

pub(crate) fn carried_stats(
    items: &[Option<ItemView>],
    neutral: Option<NeutralEquipmentView>,
    is_ranged: bool,
    is_illusion: bool,
    bauble_rank: u8,
) -> (dotaoss_core::Carried, bool, Fixed) {
    let snapshot = carried_stats_with_options(
        items,
        neutral,
        !is_ranged,
        is_ranged,
        is_illusion,
        bauble_rank,
        None,
        None,
        &[None; dotaoss_proto::MAX_SEATS],
        100,
    );
    (
        snapshot.carried,
        snapshot.has_active_gem,
        snapshot.boots_speed,
    )
}

#[allow(
    clippy::too_many_arguments,
    reason = "passing holder ownership and potency inputs directly alongside carried item slices"
)]
pub(crate) fn carried_stats_for_holder(
    items: &[Option<ItemView>],
    neutral: Option<NeutralEquipmentView>,
    is_ranged: bool,
    is_illusion: bool,
    bauble_rank: u8,
    holder: Option<SlotId>,
    holder_team: Option<Team>,
    seat_teams: &[Option<(SlotId, Team)>; dotaoss_proto::MAX_SEATS],
    artifact_potency: i32,
) -> (dotaoss_core::Carried, bool, Fixed) {
    let snapshot = carried_stats_with_options(
        items,
        neutral,
        !is_ranged,
        is_ranged,
        is_illusion,
        bauble_rank,
        holder,
        holder_team,
        seat_teams,
        artifact_potency,
    );
    (
        snapshot.carried,
        snapshot.has_active_gem,
        snapshot.boots_speed,
    )
}

#[derive(Default)]
struct CarriedSnapshot {
    carried: dotaoss_core::Carried,
    has_active_gem: bool,
    boots_speed: Fixed,
    carries_moon_shard: bool,
}

#[allow(
    clippy::too_many_arguments,
    reason = "passing attack-form, ownership, and potency inputs directly to carried stat computation"
)]
fn carried_stats_with_options(
    items: &[Option<ItemView>],
    neutral: Option<NeutralEquipmentView>,
    counts_as_melee: bool,
    is_ranged: bool,
    is_illusion: bool,
    bauble_rank: u8,
    holder: Option<SlotId>,
    holder_team: Option<Team>,
    seat_teams: &[Option<(SlotId, Team)>; dotaoss_proto::MAX_SEATS],
    artifact_potency: i32,
) -> CarriedSnapshot {
    let active_items = || {
        items.iter().take(INVENTORY_SLOTS).flatten().filter(|item| {
            item.mute_left().is_zero()
                && !dotaoss_core::item_muted_by_owner(
                    item.id,
                    item.owner,
                    holder,
                    holder_team,
                    |owner| {
                        seat_teams
                            .iter()
                            .flatten()
                            .find(|(slot, _)| *slot == owner)
                            .map(|(_, team)| *team)
                    },
                )
        })
    };
    // Most units of a match are creeps, which carry nothing.
    if neutral.is_none() && active_items().next().is_none() {
        return CarriedSnapshot::default();
    }
    let potency = if is_illusion || artifact_potency <= 0 {
        100
    } else {
        artifact_potency
    };
    let has_active_gem =
        !is_illusion && active_items().any(|item| item.id == ItemId::GEM_OF_TRUE_SIGHT);
    let carries_moon_shard =
        !is_illusion && active_items().any(|item| item.id == dotaoss_core::MOON_SHARD_ITEM);
    let carried = active_items()
        .map(|item| CarriedItem {
            id: item.id,
            level: item.level,
            charges: item.charges.unwrap_or(0),
            // What an attack breaks is the item's cooldown, and no illusion ever has it whole.
            passive: item.cooldown_left().is_zero() && !is_illusion,
            mode: item.mode,
        })
        .chain(neutral.and_then(|n| {
            let artifact = n.artifact?;
            (n.active() || artifact != DIVINE_REGALIA).then_some(CarriedItem {
                id: artifact,
                level: 1,
                charges: 0,
                passive: true,
                mode: None,
            })
        }))
        .chain(neutral.and_then(|n| {
            let ench = n
                .enchantment
                .filter(|ench| ench.level > 0 && Some(ench.item) != n.artifact)?;
            Some(CarriedItem {
                id: ench.item,
                level: ench.level,
                charges: 0,
                passive: true,
                mode: None,
            })
        }));
    let bauble = neutral
        .filter(|equipment| equipment.artifact == Some(dotaoss_core::ENCHANTERS_BAUBLE))
        .and_then(|equipment| equipment.enchantment)
        .filter(|enchantment| enchantment.level > 0);
    let multiplier = bauble.map_or(100, |_| {
        dotaoss_core::enchantment_multiplier(bauble_rank.max(1), potency)
    });
    let carried = dotaoss_core::carried_bonus_with_forms(
        carried,
        counts_as_melee,
        is_ranged,
        |def, carried| {
            let carried = if bauble.is_some_and(|enchantment| enchantment.item == def.id) {
                dotaoss_core::amplify_enchantment(carried, multiplier)
            } else {
                carried
            };
            if potency != 100 && neutral.is_some_and(|n| n.artifact == Some(def.id)) {
                curio_carried(def, carried, potency)
            } else {
                carried
            }
        },
    );
    let fractional_boots = bauble
        .and_then(|enchantment| {
            let def = dotaoss_core::item_def(enchantment.item)?;
            let speed = def
                .carried_for_forms(counts_as_melee, is_ranged, enchantment.level)
                .move_speed;
            Some(Fixed::from_ratio(speed * multiplier, 100))
        })
        .unwrap_or(Fixed::ZERO);
    let boots_speed = Fixed::from_int(carried.move_speed).max(fractional_boots);
    CarriedSnapshot {
        carried,
        has_active_gem,
        boots_speed,
        carries_moon_shard,
    }
}

/// Effective unit stats reconstructed from the Source 2 base fields and live modifiers.
///
/// Source 2 replays network static base armor (`m_flPhysicalArmorValue`), static base magic
/// resistance (`m_flMagicalResistanceValue`), static base move speed (`m_iMoveSpeed`), and omit
/// attack speed, status resistance, and evasion altogether. Computing them from live Source 2
/// attributes, active inventory and neutral items, learned talents, consumed upgrades, and
/// active effects follows the inputs used by `dotaoss_server`.
pub(crate) struct DerivedStats {
    pub attack_range: Fixed,
    pub attributes: Attributes,
    pub armor: Fixed,
    pub attack_speed: i32,
    pub attack_speed_fraction: u16,
    pub attack_time: u32,
    pub attack_point: u32,
    pub magic_resist: Fixed,
    pub status_resist: Fixed,
    pub evasion: Fixed,
    pub move_speed: Fixed,
    pub pace: Pace,
    pub vision_radius: Fixed,
    pub true_sight_radius: Fixed,
    pub cast_rates: Option<(i32, i32)>,
    pub cast_speed: CastSpeed,
    pub carried_cast_range_bonus: i32,
    pub slowed: bool,
    pub damage: DamageChange,
    /// The health and the mana a second that the effects it wears give it.
    pub regen_gained: (Fixed, Fixed),
}

/// What shortens the casts of a unit.
#[derive(Clone, Copy, Default)]
#[cfg_attr(
    not(any(test, feature = "viewer")),
    allow(
        dead_code,
        reason = "read by viewer activity and cast-timing unit tests"
    )
)]
pub(crate) struct CastSpeed {
    pub speed_pct: i32,
    pub time_cut_pct: i32,
}

impl CastSpeed {
    /// What a cast point comes to, worked out as the live server does.
    #[cfg(test)]
    pub(crate) fn hasten(self, point_ms: u32) -> u32 {
        let by_speed = self.speed_pct.max(0) * 100 / (100 + self.speed_pct.max(0));
        let cut = (self.time_cut_pct + by_speed).clamp(0, 99) as u32;
        point_ms.saturating_mul(100 - cut).div_ceil(100)
    }
}

/// All that a unit's speed comes of.
#[derive(Clone, Copy)]
pub(crate) struct Pace {
    base: Fixed,
    moves: bool,
    parts: MoveFold,
    share_pct: Option<i32>,
    most: Option<Fixed>,
    settled: Option<Fixed>,
    after_fold: Fixed,
}

impl Pace {
    fn speed(&self) -> Fixed {
        if !self.moves {
            return Fixed::ZERO;
        }
        let base_speed = if let Some(speed) = self.settled {
            self.most.map_or(speed, |most| speed.min(most))
        } else {
            let speed = dotaoss_core::move_speed::fold(&self.parts);
            let speed = self.share_pct.map_or(speed, |share| speed.scale_pct(share));
            self.most.map_or(speed, |most| speed.min(most))
        };
        (base_speed.max(Fixed::ZERO) + self.after_fold).max(Fixed::ZERO)
    }

    /// The speed of whoever holds another by a Tether: the other's in the place of his own with its
    /// flat bonuses, unless he starts out faster, and what hastes and slows him on it.
    pub(crate) fn tethered_to(&self, other: Fixed) -> Fixed {
        Self {
            parts: MoveFold {
                flat: other.max(self.base),
                ..self.parts
            },
            ..*self
        }
        .speed()
    }
}

pub(crate) enum DerivedUnit {
    Hero(HeroId),
    SpiritBear {
        level: u8,
        needs_attributes: bool,
    },
    Other {
        kind: UnitKind,
        def: Option<&'static UnitDef>,
    },
}

impl From<HeroId> for DerivedUnit {
    fn from(id: HeroId) -> Self {
        Self::Hero(id)
    }
}

struct ModifierContext<'a> {
    /// Whether the unit currently launches ranged attack projectiles.
    launches_missile: bool,
    /// Whether item and orb rules treat the unit as melee.
    counts_as_melee: bool,
    /// Whether Troll Warlord's Switch Stance is active in melee stance.
    troll_melee_stance: bool,
    base_range: Fixed,
    kind: UnitKind,
    level: u8,
    is_night: bool,
    scepter: bool,
    shard: bool,
    broken: bool,
    debuff_immune: bool,
    brewed_up: bool,
    overclocked: bool,
    hides: bool,
    /// Whether something that makes it invisible once it has faded has done so, revealed or not.
    faded: bool,
    in_water: bool,
    health: (Fixed, Fixed),
    mana: (Fixed, Fixed),
    missing_health_pct: u16,
    out_of_mana: bool,
    learned: &'a dyn Fn(&str) -> bool,
    ability_rank: &'a dyn Fn(AbilityId) -> u8,
}

/// A sum of what the modifiers of one unit give. However many a recording puts on it, and whatever
/// they tell, it stays within what is [`believed`].
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Sum(i32);

impl std::ops::AddAssign<i32> for Sum {
    fn add_assign(&mut self, more: i32) {
        self.0 = believed(self.0.saturating_add(more));
    }
}

impl std::ops::SubAssign<i32> for Sum {
    fn sub_assign(&mut self, less: i32) {
        self.0 = believed(self.0.saturating_sub(less));
    }
}

/// Separate sums for flat bonuses (`>= 0`) and flat slows (`< 0`), so slow resistance scales
/// negative flat move speed modifiers without reducing positive flat bonuses.
#[derive(Clone, Copy, Default)]
struct SignedSum {
    pos: Sum,
    neg: Sum,
}

impl std::ops::AddAssign<i32> for SignedSum {
    fn add_assign(&mut self, more: i32) {
        if more >= 0 {
            self.pos += more;
        } else {
            self.neg += more;
        }
    }
}

/// Two resistances in basis points as one, of which `more` may be told as more than whole.
fn resist_both(held: i32, more: i32) -> i32 {
    dotaoss_core::resist_both(held, more.min(rules::NOMINAL_BP))
}

#[derive(Default)]
struct ActiveStats {
    damage: DamageChange,
    /// Health and mana a second, in hundredths.
    regen: (i32, i32),
    armor: Fixed,
    /// The points of armor taken off, which no percentage of all armor scales.
    armor_cut: Fixed,
    base_armor_cut: Sum,
    total_armor_pct: Sum,
    illusion: bool,
    attack_speed: Sum,
    attack_speed_pct: Sum,
    attack_range: Sum,
    /// The range that what it swings gives it, however short its own.
    least_range: i32,
    /// The share of its attack range it goes without, in percent.
    range_cut_pct: i32,
    pace_flat: SignedSum,
    /// The speed a spell sets, whatever else would change it.
    settled_pace: Option<Fixed>,
    pace_bonus: Sum,
    pace_slow: Sum,
    /// Percent changes finer than a basis point: what is left of a haste or a slow that fades.
    pace_bonus_fraction: Fixed,
    pace_slow_fraction: Fixed,
    move_rule: MoveRule,
    boots_speed: Fixed,
    attribute_pace: Fixed,
    /// Flat movement speed added after the movement-speed fold and its 100 MS floor (e.g. Equilibrium).
    post_flat_pace: Fixed,
    /// Total enemy-inflicted flat attack-speed reduction tracked separately for slow-resisting units.
    enemy_as_slow: Fixed,
    /// Total enemy-inflicted percentage attack-speed reduction (e.g. Eye of Skadi) for slow-resisting units.
    enemy_as_pct_slow: i32,
    /// Strongest on-attack item armor cut (Desolator, Blight Stone, Orb of Corrosion, etc.).
    laid_blight_armor: Fixed,
    /// Strongest on-attack item movement slow in basis points (Eye of Skadi, Orb of Corrosion, etc.).
    laid_move_slow_bp: i32,
    /// Strongest on-attack item percentage attack slow (Eye of Skadi).
    laid_attack_slow_pct: i32,
    laid_attack_slow_is_enemy: bool,
    /// Strongest simultaneous Razor Plasma Field slow percentage across expanding/contracting rings.
    plasma_field_slow_pct: i32,
    /// Highest active `(priority, item_id, modifier_index)` per item `buff_family`.
    buff_families: Vec<(EffectId, (i32, u16, u8))>,
    beastmaster_speed: bool,
    cloak_speed: bool,
    slow_resist: i32,
    magic_resist: i32,
    base_magic_resist_cut: i32,
    /// How much more magic an ethereal unit takes, in percent.
    ethereal_pct: i32,
    status_resist: i32,
    cooldown_cut: i32,
    mana_cut: i32,
    evasion: Odds,
    vision: Sum,
    floor: i32,
    cap: i32,
    pace_base: Option<i32>,
    pace_override: Option<i32>,
    /// The share of its speed it walks at after all else, in percent.
    pace_share: Option<i32>,
    /// The most it moves at, whatever hastens it.
    most_pace: Option<i32>,
    /// What the river gives or takes.
    stream: Fixed,
    base_range: Option<i32>,
    range_cap: Option<i32>,
    bat_override: Option<u32>,
    bat_upper_bound: Option<u32>,
    bat_hunger_cut: u32,
    unslowable: bool,
    unbounded: bool,
    uncapped_attack_speed: bool,
    attack_speed_fraction: Fixed,
    /// What agility gives of attack speed, in percent of its usual.
    agility_speed_pct: Option<i32>,
    /// The effects whose change is in already, but for those that stack by being worn twice.
    applied: Vec<EffectId>,
    ravens_blind: bool,
    nightmare: bool,
}

/// How far a Forged Spirit of this much health attacks. Its entity tells a range of none; both go by
/// the level of Quas it was made at.
pub(crate) fn forged_spirit_range(max_health: i32) -> Fixed {
    let made = dotaoss_core::heroes::FORGED_SPIRIT_UNITS.iter();
    let nearest = made
        .map(|by_exort| &by_exort[0])
        .min_by_key(|spirit| spirit.max_hp.abs_diff(max_health));
    nearest.map_or(Fixed::ZERO, |spirit| Fixed::from_int(spirit.attack_range))
}

impl ActiveStats {
    fn add_armor(&mut self, armor: Fixed) {
        if self.illusion {
            return;
        }
        self.armor += armor;
        self.armor_cut += (-armor).max(Fixed::ZERO);
    }

    fn add_delta(&mut self, delta: StatDelta) {
        self.add_armor(Fixed::from_ratio(i32::from(delta.armor_tenths), 10));
        let total_armor = if self.illusion {
            delta.total_armor_pct.min(0)
        } else {
            delta.total_armor_pct
        };
        self.total_armor_pct += i32::from(total_armor);
        self.regen.0 = (self.regen.0).saturating_add(delta.hp_regen_hundredths);
        self.regen.1 = (self.regen.1).saturating_add(i32::from(delta.mana_regen_hundredths));
        let gained = i32::from(delta.damage);
        self.damage.whole.add(gained, delta.damage_bp);
        self.damage.outgoing_pct =
            (self.damage.outgoing_pct).saturating_add(i32::from(delta.outgoing_damage_pct));
        self.attack_speed += i32::from(delta.attack_speed);
        self.attack_range += i32::from(delta.attack_range);
        self.pace_flat += i32::from(delta.move_speed);
        let pace = delta.move_speed_bp;
        self.pace_bonus += pace.max(0);
        self.pace_slow += pace.min(0);
        let magic_resist = if self.illusion {
            delta.magic_resist_pct.min(0)
        } else {
            delta.magic_resist_pct
        };
        self.magic_resist = resist_both(self.magic_resist, i32::from(magic_resist) * 100);
        self.status_resist =
            resist_both(self.status_resist, i32::from(delta.status_resist_pct) * 100);
        self.evasion = self
            .evasion
            .or(Odds::percent(delta.evasion_pct.clamp(0, 100) as u8));
    }

    fn add_buff(&mut self, buff: Buff, level: u8, hero: bool, timing: Option<(u32, u32)>) {
        let get = |stat| buff.get(stat, level);
        let pace = get(Stat::MovePct);
        let move_speed_bp = if let Some((left, total)) = timing {
            let faded = dotaoss_core::faded(Fixed::from_int(pace), left, total);
            if faded >= Fixed::ZERO {
                self.pace_bonus_fraction += faded;
            } else {
                self.pace_slow_fraction += faded;
            }
            0
        } else {
            percent_to_bp(stat_points(pace))
        };
        self.add_delta(StatDelta {
            armor_tenths: stat_points(get(Stat::Armor).saturating_mul(10)),
            hp_regen_hundredths: get(Stat::HpRegen).saturating_mul(10),
            mana_regen_hundredths: stat_points(get(Stat::ManaRegen)),
            attack_speed: stat_points(get(Stat::AttackSpeed)),
            attack_range: stat_points(get(Stat::AttackRange)),
            move_speed: stat_points(get(Stat::MoveFlat)),
            move_speed_bp,
            magic_resist_pct: {
                let creep_resist = get(Stat::MagicResistCreepPct);
                stat_points(if hero || creep_resist == 0 {
                    get(Stat::MagicResistPct)
                } else {
                    creep_resist
                })
            },
            status_resist_pct: stat_points(get(Stat::StatusResistPct)),
            evasion_pct: stat_points(get(Stat::EvasionPct)),
            damage: stat_points(get(Stat::Damage)),
            damage_bp: percent_to_bp(stat_points(get(Stat::DamagePct))),
            outgoing_damage_pct: stat_points(get(Stat::OutgoingAttackPct)),
            ..StatDelta::ZERO
        });
        self.base_armor_cut -= get(Stat::BaseArmorPct);
        self.slow_resist = resist_both(
            self.slow_resist,
            get(Stat::SlowResistPct).saturating_mul(100),
        );
        self.cooldown_cut = dotaoss_core::diminishing_both(
            self.cooldown_cut,
            get(Stat::CooldownPct).saturating_mul(100),
        );
        self.vision += get(Stat::Vision);
    }

    fn movement_speed(
        &self,
        base: i32,
        carried: &dotaoss_core::Carried,
        talent: i32,
        slow_talent: i32,
        unbounded: bool,
    ) -> Pace {
        let resist = dotaoss_core::resist_both(
            dotaoss_core::resist_both(carried.slow_resist_bp, self.slow_resist),
            slow_talent * 100,
        );
        let kept = if self.unslowable {
            0
        } else {
            rules::NOMINAL_BP - resist
        };
        let bonus = carried.lace_speed + carried.flat_move_speed + talent + self.pace_flat.pos.0;
        let flat_slow = Fixed::from_int(self.pace_flat.neg.0).mul_ratio(kept, rules::NOMINAL_BP);
        let flat = Fixed::from_int(self.pace_base.unwrap_or(base) + bonus)
            + flat_slow
            + self.boots_speed
            + self.attribute_pace;
        let slow = i64::from(self.pace_slow.0) * i64::from(kept) / i64::from(rules::NOMINAL_BP);
        let mut parts = MoveFold {
            pct_bp: carried.move_speed_pct * 100 + self.pace_bonus.0 + slow as i32,
            fractional_pct: self.pace_bonus_fraction
                + self.pace_slow_fraction.mul_ratio(kept, rules::NOMINAL_BP),
            post_flat: self.stream,
            lowest: Fixed::from_int(rules::MIN_MOVE_SPEED)
                .mul_ratio(rules::NOMINAL_BP + resist, rules::NOMINAL_BP),
            highest: (!self.unbounded && !unbounded)
                .then(|| Fixed::from_int(rules::MAX_MOVE_SPEED.max(self.cap))),
            absolute: self.pace_override.map(Fixed::from_int),
            min: Fixed::from_int(self.floor),
            ..MoveFold::of(flat)
        };
        parts.add_rule(self.move_rule, rules::NOMINAL_BP);
        Pace {
            base: Fixed::from_int(base),
            moves: base != 0 || self.pace_override.is_some(),
            parts,
            share_pct: self.pace_share,
            most: self.most_pace.map(Fixed::from_int),
            settled: self.settled_pace,
            after_fold: self.post_flat_pace,
        }
    }

    fn apply_passives(
        &mut self,
        context: &ModifierContext<'_>,
        ranged: bool,
        attributes: Attributes,
        source: &SourceStatFacts,
        modifiers: &[StatModifier<'_>],
        worn: Marks,
    ) {
        use dotaoss_core::heroes::{
            obsidian_destroyer::data::OBSIDIAN_DESTROYER_EQUILIBRIUM_V as EQUILIBRIUM,
            phantom_assassin::data::PHANTOM_ASSASSIN_IMMATERIAL_V as IMMATERIAL,
            tiny::data::{TINY_GROW_V as GROW, TINY_INSURMOUNTABLE_V as INSURMOUNTABLE},
        };
        self.apply_range_passives(context, ranged, worn);
        self.apply_slow_resistance_passives(context, attributes, source.health.1, worn);
        self.apply_resistance_passives(context, modifiers, worn);
        if !context.broken || !dotaoss_core::passive_policy::is_breakable(AbilityId::TINY_GROW) {
            let grow_rank = (context.ability_rank)(AbilityId::TINY_GROW);
            if grow_rank > 0 {
                let rank = usize::from(grow_rank - 1);
                self.add_armor(Fixed::from_int(GROW.bonus_armor.value.at(rank).int()));
                self.pace_flat += GROW.move_speed.value.at(rank).int();
                self.attack_speed_pct += GROW.attack_speed_reduction.first().int();
            }
        }
        if context.broken {
            return;
        }
        if (!self.illusion
            || dotaoss_core::passive_policy::illusion_policy(AbilityId::TINY_INSURMOUNTABLE)
                == dotaoss_core::passive_policy::IllusionPolicy::Inherits)
            && ((context.ability_rank)(AbilityId::TINY_INSURMOUNTABLE) > 0
                || worn.has(Mark::Insurmountable))
        {
            let strength = attributes.strength.to_int().max(0);
            let slow = strength * INSURMOUNTABLE.str_to_slow_resist_pct.first().int();
            let status = strength * INSURMOUNTABLE.str_to_status_resist_pct.first().int();
            self.slow_resist =
                dotaoss_core::resist_both(self.slow_resist, slow.min(rules::NOMINAL_BP));
            self.status_resist = resist_both(self.status_resist, status.min(rules::NOMINAL_BP));
        }
        let immaterial_rank = (context.ability_rank)(AbilityId::IMMATERIAL);
        if immaterial_rank > 0 {
            let evasion = IMMATERIAL
                .evasion
                .value
                .talented(usize::from(immaterial_rank - 1), context.learned)
                .int();
            self.evasion = self.evasion.or(Odds::percent(evasion.clamp(0, 100) as u8));
        }
        self.apply_attack_speed_passives(context, attributes, source.health, worn);
        if (!self.illusion
            || dotaoss_core::passive_policy::illusion_policy(AbilityId::EQUILIBRIUM)
                == dotaoss_core::passive_policy::IllusionPolicy::Inherits)
            && ((context.ability_rank)(AbilityId::EQUILIBRIUM) > 0 || worn.has(Mark::Equilibrium))
        {
            let mana_as_speed = EQUILIBRIUM.mana_as_ms.value.talented(0, context.learned).0;
            self.post_flat_pace += source.current_mana.mul_ratio(mana_as_speed, 100_000);
        }
    }

    /// The attack range of passives whose modifiers tell nothing of it. Illusions have it too.
    fn apply_range_passives(&mut self, context: &ModifierContext<'_>, ranged: bool, worn: Marks) {
        use dotaoss_core::heroes::{
            templar_assassin::data::TEMPLAR_ASSASSIN_PSI_BLADES_V as PSI_BLADES,
            tiny::data::TINY_TREE_GRAB_V as TREE_GRAB,
        };
        if worn.has(Mark::TreeGrab) && !ranged {
            self.least_range = TREE_GRAB.attack_range.first().int();
        }
        if !ranged {
            return;
        }
        for (ability, range) in [
            (AbilityId::PSI_BLADES, PSI_BLADES.bonus_attack_range.value),
            (AbilityId::TAKE_AIM, rules::TAKE_AIM_PASSIVE_RANGE_VALUE),
        ] {
            if context.broken && dotaoss_core::passive_policy::is_breakable(ability) {
                continue;
            }
            let rank = (context.ability_rank)(ability);
            if rank > 0 {
                let range = range.talented_at_rank(usize::from(rank - 1), context.learned);
                self.attack_range += range.trunc();
            }
        }
    }

    /// The slow resistance of passives whose modifiers tell nothing of it.
    fn apply_slow_resistance_passives(
        &mut self,
        context: &ModifierContext<'_>,
        attributes: Attributes,
        max_health: Fixed,
        worn: Marks,
    ) {
        use dotaoss_core::heroes::{
            magnataur::data::MAGNATAUR_SOLID_CORE_V as SOLID_CORE,
            morphling::data::MORPHLING_EBB_AND_FLOW_V as EBB_AND_FLOW,
            primal_beast::data::PRIMAL_BEAST_COLOSSAL_V as COLOSSAL,
        };
        const MOST_BP: i32 = 9_900;
        let holds = |ability, mark| (context.ability_rank)(ability) > 0 || worn.has(mark);
        // Unlike the others, it goes on through Break.
        if !self.illusion && holds(AbilityId::COLOSSAL, Mark::Colossal) {
            let steps = max_health.to_int() / COLOSSAL.hp_per_threshold.first().int().max(1);
            let milli = COLOSSAL.base_slow_resist.first().0
                + COLOSSAL.slow_resistance_per_threshold.first().0 * steps;
            let times = if worn.has(Mark::Trample) {
                let more = COLOSSAL.trample_bonus.value.talented(0, context.learned);
                more.int().max(1)
            } else {
                1
            };
            let resist = (milli / 10 * times).clamp(0, MOST_BP);
            self.slow_resist = dotaoss_core::resist_both(self.slow_resist, resist);
        }
        if context.broken {
            return;
        }
        if !self.illusion && holds(AbilityId::SOLID_CORE, Mark::SolidCore) {
            let percent = SOLID_CORE.slow_resistance.first().int() + i32::from(context.level);
            let resist = (percent * 100).clamp(0, MOST_BP);
            self.slow_resist = dotaoss_core::resist_both(self.slow_resist, resist);
        }
        if (!self.illusion
            || dotaoss_core::passive_policy::illusion_policy(AbilityId::EBB_AND_FLOW)
                == dotaoss_core::passive_policy::IllusionPolicy::Inherits)
            && holds(AbilityId::EBB_AND_FLOW, Mark::EbbAndFlow)
        {
            let resist =
                attributes.strength.to_int() * EBB_AND_FLOW.slow_resist_per_str.first().int();
            let resist = resist.clamp(0, rules::NOMINAL_BP);
            self.slow_resist = dotaoss_core::resist_both(self.slow_resist, resist);
        }
    }

    /// The armor and the magic resistance of passives whose modifiers tell nothing of them.
    fn apply_resistance_passives(
        &mut self,
        context: &ModifierContext<'_>,
        modifiers: &[StatModifier<'_>],
        worn: Marks,
    ) {
        use dotaoss_core::heroes::{
            antimage::data::ANTIMAGE_COUNTERSPELL_V as COUNTERSPELL,
            dragon_knight::data::DRAGON_KNIGHT_DRAGON_BLOOD_V as DRAGON_BLOOD,
            viper::data::VIPER_CORROSIVE_SKIN_V as CORROSIVE_SKIN,
        };
        if context.broken || self.illusion {
            return;
        }
        if (context.ability_rank)(AbilityId::DRAGON_BLOOD) > 0 {
            let armor = at_hero_level(DRAGON_BLOOD.armor.value, context.level, context.learned);
            let more = &DRAGON_BLOOD.regen_and_armor_multiplier_during_dragon_form;
            let share = if worn.has(Mark::DragonForm) {
                100 + more.value.talented(0, context.learned).trunc()
            } else {
                100
            };
            self.add_armor(Fixed::from_ratio(armor * share, 100_000));
        }
        let cs_rank = (context.ability_rank)(AbilityId::COUNTERSPELL);
        if cs_rank > 0 {
            let resist = COUNTERSPELL
                .magic_resistance
                .value
                .talented(usize::from(cs_rank - 1), context.learned)
                .trunc();
            self.magic_resist = dotaoss_core::resist_both(self.magic_resist, resist * 100);
        }
        let corrosive_rank = (context.ability_rank)(AbilityId::CORROSIVE_SKIN);
        if corrosive_rank > 0 {
            let base_pct = CORROSIVE_SKIN
                .bonus_magic_resistance
                .value
                .talented(usize::from(corrosive_rank - 1), context.learned)
                .trunc();
            let ramp = u32::from(rules::NETHERTOXIN_MAX_DURATION_TICKS).max(1);
            let boost_ticks = if context.scepter {
                modifiers
                    .iter()
                    .filter(|m| m.name == "modifier_viper_nethertoxin" && m.self_cast)
                    .map(|m| m.elapsed.min(ramp))
                    .max()
                    .unwrap_or(0)
            } else {
                0
            };
            let resist_bp = (i64::from(base_pct)
                * i64::from(rules::NOMINAL_BP)
                * (100 * i64::from(ramp) + 50 * i64::from(boost_ticks))
                / (10_000 * i64::from(ramp)))
            .clamp(
                i64::from(rules::MIN_MAGIC_RESIST_BP),
                i64::from(rules::NOMINAL_BP),
            ) as i32;
            self.magic_resist = dotaoss_core::resist_both(self.magic_resist, resist_bp);
        }
    }

    /// The attack speed, and with it the magic resistance, of passives whose modifiers tell nothing
    /// of it.
    fn apply_attack_speed_passives(
        &mut self,
        context: &ModifierContext<'_>,
        attributes: Attributes,
        (health, max_health): (Fixed, Fixed),
        worn: Marks,
    ) {
        use dotaoss_core::heroes::{
            dark_seer::data::DARK_SEER_AGGRANDIZE_V as AGGRANDIZE, huskar::stats::berserkers_blood,
            life_stealer::stats::ghoul_frenzy_attack_speed, void_spirit::stats::intrinsic_edge,
        };
        let rank = |ability| (context.ability_rank)(ability);
        if !self.illusion && (rank(AbilityId::GHOUL_FRENZY) > 0 || worn.has(Mark::GhoulFrenzy)) {
            self.attack_speed += ghoul_frenzy_attack_speed(context.level);
        }
        let blood_rank = rank(AbilityId::BERSERKERS_BLOOD);
        if blood_rank > 0 && max_health > Fixed::ZERO {
            let blood = berserkers_blood(health, max_health, |value| {
                value
                    .value
                    .talented(usize::from(blood_rank - 1), context.learned)
            });
            self.attack_speed_fraction += blood.attack_speed;
            if !self.illusion {
                self.magic_resist =
                    dotaoss_core::resist_both(self.magic_resist, blood.magic_resist_bp);
            }
        }
        if rank(AbilityId::INTRINSIC_EDGE) > 0 || worn.has(Mark::IntrinsicEdge) {
            self.agility_speed_pct = Some(intrinsic_edge().0);
        }
        if rank(AbilityId::AGGRANDIZE) > 0 || worn.has(Mark::Aggrandize) {
            self.attack_speed_fraction += attributes
                .intelligence
                .mul_ratio(AGGRANDIZE.int_to_atkspd.first().0, 1_000)
                .max(Fixed::ZERO);
        }
    }
}

/// What a value comes to at a hero's level, in thousandths.
fn at_hero_level(
    value: &dotaoss_core::AbilityValue,
    level: u8,
    learned: impl Fn(&str) -> bool,
) -> i32 {
    let mut milli = value.talented(0, learned).0;
    for &(_, bonus) in value.bonuses {
        if let dotaoss_core::Bonus::HeroLevels { add, every } = bonus
            && every > 0
        {
            milli += add.0 * i32::from(level / every);
        }
    }
    milli
}

/// How much of its health a unit misses, in whole percents.
fn missing_health_pct((health, most): (Fixed, Fixed)) -> u16 {
    if most <= Fixed::ZERO {
        return 0;
    }
    let left = i64::from(health.raw.max(0)) * 100 / i64::from(most.raw);
    (100 - left).clamp(0, 100) as u16
}

pub(crate) struct StatInputs<'a> {
    pub body: DerivedUnit,
    pub level: u8,
    pub is_ranged: bool,
    pub is_illusion: bool,
    pub is_night: bool,
    pub attributes: Attributes,
    pub base_armor_s2: Option<f32>,
    pub base_mr_pct_s2: Option<f32>,
    pub base_ms_s2: i32,
    pub base_range: Fixed,
    pub base_vision_s2: i32,
    pub base_true_sight: i32,
    pub bat_s2: Option<f32>,
    pub items: &'a [Option<ItemView>],
    pub neutral: Option<NeutralEquipmentView>,
    pub talents: Option<Talents>,
    pub abilities: &'a [AbilityView],
    /// Those it holds that its bar does not show, innate ones among them.
    pub hidden_abilities: &'a [AbilityView],
    pub mod_flags: UnitModifierFlags,
    pub source: SourceStatFacts,
}

#[derive(Default)]
pub(crate) struct SourceStatFacts {
    pub current_mana: Fixed,
    pub max_mana: Fixed,
    /// The health it holds, and its most.
    pub health: (Fixed, Fixed),
    pub debuff_immune: bool,
    /// Whether it is invisible, revealed or not.
    pub hides: bool,
    pub in_water: bool,
    pub roshan_stops: Option<u8>,
}

/// Additional per-tick world and unit context passed from the converter alongside `StatInputs`.
#[derive(Default)]
pub(crate) struct WorldStatFacts {
    pub silenced: bool,
    pub standing_allied_barracks: u8,
    pub near_own_cog: bool,
    pub natural_day_share: Option<(u32, u32)>,
    pub holder: Option<SlotId>,
    pub holder_team: Option<Team>,
    pub seat_teams: [Option<(SlotId, Team)>; dotaoss_proto::MAX_SEATS],
    pub artifact_potency: i32,
    pub owner_talents: Option<(HeroId, Talents)>,
}

#[cfg(test)]
pub(crate) fn compute_derived_stats(
    inputs: StatInputs<'_>,
    modifiers: &[StatModifier<'_>],
) -> DerivedStats {
    compute_derived_stats_with(inputs, modifiers, WorldStatFacts::default())
}

pub(crate) fn compute_derived_stats_with(
    inputs: StatInputs<'_>,
    modifiers: &[StatModifier<'_>],
    world: WorldStatFacts,
) -> DerivedStats {
    let StatInputs {
        body,
        level,
        is_ranged,
        is_illusion,
        is_night,
        attributes,
        base_armor_s2,
        base_mr_pct_s2,
        base_ms_s2,
        base_range,
        base_vision_s2,
        base_true_sight,
        bat_s2,
        items,
        neutral,
        talents,
        abilities,
        hidden_abilities,
        mod_flags,
        source,
    } = inputs;
    let hero_id = match body {
        DerivedUnit::Hero(id) => Some(id),
        _ => None,
    };
    let talent_keys = match body {
        DerivedUnit::Hero(id) => dotaoss_core::hero_talent_keys(id),
        DerivedUnit::SpiritBear { .. } => {
            Some(&dotaoss_core::heroes::lone_druid::SPIRIT_BEAR_TALENTS)
        }
        DerivedUnit::Other { .. } => None,
    };
    let learned = |key: &str| {
        talent_keys
            .zip(talents)
            .is_some_and(|(keys, learned)| dotaoss_core::has_talent_key_in(keys, learned, key))
    };
    let ability_rank = |id| {
        abilities
            .iter()
            .chain(hidden_abilities)
            .find(|ability| ability.id == id)
            .and_then(|a| a.level)
            .unwrap_or(0)
    };
    let kind = match body {
        DerivedUnit::Hero(_) => UnitKind::Hero,
        DerivedUnit::SpiritBear { .. } => UnitKind::CreepHero,
        DerivedUnit::Other { kind, .. } => kind,
    };
    let mut active = ActiveStats {
        illusion: is_illusion,
        ..ActiveStats::default()
    };
    if ability_rank(AbilityId::TAILWIND) > 0 {
        active.cap = dotaoss_core::heroes::windrunner::data::WINDRUNNER_TAILWIND_V
            .max_movespeed
            .value
            .talented(0, learned)
            .int();
    }
    let switch_stance = abilities
        .iter()
        .chain(hidden_abilities)
        .find(|ability| ability.id == AbilityId::SWITCH_STANCE);
    let troll_melee_stance = switch_stance.map_or(mod_flags.troll_melee || !is_ranged, |stance| {
        stance.on || mod_flags.troll_melee
    });
    let mut ranged = switch_stance.map_or(is_ranged && !mod_flags.troll_melee, |stance| {
        !(stance.on || mod_flags.troll_melee)
    });
    let worn = Marks::of(modifiers);
    if hero_id.is_some() {
        for mark in modifiers.iter().filter_map(StatModifier::mark) {
            match mark {
                Mark::Shapeshift | Mark::WolfBite => ranged = false,
                Mark::DragonForm | Mark::Metamorphosis => ranged = true,
                _ => {}
            }
        }
    }
    if modifiers
        .iter()
        .any(|m| m.name == "modifier_lone_druid_true_form")
    {
        ranged = false;
        active.range_cap = Some(
            active
                .range_cap
                .map_or(MELEE_FORM_BASE_RANGE, |cap| cap.min(MELEE_FORM_BASE_RANGE)),
        );
    }
    if ranged
        && !source.debuff_immune
        && modifiers.iter().any(|m| m.name == "modifier_undying_bite")
    {
        ranged = false;
        active.base_range = Some(MELEE_FORM_BASE_RANGE);
    }
    if modifiers
        .iter()
        .any(|m| m.name == "modifier_lion_finger_punch")
    {
        ranged = false;
    }
    let counts_as_melee = !ranged
        || ability_rank(AbilityId::RETRIBUTION) > 0
        || (hero_id == Some(HeroId::VENGEFUL_SPIRIT)
            && abilities.is_empty()
            && hidden_abilities.is_empty());
    let CarriedSnapshot {
        mut carried,
        has_active_gem,
        boots_speed,
        carries_moon_shard,
    } = carried_stats_with_options(
        if kind == UnitKind::Courier {
            &[]
        } else {
            items
        },
        neutral,
        counts_as_melee,
        ranged,
        is_illusion,
        mod_flags.bauble_rank,
        world.holder,
        world.holder_team,
        &world.seat_teams,
        world.artifact_potency,
    );
    if let Some(neutral) =
        neutral.filter(|n| n.artifact == Some(dotaoss_core::STONEFEATHER_SATCHEL))
    {
        let potency = if is_illusion || world.artifact_potency <= 0 {
            100
        } else {
            world.artifact_potency
        };
        let satchel = dotaoss_core::stonefeather_bonus(neutral.active(), potency);
        carried.armor += satchel.armor;
        carried.flat_move_speed += satchel.flat_move_speed;
    }
    let shared = abilities
        .iter()
        .find(|ability| ability.id == AbilityId::DIVIDED_WE_STAND)
        .and_then(|ability| ability.level?.checked_sub(1));
    if let Some(rank) = shared.filter(|_| !is_illusion) {
        dotaoss_core::heroes::meepo::stats::apportion_items(&mut carried, usize::from(rank));
    }
    let context = ModifierContext {
        launches_missile: ranged,
        counts_as_melee,
        troll_melee_stance,
        base_range,
        kind,
        level,
        is_night,
        scepter: mod_flags.scepter_active,
        shard: mod_flags.upgrades.shard,
        broken: mod_flags.passives_disabled,
        debuff_immune: source.debuff_immune,
        brewed_up: worn.has(Mark::BrewedUp),
        overclocked: worn.has(Mark::Overclocking),
        hides: source.hides,
        faded: worn.has(Mark::Invisible),
        in_water: source.in_water,
        health: source.health,
        mana: (source.current_mana, source.max_mana),
        missing_health_pct: missing_health_pct(source.health),
        out_of_mana: source.current_mana <= Fixed::ZERO,
        learned: &learned,
        ability_rank: &ability_rank,
    };
    active.record_buff_families(modifiers, &context);
    for modifier in modifiers {
        let counts = match modifier.mark() {
            // It outlives the Vendetta it quickens.
            Some(Mark::VendettaFast) => worn.has(Mark::Vendetta),
            _ => true,
        };
        if counts {
            let prev_as = active.attack_speed;
            let prev_as_frac = active.attack_speed_fraction;
            let prev_as_pct = active.attack_speed_pct;
            active.add_modifier(*modifier, &context);
            if modifier.name == "modifier_sven_gods_strength" {
                let rank = if modifier.level > 0 {
                    modifier.level
                } else if let Some(rank) = modifier.caster_ability_rank {
                    rank
                } else {
                    ability_rank(AbilityId::GODS_STRENGTH).max(1)
                };
                let gs_pct = dotaoss_core::heroes::sven::data::SVEN_GODS_STRENGTH_V
                    .gods_strength_damage
                    .value
                    .talented(usize::from(rank.saturating_sub(1)), |key| {
                        if modifier.self_cast {
                            learned(key)
                        } else {
                            modifier.caster.is_some_and(|caster| {
                                dotaoss_core::has_talent_key_of(caster.hero, caster.talents, key)
                            })
                        }
                    })
                    .trunc();
                active.damage.whole.add(0, gs_pct * 100);
            }
            if matches!(
                modifier.name,
                "modifier_razor_static_link_buff" | "modifier_razor_static_link_debuff"
            ) && modifier.stacks > 0
            {
                let factor = dotaoss_core::heroes::razor::data::RAZOR_STATIC_LINK_V
                    .attack_speed_factor
                    .value
                    .talented(0, |key| {
                        if modifier.self_cast {
                            learned(key)
                        } else {
                            modifier.caster.is_some_and(|caster| {
                                dotaoss_core::has_talent_key_of(caster.hero, caster.talents, key)
                            })
                        }
                    })
                    .trunc();
                if factor > 0 {
                    let delta = factor.saturating_mul(modifier.stacks.min(MOST as u32) as i32);
                    if modifier.name == "modifier_razor_static_link_buff" {
                        active.attack_speed += delta;
                    } else {
                        active.attack_speed -= delta;
                    }
                }
            }
            if modifier.caster_team_is_enemy {
                let before = Fixed::from_int(prev_as.0) + prev_as_frac;
                let after = Fixed::from_int(active.attack_speed.0) + active.attack_speed_fraction;
                if after < before {
                    active.enemy_as_slow += before - after;
                    active.attack_speed = prev_as;
                    active.attack_speed_fraction = prev_as_frac;
                }
                if active.attack_speed_pct.0 < prev_as_pct.0 {
                    active.enemy_as_pct_slow = active
                        .enemy_as_pct_slow
                        .saturating_add(prev_as_pct.0 - active.attack_speed_pct.0);
                    active.attack_speed_pct = prev_as_pct;
                }
            }
        }
    }
    active.finish_laid();
    if !worn.has(Mark::UnstableCurrent)
        && !mod_flags.passives_disabled
        && ability_rank(AbilityId::UNSTABLE_CURRENT) > 0
    {
        active.add_scripted_modifier(
            StatModifier {
                name: "modifier_razor_unstable_current",
                ..StatModifier::default()
            },
            &context,
        );
    }
    let upgrades = mod_flags.upgrades;
    let bear = &dotaoss_core::heroes::lone_druid::SPIRIT_BEAR_UNIT;
    let (unit_def, attributes) = match body {
        DerivedUnit::Hero(id) => (dotaoss_core::hero_def(id).map(|d| d.unit), attributes),
        DerivedUnit::SpiritBear {
            level,
            needs_attributes,
        } => {
            let attrs = if needs_attributes {
                dotaoss_core::attributes_at_level(bear, level) + carried.attributes
            } else {
                attributes
            };
            (Some(bear), attrs)
        }
        DerivedUnit::Other { def, .. } => (def, attributes),
    };
    active.apply_passives(&context, ranged, attributes, &source, modifiers, worn);
    if let Some(stops) = source.roshan_stops {
        let migration = &dotaoss_core::ROSHAN_MIGRATION;
        active.pace_flat +=
            (i32::from(stops) * migration.speed_per_stop).min(migration.max_speed_bonus);
        active.slow_resist =
            dotaoss_core::resist_both(active.slow_resist, migration.slow_resist_pct * 100);
        active.unbounded = true;
    }
    active.boots_speed = boots_speed;
    if !mod_flags.passives_disabled {
        if ability_rank(AbilityId::HORSEPOWER) > 0 || worn.has(Mark::Horsepower) {
            let data = &dotaoss_core::heroes::centaur::data::CENTAUR_HORSEPOWER_V;
            let fraction = Fixed::from_ratio(data.strength_to_movement_pct.first().int(), 100);
            active.boots_speed = active.boots_speed.max(attributes.strength * fraction);
        }
        if ability_rank(AbilityId::BRIGHT_SPEED) > 0 || worn.has(Mark::BrightSpeed) {
            use dotaoss_core::heroes::keeper_of_the_light::data::KEEPER_OF_THE_LIGHT_SPIRIT_FORM_V as SPIRIT_FORM;
            use dotaoss_core::heroes::keeper_of_the_light::stats::bright_speed_pace;
            let pace = bright_speed_pace(attributes.intelligence);
            active.attribute_pace += if worn.has(Mark::SpiritForm) {
                pace * Fixed::from_ratio(
                    100 + SPIRIT_FORM
                        .movement_speed
                        .value
                        .talented(0, learned)
                        .trunc(),
                    100,
                )
            } else {
                pace
            };
        }
    }

    // Sum learned generic stat talents (`special_bonus_*`).
    let mut tal_armor = 0i32;
    let mut tal_as = 0i32;
    let mut tal_range = 0i32;
    let mut tal_ms = 0i32;
    let mut tal_slow_resist = 0i32;
    let mut tal_mr_pct = 0i32;
    let mut tal_sr_pct = 0i32;
    let mut tal_evasion_pct = 0i32;
    let mut tal_night_vision = 0i32;
    let mut tal_cdr_pct = 0i32;
    let mut tal_mana_cut_pct = 0i32;
    if let (Some(learned), Some(keys)) = (talents, talent_keys) {
        for (idx, &key) in keys.iter().enumerate() {
            let Some(slot) = u8::try_from(idx).ok().and_then(TalentSlot::new) else {
                continue;
            };
            if !learned.has(slot) {
                continue;
            }
            if let Some(st) = dotaoss_core::stat_talent(key) {
                match st {
                    StatTalent::Armor(v) => tal_armor += v,
                    StatTalent::AttackSpeed(v) => tal_as += v,
                    StatTalent::AttackRange(v) => tal_range += v,
                    StatTalent::SlowResistance(v) => tal_slow_resist += v,
                    StatTalent::MovementSpeed(v) => tal_ms += v,
                    StatTalent::MagicResistance(v) => tal_mr_pct += v,
                    StatTalent::StatusResistance(v) => tal_sr_pct += v,
                    StatTalent::Evasion(v) => tal_evasion_pct += v,
                    StatTalent::NightVision(v) => tal_night_vision += v,
                    StatTalent::CooldownReduction(v) => tal_cdr_pct += v,
                    StatTalent::ManaReduction(v) => tal_mana_cut_pct += v,
                    _ => {}
                }
            }
        }
    }

    // Elder Titan and Troll Warlord make armor of their speed and their attack speed.
    let courier_growth = if kind == UnitKind::Courier {
        i32::from(level.saturating_sub(1)) * rules::COURIER_MOVE_SPEED_PER_LEVEL
    } else {
        0
    };
    let base_ms = if hero_id.is_some() {
        base_ms_s2.max(unit_def.map_or(0, |unit| unit.move_speed))
    } else {
        base_ms_s2
    };
    let base_ms = base_ms.saturating_add(courier_growth);
    use dotaoss_core::heroes::morphling::data::MORPHLING_EBB_AND_FLOW_V as EBB_AND_FLOW;
    let ebbs_and_flows = !mod_flags.passives_disabled
        && (ability_rank(AbilityId::EBB_AND_FLOW) > 0 || worn.has(Mark::EbbAndFlow));
    if ebbs_and_flows {
        active.attribute_pace += attributes
            .agility
            .scale_pct(EBB_AND_FLOW.move_speed_per_agi.first().int());
    }
    let pace = active.movement_speed(
        base_ms,
        &carried,
        tal_ms,
        tal_slow_resist,
        unit_def.is_some_and(|unit| unit.unbounded_pace),
    );
    let move_speed = pace.speed();
    let momentum = ability_rank(AbilityId::MOMENTUM) > 0
        && (!mod_flags.passives_disabled
            || !dotaoss_core::passive_policy::is_breakable(AbilityId::MOMENTUM))
        && (!is_illusion
            || dotaoss_core::passive_policy::illusion_policy(AbilityId::MOMENTUM)
                == dotaoss_core::passive_policy::IllusionPolicy::Inherits);
    let momentum = momentum.then(|| (move_speed - Fixed::from_int(base_ms)).max(Fixed::ZERO));
    if let Some(gained) = momentum {
        use dotaoss_core::heroes::elder_titan::data::ELDER_TITAN_MOMENTUM_V as MOMENTUM;
        let share = at_hero_level(MOMENTUM.armor_from_movespeed.value, level, learned);
        active.add_armor(gained.mul_ratio(share, 100_000));
        let share = MOMENTUM
            .attack_speed_from_movespeed
            .value
            .talented(0, learned);
        active.attack_speed_fraction += gained.scale_pct(share.trunc());
    }

    // Tier 4 tower Barracks Reinforcement: +4 armor per standing allied barracks (max 6).
    let is_tier_4_tower = kind == UnitKind::Tower
        && (modifiers
            .iter()
            .any(|m| m.name == "modifier_armor_per_barracks")
            || unit_def.is_some_and(|u| {
                u.max_hp == dotaoss_core::TOWERS[3].max_hp
                    && u.armor == dotaoss_core::TOWERS[3].armor
            }));
    if is_tier_4_tower && world.standing_allied_barracks > 0 {
        let standing = i32::from(world.standing_allied_barracks.min(6));
        active.add_armor(Fixed::from_int(standing * 4));
    }

    // 2. Attack Speed & Attack Timings (Q16.16 matching `dotaoss_server`).
    let base_as = unit_def.map_or(rules::BASE_ATTACK_SPEED, |u| u.attack_speed);
    let agi_as = dotaoss_core::agility_attack_speed(attributes)
        .scale_pct(active.agility_speed_pct.unwrap_or(100));
    let base_and_agi = Fixed::from_int(base_as) + agi_as;
    let base_pct_bonus = if carried.base_attack_speed_pct != 0 {
        Fixed {
            raw: (i64::from(base_and_agi.raw) * i64::from(carried.base_attack_speed_pct) / 100)
                as i32,
        }
    } else {
        Fixed::ZERO
    };
    let moon_as = if upgrades.moon_shard && !is_illusion {
        dotaoss_core::MOON_SHARD_CONSUMED_AS
    } else {
        0
    };
    let has_insurmountable = (!mod_flags.passives_disabled
        || !dotaoss_core::passive_policy::is_breakable(AbilityId::TINY_INSURMOUNTABLE))
        && (!is_illusion
            || dotaoss_core::passive_policy::illusion_policy(AbilityId::TINY_INSURMOUNTABLE)
                == dotaoss_core::passive_policy::IllusionPolicy::Inherits)
        && (ability_rank(AbilityId::TINY_INSURMOUNTABLE) > 0 || worn.has(Mark::Insurmountable));
    let slow_resist_bp = dotaoss_core::resist_both(
        dotaoss_core::resist_both(carried.slow_resist_bp, active.slow_resist),
        tal_slow_resist * 100,
    );
    let keep_bp = (rules::NOMINAL_BP - slow_resist_bp).clamp(0, rules::NOMINAL_BP);
    let effective_enemy_as_slow = if has_insurmountable && active.enemy_as_slow > Fixed::ZERO {
        active.enemy_as_slow.mul_ratio(keep_bp, rules::NOMINAL_BP)
    } else {
        active.enemy_as_slow
    };
    let effective_enemy_as_pct_slow = if has_insurmountable && active.enemy_as_pct_slow > 0 {
        (i64::from(active.enemy_as_pct_slow) * i64::from(keep_bp) / i64::from(rules::NOMINAL_BP))
            as i32
    } else {
        active.enemy_as_pct_slow
    };
    let raw_as = base_and_agi
        + base_pct_bonus
        + Fixed::from_int(carried.attack_speed + moon_as + tal_as + active.attack_speed.0)
        + active.attack_speed_fraction
        - effective_enemy_as_slow;
    let max_as_cap = if active.uncapped_attack_speed {
        Fixed::from_int(MOST)
    } else {
        Fixed::from_int(rules::MAX_ATTACK_SPEED)
    };
    let minimum_as = (base_as + rules::MIN_IAS).max(rules::MIN_ATTACK_SPEED);
    let scaled_as = raw_as.max(Fixed::from_int(minimum_as)).scale_pct(
        (100 + carried.attack_speed_pct + active.attack_speed_pct.0 - effective_enemy_as_pct_slow)
            .max(0),
    );
    let clamped_as = Fixed {
        raw: scaled_as
            .raw
            .clamp(Fixed::from_int(rules::MIN_ATTACK_SPEED).raw, max_as_cap.raw),
    };
    if ability_rank(AbilityId::SWITCH_STANCE) > 0 {
        use dotaoss_core::heroes::troll_warlord::data::TROLL_WARLORD_SWITCH_STANCE_V as STANCE;
        let gained = (clamped_as - Fixed::from_int(base_as)).max(Fixed::ZERO);
        let interval = STANCE.attack_speed_interval.first().int().max(1);
        active.add_armor(gained.mul_ratio(STANCE.armor_per_interval.first().int(), interval));
    }

    // 1. Armor: base + agility + items + talents + effects.
    let base_armor = base_armor_s2
        .map(f32_to_fixed)
        .unwrap_or_else(|| unit_def.map_or(Fixed::ZERO, |u| Fixed::from_int(u.armor)));
    let base_armor = base_armor + dotaoss_core::agility_armor(attributes);
    let bonus_armor = if is_illusion {
        Fixed::ZERO
    } else {
        carried.armor + Fixed::from_int(tal_armor)
    };
    let armor = base_armor + bonus_armor + active.armor;
    let armor = armor - base_armor * Fixed::from_ratio(active.base_armor_cut.0, 100);
    let armor = if worn.has(Mark::Overclocking)
        && world.near_own_cog
        && !is_illusion
        && armor > Fixed::ZERO
    {
        let pct = dotaoss_core::heroes::rattletrap::data::RATTLETRAP_OVERCLOCKING_V
            .bonus_armor_pct
            .first()
            .int();
        if pct > 0 {
            armor.scale_pct(100 + pct)
        } else {
            armor
        }
    } else {
        armor
    };
    let armor = if active.total_armor_pct.0 == 0 {
        armor
    } else {
        let held = armor + active.armor_cut;
        let factor = (100 + active.total_armor_pct.0).max(0);
        held.min(Fixed::ZERO) + held.max(Fixed::ZERO).scale_pct(factor) - active.armor_cut
    };
    let armor = if let Some(floor) = unit_def.and_then(|u| u.min_armor) {
        armor.max(Fixed::from_int(floor))
    } else {
        armor
    };

    let attack_speed = clamped_as.to_int();
    let attack_speed_fraction = (clamped_as.raw & 0xffff) as u16;
    let bat_ms = bat_s2
        .filter(|v| v.is_finite() && *v > 0.05)
        .map(|v| {
            #[allow(
                clippy::float_arithmetic,
                reason = "converting Source 2 base attack time seconds directly to milliseconds"
            )]
            let ms = (f64::from(v) * 1000.0).round() as u32;
            ms
        })
        .filter(|&ms| ms >= 100)
        .unwrap_or_else(|| unit_def.map_or(1_700, |u| u.attack_time));
    // A drafted Kez has none of the abilities that would tell, and then wears one stance alone.
    // Another hero may draft an ability of the sai, and fights with his own weapon all the same.
    // A morphed hero carrying Switch Discipline also adopts Sai weapon stats in Sai stance.
    let sai = (hero_id == Some(HeroId::KEZ) || ability_rank(AbilityId::SWITCH_DISCIPLINE) > 0)
        && (fights_with_sai(abilities) || (worn.has(Mark::KezSai) && !worn.has(Mark::KezKatana)));
    let bat_ms = if sai {
        let katana = u64::from(KEZ_WEAPONS.katana_base_attack_time.first().secs().0.max(1));
        let sai_bat = u64::from(KEZ_WEAPONS.sai_base_attack_time.first().secs().0);
        if hero_id == Some(HeroId::KEZ) {
            sai_bat as u32
        } else {
            (u64::from(bat_ms) * sai_bat / katana).max(100) as u32
        }
    } else {
        bat_ms
    };
    let kept_pct = (100 - carried.bat_reduce_pct).clamp(1, 200) as u32;
    let mut bat_ms = active.bat_override.unwrap_or(bat_ms);
    if let Some(cap) = active.bat_upper_bound {
        bat_ms = bat_ms.min(cap);
    }
    bat_ms = bat_ms.min(MOST as u32) * kept_pct / 100;
    let lycan_wolf_cuts = modifiers
        .iter()
        .filter(|m| m.name == "modifier_lycan_summon_wolves_health")
        .filter(|m| {
            m.caster.is_some_and(|caster| {
                dotaoss_core::has_talent_key_of(
                    caster.hero,
                    caster.talents,
                    "special_bonus_unique_lycan_2",
                )
            }) || world.owner_talents.is_some_and(|(hero, talents)| {
                dotaoss_core::has_talent_key_of(hero, talents, "special_bonus_unique_lycan_2")
            })
        })
        .count();
    for _ in 0..lycan_wolf_cuts {
        bat_ms = (bat_ms * 75 / 100).max(100);
    }
    if active.bat_hunger_cut > 0 {
        bat_ms = bat_ms.saturating_sub(active.bat_hunger_cut).max(100);
    }
    let mut base_pt_ms = unit_def.map_or(350, |u| u.attack_point);
    if modifiers
        .iter()
        .any(|m| m.name == "modifier_winter_wyvern_arctic_burn_flight")
    {
        base_pt_ms = 100;
    }
    if worn.has(Mark::Vendetta) {
        let vend_level = modifiers
            .iter()
            .find(|m| m.mark() == Some(Mark::Vendetta))
            .map(|m| {
                if m.level > 0 {
                    m.level
                } else if let Some(rank) = m.caster_ability_rank {
                    rank
                } else {
                    ability_rank(AbilityId::VENDETTA).max(1)
                }
            })
            .unwrap_or(1);
        let bonus = dotaoss_core::heroes::nyx_assassin::data::NYX_ASSASSIN_VENDETTA_V
            .attack_animation_bonus
            .value
            .talented(usize::from(vend_level.saturating_sub(1)), learned)
            .int()
            .clamp(0, 100) as u32;
        base_pt_ms = base_pt_ms * (100 - bonus) / 100;
    }
    let attack_dur = |ms: u32| -> u32 {
        if active.uncapped_attack_speed {
            let base = (rules::BASE_ATTACK_SPEED as i64) << Fixed::FRAC_BITS;
            let speed = i64::from(
                clamped_as
                    .raw
                    .max(Fixed::from_int(rules::MIN_ATTACK_SPEED).raw),
            );
            (i64::from(ms) * base / speed) as u32
        } else {
            dotaoss_core::attack_duration(ms, clamped_as)
        }
    };
    let attack_time = attack_dur(bat_ms).max(1);
    let attack_point = attack_dur(base_pt_ms).clamp(1, attack_time);

    // 3. Magic Resist: (base + INT) * carried items * talents * effects.
    let base_mr_bp = base_mr_pct_s2
        .map(|p| f32_to_fixed(p).mul_ratio(100, 1).to_int())
        .unwrap_or_else(|| unit_def.map_or(0, |u| u.magic_resist_pct * 100))
        .clamp(rules::MIN_MAGIC_RESIST_BP, rules::NOMINAL_BP);
    let base_mr = MagicResist::basis_points(base_mr_bp)
        .plus(MagicResist::of_intelligence(attributes.intelligence))
        .scaled(100 - active.base_magic_resist_cut.clamp(0, 100));
    let kept = |bp: i32| if is_illusion { bp.min(0) } else { bp };
    let magic_resist = [
        kept(carried.magic_resist_bp),
        kept(tal_mr_pct * 100),
        active.magic_resist,
        -active.ethereal_pct * 100,
    ]
    .into_iter()
    .filter(|&bp| bp != 0)
    .map(|bp| bp.clamp(rules::MIN_MAGIC_RESIST_BP, rules::NOMINAL_BP))
    .fold(base_mr, |resist, bp| {
        resist.both(MagicResist::basis_points(bp))
    })
    .shown();

    // 4. Status Resist: multiplicative stacking from items + talents + effects (supports negative).
    let mut sr_bp = carried.status_resist_bp;
    if tal_sr_pct != 0 {
        sr_bp = resist_both(sr_bp, tal_sr_pct * 100);
    }
    if active.status_resist != 0 {
        sr_bp = resist_both(sr_bp, active.status_resist);
    }
    if modifiers
        .iter()
        .any(|m| m.name == "modifier_item_aeon_disk_buff")
    {
        let pct = dotaoss_core::item_def(ItemId::AEON_DISK)
            .map_or(75, |d| d.value_int("status_resistance"))
            .clamp(0, 99);
        sr_bp = resist_both(sr_bp, pct * 100);
    }
    let status_resist = Fixed::from_ratio(
        sr_bp.clamp(-rules::NOMINAL_BP, rules::NOMINAL_BP),
        rules::NOMINAL_BP,
    );

    // 5. Evasion: multiplicative stacking via `dotaoss_core::Odds::or`.
    let mut evasion_odds = carried.evasion.or(active.evasion);
    if tal_evasion_pct > 0 {
        evasion_odds = evasion_odds.or(dotaoss_core::Odds::percent(
            tal_evasion_pct.clamp(0, 100) as u8
        ));
    }
    let evasion = evasion_odds.fraction();

    // 6. Cast Rates `(cooldown_rate_bp, mana_cost_rate_bp)` when non-nominal.
    let mut cd_cut_bp = carried.cooldown_cut_bp;
    if tal_cdr_pct > 0 {
        cd_cut_bp = dotaoss_core::diminishing_both(cd_cut_bp, tal_cdr_pct * 100);
    }
    if active.cooldown_cut > 0 {
        cd_cut_bp = dotaoss_core::diminishing_both(cd_cut_bp, active.cooldown_cut);
    }
    if modifiers
        .iter()
        .any(|m| m.name == "modifier_nyx_assassin_burrow")
    {
        let cdr = dotaoss_core::heroes::nyx_assassin::data::NYX_ASSASSIN_BURROW_V
            .cooldown_reduction
            .first()
            .int()
            .clamp(0, 99);
        if cdr > 0 {
            cd_cut_bp = dotaoss_core::diminishing_both(cd_cut_bp, cdr * 100);
        }
    }
    let mut mana_cut_bp = carried.mana_cost_cut_bp;
    if tal_mana_cut_pct > 0 {
        mana_cut_bp = dotaoss_core::diminishing_both(mana_cut_bp, tal_mana_cut_pct * 100);
    }
    if active.mana_cut > 0 {
        mana_cut_bp = dotaoss_core::diminishing_both(mana_cut_bp, active.mana_cut);
    }
    let cd_rate_bp = rules::NOMINAL_BP
        .saturating_sub(cd_cut_bp)
        .clamp(2_500, 40_000);
    let mana_rate_bp = rules::NOMINAL_BP
        .saturating_sub(mana_cut_bp)
        .clamp(2_500, 40_000);
    let cast_rates = (cd_rate_bp != rules::NOMINAL_BP || mana_rate_bp != rules::NOMINAL_BP)
        .then_some((cd_rate_bp, mana_rate_bp));

    let base_range = if sai {
        if hero_id == Some(HeroId::KEZ) {
            Fixed::from_int(KEZ_WEAPONS.sai_attack_range.first().int())
        } else {
            let shorter = KEZ_WEAPONS.katana_attack_range.first().int()
                - KEZ_WEAPONS.sai_attack_range.first().int();
            (base_range - Fixed::from_int(shorter)).max(Fixed::ZERO)
        }
    } else {
        base_range
    };
    let base_range = active.base_range.map_or(base_range, Fixed::from_int);
    let base_range = active
        .range_cap
        .map_or(base_range, |cap| base_range.min(Fixed::from_int(cap)));
    let carried_range = if ranged {
        carried.ranged_range
    } else {
        carried.melee_range
    };
    let mut attack_range = (base_range
        + Fixed::from_int(carried_range + tal_range + active.attack_range.0))
    .max(Fixed::from_int(active.least_range))
    .scale_pct(100 - active.range_cut_pct);
    if ebbs_and_flows && ranged {
        attack_range += attributes
            .agility
            .scale_pct(EBB_AND_FLOW.attack_range_per_agi.first().int());
    }
    if !is_illusion
        && !world.silenced
        && let Some(chilling) = abilities.iter().find(|a| {
            a.id == AbilityId::CHILLING_TOUCH
                && a.level.unwrap_or(0) > 0
                && a.on
                && a.cooldown_left().is_zero()
        })
    {
        let ct_level = chilling.level.unwrap_or(1);
        let ct_cost = dotaoss_core::cost_after(
            dotaoss_core::ability_mana_cost(AbilityId::CHILLING_TOUCH, ct_level),
            mana_rate_bp,
        );
        if source.current_mana.to_int() >= ct_cost {
            let bonus =
                dotaoss_core::heroes::ancient_apparition::data::ANCIENT_APPARITION_CHILLING_TOUCH_V
                    .attack_range_bonus
                    .value
                    .talented(usize::from(ct_level - 1), learned)
                    .trunc();
            attack_range += Fixed::from_int(bonus);
        }
    }
    if !source.debuff_immune
        && modifiers
            .iter()
            .any(|m| m.name == "modifier_bex_madness_debuff")
    {
        let min_range = dotaoss_core::heroes::bex::data::BEX_MADNESS_V
            .attack_range_min
            .first()
            .int();
        attack_range = attack_range.max(Fixed::from_int(min_range));
    }

    // 7. Vision & True Sight Radius.
    let lunar_blessing_night = if is_night
        && modifiers
            .iter()
            .any(|m| m.name == "modifier_luna_lunar_blessing_aura" && m.self_cast)
    {
        at_hero_level(
            dotaoss_core::heroes::luna::data::LUNA_LUNAR_BLESSING_V
                .bonus_night_vision
                .value,
            level,
            |_| false,
        ) / 1000
    } else {
        0
    };
    let night_bonus = if is_night {
        carried.night_vision
            + tal_night_vision
            + lunar_blessing_night
            + if upgrades.moon_shard && !is_illusion && !carries_moon_shard {
                dotaoss_core::MOON_SHARD_CONSUMED_NIGHT_VISION
            } else {
                0
            }
    } else {
        0
    };
    let full_vision_illusion = mod_flags.is_vengeance_illusion
        || modifiers.iter().any(|m| {
            matches!(
                m.name,
                "modifier_vengefulspirit_hybrid_special" | "modifier_grimstroke_scepter_buff"
            )
        });
    let mut vision_int = if is_illusion && !full_vision_illusion {
        if modifiers.iter().any(|modifier| {
            modifier.mark() == Some(Mark::Illusion)
                && matches!(
                    modifier.inflictor,
                    Some(dotaoss_proto::Inflictor::Ability(
                        AbilityId::SHADOW_STEP | AbilityId::HAUNT
                    ))
                )
        }) {
            400
        } else {
            dotaoss_core::rules::standard_illusion_vision(is_night)
        }
    } else {
        let mut own_vision = base_vision_s2.max(0);
        if carried.vision_reduce_pct != 0 {
            let keep = (100 - carried.vision_reduce_pct).clamp(0, 100);
            own_vision = (i64::from(own_vision) * i64::from(keep) / 100) as i32;
        }
        let mut total = own_vision
            .saturating_add(night_bonus + active.vision.0)
            .max(0);
        if !is_night
            && modifiers
                .iter()
                .any(|m| m.name == "modifier_dawnbreaker_break_of_dawn")
        {
            let max_pct = dotaoss_core::heroes::dawnbreaker::BREAK_OF_DAWN_DATA
                .find("max_vision_pct")
                .map_or(15, |v| v.at(0).int());
            let (left, length) = world.natural_day_share.unwrap_or((1, 1));
            let denom = 100 * i64::from(length.max(1));
            let bonus = ((i64::from(total) * i64::from(max_pct) * i64::from(left) + denom - 1)
                / denom) as i32;
            total = total.saturating_add(bonus);
        }
        total
    };
    if mod_flags.ravens_veil_blind || active.ravens_blind {
        // Matches `dotaoss_server/src/game/systems/kez.rs::RAVENS_VEIL_VISION_PCT` (50%).
        vision_int = (i64::from(vision_int) * 50 / 100) as i32;
    }
    if modifiers
        .iter()
        .any(|m| m.name == "modifier_monkey_king_bounce_perch")
    {
        let perch = &dotaoss_core::heroes::monkey_king::data::MONKEY_KING_TREE_DANCE_V;
        let radius = if is_night {
            perch.perched_night_vision
        } else {
            perch.perched_day_vision
        };
        vision_int = radius.first().int();
    }
    if mod_flags.nightmare_blind
        || active.nightmare
        || mod_flags.reflection_illusion
        || modifiers
            .iter()
            .any(|m| m.name == "modifier_hoodwink_bushwhack_trap")
    {
        vision_int = 0;
    }
    let vision_radius = Fixed::from_int(vision_int.max(0));
    let true_sight_radius = if has_active_gem {
        let base_ts = dotaoss_core::item_def(ItemId::GEM_OF_TRUE_SIGHT)
            .map_or(900, |def| def.passive_true_sight);
        let widened = dotaoss_core::widened(base_ts, carried.aoe_bonus);
        let final_ts = if carried.aoe_pct > 0 {
            (i64::from(widened) * i64::from(100 + carried.aoe_pct) / 100)
                .clamp(0, i64::from(i32::MAX)) as i32
        } else {
            widened
        };
        Fixed::from_int(final_ts)
    } else {
        Fixed::from_int(base_true_sight)
    };

    DerivedStats {
        attack_range,
        attributes,
        armor,
        attack_speed,
        attack_speed_fraction,
        attack_time,
        attack_point,
        magic_resist,
        status_resist,
        evasion,
        move_speed,
        pace,
        vision_radius,
        true_sight_radius,
        cast_rates,
        cast_speed: CastSpeed {
            speed_pct: carried.cast_speed_pct,
            time_cut_pct: carried.cast_time_reduction_pct,
        },
        carried_cast_range_bonus: carried.cast_range_bonus,
        slowed: active.pace_slow.0 < 0
            || active.pace_slow_fraction < Fixed::ZERO
            || active.pace_flat.neg.0 < 0
            || (!source.debuff_immune && mod_flags.has_slow),
        damage: active.damage,
        regen_gained: (
            Fixed::from_ratio(active.regen.0, 100),
            Fixed::from_ratio(active.regen.1, 100),
        ),
    }
}

#[cfg(test)]
pub(crate) mod tests;
