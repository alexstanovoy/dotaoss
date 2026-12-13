unit!(850);

/// Destroyable Ignis Fatuus beacon summoned by Aghanim's Scepter Will-O-Wisp.
pub const WILL_O_WISP_UNIT: UnitDef = UnitDef {
    template: crate::Template::Unit("npc_dota_ignis_fatuus"),
    kind: UnitKind::Ward,
    max_hp: 8,
    max_mana: 0,
    damage: 0,
    damage_spread: 0,
    attack_range: 0,
    acquisition: 0,
    attack_time: 0,
    attack_speed: 0,
    attack_point: 0,
    attack_backswing: 0,
    armor: 0,
    magic_resist_pct: 0,
    move_speed: 0,
    turn_rate: crate::rules::TURN_RATE_BRADS,
    day_vision: 1800,
    night_vision: 800,
    collision: crate::rules::HERO_COLLISION,
    bound: crate::rules::HERO_BOUND,
    bounty_gold: GoldRange::exactly(100),
    bounty_xp: 0,
    hit_count: Some(HitCount::pips(false)),
    ..crate::unit::BARE_UNIT
};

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
