//! The values of hero abilities left out of the typed values, and why: a part of its ability
//! bota does not model, a facet bota does not play, a number a rule takes from elsewhere, or one
//! only the client's tooltip shows. Every other value is typed, and the coverage gate of
//! [`crate::wiring`] holds every typed value to a rule that reads it, so a hero joins with each
//! value it types read and each value it does not read named here. A value left out stays among
//! its row's values, where the talents and upgrades that change it still name it.

use crate::coverage::{self, Fate, Policy, Reason};

const UNMODELLED: Fate = Fate::LeftOut(Reason::Unmodelled);
const ELSEWHERE: Fate = Fate::LeftOut(Reason::ModelledElsewhere);

/// Each left-out value as `ability.value`, by hero.
pub const POLICY: Policy = Policy {
    table: "ability_value",
    keys: &[
        // Invoker: the spells' end vision, Ice Wall's Scepter vector cast and glacier, the
        // facets' orb focus and Cold Snap's heal talent are not modelled. The orbs' level caps
        // are their `MaxLevel`, Invoke's levels its grant, and Melting Strike reads its own row.
        ("invoker_chaos_meteor.end_vision_duration", UNMODELLED),
        ("invoker_chaos_meteor.stun_duration", UNMODELLED),
        ("invoker_chaos_meteor.vision_distance", UNMODELLED),
        ("invoker_cold_snap.freeze_heal", UNMODELLED),
        ("invoker_deafening_blast.end_vision_duration", UNMODELLED),
        ("invoker_emp.damage_barriers", UNMODELLED),
        ("invoker_exort.facet_bonus_levels", UNMODELLED),
        ("invoker_exort.max_level", ELSEWHERE),
        ("invoker_exort.upgrade_at_level", UNMODELLED),
        ("invoker_forge_spirit.armor_per_attack", ELSEWHERE),
        ("invoker_ice_wall.glacier_formation_delay", UNMODELLED),
        ("invoker_ice_wall.glacier_formation_speed", UNMODELLED),
        ("invoker_ice_wall.vector_cast_range", UNMODELLED),
        ("invoker_invoke.first_ability_level", ELSEWHERE),
        ("invoker_invoke.max_invoked_spells", ELSEWHERE),
        ("invoker_invoke.second_ability_level", ELSEWHERE),
        ("invoker_invoke.third_ability_level", ELSEWHERE),
        ("invoker_quas.facet_bonus_levels", UNMODELLED),
        ("invoker_quas.max_level", ELSEWHERE),
        ("invoker_quas.upgrade_at_level", UNMODELLED),
        ("invoker_tornado.end_vision_duration", UNMODELLED),
        ("invoker_tornado.vision_distance", UNMODELLED),
        ("invoker_wex.facet_bonus_levels", UNMODELLED),
        ("invoker_wex.max_level", ELSEWHERE),
        ("invoker_wex.upgrade_at_level", UNMODELLED),
    ],
};

/// Whether the value `value` of the ability `ability` is left out, admitted to the manifest
/// when it is.
pub fn left_out(ability: &str, value: &str) -> Result<bool, String> {
    let key = format!("{ability}.{value}");
    if POLICY.keys.iter().all(|(known, _)| *known != key) {
        return Ok(false);
    }
    coverage::admit(&POLICY, ability, &key)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_listed_value_is_left_out_and_any_other_kept() {
        assert_eq!(
            super::left_out("invoker_tornado", "vision_distance"),
            Ok(true)
        );
        assert_eq!(super::left_out("invoker_tornado", "lift_duration"), Ok(false));
        assert_eq!(super::left_out("invoker_wex", "vision_distance"), Ok(false));
    }
}
