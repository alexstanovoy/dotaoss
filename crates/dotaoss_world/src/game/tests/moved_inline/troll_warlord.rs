mod tests {
    use crate::game::Modifier;
    use dotaoss_core::percent_to_bp;
    use dotaoss_core::{ModFlags, ModifierKind, StatDelta};
    use dotaoss_proto::{AbilityId, EffectId, Fixed, Inflictor, Team, Vec2};

    use crate::engine::{Fnv, StateHash};
    use crate::game::systems::troll_warlord::*;

    #[test]
    fn whirling_axes_hashes_debuff_delta_inline_like_base() {
        let mut delta = StatDelta::ZERO;
        delta.move_speed_bp = percent_to_bp(-35);
        let dm = ModifierKind::stat_mod(EffectId::WHIRLING_AXES_SLOW, delta, ModFlags::NONE);
        let debuff = Modifier::from_delta(
            dm,
            None,
            Some(Inflictor::Ability(AbilityId::WHIRLING_AXES_RANGED)),
            Some(90),
        );
        let axes = WhirlingAxes {
            owner: crate::engine::Specimen::low(),
            team: Team::Radiant,
            ability: AbilityId::WHIRLING_AXES_RANGED,
            origin: Vec2::from_ints(100, 200),
            heading: 1234,
            age: 3,
            duration: 30,
            distance: Fixed::from_int(900),
            spread: 25,
            width: 100,
            speed: Fixed::from_int(1500),
            damage: 90,
            debuff: debuff.modifier,
            debuff_delta: debuff.delta.unwrap_or(StatDelta::ZERO),
            dispel_enemy: false,
            hit: Vec::new(),
        };

        let mut actual = Fnv::new();
        axes.state_hash(&mut actual);

        // Base layout: every field in declaration order, with `debuff` hashed with `debuff_delta`
        // inline (no trailing separate `debuff_delta` bytes).
        let mut expected = Fnv::new();
        axes.owner.state_hash(&mut expected);
        axes.team.state_hash(&mut expected);
        axes.ability.state_hash(&mut expected);
        axes.origin.state_hash(&mut expected);
        axes.heading.state_hash(&mut expected);
        axes.age.state_hash(&mut expected);
        axes.duration.state_hash(&mut expected);
        axes.distance.state_hash(&mut expected);
        axes.spread.state_hash(&mut expected);
        axes.width.state_hash(&mut expected);
        axes.speed.state_hash(&mut expected);
        axes.damage.state_hash(&mut expected);
        axes.debuff
            .hash_with_delta(&axes.debuff_delta, &mut expected);
        axes.dispel_enemy.state_hash(&mut expected);
        axes.hit.state_hash(&mut expected);

        assert_eq!(
            actual.done(),
            expected.done(),
            "WhirlingAxes StateHash must hash debuff_delta inline inside debuff (matching base)"
        );
    }
}
