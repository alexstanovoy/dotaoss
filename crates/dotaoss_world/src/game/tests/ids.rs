//! Every effect the server hands out is shown under its registered id.

use dotaoss_core::{ModifierKind, NEUTRAL_ABILITIES, effect_def, spell_effect};
use dotaoss_proto::{EffectId, Fixed, IdSpace, Period, RegisteredId, registered};

/// One modifier of every kind. A kind added to the enum fails to compile in
/// the match below until it is listed here as well.
fn every_modifier() -> Vec<ModifierKind> {
    let mut every = vec![
        ModifierKind::state(
            EffectId::DISRUPTOR_REPULSION_TOUCH_LOCKOUT,
            dotaoss_core::ModFlags::NONE,
        )
        .kind,
        ModifierKind::VilePhialCounter {
            stacks: 1,
            max_potency_bp: 11_000,
        },
        ModifierKind::FatalBonds {
            group_id: 1,
            share_pct: 10,
        },
        ModifierKind::Malefice {
            since: 1,
            period: Period::of_ticks::<60>(),
            damage: 50,
            stun_ticks: 15,
            eidolon_spawns: 1,
        },
        ModifierKind::Control {
            control: dotaoss_core::Control::Silence,
            effect: EffectId::FEL_BEAST_HAUNT,
        },
        ModifierKind::Marker {
            effect: EffectId::BLACK_DRAGON_FIREBALL_BURN,
        },
        ModifierKind::Marker {
            effect: EffectId::STACKED_NEUTRAL,
        },
        ModifierKind::Marker {
            effect: EffectId::KEZ_SWITCH_AGHS,
        },
        ModifierKind::SpellImmunity,
        ModifierKind::Journey {
            ability: dotaoss_core::NeutralAbility::StrengthOfTheImmortal,
            stops: 0,
            throws: 0,
        },
        ModifierKind::DelayedSpell {
            ability: dotaoss_core::NeutralAbility::RevengeRoar,
            level: 1,
        },
        ModifierKind::AuraEmitter {
            ability: dotaoss_core::NeutralAbility::RevengeRoar,
            level: 1,
        },
        ModifierKind::Control {
            control: dotaoss_core::Control::Disarm,
            effect: EffectId(90),
        },
        ModifierKind::Control {
            control: dotaoss_core::Control::Silence,
            effect: EffectId(92),
        },
        ModifierKind::Control {
            control: dotaoss_core::Control::Stun,
            effect: EffectId(87),
        },
        ModifierKind::Control {
            control: dotaoss_core::Control::Mute,
            effect: EffectId::MUTED,
        },
        ModifierKind::BonusArmor {
            armor: Fixed::ONE,
            effect: EffectId(82),
        },
        ModifierKind::Recovery {
            health_pct: 20,
            mana_pct: 20,
        },
        ModifierKind::Mending {
            effect: EffectId::MENDING,
            per_tick: Fixed::ZERO,
            breaks: false,
        },
        ModifierKind::Mending {
            effect: EffectId::POLLIWOG_CHARM_BUFF,
            per_tick: Fixed::ZERO,
            breaks: false,
        },
        ModifierKind::Clarity {
            effect: EffectId::CLARITY,
            per_tick: Fixed::ZERO,
            breaks: false,
        },
        ModifierKind::Clarity {
            effect: EffectId::MANA_DRAUGHT,
            per_tick: Fixed::ZERO,
            breaks: false,
        },
        ModifierKind::Fountain {
            hp_pct: 0,
            mana_pct: 0,
        },
        ModifierKind::Stunned,
        ModifierKind::Shielded,
        ModifierKind::Phased,
        ModifierKind::Flying,
        ModifierKind::FountainInvulnerable,
        ModifierKind::Haste { pct: 0 },
        ModifierKind::ArmorBroken {
            armor: Fixed::ZERO,
            magic_pct: 0,
        },
        ModifierKind::Guarded {
            armor: 0,
            hp_per_second: 0,
        },
        ModifierKind::Inspired {
            hp_per_second: 0,
            magic_resist_pct: 0,
        },
        ModifierKind::Shadowraze {
            stacks: 1,
            slow_pct: 0,
        },
        ModifierKind::Rot { level: 0, since: 0 },
        ModifierKind::Rotting {
            level: 0,
            slow_pct: 14,
            regen_cut_pct: 0,
            since: 0,
        },
        ModifierKind::Feared,
        ModifierKind::BloodGrenade { since: 0 },
        ModifierKind::Rooted,
        ModifierKind::Disarmed,
        ModifierKind::Broken,
        ModifierKind::SilverEdgeBreak,
        ModifierKind::Dismembered {
            level: 0,
            bites: 6,
            channel_ms: 2750,
            pulling: false,
        },
        ModifierKind::Swallowed { lock_ticks: 0 },
        ModifierKind::MeatShield { amount: 8 },
        ModifierKind::BackdoorProtection,
        ModifierKind::Fortified,
        ModifierKind::TimedLife,
        ModifierKind::Illusion,
        ModifierKind::NeutralUpgrade { count: 1 },
        ModifierKind::FleshHeap { count: 1 },
        ModifierKind::Souls { count: 1 },
        ModifierKind::Feasting { level: 0, souls: 0 },
        ModifierKind::FeastLinger { souls: 1 },
        ModifierKind::FountainPassive,
        ModifierKind::FountainDamage { stacks: 1 },
        ModifierKind::VisionGrant {
            side: dotaoss_proto::Team::Radiant,
            day: 0,
            night: 0,
        },
        ModifierKind::LampOff,
        ModifierKind::CaptureGuard,
        ModifierKind::ShrineReady,
        ModifierKind::RuneHaste,
        ModifierKind::RuneAmplifyDamage,
        ModifierKind::RuneArcane,
        ModifierKind::RuneRegeneration { damped: 0 },
        ModifierKind::RuneInvisibility,
        ModifierKind::RuneDisguise,
        ModifierKind::RuneShield { left: 1 },
        ModifierKind::BottleRegeneration {
            hp_per_tick: 1,
            mana_per_tick: 1,
        },
        ModifierKind::Ethereal {
            effect: EffectId::GHOST_FORM,
            pct: 30,
        },
        ModifierKind::TwinGateActive,
        ModifierKind::HookFollowthrough,
        ModifierKind::WrathOfGod,
        ModifierKind::StormboltHide,
        ModifierKind::Hexed {
            breaks: false,
            movespeed: 120,
            effect: dotaoss_proto::EffectId::LION_VOODOO,
        },
        ModifierKind::EarthSpikeStun {
            damage: 80,
            land_at: 15,
        },
        ModifierKind::SpikeStun {
            effect: dotaoss_proto::EffectId(1051),
            damage: 120,
            land_at: 15,
        },
        ModifierKind::ManaDrain {
            move_pct: 20,
            ally: false,
        },
        ModifierKind::ManaDrainImmunity {
            magic_resist_pct: 60,
        },
        ModifierKind::FingerOfDeathDelay {
            damage: 570,
            splash_radius: 0,
            grace_ticks: 90,
        },
        ModifierKind::FingerOfDeathGrace,
        ModifierKind::FingerPunch {
            level: 0,
            cleave_pct: 25,
        },
        ModifierKind::ShadowStrike {
            slow_pct: 25,
            tick_damage: 25,
            period: Period::of_ticks::<90>(),
            since: 1,
            scepter_scream: false,
        },
        ModifierKind::SonicWaveDamage {
            total_damage: 325,
            tick_rate_ticks: 3,
            total_beats: 13,
            beats_done: 0,
            since: 1,
        },
        ModifierKind::SonicWaveKnockback {
            dir_x_milli: 1000,
            dir_y_milli: 0,
            distance: 350,
            total_ticks: 42,
            step_done: 0,
        },
        ModifierKind::Succubus,
        ModifierKind::Taunted {
            effect: dotaoss_proto::EffectId::BERSERKERS_CALL,
        },
        ModifierKind::BattleHunger {
            tick_damage: 6,
            slow_pct: 16,
            since: 1,
            facing_away: false,
            stacks_independently: false,
        },
        ModifierKind::CounterHelix {
            count: 1,
            hits_taken: 0,
            ready_tick: 0,
        },
        ModifierKind::CounterHelixDamageReduction { stacks: 1 },
        ModifierKind::OneManArmy { linger_ticks: 90 },
        ModifierKind::VoodooRestorationAura { level: 0, since: 1 },
        ModifierKind::VoodooRestorationHeal {
            heal_per_sec: 20,
            bonus_pct: 0,
            since: 1,
        },
        ModifierKind::Maledict {
            dps: 18,
            burst_pct: 16,
            start_hp: 600,
            burst_interval: 120,
            bursts_done: 0,
            total_bursts: 3,
            since: 1,
            spread_pct: 0,
            spread_radius: 0,
        },
        ModifierKind::VoodooSwitcheroo,
        ModifierKind::GrisGrisCounter { gold: 5, since: 1 },
        ModifierKind::LaidMagicResist {
            item: dotaoss_proto::ItemId::DEVASTATOR,
            potency: dotaoss_core::ItemPotency::FULL,
        },
        ModifierKind::PurgeSlow { rate: 5 },
        ModifierKind::SuppressBuff {
            speed_pct: 100,
            rate: 5,
        },
        ModifierKind::SwiftBlink {
            move_pct: 40,
            bonus_agi: 35,
        },
        ModifierKind::OverwhelmingBlink {
            move_slow: 50,
            attack_slow: 50,
            total_dot: 100,
            ticks_total: 180,
            ticks_done: 0,
        },
        ModifierKind::Track {
            damage_amp_pct: 10,
            full_vision: true,
        },
        ModifierKind::HurricanePikeRange {
            target: dotaoss_proto::EntityId::new(0, 1),
            attacks_left: 4,
            bonus_as: 100,
        },
        ModifierKind::SpellBlock,
        ModifierKind::EchoShell,
        ModifierKind::DustRevealed { slow_pct: 20 },
        ModifierKind::PackHunterMark {
            owner: dotaoss_proto::EntityId::new(1, 1),
            side: dotaoss_proto::Team::Radiant,
        },
        ModifierKind::SmokeOfDeceit {
            move_pct: 15,
            break_radius: 1025,
        },
        ModifierKind::CaduceusHaste { move_pct: 25 },
        ModifierKind::EchoSabreSlow {
            effect: EffectId::ECHO_SABRE_SLOW,
            slow_pct: 100,
            attack_slow: 100,
        },
        ModifierKind::EchoSabreSlow {
            effect: EffectId::HARPOON_SLOW,
            slow_pct: 100,
            attack_slow: 100,
        },
        ModifierKind::HealAmpBuff {
            effect: EffectId::HOLY_LOCKET_BUFF,
            amp_pct: 15,
        },
        ModifierKind::BloodslingerDebuff { dps: 15, since: 1 },
        ModifierKind::ConsecratedBarrier {
            left: 120,
            stacks: 1,
        },
        ModifierKind::ConsecratedSpeed { move_pct: 15 },
        ModifierKind::MantaPhase,
        ModifierKind::UnholyStrength {
            item: dotaoss_proto::ItemId::ARMLET,
            ramp_ticks: 0,
            since: 1,
        },
        ModifierKind::UnholyStrength {
            item: dotaoss_proto::ItemId::BERSERKERS_SABATONS,
            ramp_ticks: 0,
            since: 1,
        },
        ModifierKind::ComboBreaker,
        ModifierKind::Dominated { overlord: false },
        ModifierKind::MeteorBurn {
            effect: EffectId::METEOR_HAMMER_BURN,
            dps: 60,
            slow_pct: 20,
            building_pct: 25,
            since: 1,
        },
        ModifierKind::MeteorBurn {
            effect: EffectId::FALLEN_SKY_BURN,
            dps: 60,
            slow_pct: 20,
            building_pct: 25,
            since: 1,
        },
        ModifierKind::StarforgeFrostfireBurn {
            dps: 60,
            slow_pct: 15,
            since: 1,
        },
        ModifierKind::StaticCharge { next_proc_tick: 0 },
        ModifierKind::EnchantTotem {
            damage_pct: 100,
            cleave_pct: 0,
        },
        ModifierKind::GhostShroud {
            heal_bonus_pct: 45,
            magic_resist_cut_pct: 20,
            slow_pct: 16,
            slow_radius: 700,
        },
        ModifierKind::HeartstopperAura {
            decay_milli_pct: 800,
            scepter_bonus_dps_milli: 0,
            heal_reduction_pct: 0,
            since: 1,
        },
        ModifierKind::ReapersScythe {
            level: 0,
            damage_per_hp_milli: 700,
        },
        ModifierKind::SadistStack {
            regen_milli: 3500,
            stacks: 1,
        },
        ModifierKind::DeathSeekerHide,
        ModifierKind::KrakenShell {
            accumulated: 0,
            reset_at: 0,
        },
        ModifierKind::RavageStun {
            damage: 275,
            land_at: 12,
        },
        ModifierKind::DeadInTheWater {
            max_speed: 100,
            chain_length: 350,
            dragging: false,
        },
        ModifierKind::leviathans_catch(1),
        ModifierKind::ViperPoisonAttack {
            stacks: 1,
            dps_milli: 4000,
            slow_milli: 3000,
            magic_resist_pct: 4,
            armor_shred: 0,
            building_dmg_pct: 0,
            since: 1,
        },
        ModifierKind::ViperNethertoxin {
            min_dps: 15,
            max_dps: 35,
            attack_slow: 30,
            since: 1,
        },
        ModifierKind::CorrosiveSkinSlow {
            dps: 10,
            attack_slow: 9,
            since: 1,
        },
        ModifierKind::ViperStrike {
            dps: 70,
            move_slow_pct: 60,
            attack_slow: 100,
            since: 1,
        },
        ModifierKind::ViperNoseDive,
        ModifierKind::SpiritSiphon { attack_slow: 0 },
        ModifierKind::Exorcism { unslowable: false },
        ModifierKind::Witchcraft,
        ModifierKind::SmokeScreen {
            miss_pct: 55,
            armor_reduction: 0,
            block_targeting: false,
        },
        ModifierKind::TricksOfTheTradePhase,
        ModifierKind::CloakAndDagger {
            faded: false,
            fade_left: 60,
            bonus_ms_pct: 0,
        },
        ModifierKind::RikiInnateBackstab,
        ModifierKind::DarkPact {
            delay_left: 45,
            pulses_left: 10,
            next_pulse: 0,
            pulse_damage: 30,
            self_damage: 9,
            radius: 325,
        },
        ModifierKind::Pounce {
            target_x: 0,
            target_y: 0,
            level: 0,
        },
        ModifierKind::PounceLeash {
            anchor_x: 0,
            anchor_y: 0,
            radius: 400,
        },
        ModifierKind::EssenceShiftBuff { agi: 3 },
        ModifierKind::EssenceShiftDebuff,
        ModifierKind::ShadowDance { bonus_as: 0 },
        ModifierKind::RocketBarrage {
            level: 0,
            since: 1,
            damage: 8,
        },
        ModifierKind::FlakCannon { attacks_left: 4 },
        ModifierKind::AstralStepMark {
            slow_pct: 40,
            damage: 130,
        },
        ModifierKind::Afterburner {
            half_ms: 2,
            stacks: 1,
        },
        ModifierKind::EyeOfTheStorm {
            level: 0,
            period: Period::of_ticks::<21>(),
            next_strike_tick: 21,
        },
        ModifierKind::UnstableCurrent,
        ModifierKind::Frostbite {
            tick_damage: 25,
            beats_done: 0,
            since: 1,
        },
        ModifierKind::FreezingField {
            level: 0,
            since: 1,
            explosions_done: 0,
            scepter: false,
            damage: 130,
        },
        ModifierKind::CrystalCloneStatue {
            radius: 425,
            frostbite_level: 0,
        },
        ModifierKind::state(EffectId::CONCUSSIVE_SHOT_SLOW, dotaoss_core::ModFlags::NONE).kind,
        ModifierKind::state(EffectId::ANCIENT_SEAL, dotaoss_core::ModFlags::SILENCED).kind,
        ModifierKind::Barrier {
            effect: EffectId::SHIELD_OF_THE_SCION_BARRIER,
            dispel: dotaoss_core::Dispel::Basic,
            kind: dotaoss_core::BarrierKind::Magical,
            remaining: 50,
        },
        ModifierKind::stacks_mod(
            EffectId::SHIELD_OF_THE_SCION_STACK,
            dotaoss_core::Dispel::No,
            1,
            255,
            dotaoss_core::StatDelta::ZERO,
        )
        .kind,
        ModifierKind::state(EffectId::LUNAR_ORBIT, dotaoss_core::ModFlags::NONE).kind,
        ModifierKind::state(EffectId::LUNAR_BLESSING, dotaoss_core::ModFlags::NONE).kind,
        ModifierKind::state(EffectId::ECLIPSE, dotaoss_core::ModFlags::NONE).kind,
        ModifierKind::BoneGuardSummon {
            can_respawn: true,
            respawn_ticks: 0,
            bonus_hero_dmg_pct: 24,
        },
        ModifierKind::WraithDelay {
            killer: None,
            attack_speed: 55,
            move_speed_pct: 20,
        },
        ModifierKind::BladeFury {
            tick_damage: 17,
            radius: 260,
            move_speed: 0,
            scepter_attack_pct: 0,
            since: 1,
        },
        ModifierKind::Omnislash {
            bonus_damage: 25,
            bonus_as: 40,
            radius: 425,
            next_slash_tick: 1,
        },
        ModifierKind::EarthshockHop {
            dir_x_milli: 1000,
            dir_y_milli: 0,
            distance: 250,
            total_ticks: 8,
            step_done: 0,
            level: 0,
        },
        ModifierKind::InfestHost {
            bonus_hp: 400,
            bonus_ms_pct: 15,
            disarmed: false,
            controller_speed: None,
        },
        ModifierKind::BoneChill {
            stacks: 2,
            str_loss_milli: 200,
            slow_pct: 0,
        },
        ModifierKind::ColdFeet {
            break_dist: 725,
            dps: 25,
            slow_pct: 4,
            stun_ticks: 54,
            leashed: false,
            since: 0,
        },
        ModifierKind::IceBlast {
            dps: 12,
            kill_pct: 12,
            since: 0,
        },
        ModifierKind::ThunderStrike {
            strikes_left: 3,
            strike_idx: 1,
            period: Period::of_ticks::<60>(),
            next_strike_in: 60,
            damage: 30,
            bonus_per_strike: 0,
            radius: 260,
            slow_pct: 100,
            slow_ticks: 9,
        },
    ];
    every.extend(
        [
            EffectId::SHACKLESHOT,
            EffectId::POWERSHOT_SLOW,
            EffectId::WINDRUN,
            EffectId::FOCUSFIRE,
            EffectId::TAILWIND,
            EffectId::RAGE,
            EffectId::OPEN_WOUNDS,
            EffectId::FEAST,
            EffectId::INFEST,
            EffectId::INFEST_DOT,
            EffectId::WRAITHFIRE_BLAST_DOT,
            EffectId::BONE_GUARD,
            EffectId::WRAITHFIRE_BLAST_SKELETON_BUFF,
            EffectId::MORTAL_STRIKE_CURSE,
            EffectId::REINCARNATE_SLOW,
            EffectId::HEALING_WARD_HEAL,
            EffectId::BLADEFORM,
            EffectId::BLADEFORM_LINGER,
            EffectId::SHADOW_SHAMAN_VOODOO,
            EffectId::SHADOW_SHAMAN_SHACKLES,
            EffectId::FOWL_PLAY_CHICKEN,
            EffectId::FOWL_PLAY_DAMAGE_REDUCTION,
            EffectId::FOWL_PLAY_INVULN,
            EffectId::SERPENT_WARD,
            EffectId::MARS_SPEAR_IMPALE,
            EffectId::MARS_SPEAR_STUN,
            EffectId::MARS_SPEAR_BURN,
            EffectId::MARS_GODS_REBUKE_SLOW,
            EffectId::MARS_BULWARK_ACTIVE,
            EffectId::MARS_DAUNTLESS,
            EffectId::MARS_ARENA_REGEN,
            EffectId::MARS_ARENA_KILL_BUFF,
            EffectId::OVERWHELMING_ODDS,
            EffectId::OVERWHELMING_ODDS_SHIELD,
            EffectId::OVERWHELMING_ODDS_SLOW,
            EffectId::PRESS_THE_ATTACK,
            EffectId::PRESS_THE_ATTACK_IMMUNITY,
            EffectId::MOMENT_OF_COURAGE,
            EffectId::MOMENT_OF_COURAGE_LIFESTEAL,
            EffectId::OUTFIGHT_THEM_BUFF,
            EffectId::DUEL,
            EffectId::DUEL_DAMAGE_BOOST,
            EffectId::EARTHSHOCK_SLOW,
            EffectId::OVERPOWER,
            EffectId::FURY_SWIPES,
            EffectId::URSA_ENRAGE,
            EffectId::CHARGE_OF_DARKNESS,
            EffectId::CHARGE_OF_DARKNESS_TARGET,
            EffectId::BULLDOZE,
            EffectId::BULLDOZE_BARRIER,
            EffectId::GREATER_BASH_KNOCKBACK,
            EffectId::GREATER_BASH_SPEED,
            EffectId::PLANAR_POCKET,
            EffectId::PLANAR_POCKET_AURA,
            EffectId::BULL_RUSH,
            EffectId::POISON_TOUCH,
            EffectId::POISON_TOUCH_HEX,
            EffectId::SHALLOW_GRAVE,
            EffectId::INNATE_WEAVE_ARMOR,
            EffectId::NOTHL_PROJECTION_SOUL,
            EffectId::NOTHL_PROJECTION_BODY,
            EffectId::BREATHE_FIRE_REDUCTION,
            EffectId::FIREBALL_BURN,
            EffectId::ELDER_DRAGON_FORM,
            EffectId::CORROSIVE_BREATH_DOT,
            EffectId::FROST_BREATH_SLOW,
            EffectId::DECAY_DEBUFF,
            EffectId::DECAY_BUFF,
            EffectId::TOMBSTONE_ZOMBIE_DEATHLUST,
            EffectId::TOMBSTONE_ZOMBIE_HASTE,
            EffectId::UNDYING_BITE,
            EffectId::FLESH_GOLEM,
            EffectId::FLESH_GOLEM_PLAGUE,
            EffectId::CEASELESS_DIRGE_BUFF,
            EffectId::VENOMANCER_VENOMOUS_GALE,
            EffectId::VENOMANCER_SNAKEBITE,
            EffectId::VENOMANCER_POISON_STING,
            EffectId::VENOMANCER_POISON_STING_WARD,
            EffectId::VENOMANCER_PLAGUE_WARD,
            EffectId::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY,
            EffectId::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS,
            EffectId::VENOMANCER_NOXIOUS_PLAGUE_SECONDARY,
            EffectId::BOUNTY_HUNTER_WIND_WALK,
            EffectId::BOUNTY_HUNTER_WIND_WALK_SLOW,
            EffectId::BOUNTY_HUNTER_TRACK,
            EffectId::MIST_COIL_EFFECT,
            EffectId::MIST_COIL_ALLY_BUFF,
            EffectId::APHOTIC_SHIELD,
            EffectId::CURSE_OF_AVERNUS_DEBUFF,
            EffectId::CURSE_OF_AVERNUS_BUFF,
            EffectId::WITHERING_MIST,
            EffectId::BORROWED_TIME,
            EffectId::FROST_ARROWS_SLOW,
            EffectId::FROST_ARROWS_HYPOTHERMIA,
            EffectId::FROST_ARROWS_HYPOTHERMIA_SLOW,
            EffectId::GUST_SILENCE,
            EffectId::GUST_SELF_BUFF,
            EffectId::MULTISHOT_CHANNEL,
            EffectId::GLACIER_HILLTOP,
            EffectId::PRECISION_AURA_BUFF,
            EffectId::MARKSMANSHIP_ACTIVE,
            EffectId::LINA_FIERY_SOUL,
            EffectId::LINA_FLAME_CLOAK,
            EffectId::LINA_SLOW_BURN,
            EffectId::LINA_LAGUNA_BLADE,
            EffectId::LINA_SUPER_CHARGED,
            EffectId::OMNIKNIGHT_MARTYR,
            EffectId::HAMMER_OF_PURITY_SLOW,
            EffectId::HAMMER_OF_PURITY_HEAL,
            EffectId::DEGEN_AURA_EFFECT,
            EffectId::GUARDIAN_ANGEL_SELF,
            EffectId::GUARDIAN_ANGEL,
            EffectId::PURIFICATION_RECAST,
            EffectId::WAVE_OF_TERROR,
            EffectId::WAVE_OF_TERROR_BUFF,
            EffectId::VENGEANCE_AURA,
            EffectId::RETRIBUTION_TRACKER,
            EffectId::NETHER_SWAP_SHIELD,
            EffectId::VENGEANCE_HYBRID,
            EffectId::DUAL_BREATH_SLOW,
            EffectId::DUAL_BREATH_BURN,
            EffectId::ICE_PATH_STUN,
            EffectId::LIQUID_FIRE_BURN,
            EffectId::LIQUID_ICE_DEBUFF,
            EffectId::MACROPYRE_BURN,
            EffectId::MACROPYRE_ICE_SLOW,
            EffectId::TUSK_BITTER_CHILL_SLOW,
            EffectId::TUSK_ICE_SHARDS_SLOW,
            EffectId::TUSK_SNOWBALL_MOVEMENT,
            EffectId::TUSK_TAG_TEAM,
            EffectId::TUSK_TAG_TEAM_SLOW,
            EffectId::TUSK_DRINKING_BUDDIES_BUFF,
            EffectId::TUSK_WALRUS_KICK_AIR,
            EffectId::TUSK_WALRUS_KICK_SLOW,
            EffectId::TUSK_WALRUS_PUNCH_AIR,
            EffectId::TUSK_WALRUS_PUNCH_SLOW,
            EffectId::SNAPFIRE_SCATTERBLAST_SLOW,
            EffectId::SNAPFIRE_LIL_SHREDDER_BUFF,
            EffectId::SNAPFIRE_LIL_SHREDDER_DEBUFF,
            EffectId::SNAPFIRE_GOBBLE_UP_UNIT,
            EffectId::SNAPFIRE_GOBBLE_UP_BELLY,
            EffectId::SNAPFIRE_MORTIMER_KISSES,
            EffectId::SNAPFIRE_MAGMA_BURN_SLOW,
            EffectId::STARBREAKER_CASTER,
            EffectId::STARBREAKER_SLOW,
            EffectId::STARBREAKER_SMASH_STUN,
            EffectId::CELESTIAL_HAMMER_BURN,
            EffectId::LUMINOSITY_BUFF,
            EffectId::BREAK_OF_DAWN,
            EffectId::SOLAR_GUARDIAN_AIR,
            EffectId::SOLAR_GUARDIAN_STUN,
            EffectId::ONSLAUGHT_WINDUP,
            EffectId::ONSLAUGHT_RUSH,
            EffectId::TRAMPLE,
            EffectId::UPROAR_STACKS,
            EffectId::UPROAR_ROAR,
            EffectId::UPROAR_SLOW,
            EffectId::UPROAR_BREAK,
            EffectId::PULVERIZE_SELF,
            EffectId::PULVERIZE_TARGET,
            EffectId::COLOSSAL,
            EffectId::MEDUSA_SPLIT_SHOT,
            EffectId::GORGON_GRASP_ROOT,
            EffectId::STONE_GAZE,
            EffectId::STONE_GAZE_FACING,
            EffectId::STONE_GAZE_STONE,
            EffectId::HOOF_STOMP_WINDUP,
            EffectId::DOUBLE_EDGE_BUFF,
            EffectId::DOUBLE_EDGE_SLOW,
            EffectId::CENTAUR_STAMPEDE,
            EffectId::CENTAUR_STAMPEDE_SLOW,
            EffectId::CENTAUR_WORK_HORSE,
            EffectId::CENTAUR_CART,
            EffectId::BLOODRAGE,
            EffectId::BLOODSEEKER_THIRST_SPEED,
            EffectId::BLOODSEEKER_THIRST_VISION,
            EffectId::BLOODSEEKER_RUPTURE,
            EffectId::SLARDAR_SPRINT,
            EffectId::SLITHEREEN_CRUSH_SLOW,
            EffectId::SLARDAR_BASH_COUNTER,
            EffectId::SLARDAR_SEABORN_SENTINEL_RIVER,
            EffectId::SLARDAR_AMPLIFY_DAMAGE,
            EffectId::LESHRAC_DIABOLIC_EDICT,
            EffectId::LESHRAC_LIGHTNING_STORM_SLOW,
            EffectId::LESHRAC_NIHILISM,
            EffectId::LESHRAC_NIHILISM_DEBUFF,
            EffectId::LESHRAC_PULSE_NOVA,
            EffectId::BRISTLEBACK_VISCOUS_NASAL_GOO,
            EffectId::BRISTLEBACK_QUILL_SPRAY,
            EffectId::BRISTLEBACK_ACTIVE,
            EffectId::BRISTLEBACK_WARPATH,
            EffectId::DEAD_SHOT_SLOW,
            EffectId::DEAD_SHOT_FEAR,
            EffectId::THE_CALLING_SLOW,
            EffectId::THE_CALLING_SILENCE,
            EffectId::SPECTRAL_SLUG_ETHEREAL,
            EffectId::PIERCE_THE_VEIL,
            EffectId::SUPERNATURAL_STACKS,
            EffectId::ACID_SPRAY,
            EffectId::UNSTABLE_CONCOCTION_BREW,
            EffectId::CORROSIVE_WEAPONRY,
            EffectId::BERSERK_POTION,
            EffectId::GOBLINS_GREED,
            EffectId::CHEMICAL_RAGE,
            EffectId::ALCHEMIST_SCEPTER_SYNTH,
            EffectId::MAGNATAUR_SHOCKWAVE,
            EffectId::MAGNATAUR_SHOCKWAVE_PULL,
            EffectId::MAGNATAUR_EMPOWER,
            EffectId::MAGNATAUR_SKEWER_IMPACT,
            EffectId::MAGNATAUR_SKEWER_SLOW,
            EffectId::MAGNATAUR_HORN_TOSS,
            EffectId::MAGNATAUR_HORN_TOSS_SLOW,
            EffectId::MAGNATAUR_RP_STUN,
            EffectId::MAGNATAUR_RP_STATS,
            EffectId::NYX_IMPALE,
            EffectId::NYX_SPIKED_CARAPACE,
            EffectId::NYX_BURROW,
            EffectId::NYX_VENDETTA,
            EffectId::NYX_VENDETTA_FAST,
            EffectId::NYX_VENDETTA_BREAK,
            EffectId::NYX_SCARAB_METABOLISM,
            EffectId::COLD_FEET_FREEZE,
            EffectId::ICE_VORTEX,
            EffectId::CHILLING_TOUCH_SLOW,
            EffectId::THUNDER_STRIKE_SLOW,
            EffectId::STATIC_STORM,
            EffectId::TINY_AVALANCHE_STUN,
            EffectId::TINY_TOSS,
            EffectId::TINY_TREE_GRAB,
            EffectId::TINY_GROW_LAND_SLOW,
            EffectId::HOODWINK_ACORN_SHOT_SLOW,
            EffectId::HOODWINK_BUSHWHACK_TRAP,
            EffectId::HOODWINK_SCURRY_ACTIVE,
            EffectId::HOODWINK_DECOY_INVIS,
            EffectId::HOODWINK_DECOY_ILLUSION,
            EffectId::HOODWINK_BOOMERANG_MARK,
            EffectId::HOODWINK_SHARPSHOOTER_WINDUP,
            EffectId::HOODWINK_SHARPSHOOTER_DEBUFF,
            EffectId::HOODWINK_SHARPSHOOTER_RECOIL,
            EffectId::TORRENT_STUN,
            EffectId::TORRENT_SLOW,
            EffectId::TIDEBRINGER_SLOW,
            EffectId::TIDEBRINGER_ARMOR_PIERCE,
            EffectId::X_MARKS_THE_SPOT,
            EffectId::GHOSTSHIP_RUM_ABSORB,
            EffectId::GHOSTSHIP_RUM_DELAY,
            EffectId::TIDAL_WAVE_KNOCKBACK,
            EffectId::BURROWSTRIKE_STUN,
            EffectId::SAND_STORM,
            EffectId::SAND_STORM_SLOW,
            EffectId::SCORPION_STRIKE_SLOW,
            EffectId::CAUSTIC_FINALE_ORB,
            EffectId::EPICENTER,
            EffectId::EPICENTER_SLOW,
            EffectId::PUGNA_DECREPIFY,
            EffectId::PUGNA_NETHER_WARD,
            EffectId::PUGNA_NETHER_WARD_AURA,
            EffectId::PUGNA_LIFE_DRAIN_CASTER,
            EffectId::PUGNA_LIFE_DRAIN,
            EffectId::BRAMBLE_MAZE_ROOT,
            EffectId::SHADOW_REALM_BUFF,
            EffectId::CURSED_CROWN,
            EffectId::DARK_WILLOW_BEDLAM,
            EffectId::DARK_WILLOW_FEAR,
            EffectId::GALVANIZED,
            EffectId::ELECTRIC_VORTEX_PULL,
            EffectId::OVERLOAD,
            EffectId::OVERLOAD_DEBUFF,
            EffectId::ELECTRIC_RAVE,
            EffectId::BALL_LIGHTNING,
            EffectId::DEVOUR,
            EffectId::SCORCHED_EARTH,
            EffectId::INFERNAL_BLADE_BURN,
            EffectId::DOOM,
            EffectId::DOOM_AURA_SELF,
            EffectId::LVL_PAIN_DEBUFF,
            EffectId::MIRANA_LEAP,
            EffectId::MIRANA_LEAP_BUFF,
            EffectId::MOONLIGHT_SHADOW,
            EffectId::CELESTIAL_QUIVER,
            EffectId::BOULDER_SMASH_SLOW,
            EffectId::ROLLING_BOULDER_CASTER,
            EffectId::GEOMAGNETIC_GRIP_SILENCE,
            EffectId::STONE_CALLER_BUFF,
            EffectId::EARTH_SPIRIT_PETRIFIED,
            EffectId::EARTH_SPIRIT_PETRIFIED_ENEMY,
            EffectId::EARTH_SPIRIT_MAGNETIZE,
            EffectId::EARTH_SPIRIT_MAGNETIZE_SELF,
            EffectId::GRAVE_CHILL_BUFF,
            EffectId::GRAVE_CHILL_DEBUFF,
            EffectId::GRAVEKEEPERS_CLOAK,
            EffectId::GRAVEKEEPERS_CLOAK_AURA,
            EffectId::VISAGE_STONE_FORM,
            EffectId::SILENT_AS_THE_GRAVE,
            EffectId::SILENT_AS_THE_GRAVE_BONUS,
            EffectId::FAMILIAR_STONE_FORM,
            EffectId::VISAGE_ARMOR_REDUCTION,
            EffectId::TELEKINESIS,
            EffectId::TELEKINESIS_STUN,
            EffectId::FADE_BOLT_DEBUFF,
            EffectId::ARCANE_SUPREMACY,
            EffectId::CURIOSITY,
            EffectId::FLUX_DEBUFF,
            EffectId::MAGNETIC_FIELD_BUFF,
            EffectId::MAGNETIC_FIELD_EVASION,
            EffectId::SPARK_WRAITH_SLOW,
            EffectId::TEMPEST_DOUBLE_PENALTY,
            EffectId::RUNIC_INFUSION_STACKS,
            EffectId::LONE_DRUID_ENTANGLED,
            EffectId::LONE_DRUID_ENTANGLE_BUFF,
            EffectId::LONE_DRUID_SAVAGE_ROAR_FEAR,
            EffectId::LONE_DRUID_SPIRIT_LINK_SPEED,
            EffectId::LONE_DRUID_TRUE_FORM,
            EffectId::SPIRIT_BEAR_RETURN,
            EffectId::LONE_DRUID_STORED_SPIRIT,
            EffectId::SPIRIT_BEAR_FETCH,
            EffectId::SPIRIT_BEAR_FETCH_SELF,
            EffectId::ENIGMA_MALEFICE,
            EffectId::ENIGMA_EIDOLON,
            EffectId::ENIGMA_MIDNIGHT_PULSE,
            EffectId::ENIGMA_EVENT_HORIZON,
            EffectId::ENIGMA_BLACK_HOLE,
            EffectId::WHIRLING_DEATH_DEBUFF,
            EffectId::TIMBER_CHAIN,
            EffectId::REACTIVE_ARMOR_STACK,
            EffectId::REACTIVE_ARMOR_BOMB,
            EffectId::FLAMETHROWER,
            EffectId::FLAMETHROWER_DAMAGE,
            EffectId::CHAKRAM_DISARM,
            EffectId::CHAKRAM_DEBUFF,
            EffectId::ARCANE_CURSE,
            EffectId::GLAIVES_INT_BUFF,
            EffectId::GLAIVES_INT_DEBUFF,
            EffectId::LAST_WORD,
            EffectId::LAST_WORD_SILENCE,
            EffectId::BRAIN_DRAIN_GAIN,
            EffectId::BRAIN_DRAIN_LOSS,
            EffectId::GLOBAL_SILENCE,
            EffectId::ASTRAL_IMPRISONMENT_PRISON,
            EffectId::ASTRAL_MANA_STEAL_DEBUFF,
            EffectId::ASTRAL_MANA_STEAL_BUFF,
            EffectId::OBJURGATION_BARRIER,
            EffectId::OBJURGATION_CD,
            EffectId::ARCTIC_BURN_FLIGHT,
            EffectId::ARCTIC_BURN_SLOW,
            EffectId::SPLINTER_BLAST_SLOW,
            EffectId::COLD_EMBRACE,
            EffectId::COLD_EMBRACE_DAMAGE_BUFF,
            EffectId::WINTERS_CURSE_AURA,
            EffectId::WINTERS_CURSE_TAUNT,
            EffectId::ELDWURMS_EDDA,
            EffectId::WEAVER_SWARM_DEBUFF,
            EffectId::WEAVER_SHUKUCHI,
            EffectId::SHUKUCHI_GEMINATE_MARK,
            EffectId::THREADS_OF_FATE_ESTABLISHED,
            EffectId::SHUKUCHI_SLOW,
            EffectId::SHADOW_DEMON_DISRUPTION,
            EffectId::SHADOW_DEMON_DISSEMINATE,
            EffectId::SHADOW_DEMON_SHADOW_POISON,
            EffectId::SHADOW_DEMON_DEMONIC_CLEANSE,
            EffectId::SHADOW_DEMON_PURGE_SLOW,
            EffectId::SHADOW_DEMON_MENACE,
            EffectId::TIME_WALK,
            EffectId::TIME_WALK_REVERSE_READY,
            EffectId::TIME_DILATION_SLOW,
            EffectId::TIME_DILATION_SELFBUFF,
            EffectId::TIME_LOCK_FREEZE,
            EffectId::CHRONOSPHERE_FREEZE,
            EffectId::CHRONOSPHERE_SELFBUFF,
            EffectId::TELEPORTATION_SHIELD,
            EffectId::CURSE_OF_THE_FOREST,
            EffectId::WRATH_OF_NATURE_ENTANGLE,
            EffectId::WRATH_OF_NATURE_BUFF,
            EffectId::SPIRIT_OF_THE_FOREST,
            EffectId::CLINKZ_STRAFE,
            EffectId::CLINKZ_DEATH_PACT,
            EffectId::CLINKZ_WIND_WALK,
            EffectId::CLINKZ_INFERNAL_SHRED,
            EffectId::CLINKZ_BURNING_BARRAGE,
            EffectId::CLINKZ_BURNING_ARMY,
            EffectId::BATTERY_ASSAULT,
            EffectId::POWER_COG,
            EffectId::POWER_COG_PUSH,
            EffectId::ROCKET_FLARE_SLOW,
            EffectId::OVERCLOCKING,
            EffectId::OVERCLOCKING_DEBUFF,
            EffectId::JETPACK,
            EffectId::HOOKSHOT,
            EffectId::ARMOR_POWER_CHAINMAIL,
            EffectId::BANE_ENFEEBLE,
            EffectId::BANE_NIGHTMARE_INVULN,
            EffectId::BANE_NIGHTMARE,
            EffectId::BANE_FIENDS_GRIP,
            EffectId::BANE_ICHOR_DEBUFF,
            EffectId::SPECTRAL_DAGGER_TRACK,
            EffectId::SPECTRAL_DAGGER_PATH,
            EffectId::SPECTRAL_DAGGER_HASTE,
            EffectId::SPECTRAL_DAGGER_PATH_PHASED,
            EffectId::SHADOW_STEP_ILLUSION,
            EffectId::HAUNT,
            EffectId::REALITY,
            EffectId::DISPERSION_BOOST,
            EffectId::HAUNT_FEAR,
            EffectId::REFRACTION_ABSORB,
            EffectId::REFRACTION_DAMAGE,
            EffectId::MELD,
            EffectId::MELD_ARMOR,
            EffectId::PSIONIC_TRAP_UNIT,
            EffectId::PSIONIC_TRAP_SLOW,
            EffectId::INNER_PEACE,
            EffectId::PHASE_SHIFT,
            EffectId::DREAM_COIL,
            EffectId::DREAM_COIL_BREAK_STUN,
            EffectId::STICKY_NAPALM,
            EffectId::SMOLDERING_RESIN,
            EffectId::FLAMEBREAK_BURN,
            EffectId::FIREFLY,
            EffectId::FLAMING_LASSO,
            EffectId::FLAMING_LASSO_SELF,
            EffectId::NATURES_GUISE,
            EffectId::NATURES_GUISE_CD,
            EffectId::NATURES_GRASP,
            EffectId::LEECH_SEED,
            EffectId::LIVING_ARMOR,
            EffectId::OVERGROWTH,
            EffectId::SUPER_BLOOM,
            EffectId::ENCHANT_DOMINATE,
            EffectId::ENCHANT_SLOW,
            EffectId::NATURES_ATTENDANTS,
            EffectId::BUNNY_HOP,
            EffectId::LITTLE_FRIENDS,
            EffectId::LITTLE_FRIENDS_ROOT,
            EffectId::UNTOUCHABLE_SLOW,
            EffectId::RABBLEROUSER,
            EffectId::FIRESTORM_BURN,
            EffectId::PIT_OF_MALICE_ROOT,
            EffectId::PIT_OF_MALICE_SLOW,
            EffectId::ATROPHY_AURA_DEBUFF,
            EffectId::ATROPHY_AURA_DAMAGE,
            EffectId::RAID_BOSS_BUFF,
            EffectId::RAID_BOSS_BARRIER,
            EffectId::SEARING_CHAINS,
            EffectId::SLEIGHT_OF_FIST_CASTER,
            EffectId::FLAME_GUARD,
            EffectId::FIRE_REMNANT_DASH,
            EffectId::IMMOLATION_DEBUFF,
            EffectId::AETHER_REMNANT_PULL,
            EffectId::DISSIMILATE_PHASE,
            EffectId::DISSIMILATE_ROOT,
            EffectId::RESONANT_PULSE_BARRIER,
            EffectId::ICARUS_DIVE,
            EffectId::ICARUS_DIVE_BURN,
            EffectId::FIRE_SPIRIT_COUNT,
            EffectId::FIRE_SPIRIT_BURN,
            EffectId::SUN_RAY,
            EffectId::DYING_LIGHT_DEBUFF,
            EffectId::SUPERNOVA_HIDING,
            EffectId::PHOENIX_SUN,
            EffectId::PHOENIX_SUN_DEBUFF,
            EffectId::SWASHBUCKLE_SLOW,
            EffectId::SHIELD_CRASH_JUMP,
            EffectId::SHIELD_CRASH_BUFF,
            EffectId::LUCKY_SHOT,
            EffectId::GYROSHELL,
            EffectId::GYROSHELL_STUNNED,
            EffectId::ROLLUP,
            EffectId::FORTUNE_FAVORS_THE_BOLD,
            EffectId::MARCI_DISPOSE_MOTION,
            EffectId::MARCI_DISPOSE_SLOW,
            EffectId::MARCI_REBOUND_SPEED,
            EffectId::MARCI_BODYGUARDED,
            EffectId::MARCI_BODYGUARD_BARRIER,
            EffectId::MARCI_UNLEASH,
            EffectId::MARCI_UNLEASH_FLURRY,
            EffectId::MARCI_UNLEASH_FLURRY_CD,
            EffectId::MARCI_UNLEASH_PULSE_DEBUFF,
            EffectId::MARCI_UNLEASH_PULSE_SILENCE,
            EffectId::STROKE_OF_FATE_SLOW,
            EffectId::PHANTOMS_EMBRACE_DEBUFF,
            EffectId::INK_SWELL_BUFF,
            EffectId::DARK_PORTRAIT_BUFF,
            EffectId::SOULBIND,
            EffectId::INK_TRAIL_DEBUFF,
            EffectId::RINGMASTER_WHIP_FEAR,
            EffectId::RINGMASTER_WHIP_CHANNEL,
            EffectId::RINGMASTER_ESCAPE_ACT,
            EffectId::RINGMASTER_IMPALEMENT_BLEED,
            EffectId::RINGMASTER_IMPALEMENT_SLOW,
            EffectId::RINGMASTER_SPOTLIGHT_DEBUFF,
            EffectId::RINGMASTER_WHEEL_MESMERIZE,
            EffectId::RINGMASTER_WHEEL_SLOW,
            EffectId::RINGMASTER_STRONGMAN_TONIC,
            EffectId::RINGMASTER_WHOOPEE_CUSHION_SLOW,
            EffectId::RINGMASTER_UNICYCLE,
            EffectId::RINGMASTER_SOUVENIR_CHARGES,
            EffectId::LARGO_CATCHY_LICK_BUFF,
            EffectId::LARGO_FROGSTOMP_SLOW,
            EffectId::LARGO_CROAK_OF_GENIUS_BUFF,
            EffectId::LARGO_CROAK_OF_GENIUS_DEBUFF,
            EffectId::LARGO_AMPHIBIAN_RHAPSODY,
            EffectId::LARGO_GROOVIN,
            EffectId::LARGO_GROOVIN_ALLY_ARMOR,
            EffectId::LARGO_FIGHT_SONG_BUFF,
            EffectId::LARGO_DOUBLE_TIME_BUFF,
            EffectId::LARGO_DOUBLE_TIME_SLOWRES,
            EffectId::BEX_MADNESS_INTRINSIC,
            EffectId::BEX_MADNESS_TRACKER,
            EffectId::BEX_MADNESS_DEBUFF,
            EffectId::BEX_COSMIC_HORRORS_ROOTED,
            EffectId::BEX_COSMIC_HORROR_BEHAVIOR,
            EffectId::BEX_ELDRITCH_GRASP,
            EffectId::BEX_ELDRITCH_GRASP_LATCH,
            EffectId::BEX_ELDRITCH_GRASP_PULL,
            EffectId::BEX_SHRIEK,
            EffectId::BEX_SHRIEK_RADIAL,
            EffectId::BEX_HOWLING_MASS_TRANSFORM,
            EffectId::BEX_HOWLING_MASS,
            EffectId::BEX_HOWLING_MASS_HORROR_RETALIATE_TRACKER,
            EffectId::BEX_ENGORGE,
            EffectId::BEX_ENGORGE_VICTIM,
            EffectId::BEX_HOWLING_MASS_EJECTION_KNOCKBACK,
            EffectId::BEX_TENDRIL_BEHAVIOR,
            EffectId::BEX_TENDRIL_SLOW,
        ]
        .into_iter()
        .map(|effect| ModifierKind::state(effect, dotaoss_core::ModFlags::NONE).kind),
    );
    every.extend(
        [
            EffectId::WARCRY,
            EffectId::GODS_STRENGTH,
            EffectId::LION_TO_HELL_AND_BACK_BUFF,
            EffectId::LION_TO_HELL_AND_BACK_RESPAWN_BUFF,
            EffectId::BERSERKERS_CALL_ARMOR,
            EffectId::BATTLE_HUNGER_SELF_MOVESPEED,
            EffectId::CULLING_BLADE_BOOST,
            EffectId::SHRAPNEL_SLOW,
            EffectId::HEADSHOT_SLOW,
            EffectId::TAKE_AIM_BONUS,
            EffectId::ASSASSINATE_TARGET,
            EffectId::CONCUSSIVE_GRENADE_SLOW,
            EffectId::FISSURE_SHARD_PATHING,
            EffectId::SLUGGER,
            EffectId::NECROPHOS_GHOST_SHROUD_AURA,
            EffectId::TIDEHUNTER_GUSH,
            EffectId::TIDEHUNTER_KRAKEN_SHELL_BOOST,
            EffectId::TIDEHUNTER_ANCHOR_SMASH,
            EffectId::CRYPT_SWARM_SLOW,
            EffectId::SPIRIT_SIPHON,
            EffectId::RIKI_BLINKSTRIKE_SLOW,
            EffectId::RIKI_TRICKS_OF_THE_TRADE_ALLY,
            EffectId::SALTWATER_SHIV_DEBUFF,
            EffectId::SALTWATER_SHIV_BUFF,
            EffectId::SHADOW_DANCE_PASSIVE_REGEN,
            EffectId::HOMING_MISSILE,
            EffectId::CALL_DOWN_SLOW,
            EffectId::PLASMA_FIELD_SLOW,
            EffectId::STATIC_LINK_BUFF,
            EffectId::STATIC_LINK_DEBUFF,
            EffectId::STORM_SURGE_SLOW,
            EffectId::CRYSTAL_NOVA,
            EffectId::BRILLIANCE_AURA_EFFECT,
            EffectId::FREEZING_FIELD_SLOW,
        ]
        .into_iter()
        .map(|effect| ModifierKind::StatBuff {
            effect,
            slows: false,
            undispellable: false,
        }),
    );
    every.extend(
        [EffectId::WARCRY_BARRIER, EffectId::CRYSTAL_NOVA_BARRIER]
            .into_iter()
            .map(|effect| ModifierKind::Barrier {
                effect,
                dispel: dotaoss_core::Dispel::Basic,
                kind: dotaoss_core::BarrierKind::Physical,
                remaining: 50,
            }),
    );
    every.extend(
        [
            EffectId::ZEUS_HEAVENLY_JUMP,
            EffectId::ZEUS_STATIC_FIELD_SLOW,
            EffectId::ZEUS_LIGHTNING_HANDS,
            EffectId::LICH_FROSTNOVA_SLOW,
            EffectId::LICH_FROST_SHIELD_SLOW,
            EffectId::LICH_SINISTER_GAZE,
            EffectId::LICH_CHAINFROST_SLOW,
            EffectId::LICH_ICE_SPIRE_DEBUFF,
        ]
        .into_iter()
        .map(|effect| ModifierKind::state(effect, dotaoss_core::ModFlags::NONE).kind),
    );
    every.extend(
        [
            EffectId::ZEUS_CLOUD,
            EffectId::LICH_FROST_SHIELD,
            EffectId::LICH_ICE_SPIRE,
        ]
        .into_iter()
        .map(|effect| {
            ModifierKind::periodic(
                effect,
                Period::SECOND,
                10,
                dotaoss_proto::DamageKind::Magical,
                false,
                true,
                1,
                dotaoss_core::PeriodicStats::ZERO,
                dotaoss_core::ModFlags::NONE,
            )
            .kind
        }),
    );
    every.extend(
        [
            EffectId::LION_FINGER_OF_DEATH_KILL_COUNTER,
            EffectId::CULLING_BLADE_PERMANENT,
            EffectId::NECROPHOS_REAPERS_SCYTHE_KILL_COUNTER,
            EffectId::ESSENCE_SHIFT_PERMANENT,
            EffectId::EYE_OF_THE_STORM_ARMOR,
        ]
        .into_iter()
        .map(|effect| ModifierKind::Counter { effect, count: 1 }),
    );
    every.extend(
        [
            (dotaoss_core::Control::Stun, EffectId::FISSURE_STUN),
            (dotaoss_core::Control::Stun, EffectId::AFTERSHOCK_STUN),
            (
                dotaoss_core::Control::Silence,
                EffectId::DEATH_PROPHET_SILENCE,
            ),
        ]
        .into_iter()
        .map(|(control, effect)| ModifierKind::Control { control, effect }),
    );
    every.extend(
        [EffectId::CYCLONE, EffectId::WIND_WAKER]
            .into_iter()
            .map(|effect| ModifierKind::Cyclone {
                effect,
                drop_damage: 50,
                movable_speed: 0,
            }),
    );
    every.extend(
        [
            EffectId::SHADOW_AMULET_FADE,
            EffectId::GLIMMER_CAPE_FADE,
            EffectId::SHADOW_BLADE_INVIS,
            EffectId::SILVER_EDGE_INVIS,
        ]
        .into_iter()
        .map(|effect| ModifierKind::ItemInvis {
            effect,
            fade_left: 0,
            move_pct: 0,
            backstab_damage: 0,
            break_ticks: 0,
            magic_barrier_left: 0,
            phased: false,
        }),
    );
    every.extend(
        [EffectId::CADUCEUS_SLOW, EffectId::PHYLACTERY_SLOW]
            .into_iter()
            .map(|effect| ModifierKind::CaduceusSlow {
                effect,
                slow_pct: 40,
            }),
    );
    every.extend(
        [
            EffectId::URN_HEAL,
            EffectId::SPIRIT_VESSEL_HEAL,
            EffectId::ESSENCE_DISTILLER_HEAL,
        ]
        .into_iter()
        .map(|effect| ModifierKind::SoulHeal {
            effect,
            heal_per_second: 30,
        }),
    );
    every.extend(
        [
            EffectId::URN_DAMAGE,
            EffectId::SPIRIT_VESSEL_DAMAGE,
            EffectId::ESSENCE_DISTILLER_DAMAGE,
        ]
        .into_iter()
        .map(|effect| ModifierKind::SoulDamage {
            effect,
            dps: 25,
            current_hp_pct: 0,
            restoration_cut_pct: 0,
            true_sight_and_vision: false,
            since: 1,
        }),
    );
    // What every item that lays something lays.
    every.extend(
        dotaoss_core::ITEMS
            .iter()
            .filter(|def| !def.retired && def.on_attack.is_some())
            .map(|def| ModifierKind::Laid {
                item: def.id,
                since: 0,
                potency: dotaoss_core::ItemPotency::FULL,
            }),
    );
    for item in dotaoss_core::ITEMS.iter().filter(|item| !item.retired) {
        every.extend(
            item.modifiers
                .iter()
                .enumerate()
                .map(|(index, template)| template.kind(item.id, index as u8, 0, false)),
        );
    }
    every.extend(
        [
            EffectId::COUNTERSPELL,
            EffectId::EMPOWERED_MANA_BREAK,
            EffectId::EMPOWERED_MANA_BREAK_DEBUFF,
            EffectId::PERSECUTOR_SLOW,
            EffectId::STIFLING_DAGGER_SLOW,
            EffectId::PHANTOM_STRIKE,
            EffectId::BLUR_ACTIVE,
            EffectId::BLURRED,
            EffectId::FAN_OF_KNIVES,
            EffectId::MARK_OF_DEATH,
            EffectId::NIGHT_STALKER_VOID,
            EffectId::CRIPPLING_FEAR_AURA,
            EffectId::CRIPPLING_FEAR,
            EffectId::DARK_ASCENSION,
            EffectId::FATAL_BONDS,
            EffectId::SHADOW_WORD,
            EffectId::UPHEAVAL,
            EffectId::UPHEAVAL_ALLY,
            EffectId::WARLOCK_GOLEM_IMMOLATION,
            EffectId::WARLOCK_IMP_SPEED,
            EffectId::REALITY_RIFT_DEBUFF,
            EffectId::PHANTASM_INVULN,
            EffectId::ARMAGEDDON_WINDUP,
            EffectId::ARMAGEDDON_CHARGE,
            EffectId::ARMAGEDDON_SPEED,
            EffectId::OGRE_IGNITE,
            EffectId::BLOODLUST,
            EffectId::FIRE_SHIELD,
            EffectId::DARK_SEER_VACUUM,
            EffectId::DARK_SEER_ION_SHELL,
            EffectId::DARK_SEER_SURGE,
            EffectId::DARK_SEER_SURGE_TRAIL,
            EffectId::DARK_SEER_NORMAL_PUNCH_STUN,
            EffectId::DARK_SEER_WALL_SLOW,
            EffectId::HUSKAR_INNER_FIRE_DISARM,
            EffectId::HUSKAR_BURNING_SPEAR,
            EffectId::HUSKAR_BERSERKERS_BLOOD_SHARD,
            EffectId::HUSKAR_LIFE_BREAK_CHARGE,
            EffectId::HUSKAR_LIFE_BREAK_SLOW,
            EffectId::HUSKAR_LIFE_BREAK_TAUNT,
            EffectId::BOUNDLESS_STRIKE_STUN,
            EffectId::TREE_DANCE_PERCH,
            EffectId::TREE_DANCE_UNPERCHED_STUN,
            EffectId::PRIMAL_SPRING_SLOW,
            EffectId::JINGU_MASTERY_COUNTER,
            EffectId::JINGU_MASTERY_BUFF,
            EffectId::MISCHIEF_TRANSFORM,
            EffectId::WUKONGS_COMMAND_BUFF,
            EffectId::WUKONGS_COMMAND_SOLDIER,
            EffectId::TRANSFIGURATION_HIDDEN,
            EffectId::TROLL_MELEE_STANCE,
            EffectId::BERSERKERS_RAGE_ENSNARE,
            EffectId::BERSERKERS_RAGE_MAIM,
            EffectId::WHIRLING_AXES_SLOW,
            EffectId::WHIRLING_AXES_BLIND,
            EffectId::FERVOR_STACKS,
            EffectId::BATTLE_TRANCE,
            EffectId::BATTLE_TRANCE_ALLY,
            EffectId::SPIRIT_LANCE_SLOW,
            EffectId::DOPPELGANGER_PHASE,
            EffectId::PHANTOM_RUSH_BOOST,
            EffectId::JUXTAPOSE_INVIS,
            EffectId::ILLUSORY_ARMAMENTS_BUFF,
            EffectId::REFLECTION_SLOW,
            EffectId::REFLECTION_ILLUSION,
            EffectId::METAMORPHOSIS,
            EffectId::DEMON_ZEAL,
            EffectId::TERROR_WAVE_FEAR,
            EffectId::DARK_UNITY,
            EffectId::NAGA_EELSKIN,
            EffectId::MIRROR_IMAGE_INVULN,
            EffectId::ENSNARE,
            EffectId::REEL_IN,
            EffectId::RIP_TIDE,
            EffectId::SONG_OF_THE_SIREN_AURA,
            EffectId::SONG_OF_THE_SIREN,
            EffectId::SONG_OF_THE_SIREN_HEALING,
            EffectId::LYCAN_WOLF,
            EffectId::LYCAN_WOLF_INVIS,
            EffectId::HOWL,
            EffectId::FERAL_IMPULSE,
            EffectId::SHAPESHIFT,
            EffectId::SHAPESHIFT_SPEED,
            EffectId::WOLF_BITE,
            EffectId::LYCAN_WOLF_HIGHTAIL,
            EffectId::LYCAN_WOLF_CRIPPLE,
            EffectId::SHAPESHIFT_TRANSFORM,
            EffectId::WILD_AXES_AMP,
            EffectId::BOAR_POISON,
            EffectId::RAPTOR_ROOT,
            EffectId::INNER_BEAST,
            EffectId::THUNDERHIDE_DRUM,
            EffectId::THUNDERHIDE_SLAM,
            EffectId::PRIMAL_ROAR_SLOW,
            EffectId::PRIMAL_ROAR_SPEED,
            EffectId::INSATIABLE_HUNGER,
            EffectId::SPIN_WEB,
            EffectId::INCAPACITATING_BITE,
            EffectId::STICKY_SNARE_ROOT,
            EffectId::SPIDERS_MILK_HEAL,
            EffectId::SPAWN_SPIDERLINGS,
            EffectId::SPAWN_SPIDERLINGS_SLOW,
            EffectId::SPIDERLING_POISON_STING,
            EffectId::SPAWN_SPIDERITE_DEBUFF,
            EffectId::STICKY_BOMB_SLOW,
            EffectId::STICKY_BOMB_SLOW_SECONDARY,
            EffectId::REACTIVE_TAZER,
            EffectId::REACTIVE_TAZER_DISARMED,
            EffectId::BLAST_OFF_LEAP,
            EffectId::PROXIMITY_MINE,
            EffectId::PROXIMITY_MINE_BURN,
            EffectId::TINKER_LASER_BLIND,
            EffectId::TINKER_SHRINK_RAY,
            EffectId::TINKER_REPAIR_BOTS,
            EffectId::TINKER_WARP_GRENADE,
            EffectId::TINKER_REARM,
            EffectId::BLINDING_LIGHT,
            EffectId::SOLAR_BIND,
            EffectId::SPIRIT_FORM,
            EffectId::WILL_O_WISP,
            EffectId::WILL_O_WISP_BEACON,
            EffectId::ECHO_STOMP_SLEEP,
            EffectId::ANCESTRAL_SPIRIT_BUFF,
            EffectId::ANCESTRAL_SPIRIT_IMMUNITY,
            EffectId::NATURAL_ORDER_ARMOR,
            EffectId::NATURAL_ORDER_MAGIC_RESIST,
            EffectId::EARTH_SPLITTER,
            EffectId::ORACLE_FORTUNES_END,
            EffectId::ORACLE_FATES_EDICT,
            EffectId::ORACLE_FATES_EDICT_RESISTANCE,
            EffectId::ORACLE_PURIFYING_FLAMES,
            EffectId::ORACLE_RAIN_OF_DESTINY,
            EffectId::ORACLE_FALSE_PROMISE,
            EffectId::ORACLE_PROGNOSTICATE,
            EffectId::ORACLE_DECK_DEATH,
            EffectId::ORACLE_DECK_THE_FOOL,
            EffectId::ORACLE_DECK_THE_WORLD,
            EffectId::ORACLE_DECK_THE_LOVERS,
            EffectId::ORACLE_DECK_THE_TOWER,
            EffectId::WISP_TETHER,
            EffectId::WISP_TETHER_HASTE,
            EffectId::WISP_TETHER_SLOW,
            EffectId::WISP_SPIRITS,
            EffectId::WISP_SPIRITS_SLOW,
            EffectId::WISP_OVERCHARGE,
            EffectId::WISP_RELOCATE_RETURN,
            EffectId::MINIBOSS_REFLECT,
            EffectId::MINIBOSS_ALLEVIATION_ACTIVE,
            EffectId::MINIBOSS_RADIANCE,
            EffectId::TANGO_HEAL,
            EffectId::FORAGERS_HEALTH,
            EffectId::FORAGERS_NUTS_CONSUMED,
            EffectId::BALMHOOK_PROTECTION,
            EffectId::ROYALE_WITH_CHEESE_SHIELD,
            EffectId::SEEDS_OF_SERENITY_AURA,
            EffectId::DESOLATOR_SOUL_STEALER,
            EffectId::ECHO_SABRE_HASTE,
            EffectId::PHASE_BOOTS_ACTIVE,
            EffectId::REQUIEM_SLOW,
            EffectId::STORMCRAFTER_SLOW,
            EffectId::RATTLECAGE_SLOW,
            EffectId::OGRE_MAGI_FROST_ARMOR_SLOW,
            EffectId::CREEP_SLOW,
            EffectId::CREEP_HASTE,
        ]
        .into_iter()
        .map(|effect| ModifierKind::state(effect, dotaoss_core::ModFlags::NONE).kind),
    );
    every.push(ModifierKind::Barrier {
        effect: EffectId::MINIBOSS_UNYIELDING_SHIELD,
        dispel: dotaoss_core::Dispel::No,
        kind: dotaoss_core::BarrierKind::All,
        remaining: 4750,
    });
    for kind in &every {
        match kind {
            ModifierKind::Recovery { .. }
            | ModifierKind::Mending { .. }
            | ModifierKind::Clarity { .. }
            | ModifierKind::Fountain { .. }
            | ModifierKind::FountainDamage { .. }
            | ModifierKind::Haste { .. }
            | ModifierKind::ArmorBroken { .. }
            | ModifierKind::Guarded { .. }
            | ModifierKind::Inspired { .. }
            | ModifierKind::Shadowraze { .. }
            | ModifierKind::Rot { .. }
            | ModifierKind::Rotting { .. }
            | ModifierKind::BloodGrenade { .. }
            | ModifierKind::Broken
            | ModifierKind::NeutralUpgrade { .. }
            | ModifierKind::FleshHeap { .. }
            | ModifierKind::Souls { .. }
            | ModifierKind::Feasting { .. }
            | ModifierKind::FeastLinger { .. }
            | ModifierKind::VisionGrant { .. }
            | ModifierKind::RuneRegeneration { .. }
            | ModifierKind::RuneShield { .. }
            | ModifierKind::BottleRegeneration { .. }
            | ModifierKind::EnchantTotem { .. }
            | ModifierKind::Laid { .. }
            | ModifierKind::Ethereal { .. }
            | ModifierKind::Spell { .. } => {}
            ModifierKind::Journey { .. }
            | ModifierKind::DelayedSpell { .. }
            | ModifierKind::AuraEmitter { .. }
            | ModifierKind::Control { .. }
            | ModifierKind::BonusArmor { .. }
            | ModifierKind::Dismembered { .. }
            | ModifierKind::Swallowed { .. }
            | ModifierKind::MeatShield { .. }
            | ModifierKind::ItemBuff { .. }
            | ModifierKind::StatBuff { .. }
            | ModifierKind::Barrier { .. }
            | ModifierKind::Counter { .. }
            | ModifierKind::Hexed { .. }
            | ModifierKind::EarthSpikeStun { .. }
            | ModifierKind::SpikeStun { .. }
            | ModifierKind::ManaDrain { .. }
            | ModifierKind::ManaDrainImmunity { .. }
            | ModifierKind::FingerOfDeathDelay { .. }
            | ModifierKind::FingerPunch { .. }
            | ModifierKind::ShadowStrike { .. }
            | ModifierKind::SonicWaveDamage { .. }
            | ModifierKind::SonicWaveKnockback { .. }
            | ModifierKind::Taunted { .. }
            | ModifierKind::BattleHunger { .. }
            | ModifierKind::CounterHelix { .. }
            | ModifierKind::CounterHelixDamageReduction { .. }
            | ModifierKind::OneManArmy { .. }
            | ModifierKind::VoodooRestorationAura { .. }
            | ModifierKind::VoodooRestorationHeal { .. }
            | ModifierKind::Maledict { .. }
            | ModifierKind::GrisGrisCounter { .. }
            | ModifierKind::LaidMagicResist { .. }
            | ModifierKind::PurgeSlow { .. }
            | ModifierKind::SuppressBuff { .. }
            | ModifierKind::SwiftBlink { .. }
            | ModifierKind::OverwhelmingBlink { .. }
            | ModifierKind::HurricanePikeRange { .. }
            | ModifierKind::Track { .. }
            | ModifierKind::Cyclone { .. }
            | ModifierKind::ItemInvis { .. }
            | ModifierKind::DustRevealed { .. }
            | ModifierKind::SmokeOfDeceit { .. }
            | ModifierKind::CaduceusSlow { .. }
            | ModifierKind::CaduceusHaste { .. }
            | ModifierKind::EchoSabreSlow { .. }
            | ModifierKind::SoulHeal { .. }
            | ModifierKind::SoulDamage { .. }
            | ModifierKind::HealAmpBuff { .. }
            | ModifierKind::BloodslingerDebuff { .. }
            | ModifierKind::ConsecratedBarrier { .. }
            | ModifierKind::ConsecratedSpeed { .. }
            | ModifierKind::UnholyStrength { .. }
            | ModifierKind::Dominated { .. }
            | ModifierKind::MeteorBurn { .. }
            | ModifierKind::StarforgeFrostfireBurn { .. }
            | ModifierKind::StaticCharge { .. }
            | ModifierKind::GhostShroud { .. }
            | ModifierKind::HeartstopperAura { .. }
            | ModifierKind::ReapersScythe { .. }
            | ModifierKind::SadistStack { .. }
            | ModifierKind::KrakenShell { .. }
            | ModifierKind::RavageStun { .. }
            | ModifierKind::DeadInTheWater { .. }
            | ModifierKind::ViperPoisonAttack { .. }
            | ModifierKind::ViperNethertoxin { .. }
            | ModifierKind::CorrosiveSkinSlow { .. }
            | ModifierKind::ViperStrike { .. }
            | ModifierKind::SpiritSiphon { .. }
            | ModifierKind::Exorcism { .. }
            | ModifierKind::SmokeScreen { .. }
            | ModifierKind::CloakAndDagger { .. }
            | ModifierKind::DarkPact { .. }
            | ModifierKind::Pounce { .. }
            | ModifierKind::PounceLeash { .. }
            | ModifierKind::EssenceShiftBuff { .. }
            | ModifierKind::ShadowDance { .. }
            | ModifierKind::RocketBarrage { .. }
            | ModifierKind::FlakCannon { .. }
            | ModifierKind::Afterburner { .. }
            | ModifierKind::EyeOfTheStorm { .. }
            | ModifierKind::Frostbite { .. }
            | ModifierKind::FreezingField { .. }
            | ModifierKind::CrystalCloneStatue { .. }
            | ModifierKind::BoneGuardSummon { .. }
            | ModifierKind::WraithDelay { .. }
            | ModifierKind::BladeFury { .. }
            | ModifierKind::Omnislash { .. }
            | ModifierKind::PackHunterMark { .. }
            | ModifierKind::EarthshockHop { .. }
            | ModifierKind::InfestHost { .. }
            | ModifierKind::BoneChill { .. }
            | ModifierKind::ColdFeet { .. }
            | ModifierKind::IceBlast { .. }
            | ModifierKind::ThunderStrike { .. }
            | ModifierKind::SilverEdgeBreak
            | ModifierKind::AstralStepMark { .. }
            | ModifierKind::StatMod { .. }
            | ModifierKind::Periodic { .. }
            | ModifierKind::LastWord { .. }
            | ModifierKind::GlaivesTransfer { .. }
            | ModifierKind::Marker { .. }
            | ModifierKind::VilePhialCounter { .. }
            | ModifierKind::FatalBonds { .. }
            | ModifierKind::Malefice { .. }
            | ModifierKind::Stacks { .. } => {}
        }
    }
    every.extend(every_specialist_modifier());
    every
}

