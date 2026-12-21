data_refs!(
    D_MB = ANTIMAGE_MANA_BREAK,
    D_BLINK = ANTIMAGE_BLINK,
    D_CS = ANTIMAGE_COUNTERSPELL,
    D_PER = ANTIMAGE_PERSECTUR,
    D_MV = ANTIMAGE_MANA_VOID,
);

unit!(600);

pub const MANA_BREAK: AbilityDef = ability_from_data(AbilityId::MANA_BREAK, D_MB);

pub const ANTIMAGE_BLINK: AbilityDef =
    ability_from_data(AbilityId::ANTIMAGE_BLINK, D_BLINK).with_range(0);

pub const COUNTERSPELL: AbilityDef = ability_from_data(AbilityId::COUNTERSPELL, D_CS);

pub const PERSECUTOR: AbilityDef = ability_from_data(AbilityId::PERSECUTOR, D_PER);

pub const MANA_VOID: AbilityDef =
    ability_from_data(AbilityId::MANA_VOID, D_MV).with_block(BlockTiming::Cast);

pub const HERO_DEF: HeroDef = hero_def!(
    data,
    [MANA_BREAK, ANTIMAGE_BLINK, COUNTERSPELL, MANA_VOID],
    PERSECUTOR,
    None
);

const EFFECTS: &[EffectDef] = &[
    effect!(fleeting, COUNTERSPELL),
    effect!(crate::effect::buff, EMPOWERED_MANA_BREAK),
    effect!(debuff, EMPOWERED_MANA_BREAK_DEBUFF),
    effect!(dispellable_debuff, PERSECUTOR_SLOW).with_stat(stats::persecutor_slow),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
