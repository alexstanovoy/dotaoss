//! Every effect the server hands out is shown under its registered id.

use bota_core::{ModifierKind, NEUTRAL_ABILITIES, effect_def, spell_effect};
use bota_proto::{DamageKind, EffectId, Fixed, IdSpace, RegisteredId, registered};

/// One modifier of every kind. A kind added to the enum fails to compile in
/// the match below until it is listed here as well.
fn every_modifier() -> Vec<ModifierKind> {
    let mut every = vec![
        ModifierKind::SpellImmunity,
        ModifierKind::Journey {
            ability: bota_core::NeutralAbility::StrengthOfTheImmortal,
            stops: 0,
            throws: 0,
        },
        ModifierKind::DelayedSpell {
            ability: bota_core::NeutralAbility::RevengeRoar,
            level: 1,
        },
        ModifierKind::AuraEmitter {
            ability: bota_core::NeutralAbility::RevengeRoar,
            level: 1,
        },
        ModifierKind::Control {
            control: bota_core::Control::Disarm,
            effect: EffectId(90),
        },
        ModifierKind::Control {
            control: bota_core::Control::Silence,
            effect: EffectId(92),
        },
        ModifierKind::Control {
            control: bota_core::Control::Stun,
            effect: EffectId(87),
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
            per_tick: Fixed::ZERO,
            breaks: false,
        },
        ModifierKind::Clarity {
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
        ModifierKind::Slowed { pct: 0 },
        ModifierKind::Hastened { pct: 0 },
        ModifierKind::Haste { pct: 0 },
        ModifierKind::ArmorBroken {
            armor: Fixed::ZERO,
            magic_pct: 0,
        },
        ModifierKind::MagicBroken { pct: 0 },
        ModifierKind::Guarded {
            armor: 0,
            hp_per_second: 0,
        },
        ModifierKind::Inspired {
            hp_per_second: 0,
            magic_resist_pct: 0,
        },
        ModifierKind::Burning {
            amount: 0,
            kind: DamageKind::Pure,
            lethal: false,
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
        ModifierKind::Dismembered {
            level: 0,
            bites: 6,
            channel_ms: 2750,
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
            side: bota_proto::Team::Radiant,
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
        ModifierKind::Ethereal { pct: 30 },
        ModifierKind::TwinGateActive,
        ModifierKind::HookFollowthrough,
        ModifierKind::StatBuff {
            effect: EffectId::WARCRY,
            buff: bota_core::Buff::EMPTY,
            undispellable: false,
        },
        ModifierKind::Barrier {
            effect: EffectId::WARCRY_BARRIER,
            kind: DamageKind::Physical,
            left: 350,
            undispellable: false,
        },
        ModifierKind::StatBuff {
            effect: EffectId::GODS_STRENGTH,
            buff: bota_core::Buff::EMPTY,
            undispellable: false,
        },
        ModifierKind::WrathOfGod,
        ModifierKind::StormboltHide,
        ModifierKind::Hexed {
            movespeed: 120,
            effect: bota_proto::EffectId::LION_VOODOO,
        },
        ModifierKind::EarthSpikeStun {
            damage: 80,
            damage_amp_bp: 10_000,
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
            damage_amp_bp: 10_000,
            splash_radius: 0,
            grace_ticks: 90,
        },
        ModifierKind::FingerOfDeathGrace,
        ModifierKind::Counter {
            effect: EffectId::LION_FINGER_OF_DEATH_KILL_COUNTER,
            count: 1,
        },
        ModifierKind::FingerPunch {
            level: 0,
            cleave_pct: 25,
        },
        ModifierKind::StatBuff {
            effect: EffectId::LION_TO_HELL_AND_BACK_BUFF,
            buff: bota_core::Buff::EMPTY,
            undispellable: false,
        },
        ModifierKind::StatBuff {
            effect: EffectId::LION_TO_HELL_AND_BACK_RESPAWN_BUFF,
            buff: bota_core::Buff::EMPTY,
            undispellable: false,
        },
        ModifierKind::ShadowStrike {
            slow_pct: 25,
            tick_damage: 25,
            interval_ticks: 90,
            since: 1,
            scepter_scream: false,
            damage_amp_bp: 10_000,
        },
        ModifierKind::SonicWaveDamage {
            total_damage: 325,
            tick_rate_ticks: 3,
            total_beats: 13,
            beats_done: 0,
            since: 1,
            damage_amp_bp: 10_000,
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
            effect: bota_proto::EffectId::BERSERKERS_CALL,
        },
        ModifierKind::StatBuff {
            effect: EffectId::BERSERKERS_CALL_ARMOR,
            buff: bota_core::Buff::EMPTY,
            undispellable: false,
        },
        ModifierKind::BattleHunger {
            tick_damage: 6,
            slow_pct: 16,
            since: 1,
            damage_amp_bp: 10_000,
            facing_away: false,
            stacks_independently: false,
        },
        ModifierKind::StatBuff {
            effect: EffectId::BATTLE_HUNGER_SELF_MOVESPEED,
            buff: bota_core::Buff::EMPTY,
            undispellable: false,
        },
        ModifierKind::CounterHelix {
            count: 1,
            ready_tick: 0,
        },
        ModifierKind::CounterHelixDamageReduction { stacks: 1 },
        ModifierKind::StatBuff {
            effect: EffectId::CULLING_BLADE_BOOST,
            buff: bota_core::Buff::EMPTY,
            undispellable: false,
        },
        ModifierKind::Counter {
            effect: EffectId::CULLING_BLADE_PERMANENT,
            count: 1,
        },
        ModifierKind::OneManArmy { linger_ticks: 90 },
        ModifierKind::VoodooRestorationAura { level: 0, since: 1 },
        ModifierKind::VoodooRestorationHeal {
            heal_per_sec: 20,
            bonus_pct: 0,
            since: 1,
        },
        ModifierKind::StatBuff {
            effect: EffectId::SHRAPNEL_SLOW,
            buff: bota_core::Buff::EMPTY,
            undispellable: true,
        },
        ModifierKind::StatBuff {
            effect: EffectId::HEADSHOT_SLOW,
            buff: bota_core::Buff::EMPTY,
            undispellable: false,
        },
        ModifierKind::StatBuff {
            effect: EffectId::TAKE_AIM_BONUS,
            buff: bota_core::Buff::EMPTY,
            undispellable: false,
        },
        ModifierKind::StatBuff {
            effect: EffectId::ASSASSINATE_TARGET,
            buff: bota_core::Buff::EMPTY,
            undispellable: true,
        },
        ModifierKind::StatBuff {
            effect: EffectId::CONCUSSIVE_GRENADE_SLOW,
            buff: bota_core::Buff::EMPTY,
            undispellable: false,
        },
        ModifierKind::Maledict {
            dps: 18,
            burst_pct: 16,
            start_hp: 600,
            burst_interval: 120,
            bursts_done: 0,
            total_bursts: 3,
            since: 1,
            damage_amp_bp: 10_000,
            spread_on_death: false,
            spread_pct: 0,
            spread_radius: 0,
        },
        ModifierKind::VoodooSwitcheroo,
        ModifierKind::GrisGrisCounter { gold: 5, since: 1 },
        ModifierKind::DesolatorSouls { damage: 10 },
        ModifierKind::LaidMagicResist {
            item: bota_proto::ItemId::DEVASTATOR,
            potency: bota_core::ItemPotency::FULL,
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
            damage_amp_bp: 10_000,
        },
        ModifierKind::HurricanePikeRange {
            target: bota_proto::EntityId {
                idx: 0,
                generation: 1,
            },
            attacks_left: 4,
            bonus_as: 100,
        },
        ModifierKind::Cyclone {
            effect: EffectId::CYCLONE,
            drop_damage: 50,
            movable_speed: 0,
            damage_amp_bp: 10_000,
        },
        ModifierKind::Cyclone {
            effect: EffectId::WIND_WAKER,
            drop_damage: 50,
            movable_speed: 360,
            damage_amp_bp: 10_000,
        },
        ModifierKind::SpellBlock,
        ModifierKind::EchoShell,
        ModifierKind::ItemInvis {
            effect: EffectId::SHADOW_AMULET_FADE,
            fade_left: 0,
            move_pct: 0,
            backstab_damage: 0,
            break_ticks: 0,
            magic_barrier_left: 0,
            phased: false,
        },
        ModifierKind::ItemInvis {
            effect: EffectId::GLIMMER_CAPE_FADE,
            fade_left: 0,
            move_pct: 0,
            backstab_damage: 0,
            break_ticks: 0,
            magic_barrier_left: 300,
            phased: false,
        },
        ModifierKind::ItemInvis {
            effect: EffectId::SHADOW_BLADE_INVIS,
            fade_left: 0,
            move_pct: 20,
            backstab_damage: 175,
            break_ticks: 0,
            magic_barrier_left: 0,
            phased: true,
        },
        ModifierKind::ItemInvis {
            effect: EffectId::SILVER_EDGE_INVIS,
            fade_left: 0,
            move_pct: 25,
            backstab_damage: 250,
            break_ticks: 120,
            magic_barrier_left: 0,
            phased: true,
        },
        ModifierKind::DustRevealed { slow_pct: 20 },
        ModifierKind::SmokeOfDeceit {
            move_pct: 15,
            break_radius: 1025,
        },
        ModifierKind::CaduceusSlow {
            effect: EffectId::CADUCEUS_SLOW,
            slow_pct: 40,
        },
        ModifierKind::CaduceusSlow {
            effect: EffectId::PHYLACTERY_SLOW,
            slow_pct: 40,
        },
        ModifierKind::CaduceusHaste { move_pct: 25 },
        ModifierKind::EchoSabreSlow {
            slow_pct: 100,
            attack_slow: 100,
        },
        ModifierKind::SoulHeal {
            effect: EffectId::URN_HEAL,
            heal_per_second: 30,
        },
        ModifierKind::SoulHeal {
            effect: EffectId::SPIRIT_VESSEL_HEAL,
            heal_per_second: 40,
        },
        ModifierKind::SoulHeal {
            effect: EffectId::ESSENCE_DISTILLER_HEAL,
            heal_per_second: 30,
        },
        ModifierKind::SoulDamage {
            effect: EffectId::URN_DAMAGE,
            dps: 25,
            current_hp_pct: 0,
            restoration_cut_pct: 0,
            true_sight_and_vision: false,
            since: 1,
            damage_amp_bp: 10_000,
        },
        ModifierKind::SoulDamage {
            effect: EffectId::SPIRIT_VESSEL_DAMAGE,
            dps: 35,
            current_hp_pct: 4,
            restoration_cut_pct: 45,
            true_sight_and_vision: false,
            since: 1,
            damage_amp_bp: 10_000,
        },
        ModifierKind::SoulDamage {
            effect: EffectId::ESSENCE_DISTILLER_DAMAGE,
            dps: 25,
            current_hp_pct: 0,
            restoration_cut_pct: 0,
            true_sight_and_vision: true,
            since: 1,
            damage_amp_bp: 10_000,
        },
        ModifierKind::HealAmpBuff {
            effect: EffectId::HOLY_LOCKET_BUFF,
            amp_pct: 15,
        },
        ModifierKind::BloodslingerDebuff {
            slow_min_pct: 15,
            slow_max_pct: 30,
            total_ticks: 150,
            dps: 15,
            since: 1,
            damage_amp_bp: 10_000,
        },
        ModifierKind::ConsecratedBarrier {
            left: 120,
            stacks: 1,
        },
        ModifierKind::ConsecratedSpeed { move_pct: 15 },
        ModifierKind::MantaPhase,
        ModifierKind::UnholyStrength {
            item: bota_proto::ItemId::ARMLET,
            ramp_ticks: 0,
            since: 1,
        },
        ModifierKind::ComboBreaker,
        ModifierKind::Dominated { overlord: false },
        ModifierKind::MeteorBurn {
            dps: 60,
            slow_pct: 20,
            building_pct: 25,
            since: 1,
            damage_amp_bp: 10_000,
        },
        ModifierKind::StarforgeFrostfireBurn {
            dps: 60,
            slow_pct: 15,
            since: 1,
            damage_amp_bp: 10_000,
        },
        ModifierKind::StaticCharge { next_proc_tick: 0 },
        ModifierKind::EnchantTotem {
            damage_pct: 100,
            cleave_pct: 0,
        },
        ModifierKind::StatBuff {
            effect: EffectId::FISSURE_SHARD_PATHING,
            buff: bota_core::Buff::EMPTY,
            undispellable: true,
        },
        ModifierKind::StatBuff {
            effect: EffectId::SLUGGER,
            buff: bota_core::Buff::EMPTY,
            undispellable: true,
        },
        ModifierKind::Control {
            control: bota_core::Control::Stun,
            effect: EffectId::FISSURE_STUN,
        },
        ModifierKind::Control {
            control: bota_core::Control::Stun,
            effect: EffectId::AFTERSHOCK_STUN,
        },
        ModifierKind::GhostShroud {
            heal_bonus_pct: 45,
            magic_resist_cut_pct: 20,
            slow_pct: 16,
            slow_radius: 700,
        },
        ModifierKind::StatBuff {
            effect: EffectId::NECROPHOS_GHOST_SHROUD_AURA,
            buff: bota_core::Buff::EMPTY,
            undispellable: false,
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
            damage_amp_bp: 10_000,
        },
        ModifierKind::Counter {
            effect: EffectId::NECROPHOS_REAPERS_SCYTHE_KILL_COUNTER,
            count: 1,
        },
        ModifierKind::SadistStack {
            regen_milli: 3500,
            stacks: 1,
        },
        ModifierKind::DeathSeekerHide,
        ModifierKind::StatBuff {
            effect: EffectId::TIDEHUNTER_GUSH,
            buff: bota_core::Buff::EMPTY,
            undispellable: false,
        },
        ModifierKind::KrakenShell {
            accumulated: 0,
            reset_at: 0,
        },
        ModifierKind::StatBuff {
            effect: EffectId::TIDEHUNTER_KRAKEN_SHELL_BOOST,
            buff: bota_core::Buff::EMPTY,
            undispellable: true,
        },
        ModifierKind::StatBuff {
            effect: EffectId::TIDEHUNTER_ANCHOR_SMASH,
            buff: bota_core::Buff::EMPTY,
            undispellable: false,
        },
        ModifierKind::RavageStun {
            damage: 275,
            damage_amp_bp: 10_000,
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
            damage_amp_bp: 10_000,
        },
        ModifierKind::ViperNethertoxin {
            min_dps: 15,
            max_dps: 35,
            attack_slow: 30,
            elapsed_ticks: 15,
            beat_ticks: 0,
            damage_amp_bp: 10_000,
        },
        ModifierKind::CorrosiveSkinSlow {
            dps: 10,
            attack_slow: 9,
            since: 1,
            damage_amp_bp: 10_000,
        },
        ModifierKind::ViperStrike {
            dps: 70,
            move_slow_pct: 60,
            attack_slow: 100,
            since: 1,
            damage_amp_bp: 10_000,
        },
        ModifierKind::ViperNoseDive,
        ModifierKind::StatBuff {
            effect: EffectId::CRYPT_SWARM_SLOW,
            buff: bota_core::Buff::EMPTY,
            undispellable: false,
        },
        ModifierKind::Control {
            control: bota_core::Control::Silence,
            effect: EffectId::DEATH_PROPHET_SILENCE,
        },
        ModifierKind::StatBuff {
            effect: EffectId::SPIRIT_SIPHON,
            buff: bota_core::Buff::EMPTY,
            undispellable: true,
        },
        ModifierKind::SpiritSiphon { attack_slow: 0 },
        ModifierKind::Exorcism { unslowable: false },
        ModifierKind::Witchcraft,
        ModifierKind::SmokeScreen {
            miss_pct: 55,
            armor_reduction: 0,
            block_targeting: false,
        },
        ModifierKind::StatBuff {
            effect: EffectId::RIKI_BLINKSTRIKE_SLOW,
            buff: bota_core::Buff::flat(&[]),
            undispellable: false,
        },
        ModifierKind::TricksOfTheTradePhase,
        ModifierKind::StatBuff {
            effect: EffectId::RIKI_TRICKS_OF_THE_TRADE_ALLY,
            buff: bota_core::Buff::flat(&[]),
            undispellable: true,
        },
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
            damage_amp_bp: 10_000,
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
        ModifierKind::StatBuff {
            effect: EffectId::SALTWATER_SHIV_DEBUFF,
            buff: bota_core::Buff::EMPTY,
            undispellable: false,
        },
        ModifierKind::StatBuff {
            effect: EffectId::SALTWATER_SHIV_BUFF,
            buff: bota_core::Buff::EMPTY,
            undispellable: true,
        },
        ModifierKind::EssenceShiftBuff { agi: 3 },
        ModifierKind::EssenceShiftDebuff,
        ModifierKind::Counter {
            effect: EffectId::ESSENCE_SHIFT_PERMANENT,
            count: 1,
        },
        ModifierKind::ShadowDance { bonus_as: 0 },
        ModifierKind::StatBuff {
            effect: EffectId::SHADOW_DANCE_PASSIVE_REGEN,
            buff: bota_core::Buff::EMPTY,
            undispellable: true,
        },
        ModifierKind::RocketBarrage {
            level: 0,
            since: 1,
            damage: 8,
            damage_amp_bp: 10_000,
        },
        ModifierKind::StatBuff {
            effect: EffectId::HOMING_MISSILE,
            buff: bota_core::Buff::EMPTY,
            undispellable: true,
        },
        ModifierKind::FlakCannon { attacks_left: 4 },
        ModifierKind::StatBuff {
            effect: EffectId::CALL_DOWN_SLOW,
            buff: bota_core::Buff::EMPTY,
            undispellable: false,
        },
        ModifierKind::Afterburner { half_ms: 2 },
        ModifierKind::StatBuff {
            effect: EffectId::PLASMA_FIELD_SLOW,
            buff: bota_core::Buff::EMPTY,
            undispellable: false,
        },
        ModifierKind::StatBuff {
            effect: EffectId::STATIC_LINK_BUFF,
            buff: bota_core::Buff::EMPTY,
            undispellable: true,
        },
        ModifierKind::StatBuff {
            effect: EffectId::STATIC_LINK_DEBUFF,
            buff: bota_core::Buff::EMPTY,
            undispellable: true,
        },
        ModifierKind::StatBuff {
            effect: EffectId::STORM_SURGE_SLOW,
            buff: bota_core::Buff::EMPTY,
            undispellable: false,
        },
        ModifierKind::EyeOfTheStorm {
            level: 0,
            interval_ticks: 21,
            next_strike_tick: 21,
            scepter: false,
        },
        ModifierKind::Counter {
            effect: EffectId::EYE_OF_THE_STORM_ARMOR,
            count: 1,
        },
        ModifierKind::UnstableCurrent,
        ModifierKind::StatBuff {
            effect: EffectId::CRYSTAL_NOVA,
            buff: bota_core::Buff::EMPTY,
            undispellable: false,
        },
        ModifierKind::Barrier {
            effect: EffectId::CRYSTAL_NOVA_BARRIER,
            kind: DamageKind::Physical,
            left: 50,
            undispellable: false,
        },
        ModifierKind::Frostbite {
            tick_damage: 25,
            beats_done: 0,
            since: 1,
            damage_amp_bp: 10_000,
        },
        ModifierKind::StatBuff {
            effect: EffectId::BRILLIANCE_AURA_EFFECT,
            buff: bota_core::Buff::EMPTY,
            undispellable: true,
        },
        ModifierKind::FreezingField {
            level: 0,
            since: 1,
            explosions_done: 0,
            scepter: false,
            damage: 130,
            damage_amp_bp: 10_000,
        },
        ModifierKind::StatBuff {
            effect: EffectId::FREEZING_FIELD_SLOW,
            buff: bota_core::Buff::EMPTY,
            undispellable: false,
        },
        ModifierKind::CrystalCloneStatue {
            radius: 425,
            frostbite_level: 0,
        },
    ];
    // What every item that lays something lays.
    every.extend(
        bota_core::ITEMS
            .iter()
            .filter(|def| !def.retired && def.on_attack.is_some())
            .map(|def| ModifierKind::Laid {
                item: def.id,
                since: 0,
                potency: bota_core::ItemPotency::FULL,
            }),
    );
    for item in bota_core::ITEMS.iter().filter(|item| !item.retired) {
        every.extend(
            item.modifiers
                .iter()
                .enumerate()
                .map(|(index, template)| template.kind(item.id, index as u8, 0, false)),
        );
    }
    for kind in &every {
        match kind {
            ModifierKind::Recovery { .. }
            | ModifierKind::Mending { .. }
            | ModifierKind::Clarity { .. }
            | ModifierKind::Fountain { .. }
            | ModifierKind::Stunned
            | ModifierKind::Shielded
            | ModifierKind::Phased
            | ModifierKind::Flying
            | ModifierKind::FountainInvulnerable
            | ModifierKind::FountainPassive
            | ModifierKind::FountainDamage { .. }
            | ModifierKind::Slowed { .. }
            | ModifierKind::Hastened { .. }
            | ModifierKind::Haste { .. }
            | ModifierKind::ArmorBroken { .. }
            | ModifierKind::MagicBroken { .. }
            | ModifierKind::Guarded { .. }
            | ModifierKind::Inspired { .. }
            | ModifierKind::Burning { .. }
            | ModifierKind::Shadowraze { .. }
            | ModifierKind::Rot { .. }
            | ModifierKind::Rotting { .. }
            | ModifierKind::Feared
            | ModifierKind::BloodGrenade { .. }
            | ModifierKind::Rooted
            | ModifierKind::Disarmed
            | ModifierKind::Broken
            | ModifierKind::BackdoorProtection
            | ModifierKind::Fortified
            | ModifierKind::TimedLife
            | ModifierKind::Illusion
            | ModifierKind::NeutralUpgrade { .. }
            | ModifierKind::FleshHeap { .. }
            | ModifierKind::Souls { .. }
            | ModifierKind::Feasting { .. }
            | ModifierKind::FeastLinger { .. }
            | ModifierKind::VisionGrant { .. }
            | ModifierKind::LampOff
            | ModifierKind::CaptureGuard
            | ModifierKind::ShrineReady
            | ModifierKind::RuneHaste
            | ModifierKind::RuneAmplifyDamage
            | ModifierKind::RuneArcane
            | ModifierKind::RuneRegeneration { .. }
            | ModifierKind::RuneInvisibility
            | ModifierKind::RuneDisguise
            | ModifierKind::RuneShield { .. }
            | ModifierKind::BottleRegeneration { .. }
            | ModifierKind::EnchantTotem { .. }
            | ModifierKind::Laid { .. }
            | ModifierKind::Ethereal { .. }
            | ModifierKind::TwinGateActive
            | ModifierKind::HookFollowthrough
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
            | ModifierKind::SpellImmunity
            | ModifierKind::StatBuff { .. }
            | ModifierKind::Barrier { .. }
            | ModifierKind::Counter { .. }
            | ModifierKind::WrathOfGod
            | ModifierKind::StormboltHide
            | ModifierKind::Hexed { .. }
            | ModifierKind::EarthSpikeStun { .. }
            | ModifierKind::ManaDrain { .. }
            | ModifierKind::ManaDrainImmunity { .. }
            | ModifierKind::FingerOfDeathDelay { .. }
            | ModifierKind::FingerOfDeathGrace
            | ModifierKind::FingerPunch { .. }
            | ModifierKind::ShadowStrike { .. }
            | ModifierKind::SonicWaveDamage { .. }
            | ModifierKind::SonicWaveKnockback { .. }
            | ModifierKind::Succubus
            | ModifierKind::Taunted { .. }
            | ModifierKind::BattleHunger { .. }
            | ModifierKind::CounterHelix { .. }
            | ModifierKind::CounterHelixDamageReduction { .. }
            | ModifierKind::OneManArmy { .. }
            | ModifierKind::VoodooRestorationAura { .. }
            | ModifierKind::VoodooRestorationHeal { .. }
            | ModifierKind::Maledict { .. }
            | ModifierKind::VoodooSwitcheroo
            | ModifierKind::GrisGrisCounter { .. }
            | ModifierKind::DesolatorSouls { .. }
            | ModifierKind::LaidMagicResist { .. }
            | ModifierKind::PurgeSlow { .. }
            | ModifierKind::SuppressBuff { .. }
            | ModifierKind::SwiftBlink { .. }
            | ModifierKind::OverwhelmingBlink { .. }
            | ModifierKind::HurricanePikeRange { .. }
            | ModifierKind::Cyclone { .. }
            | ModifierKind::SpellBlock
            | ModifierKind::EchoShell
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
            | ModifierKind::MantaPhase
            | ModifierKind::UnholyStrength { .. }
            | ModifierKind::ComboBreaker
            | ModifierKind::Dominated { .. }
            | ModifierKind::MeteorBurn { .. }
            | ModifierKind::StarforgeFrostfireBurn { .. }
            | ModifierKind::StaticCharge { .. }
            | ModifierKind::GhostShroud { .. }
            | ModifierKind::HeartstopperAura { .. }
            | ModifierKind::ReapersScythe { .. }
            | ModifierKind::SadistStack { .. }
            | ModifierKind::DeathSeekerHide
            | ModifierKind::KrakenShell { .. }
            | ModifierKind::RavageStun { .. }
            | ModifierKind::DeadInTheWater { .. }
            | ModifierKind::ViperPoisonAttack { .. }
            | ModifierKind::ViperNethertoxin { .. }
            | ModifierKind::CorrosiveSkinSlow { .. }
            | ModifierKind::ViperStrike { .. }
            | ModifierKind::ViperNoseDive
            | ModifierKind::Witchcraft
            | ModifierKind::SpiritSiphon { .. }
            | ModifierKind::Exorcism { .. }
            | ModifierKind::SmokeScreen { .. }
            | ModifierKind::TricksOfTheTradePhase
            | ModifierKind::CloakAndDagger { .. }
            | ModifierKind::RikiInnateBackstab
            | ModifierKind::DarkPact { .. }
            | ModifierKind::Pounce { .. }
            | ModifierKind::PounceLeash { .. }
            | ModifierKind::EssenceShiftBuff { .. }
            | ModifierKind::EssenceShiftDebuff
            | ModifierKind::ShadowDance { .. }
            | ModifierKind::RocketBarrage { .. }
            | ModifierKind::FlakCannon { .. }
            | ModifierKind::Afterburner { .. }
            | ModifierKind::UnstableCurrent
            | ModifierKind::EyeOfTheStorm { .. }
            | ModifierKind::Frostbite { .. }
            | ModifierKind::FreezingField { .. }
            | ModifierKind::CrystalCloneStatue { .. }
            | ModifierKind::SilverEdgeBreak => {}
        }
    }
    every
}

// Expected modifier identities, independent of the effect table under test.
const MODIFIER_KEYS: &[(&str, &str)] = &[
    ("Haste", "bota_haste"),
    ("Mending", "modifier_flask_healing"),
    ("Clarity", "modifier_clarity_potion"),
    ("Fountain", "modifier_fountain_aura_buff"),
    ("Stunned", "modifier_stunned"),
    ("Slowed", "bota_slowed"),
    ("Burning", "bota_burning"),
    ("Hastened", "modifier_courier_burst"),
    ("Shielded", "modifier_courier_shield"),
    ("Phased", "modifier_item_phase_boots_active"),
    ("FleshHeap", "modifier_pudge_innate_graft_flesh"),
    ("Souls", "modifier_nevermore_necromastery"),
    ("ArmorBroken", "modifier_nevermore_presence"),
    ("Guarded", "modifier_tower_armor_bonus"),
    ("Inspired", "modifier_flagbearer_creep_aura_effect"),
    ("Shadowraze", "modifier_nevermore_shadowraze_debuff"),
    ("Rot", "modifier_pudge_rot"),
    ("Feared", "modifier_nevermore_requiem_fear"),
    ("MagicBroken", "modifier_nevermore_requiem_slow"),
    ("Feasting", "modifier_nevermore_frenzy"),
    ("FeastLinger", "modifier_nevermore_feast_of_souls_linger"),
    ("BloodGrenade", "modifier_item_blood_grenade_debuff"),
    ("Rooted", "modifier_rooted"),
    ("Disarmed", "modifier_disarmed"),
    ("Broken", "modifier_break"),
    ("StealWeapon", "modifier_kobold_disarm"),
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
    ("ShrineReady", "bota_shrine_ready"),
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
    ("VoodooSwitcheroo", "modifier_witchdoctor_voodoo_switcheroo"),
    ("GrisGrisCounter", "modifier_item_grisgris_counter"),
    ("DesolatorSouls", "modifier_item_desolator_soul_stealer"),
    ("PurgeSlow", "modifier_item_diffusal_blade_slow"),
    ("SuppressBuff", "modifier_item_disperser_movespeed_buff"),
    ("SwiftBlink", "modifier_item_swift_blink_buff"),
    (
        "OverwhelmingBlink",
        "modifier_item_overwhelming_blink_debuff",
    ),
    ("HurricanePikeRange", "modifier_item_hurricane_pike_range"),
    ("EchoShell", "modifier_item_lotus_orb_active"),
    ("DustRevealed", "modifier_item_dustofappearance"),
    ("SmokeOfDeceit", "modifier_smoke_of_deceit"),
    ("CaduceusHaste", "modifier_item_caduceus_haste"),
    ("EchoSabreSlow", "modifier_echo_sabre_debuff"),
    ("BloodslingerDebuff", "modifier_item_bloodslinger_debuff"),
    (
        "ConsecratedBarrier",
        "modifier_item_consecrated_wraps_barrier",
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
    ("DeathSeekerHide", "modifier_necrolyte_death_seeker"),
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
    ("EssenceShiftBuff", "modifier_slark_essence_shift_buff"),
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
];

/// A value's variant name, as its `Debug` spells it.
fn variant_key(value: &impl std::fmt::Debug) -> String {
    let variant: String = format!("{value:?}")
        .chars()
        .take_while(char::is_ascii_alphanumeric)
        .collect();
    MODIFIER_KEYS
        .iter()
        .find(|(known, _)| *known == variant)
        .unwrap_or_else(|| panic!("unmapped modifier variant {variant}"))
        .1
        .to_owned()
}

#[test]
fn every_effect_is_shown_under_its_registered_id() {
    // The enemies in a rot wear the effect its owner does: Dota's one
    // modifier_pudge_rot. Hasted movement shows as the haste it is.
    let mut shown: Vec<(u16, String)> = every_modifier()
        .iter()
        .map(|kind| match kind {
            ModifierKind::Journey { .. }
            | ModifierKind::DelayedSpell { .. }
            | ModifierKind::AuraEmitter { .. }
            | ModifierKind::Control { .. }
            | ModifierKind::ItemBuff { .. }
            | ModifierKind::SpellImmunity
            | ModifierKind::SpellBlock => (
                kind.effect_id().0,
                effect_def(kind.effect_id())
                    .expect("registered")
                    .key
                    .to_owned(),
            ),
            ModifierKind::BonusArmor { effect, .. }
            | ModifierKind::StatBuff { effect, .. }
            | ModifierKind::Barrier { effect, .. }
            | ModifierKind::Counter { effect, .. }
            | ModifierKind::Cyclone { effect, .. }
            | ModifierKind::ItemInvis { effect, .. }
            | ModifierKind::CaduceusSlow { effect, .. }
            | ModifierKind::SoulHeal { effect, .. }
            | ModifierKind::SoulDamage { effect, .. }
            | ModifierKind::HealAmpBuff { effect, .. } => (
                effect.0,
                effect_def(*effect).expect("registered").key.to_owned(),
            ),
            ModifierKind::Rotting { .. } => (kind.effect_id().0, "modifier_pudge_rot".to_string()),
            ModifierKind::Haste { .. } => {
                (kind.effect_id().0, "modifier_courier_burst".to_string())
            }
            // What an item lays shows under the effect its row names.
            ModifierKind::Laid { .. } | ModifierKind::LaidMagicResist { .. } => (
                kind.effect_id().0,
                effect_def(kind.effect_id())
                    .expect("a laid effect is live")
                    .key
                    .to_string(),
            ),
            _ => (kind.effect_id().0, variant_key(kind)),
        })
        .collect();
    shown.push((EffectId::FORTIFIED.0, "modifier_fountain_glyph".to_string()));
    shown.push((EffectId::ILLUSION.0, "modifier_illusion".to_string()));
    shown.push((
        EffectId::ENCHANT_TOTEM_LEAP.0,
        "modifier_earthshaker_enchant_totem_leap".to_string(),
    ));
    for entry in NEUTRAL_ABILITIES {
        let Some(effect) = spell_effect(entry.ability) else {
            continue;
        };
        let def = effect_def(effect).expect("a spell's effect is live");
        shown.push((effect.0, def.key.to_string()));
    }
    for entry in NEUTRAL_ABILITIES {
        let mut ids = Vec::new();
        if let bota_core::Spell::Cast {
            act: bota_core::Act::Grab(spec),
            ..
        } = *entry.ability.spell()
        {
            ids.extend([spec.grabbed_effect, spec.thrown_effect]);
        }
        if let Some(policy) = bota_core::migration_of(entry.ability) {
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
    for entry in registry.iter().filter(|entry| !entry.retired) {
        assert!(
            shown.iter().any(|(id, _)| *id == entry.id),
            "effect {} {} is live but nothing shows it",
            entry.id,
            entry.name
        );
    }
}
