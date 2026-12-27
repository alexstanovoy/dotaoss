use crate::{State, StateRow};
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        DEATH_PULSE,
        GHOST_SHROUD,
        HEARTSTOPPER_AURA,
        DEATH_SEEKER,
        SADIST,
        REAPERS_SCYTHE,
    ],
    effects: &[
        EffectDef {
            dispellable: true,
            states: StateRow::always(State::ETHEREAL),
            ..buff(242, "modifier_necrolyte_ghost_shroud_active")
        },
        debuff(243, "modifier_necrolyte_ghost_shroud_aura_effect")
            .with_stat(stats::ghost_shroud_aura),
        EffectDef {
            resist: crate::Resist::Fixed,
            ..debuff(244, "modifier_necrolyte_heartstopper_aura_effect")
                .with_immunity(crate::ImmunityPolicy::Pierces)
        },
        EffectDef {
            resist: crate::Resist::Fixed,
            states: StateRow::always(State::STUNNED),
            ..debuff(245, "modifier_necrolyte_reapers_scythe")
        },
        gathered(246, "modifier_necrolyte_reapers_scythe_kill_counter"),
        EffectDef {
            stack: crate::StackPolicy::Multiple,
            ..buff(247, "modifier_necrolyte_sadist_counter")
        },
        buff(248, "modifier_necrolyte_death_seeker")
            .with_states(
                StateRow::always(
                    State::STUNNED
                        .union(State::OUT_OF_GAME)
                        .union(State::INVULNERABLE)
                        .union(State::PHASED)
                        .union(State::HIDDEN_BODY)
                        .union(State::CONCEALED)
                        .union(State::TRUESIGHT_IMMUNE),
                ),
            ),
    ],
    data: &data::NPC_DOTA_HERO_NECROLYTE,
    ability_data: data::ABILITY_ROWS,
};
