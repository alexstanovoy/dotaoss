//! The talents a hero may learn, tier by tier, and the hero levels that open
//! them; and the Attribute Bonus, which Dota keeps under the talent tree.

use dotaoss_proto::{HeroId, TalentSlot, Talents};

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
    /// Generic `+5` armor (`special_bonus_armor_5`).
    Armor,
    /// Generic `+8%` spell lifesteal (`special_bonus_spell_lifesteal_8`).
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
    /// +75 Fissure damage (`special_bonus_unique_earthshaker_4`).
    FissureDamage,
    /// +25 Base Attack Damage (`special_bonus_attack_base_damage_25`).
    AttackBaseDamage25,
    /// +50 Aftershock damage (`special_bonus_unique_earthshaker_6`).
    AftershockDamage,
    /// +200 Fissure cast range (`special_bonus_unique_earthshaker_3`).
    FissureRange,
    /// +65% Enchant Totem base damage (`special_bonus_unique_earthshaker_totem_damage`).
    EnchantTotemDamage,
    /// +45 Echo Slam echo damage (`special_bonus_unique_earthshaker_2`).
    EchoSlamDamage,
    /// -1.5s Enchant Totem cooldown (`special_bonus_unique_earthshaker`).
    EnchantTotemCooldown,
    /// -50% Echo Slam cooldown (`special_bonus_unique_earthshaker_echo_cd`).
    EchoSlamCooldown,
    /// +2s Sadist stack duration (`special_bonus_unique_necrophos_heartstopper_regen_duration`).
    SadistDuration,
    /// -2.5s Ghost Shroud cooldown (`special_bonus_unique_necrophos_6`).
    GhostShroudCooldown,
    /// +60 Death Pulse heal (`special_bonus_unique_necrophos_4`).
    DeathPulseHeal,
    /// +15% Ghost Shroud slow (`special_bonus_unique_necrophos_3`).
    GhostShroudSlow,
    /// +20% Heartstopper Aura enemy heal/regen reduction (`special_bonus_unique_necrophos_5`).
    HeartstopperHealReduction,
    /// +50 AoE radius (`special_bonus_spell_aoe_50`).
    SpellAoe50,
    /// -2.5s Death Pulse cooldown (`special_bonus_unique_necrophos`).
    DeathPulseCooldown,
    /// +0.3 Reaper's Scythe damage per missing HP (`special_bonus_unique_necrophos_reaper_scythe_damage_per_health`).
    ReapersScytheDamage,
    /// +30 Headshot damage (`special_bonus_unique_sniper_headshot_damage`).
    HeadshotDamage,
    /// +50 Take Aim passive attack range (`special_bonus_unique_sniper_5`).
    TakeAimRange,
    /// +150 Assassinate damage (`special_bonus_unique_sniper_1`).
    AssassinateDamage,
    /// +45 Attack Speed during Take Aim (`special_bonus_unique_sniper_6`).
    TakeAimAttackSpeed,
    /// +30% Shrapnel damage (`special_bonus_unique_sniper_shrapnel_damage`).
    ShrapnelDamage,
    /// +2s Take Aim duration (`special_bonus_unique_sniper_4`).
    TakeAimDuration,
    /// +50 max Headshot knockback (`special_bonus_unique_sniper_3`).
    HeadshotKnockback,
    /// -30s Shrapnel charge restore time (`special_bonus_unique_sniper_2`).
    ShrapnelChargeRestore,
    /// +20% Gush slow (`special_bonus_unique_tidehunter_5`).
    GushSlow,
    /// -10% Anchor Smash damage reduction (`special_bonus_unique_tidehunter_3`).
    AnchorSmashReduction,
    /// -15s Ravage cooldown (`special_bonus_unique_tidehunter_ravage_cooldown`).
    RavageCooldown,
    /// +90 Gush damage (`special_bonus_unique_tidehunter_2`).
    GushDamage,
    /// -4 Gush armor (`special_bonus_unique_tidehunter`).
    GushArmor,
    /// Kraken Shell cleanse triggers 50% Anchor Smash (`special_bonus_unique_tidehunter_smash_on_blubber`).
    KrakenShellSmash,
    /// Anchor Smash affects buildings at 50% damage (`special_bonus_unique_tidehunter_10`).
    AnchorSmashBuildings,
    /// +1.0s Ravage stun duration (`special_bonus_unique_tidehunter_7`).
    RavageStun,
    /// +15 Corrosive Skin DPS (`special_bonus_unique_viper_1`).
    CorrosiveSkinDps,
    /// +1s Viper Strike duration (`special_bonus_unique_viper_4`).
    ViperStrikeDuration,
    /// +15% Poison Attack slow and damage (`special_bonus_unique_viper_7`).
    PoisonAttackPct,
    /// +20/+50 Nethertoxin min/max DPS (`special_bonus_unique_viper_3`).
    NethertoxinDps,
    /// +0.35 Predator damage per missing HP% (`special_bonus_unique_viper_predator_damage`).
    PredatorDamage,
    /// +70 Viper Strike DPS (`special_bonus_unique_viper_2`).
    ViperStrikeDps,
    /// -50% Viper Strike cooldown and mana cost (`special_bonus_unique_viper_8`).
    ViperStrikeCost,
    /// Nethertoxin expands by +25 radius every 0.5s (`special_bonus_unique_viper_nethertoxin_radius`).
    NethertoxinRadius,
    /// +200 Health (`special_bonus_hp_200`).
    Hp200,
    /// +20 Attack Damage (`special_bonus_attack_damage_20`).
    AttackDamage20,
    /// -8s Spirit Siphon Charge Restore Time (`special_bonus_unique_death_prophet_5`).
    SpiritSiphonChargeRestore,
    /// +125 Silence AoE (`special_bonus_unique_death_prophet_silence_aoe`).
    SilenceAoe,
    /// +110 Crypt Swarm Damage (`special_bonus_unique_death_prophet_crypt_swarm_damage`).
    CryptSwarmDamage,
    /// +6 Exorcism Spirits (`special_bonus_unique_death_prophet`).
    ExorcismSpirits,
    /// +1 Witchcraft Spirit (`special_bonus_unique_death_prophet_2`).
    WitchcraftSpirit,
    /// Unslowable During Exorcism (`special_bonus_unique_death_prophet_4`).
    ExorcismUnslowable,
    /// +10% Cloak and Dagger movement speed while invisible (`special_bonus_unique_riki_8`).
    CloakAndDaggerMoveSpeed,
    /// +50 Smoke Screen radius (`special_bonus_unique_riki_7`).
    SmokeScreenRadius,
    /// -3s Smoke Screen cooldown (`special_bonus_unique_riki_3`).
    SmokeScreenCooldown,
    /// +15% base attack damage to Tricks of the Trade (`special_bonus_unique_riki_tricks_dmg`).
    TricksOfTheTradeDamage,
    /// -1s Blink Strike cooldown (`special_bonus_unique_riki_5`).
    BlinkStrikeCooldown,
    /// +0.3 Backstab Agility multiplier (`special_bonus_unique_riki_1`).
    BackstabMultiplier,
    /// +500 Blink Strike cast range (`special_bonus_unique_riki_9`).
    BlinkStrikeCastRange,
    /// -4s Tricks of the Trade cooldown (`special_bonus_unique_riki_6`).
    TricksOfTheTradeCooldown,
    /// +0.5s Pounce leash duration (`special_bonus_unique_slark`).
    PounceLeashDuration,
    /// -0.75s Dark Pact cooldown (`special_bonus_unique_slark_6`).
    DarkPactCooldown,
    /// +30 Shadow Dance passive HP regen (`special_bonus_unique_slark_8`).
    ShadowDanceRegen,
    /// +70 Dark Pact total damage (`special_bonus_unique_slark_2`).
    DarkPactDamage,
    /// +100 Shadow Dance active attack speed (`special_bonus_unique_slark_7`).
    ShadowDanceAttackSpeed,
    /// +20s Essence Shift duration (`special_bonus_unique_slark_4`).
    EssenceShiftDuration,
    /// +1 Essence Shift Agility gain (`special_bonus_unique_slark_5`).
    EssenceShiftAgility,
    /// +1.25s Shadow Dance duration (`special_bonus_unique_slark_3`).
    ShadowDanceDuration,
    /// +25% Homing Missile damage (`special_bonus_unique_gyrocopter_homing_missile_damage`).
    HomingMissileDamage,
    /// -10s Call Down cooldown (`special_bonus_unique_gyrocopter_5`).
    CallDownCooldown,
    /// +0.3s Homing Missile stun duration (`special_bonus_unique_gyrocopter_6`).
    HomingMissileStun,
    /// +14 Rocket Barrage damage (`special_bonus_unique_gyrocopter_3`).
    RocketBarrageDamage,
    /// +3 Flak Cannon attacks (`special_bonus_unique_gyrocopter_2`).
    FlakCannonAttacks,
    /// 2x Afterburner move speed (`special_bonus_unique_gyrocopter_4`).
    AfterburnerSpeed,
    /// -6s Flak Cannon cooldown (`special_bonus_unique_gyrocopter_1`).
    FlakCannonCooldown,
    /// +4 Armor (`special_bonus_armor_4`).
    Armor4,
    /// +0.75s Plasma Field slow duration (`special_bonus_unique_razor_4`).
    PlasmaFieldSlowDuration,
    /// +12 Strength (`special_bonus_strength_12`).
    Strength12,
    /// +6 Static Link damage steal per second (`special_bonus_unique_razor`).
    StaticLinkDrainRate,
    /// -0.1s Eye of the Storm strike interval (`special_bonus_unique_razor_2`).
    EyeOfTheStormInterval,
    /// +35% Storm Surge damage and +35% slow (`special_bonus_unique_razor_storm_surge_damage_and_slow`).
    StormSurgeDamageAndSlow,
    /// Static Link also steals Attack Speed (`special_bonus_unique_razor_static_link_aspd`).
    StaticLinkAttackSpeed,
    /// Plasma Field releases a 2nd ring after 0.8s dealing 30% less damage (`special_bonus_unique_razor_plasmafield_second_ring`).
    PlasmaFieldSecondRing,
    /// +12 Intelligence (`special_bonus_intelligence_12`).
    Intelligence12,
    /// -4.5s Crystal Nova cooldown (`special_bonus_unique_crystal_maiden_5`).
    CrystalNovaCooldown,
    /// +100 Frostbite cast range (`special_bonus_unique_crystal_maiden_frostbite_castrange`).
    FrostbiteCastRange,
    /// +45 Freezing Field damage (`special_bonus_unique_crystal_maiden_3`).
    FreezingFieldDamage,
    /// +20% Glacial Guard mana-to-barrier (`special_bonus_unique_crystal_maiden_glacial_guard_mana_multiplier`).
    GlacialGuardManaMultiplier,
    /// +300 Crystal Nova damage (`special_bonus_unique_crystal_maiden_2`).
    CrystalNovaDamage,
    /// +1.0s Frostbite duration (`special_bonus_unique_crystal_maiden_1`).
    FrostbiteDuration,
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
            Talent::FissureDamage => "special_bonus_unique_earthshaker_4",
            Talent::AttackBaseDamage25 => "special_bonus_attack_base_damage_25",
            Talent::AftershockDamage => "special_bonus_unique_earthshaker_6",
            Talent::FissureRange => "special_bonus_unique_earthshaker_3",
            Talent::EnchantTotemDamage => "special_bonus_unique_earthshaker_totem_damage",
            Talent::EchoSlamDamage => "special_bonus_unique_earthshaker_2",
            Talent::EnchantTotemCooldown => "special_bonus_unique_earthshaker",
            Talent::EchoSlamCooldown => "special_bonus_unique_earthshaker_echo_cd",
            Talent::SadistDuration => "special_bonus_unique_necrophos_heartstopper_regen_duration",
            Talent::GhostShroudCooldown => "special_bonus_unique_necrophos_6",
            Talent::DeathPulseHeal => "special_bonus_unique_necrophos_4",
            Talent::GhostShroudSlow => "special_bonus_unique_necrophos_3",
            Talent::HeartstopperHealReduction => "special_bonus_unique_necrophos_5",
            Talent::SpellAoe50 => "special_bonus_spell_aoe_50",
            Talent::DeathPulseCooldown => "special_bonus_unique_necrophos",
            Talent::ReapersScytheDamage => {
                "special_bonus_unique_necrophos_reaper_scythe_damage_per_health"
            }
            Talent::HeadshotDamage => "special_bonus_unique_sniper_headshot_damage",
            Talent::TakeAimRange => "special_bonus_unique_sniper_5",
            Talent::AssassinateDamage => "special_bonus_unique_sniper_1",
            Talent::TakeAimAttackSpeed => "special_bonus_unique_sniper_6",
            Talent::ShrapnelDamage => "special_bonus_unique_sniper_shrapnel_damage",
            Talent::TakeAimDuration => "special_bonus_unique_sniper_4",
            Talent::HeadshotKnockback => "special_bonus_unique_sniper_3",
            Talent::ShrapnelChargeRestore => "special_bonus_unique_sniper_2",
            Talent::GushSlow => "special_bonus_unique_tidehunter_5",
            Talent::AnchorSmashReduction => "special_bonus_unique_tidehunter_3",
            Talent::RavageCooldown => "special_bonus_unique_tidehunter_ravage_cooldown",
            Talent::GushDamage => "special_bonus_unique_tidehunter_2",
            Talent::GushArmor => "special_bonus_unique_tidehunter",
            Talent::KrakenShellSmash => "special_bonus_unique_tidehunter_smash_on_blubber",
            Talent::AnchorSmashBuildings => "special_bonus_unique_tidehunter_10",
            Talent::RavageStun => "special_bonus_unique_tidehunter_7",
            Talent::CorrosiveSkinDps => "special_bonus_unique_viper_1",
            Talent::ViperStrikeDuration => "special_bonus_unique_viper_4",
            Talent::PoisonAttackPct => "special_bonus_unique_viper_7",
            Talent::NethertoxinDps => "special_bonus_unique_viper_3",
            Talent::PredatorDamage => "special_bonus_unique_viper_predator_damage",
            Talent::ViperStrikeDps => "special_bonus_unique_viper_2",
            Talent::ViperStrikeCost => "special_bonus_unique_viper_8",
            Talent::NethertoxinRadius => "special_bonus_unique_viper_nethertoxin_radius",
            Talent::Hp200 => "special_bonus_hp_200",
            Talent::AttackDamage20 => "special_bonus_attack_damage_20",
            Talent::SpiritSiphonChargeRestore => "special_bonus_unique_death_prophet_5",
            Talent::SilenceAoe => "special_bonus_unique_death_prophet_silence_aoe",
            Talent::CryptSwarmDamage => "special_bonus_unique_death_prophet_crypt_swarm_damage",
            Talent::ExorcismSpirits => "special_bonus_unique_death_prophet",
            Talent::WitchcraftSpirit => "special_bonus_unique_death_prophet_2",
            Talent::ExorcismUnslowable => "special_bonus_unique_death_prophet_4",
            Talent::CloakAndDaggerMoveSpeed => "special_bonus_unique_riki_8",
            Talent::SmokeScreenRadius => "special_bonus_unique_riki_7",
            Talent::SmokeScreenCooldown => "special_bonus_unique_riki_3",
            Talent::TricksOfTheTradeDamage => "special_bonus_unique_riki_tricks_dmg",
            Talent::BlinkStrikeCooldown => "special_bonus_unique_riki_5",
            Talent::BackstabMultiplier => "special_bonus_unique_riki_1",
            Talent::BlinkStrikeCastRange => "special_bonus_unique_riki_9",
            Talent::TricksOfTheTradeCooldown => "special_bonus_unique_riki_6",
            Talent::PounceLeashDuration => "special_bonus_unique_slark",
            Talent::DarkPactCooldown => "special_bonus_unique_slark_6",
            Talent::ShadowDanceRegen => "special_bonus_unique_slark_8",
            Talent::DarkPactDamage => "special_bonus_unique_slark_2",
            Talent::ShadowDanceAttackSpeed => "special_bonus_unique_slark_7",
            Talent::EssenceShiftDuration => "special_bonus_unique_slark_4",
            Talent::EssenceShiftAgility => "special_bonus_unique_slark_5",
            Talent::ShadowDanceDuration => "special_bonus_unique_slark_3",
            Talent::HomingMissileDamage => "special_bonus_unique_gyrocopter_homing_missile_damage",
            Talent::CallDownCooldown => "special_bonus_unique_gyrocopter_5",
            Talent::HomingMissileStun => "special_bonus_unique_gyrocopter_6",
            Talent::RocketBarrageDamage => "special_bonus_unique_gyrocopter_3",
            Talent::FlakCannonAttacks => "special_bonus_unique_gyrocopter_2",
            Talent::AfterburnerSpeed => "special_bonus_unique_gyrocopter_4",
            Talent::FlakCannonCooldown => "special_bonus_unique_gyrocopter_1",
            Talent::Armor4 => "special_bonus_armor_4",
            Talent::PlasmaFieldSlowDuration => "special_bonus_unique_razor_4",
            Talent::Strength12 => "special_bonus_strength_12",
            Talent::StaticLinkDrainRate => "special_bonus_unique_razor",
            Talent::EyeOfTheStormInterval => "special_bonus_unique_razor_2",
            Talent::StormSurgeDamageAndSlow => {
                "special_bonus_unique_razor_storm_surge_damage_and_slow"
            }
            Talent::StaticLinkAttackSpeed => "special_bonus_unique_razor_static_link_aspd",
            Talent::PlasmaFieldSecondRing => "special_bonus_unique_razor_plasmafield_second_ring",
            Talent::Intelligence12 => "special_bonus_intelligence_12",
            Talent::CrystalNovaCooldown => "special_bonus_unique_crystal_maiden_5",
            Talent::FrostbiteCastRange => "special_bonus_unique_crystal_maiden_frostbite_castrange",
            Talent::FreezingFieldDamage => "special_bonus_unique_crystal_maiden_3",
            Talent::GlacialGuardManaMultiplier => {
                "special_bonus_unique_crystal_maiden_glacial_guard_mana_multiplier"
            }
            Talent::CrystalNovaDamage => "special_bonus_unique_crystal_maiden_2",
            Talent::FrostbiteDuration => "special_bonus_unique_crystal_maiden_1",
        }
    }
}