/// Lists the specialist heroes' modifiers.
fn every_specialist_modifier() -> Vec<ModifierKind> {
    let mut every = Vec::new();
    every.extend(
        [
            EffectId::INVOKER_QUAS_INSTANCE,
            EffectId::INVOKER_WEX_INSTANCE,
            EffectId::INVOKER_EXORT_INSTANCE,
            EffectId::COLD_SNAP,
            EffectId::GHOST_WALK,
            EffectId::GHOST_WALK_SLOW,
            EffectId::ALACRITY,
            EffectId::ICE_WALL_SLOW,
            EffectId::DEAFENING_BLAST_DISARM,
            EffectId::KEZ_SAI_STANCE,
            EffectId::KEZ_KATANA_SWAP,
            EffectId::KEZ_SAI_SWAP,
            EffectId::ECHO_SLASH_SLOW,
            EffectId::GRAPPLING_CLAW_SLOW,
            EffectId::KAZURAI_BLEED,
            EffectId::RAPTOR_DANCE,
            EffectId::FALCON_RUSH,
            EffectId::TALON_TOSS_SILENCE,
            EffectId::SHODO_SAI_MARK,
            EffectId::SHODO_SAI_PARRY,
            EffectId::RAVENS_VEIL,
            EffectId::RAVENS_VEIL_BLIND,
            EffectId::WAVEFORM,
            EffectId::ATTRIBUTE_SHIFT,
            EffectId::ATTRIBUTE_SHIFT_AGI,
            EffectId::ATTRIBUTE_SHIFT_STR,
            EffectId::MORPH,
            EffectId::PENITENCE,
            EffectId::PENITENCE_ATTACK_SPEED,
            EffectId::DIVINE_FAVOR_AURA,
            EffectId::DIVINE_FAVOR,
            EffectId::HAND_OF_GOD,
            EffectId::HAND_OF_GOD_SCEPTER,
            EffectId::HOLY_PERSUASION,
            EffectId::HOLY_PERSUASION_TELEPORT,
            EffectId::ANOINT,
            EffectId::THUNDER_CLAP,
            EffectId::CINDER_BREW,
            EffectId::CINDER_BREW_IGNITE,
            EffectId::DRUNKEN_BRAWLER,
            EffectId::BREWED_UP,
            EffectId::LIQUID_COURAGE,
            EffectId::EARTH_ELEMENT,
            EffectId::STORM_CYCLONE,
            EffectId::WIND_WALK,
            EffectId::PERMANENT_PHASE,
            EffectId::EARTHBIND,
            EffectId::MEEPO_PETRIFY,
            EffectId::FLING_SLOW,
            EffectId::FLING_CARRIER,
            EffectId::FLING_CARRIED,
            EffectId::GEOSTRIKE_DEBUFF,
            EffectId::CADUCEUS_ENEMY_COOLDOWN,
            EffectId::CADUCEUS_ALLY_COOLDOWN,
            EffectId::HARMONIZER_BUFF,
            EffectId::SPELLSLINGER_RESTORE,
            EffectId::POGO_STICK_ACTIVE,
            EffectId::PROPHETS_PENDULUM_DEBT,
            EffectId::RED_LEDGER_BOUNTY,
            EffectId::OGRE_SEAL_FLOP,
            EffectId::BLACK_DRAGON_FIREBALL_DIVE,
            EffectId::FORCE_STAFF_ACTIVE,
            EffectId::HARPOON_PULL,
            EffectId::CHEMICAL_RAGE_TRANSFORM,
            EffectId::BANE_FIENDS_GRIP_ILLUSION,
            EffectId::BLACK_DRAGON_TOOLTIP,
            EffectId::FIRE_REMNANT_TIMER,
            EffectId::FLAME_GUARD_DEBUFF,
            EffectId::ENIGMA_BLACK_HOLE_SCEPTER_PULL,
            EffectId::LONE_DRUID_TRUE_FORM_TRANSFORM,
            EffectId::LONE_DRUID_ENTANGLE_COUNTER,
            EffectId::LONE_DRUID_RABID,
            EffectId::NAGA_RIPTIDE_COUNTER,
            EffectId::ORACLE_DECK_DEATH_NEXT,
            EffectId::ORACLE_DECK_THE_FOOL_NEXT,
            EffectId::ORACLE_DECK_THE_WORLD_NEXT,
            EffectId::ORACLE_DECK_THE_LOVERS_NEXT,
            EffectId::ORACLE_DECK_THE_TOWER_NEXT,
            EffectId::MEAT_HOOK_CAUGHT,
            EffectId::JETPACK_TRACKER,
            EffectId::RINGMASTER_WHEEL_MESMERIZE_PULL,
            EffectId::RUBICK_SPELL_STEAL,
            EffectId::DEPTH_SHROUD,
            EffectId::ESSENCE_SHIFT_PERMANENT_DEBUFF,
            EffectId::TUSK_TAG_TEAM_AURA,
            EffectId::TUSK_SNOWBALL_TARGET,
            EffectId::TUSK_SNOWBALL_VISIBLE,
            EffectId::VISAGE_SOUL_ASSUMPTION,
            EffectId::WARLOCK_GOLEM_IMMOLATION_DEBUFF,
            EffectId::WEAVER_THREADS_OF_FATE,
            EffectId::WINDRUNNER_GALE_FORCE,
            EffectId::WISP_TETHER_COOLDOWN,
        ]
        .into_iter()
        .map(|effect| ModifierKind::state(effect, dotaoss_core::ModFlags::NONE).kind),
    );
    every.extend(invoker_modifiers());
    every
}

