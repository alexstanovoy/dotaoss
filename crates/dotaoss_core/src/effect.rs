//! Every timed effect a unit may show on the wire, and how a client treats
//! it.

use dotaoss_proto::{EffectId, Team};

use crate::{State, StateRow, TickSchedule, heroes::REGISTERED_HEROES};

/// How newly applied instances of an effect interact with existing active instances on a target.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StackPolicy {
    /// New instance replaces any existing instance of the same effect/kind.
    #[default]
    Replace,
    /// New instance replaces only an existing instance from the same source.
    PerSource,
    /// Every instance coexists independently with its own duration.
    Multiple,
    /// Each source lays its own, and so does each of its abilities and items. Of one of these the
    /// instance that lasts longest holds: a new one replaces what it outlasts, and stays beside
    /// what outlasts it.
    PerInflictor,
    /// Replaces any active instance belonging to the same lockout family id.
    LockoutFamily(u8),
    /// Existing kit call sites still choose the policy for these effects.
    Legacy,
}

/// Which dispels take an effect off its wearer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DispelClass {
    /// None does.
    Never,
    /// Every dispel does.
    Basic,
    /// Only a strong dispel does.
    Strong,
}

/// Whether debuff immunity holds off a harmful effect: one that is held off does nothing until the
/// immunity ends, and its time runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImmunityPolicy {
    /// It is held off unless the ability or item that laid it pierces debuff immunity.
    AsInflictor,
    /// It works through debuff immunity, whatever laid it.
    Pierces,
    /// It is held off, though the ability or item that laid it pierces debuff immunity, and though an
    /// ally laid it.
    HeldOff,
    /// Only the states it puts its wearer in are held off: what it does to stats goes on.
    StatesHeldOff,
}

/// What happens to an existing effect when its wearer is broken.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BreakPolicy {
    /// Break gates the passive trigger. Already applied effects keep working.
    #[default]
    GateTrigger,
    /// The effect stays on the wearer but contributes nothing during Break.
    SuppressEffect,
}

/// Which team can learn that a visible unit wears an effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectAudience {
    Public,
    WearerSide,
    CasterSide,
    WearerOrCasterSide,
}

impl EffectAudience {
    pub fn includes(
        self,
        viewer: Team,
        wearer: Option<Team>,
        caster: impl FnOnce() -> Option<Team>,
    ) -> bool {
        match self {
            Self::Public => true,
            Self::WearerSide => wearer == Some(viewer),
            Self::CasterSide => caster() == Some(viewer),
            Self::WearerOrCasterSide => wearer == Some(viewer) || caster() == Some(viewer),
        }
    }
}

pub mod resist;

/// How status resistance and debuff amplification treat the duration of an effect.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Resist {
    /// The target's status resistance and the caster's debuff amplification scale it.
    #[default]
    Scaled,
    /// It lasts as long as it was given: a countdown that fires a resisted effect later, a lifetime Dota fixes, or a
    /// pulse carrier whose beats are resisted one by one as they fire.
    Fixed,
}

/// One entry of the effect list.
#[derive(Clone, Copy, Debug)]
pub struct EffectDef {
    /// The id it answers to on the wire, which [`EFFECTS`] places it at.
    pub id: EffectId,
    /// Dota's internal name of the modifier it is, its line of the id
    /// registry; a `bota_` key for one Dota has no modifier for.
    pub key: &'static str,
    /// Whether it hurts whoever wears it: a debuff, apart from the buffs.
    pub harmful: bool,
    /// Whether the id is out of use for good: kept so that no other effect
    /// takes its number.
    pub retired: bool,
    /// Whether a basic dispel takes it off.
    pub dispellable: bool,
    /// Additional eligibility for strong dispels; basic dispels are always strong-dispellable.
    pub strong_dispellable: bool,
    /// Whether a hero keeps it through death, as Dota keeps a modifier that is
    /// not removed on death: what it has gathered.
    pub kept_through_death: bool,
    /// Whether an illusion spawned from a wearer inherits this modifier (e.g. Armlet Unholy Strength).
    pub inherited_by_illusions: bool,
    /// Whether no client is ever told of it, as Dota hides a modifier: its
    /// worth shows only in the stats of whatever wears it.
    pub hidden: bool,
    /// Independent lifetimes for each aura or world source.
    pub per_source: bool,
    /// Declarative stacking policy on re-application.
    pub stack: StackPolicy,
    pub immunity: ImmunityPolicy,
    pub tick_schedule: TickSchedule,
    pub break_policy: BreakPolicy,
    /// How status resistance, debuff amplification and buff duration amplification treat its duration.
    pub resist: Resist,
    /// Whether its allegiance (Friendly vs Hostile) is derived from caster-vs-target relation.
    pub dynamic_allegiance: bool,
    pub audience: EffectAudience,
    /// Flying vision around an enemy wearer for the caster's team, in world units.
    pub caster_vision: u16,
    /// Whether the caster's team detects the wearer through invisibility.
    pub true_sight_target: bool,
    /// Whether whatever wears it is gone when it runs out, as Dota's
    /// `modifier_kill` and `modifier_illusion` end their units.
    pub ends_its_wearer: bool,
    /// Whether another side is told of it only while it sees where its
    /// wearer stands: what a building both sides always know of shows
    /// through the fog, but not this, as Dota draws a particle in the fog
    /// only for whoever sees its spot.
    pub sighted_only: bool,
    /// Whether periodic damage ticks from this effect carry `NO_CANCEL`
    /// (do not mute Blink Dagger or cancel breakable consumables).
    pub no_cancel: bool,
    /// How it changes the stats of whatever wears it ([`crate::effect_stat`]).
    pub stat: Option<crate::StatTable>,
    /// The states it holds on whatever wears it, as Dota's modifier declares them.
    pub states: StateRow,
}

