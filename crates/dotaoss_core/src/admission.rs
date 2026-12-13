//! Order admission: whether a cast order may be given, decided from Dota's data.
//!
//! The server's order check, its re-check when the cast commits, the client's mirror and the
//! Lua API ask the same questions here, in one fixed order:
//!
//! 1. control: is the caster free to cast it (stun, fear, root where the spell says so),
//!    then is it learned and off cooldown;
//! 2. shape: does the order take the shape the spell has with its owner's upgrades;
//! 3. target: may the unit it names be chosen: Dota's target flags, then the filters Dota's
//!    code adds to its data ([`NativeFilter`]);
//! 4. mana, asked last by the caller.
//!
//! Whether an effect then lands on that target (debuff immunity, spell shields) is a separate
//! question, answered by the effect. Facts are `Option`: a reader that cannot see one passes
//! `None`, and the verdict is [`Verdict::Unknown`]; the server re-checks with exact facts.

use dotaoss_proto::{AbilityId, Aim, HeroUpgrades, RejectReason};

use crate::{
    AbilityDef, Behavior, TargetFlags, TargetTeam,
    control::{Act, ActionControl},
};

/// The answer to an admission question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Legal,
    Illegal(RejectReason),
    /// A fact the reader cannot see decides it.
    Unknown,
}

impl Verdict {
    /// Illegal when the fact refusing it holds, Unknown when the fact is hidden.
    #[must_use]
    pub const fn unless(refused: Option<bool>, reason: RejectReason) -> Verdict {
        match refused {
            Some(false) => Verdict::Legal,
            Some(true) => Verdict::Illegal(reason),
            None => Verdict::Unknown,
        }
    }

    /// Both answers: an illegal one is certain whatever the other is.
    #[must_use]
    pub const fn and(self, next: Verdict) -> Verdict {
        match (self, next) {
            (Verdict::Illegal(_), _) => self,
            (_, Verdict::Illegal(_)) => next,
            (Verdict::Unknown, _) | (_, Verdict::Unknown) => Verdict::Unknown,
            (Verdict::Legal, Verdict::Legal) => Verdict::Legal,
        }
    }

    /// The refusal, when the verdict is certain to be one.
    #[must_use]
    pub const fn refusal(self) -> Option<RejectReason> {
        match self {
            Verdict::Illegal(reason) => Some(reason),
            Verdict::Legal | Verdict::Unknown => None,
        }
    }
}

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
    /// Whether a debuff-immune unit on either team is refused (its effect would do nothing).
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
        | AbilityId::MARCI_REBOUND => Native::Refuse,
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
        debuff_immune: if def.refuses_debuff_immune {
            Native::Refuse
        } else if matches!(
            def.id,
            AbilityId::APHOTIC_SHIELD | AbilityId::PURIFYING_FLAMES
        ) {
            // Dota 7.42a build 6997 targets a debuff-immune ally even though the KV script
            // carries NOT_MAGIC_IMMUNE_ALLIES: the ability's own cast filter allows it.
            Native::Allow
        } else {
            Native::Default
        },
        needs,
    }
}

