//! What an ability's data does not say of it: where Break and illusions treat it otherwise, and
//! whether it is on from the moment it is learned.
//!
//! The data stays the rule ([`AbilityDef::breakable`](crate::AbilityDef::breakable)). A row here is
//! an exception seen on Dota 7.42a (build 7029), and names the scenario test that fails without it.

use dotaoss_proto::AbilityId;

use crate::{ABILITIES, ABILITY_COUNT};

/// Whether an illusion has a passive of the hero it copies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IllusionPolicy {
    #[default]
    Inherits,
    Disabled,
}

/// One ability the live game treats otherwise than its data says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PassiveOverride {
    pub ability: AbilityId,
    /// Whether Break disables it, where the data is wrong about that.
    pub breakable: Option<bool>,
    /// Whether an illusion has it, where it is not the usual [`IllusionPolicy::Inherits`].
    pub illusion: Option<IllusionPolicy>,
    /// The scenario test that shows it.
    pub proof: &'static str,
}

const fn under_break(ability: AbilityId, breakable: bool, proof: &'static str) -> PassiveOverride {
    PassiveOverride {
        ability,
        breakable: Some(breakable),
        illusion: None,
        proof,
    }
}

const fn off_illusions(ability: AbilityId, proof: &'static str) -> PassiveOverride {
    PassiveOverride {
        ability,
        breakable: None,
        illusion: Some(IllusionPolicy::Disabled),
        proof,
    }
}

pub const PASSIVE_OVERRIDES: &[PassiveOverride] = &[
    under_break(
        AbilityId::PACK_HUNTER,
        false,
        "lycan_pack_hunter_is_unbreakable_on_live_dota",
    ),
    under_break(
        AbilityId::VAMPIRIC_SPIRIT,
        false,
        "vampiric_spirit_lifesteal_is_not_breakable",
    ),
    under_break(
        AbilityId::GLACIAL_GUARD,
        false,
        "glacial_guard_still_grants_barrier_while_broken",
    ),
    under_break(
        AbilityId::TRAMPLE,
        false,
        "primal_beast_trample_is_unbreakable_on_live_dota",
    ),
    under_break(
        AbilityId::CURIOSITY,
        false,
        "curiosity_base_damage_persists_through_break",
    ),
    under_break(
        AbilityId::WRATH_OF_GOD,
        false,
        "sven_wrath_of_god_not_breakable_by_silver_edge",
    ),
    under_break(
        AbilityId::KAZURAI_KATANA,
        true,
        "kazurai_katana_passive_bleed_disabled_by_break",
    ),
    under_break(
        AbilityId::SHADOW_DANCE,
        true,
        "slark_barracuda_is_disabled_by_break",
    ),
    under_break(
        AbilityId::PHANTASM,
        true,
        "phantasm_scepter_adds_no_illusion_while_chaos_knight_is_broken",
    ),
    under_break(
        AbilityId::INNER_PEACE,
        true,
        "templar_assassin_inner_peace_innate_level_regen_and_break",
    ),
    under_break(
        AbilityId::CURSE_OF_THE_FOREST,
        true,
        "curse_of_the_forest_shard_hero_treant_timeline_dispel_bkb_and_break",
    ),
    off_illusions(
        AbilityId::MOMENTUM,
        "elder_titan_manta_illusions_do_not_gain_momentum_armor",
    ),
    off_illusions(
        AbilityId::COUNTERSPELL,
        "counterspell_passive_magic_resistance_is_not_inherited_by_manta_illusion",
    ),
    off_illusions(
        AbilityId::LIQUID_COURAGE,
        "brewmaster_liquid_courage_does_not_trigger_on_manta_illusion",
    ),
];

/// Attack abilities whose autocast (a toggle, for Gunslinger) goes on as they are learned. Every
/// other one starts off, and their data tells the two apart nowhere.
const AUTOCAST_ON_LEARN: [AbilityId; 6] = [
    AbilityId::JINADA,
    AbilityId::GUNSLINGER,
    AbilityId::GEMINATE_ATTACK,
    AbilityId::TIDEBRINGER,
    AbilityId::CELESTIAL_QUIVER,
    crate::NeutralAbility::Petrify.id(),
];

/// What Break and illusions make of one ability, its override applied to its data.
#[derive(Clone, Copy)]
struct PassivePolicy {
    breakable: bool,
    illusion: IllusionPolicy,
}