impl EffectDef {
    pub(crate) const fn with_stack_policy(mut self, policy: StackPolicy) -> Self {
        self.stack = policy;
        self
    }

    pub(crate) const fn with_immunity(mut self, policy: ImmunityPolicy) -> Self {
        self.immunity = policy;
        self
    }

    pub(crate) const fn with_tick_schedule(mut self, schedule: TickSchedule) -> Self {
        self.tick_schedule = schedule;
        self
    }

    pub(crate) const fn with_break_policy(mut self, policy: BreakPolicy) -> Self {
        self.break_policy = policy;
        self
    }

    pub(crate) const fn with_caster_sight(mut self, radius: u16, detect_target: bool) -> Self {
        self.caster_vision = radius;
        self.true_sight_target = detect_target;
        self
    }

    pub(crate) const fn with_no_cancel(mut self) -> Self {
        self.no_cancel = true;
        self
    }

    pub(crate) const fn with_stat(mut self, table: crate::StatTable) -> Self {
        self.stat = Some(table);
        self
    }

    pub(crate) const fn with_states(mut self, row: StateRow) -> Self {
        self.states = row;
        self
    }

    /// Its duration is never scaled, whatever resistance or amplification its wearer or caster has.
    pub(crate) const fn with_fixed_duration(mut self) -> Self {
        self.resist = Resist::Fixed;
        self
    }

    /// Which dispels take it off.
    pub const fn dispel_class(&self) -> DispelClass {
        if self.dispellable {
            DispelClass::Basic
        } else if self.strong_dispellable {
            DispelClass::Strong
        } else {
            DispelClass::Never
        }
    }

    /// Effective stacking policy, folding legacy `per_source: true` into [`StackPolicy::PerSource`].
    pub const fn stack_policy(&self) -> StackPolicy {
        match self.stack {
            StackPolicy::Replace | StackPolicy::Legacy if self.per_source => StackPolicy::PerSource,
            StackPolicy::Legacy => StackPolicy::Replace,
            other => other,
        }
    }
}

/// An effect of which nothing is said but what every row must say. The constructors below name the
/// usual answers; a row that departs from its constructor says so.
const fn effect(
    id: u16,
    key: &'static str,
    harmful: bool,
    dispel: DispelClass,
    immunity: ImmunityPolicy,
    stack: StackPolicy,
) -> EffectDef {
    EffectDef {
        id: EffectId(id),
        key,
        harmful,
        retired: false,
        dispellable: matches!(dispel, DispelClass::Basic),
        strong_dispellable: matches!(dispel, DispelClass::Strong),
        kept_through_death: false,
        inherited_by_illusions: false,
        hidden: false,
        per_source: false,
        stack,
        immunity,
        tick_schedule: TickSchedule::AfterInterval,
        break_policy: BreakPolicy::GateTrigger,
        resist: Resist::Scaled,
        dynamic_allegiance: false,
        audience: EffectAudience::Public,
        caster_vision: 0,
        true_sight_target: false,
        ends_its_wearer: false,
        sighted_only: false,
        no_cancel: false,
        stat: None,
        states: StateRow::NONE,
    }
}

/// A buff no dispel takes off.
pub(crate) const fn buff(id: u16, key: &'static str) -> EffectDef {
    effect(
        id,
        key,
        false,
        DispelClass::Never,
        ImmunityPolicy::AsInflictor,
        StackPolicy::Legacy,
    )
}

/// A buff a basic dispel takes off.
pub(crate) const fn fleeting(id: u16, key: &'static str) -> EffectDef {
    effect(
        id,
        key,
        false,
        DispelClass::Basic,
        ImmunityPolicy::AsInflictor,
        StackPolicy::Legacy,
    )
}