/// Invoker's modifiers that are no stat change: Chaos Meteor's burn, Tornado's lift and
/// Melting Strike's stacks.
fn invoker_modifiers() -> [ModifierKind; 3] {
    let burn = ModifierKind::periodic(
        EffectId::CHAOS_METEOR_BURN,
        Period::SECOND,
        10,
        dotaoss_proto::DamageKind::Magical,
        false,
        true,
        1,
        dotaoss_core::PeriodicStats::ZERO,
        dotaoss_core::ModFlags::NONE,
    )
    .kind;
    let lift = ModifierKind::Cyclone {
        effect: EffectId::INVOKER_TORNADO,
        drop_damage: 50,
        movable_speed: 0,
    };
    let stacks = ModifierKind::stacks_mod(
        EffectId::MELTING_STRIKE,
        dotaoss_core::Dispel::No,
        1,
        20,
        dotaoss_core::StatDelta::ZERO,
    )
    .kind;
    [burn, lift, stacks]
}

// Expected modifier identities, independent of the effect table under test.
const MODIFIER_KEYS: &[(&str, &str)] = &[
    ("Haste", "bota_haste"),
    ("Mending", "modifier_flask_healing"),
    ("Clarity", "modifier_clarity_potion"),
    ("Fountain", "modifier_fountain_aura_buff"),
    ("Stunned", "modifier_stunned"),
    ("Shielded", "modifier_courier_shield"),
    ("Phased", "modifier_phased"),
    ("FleshHeap", "modifier_pudge_innate_graft_flesh"),
    ("Souls", "modifier_nevermore_necromastery"),
    ("ArmorBroken", "modifier_nevermore_presence"),
    ("Guarded", "modifier_tower_armor_bonus"),
    ("Inspired", "modifier_flagbearer_creep_aura_effect"),
    ("Shadowraze", "modifier_nevermore_shadowraze_debuff"),
    ("Rot", "modifier_pudge_rot"),
    ("Feared", "modifier_nevermore_requiem_fear"),
    ("Feasting", "modifier_nevermore_frenzy"),
    ("FeastLinger", "modifier_nevermore_feast_of_souls_linger"),
    ("BloodGrenade", "modifier_item_blood_grenade_debuff"),
    ("Rooted", "modifier_rooted"),
    ("Disarmed", "modifier_disarmed"),
    ("Broken", "modifier_break"),
    ("SilverEdgeBreak", "modifier_silver_edge_debuff"),
    ("SpeedAura", "modifier_kobold_taskmaster_speed_aura_bonus"),
    (
        "EnvenomedWeapon",
        "modifier_gnoll_assassin_envenomed_weapon_poison",
    ),
    ("FrostAttack", "modifier_ghost_frost_attack_slow"),
    ("CloakAura", "modifier_mudgolem_cloak_aura_bonus"),
    ("Intimidate", "modifier_giant_wolf_intimidate"),
    ("PackleadersAura", "modifier_alpha_wolf_command_aura_bonus"),
    (
        "ManaAura",
        "modifier_forest_troll_high_priest_mana_aura_bonus",
    ),
    ("UnholyAura", "modifier_satyr_hellcaller_unholy_aura_bonus"),
    ("ShardSplit", "modifier_mud_golem_rock_destroy"),
    (
        "SwiftnessAura",
        "modifier_centaur_khan_endurance_aura_bonus",
    ),
    ("DeathThroeRush", "modifier_furbolg_enrage_attack_speed"),
    (
        "ThunderClap",
        "modifier_polar_furbolg_ursa_warrior_thunder_clap",
    ),
    ("DeathThroePower", "modifier_furbolg_enrage_damage"),
    (
        "ToughnessAura",
        "modifier_enraged_wildkin_toughness_aura_bonus",
    ),
    (
        "MagicAmplificationAura",
        "modifier_black_drake_magic_amplification",
    ),
    (
        "DragonhideAura",
        "modifier_black_dragon_dragonhide_aura_bonus",
    ),
    ("WeakeningAura", "modifier_ancient_rock_golem_weakening"),
    ("GraniteAura", "modifier_granite_golem_hp_aura_bonus"),
    ("WarDrumsAura", "modifier_big_thunder_lizard_wardrums_aura"),
    ("Slam", "modifier_big_thunder_lizard_slam"),
    ("Frenzy", "modifier_big_thunder_lizard_frenzy"),
    (
        "TimeWarpAura",
        "modifier_frostbitten_golem_time_warp_aura_bonus",
    ),
    ("ProwlerAura", "modifier_spawnlord_aura_bonus"),
    ("Desecrate", "modifier_spawnlord_master_stomp"),
    ("Petrify", "modifier_spawnlord_master_freeze_root"),
    ("RiverbornAura", "modifier_frogmen_riverborn_aura_bonus"),
    ("Rally", "modifier_hill_troll_rally"),
    ("Tempest", "modifier_tornado_tempest_debuff"),
    ("WaterBubble", "modifier_frogmen_water_bubble"),
    ("Purge", "modifier_satyr_trickster_purge"),
    ("Fortified", "modifier_fountain_glyph"),
    ("MeatShield", "modifier_pudge_flesh_heap_block"),
    ("Dismembered", "modifier_pudge_dismember"),
    ("BackdoorProtection", "modifier_backdoor_protection_active"),
    ("Illusion", "modifier_illusion"),
    ("TimedLife", "modifier_kill"),
    ("NeutralUpgrade", "modifier_neutral_upgrade"),
    ("Flying", "modifier_courier_flying"),
    ("FountainInvulnerable", "modifier_fountain_invulnerability"),
    ("FountainPassive", "modifier_fountain_passive"),
    (
        "FountainDamage",
        "modifier_fountain_fury_swipes_damage_increase",
    ),
    ("VisionGrant", "modifier_lamp_on"),
    ("LampOff", "modifier_lamp_off"),
    ("CaptureGuard", "modifier_watch_tower_invulnerable"),
    ("ShrineReady", "modifier_xp_fountain_aura"),
    ("RuneHaste", "modifier_rune_haste"),
    ("RuneAmplifyDamage", "modifier_rune_doubledamage"),
    ("RuneArcane", "modifier_rune_arcane"),
    ("RuneRegeneration", "modifier_rune_regen"),
    ("RuneInvisibility", "modifier_rune_invis"),
    ("RuneDisguise", "modifier_smoke_of_deceit"),
    ("RuneShield", "modifier_rune_shield"),
    ("BottleRegeneration", "modifier_bottle_regeneration"),
    ("Corruption", "modifier_blight_stone_buff"),
    ("PoisonAttack", "modifier_item_orb_of_venom_slow"),
    ("Frost", "modifier_orb_of_frost_debuff"),
    ("Recovery", "modifier_aegis_regen"),
    ("Devotion", "modifier_roshan_devotion"),
    ("StrengthOfTheImmortal", "modifier_roshan_inherent_buffs"),
    ("DevotionAura", "modifier_roshan_devotion_aura"),
    ("SpellBlock", "modifier_roshan_spell_block"),
    ("RoshanSlam", "modifier_roshan_slam"),
    ("Bashed", "modifier_bashed"),
    ("RoarWindup", "modifier_roshan_revengeroar_windup"),
    ("RoarAura", "modifier_roshan_revengeroar_aura"),
    ("RoarDisarm", "modifier_roshan_revengeroar_disarm"),
    ("RoarOfRetribution", "modifier_roshan_revengeroar"),
    ("Silenced", "modifier_silence"),
    ("Grabbed", "modifier_roshan_grab"),
    ("Thrown", "modifier_roshan_grab_thrown"),
    ("Moving", "modifier_roshan_moving"),
    ("Knockback", "modifier_knockback"),
    (
        "ContactCooldown",
        "modifier_roshan_moving_knockback_timeout",
    ),
    ("Ethereal", "modifier_ghost_state"),
    ("TwinGateActive", "modifier_twin_gate_fx"),
    (
        "HookFollowthrough",
        "modifier_pudge_meat_hook_followthrough",
    ),
    ("Swallowed", "modifier_pudge_swallow_hide"),
    ("WrathOfGod", "modifier_sven_wrath_of_god"),
    ("StormboltHide", "modifier_sven_stormbolt_hide"),
    ("EarthSpikeStun", "modifier_lion_impale"),
    ("Hexed", "modifier_lion_voodoo"),
    ("ManaDrain", "modifier_lion_mana_drain"),
    ("ManaDrainImmunity", "modifier_lion_mana_drain_immunity"),
    ("FingerOfDeathDelay", "modifier_lion_finger_of_death"),
    ("FingerOfDeathGrace", "modifier_lion_finger_of_death_delay"),
    ("FingerPunch", "modifier_lion_finger_punch"),
    ("ShadowStrike", "modifier_queenofpain_shadow_strike"),
    ("SonicWaveDamage", "modifier_queenofpain_sonic_wave_damage"),
    (
        "SonicWaveKnockback",
        "modifier_queenofpain_sonic_wave_knockback",
    ),
    ("Succubus", "modifier_queenofpain_succubus"),
    ("Taunted", "modifier_axe_berserkers_call"),
    ("BattleHunger", "modifier_axe_battle_hunger"),
    ("CounterHelix", "modifier_axe_counter_helix"),
    (
        "CounterHelixDamageReduction",
        "modifier_axe_counter_helix_damage_reduction",
    ),
    ("OneManArmy", "modifier_axe_one_man_army"),
    ("VoodooRestorationAura", "modifier_voodoo_restoration_aura"),
    ("VoodooRestorationHeal", "modifier_voodoo_restoration_heal"),
    ("Maledict", "modifier_maledict"),
    (
        "VoodooSwitcheroo",
        "modifier_witch_doctor_voodoo_switcheroo",
    ),
    ("GrisGrisCounter", "modifier_item_grisgris_counter"),
    ("PurgeSlow", "modifier_item_diffusal_blade_slow"),
    ("SuppressBuff", "modifier_item_disperser_movespeed_buff"),
    ("SwiftBlink", "modifier_item_swift_blink_buff"),
    (
        "OverwhelmingBlink",
        "modifier_item_overwhelming_blink_debuff",
    ),
    ("HurricanePikeRange", "modifier_item_hurricane_pike_range"),
    ("Track", "modifier_bounty_hunter_track"),
    ("EchoShell", "modifier_item_lotus_orb_active"),
    ("DustRevealed", "modifier_item_dustofappearance"),
    ("PackHunterMark", "modifier_lycan_pack_hunter_marked"),
    ("SmokeOfDeceit", "modifier_smoke_of_deceit"),
    ("CaduceusHaste", "modifier_item_caduceus_haste"),
    ("EchoSabreSlow", "modifier_echo_sabre_debuff"),
    ("BloodslingerDebuff", "modifier_item_bloodslinger_debuff"),
    (
        "ConsecratedBarrier",
        "modifier_item_consecrated_wraps_auto_barrier",
    ),
    (
        "ConsecratedSpeed",
        "modifier_item_consecrated_wraps_speed_buff",
    ),
    ("MantaPhase", "modifier_manta_phase"),
    ("UnholyStrength", "modifier_item_armlet_unholy_strength"),
    ("ComboBreaker", "modifier_item_aeon_disk_buff"),
    ("Dominated", "modifier_dominated"),
    ("MeteorBurn", "modifier_meteor_hammer_burn"),
    (
        "StarforgeFrostfireBurn",
        "modifier_item_starforge_frostfire_burn",
    ),
    ("StaticCharge", "modifier_item_mjollnir_static"),
    ("EnchantTotem", "modifier_earthshaker_enchant_totem"),
    ("GhostShroud", "modifier_necrolyte_ghost_shroud_active"),
    (
        "HeartstopperAura",
        "modifier_necrolyte_heartstopper_aura_effect",
    ),
    ("ReapersScythe", "modifier_necrolyte_reapers_scythe"),
    ("SadistStack", "modifier_necrolyte_sadist_counter"),
    ("DeathSeekerHide", "modifier_death_seeker_out_of_world"),
    ("KrakenShell", "modifier_tidehunter_kraken_shell"),
    ("RavageStun", "modifier_tidehunter_ravage"),
    ("DeadInTheWater", "modifier_tidehunter_dead_in_the_water"),
    ("ViperPoisonAttack", "modifier_viper_poison_attack_slow"),
    ("ViperNethertoxin", "modifier_viper_nethertoxin"),
    ("CorrosiveSkinSlow", "modifier_viper_corrosive_skin_slow"),
    ("ViperStrike", "modifier_viper_viper_strike_slow"),
    ("ViperNoseDive", "modifier_viper_nose_dive"),
    ("SpiritSiphon", "modifier_death_prophet_spirit_siphon_slow"),
    ("Exorcism", "modifier_death_prophet_exorcism"),
    ("Witchcraft", "modifier_death_prophet_witchcraft"),
    ("SmokeScreen", "modifier_riki_smoke_screen"),
    (
        "TricksOfTheTradePhase",
        "modifier_riki_tricks_of_the_trade_phase",
    ),
    ("CloakAndDagger", "modifier_riki_backstab"),
    ("RikiInnateBackstab", "modifier_riki_innate_backstab"),
    ("DarkPact", "modifier_slark_dark_pact"),
    ("Pounce", "modifier_slark_pounce"),
    ("PounceLeash", "modifier_slark_pounce_leash"),
    ("EssenceShiftBuff", "modifier_slark_essence_shift"),
    (
        "EssenceShiftDebuff",
        "modifier_slark_essence_shift_debuff_counter",
    ),
    ("ShadowDance", "modifier_slark_shadow_dance"),
    ("RocketBarrage", "modifier_gyrocopter_rocket_barrage"),
    ("FlakCannon", "modifier_gyrocopter_flak_cannon"),
    ("Afterburner", "modifier_gyrocopter_afterburner"),
    ("UnstableCurrent", "modifier_razor_unstable_current"),
    ("EyeOfTheStorm", "modifier_razor_eye_of_the_storm"),
    ("Frostbite", "modifier_crystal_maiden_frostbite"),
    ("FreezingField", "modifier_crystal_maiden_freezing_field"),
    (
        "CrystalCloneStatue",
        "modifier_crystal_maiden_crystal_clone_statue",
    ),
    (
        "BoneGuardSummon",
        "modifier_skeleton_king_bone_guard_summon",
    ),
    (
        "WraithDelay",
        "modifier_skeleton_king_reincarnation_scepter_active",
    ),
    ("BladeFury", "modifier_juggernaut_blade_fury"),
    ("Omnislash", "modifier_juggernaut_omnislash"),
    ("EarthshockHop", "modifier_ursa_earthshock_move"),
    ("InfestHost", "modifier_life_stealer_infest_effect"),
    ("BoneChill", "modifier_ancient_apparition_bone_chill_debuff"),
    ("ColdFeet", "modifier_cold_feet"),
    ("IceBlast", "modifier_ice_blast"),
    ("ThunderStrike", "modifier_disruptor_thunder_strike"),
    ("AstralStepMark", "modifier_void_spirit_astral_step_debuff"),
];

