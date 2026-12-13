unit!(700);

abilities!(
    imported,
    IMPETUS.with_attack_windup(),
    ENCHANT
        .with_block(BlockTiming::Cast)
        .with_cast_range(CastRange::Levels(data::ENCHANTRESS_ENCHANT.cast_range)),
    BUNNY_HOP.with_shard(true).with_hidden(false),
    LITTLE_FRIENDS
        .with_scepter(true)
        .with_hidden(false)
        .with_block(BlockTiming::Cast),
    RABBLEROUSER.with_max_level(1).with_granted_at(1),
);

pub const HERO_DEF: HeroDef = hero_def!(registry, imported, RABBLEROUSER, None);

const EFFECTS: &[EffectDef] = &[
    effect!(buff, ENCHANT_DOMINATE).with_stat(stats::enchant_dominate),
    effect!(dispellable_debuff, ENCHANT_SLOW).with_stat(stats::enchant_slow),
    effect!(buff, NATURES_ATTENDANTS).with_stat(stats::natures_attendants),
    effect!(buff, BUNNY_HOP),
    effect!(buff, LITTLE_FRIENDS).with_stat(stats::little_friends),
    effect!(debuff, LITTLE_FRIENDS_ROOT)
        .with_states(crate::StateRow::always(crate::State::ROOTED)),
    effect!(dispellable_debuff, UNTOUCHABLE_SLOW).with_stat(stats::untouchable_slow),
    effect!(buff, RABBLEROUSER),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
