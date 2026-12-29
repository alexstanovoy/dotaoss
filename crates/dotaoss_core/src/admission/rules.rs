//! Pure cast-admission rules shared between `dotaoss_world`, `dotaoss_core::admission`, and
//! `dotaoss_lua`.

use dotaoss_proto::{AbilityId, Aim, HeroUpgrades, ItemId, RejectReason};

use crate::{
    AbilityDef, Behavior, TargetFlags, TargetTeam,
    control::{Act, ActionControl},
};

use super::Verdict;

/// How a spell's own code overrides Dota's default for one target property.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Native {
    /// Dota's data decides.
    #[default]
    Default,
    /// The spell takes it whatever its data says.
    Allow,
    /// The spell refuses it whatever its data says.
    Refuse,
}

/// A fact about the target the spell's code requires before the cast may begin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    /// Spell Steal: the target has cast a spell that can be stolen.
    StealHistory,
    /// Mind Flare: the target has a non-empty mana pool (`max_mana > 0`).
    ManaPool,
}

/// What Dota's code adds to a spell's target data (`CastFilterResultTarget` and friends).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NativeFilter {
    /// Whether its caster may name itself.
    pub self_target: Native,
    /// Whether an invulnerable unit may be named.
    pub invulnerable: Native,
    /// Whether a debuff-immune unit on either team is refused (its effect would do nothing). No
    /// target flag asks about debuff immunity, so only a spell's own code refuses one.
    pub debuff_immune: Native,
    pub needs: Option<Need>,
}

impl AbilityDef {
    /// Target flags the ability's native filter adds to its script row.
    pub(crate) const fn with_target_flags(mut self, flags: TargetFlags) -> Self {
        self.target_flags = self.target_flags.and(flags);
        self
    }
}

/// The native filter of an ability, in addition to its script data.
#[must_use]
pub const fn native_filter(def: &AbilityDef) -> NativeFilter {
    let self_target = match def.id {
        AbilityId::MANA_DRAIN
        | AbilityId::BLINK_STRIKE
        | AbilityId::PHANTOM_STRIKE
        | AbilityId::FRIENDLY_SHADOW
        | AbilityId::HOODWINK_HUNTERS_BOOMERANG
        | AbilityId::MARCI_BODYGUARD
        | AbilityId::MARCI_DISPOSE
        | AbilityId::MARCI_REBOUND
        | AbilityId::MIST_COIL => Native::Refuse,
        _ => Native::Default,
    };
    // A map objective's interaction is cast at the objective, which no attack or spell harms.
    let invulnerable = match def.id {
        AbilityId::CAPTURE | AbilityId::LAMP_USE | AbilityId::TWIN_GATE_WARP => Native::Allow,
        _ => Native::Default,
    };
    let needs = match def.id {
        AbilityId::SPELL_STEAL => Some(Need::StealHistory),
        AbilityId::MIND_FLARE => Some(Need::ManaPool),
        _ => None,
    };
    NativeFilter {
        self_target,
        invulnerable,
        // Dota 7.42a: Sunder swaps health with no debuff-immune unit, of either side.
        debuff_immune: if def.refuses_debuff_immune || matches!(def.id, AbilityId::SUNDER) {
            Native::Refuse
        } else {
            Native::Allow
        },
        needs,
    }
}

/// The active effect on the caster that blocks recasting `ability` while it runs (for example,
/// Hoodwink's Scurry in Dota 7.42a build 6997 cannot spend another charge while its buff is live,
/// and Dark Willow's wisp cannot Terrorize while it circles her).
#[must_use]
pub const fn recast_blocking_effect(ability: AbilityId) -> Option<dotaoss_proto::EffectId> {
    match ability {
        AbilityId::HOODWINK_SCURRY => Some(dotaoss_proto::EffectId::HOODWINK_SCURRY_ACTIVE),
        AbilityId::TERRORIZE => Some(dotaoss_proto::EffectId::DARK_WILLOW_BEDLAM),
        _ => None,
    }
}