/// A hero's whole tree, indexed by [`TalentSlot`].
pub type TalentTree = [Talent; TalentSlot::COUNT as usize];

/// The hero level a talent opens at, given what is learned already: its
/// tier's level, or, once the other talent of its tier is taken,
/// [`rules::TALENT_SECOND_LEVELS`]. Invalid slots have an unreachable floor.
#[inline]
pub fn talent_floor(slot: TalentSlot, learned: Talents) -> u8 {
    if slot.index() >= TalentSlot::COUNT {
        return u8::MAX;
    }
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
    rules::ATTRIBUTE_BONUS_LEVELS_APART.saturating_mul(level.saturating_add(1))
}

/// A stat granted unconditionally by a generic `special_bonus_*` talent, read from its imported
/// [`AbilityData`](crate::AbilityData) row so new heroes need no manual `stats.rs` match arms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatTalent {
    Hp(i32),
    Mana(i32),
    /// Health regen per second in tenths (e.g., `+6` HP/s -> `60`).
    HpRegen(i32),
    /// Mana regen per second in tenths (e.g., `+1.5` MP/s -> `15`).
    MpRegen(i32),
    Strength(i32),
    Agility(i32),
    Intelligence(i32),
    AllStats(i32),
    Armor(i32),
    MovementSpeed(i32),
    AttackDamage(i32),
    AttackBaseDamage(i32),
    AttackSpeed(i32),
    AttackRange(i32),
    CastRange(i32),
    MagicResistance(i32),
    Evasion(i32),
    Lifesteal(i32),
    SpellLifesteal(i32),
    SpellAmp(i32),
    SpellAoe(i32),
    CooldownReduction(i32),
    ManaReduction(i32),
    StatusResistance(i32),
    SlowResistance(i32),
    NightVision(i32),
    Cleave(i32),
}

