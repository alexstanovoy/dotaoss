unit!(550);

/// HUD position of the first stolen spell; the second (with Aghanim's Scepter) follows it.
pub const STOLEN_HUD_SLOT: u8 = 3;
/// HUD position of Spell Steal itself.
pub const SPELL_STEAL_HUD_SLOT: u8 = 5;
/// HUD position of the hero's innate.
pub const INNATE_HUD_SLOT: u8 = 6;
/// HUD position that keeps the first stolen spell's inactive companion (B17 hidden index 7).
pub const COMPANION_HUD_SLOT: u8 = 7;

abilities!(TELEKINESIS.with_block(BlockTiming::Cast),);

/// Shown in Telekinesis's place while its target is aloft.
abilities!(
    TELEKINESIS_LAND
        .with_hidden(false)
        .with_bar(crate::BarRule::InParentButton)
        .with_procs_magic_stick(false),
);

/// Shown in Telekinesis's place while Rubick holds himself aloft (Aghanim's Shard), stunned.
abilities!(
    TELEKINESIS_LAND_SELF
        .with_hidden(false)
        .with_cast_while_stunned(true)
        .with_bar(crate::BarRule::InParentButton)
        .with_procs_magic_stick(false),
    FADE_BOLT.with_block(BlockTiming::Cast),
    ARCANE_SUPREMACY,
    SPELL_STEAL.with_reflect(crate::ReflectPolicy::Ignore).with_block(BlockTiming::Cast).unstealable(),
    CURIOSITY.with_granted_at(1),
);

pub const HERO_DEF: HeroDef = hero_def!(
    data,
    [
        TELEKINESIS,
        FADE_BOLT,
        ARCANE_SUPREMACY,
        SPELL_STEAL,
        TELEKINESIS_LAND,
        CURIOSITY,
        TELEKINESIS_LAND_SELF,
    ],
    CURIOSITY,
    None
);

const EFFECTS: &[EffectDef] = &[
    // Telekinesis is removed by strong dispels only (`SpellDispellableType` strong).
    EffectDef {
        strong_dispellable: true,
        ..effect!(debuff, TELEKINESIS)
    },
    EffectDef {
        strong_dispellable: true,
        ..effect!(debuff, TELEKINESIS_STUN)
    },
    effect!(dispellable_debuff, FADE_BOLT_DEBUFF).with_stat(stats::fade_bolt_debuff),
    effect!(hidden, ARCANE_SUPREMACY).with_stat(stats::arcane_supremacy),
    effect!(buff, CURIOSITY),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
