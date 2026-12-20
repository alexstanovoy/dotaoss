unit!(850);

/// Destroyable Ignis Fatuus beacon (`npc_dota_ignis_fatuus`) summoned by Aghanim's Scepter
/// Will-O-Wisp, with hit count and gold bounty from `keeper_of_the_light_will_o_wisp`.
pub const WILL_O_WISP_UNIT: UnitDef = crate::unit_data::IGNIS_FATUUS_DEF
    .with_kind(UnitKind::Ward)
    .with_max_hp(data::KEEPER_OF_THE_LIGHT_WILL_O_WISP_V.hit_count.first().int())
    .with_attack_speed(0)
    .with_turn_rate(crate::rules::TURN_RATE_BRADS)
    .with_bounty_gold(GoldRange::exactly(
        data::KEEPER_OF_THE_LIGHT_WILL_O_WISP_V.bounty.first().int(),
    ))
    .with_hit_count(Some(HitCount::pips(false)));

abilities!(
    imported,
    BLINDING_LIGHT.with_cast_range(CastRange::Levels(
        data::KEEPER_OF_THE_LIGHT_BLINDING_LIGHT.cast_range,
    )),
    SOLAR_BIND
        .with_hidden(false)
        .with_block(BlockTiming::Cast)
        .with_bar(crate::BarRule::WhileEffect(dotaoss_proto::EffectId::SPIRIT_FORM)),
    WILL_O_WISP.with_scepter(true).with_hidden(false),
    ILLUMINATE_END
        .with_hidden(false)
        .with_behavior_flags(crate::Behavior::IMMEDIATE)
        .with_behavior_flags(crate::Behavior::IGNORE_CHANNEL),
    BRIGHT_SPEED.with_granted_at(1),
);

pub const HERO_DEF: HeroDef = hero_def!(data, imported, BRIGHT_SPEED, None);

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, BLINDING_LIGHT).with_stat(stats::blinding_light),
    effect!(dispellable_debuff, SOLAR_BIND).with_stat(stats::solar_bind),
    effect!(buff, SPIRIT_FORM).with_stat(stats::spirit_form),
    EffectDef {
        per_source: true,
        ..effect!(dispellable_debuff, WILL_O_WISP).with_states(crate::StateRow::always(
            crate::State::ROOTED
                .union(crate::State::DISARMED)
                .union(crate::State::SILENCED)
                .union(crate::State::MUTED)
                .union(crate::State::PHASED),
        ))
    },
    effect!(buff, WILL_O_WISP_BEACON),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
