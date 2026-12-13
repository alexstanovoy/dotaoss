unit!(970);

const ASTRAL_SPIRIT: crate::ScriptData = crate::unit_data::ELDER_TITAN_ANCESTRAL_SPIRIT_UNIT;

pub const ASTRAL_SPIRIT_UNIT: UnitDef = UnitDef {
    template: crate::Template::Unit("npc_dota_elder_titan_ancestral_spirit"),
    kind: UnitKind::CreepNeutral,
    creep_hero: true,
    blocks_camp: false,
    max_hp: ASTRAL_SPIRIT.first("StatusHealth").int(),
    move_speed: ASTRAL_SPIRIT.first("MovementSpeed").int(),
    day_vision: ASTRAL_SPIRIT.first("VisionDaytimeRange").int(),
    night_vision: ASTRAL_SPIRIT.first("VisionNighttimeRange").int(),
    turn_rate: crate::rules::TURN_RATE_BRADS,
    collision: crate::rules::COURIER_COLLISION,
    bound: crate::rules::COURIER_BOUND,
    invulnerable: true,
    forced_move_immune: true,
    ancient: true,
    tree_walking: true,
    innate: &[crate::ModifierKind::Phased],
    ..crate::unit::BARE_UNIT
};

/// Astral Spirit's Echo Stomp from the hero script in client 6997.
pub const ELDER_TITAN_ECHO_STOMP_SPIRIT: AbilityData = AbilityData {
    key: "elder_titan_echo_stomp_spirit",
    damage: Some(DamageKind::Magical),
    values: &[
        V::plain_aoe("radius", &[D::of("475")]),
        V::plain(
            "sleep_duration",
            &[D::of("2"), D::of("2.8"), D::of("3.6"), D::of("4.4")],
        ),
        V::with(
            "stomp_damage",
            &[D::of("65"), D::of("110"), D::of("155"), D::of("200")],
            &[(
                "special_bonus_unique_elder_titan_2",
                Bonus::Add(&[D::of("65")]),
            )],
        ),
        V::with(
            "wake_damage_limit",
            &[D::of("100"), D::of("150"), D::of("200"), D::of("250")],
            &[(
                "special_bonus_unique_elder_titan_4",
                Bonus::Add(&[D::of("210")]),
            )],
        ),
    ],
    ..AbilityData::DEFAULT
};

/// The values of [`ELDER_TITAN_ECHO_STOMP_SPIRIT`] a stomp reads, which the generated tables do
/// not carry.
#[derive(Clone, Copy, Debug)]
pub struct EchoStompSpiritValues {
    pub radius: Lv,
    pub sleep_duration: Lv,
    pub stomp_damage: Lv,
    pub wake_damage_limit: Lv,
}

/// The values of [`ELDER_TITAN_ECHO_STOMP_SPIRIT`].
pub const ELDER_TITAN_ECHO_STOMP_SPIRIT_V: EchoStompSpiritValues = EchoStompSpiritValues {
    radius: Lv::plain(ELDER_TITAN_ECHO_STOMP_SPIRIT.value("radius")),
    sleep_duration: Lv::plain(ELDER_TITAN_ECHO_STOMP_SPIRIT.value("sleep_duration")),
    stomp_damage: Lv::new(
        ELDER_TITAN_ECHO_STOMP_SPIRIT.value("stomp_damage"),
        &[R::talent(0, "special_bonus_unique_elder_titan_2")],
    ),
    wake_damage_limit: Lv::new(
        ELDER_TITAN_ECHO_STOMP_SPIRIT.value("wake_damage_limit"),
        &[R::talent(2, "special_bonus_unique_elder_titan_4")],
    ),
};

abilities!(
    ECHO_STOMP.with_behavior_flags(crate::Behavior::ALT_CASTABLE),
    ANCESTRAL_SPIRIT,
    NATURAL_ORDER,
    MOVE_SPIRIT
        .with_hidden(false)
        .with_granted_at(1)
        .with_bar(crate::BarRule::WhileCompanionReady)
        .with_behavior_flags(crate::Behavior::IMMEDIATE)
        .with_behavior_flags(crate::Behavior::IGNORE_CHANNEL)
        .with_behavior_flags(crate::Behavior::IGNORE_SILENCE)
        .with_cast_while_stunned(true),
    RETURN_SPIRIT
        .with_hidden(false)
        .with_granted_at(1)
        .with_behavior_flags(crate::Behavior::IMMEDIATE)
        .with_behavior_flags(crate::Behavior::IGNORE_CHANNEL)
        .with_behavior_flags(crate::Behavior::IGNORE_SILENCE)
        .with_cast_while_stunned(true),
    EARTH_SPLITTER,
);

pub const TALENT_CLEAVE_40: AbilityDef = ability_from_data(
    AbilityId::TALENT_CLEAVE_40,
    &super::shared_talents_data::SPECIAL_BONUS_CLEAVE_40,
)
.with_hidden(true);

abilities!(MOMENTUM.with_granted_at(1),);

pub const HERO_DEF: HeroDef = hero_def!(
    data,
    [
        ECHO_STOMP,
        ANCESTRAL_SPIRIT,
        NATURAL_ORDER,
        MOVE_SPIRIT,
        RETURN_SPIRIT,
        EARTH_SPLITTER,
        MOMENTUM,
    ],
    MOMENTUM,
    None
);

const EFFECTS: &[EffectDef] = &[
    EffectDef {
        strong_dispellable: true,
        ..effect!(debuff, ECHO_STOMP_SLEEP).with_states(crate::StateRow::always(
            crate::State::STUNNED.union(crate::State::DISARMED),
        ))
    },
    EffectDef {
        dispellable: true,
        ..effect!(buff, ANCESTRAL_SPIRIT_BUFF).with_stat(stats::ancestral_spirit_buff)
    },
    effect!(buff, ANCESTRAL_SPIRIT_IMMUNITY)
        .with_stat(stats::ancestral_spirit_immunity)
        .with_states(crate::StateRow::always(crate::State::DEBUFF_IMMUNE)),
    EffectDef {
        per_source: true,
        ..effect!(debuff, NATURAL_ORDER_ARMOR)
    },
    EffectDef {
        per_source: true,
        ..effect!(debuff, NATURAL_ORDER_MAGIC_RESIST)
    },
    effect!(dispellable_debuff, EARTH_SPLITTER).with_stat(stats::earth_splitter),
];

hero_entry!(
    HERO_DEF,
    &[
        ECHO_STOMP,
        ANCESTRAL_SPIRIT,
        NATURAL_ORDER,
        MOVE_SPIRIT,
        RETURN_SPIRIT,
        TALENT_CLEAVE_40,
        EARTH_SPLITTER,
        MOMENTUM,
    ],
    EFFECTS,
);

#[cfg(test)]
#[test]
fn astral_spirit_base_fields_follow_its_unit_row() {
    let row = ASTRAL_SPIRIT;
    for (field, actual) in [
        ("StatusHealth", ASTRAL_SPIRIT_UNIT.max_hp),
        ("MovementSpeed", ASTRAL_SPIRIT_UNIT.move_speed),
        ("VisionDaytimeRange", ASTRAL_SPIRIT_UNIT.day_vision),
        ("VisionNighttimeRange", ASTRAL_SPIRIT_UNIT.night_vision),
    ] {
        assert_eq!(actual, row.first(field).int(), "{} {field}", row.key);
    }
}
