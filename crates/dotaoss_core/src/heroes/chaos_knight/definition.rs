data_refs!(
    D_BOLT = CHAOS_KNIGHT_CHAOS_BOLT,
    D_RIFT = CHAOS_KNIGHT_REALITY_RIFT,
    D_STRIKE = CHAOS_KNIGHT_CHAOS_STRIKE,
    D_ARMA = CHAOS_KNIGHT_ARMAGEDDON,
    D_PHANTASM = CHAOS_KNIGHT_PHANTASM,
    D_ARMA_END = CHAOS_KNIGHT_ARMAGEDDONS_FLANK_END,
);

unit!(500);

pub const CHAOS_BOLT: AbilityDef =
    ability_from_data(AbilityId::CHAOS_BOLT, D_BOLT).with_block(BlockTiming::Impact);

pub const REALITY_RIFT: AbilityDef = ability_from_data(AbilityId::REALITY_RIFT, D_RIFT)
    .with_block(BlockTiming::Cast)
    .with_cast_range(CastRange::Levels(D_RIFT.cast_range));

pub const CHAOS_STRIKE: AbilityDef = ability_from_data(AbilityId::CHAOS_STRIKE, D_STRIKE);

pub const ARMAGEDDON: AbilityDef = ability_from_data(AbilityId::ARMAGEDDON, D_ARMA);

pub const PHANTASM: AbilityDef = ability_from_data(AbilityId::PHANTASM, D_PHANTASM);

pub const ARMAGEDDON_END: AbilityDef = ability_from_data(AbilityId::ARMAGEDDON_END, D_ARMA_END)
    .with_hidden(false)
    .with_bar(crate::BarRule::WhileEffect(
        dotaoss_proto::EffectId::ARMAGEDDON_CHARGE,
    ));

pub const HERO_DEF: HeroDef = hero_def!(data, imported, ARMAGEDDON, None,);

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, REALITY_RIFT_DEBUFF).with_stat(stats::reality_rift_debuff),
    effect!(buff, PHANTASM_INVULN).with_states(crate::StateRow::always(
        crate::State::INVULNERABLE
            .union(crate::State::STUNNED)
            .union(crate::State::DISARMED),
    )),
    effect!(buff, ARMAGEDDON_WINDUP).with_states(crate::StateRow::always(crate::State::PHASED)),
    effect!(buff, ARMAGEDDON_CHARGE).with_states(crate::StateRow::always(crate::State::PHASED)),
    effect!(buff, ARMAGEDDON_SPEED),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
