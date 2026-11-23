//! The talents a hero may learn, tier by tier, and the hero levels that open
//! them; and the Attribute Bonus, which Dota keeps under the talent tree.

use bota_proto::{TalentSlot, Talents};

use crate::rules;

/// One talent: what it changes. The numbers live in [`rules`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Talent {
    /// [`rules::TALENT_FEAST_ATTACK_SPEED`] more attack speed from a feast. In no tree since
    /// 7.42; kept to be offered again.
    FeastAttackSpeed,
    /// [`rules::TALENT_RAZE_STACK_DAMAGE`] more raze damage a stack.
    RazeStackDamage,
    /// [`rules::TALENT_FEAST_SOULS_PER_HERO`] more souls a feast takes from a
    /// hero.
    FeastSoulsPerHero,
    /// [`rules::TALENT_PRESENCE_ARMOR`] more armor and
    /// [`rules::TALENT_PRESENCE_MAGIC_PCT`] more magic resistance taken by the presence.
    PresenceArmor,
    /// [`rules::TALENT_REQUIEM_HOLD_TICKS`] more fear and slow from a requiem.
    RequiemFear,
    /// [`rules::TALENT_NECRO_SOUL_CAP`] more souls held from kills.
    NecroSoulCap,
    /// A raze also deals the caster's attack damage, as physical damage.
    RazeAttackDamage,
    /// Cast points [`rules::TALENT_FEAST_CAST_POINT_PCT`] of their length
    /// while a feast runs.
    FeastCastSpeed,
    /// [`TALENT_ARMOR`] more armor.
    Armor,
    /// [`TALENT_SPELL_LIFESTEAL_PCT`] more spell lifesteal.
    SpellLifesteal,
    /// The rot slows more. This and the Pudge talents below give what their bonuses in his
    /// imported values say, by the talent's key
    /// ([`AbilityValue::talented`](crate::AbilityValue::talented)).
    RotSlow,
    /// The hook deals more.
    HookDamage,
    /// The hook waits less.
    HookCooldown,
    /// A dismember holds longer and bites more often.
    DismemberDuration,
    /// The flesh heap's stacks and the meat shield's block are worth more.
    FleshHeapBonuses,
    /// A dismember bites harder.
    DismemberDamage,
    /// A feast heals [`rules::TALENT_FEAST_HEAL_PER_SOUL`] for every soul it takes (7.42).
    FeastHealPerSoul,
    /// +20% God's Strength slow resistance.
    GodsStrengthSlowResist,
    /// +3.5s Warcry duration.
    WarcryDuration,
    /// +25% Great Cleave damage.
    GreatCleaveDamage,
    /// -12s God's Strength cooldown.
    GodsStrengthCooldown,
    /// +8 Warcry armor.
    WarcryArmor,
    /// -25% Storm Hammer cooldown and mana cost.
    StormHammerCooldown,
    /// +1s Storm Hammer stun duration.
    StormHammerStun,
    /// +50% God's Strength damage.
    GodsStrengthDamage,
    /// +20 Movement Speed (`special_bonus_movement_speed_20`).
    MoveSpeed20,
    /// +10% Mana Drain slow / ally movement speed.
    ManaDrainSlow,
    /// +45 Mana Drain mana per second.
    ManaDrainRate,
    /// -2s Hex cooldown.
    HexCooldown,
    /// Earth Spike affects a 30° cone.
    EarthSpikeCone,
    /// +20 Finger of Death damage per kill.
    FingerDamagePerKill,
    /// +600 Earth Spike cast range and travel distance.
    EarthSpikeRange,
    /// +250 AoE Hex radius.
    HexAoe,
    /// +7 Strength (`special_bonus_strength_7`).
    Strength7,
    /// +35 Attack Damage (`special_bonus_attack_damage_35`).
    AttackDamage35,
    /// +35 Attack Speed vs Shadow Striked units (`special_bonus_unique_queen_of_pain_1`).
    ShadowStrikeAttackSpeed,
    /// -1s Shadow Strike damage interval (`special_bonus_unique_queen_of_pain_4`).
    ShadowStrikeInterval,
    /// -40s Sonic Wave cooldown (`special_bonus_unique_queen_of_pain_3`).
    SonicWaveCooldown,
    /// +100 Scream of Pain damage (`special_bonus_unique_queen_of_pain_2`).
    ScreamOfPainDamage,
    /// +215 Sonic Wave damage (`special_bonus_unique_queen_of_pain_7`).
    SonicWaveDamage,
    /// -2s Blink cooldown (`special_bonus_unique_queen_of_pain_6`).
    QopBlinkCooldown,
    /// +8% Battle Hunger self movement speed per affected unit (`special_bonus_unique_axe_8`).
    BattleHungerMoveSpeed,
    /// +3s Culling Blade boost duration (`special_bonus_unique_axe_culling_blade_speed_duration`).
    CullingBladeBoostDuration,
    /// +10 Berserker's Call bonus armor (`special_bonus_unique_axe_7`).
    BerserkersCallArmor,
    /// +8 Battle Hunger DPS (`special_bonus_unique_axe`).
    BattleHungerDps,
    /// +40 Counter Helix damage (`special_bonus_unique_axe_4`).
    CounterHelixDamage,
    /// +15 Strength (`special_bonus_strength_15`).
    Strength15,
    /// +150 Culling Blade damage and kill threshold (`special_bonus_unique_axe_5`).
    CullingBladeDamage,
    /// +70 Berserker's Call radius (`special_bonus_unique_axe_2`).
    BerserkersCallRadius,
    /// -25% Voodoo Restoration mana/s (`special_bonus_unique_witch_doctor_4`).
    VoodooRestorationMana,
    /// +175 Health (`special_bonus_hp_175`).
    Hp175,
    /// -3s Paralyzing Cask cooldown (`special_bonus_unique_witch_doctor_6`).
    ParalyzingCaskCooldown,
    /// +1 Maledict burst / +4s duration (`special_bonus_unique_witch_doctor_7`).
    MaledictDuration,
    /// Maledict spreads on death (`special_bonus_unique_witch_doctor_maledict_spread`).
    MaledictSpread,
    /// +1% max HP Voodoo Restoration heal (`special_bonus_unique_witch_doctor_2`).
    VoodooRestorationMaxHpHeal,
    /// +6 Paralyzing Cask bounces (`special_bonus_unique_witch_doctor_3`).
    ParalyzingCaskBounces,
    /// +35 Death Ward damage (`special_bonus_unique_witch_doctor_5`).
    DeathWardDamage,
}

