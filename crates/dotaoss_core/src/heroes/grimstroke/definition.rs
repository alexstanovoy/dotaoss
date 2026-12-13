unit!(500);

/// Grimstroke's Phantom's Embrace summon (`npc_dota_grimstroke_ink_creature`).
pub const PHANTOM_UNIT: UnitDef = UnitDef {
    template: crate::Template::Unit("npc_dota_grimstroke_ink_creature"),
    kind: UnitKind::Ward,
    blocks_camp: false,
    max_hp: 12,
    move_speed: 1150,
    day_vision: 200,
    night_vision: 200,
    collision: 16,
    bound: 24,
    bounty_gold: GoldRange::exactly(10),
    bounty_xp: 10,
    hit_count: Some(HitCount::pips(false)),
    ..BARE_UNIT
};

abilities!(
    imported,
    STROKE_OF_FATE.with_cast_range(CastRange::Value(
        &data::GRIMSTROKE_DARK_ARTISTRY_V.ability_cast_range
    ),),
    PHANTOMS_EMBRACE.with_block(BlockTiming::Cast),
    INK_SWELL
        .with_at_an_enemy(false)
        .with_cast_range(CastRange::Levels(data::GRIMSTROKE_SPIRIT_WALK.cast_range)),
    DARK_PORTRAIT
        .with_scepter(true)
        .with_hidden(false)
        .with_block(BlockTiming::Cast),
    SOULBIND
        .with_block(BlockTiming::Cast)
        .with_cast_range(CastRange::Levels(data::GRIMSTROKE_SOUL_CHAIN.cast_range)),
    INK_TRAIL.with_max_level(1).with_granted_at(1),
);

pub const HERO_DEF: HeroDef = hero_def!(registry, imported, INK_TRAIL, None,);

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, STROKE_OF_FATE_SLOW).with_stat(stats::stroke_of_fate_slow),
    effect!(debuff, PHANTOMS_EMBRACE_DEBUFF),
    effect!(fleeting, INK_SWELL_BUFF).with_stat(stats::ink_swell_buff),
    effect!(buff, DARK_PORTRAIT_BUFF).with_stat(stats::dark_portrait_buff),
    effect!(debuff, SOULBIND).with_caster_sight(1, false),
    EffectDef {
        per_source: true,
        ..effect!(dispellable_debuff, INK_TRAIL_DEBUFF)
    },
];

hero_entry!(HERO_DEF, declared, EFFECTS);
