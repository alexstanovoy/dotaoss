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
    NeutralEquipmentView, TalentSlot, Talents, UnitKind,
};

use crate::attack_damage::DamageChange;
use crate::fields::{MOST, believed, f32_to_fixed};
use crate::kit::fights_with_sai;
use crate::modifiers::UnitModifierFlags;

use scripted_modifiers::Marks;
pub(crate) use scripted_modifiers::{CasterFacts, Mark, NamedChange, StatModifier};

const DIVINE_REGALIA: ItemId = ItemId(214);

/// The percentage potency an artifact works at once Dormant Curio boosts it.
pub(crate) fn curio_potency() -> i32 {
    100 + dotaoss_core::item_by_key("item_dormant_curio")
        .and_then(dotaoss_core::item_def)
        .map_or(30, |def| def.value_int("item_potency"))
}

pub(crate) fn carried_stats(
    items: &[Option<ItemView>],
    neutral: Option<NeutralEquipmentView>,
    is_ranged: bool,
    is_illusion: bool,
    bauble_rank: u8,
) -> (dotaoss_core::Carried, bool, Fixed) {
    let active_items = || {
        items
            .iter()
            .take(INVENTORY_SLOTS)
            .flatten()
            .filter(|item| item.mute_left().is_zero())
    };
    // Most units of a match are creeps, which carry nothing.
    if neutral.is_none() && active_items().next().is_none() {
        return (dotaoss_core::Carried::default(), false, Fixed::ZERO);
    }
    let has_active_gem =
        !is_illusion && active_items().any(|item| item.id == ItemId::GEM_OF_TRUE_SIGHT);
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
        .filter(|equipment| {
            equipment.artifact == Some(dotaoss_core::ENCHANTERS_BAUBLE) && !is_illusion
        })
        .and_then(|equipment| equipment.enchantment)
        .filter(|enchantment| enchantment.level > 0);
    let multiplier = bauble.map_or(100, |_| {
        dotaoss_core::enchantment_multiplier(bauble_rank.max(1), 100)
    });
    let carried = dotaoss_core::carried_bonus_with(carried, is_ranged, |def, carried| {
        if bauble.is_some_and(|enchantment| enchantment.item == def.id) {
            dotaoss_core::amplify_enchantment(carried, multiplier)
        } else {
            carried
        }
    });
    let fractional_boots = bauble
        .and_then(|enchantment| {
            let def = dotaoss_core::item_def(enchantment.item)?;
            let speed = def.carried_at(is_ranged, enchantment.level).move_speed;
            Some(Fixed::from_ratio(speed * multiplier, 100))
        })
        .unwrap_or(Fixed::ZERO);
    let boots_speed = Fixed::from_int(carried.move_speed).max(fractional_boots);
    (carried, has_active_gem, boots_speed)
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
}

impl Pace {
    fn speed(&self) -> Fixed {
        if !self.moves {
            return Fixed::ZERO;
        }
        if let Some(speed) = self.settled {
            return speed;
        }
        let speed = dotaoss_core::move_speed::fold(&self.parts);
        let speed = self.share_pct.map_or(speed, |share| speed.scale_pct(share));
        let speed = self.most.map_or(speed, |most| speed.min(most));
        // What the river takes comes off after all the rest.
        speed.max(Fixed::ZERO)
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
    ranged: bool,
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
    unseen: bool,
    in_water: bool,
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
    pace_flat: Sum,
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
    bat: Option<u32>,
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
        self.armor += armor;
        self.armor_cut += (-armor).max(Fixed::ZERO);
    }

    fn add_delta(&mut self, delta: StatDelta) {
        let armor = if self.illusion {
            delta.armor_tenths.min(0)
        } else {
            delta.armor_tenths
        };
        self.add_armor(Fixed::from_ratio(i32::from(armor), 10));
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
        self.status_resist = dotaoss_core::diminishing_both(
            self.status_resist,
            i32::from(delta.status_resist_pct) * 100,
        );
        self.evasion = self
            .evasion
            .or(Odds::percent(delta.evasion_pct.clamp(0, 100) as u8));
    }