impl Talent {
    /// Dota's internal name of the talent, the ability its tooltip and icon
    /// are found by.
    pub const fn key(self) -> &'static str {
        match self {
            Talent::FeastAttackSpeed => "special_bonus_unique_nevermore_4",
            Talent::RazeStackDamage => "special_bonus_unique_nevermore_7",
            Talent::FeastSoulsPerHero => {
                "special_bonus_unique_nevermore_frenzy_max_collection_count"
            }
            Talent::PresenceArmor => "special_bonus_unique_nevermore_3",
            Talent::RequiemFear => "special_bonus_unique_nevermore_6",
            Talent::NecroSoulCap => "special_bonus_unique_nevermore_1",
            Talent::RazeAttackDamage => "special_bonus_unique_nevermore_raze_procsattacks",
            Talent::FeastCastSpeed => "special_bonus_unique_nevermore_frenzy_castspeed",
            Talent::Armor => "special_bonus_armor_5",
            Talent::SpellLifesteal => "special_bonus_spell_lifesteal_8",
            Talent::RotSlow => "special_bonus_unique_pudge_4",
            Talent::HookDamage => "special_bonus_unique_pudge_7",
            Talent::HookCooldown => "special_bonus_unique_pudge_5",
            Talent::DismemberDuration => "special_bonus_unique_pudge_6",
            Talent::FleshHeapBonuses => "special_bonus_unique_pudge_1",
            Talent::DismemberDamage => "special_bonus_unique_pudge_3",
            Talent::FeastHealPerSoul => "special_bonus_unique_nevermore_frenzy_heal_per_soul",
            Talent::GodsStrengthSlowResist => "special_bonus_unique_sven_gods_strength_slow_resist",
            Talent::WarcryDuration => "special_bonus_unique_sven_5",
            Talent::GreatCleaveDamage => "special_bonus_unique_sven_8",
            Talent::GodsStrengthCooldown => "special_bonus_unique_sven_3",
            Talent::WarcryArmor => "special_bonus_unique_sven_7",
            Talent::StormHammerCooldown => "special_bonus_unique_sven_stormhammer_cooldown",
            Talent::StormHammerStun => "special_bonus_unique_sven_4",
            Talent::GodsStrengthDamage => "special_bonus_unique_sven_2",
            Talent::MoveSpeed20 => "special_bonus_movement_speed_20",
            Talent::ManaDrainSlow => "special_bonus_unique_lion_6",
            Talent::ManaDrainRate => "special_bonus_unique_lion_11",
            Talent::HexCooldown => "special_bonus_unique_lion_5",
            Talent::EarthSpikeCone => "special_bonus_unique_lion_10",
            Talent::FingerDamagePerKill => "special_bonus_unique_lion_8",
            Talent::EarthSpikeRange => "special_bonus_unique_lion_2",
            Talent::HexAoe => "special_bonus_unique_lion_4",
            Talent::Strength7 => "special_bonus_strength_7",
            Talent::AttackDamage35 => "special_bonus_attack_damage_35",
            Talent::ShadowStrikeAttackSpeed => "special_bonus_unique_queen_of_pain_1",
            Talent::ShadowStrikeInterval => "special_bonus_unique_queen_of_pain_4",
            Talent::SonicWaveCooldown => "special_bonus_unique_queen_of_pain_3",
            Talent::ScreamOfPainDamage => "special_bonus_unique_queen_of_pain_2",
            Talent::SonicWaveDamage => "special_bonus_unique_queen_of_pain_7",
            Talent::QopBlinkCooldown => "special_bonus_unique_queen_of_pain_6",
            Talent::BattleHungerMoveSpeed => "special_bonus_unique_axe_8",
            Talent::CullingBladeBoostDuration => {
                "special_bonus_unique_axe_culling_blade_speed_duration"
            }
            Talent::BerserkersCallArmor => "special_bonus_unique_axe_7",
            Talent::BattleHungerDps => "special_bonus_unique_axe",
            Talent::CounterHelixDamage => "special_bonus_unique_axe_4",
            Talent::Strength15 => "special_bonus_strength_15",
            Talent::CullingBladeDamage => "special_bonus_unique_axe_5",
            Talent::BerserkersCallRadius => "special_bonus_unique_axe_2",
            Talent::VoodooRestorationMana => "special_bonus_unique_witch_doctor_4",
            Talent::Hp175 => "special_bonus_hp_175",
            Talent::ParalyzingCaskCooldown => "special_bonus_unique_witch_doctor_6",
            Talent::MaledictDuration => "special_bonus_unique_witch_doctor_7",
            Talent::MaledictSpread => "special_bonus_unique_witch_doctor_maledict_spread",
            Talent::VoodooRestorationMaxHpHeal => "special_bonus_unique_witch_doctor_2",
            Talent::ParalyzingCaskBounces => "special_bonus_unique_witch_doctor_3",
            Talent::DeathWardDamage => "special_bonus_unique_witch_doctor_5",
        }
    }
}