/// A debuff no dispel takes off.
pub(crate) const fn debuff(id: u16, key: &'static str) -> EffectDef {
    effect(
        id,
        key,
        true,
        DispelClass::Never,
        ImmunityPolicy::AsInflictor,
        StackPolicy::Legacy,
    )
}

/// A debuff a basic dispel takes off.
pub(crate) const fn dispellable_debuff(id: u16, key: &'static str) -> EffectDef {
    effect(
        id,
        key,
        true,
        DispelClass::Basic,
        ImmunityPolicy::AsInflictor,
        StackPolicy::Legacy,
    )
}

/// A debuff only a strong dispel takes off.
pub(crate) const fn strong_debuff(id: u16, key: &'static str) -> EffectDef {
    effect(
        id,
        key,
        true,
        DispelClass::Strong,
        ImmunityPolicy::AsInflictor,
        StackPolicy::Legacy,
    )
}

/// A control that many abilities and items lay alike, as Dota's `modifier_stunned`: a short one
/// never ends a longer one early.
const fn shared_control(id: u16, key: &'static str, dispel: DispelClass) -> EffectDef {
    effect(
        id,
        key,
        true,
        dispel,
        ImmunityPolicy::AsInflictor,
        StackPolicy::PerInflictor,
    )
}

/// A count of what a hero has gathered, kept through its deaths.
pub(crate) const fn gathered(id: u16, key: &'static str) -> EffectDef {
    EffectDef {
        kept_through_death: true,
        ..buff(id, key)
    }
}

/// A modifier no client is told of.
pub(crate) const fn hidden(id: u16, key: &'static str) -> EffectDef {
    EffectDef {
        hidden: true,
        ..buff(id, key)
    }
}