/// Resolves an imported [`AbilityData`](crate::AbilityData) row for a generic
/// `special_bonus_<stat>_<N>` talent to its [`StatTalent`], or `None` for hero-specific talents.
pub fn stat_talent_of_data(data: &crate::AbilityData) -> Option<StatTalent> {
    let key = data.key;
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    let suffix_is_digits = |prefix: &str| key.strip_prefix(prefix).is_some_and(digits);
    let regen_suffix = |prefix: &str| {
        key.strip_prefix(prefix).is_some_and(|suffix| {
            suffix.split_once('_').map_or_else(
                || digits(suffix),
                |(whole, fraction)| digits(whole) && digits(fraction),
            )
        })
    };
    let val = data.find("value")?.first();
    if regen_suffix("special_bonus_hp_regen_") {
        return Some(StatTalent::HpRegen(val.0 / 100));
    }
    if regen_suffix("special_bonus_mp_regen_") {
        return Some(StatTalent::MpRegen(val.0 / 100));
    }
    let ctor: fn(i32) -> StatTalent = if suffix_is_digits("special_bonus_hp_") {
        StatTalent::Hp
    } else if suffix_is_digits("special_bonus_mp_") || suffix_is_digits("special_bonus_mana_") {
        StatTalent::Mana
    } else if suffix_is_digits("special_bonus_strength_") {
        StatTalent::Strength
    } else if suffix_is_digits("special_bonus_agility_") {
        StatTalent::Agility
    } else if suffix_is_digits("special_bonus_intelligence_") {
        StatTalent::Intelligence
    } else if suffix_is_digits("special_bonus_all_stats_") {
        StatTalent::AllStats
    } else if suffix_is_digits("special_bonus_armor_") {
        StatTalent::Armor
    } else if suffix_is_digits("special_bonus_movement_speed_") {
        StatTalent::MovementSpeed
    } else if suffix_is_digits("special_bonus_attack_damage_") {
        StatTalent::AttackDamage
    } else if suffix_is_digits("special_bonus_attack_base_damage_") {
        StatTalent::AttackBaseDamage
    } else if suffix_is_digits("special_bonus_attack_speed_") {
        StatTalent::AttackSpeed
    } else if suffix_is_digits("special_bonus_attack_range_") {
        StatTalent::AttackRange
    } else if suffix_is_digits("special_bonus_cast_range_") {
        StatTalent::CastRange
    } else if suffix_is_digits("special_bonus_magic_resistance_") {
        StatTalent::MagicResistance
    } else if suffix_is_digits("special_bonus_evasion_") {
        StatTalent::Evasion
    } else if suffix_is_digits("special_bonus_lifesteal_") {
        StatTalent::Lifesteal
    } else if suffix_is_digits("special_bonus_spell_lifesteal_") {
        StatTalent::SpellLifesteal
    } else if suffix_is_digits("special_bonus_spell_amplify_") {
        StatTalent::SpellAmp
    } else if suffix_is_digits("special_bonus_spell_aoe_") {
        StatTalent::SpellAoe
    } else if suffix_is_digits("special_bonus_cooldown_reduction_") {
        StatTalent::CooldownReduction
    } else if suffix_is_digits("special_bonus_mana_reduction_") {
        StatTalent::ManaReduction
    } else if suffix_is_digits("special_bonus_status_resistance_") {
        StatTalent::StatusResistance
    } else if suffix_is_digits("special_bonus_slow_resistance_") {
        StatTalent::SlowResistance
    } else if suffix_is_digits("special_bonus_night_vision_") {
        StatTalent::NightVision
    } else if suffix_is_digits("special_bonus_cleave_") {
        StatTalent::Cleave
    } else {
        return None;
    };
    Some(ctor(val.int()))
}

