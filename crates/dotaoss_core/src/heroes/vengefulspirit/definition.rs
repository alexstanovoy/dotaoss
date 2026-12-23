data_refs!(
    MAGIC_MISSILE_DATA = VENGEFULSPIRIT_MAGIC_MISSILE,
    WAVE_OF_TERROR_DATA = VENGEFULSPIRIT_WAVE_OF_TERROR,
    VENGEANCE_AURA_DATA = VENGEFULSPIRIT_COMMAND_AURA,
    RETRIBUTION_DATA = VENGEFULSPIRIT_RETRIBUTION,
    NETHER_SWAP_DATA = VENGEFULSPIRIT_NETHER_SWAP,
);

unit!(640);

abilities!(
    MAGIC_MISSILE
        .with_block(BlockTiming::Impact)
        .with_cast_range(CastRange::Value(
            &data::VENGEFULSPIRIT_MAGIC_MISSILE_V.ability_cast_range,
        )),
);

pub const WAVE_OF_TERROR: AbilityDef = AbilityDef {
    range: 0,
    ..ability_from_data(
        AbilityId::WAVE_OF_TERROR,
        &data::VENGEFULSPIRIT_WAVE_OF_TERROR,
    )
};

abilities!(VENGEANCE_AURA, RETRIBUTION);

pub const NETHER_SWAP: AbilityDef = AbilityDef {
    at_an_enemy: false,
    ..ability_from_data(AbilityId::NETHER_SWAP, &data::VENGEFULSPIRIT_NETHER_SWAP)
        .with_targets(TargetFilter::of(&[UnitKind::Hero], true))
        .with_block(BlockTiming::Cast)
}
.with_cast_range(CastRange::Levels(NETHER_SWAP_DATA.cast_range));

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::MAGIC_MISSILE,
    AbilityId::WAVE_OF_TERROR,
    AbilityId::VENGEANCE_AURA,
    AbilityId::RETRIBUTION,
    AbilityId::NETHER_SWAP,
];

const ABILITIES: &[AbilityDef] = &[
    MAGIC_MISSILE,
    WAVE_OF_TERROR,
    VENGEANCE_AURA,
    RETRIBUTION,
    NETHER_SWAP,
];

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, WAVE_OF_TERROR).with_stat(stats::wave_of_terror),
    // What it takes of each hero is a buff of its own.
    effect!(fleeting, WAVE_OF_TERROR_BUFF)
        .with_stat(stats::wave_of_terror_buff)
        .with_stack_policy(crate::StackPolicy::Multiple),
    effect!(buff, VENGEANCE_AURA).with_stat(stats::vengeance_aura),
    effect!(debuff, RETRIBUTION_TRACKER),
    effect!(fleeting, NETHER_SWAP_SHIELD),
    effect!(buff, VENGEANCE_HYBRID),
];

hero_entry!(
    hero_def!(data, ABILITY_IDS, RETRIBUTION, None),
    ABILITIES,
    EFFECTS
);
