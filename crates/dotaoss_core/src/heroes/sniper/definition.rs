pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        SHRAPNEL,
        HEADSHOT,
        TAKE_AIM,
        CONCUSSIVE_GRENADE,
        KEEN_SCOPE,
        ASSASSINATE,
    ],
    effects: &[
        debuff(249, "modifier_sniper_shrapnel_slow").with_stat(stats::shrapnel_slow),
        dispellable_debuff(250, "modifier_sniper_headshot_slow")
            .with_stat(stats::headshot_slow),
        fleeting(251, "modifier_sniper_take_aim_bonus").with_stat(stats::take_aim),
        EffectDef {
            per_source: true,
            ..debuff(252, "modifier_sniper_assassinate").with_caster_sight(200, true)
        },
        dispellable_debuff(253, "modifier_sniper_concussive_grenade_slow")
            .with_stat(stats::concussive_grenade_slow),
    ],
    data: &data::NPC_DOTA_HERO_SNIPER,
    ability_data: data::ABILITY_ROWS,
};