/// A value's variant name, as its `Debug` spells it.
fn variant_key(value: &ModifierKind) -> String {
    let variant = if let ModifierKind::Marker { effect } = value {
        ModifierKind::legacy_marker_name(*effect)
            .expect("known marker")
            .to_owned()
    } else {
        format!("{value:?}")
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect()
    };
    MODIFIER_KEYS
        .iter()
        .find(|(known, _)| *known == variant)
        .unwrap_or_else(|| panic!("unmapped modifier variant {variant}"))
        .1
        .to_owned()
}

/// The effect id and key a modifier is shown under.
fn shown_effect(kind: &ModifierKind) -> (u16, String) {
    match kind {
        ModifierKind::Journey { .. }
        | ModifierKind::DelayedSpell { .. }
        | ModifierKind::AuraEmitter { .. }
        | ModifierKind::Control { .. }
        | ModifierKind::ItemBuff { .. }
        | ModifierKind::Marker {
            effect:
                EffectId::BLACK_DRAGON_FIREBALL_BURN
                | EffectId::STACKED_NEUTRAL
                | EffectId::KEZ_SWITCH_AGHS,
        }
        | &ModifierKind::SpellImmunity
        | &ModifierKind::VilePhialCounter { .. }
        | &ModifierKind::FatalBonds { .. }
        | &ModifierKind::Malefice { .. }
        | &ModifierKind::SpellBlock
        | ModifierKind::UnholyStrength { .. } => (
            kind.effect_id().0,
            effect_def(kind.effect_id())
                .expect("registered")
                .key
                .to_owned(),
        ),
        ModifierKind::BonusArmor { effect, .. }
        | ModifierKind::SpikeStun { effect, .. }
        | ModifierKind::StatBuff { effect, .. }
        | ModifierKind::Barrier { effect, .. }
        | ModifierKind::Counter { effect, .. }
        | ModifierKind::StatMod { effect, .. }
        | ModifierKind::Periodic { effect, .. }
        | ModifierKind::Stacks { effect, .. }
        | ModifierKind::Cyclone { effect, .. }
        | ModifierKind::ItemInvis { effect, .. }
        | ModifierKind::CaduceusSlow { effect, .. }
        | ModifierKind::EchoSabreSlow { effect, .. }
        | ModifierKind::MeteorBurn { effect, .. }
        | ModifierKind::SoulHeal { effect, .. }
        | ModifierKind::SoulDamage { effect, .. }
        | ModifierKind::HealAmpBuff { effect, .. }
        | ModifierKind::Ethereal { effect, .. }
        | ModifierKind::Mending { effect, .. }
        | ModifierKind::Clarity { effect, .. } => (
            effect.0,
            effect_def(*effect).expect("registered").key.to_owned(),
        ),
        ModifierKind::Rotting { .. } => (kind.effect_id().0, "modifier_pudge_rot".to_string()),
        ModifierKind::Haste { .. } => (kind.effect_id().0, "modifier_courier_burst".to_string()),
        // What an item lays shows under the effect its row names.
        ModifierKind::Laid { .. } | ModifierKind::LaidMagicResist { .. } => (
            kind.effect_id().0,
            effect_def(kind.effect_id())
                .expect("a laid effect is live")
                .key
                .to_string(),
        ),
        _ => (kind.effect_id().0, variant_key(kind)),
    }
}