/// Non-hero effects (items, runes, creeps, neutrals, buildings, shared controls).
/// Hero effects live in each hero's `HeroEntry::effects`.
const COMMON_EFFECT_ROWS: &[EffectDef] = &[
    EffectDef {
        retired: true,
        ..buff(0, "bota_haste")
    },
    fleeting(1, "modifier_flask_healing"),
    fleeting(2, "modifier_clarity_potion"),
    buff(3, "modifier_fountain_aura_buff"),
    shared_control(4, "modifier_stunned", DispelClass::Strong)
        .with_states(StateRow::always(State::STUNNED)),
    // Retired: no Dota modifier is a slow in general; each slow is its source's own.
    EffectDef {
        retired: true,
        ..dispellable_debuff(5, "bota_slowed")
    },
    // Retired: the burn of the Ice Shaman's bomb is Dota's `modifier_ice_shaman_incendiary_bomb`.
    EffectDef {
        retired: true,
        ..debuff(6, "bota_burning")
    },
    fleeting(7, "modifier_courier_burst"),
    buff(8, "modifier_courier_shield"),
    buff(9, "modifier_item_phase_boots_active").with_stat(crate::item_stats::phase_boots_active),
    buff(13, "modifier_tower_armor_bonus"),
    buff(14, "modifier_flagbearer_creep_aura_effect"),
    dispellable_debuff(21, "modifier_item_blood_grenade_debuff")
        .with_stat(crate::item_stats::blood_grenade)
        .with_tick_schedule(TickSchedule::ImmediateAndFinal),
    shared_control(22, "modifier_rooted", DispelClass::Basic)
        .with_states(StateRow::always(State::ROOTED)),
    shared_control(23, "modifier_disarmed", DispelClass::Basic)
        .with_states(StateRow::always(State::DISARMED)),
    shared_control(24, "modifier_break", DispelClass::Basic)
        .with_states(StateRow::always(State::BROKEN)),
    debuff(25, "modifier_kobold_disarm"),
    buff(26, "modifier_kobold_taskmaster_speed_aura_bonus"),
    dispellable_debuff(27, "modifier_gnoll_assassin_envenomed_weapon_poison"),
    dispellable_debuff(28, "modifier_ghost_frost_attack_slow"),
    buff(29, "modifier_mudgolem_cloak_aura_bonus"),
    dispellable_debuff(30, "modifier_giant_wolf_intimidate"),
    buff(31, "modifier_alpha_wolf_command_aura_bonus"),
    buff(32, "modifier_forest_troll_high_priest_mana_aura_bonus"),
    buff(33, "modifier_satyr_hellcaller_unholy_aura_bonus"),
    debuff(34, "modifier_mud_golem_rock_destroy"),
    buff(35, "modifier_centaur_khan_endurance_aura_bonus"),
    fleeting(36, "modifier_furbolg_enrage_attack_speed"),
    dispellable_debuff(37, "modifier_polar_furbolg_ursa_warrior_thunder_clap"),
    fleeting(38, "modifier_furbolg_enrage_damage"),
    buff(39, "modifier_enraged_wildkin_toughness_aura_bonus"),
    debuff(40, "modifier_black_drake_magic_amplification"),
    buff(41, "modifier_black_dragon_dragonhide_aura_bonus"),
    debuff(42, "modifier_ancient_rock_golem_weakening"),
    buff(43, "modifier_granite_golem_hp_aura_bonus"),
    buff(44, "modifier_big_thunder_lizard_wardrums_aura"),
    debuff(45, "modifier_big_thunder_lizard_slam"),
    fleeting(46, "modifier_big_thunder_lizard_frenzy"),
    buff(47, "modifier_frostbitten_golem_time_warp_aura_bonus"),
    buff(48, "modifier_spawnlord_aura_bonus"),
    dispellable_debuff(49, "modifier_spawnlord_master_stomp"),
    dispellable_debuff(50, "modifier_spawnlord_master_freeze_root"),
    buff(51, "modifier_frogmen_riverborn_aura_bonus"),
    buff(52, "modifier_hill_troll_rally"),
    debuff(53, "modifier_tornado_tempest_debuff"),
    fleeting(54, "modifier_frogmen_water_bubble"),
    dispellable_debuff(55, "modifier_satyr_trickster_purge"),
    EffectDef {
        per_source: true,
        ..buff(56, "modifier_fountain_glyph")
    },
    buff(59, "modifier_backdoor_protection_active"),
    EffectDef {
        audience: EffectAudience::WearerSide,
        ends_its_wearer: true,
        ..buff(60, "modifier_illusion")
    },
    EffectDef {
        ends_its_wearer: true,
        ..buff(61, "modifier_kill")
    },
    hidden(62, "modifier_neutral_upgrade"),
    buff(63, "modifier_courier_flying").with_states(StateRow::always(
        State::FLYING_MOVEMENT.union(State::FLYING_VISION),
    )),
    // The protection of a hero respawned in its fountain: it can neither be hurt nor swing, nor be attacked.
    buff(64, "modifier_fountain_invulnerability").with_states(StateRow::always(
        State::INVULNERABLE
            .union(State::DISARMED)
            .union(State::ETHEREAL),
    )),
    hidden(65, "modifier_fountain_passive"),
    EffectDef {
        resist: Resist::Fixed,
        ..debuff(66, "modifier_fountain_fury_swipes_damage_increase")
            .with_immunity(ImmunityPolicy::Pierces)
    },
    EffectDef {
        sighted_only: true,
        ..buff(67, "modifier_lamp_on")
    },
    EffectDef {
        sighted_only: true,
        ..buff(68, "modifier_lamp_off")
    },
    buff(69, "modifier_watch_tower_invulnerable"),
    // Retired: a Shrine holding its experience wears Dota's `modifier_xp_fountain_aura`.
    EffectDef {
        retired: true,
        ..buff(70, "bota_shrine_ready")
    },
    fleeting(71, "modifier_rune_haste"),
    fleeting(72, "modifier_rune_doubledamage"),
    fleeting(73, "modifier_rune_arcane"),
    EffectDef {
        stack: StackPolicy::Multiple,
        ..fleeting(74, "modifier_rune_regen")
    },
    fleeting(75, "modifier_rune_invis"),
    fleeting(76, "modifier_rune_shield"),
    buff(77, "modifier_bottle_regeneration"),
    dispellable_debuff(78, "modifier_blight_stone_buff"),
    dispellable_debuff(79, "modifier_item_orb_of_venom_slow"),
    dispellable_debuff(80, "modifier_orb_of_frost_debuff"),
    fleeting(81, "modifier_aegis_regen"),
    buff(82, "modifier_roshan_devotion"),
    hidden(83, "modifier_roshan_inherent_buffs"),
    hidden(84, "modifier_roshan_devotion_aura"),
    hidden(85, "modifier_roshan_spell_block"),
    dispellable_debuff(86, "modifier_roshan_slam"),
    shared_control(87, "modifier_bashed", DispelClass::Strong),
    hidden(88, "modifier_roshan_revengeroar_windup"),
    hidden(89, "modifier_roshan_revengeroar_aura"),
    debuff(90, "modifier_roshan_revengeroar_disarm"),
    debuff(91, "modifier_roshan_revengeroar"),
    shared_control(92, "modifier_silence", DispelClass::Basic)
        .with_states(StateRow::always(State::SILENCED)),
    debuff(93, "modifier_roshan_grab"),
    debuff(94, "modifier_roshan_grab_thrown"),
    buff(95, "modifier_roshan_moving"),
    debuff(96, "modifier_knockback"),
    EffectDef {
        per_source: true,
        ..hidden(97, "modifier_roshan_moving_knockback_timeout")
    },
    EffectDef {
        dynamic_allegiance: true,
        ..fleeting(98, "modifier_ghost_state")
    },
    // Both gates glow while a warp is channelled through either [Liquipedia
    // and the Dota 2 Wiki, Twin Gate: "the other Twin Gate plays its
    // channeling animation and channeling sounds as well"]; each glow is seen
    // by whoever sees that gate: "Twin Gates are always visible through the
    // Fog of War, though enemies cannot see when a Twin Gate gets used without
    // having vision over them" [Liquipedia, Buildings/Neutral Buildings]. A
    // side watching the exit sees it glow, not who channels.
    EffectDef {
        sighted_only: true,
        ..buff(99, "modifier_twin_gate_fx")
    },
    buff(101, "modifier_item_headdress_aura"),
    buff(102, "modifier_item_ring_of_basilius_aura"),
    buff(103, "modifier_item_buckler_effect"),
    buff(104, "modifier_item_mekansm_aura"),
    buff(105, "modifier_item_mekansm_noheal"),
    buff(106, "modifier_item_ancient_janggo_aura"),
    EffectDef {
        per_source: true,
        dispellable: true,
        ..buff(107, "modifier_item_ancient_janggo_active")
    },
    buff(108, "modifier_item_pipe_aura"),
    fleeting(109, "modifier_item_pipe_barrier"),
    buff(110, "modifier_item_pipe_debuff"),
    buff(111, "modifier_item_guardian_greaves_aura"),
    hidden(112, "modifier_item_guardian_greaves_bonus"),
    buff(113, "modifier_item_assault_positive_armor"),
    debuff(114, "modifier_item_assault_negative_armor"),
    buff(115, "modifier_item_vladmir_aura"),
    debuff(116, "modifier_item_radiance_debuff"),
    debuff(117, "modifier_item_shivas_guard_aura"),
    dispellable_debuff(118, "modifier_item_shivas_guard_blast"),
    buff(119, "modifier_item_boots_of_bearing_aura"),
    EffectDef {
        per_source: true,
        dispellable: true,
        ..buff(120, "modifier_item_boots_of_bearing_active")
    },
    EffectDef {
        retired: true,
        ..buff(121, "modifier_item_boots_of_bearing_active_bonus")
    },
    // Retired: the spell immunity a cheat grants is Dota's `modifier_black_king_bar_immune`.
    EffectDef {
        retired: true,
        ..hidden(122, "bota_spell_immunity")
    },
    debuff(123, "modifier_item_crellas_crozier_debuff"),
    buff(124, "modifier_item_crellas_crozier_active"),
    dispellable_debuff(125, "modifier_item_crellas_crozier_movespeed_debuff"),
    fleeting(126, "modifier_item_crellas_crozier_movespeed_buff"),
    dispellable_debuff(127, "modifier_odobenus_blight_debuff"),
    debuff(128, "modifier_eimermole_miners"),
    debuff(129, "modifier_ogre_seal_pup_disapproval"),
    dispellable_debuff(130, "modifier_eimermole_miners_slam_slow"),
    dispellable_debuff(131, "modifier_warpine_raider_seed_shot_slow"),
    dispellable_debuff(132, "modifier_ogre_seal_flop_slow"),
    EffectDef {
        audience: EffectAudience::WearerSide,
        ..buff(133, "modifier_smoke_of_deceit")
    }
    .with_states(StateRow::always(
        State::INVISIBLE.union(State::TRUESIGHT_IMMUNE),
    )),
    buff(134, "modifier_item_kobold_cup"),
    fleeting(135, "modifier_item_ash_legion_shield"),
    EffectDef {
        retired: true,
        ..debuff(136, "bota_item_ash_legion_shield_slow")
    },
    dispellable_debuff(171, "modifier_item_orb_of_corrosion_debuff"),
    buff(172, "modifier_item_satanic_unholy"),
    EffectDef {
        resist: Resist::Fixed,
        ..buff(
            crate::ITEM_DEBUFF_IMMUNITY_EFFECT.0,
            "modifier_black_king_bar_immune",
        )
    }
    .with_states(StateRow::always(
        State::DEBUFF_IMMUNE.union(State::MAGIC_IMMUNE),
    )),
    buff(174, "modifier_item_blade_mail_reflect"),
    buff(175, "modifier_item_bloodstone_active"),
    debuff(176, "modifier_item_bloodstone_aura"),
    buff(177, "modifier_item_ristuls_devotion_aura"),
    dispellable_debuff(178, "modifier_item_veil_of_discord_debuff"),
    fleeting(179, "modifier_item_mask_of_madness_berserk"),
    fleeting(180, "modifier_item_crimson_guard_extra"),
    buff(181, "modifier_item_crimson_guard_nostack"),
    fleeting(182, "modifier_item_pavise_shield"),
    fleeting(183, "modifier_item_solar_crest_armor_addition"),
    strong_debuff(184, "modifier_heavens_halberd_debuff"),
    dispellable_debuff(185, "modifier_rod_of_atos_debuff"),
    strong_debuff(crate::SCYTHE_HEX_EFFECT.0, "modifier_sheepstick_debuff"),
    strong_debuff(187, "modifier_abyssal_blade_stun"),
    dispellable_debuff(188, "modifier_orchid_malevolence_debuff"),
    dispellable_debuff(189, "modifier_bloodthorn_debuff"),
    dispellable_debuff(190, "modifier_item_ethereal_blade_slow"),
    debuff(191, "modifier_item_nullifier_mute"),
    buff(192, "modifier_item_soul_ring_buff").with_stack_policy(StackPolicy::Multiple),
    debuff(193, "modifier_item_skadi_slow"),
    dispellable_debuff(194, "modifier_desolator_buff"),
    gathered(195, "modifier_item_desolator_soul_stealer"),
    dispellable_debuff(196, "modifier_item_mage_slayer_debuff"),
    dispellable_debuff(197, "modifier_item_witch_blade_slow"),
    dispellable_debuff(198, "modifier_item_devastator_slow"),
    dispellable_debuff(199, "modifier_item_devastator_reduce_magic_resistance"),
    dispellable_debuff(200, "modifier_item_hydras_breath_poison"),
    dispellable_debuff(201, "modifier_item_diffusal_blade_slow"),
    fleeting(202, "modifier_item_disperser_movespeed_buff"),
    dispellable_debuff(203, "modifier_echo_sabre_debuff")
        .with_stat(crate::item_stats::echo_sabre_slow),
    fleeting(204, "modifier_item_swift_blink_buff"),
    dispellable_debuff(205, "modifier_item_overwhelming_blink_debuff")
        .with_stat(crate::item_stats::overwhelming_blink),
    fleeting(206, "modifier_item_hurricane_pike_range"),
    EffectDef {
        dynamic_allegiance: true,
        resist: Resist::Fixed,
        ..fleeting(207, "modifier_eul_cyclone")
    },
    EffectDef {
        dynamic_allegiance: true,
        resist: Resist::Fixed,
        ..fleeting(208, "modifier_wind_waker")
    },
    buff(209, "modifier_item_sphere_target"),
    buff(210, "modifier_item_lotus_orb_active"),
    fleeting(211, "modifier_item_shadow_amulet_fade"),
    fleeting(212, "modifier_item_glimmer_cape_fade"),
    buff(213, "modifier_item_invisibility_edge_windwalk"),
    // Silver Edge phases its user from the start of the fade; Shadow Blade only once it hides.
    buff(214, "modifier_item_silver_edge_windwalk").with_states(StateRow::always(State::PHASED)),
    EffectDef {
        resist: Resist::Fixed,
        ..dispellable_debuff(215, "modifier_item_dustofappearance")
            .with_stat(crate::item_stats::dust_of_appearance)
    },
    dispellable_debuff(216, "modifier_item_caduceus_slow")
        .with_stat(crate::item_stats::caduceus_slow),
    fleeting(217, "modifier_item_caduceus_haste").with_stat(crate::item_stats::caduceus_haste),
    fleeting(218, "modifier_item_urn_heal"),
    dispellable_debuff(219, "modifier_item_urn_damage"),
    fleeting(220, "modifier_item_spirit_vessel_heal"),
    dispellable_debuff(221, "modifier_item_spirit_vessel_damage"),
    fleeting(222, "modifier_item_holy_locket_buff"),
    dispellable_debuff(223, "modifier_item_phylactery_slow")
        .with_stat(crate::item_stats::phylactery_slow),
    dispellable_debuff(224, "modifier_item_bloodslinger_debuff")
        .with_stat(crate::item_stats::bloodslinger)
        .with_tick_schedule(TickSchedule::ImmediateAndFinal),
    fleeting(225, "modifier_item_essence_distiller_heal"),
    dispellable_debuff(226, "modifier_item_essence_distiller_damage").with_caster_sight(200, true),
    fleeting(227, "modifier_item_consecrated_wraps_barrier"),
    // The split: the caster leaves the world for a moment, stunned, and comes back among its images.
    buff(228, "modifier_manta_phase").with_states(StateRow::always(
        State::STUNNED
            .union(State::INVULNERABLE)
            .union(State::OUT_OF_GAME)
            .union(State::HIDDEN_BODY)
            .union(State::CONCEALED)
            .union(State::TRUESIGHT_IMMUNE)
            .union(State::PHASED),
    )),
    EffectDef {
        inherited_by_illusions: true,
        ..buff(229, "modifier_item_armlet_unholy_strength")
            .with_stat(crate::item_stats::unholy_strength)
    },
    fleeting(230, "modifier_item_aeon_disk_buff"),
    buff(231, "modifier_dominated"),
    dispellable_debuff(232, "modifier_meteor_hammer_burn"),
    fleeting(233, "modifier_item_mjollnir_static"),
    fleeting(234, "modifier_item_consecrated_wraps_speed_buff"),
    dispellable_debuff(235, "modifier_item_starforge_frostfire_burn")
        .with_stat(crate::item_stats::starforge_frostfire_burn),
    buff(966, "modifier_miniboss_unyielding_shield"),
    buff(967, "modifier_miniboss_reflect"),
    buff(968, "modifier_miniboss_alleviation_active"),
    buff(969, "modifier_miniboss_radiance"),
    buff(1040, "modifier_tango_heal"),
    fleeting(1041, "modifier_item_balmhook_protection"),
    EffectDef {
        kept_through_death: true,
        ..buff(1042, "modifier_royale_with_cheese")
    },
    buff(1043, "modifier_item_seeds_of_serenity_active"),
    buff(1044, "modifier_temp_attack_speed_boosted").with_stat(crate::item_stats::echo_sabre_haste),
    buff(1045, "modifier_kez_katana"),
    buff(1046, "modifier_largo_frogling"),
    buff(1047, "modifier_largo_amphibian_rhapsody_encore"),
    EffectDef {
        kept_through_death: true,
        ..debuff(1048, "modifier_silencer_brain_drain_permanent_debuff")
    },
    gathered(1049, "modifier_ringmaster_dark_carnival_souvenirs"),
    gathered(1050, "modifier_foragers_kit")
        .with_stack_policy(StackPolicy::Multiple)
        .with_stat(crate::item_stats::foragers_stats),
    fleeting(1108, "modifier_foragers_health_buff"),
    debuff(1051, "modifier_frogmen_arm_of_the_deep_stun"),
    buff(1052, "modifier_dawnbreaker_luminosity"),
    strong_debuff(1053, "modifier_skypiercer_debuff"),
    buff(1054, "modifier_item_helm_of_the_hivemind"),
    dispellable_debuff(1055, "modifier_item_jidi_pollen_bag")
        .with_tick_schedule(TickSchedule::ImmediateAndFinal),
    fleeting(1056, "modifier_idol_of_screeauk"),
    dispellable_debuff(1057, "modifier_black_dragon_fireball_burn"),
    buff(1058, "modifier_stacked_neutral"),
    dispellable_debuff(1059, "modifier_fel_beast_haunt"),
    EffectDef {
        per_source: true,
        resist: Resist::Fixed,
        ..dispellable_debuff(1060, "modifier_item_vile_phial_counter")
    },
    dispellable_debuff(1061, "modifier_gungnir_debuff"),
    debuff(1062, "modifier_ceremonial_robe_aura"),
    fleeting(1063, "modifier_metamorphic_mandible_active"),
    dispellable_debuff(1064, "modifier_item_crippling_crossbow"),
    dispellable_debuff(1065, "modifier_item_vile_phial_poison"),
    EffectDef {
        retired: true,
        ..buff(399, "modifier_undying_tombstone_bunker_friendly")
    },
    EffectDef {
        retired: true,
        ..debuff(400, "modifier_undying_tombstone_bunker_cooldown")
    },
    buff(1068, "modifier_necronomicon_archer_aura").with_stack_policy(StackPolicy::Replace),
    fleeting(1071, "modifier_item_mana_draught_regeneration"),
    buff(1072, "modifier_harpy_scout_take_off").with_stat(crate::neutral_stats::harpy_take_off),
    // Retired: Dota's own generic `modifier_muted` takes its place.
    EffectDef {
        retired: true,
        ..dispellable_debuff(1073, "bota_muted")
    },
    dispellable_debuff(1074, "modifier_item_stormcrafter_slow")
        .with_stat(crate::item_stats::stormcrafter_slow),
    dispellable_debuff(1075, "modifier_item_rattlecage_slow")
        .with_stat(crate::item_stats::rattlecage_slow),
    dispellable_debuff(1076, "modifier_ogre_magi_frost_armor_slow")
        .with_stat(crate::neutral_stats::ogre_frost_armor_slow),
    dispellable_debuff(1078, "modifier_creep_slow").with_stat(crate::creep_stats::creep_slow),
    buff(1079, "modifier_creep_haste").with_stat(crate::creep_stats::creep_haste),
    buff(1080, "modifier_phased").with_states(StateRow::always(State::PHASED)),
    debuff(1081, "modifier_ice_shaman_incendiary_bomb"),
    shared_control(1082, "modifier_muted", DispelClass::Basic)
        .with_states(StateRow::always(State::MUTED)),
    // The Shrine itself wears it while it holds experience (Dota keeps the modifier on the
    // Shrine's thinker for good, with one stack while the Shrine holds experience).
    EffectDef {
        sighted_only: true,
        ..buff(1083, "modifier_xp_fountain_aura")
    },
    // Retired: Spectre's free pathing is worn as `modifier_spectre_spectral_dagger_path_phased`,
    // `modifier_spectre_shadow_step_illusion`, `modifier_spectre_haunt` and
    // `modifier_spectre_reality`, as Dota names it.
    EffectDef {
        retired: true,
        ..hidden(737, "bota_spectral_dagger_free_pathing")
    },
    // Retired: the wolf's invisibility breaking is the wolf's own state, not an effect of Dota's.
    EffectDef {
        retired: true,
        ..hidden(866, "bota_lycan_wolf_fade")
    },
];