/// A hero's whole tree, indexed by [`TalentSlot`].
pub type TalentTree = [Talent; TalentSlot::COUNT as usize];

/// The hero level a talent opens at, given what is learned already: its
/// tier's level, or, once the other talent of its tier is taken,
/// [`rules::TALENT_SECOND_LEVELS`].
#[inline]
pub fn talent_floor(slot: TalentSlot, learned: Talents) -> u8 {
    let tier = usize::from(slot.tier());
    if learned.has(slot.other()) {
        rules::TALENT_SECOND_LEVELS[tier]
    } else {
        rules::TALENT_LEVELS[tier]
    }
}

/// The hero level the Attribute Bonus waits for to take one more level
/// above `level`.
#[inline]
pub const fn attribute_bonus_floor(level: u8) -> u8 {
    rules::ATTRIBUTE_BONUS_LEVELS_APART * (level + 1)
}

/// Armor the generic `special_bonus_armor_5` gives: its imported `value`.
pub const TALENT_ARMOR: i32 = crate::heroes_data::SPECIAL_BONUS_ARMOR_5
    .value("value")
    .first()
    .int();

/// Percent of spell damage the generic `special_bonus_spell_lifesteal_8` heals: its imported
/// `value`.
pub const TALENT_SPELL_LIFESTEAL_PCT: i32 = crate::heroes_data::SPECIAL_BONUS_SPELL_LIFESTEAL_8
    .value("value")
    .first()
    .int();

/// Flat movement speed the generic `special_bonus_movement_speed_20` gives: its imported `value`.
pub const TALENT_MOVE_SPEED_20: i32 = crate::heroes_data::SPECIAL_BONUS_MOVEMENT_SPEED_20
    .value("value")
    .first()
    .int();

/// Strength the generic `special_bonus_strength_7` gives: its imported `value`.
pub const TALENT_STRENGTH_7: i32 = crate::heroes_data::SPECIAL_BONUS_STRENGTH_7
    .value("value")
    .first()
    .int();

/// Flat bonus attack damage the generic `special_bonus_attack_damage_35` gives: its imported `value`.
pub const TALENT_ATTACK_DAMAGE_35: i32 = crate::heroes_data::SPECIAL_BONUS_ATTACK_DAMAGE_35
    .value("value")
    .first()
    .int();

/// Strength the generic `special_bonus_strength_15` gives: its imported `value`.
pub const TALENT_STRENGTH_15: i32 = crate::heroes_data::SPECIAL_BONUS_STRENGTH_15
    .value("value")
    .first()
    .int();

/// Health the generic `special_bonus_hp_175` gives: its imported `value`.
pub const TALENT_HP_175: i32 = crate::heroes_data::SPECIAL_BONUS_HP_175
    .value("value")
    .first()
    .int();

/// Whether a hero with a tree has learned the talent whose Dota key is `key`.
#[inline]
pub fn has_talent_key(tree: &TalentTree, learned: Talents, key: &str) -> bool {
    tree.iter()
        .enumerate()
        .any(|(at, held)| held.key() == key && learned.has(TalentSlot(at as u8)))
}

/// Whether a hero with a tree has learned a talent.
#[inline]
pub fn has_talent(tree: &TalentTree, learned: Talents, talent: Talent) -> bool {
    tree.iter()
        .enumerate()
        .any(|(at, held)| *held == talent && learned.has(TalentSlot(at as u8)))
}
