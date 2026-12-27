pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[MEAT_HOOK, ROT, FLESH_HEAP, DISMEMBER, MEAT_SHIELD],
    effects: &[
        gathered(10, "modifier_pudge_innate_graft_flesh"),
        EffectDef {
            resist: crate::Resist::Fixed,
            ..debuff(16, "modifier_pudge_rot").with_stat(stats::rot)
        },
        buff(57, "modifier_pudge_flesh_heap_block"),
        EffectDef {
            strong_dispellable: true,
            ..debuff(58, "modifier_pudge_dismember")
                .with_immunity(crate::ImmunityPolicy::Pierces)
        },
        hidden(100, "modifier_pudge_meat_hook_followthrough")
            .with_states(
                crate::StateRow::always(
                    crate::State::ROOTED
                        .union(crate::State::MUTED)
                        .union(crate::State::DISARMED),
                ),
            ),
        buff(137, "modifier_pudge_swallow_hide"),
    ],
    data: &data::NPC_DOTA_HERO_PUDGE,
    ability_data: data::ABILITY_ROWS,
};
