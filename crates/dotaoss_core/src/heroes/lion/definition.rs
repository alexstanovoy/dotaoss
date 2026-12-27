pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[EARTH_SPIKE, HEX, MANA_DRAIN, FINGER_OF_DEATH, TO_HELL_AND_BACK],
    effects: &[
        EffectDef {
            strong_dispellable: true,
            ..debuff(143, "modifier_lion_impale")
                .with_states(crate::StateRow::always(crate::State::STUNNED))
        },
        EffectDef {
            strong_dispellable: true,
            ..debuff(144, "modifier_lion_voodoo")
        },
        EffectDef {
            per_source: true,
            ..debuff(145, "modifier_lion_mana_drain")
        },
        buff(146, "modifier_lion_mana_drain_immunity")
            .with_stat(stats::mana_drain_immunity)
            .with_states(
                crate::StateRow::always(
                    crate::State::MAGIC_IMMUNE.union(crate::State::DEBUFF_IMMUNE),
                ),
            ),
        EffectDef {
            per_source: true,
            ..debuff(147, "modifier_lion_finger_of_death")
        },
        EffectDef {
            per_source: true,
            ..debuff(148, "modifier_lion_finger_of_death_delay")
        },
        gathered(149, "modifier_lion_finger_of_death_kill_counter"),
        buff(150, "modifier_lion_finger_punch").with_stat(stats::finger_punch),
        fleeting(151, "modifier_lion_to_hell_and_back_buff"),
        fleeting(152, "modifier_lion_to_hell_and_back_respawn_buff"),
    ],
    data: &data::NPC_DOTA_HERO_LION,
    ability_data: data::ABILITY_ROWS,
};
