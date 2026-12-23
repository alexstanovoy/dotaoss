unit!(650);

abilities!(
    ACID_SPRAY.with_pierces(crate::Pierces::Yes),
    UNSTABLE_CONCOCTION,
    CORROSIVE_WEAPONRY,
    BERSERK_POTION.with_shard(true).with_hidden(false),
    CHEMICAL_RAGE,
    UNSTABLE_CONCOCTION_THROW
        .with_hidden(false)
        .with_block(BlockTiming::Impact),
    GOBLINS_GREED,
);

pub const ABILITIES: &[AbilityDef] = &[
    ACID_SPRAY,
    UNSTABLE_CONCOCTION,
    CORROSIVE_WEAPONRY,
    BERSERK_POTION,
    CHEMICAL_RAGE,
    UNSTABLE_CONCOCTION_THROW,
    GOBLINS_GREED,
];

pub const EFFECTS: &[EffectDef] = &[
    effect!(debuff, ACID_SPRAY).with_immunity(crate::ImmunityPolicy::HeldOff).with_stat(stats::acid_spray),
    effect!(buff, UNSTABLE_CONCOCTION_BREW).with_stat(stats::unstable_concoction_brew),
    effect!(dispellable_debuff, CORROSIVE_WEAPONRY),
    effect!(buff, BERSERK_POTION).with_stat(stats::berserk_potion),
    effect!(buff, GOBLINS_GREED).with_stat(stats::goblins_greed),
    EffectDef {
        inherited_by_illusions: true,
        ..effect!(buff, CHEMICAL_RAGE).with_stat(stats::chemical_rage)
    },
    effect!(gathered, ALCHEMIST_SCEPTER_SYNTH),
];

pub const HERO_DEF: HeroDef = hero_def!(
    registry,
    [
        ACID_SPRAY,
        UNSTABLE_CONCOCTION,
        CORROSIVE_WEAPONRY,
        BERSERK_POTION,
        CHEMICAL_RAGE,
        UNSTABLE_CONCOCTION_THROW,
        GOBLINS_GREED,
    ],
    GOBLINS_GREED,
    None
);

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
