data_refs!(
    HOOF_STOMP_DATA = CENTAUR_HOOF_STOMP,
    DOUBLE_EDGE_DATA = CENTAUR_DOUBLE_EDGE,
    RETALIATE_DATA = CENTAUR_RETURN,
    WORK_HORSE_DATA = CENTAUR_WORK_HORSE,
    CENTAUR_MOUNT_DATA = CENTAUR_MOUNT,
    STAMPEDE_DATA = CENTAUR_STAMPEDE,
    HORSEPOWER_DATA = CENTAUR_HORSEPOWER,
);

unit!(300);

abilities!(
    imported,
    DOUBLE_EDGE.with_block(BlockTiming::Cast),
    WORK_HORSE.with_scepter(true).with_hidden(false),
    CENTAUR_MOUNT
        .with_scepter(true)
        .with_hidden(false)
        .with_bar(crate::BarRule::WhileEffect(dotaoss_proto::EffectId::CENTAUR_WORK_HORSE)),
);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::HOOF_STOMP,
    AbilityId::DOUBLE_EDGE,
    AbilityId::RETALIATE,
    AbilityId::WORK_HORSE,
    AbilityId::CENTAUR_MOUNT,
    AbilityId::STAMPEDE,
    AbilityId::HORSEPOWER,
];

const ABILITIES: &[AbilityDef] = &[
    HOOF_STOMP,
    DOUBLE_EDGE,
    RETALIATE,
    WORK_HORSE,
    CENTAUR_MOUNT,
    STAMPEDE,
    HORSEPOWER,
];

const EFFECTS: &[EffectDef] = &[
    effect!(buff, HOOF_STOMP_WINDUP),
    effect!(fleeting, DOUBLE_EDGE_BUFF).with_stat(stats::double_edge_buff),
    effect!(dispellable_debuff, DOUBLE_EDGE_SLOW).with_stat(stats::double_edge_slow),
    effect!(buff, CENTAUR_STAMPEDE)
        .with_states(crate::StateRow::always(crate::State::PHASED)),
    effect!(dispellable_debuff, CENTAUR_STAMPEDE_SLOW).with_stat(stats::stampede_slow),
    effect!(buff, CENTAUR_WORK_HORSE),
    effect!(buff, CENTAUR_CART)
        .with_stat(stats::cart)
        .with_states(crate::StateRow::always(
            crate::State::INVULNERABLE
                .union(crate::State::ROOTED)
                .union(crate::State::ETHEREAL)
                .union(crate::State::PHASED),
        )),
];

hero_entry!(
    hero_def!(data, ABILITY_IDS, HORSEPOWER, None),
    ABILITIES,
    EFFECTS
);