    fn add_buff(&mut self, buff: Buff, level: u8, hero: bool, timing: Option<(u32, u32)>) {
        let get = |stat| buff.get(stat, level);
        let mut pace = get(Stat::MovePct);
        if let Some((left, total)) = timing {
            pace = (i64::from(pace) * i64::from(left.min(total)) / i64::from(total.max(1))) as i32;
        }
        self.add_delta(StatDelta {
            armor_tenths: stat_points(get(Stat::Armor).saturating_mul(10)),
            attack_speed: stat_points(get(Stat::AttackSpeed)),
            attack_range: stat_points(get(Stat::AttackRange)),
            move_speed: stat_points(get(Stat::MoveFlat)),
            move_speed_bp: percent_to_bp(stat_points(pace)),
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
        let bonus = carried.lace_speed + carried.flat_move_speed + talent + self.pace_flat.0;
        let flat = Fixed::from_int(self.pace_base.unwrap_or(base) + bonus)
            + self.boots_speed
            + self.attribute_pace;
        let resist = dotaoss_core::resist_both(
            dotaoss_core::resist_both(carried.slow_resist_bp, self.slow_resist),
            slow_talent * 100,
        );
        let kept = if self.unslowable {
            0
        } else {
            rules::NOMINAL_BP - resist
        };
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
        }
    }

    fn apply_passives(
        &mut self,
        context: &ModifierContext<'_>,
        attributes: Attributes,
        source: &SourceStatFacts,
        worn: Marks,
    ) {
        use dotaoss_core::heroes::{
            obsidian_destroyer::data::OBSIDIAN_DESTROYER_EQUILIBRIUM_V as EQUILIBRIUM,
            phantom_assassin::data::PHANTOM_ASSASSIN_IMMATERIAL_V as IMMATERIAL,
            tiny::data::{TINY_GROW_V as GROW, TINY_INSURMOUNTABLE_V as INSURMOUNTABLE},
        };
        self.apply_range_passives(context, worn);
        self.apply_slow_resistance_passives(context, attributes, source.health.1, worn);
        self.apply_resistance_passives(context, worn);
        if context.broken {
            return;
        }
        let grow_rank = (context.ability_rank)(AbilityId::TINY_GROW);
        if grow_rank > 0 {
            let rank = usize::from(grow_rank - 1);
            self.add_armor(Fixed::from_int(GROW.bonus_armor.value.at(rank).int()));
            self.pace_flat += GROW.move_speed.value.at(rank).int();
            self.attack_speed_pct += GROW.attack_speed_reduction.first().int();
        }
        if !self.illusion
            && ((context.ability_rank)(AbilityId::TINY_INSURMOUNTABLE) > 0
                || worn.has(Mark::Insurmountable))
        {
            let strength = attributes.strength.to_int().max(0);
            let slow = strength * INSURMOUNTABLE.str_to_slow_resist_pct.first().int();
            let status = strength * INSURMOUNTABLE.str_to_status_resist_pct.first().int();
            self.slow_resist =
                dotaoss_core::resist_both(self.slow_resist, slow.min(rules::NOMINAL_BP));
            self.status_resist =
                dotaoss_core::diminishing_both(self.status_resist, status.min(rules::NOMINAL_BP));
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
        if !self.illusion {
            self.apply_attack_speed_passives(context, attributes, source.health, worn);
        }
        if !self.illusion
            && ((context.ability_rank)(AbilityId::EQUILIBRIUM) > 0 || worn.has(Mark::Equilibrium))
        {
            let mana_as_speed = EQUILIBRIUM.mana_as_ms.value.talented(0, context.learned).0;
            self.attribute_pace += source.current_mana.mul_ratio(mana_as_speed, 100_000);
        }
    }

    /// The attack range of passives whose modifiers tell nothing of it. Illusions have it too.
    fn apply_range_passives(&mut self, context: &ModifierContext<'_>, worn: Marks) {
        use dotaoss_core::heroes::{
            templar_assassin::data::TEMPLAR_ASSASSIN_PSI_BLADES_V as PSI_BLADES,
            tiny::data::TINY_TREE_GRAB_V as TREE_GRAB,
        };
        if worn.has(Mark::TreeGrab) && !context.ranged {
            self.least_range = TREE_GRAB.attack_range.first().int();
        }
        if context.broken || !context.ranged {
            return;
        }
        for (ability, range) in [
            (AbilityId::PSI_BLADES, PSI_BLADES.bonus_attack_range.value),
            (AbilityId::TAKE_AIM, rules::TAKE_AIM_PASSIVE_RANGE_VALUE),
        ] {
            let rank = (context.ability_rank)(ability);
            if rank > 0 {
                let range = range.talented(usize::from(rank - 1), context.learned);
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
        if self.illusion {
            return;
        }
        let holds = |ability, mark| (context.ability_rank)(ability) > 0 || worn.has(mark);
        // Unlike the others, it goes on through Break.
        if holds(AbilityId::COLOSSAL, Mark::Colossal) {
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
        if holds(AbilityId::SOLID_CORE, Mark::SolidCore) {
            let percent = SOLID_CORE.slow_resistance.first().int() + i32::from(context.level);
            let resist = (percent * 100).clamp(0, MOST_BP);
            self.slow_resist = dotaoss_core::resist_both(self.slow_resist, resist);
        }
        if holds(AbilityId::EBB_AND_FLOW, Mark::EbbAndFlow) {
            let resist =
                attributes.strength.to_int() * EBB_AND_FLOW.slow_resist_per_str.first().int();
            let resist = resist.clamp(0, rules::NOMINAL_BP);
            self.slow_resist = dotaoss_core::resist_both(self.slow_resist, resist);
        }
    }

    /// The armor and the magic resistance of passives whose modifiers tell nothing of them.
    fn apply_resistance_passives(&mut self, context: &ModifierContext<'_>, worn: Marks) {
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
        for (ability, resist) in [
            (AbilityId::COUNTERSPELL, &COUNTERSPELL.magic_resistance),
            (
                AbilityId::CORROSIVE_SKIN,
                &CORROSIVE_SKIN.bonus_magic_resistance,
            ),
        ] {
            let rank = (context.ability_rank)(ability);
            if rank > 0 {
                let resist = resist
                    .value
                    .talented(usize::from(rank - 1), context.learned)
                    .trunc();
                self.magic_resist = dotaoss_core::resist_both(self.magic_resist, resist * 100);
            }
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
        if rank(AbilityId::GHOUL_FRENZY) > 0 || worn.has(Mark::GhoulFrenzy) {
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
            self.magic_resist = dotaoss_core::resist_both(self.magic_resist, blood.magic_resist_bp);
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
    /// The health it holds, and its most.
    pub health: (Fixed, Fixed),
    pub debuff_immune: bool,
    /// Whether it is invisible, revealed or not.
    pub hides: bool,
    /// Whether it is invisible and nothing reveals it.
    pub unseen: bool,
    pub in_water: bool,
    pub roshan_stops: Option<u8>,
}

pub(crate) fn compute_derived_stats(
    inputs: StatInputs<'_>,
    modifiers: &[StatModifier<'_>],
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
    let mut ranged = abilities
        .iter()
        .find(|ability| ability.id == AbilityId::SWITCH_STANCE)
        .map_or(is_ranged, |stance| !stance.on);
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
    let (mut carried, has_active_gem, boots_speed) = carried_stats(
        if kind == UnitKind::Courier {
            &[]
        } else {
            items
        },
        neutral,
        ranged,
        is_illusion,
        mod_flags.bauble_rank,
    );
    if let Some(neutral) =
        neutral.filter(|n| n.artifact == Some(dotaoss_core::STONEFEATHER_SATCHEL))
    {
        let satchel = dotaoss_core::stonefeather_bonus(neutral.active(), 100);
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
        ranged,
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
        unseen: source.unseen,
        in_water: source.in_water,
        missing_health_pct: missing_health_pct(source.health),
        out_of_mana: source.current_mana <= Fixed::ZERO,
        learned: &learned,
        ability_rank: &ability_rank,
    };
    for modifier in modifiers {
        let counts = match modifier.mark() {
            Some(Mark::UnstableCurrent) => false,
            // It outlives the Vendetta it quickens.
            Some(Mark::VendettaFast) => worn.has(Mark::Vendetta),
            _ => true,
        };
        if counts {
            active.add_modifier(*modifier, &context);
        }
    }
    if hero_id == Some(HeroId::RAZOR) && !mod_flags.passives_disabled {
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
    active.apply_passives(&context, attributes, &source, worn);
    if let Some(stops) = source.roshan_stops {
        let migration = &dotaoss_core::ROSHAN_MIGRATION;
        active.pace_flat +=
            (i32::from(stops) * migration.speed_per_stop).min(migration.max_speed_bonus);
        active.slow_resist =
            dotaoss_core::resist_both(active.slow_resist, migration.slow_resist_pct * 100);
    }
    // Dota gives Vengeful Spirit the speed Power Treads give a melee hero.
    let treads = items.iter().take(INVENTORY_SLOTS).flatten().find(|item| {
        hero_id == Some(HeroId::VENGEFUL_SPIRIT)
            && item.id == ItemId::POWER_TREADS
            && item.mute_left().is_zero()
    });
    active.boots_speed = treads
        .and_then(|treads| dotaoss_core::item_def(treads.id))
        .map_or(boots_speed, |treads| {
            boots_speed.max(Fixed::from_int(treads.carried.move_speed))
        });
    if !mod_flags.passives_disabled {
        if ability_rank(AbilityId::HORSEPOWER) > 0 || worn.has(Mark::Horsepower) {
            let data = &dotaoss_core::heroes::centaur::data::CENTAUR_HORSEPOWER_V;
            let fraction = Fixed::from_ratio(data.strength_to_movement_pct.first().int(), 100);
            active.boots_speed = active.boots_speed.max(attributes.strength * fraction);
            active.cap = active.cap.max(600);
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
    let momentum =
        ability_rank(AbilityId::MOMENTUM) > 0 && !mod_flags.passives_disabled && !is_illusion;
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

    // 1. Armor: base + agility + items + talents + effects.
    let base_armor = base_armor_s2
        .map(f32_to_fixed)
        .unwrap_or_else(|| unit_def.map_or(Fixed::ZERO, |u| Fixed::from_int(u.armor)));
    let base_armor = base_armor + dotaoss_core::agility_armor(attributes);
    let bonus_armor = if is_illusion {
        carried.armor.min(Fixed::ZERO) + Fixed::from_int(tal_armor.min(0))
    } else {
        carried.armor + Fixed::from_int(tal_armor)
    };
    let armor = base_armor + bonus_armor + active.armor;
    let armor = armor - base_armor * Fixed::from_ratio(active.base_armor_cut.0, 100);
    let armor = if active.total_armor_pct.0 == 0 {
        armor
    } else {
        let held = armor + active.armor_cut;
        let factor = (100 + active.total_armor_pct.0).max(0);
        held.min(Fixed::ZERO) + held.max(Fixed::ZERO).scale_pct(factor) - active.armor_cut
    };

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
    let raw_as = base_and_agi
        + base_pct_bonus
        + Fixed::from_int(carried.attack_speed + moon_as + tal_as + active.attack_speed.0)
        + active.attack_speed_fraction;
    let max_as_cap = if active.uncapped_attack_speed {
        Fixed::from_int(1_000)
    } else {
        Fixed::from_int(rules::MAX_ATTACK_SPEED)
    };
    let minimum_as = (base_as + rules::MIN_IAS).max(rules::MIN_ATTACK_SPEED);
    let scaled_as = raw_as
        .max(Fixed::from_int(minimum_as))
        .scale_pct((100 + carried.attack_speed_pct + active.attack_speed_pct.0).max(0));
    let clamped_as = Fixed {
        raw: scaled_as
            .raw
            .clamp(Fixed::from_int(rules::MIN_ATTACK_SPEED).raw, max_as_cap.raw),
    };
    let armor = if ability_rank(AbilityId::SWITCH_STANCE) > 0 {
        use dotaoss_core::heroes::troll_warlord::data::TROLL_WARLORD_SWITCH_STANCE_V as STANCE;
        let gained = (clamped_as - Fixed::from_int(base_as)).max(Fixed::ZERO);
        let interval = STANCE.attack_speed_interval.first().int().max(1);
        armor + gained.mul_ratio(STANCE.armor_per_interval.first().int(), interval)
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
    let sai = hero_id == Some(HeroId::KEZ)
        && (fights_with_sai(abilities) || (worn.has(Mark::KezSai) && !worn.has(Mark::KezKatana)));
    let bat_ms = if sai {
        KEZ_WEAPONS.sai_base_attack_time.first().secs().0
    } else {
        bat_ms
    };
    let kept_pct = (100 - carried.bat_reduce_pct).clamp(1, 200) as u32;
    let bat_ms = active.bat.unwrap_or(bat_ms).min(MOST as u32) * kept_pct / 100;
    let base_pt_ms = unit_def.map_or(350, |u| u.attack_point);
    let attack_time = dotaoss_core::attack_duration(bat_ms, clamped_as).max(1);
    let attack_point = dotaoss_core::attack_duration(base_pt_ms, clamped_as).clamp(1, attack_time);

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

    // 4. Status Resist: diminishing stacking from items + talents + effects.
    let mut sr_bp = carried.status_resist_bp;
    if tal_sr_pct > 0 {
        sr_bp = dotaoss_core::diminishing_both(sr_bp, tal_sr_pct * 100);
    }
    if active.status_resist > 0 {
        sr_bp = dotaoss_core::diminishing_both(sr_bp, active.status_resist);
    }
    let status_resist = Fixed::from_ratio(sr_bp.clamp(0, rules::NOMINAL_BP), rules::NOMINAL_BP);

    // 5. Evasion: multiplicative stacking via `dotaoss_core::Odds::or`.
    let mut evasion_odds = carried.evasion.or(active.evasion);
    if tal_evasion_pct > 0 {
        evasion_odds = evasion_odds.or(dotaoss_core::Odds::percent(
            tal_evasion_pct.clamp(0, 100) as u8
        ));
    }
    let evasion = evasion_odds.fraction();

    let base_range = if sai {
        Fixed::from_int(KEZ_WEAPONS.sai_attack_range.first().int())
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

    // 7. Vision & True Sight Radius.
    let night_bonus = if is_night {
        carried.night_vision
            + tal_night_vision
            + if upgrades.moon_shard && !is_illusion {
                dotaoss_core::MOON_SHARD_CONSUMED_NIGHT_VISION
            } else {
                0
            }
    } else {
        0
    };
    let mut vision_int = if is_illusion {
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
        base_vision_s2
            .saturating_add(night_bonus + active.vision.0)
            .max(0)
    };
    if carried.vision_reduce_pct != 0 {
        let keep = (100 - carried.vision_reduce_pct).clamp(0, 100);
        vision_int = (i64::from(vision_int) * i64::from(keep) / 100) as i32;
    }
    if mod_flags.ravens_veil_blind || active.ravens_blind {
        // Matches `dotaoss_server/src/game/systems/kez.rs::RAVENS_VEIL_VISION_PCT` (50%).
        vision_int = (i64::from(vision_int) * 50 / 100) as i32;
    }
    if mod_flags.nightmare_blind || active.nightmare {
        vision_int = vision_int.min(200);
    }
    if mod_flags.reflection_illusion {
        vision_int = 0;
    }
    let vision_radius = Fixed::from_int(vision_int.max(0));
    let true_sight_radius = Fixed::from_int(if has_active_gem { 900 } else { base_true_sight });

    // 8. Cast Rates `(cooldown_rate_bp, mana_cost_rate_bp)` when non-nominal.
    let mut cd_cut_bp = carried.cooldown_cut_bp;
    if tal_cdr_pct > 0 {
        cd_cut_bp = dotaoss_core::diminishing_both(cd_cut_bp, tal_cdr_pct * 100);
    }
    if active.cooldown_cut > 0 {
        cd_cut_bp = dotaoss_core::diminishing_both(cd_cut_bp, active.cooldown_cut);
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
        slowed: active.pace_slow.0 < 0 || mod_flags.has_slow,
        damage: active.damage,
        regen_gained: (
            Fixed::from_ratio(active.regen.0, 100),
            Fixed::from_ratio(active.regen.1, 100),
        ),
    }
}

#[cfg(test)]
pub(crate) mod tests;