/// The behavior Dota's `GetBehavior()` reports for an ability whose code overrides its script
/// row, at the ability's raw level. Rows not listed report their script behavior.
#[must_use]
pub fn native_behavior(key: &str, raw_level: u8, script: Behavior) -> Behavior {
    match key {
        "night_stalker_midnight_feast" => Behavior::UNIT_TARGET,
        "furion_force_of_nature" => {
            if raw_level > 0 {
                Behavior::POINT.and(Behavior::AOE)
            } else {
                Behavior::UNIT_TARGET
            }
        }
        "grimstroke_dark_artistry"
        | "gyrocopter_call_down"
        | "bane_nightmare"
        | "puck_illusory_orb" => script.and(Behavior::VECTOR_TARGETING),
        "pugna_life_drain" => script.and(Behavior::DONT_CANCEL_CHANNEL),
        "riki_tricks_of_the_trade" => script.and(Behavior::ROOT_DISABLES),
        "storm_spirit_static_remnant" => Behavior::POINT,
        "troll_warlord_battle_trance" => Behavior::NO_TARGET.and(Behavior::IMMEDIATE),
        "tinker_keen_teleport" if raw_level == 0 => {
            script.and(Behavior::NO_TARGET).and(Behavior::UNIT_TARGET)
        }
        "dragon_knight_dragon_tail" | "warlock_shadow_word" if raw_level > 0 => {
            script.and(Behavior::AOE)
        }
        _ => script,
    }
}

/// Exact conditions that can bar an ability before its target or mana is checked.
#[derive(Clone, Copy, Debug, Default)]
pub struct CastConditions {
    pub illusion: bool,
    pub level: u8,
    pub cooldown: u32,
    pub feared: bool,
    pub hexed: bool,
    pub rooted: bool,
    pub muted: bool,
    /// Silenced as far as this ability is concerned.
    pub silenced: bool,
}

/// The control stage: the first refusal of an ability, independent of its target and mana.
/// A stun is deliberately not an input: it refuses no order, and holds it until it ends
/// ([`dispose`](crate::dispose)).
pub fn cast_refusal(def: &AbilityDef, facts: CastConditions) -> Option<RejectReason> {
    if facts.illusion {
        return Some(RejectReason::NotCastable);
    }
    if let Some(reason) = crate::ability_resource_refusal(def.passive, facts.level, facts.cooldown)
    {
        return Some(reason);
    }
    // A channel is no bar to admission: a new order can interrupt it.
    // Roshan's roar can be cast while stunned or feared; its data carries that exception.
    let control = ActionControl {
        feared: facts.feared && !def.cast_while_stunned,
        hexed: facts.hexed,
        rooted: facts.rooted,
        ..ActionControl::default()
    };
    if !control.allows(Act::Cast)
        || (def.root_disables() && !control.allows_teleport())
        || (facts.muted && def.behavior.has(Behavior::AFFECTED_BY_MUTE))
    {
        return Some(RejectReason::Disabled);
    }
    if facts.silenced && !def.cast_while_silenced() {
        return Some(RejectReason::Silenced);
    }
    None
}

/// The shape stage's input: the casting rules of the current slot with its owner's upgrades.
/// An upgrade that changes how a spell is aimed replaces its whole shape, as Dota's
/// `GetBehavior()` reports it; it never adds the new shape to the old one.
pub fn effective_targeting(
    def: &AbilityDef,
    upgrades: HeroUpgrades,
    alt_cast: bool,
    has_talent: impl Fn(&str) -> bool,
) -> AbilityDef {
    if upgrades.scepter_blessing
        && let Some(updated) = effective_scepter_targeting(def, upgrades.scepter_option)
    {
        return updated;
    }
    if let Some(updated) = effective_shard_or_alt_targeting(def, upgrades.shard, alt_cast) {
        return updated;
    }
    effective_talent_targeting(def, has_talent).unwrap_or(*def)
}