/// The policy of every ability, by its id: asked on every blow and for every aura.
static POLICIES: [PassivePolicy; ABILITY_COUNT] = {
    let mut every = [PassivePolicy {
        breakable: false,
        illusion: IllusionPolicy::Inherits,
    }; ABILITY_COUNT];
    let mut id = 0;
    while id < ABILITY_COUNT {
        every[id].breakable = ABILITIES[id].breakable && !ABILITIES[id].retired;
        id += 1;
    }
    let mut at = 0;
    while at < PASSIVE_OVERRIDES.len() {
        let row = &PASSIVE_OVERRIDES[at];
        let policy = &mut every[row.ability.0 as usize];
        if let Some(breakable) = row.breakable {
            policy.breakable = breakable;
        }
        if let Some(illusion) = row.illusion {
            policy.illusion = illusion;
        }
        at += 1;
    }
    every
};

/// Whether Break disables `ability`.
#[must_use]
#[inline]
pub fn is_breakable(ability: AbilityId) -> bool {
    POLICIES
        .get(usize::from(ability.0))
        .is_some_and(|policy| policy.breakable)
}

/// Whether an illusion has `ability`.
#[must_use]
#[inline]
pub fn illusion_policy(ability: AbilityId) -> IllusionPolicy {
    POLICIES
        .get(usize::from(ability.0))
        .map_or(IllusionPolicy::Inherits, |policy| policy.illusion)
}

/// Whether the autocast of `ability` goes on as it is learned.
#[must_use]
pub fn autocast_on_learn(ability: AbilityId) -> bool {
    AUTOCAST_ON_LEARN.contains(&ability)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    /// The source of every scenario test, read without recursion.
    fn scenario_sources() -> String {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../dotaoss_scenarios/tests");
        let mut pending = vec![root];
        let mut sources = String::new();
        while let Some(directory) = pending.pop() {
            for entry in std::fs::read_dir(&directory).expect("a scenario directory") {
                let path = entry.expect("a directory entry").path();
                if path.is_dir() {
                    pending.push(path);
                } else if path.extension().is_some_and(|extension| extension == "rs") {
                    sources += &std::fs::read_to_string(&path).expect("a scenario source");
                }
            }
        }
        sources
    }

    #[test]
    fn every_override_names_a_scenario_test_that_exists() {
        let sources = scenario_sources();
        for row in PASSIVE_OVERRIDES {
            assert!(
                sources.contains(&format!("fn {}()", row.proof)),
                "no scenario test is called {}",
                row.proof
            );
        }
    }

    #[test]
    fn every_override_says_something_the_data_does_not() {
        for (at, row) in PASSIVE_OVERRIDES.iter().enumerate() {
            let def = crate::ability_def(row.ability).expect("an override of a real ability");
            assert_ne!(row.breakable, Some(def.breakable), "{}", def.key);
            assert_ne!(row.illusion, Some(IllusionPolicy::default()), "{}", def.key);
            assert!(
                row.breakable.is_some() || row.illusion.is_some(),
                "{} overrides nothing",
                def.key
            );
            assert!(
                PASSIVE_OVERRIDES[..at]
                    .iter()
                    .all(|other| other.ability != row.ability),
                "{} has two rows",
                def.key
            );
        }
    }

    #[test]
    fn the_table_holds_every_override_and_the_data_elsewhere() {
        for id in 0..ABILITY_COUNT {
            let ability = AbilityId(u16::try_from(id).expect("an id"));
            let row = PASSIVE_OVERRIDES.iter().find(|row| row.ability == ability);
            let data = crate::ability_def(ability).is_some_and(|def| def.breakable);
            let breakable = row.and_then(|row| row.breakable).unwrap_or(data);
            assert_eq!(is_breakable(ability), breakable, "{ability:?}");
            let illusion = row.and_then(|row| row.illusion).unwrap_or_default();
            assert_eq!(illusion_policy(ability), illusion, "{ability:?}");
        }
    }

    #[test]
    fn break_follows_the_data_where_no_override_stands() {
        assert!(is_breakable(AbilityId::STATIC_FIELD));
        assert!(!is_breakable(AbilityId::PACK_HUNTER));
        assert!(is_breakable(AbilityId::KAZURAI_KATANA));
        assert!(!is_breakable(AbilityId::STORM_BOLT));
    }

    #[test]
    fn only_a_learnable_attack_or_toggle_starts_on() {
        for ability in AUTOCAST_ON_LEARN {
            let def = crate::ability_def(ability).expect("a real ability");
            assert!(
                def.behavior.has(crate::Behavior::AUTOCAST)
                    || def.behavior.has(crate::Behavior::TOGGLE),
                "{} has nothing to turn on",
                def.key
            );
        }
        assert!(!autocast_on_learn(AbilityId::SEARING_ARROWS));
    }
}