/// The active effect on the caster that blocks recasting `ability` while it runs (for example,
/// Hoodwink's Scurry in Dota 7.42a build 6997 cannot spend another charge while its buff is live).
#[must_use]
pub const fn recast_blocking_effect(ability: AbilityId) -> Option<dotaoss_proto::EffectId> {
    match ability {
        AbilityId::HOODWINK_SCURRY => Some(dotaoss_proto::EffectId::HOODWINK_SCURRY_ACTIVE),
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
    pub held: bool,
    pub feared: bool,
    pub rooted: bool,
    pub muted: bool,
}

/// The control stage: the first refusal of an ability, independent of its target and mana.
/// Silence affects execution, rather than admission, and is deliberately not an input.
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
        held: facts.held,
        feared: facts.feared,
        rooted: facts.rooted,
        ..ActionControl::default()
    };
    if (!def.cast_while_stunned && !control.allows(Act::Cast))
        || (def.root_disables() && !control.allows_teleport())
        || (facts.muted && def.behavior.has(Behavior::AFFECTED_BY_MUTE))
    {
        return Some(RejectReason::Disabled);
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
    use AbilityId as Ab;
    let scepter = upgrades.scepter_blessing;
    match def.id {
        Ab::ELECTRIC_VORTEX if scepter => def.with_aim(Aim::Own),
        // Dota 7.42a: Scepter Supernova is cast on an allied hero (its caster included) only.
        Ab::SUPERNOVA if scepter => def.with_aim(Aim::Unit),
        // Dota 7.42a: Scepter Enchant Totem leaps to a point, or is cast on its caster in place.
        Ab::ENCHANT_TOTEM if scepter => def
            .with_aim(Aim::Point)
            .with_behavior_flags(Behavior::UNIT_TARGET),
        // Dota 7.42a: Scepter Shadow Strike takes a ground position only (oracle-confirmed).
        Ab::SHADOW_STRIKE if scepter => def.with_aim(Aim::Point),
        // Unverified in Dota whether these also refuse a unit order: kept point or unit.
        Ab::GUSH | Ab::SINISTER_GAZE if scepter => def
            .with_aim(Aim::Point)
            .with_behavior_flags(Behavior::UNIT_TARGET),
        // Scepter Storm Bolt reaches an invulnerable unit.
        Ab::STORM_BOLT if scepter => AbilityDef {
            target_flags: def.target_flags.and(TargetFlags::INVULNERABLE),
            ..*def
        },
        Ab::TRICKS_OF_THE_TRADE if scepter => def.with_behavior_flags(Behavior::UNIT_TARGET),
        Ab::ECLIPSE if scepter => def
            .with_aim(Aim::Point)
            .with_behavior_flags(Behavior::NO_TARGET.and(Behavior::UNIT_TARGET)),
        Ab::SHACKLES if scepter => def.with_target_team(TargetTeam::Both),
        Ab::SHADOW_WAVE if scepter => def.with_target_team(TargetTeam::Both),
        Ab::PRESS_THE_ATTACK if scepter => def.with_behavior_flags(Behavior::POINT),
        Ab::SURGE if has_talent("special_bonus_unique_dark_seer_3") => {
            def.with_behavior_flags(Behavior::POINT.and(Behavior::AOE))
        }
        Ab::TINY_TOSS if has_talent("special_bonus_unique_tiny_5") => {
            def.with_behavior_flags(Behavior::POINT)
        }
        Ab::PRIMAL_SPRING_EARLY => def.with_behavior_flags(Behavior::POINT),
        Ab::MARCI_REBOUND if upgrades.shard => def.with_target_team(TargetTeam::Both),
        Ab::COLD_FEET if has_talent("special_bonus_unique_ancient_apparition_1") => def
            .with_aim(Aim::Point)
            .with_behavior_flags(Behavior::UNIT_TARGET.and(Behavior::AOE))
            .with_block(crate::BlockTiming::Never),
        Ab::HEX if has_talent("special_bonus_unique_lion_4") => def
            .with_aim(Aim::Point)
            .with_behavior_flags(Behavior::UNIT_TARGET.and(Behavior::AOE)),
        Ab::ICE_WALL if scepter && upgrades.scepter_option == 1 => def
            .with_aim(Aim::Vector)
            .with_behavior_flags(Behavior::NO_TARGET),
        Ab::LAST_WORD if has_talent("special_bonus_unique_silencer_4") => def
            .with_aim(Aim::Point)
            .with_behavior_flags(Behavior::AOE)
            .with_block(crate::BlockTiming::Never),
        Ab::VOID if upgrades.shard => def
            .with_behavior_flags(Behavior::AOE)
            .with_block(crate::BlockTiming::Never),
        Ab::PSIONIC_TRAP_SPRING if alt_cast => def.with_aim(Aim::Point),
        Ab::OVERLOAD | Ab::GRAVEKEEPERS_CLOAK if upgrades.shard => def.with_aim(Aim::Own),
        Ab::LIQUID_COURAGE if upgrades.shard => def
            .with_aim(Aim::Unit)
            .with_target_team(TargetTeam::Friendly)
            .with_targets(crate::TargetFilter::of(
                &[dotaoss_proto::UnitKind::Hero],
                true,
            )),
        _ => *def,
    }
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
    /// Debuff immune (Black King Bar and its kin).
    pub debuff_immune: Option<bool>,
    /// Magic immune by its kind (couriers).
    pub magic_immune: Option<bool>,
    /// Has cast a spell that Spell Steal can take.
    pub steal_history: Option<bool>,
    /// Has a non-empty mana pool (`max_mana > 0`).
    pub has_mana: Option<bool>,
}

/// What a unit-targeted use reads from its script: Dota's target flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TargetSpec {
    pub flags: TargetFlags,
    pub native: NativeFilter,
}

impl TargetSpec {
    #[must_use]
    pub const fn of_ability(def: &AbilityDef) -> TargetSpec {
        TargetSpec {
            flags: def.target_flags,
            native: native_filter(def),
        }
    }

    #[must_use]
    pub const fn of_item(def: &crate::ItemDef) -> TargetSpec {
        TargetSpec {
            flags: def.target_flags,
            native: NativeFilter {
                self_target: Native::Default,
                invulnerable: Native::Default,
                debuff_immune: Native::Default,
                needs: None,
            },
        }
    }
}