const fn hero_effect_count() -> usize {
    let mut count = 0;
    let mut at = 0;
    while at < REGISTERED_HEROES.len() {
        count += REGISTERED_HEROES[at].effects.len();
        at += 1;
    }
    count
}

/// How many effect ids the protocol has ever handed out, retired ones
/// included: every table indexed by [`EffectId`] is this long.
pub const EFFECT_COUNT: usize = COMMON_EFFECT_ROWS.len() + hero_effect_count();

/// Every effect, indexed by [`EffectId`].
pub static EFFECTS: [EffectDef; EFFECT_COUNT] = {
    let mut table = [COMMON_EFFECT_ROWS[0]; EFFECT_COUNT];
    let mut placed = [false; EFFECT_COUNT];
    let mut at = 0;
    while at < COMMON_EFFECT_ROWS.len() {
        let row = COMMON_EFFECT_ROWS[at];
        let id = row.id.0 as usize;
        assert!(id < EFFECT_COUNT, "an id runs past the table");
        assert!(!placed[id], "two rows share an id");
        placed[id] = true;
        table[id] = row;
        at += 1;
    }
    let mut hero = 0;
    while hero < REGISTERED_HEROES.len() {
        let effects = REGISTERED_HEROES[hero].effects;
        let mut slot = 0;
        while slot < effects.len() {
            let row = effects[slot];
            let id = row.id.0 as usize;
            assert!(id < EFFECT_COUNT, "an id runs past the table");
            assert!(!placed[id], "two rows share an id");
            placed[id] = true;
            table[id] = row;
            slot += 1;
        }
        hero += 1;
    }
    // Bounty Hunter's Track debuff is only visible to Bounty Hunter's team, never the tracked enemy.
    table[EffectId::BOUNTY_HUNTER_TRACK.0 as usize].audience = EffectAudience::CasterSide;
    table
};