/// Resolves a generic `special_bonus_<stat>_<N>` talent key to its [`StatTalent`] using the
/// imported `AbilityData::value("value")`, or `None` for hero-specific / non-stat talents.
pub fn stat_talent(key: &str) -> Option<StatTalent> {
    let data = crate::ability_data(key)?;
    stat_talent_of_data(data)
}

/// The 8 talent keys in [`TalentSlot`] order for `hero`, directly from its imported
/// [`HeroData::talents`](crate::HeroData::talents).
#[inline]
pub fn hero_talent_keys(hero: HeroId) -> Option<&'static [&'static str; 8]> {
    crate::hero_data(hero).map(|data| &data.talents)
}

/// Whether `learned` includes the talent slot whose key in `keys` is `key`.
#[inline]
pub fn has_talent_key_in(
    keys: &[&str; TalentSlot::COUNT as usize],
    learned: Talents,
    key: &str,
) -> bool {
    keys.iter()
        .enumerate()
        .any(|(at, held)| *held == key && TalentSlot::new(at as u8).is_some_and(|s| learned.has(s)))
}

/// Whether `hero` with `learned` talents has learned the talent whose Dota key is `key`,
/// reading directly from [`hero_talent_keys`] without needing a [`Talent`] enum variant.
#[inline]
pub fn has_talent_key_of(hero: HeroId, learned: Talents, key: &str) -> bool {
    hero_talent_keys(hero).is_some_and(|keys| has_talent_key_in(keys, learned, key))
}

