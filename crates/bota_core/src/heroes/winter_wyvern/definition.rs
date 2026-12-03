unit!(550);

abilities!(
    imported,
    SPLINTER_BLAST.with_block(BlockTiming::Impact),
    COLD_EMBRACE.with_cast_range(CastRange::EddaLevels(
        data::WINTER_WYVERN_COLD_EMBRACE.cast_range
    ),),
    WINTERS_CURSE.with_block(BlockTiming::Cast),
);

pub const ABILITIES: &[AbilityDef] = &[
    ARCTIC_BURN,
    SPLINTER_BLAST,
    COLD_EMBRACE,
    WINTERS_CURSE,
    ELDWURMS_EDDA,
];

/// Whether Eldwurm's Edda can enhance this basic ability.
pub fn edda_can_upgrade(id: AbilityId) -> bool {
    crate::ability_def(id).is_some_and(|def| {
        !def.ultimate
            && !def.hidden
            && def.max_level > 1
            && def.granted_at.is_none()
            && !def.granted_by_shard
            && !def.granted_by_scepter
            && !crate::is_hero_innate(id)
    })
}

pub const EFFECTS: &[EffectDef] = &[
    effect!(buff, ARCTIC_BURN_FLIGHT),
    effect!(dispellable_debuff, ARCTIC_BURN_SLOW),
    effect!(dispellable_debuff, SPLINTER_BLAST_SLOW),
    effect!(buff, COLD_EMBRACE),
    effect!(fleeting, COLD_EMBRACE_DAMAGE_BUFF),
    effect!(debuff, WINTERS_CURSE_AURA).with_caster_sight(data::WINTER_WYVERN_WINTERS_CURSE_V.radius.first().int() as u16, true),
    effect!(debuff, WINTERS_CURSE_TAUNT),
    effect!(gathered, ELDWURMS_EDDA),
];

pub const HERO_DEF: HeroDef = hero_def!(
    data,
    [
        ARCTIC_BURN,
        SPLINTER_BLAST,
        COLD_EMBRACE,
        WINTERS_CURSE,
        ELDWURMS_EDDA
    ],
    ELDWURMS_EDDA,
    None,
);

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