fn effective_scepter_targeting(def: &AbilityDef, option: u8) -> Option<AbilityDef> {
    use AbilityId as Ab;
    let updated = match def.id {
        Ab::ELECTRIC_VORTEX => def.with_aim(Aim::Own),
        // Scepter Supernova is cast on an allied hero (its caster included) only.
        Ab::SUPERNOVA => def.with_aim(Aim::Unit),
        // Scepter Enchant Totem leaps to a point, or is cast on its caster in place.
        Ab::ENCHANT_TOTEM => def
            .with_aim(Aim::Point)
            .with_behavior_flags(Behavior::UNIT_TARGET.and(Behavior::CAN_SELF_CAST)),
        Ab::SUN_STRIKE if option == 3 => {
            def.with_behavior_flags(Behavior::UNIT_TARGET.and(Behavior::CAN_SELF_CAST))
        }
        // Scepter Shadow Strike takes a ground position only.
        Ab::SHADOW_STRIKE => def.with_aim(Aim::Point),
        Ab::GUSH => def
            .with_aim(Aim::Point)
            .with_behavior_flags(Behavior::UNIT_TARGET),
        Ab::SINISTER_GAZE => def.with_aim(Aim::Point).with_behavior_flags(Behavior::AOE),
        Ab::TRICKS_OF_THE_TRADE => def.with_behavior_flags(Behavior::UNIT_TARGET),
        Ab::ECLIPSE => def
            .with_aim(Aim::Point)
            .with_behavior_flags(Behavior::UNIT_TARGET.and(Behavior::AOE))
            .with_targets(crate::TargetFilter::HEROES_AND_BASIC),
        Ab::SHACKLES | Ab::SHADOW_WAVE => def.with_target_team(TargetTeam::Both),
        Ab::PRESS_THE_ATTACK => def.with_aim(Aim::Point).with_behavior_flags(
            Behavior::UNIT_TARGET
                .and(Behavior::AOE)
                .and(Behavior::CAN_SELF_CAST),
        ),
        Ab::ICE_WALL if option == 1 => def
            .with_aim(Aim::Vector)
            .with_behavior_flags(Behavior::NO_TARGET),
        _ => return None,
    };
    Some(updated)
}

fn effective_shard_or_alt_targeting(
    def: &AbilityDef,
    shard: bool,
    alt_cast: bool,
) -> Option<AbilityDef> {
    use AbilityId as Ab;
    let updated = match def.id {
        Ab::FIRESTORM if shard => def
            .with_behavior_flags(Behavior::UNIT_TARGET)
            .with_target_team(TargetTeam::Friendly),
        Ab::PRIMAL_SPRING_EARLY => def.with_behavior_flags(Behavior::POINT),
        Ab::MARCI_REBOUND if shard => def.with_target_team(TargetTeam::Both),
        Ab::VOID if shard => def.with_behavior_flags(Behavior::AOE),
        Ab::PSIONIC_TRAP_SPRING if alt_cast => def.with_aim(Aim::Point),
        Ab::OVERLOAD | Ab::GRAVEKEEPERS_CLOAK if shard => def.with_aim(Aim::Own),
        Ab::LIQUID_COURAGE if shard => def
            .with_aim(Aim::Unit)
            .with_target_team(TargetTeam::Friendly)
            .with_targets(crate::TargetFilter::of(
                &[dotaoss_proto::UnitKind::Hero],
                true,
            )),
        _ => return None,
    };
    Some(updated)
}

fn effective_talent_targeting(
    def: &AbilityDef,
    has_talent: impl Fn(&str) -> bool,
) -> Option<AbilityDef> {
    use AbilityId as Ab;
    let updated = match def.id {
        Ab::SURGE if has_talent("special_bonus_unique_dark_seer_3") => {
            def.with_behavior_flags(Behavior::POINT.and(Behavior::AOE))
        }
        Ab::TINY_TOSS if has_talent("special_bonus_unique_tiny_5") => {
            def.with_behavior_flags(Behavior::POINT)
        }
        Ab::COLD_FEET if has_talent("special_bonus_unique_ancient_apparition_1") => def
            .with_aim(Aim::Point)
            .with_behavior_flags(Behavior::UNIT_TARGET.and(Behavior::AOE))
            .with_block(crate::BlockTiming::Never),
        Ab::HEX if has_talent("special_bonus_unique_lion_4") => def
            .with_aim(Aim::Point)
            .with_behavior_flags(Behavior::UNIT_TARGET.and(Behavior::AOE)),
        Ab::LAST_WORD if has_talent("special_bonus_unique_silencer_4") => def
            .with_aim(Aim::Point)
            .with_behavior_flags(Behavior::AOE)
            .with_block(crate::BlockTiming::Never),
        // Dota 7.42a: the area Lightning Bolt is cast on the ground and names no unit.
        Ab::LIGHTNING_BOLT if has_talent("special_bonus_unique_zeus_5") => {
            def.with_aim(Aim::Point).with_behavior_flags(Behavior::AOE)
        }
        _ => return None,
    };
    Some(updated)
}

/// What the target stage reads about the unit an order names. `None`: hidden from the reader.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TargetFacts {
    pub self_target: bool,
    pub allied: bool,
    /// An enemy illusion may be indistinguishable from its original.
    pub illusion: Option<bool>,
    /// Invulnerable as far as this spell is concerned (see
    /// [`ability_blocked_by_invulnerability`](crate::ability_blocked_by_invulnerability)).
    pub invulnerable: Option<bool>,
    /// Untargetable by direct unit-targeted orders from other units.
    pub untargetable: Option<bool>,
    /// Debuff immune (Black King Bar and its kin).
    pub debuff_immune: Option<bool>,
    /// Magic immune by its kind (couriers).
    pub magic_immune: Option<bool>,
    /// Has cast a spell that Spell Steal can take.
    pub steal_history: Option<bool>,
    /// Has a non-empty mana pool (`max_mana > 0`).
    pub has_mana: Option<bool>,
}