/// Whether a hero with a tree has learned the talent whose Dota key is `key`.
#[inline]
pub fn has_talent_key(tree: &TalentTree, learned: Talents, key: &str) -> bool {
    tree.iter().enumerate().any(|(at, held)| {
        held.key() == key && TalentSlot::new(at as u8).is_some_and(|s| learned.has(s))
    })
}

/// Whether a hero with a tree has learned a talent.
#[inline]
pub fn has_talent(tree: &TalentTree, learned: Talents, talent: Talent) -> bool {
    tree.iter().enumerate().any(|(at, held)| {
        *held == talent && TalentSlot::new(at as u8).is_some_and(|s| learned.has(s))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generic_stat_talents_resolve_from_imported_data() {
        assert_eq!(stat_talent(Talent::Armor.key()), Some(StatTalent::Armor(5)));
        assert_eq!(
            stat_talent(Talent::SpellLifesteal.key()),
            Some(StatTalent::SpellLifesteal(8))
        );
        assert_eq!(
            stat_talent(Talent::MoveSpeed20.key()),
            Some(StatTalent::MovementSpeed(20))
        );
        assert_eq!(
            stat_talent(Talent::Strength7.key()),
            Some(StatTalent::Strength(7))
        );
        assert_eq!(
            stat_talent(Talent::Strength15.key()),
            Some(StatTalent::Strength(15))
        );
        assert_eq!(
            stat_talent(Talent::AttackDamage35.key()),
            Some(StatTalent::AttackDamage(35))
        );
        assert_eq!(stat_talent(Talent::Hp175.key()), Some(StatTalent::Hp(175)));
        assert_eq!(stat_talent(Talent::WarcryArmor.key()), None);
        assert_eq!(stat_talent("special_bonus_hp_regen_6"), None);
    }

    #[test]
    fn shared_fractional_health_regen_talent_resolves() {
        assert_eq!(
            stat_talent("special_bonus_hp_regen_4_5"),
            Some(StatTalent::HpRegen(45))
        );
    }

    #[test]
    fn extended_stat_talents_and_hero_talent_keys_resolve() {
        use crate::{AbilityData, AbilityValue, Dec};

        macro_rules! sample {
            ($key:expr, $val:expr) => {{
                const DATA: AbilityData = AbilityData {
                    key: $key,
                    max_level: 1,
                    values: &[AbilityValue::plain("value", &[Dec::of($val)])],
                    ..AbilityData::DEFAULT
                };
                &DATA
            }};
        }

        assert_eq!(
            stat_talent_of_data(sample!("special_bonus_mp_250", "250")),
            Some(StatTalent::Mana(250))
        );
        assert_eq!(
            stat_talent_of_data(sample!("special_bonus_hp_regen_6", "6")),
            Some(StatTalent::HpRegen(60))
        );
        assert_eq!(
            stat_talent_of_data(sample!("special_bonus_mp_regen_2", "1.5")),
            Some(StatTalent::MpRegen(15))
        );
        assert_eq!(
            stat_talent_of_data(sample!("special_bonus_all_stats_8", "8")),
            Some(StatTalent::AllStats(8))
        );
        assert_eq!(
            stat_talent_of_data(sample!("special_bonus_attack_range_100", "100")),
            Some(StatTalent::AttackRange(100))
        );
        assert_eq!(
            stat_talent_of_data(sample!("special_bonus_cast_range_125", "125")),
            Some(StatTalent::CastRange(125))
        );
        assert_eq!(
            stat_talent_of_data(sample!("special_bonus_evasion_15", "15")),
            Some(StatTalent::Evasion(15))
        );
        assert_eq!(
            stat_talent_of_data(sample!("special_bonus_lifesteal_12", "12")),
            Some(StatTalent::Lifesteal(12))
        );
        assert_eq!(
            stat_talent_of_data(sample!("special_bonus_spell_amplify_8", "8")),
            Some(StatTalent::SpellAmp(8))
        );
        assert_eq!(
            stat_talent_of_data(sample!("special_bonus_cooldown_reduction_10", "10")),
            Some(StatTalent::CooldownReduction(10))
        );
        assert_eq!(
            stat_talent_of_data(sample!("special_bonus_status_resistance_15", "15")),
            Some(StatTalent::StatusResistance(15))
        );
        assert_eq!(
            stat_talent_of_data(sample!("special_bonus_slow_resistance_20", "20")),
            Some(StatTalent::SlowResistance(20))
        );
        assert_eq!(
            stat_talent_of_data(sample!("special_bonus_night_vision_400", "400")),
            Some(StatTalent::NightVision(400))
        );

        let cm_keys = hero_talent_keys(HeroId::CRYSTAL_MAIDEN).expect("CM talent keys");
        assert_eq!(cm_keys[0], "special_bonus_intelligence_12");
        let learned = Talents::default()
            .with(TalentSlot::of::<0>())
            .expect("valid talent slot")
            .with(TalentSlot::of::<6>())
            .expect("valid talent slot");
        assert!(has_talent_key_of(
            HeroId::CRYSTAL_MAIDEN,
            learned,
            "special_bonus_intelligence_12"
        ));
        assert!(has_talent_key_of(
            HeroId::CRYSTAL_MAIDEN,
            learned,
            "special_bonus_unique_crystal_maiden_2"
        ));
        assert!(!has_talent_key_of(
            HeroId::CRYSTAL_MAIDEN,
            learned,
            "special_bonus_hp_200"
        ));
    }
}
