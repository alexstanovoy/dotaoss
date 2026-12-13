unit!(540);

abilities!(
    imported,
    ARCANE_ORB
        .with_procs_magic_stick(false)
        .with_attack_windup(),
    ASTRAL_IMPRISONMENT
        .with_block(BlockTiming::Cast)
        .with_cast_range(CastRange::Value(
            &data::OBSIDIAN_DESTROYER_ASTRAL_IMPRISONMENT_V.ability_cast_range,
        )),
);

pub const ABILITIES: &[AbilityDef] = &[
    ARCANE_ORB,
    ASTRAL_IMPRISONMENT,
    OBJURGATION,
    SANITY_ECLIPSE,
    EQUILIBRIUM,
];

pub const EFFECTS: &[EffectDef] = &[
    EffectDef {
        resist: crate::Resist::Fixed,
        ..effect!(debuff, ASTRAL_IMPRISONMENT_PRISON)
            .with_stat(stats::astral_imprisonment_prison)
            .with_states(crate::StateRow::always(
                crate::State::OUT_OF_GAME.union(crate::State::INVULNERABLE),
            ))
    },
    EffectDef {
        harmful: true,
        ..effect!(gathered, ASTRAL_MANA_STEAL_DEBUFF)
    },
    effect!(gathered, ASTRAL_MANA_STEAL_BUFF),
    effect!(fleeting, OBJURGATION_BARRIER).with_stack_policy(crate::StackPolicy::Multiple),
];

pub const HERO_DEF: HeroDef = hero_def!(
    data,
    [
        ARCANE_ORB,
        ASTRAL_IMPRISONMENT,
        OBJURGATION,
        SANITY_ECLIPSE,
        EQUILIBRIUM
    ],
    EQUILIBRIUM,
    None,
);

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