/// Effects shown by the neutral abilities: spell effects, then the grab and
/// migration effects.
fn shown_neutral_effects(shown: &mut Vec<(u16, String)>) {
    for entry in NEUTRAL_ABILITIES {
        let Some(effect) = spell_effect(entry.ability) else {
            continue;
        };
        let def = effect_def(effect).expect("a spell's effect is live");
        shown.push((effect.0, def.key.to_string()));
    }
    for entry in NEUTRAL_ABILITIES {
        let mut ids = Vec::new();
        if let dotaoss_core::Spell::Cast {
            act: dotaoss_core::Act::Grab(spec),
            ..
        } = *entry.ability.spell()
        {
            ids.extend([spec.grabbed_effect, spec.thrown_effect]);
        }
        if let dotaoss_core::Spell::Cast {
            act: dotaoss_core::Act::TakeOff { .. },
            ..
        } = *entry.ability.spell()
        {
            ids.push(EffectId::HARPY_TAKE_OFF);
        }
        if let dotaoss_core::Spell::Cast {
            act: dotaoss_core::Act::IceArmor { .. },
            ..
        } = *entry.ability.spell()
        {
            ids.push(EffectId::OGRE_MAGI_FROST_ARMOR);
        }
        if let dotaoss_core::Spell::Cast {
            act: dotaoss_core::Act::Eggs(_),
            ..
        } = *entry.ability.spell()
        {
            ids.push(EffectId::RADIGULL_EGGSTREMISM_SLOW);
        }
        if let dotaoss_core::Spell::Cast {
            act: dotaoss_core::Act::Burn { .. },
            ..
        } = *entry.ability.spell()
        {
            ids.push(EffectId::ICE_SHAMAN_INCENDIARY_BOMB);
        }
        if let Some(effect) = dotaoss_core::neutral_push_effect(entry.ability.id()) {
            ids.push(effect);
        }
        if let Some(policy) = dotaoss_core::migration_of(entry.ability) {
            ids.extend([
                policy.effect,
                policy.contact.effect,
                policy.contact.timeout_effect,
            ]);
        }
        for id in ids {
            shown.push((
                id.0,
                effect_def(id).expect("movement effect").key.to_owned(),
            ));
        }
    }
}