/// The target stage: whether the unit an order names may be chosen, by Dota's target flags and
/// the spell's native filter. Team and unit type are asked before, by the caller's filter.
#[must_use]
pub const fn admit_target(spec: TargetSpec, facts: TargetFacts) -> Verdict {
    const WRONG: RejectReason = RejectReason::WrongTargetKind;
    if facts.self_target && matches!(spec.native.self_target, Native::Refuse) {
        return Verdict::Illegal(WRONG);
    }
    // Dota refuses an invulnerable unit unless the data flags the spell as reaching one; a
    // caster may always name itself (Dazzle casts on himself through Nothl Projection).
    let mut verdict = if facts.self_target
        || spec.flags.has(TargetFlags::INVULNERABLE)
        || matches!(spec.native.invulnerable, Native::Allow)
    {
        Verdict::Legal
    } else {
        Verdict::unless(facts.invulnerable, WRONG)
    };
    if spec.flags.has(TargetFlags::NOT_ILLUSIONS) {
        verdict = verdict.and(Verdict::unless(facts.illusion, WRONG));
    }
    // Since 7.33 `NOT_MAGIC_IMMUNE_ALLIES` reads debuff immunity (Black King Bar) as well as a
    // kind's magic immunity (couriers), unless the spell's code takes such an ally.
    if facts.allied && spec.flags.has(TargetFlags::NOT_MAGIC_IMMUNE_ALLIES) {
        let immune = if matches!(spec.native.debuff_immune, Native::Allow) {
            facts.magic_immune
        } else {
            any(facts.debuff_immune, facts.magic_immune)
        };
        verdict = verdict.and(Verdict::unless(immune, WRONG));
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

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(id: AbilityId) -> TargetSpec {
        TargetSpec::of_ability(crate::ability_def(id).expect("ability"))
    }

    const ALLY: TargetFacts = TargetFacts {
        self_target: false,
        allied: true,
        illusion: Some(false),
        invulnerable: Some(false),
        debuff_immune: Some(false),
        magic_immune: Some(false),
        steal_history: Some(false),
        has_mana: Some(true),
    };

    #[test]
    fn an_invulnerable_ally_is_refused_unless_the_data_flags_it() {
        let invulnerable = TargetFacts {
            invulnerable: Some(true),
            ..ALLY
        };
        assert_eq!(
            admit_target(spec(AbilityId::SHALLOW_GRAVE), invulnerable),
            Verdict::Illegal(RejectReason::WrongTargetKind)
        );
        // Bloodlust's script carries DOTA_UNIT_TARGET_FLAG_INVULNERABLE.
        assert_eq!(
            admit_target(spec(AbilityId::BLOODLUST), invulnerable),
            Verdict::Legal
        );
    }

    #[test]
    fn a_debuff_immune_ally_is_refused_by_not_magic_immune_allies_but_aphotic_shield_takes_one() {
        let bkb = TargetFacts {
            debuff_immune: Some(true),
            ..ALLY
        };
        assert_eq!(
            admit_target(spec(AbilityId::APHOTIC_SHIELD), bkb),
            Verdict::Legal
        );
        assert_eq!(
            admit_target(spec(AbilityId::PURIFYING_FLAMES), bkb),
            Verdict::Legal
        );
        assert_eq!(
            admit_target(spec(AbilityId::NIGHTMARE), bkb),
            Verdict::Illegal(RejectReason::WrongTargetKind)
        );
        let courier = TargetFacts {
            magic_immune: Some(true),
            ..ALLY
        };
        assert_eq!(
            admit_target(spec(AbilityId::APHOTIC_SHIELD), courier),
            Verdict::Illegal(RejectReason::WrongTargetKind)
        );
        assert_eq!(
            admit_target(spec(AbilityId::PURIFYING_FLAMES), courier),
            Verdict::Illegal(RejectReason::WrongTargetKind)
        );
    }

    #[test]
    fn hidden_facts_give_unknown() {
        let hidden = TargetFacts {
            invulnerable: None,
            ..ALLY
        };
        assert_eq!(
            admit_target(spec(AbilityId::SHALLOW_GRAVE), hidden),
            Verdict::Unknown
        );
        let no_history = TargetFacts {
            steal_history: None,
            ..ALLY
        };
        assert_eq!(
            admit_target(spec(AbilityId::SPELL_STEAL), no_history),
            Verdict::Unknown
        );
    }

    #[test]
    fn spell_steal_needs_a_stealable_spell() {
        assert_eq!(
            admit_target(spec(AbilityId::SPELL_STEAL), ALLY),
            Verdict::Illegal(RejectReason::WrongTargetKind)
        );
        let donor = TargetFacts {
            steal_history: Some(true),
            ..ALLY
        };
        assert_eq!(
            admit_target(spec(AbilityId::SPELL_STEAL), donor),
            Verdict::Legal
        );
    }

    #[test]
    fn mind_flare_requires_a_mana_pool() {
        let no_mana = TargetFacts {
            allied: false,
            has_mana: Some(false),
            ..ALLY
        };
        assert_eq!(
            admit_target(spec(AbilityId::MIND_FLARE), no_mana),
            Verdict::Illegal(RejectReason::WrongTargetKind)
        );
        let with_mana = TargetFacts {
            allied: false,
            has_mana: Some(true),
            ..ALLY
        };
        assert_eq!(
            admit_target(spec(AbilityId::MIND_FLARE), with_mana),
            Verdict::Legal
        );
    }

    #[test]
    fn tricks_of_the_trade_is_rooted_by_its_code_and_relocate_is_not() {
        let tricks = crate::ability_def(AbilityId::TRICKS_OF_THE_TRADE).expect("tricks");
        let relocate = crate::ability_def(AbilityId::WISP_RELOCATE).expect("relocate");
        assert!(tricks.root_disables());
        assert!(!relocate.root_disables());
    }
}
