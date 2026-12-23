//! What an ability's data does not say of it: where Break and illusions treat it otherwise, and
//! whether it is on from the moment it is learned.
//!
//! The data stays the rule ([`AbilityDef::breakable`](crate::AbilityDef::breakable)). A row here is
//! an exception seen on Dota 7.42a (build 7029), and names the scenario test that fails without it.

use dotaoss_proto::AbilityId;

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
];

/// Attack abilities whose autocast (a toggle, for Gunslinger) goes on as they are learned. Every
/// other one starts off, and their data tells the two apart nowhere.
const AUTOCAST_ON_LEARN: [AbilityId; 5] = [
    AbilityId::JINADA,
    AbilityId::GUNSLINGER,
    AbilityId::GEMINATE_ATTACK,
    AbilityId::TIDEBRINGER,
    AbilityId::CELESTIAL_QUIVER,
];

fn passive_override(ability: AbilityId) -> Option<&'static PassiveOverride> {
    PASSIVE_OVERRIDES.iter().find(|row| row.ability == ability)
}

/// Whether Break disables `ability`.
#[must_use]
pub fn is_breakable(ability: AbilityId) -> bool {
    passive_override(ability)
        .and_then(|row| row.breakable)
        .unwrap_or_else(|| crate::ability_def(ability).is_some_and(|def| def.breakable))
}

/// Whether an illusion has `ability`.
#[must_use]
pub fn illusion_policy(ability: AbilityId) -> IllusionPolicy {
    passive_override(ability)
        .and_then(|row| row.illusion)
        .unwrap_or_default()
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