#[test]
fn every_effect_is_shown_under_its_registered_id() {
    // The enemies in a rot wear the effect its owner does: Dota's one
    // modifier_pudge_rot. Hasted movement shows as the haste it is.
    let mut shown: Vec<(u16, String)> = every_modifier().iter().map(shown_effect).collect();
    shown.push((EffectId::FORTIFIED.0, "modifier_fountain_glyph".to_string()));
    shown.push((EffectId::ILLUSION.0, "modifier_illusion".to_string()));
    shown.push((
        EffectId::MOON_SHARD_CONSUMED.0,
        "modifier_item_moon_shard_consumed".to_string(),
    ));
    shown.push((
        EffectId::ENCHANT_TOTEM_LEAP.0,
        "modifier_earthshaker_enchant_totem_leap".to_string(),
    ));
    shown_neutral_effects(&mut shown);
    shown.extend(dotaoss_core::NECRONOMICON_ARCHER.auras.iter().map(|aura| {
        let kind = aura.modifier.modifier(1, |_| false, 0);
        shown_effect(&kind.kind)
    }));
    shown.push((
        EffectId::NECRONOMICON_ARCHER_PURGE.0,
        "modifier_necronomicon_archer_purge".to_string(),
    ));
    let registry: Vec<RegisteredId> = registered(IdSpace::Effect).collect();
    for (id, name) in &shown {
        let def = effect_def(EffectId(*id))
            .unwrap_or_else(|| panic!("effect {id} ({name}) is retired or not in the table"));
        assert_eq!(def.key, name, "effect {id} changed meaning");
        assert!(
            registry
                .iter()
                .any(|entry| entry.id == *id && !entry.retired),
            "effect {id} ({name}) is not live in registry/ids.txt"
        );
    }
    // Source 2 observations 1045–1052 have no simulation modifier constructors.
    for entry in registry
        .iter()
        .filter(|entry| !entry.retired && !(1045..=1052).contains(&entry.id))
    {
        assert!(
            shown.iter().any(|(id, _)| *id == entry.id),
            "effect {} {} is live but nothing shows it",
            entry.id,
            entry.name
        );
    }
}