/// What a unit-targeted use reads from its script: whose units it takes and Dota's target flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TargetSpec {
    /// The side the script names. None: the caller's own filter has asked.
    pub team: Option<TargetTeam>,
    pub flags: TargetFlags,
    pub native: NativeFilter,
}

impl TargetSpec {
    #[must_use]
    pub const fn of_ability(def: &AbilityDef) -> TargetSpec {
        TargetSpec {
            team: None,
            flags: def.target_flags,
            native: native_filter(def),
        }
    }

    #[must_use]
    pub const fn of_item(def: &crate::ItemDef) -> TargetSpec {
        TargetSpec {
            team: def.target_team,
            flags: def.target_flags,
            native: NativeFilter {
                // Dota 7.42a: a Psychic Headband pushes any unit but its own carrier.
                self_target: match def.id {
                    ItemId::PSYCHIC_HEADBAND => Native::Refuse,
                    _ => Native::Default,
                },
                invulnerable: Native::Default,
                debuff_immune: Native::Allow,
                needs: None,
            },
        }
    }
}

/// The target stage: whether the unit an order names may be chosen, by the side and the target
/// flags its script names and by its own native filter. The unit's kind, and for an ability its
/// side as well, are asked before, by the caller's filter.
pub const fn admit_target(spec: TargetSpec, facts: TargetFacts) -> Verdict {
    const WRONG: RejectReason = RejectReason::WrongTargetKind;
    let wrong_side = match spec.team {
        Some(TargetTeam::Friendly) => !facts.allied,
        Some(TargetTeam::Enemy) => facts.allied,
        Some(TargetTeam::Both | TargetTeam::Custom) | None => false,
    };
    if wrong_side || (facts.self_target && matches!(spec.native.self_target, Native::Refuse)) {
        return Verdict::Illegal(WRONG);
    }
    // Dota refuses an invulnerable unit unless the data flags the spell as reaching one, and so it
    // does the caster itself (7.42a, build 7029: Purification, Mjollnir, a soul's Shadow Wave).
    let mut verdict = if spec.flags.has(TargetFlags::INVULNERABLE)
        || matches!(spec.native.invulnerable, Native::Allow)
    {
        Verdict::Legal
    } else {
        Verdict::unless(facts.invulnerable, WRONG)
    };
    if !facts.self_target {
        verdict = verdict.and(Verdict::unless(facts.untargetable, WRONG));
    }
    if spec.flags.has(TargetFlags::NOT_ILLUSIONS) {
        verdict = verdict.and(Verdict::unless(facts.illusion, WRONG));
    }
    // `NOT_MAGIC_IMMUNE_ALLIES` reads a kind's magic immunity (couriers) alone: Dota 7.42a casts
    // Fate's Edict, Divine Favor and the rest on an ally under Black King Bar.
    if facts.allied && spec.flags.has(TargetFlags::NOT_MAGIC_IMMUNE_ALLIES) {
        verdict = verdict.and(Verdict::unless(facts.magic_immune, WRONG));
    }
    if matches!(spec.native.debuff_immune, Native::Refuse) {
        verdict = verdict.and(Verdict::unless(
            any(facts.debuff_immune, facts.magic_immune),
            WRONG,
        ));
    }
    match spec.native.needs {
        Some(Need::StealHistory) => {
            let missing = match facts.steal_history {
                Some(has) => Some(!has),
                None => None,
            };
            verdict = verdict.and(Verdict::unless(missing, WRONG));
        }
        Some(Need::ManaPool) => {
            let missing = match facts.has_mana {
                Some(has) => Some(!has),
                None => None,
            };
            verdict = verdict.and(Verdict::unless(missing, WRONG));
        }
        None => {}
    }
    verdict
}

/// Whether either fact holds, known as soon as one does.
const fn any(a: Option<bool>, b: Option<bool>) -> Option<bool> {
    match (a, b) {
        (Some(true), _) | (_, Some(true)) => Some(true),
        (Some(false), Some(false)) => Some(false),
        _ => None,
    }
}