/// What one effect is, or nothing if the id is retired or was never handed
/// out.
#[inline]
pub fn effect_def(id: EffectId) -> Option<&'static EffectDef> {
    EFFECTS.get(usize::from(id.0)).filter(|def| !def.retired)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_effect_with_no_row_holds_no_state() {
        assert_eq!(buff(1, "modifier_test").states, StateRow::NONE);
    }

    #[test]
    fn a_plain_debuff_has_its_duration_scaled() {
        let stun = effect_def(EffectId::STUNNED).expect("the generic stun is an effect");
        assert_eq!(stun.resist, Resist::Scaled);
    }

    #[test]
    fn winters_curse_has_its_duration_scaled() {
        let curse = effect_def(EffectId::WINTERS_CURSE_AURA).expect("the curse is an effect");
        assert_eq!(curse.resist, Resist::Scaled);
    }

    #[test]
    fn a_countdown_a_lifetime_and_a_pulse_carrier_keep_their_duration() {
        for carrier in [
            EffectId::CURSED_CROWN,
            EffectId::LAST_WORD,
            EffectId::COLD_FEET,
            EffectId::DREAM_COIL,
            EffectId::DOOM,
            EffectId::COLD_SNAP,
            EffectId::POISON_TOUCH,
            EffectId::VENOMANCER_VENOMOUS_GALE,
            EffectId::QOP_SHADOW_STRIKE,
            EffectId::THUNDER_STRIKE,
            EffectId::ENIGMA_MALEFICE,
            EffectId::CYCLONE,
            EffectId::DUST_OF_APPEARANCE,
        ] {
            let row = effect_def(carrier).expect("the carrier is an effect");
            assert_eq!((carrier, row.resist), (carrier, Resist::Fixed));
        }
    }

    #[test]
    fn what_a_carrier_fires_is_resisted_when_it_fires() {
        for fired in [
            EffectId::STUNNED,
            EffectId::COLD_FEET_FREEZE,
            EffectId::LAST_WORD_SILENCE,
            EffectId::DREAM_COIL_BREAK_STUN,
            EffectId::THUNDER_STRIKE_SLOW,
            EffectId::PHANTOMS_EMBRACE_DEBUFF,
        ] {
            let row = effect_def(fired).expect("the sub-effect is an effect");
            assert_eq!((fired, row.resist), (fired, Resist::Scaled));
        }
    }
}
