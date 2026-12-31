//! Companion and sub-unit abilities whose script rows live beside their owning hero scripts
//! rather than inside the hero's slotted `data.rs` table (Elder Titan's Astral Spirit,
//! Lone Druid's Spirit Bear, and Visage's Familiar / Cloak Stone Form).

use dotaoss_proto::DamageKind;

use crate::heroes::{lone_druid, visage};
use crate::{
    AbilityData, AbilityValue as V, Behavior as B, Bonus, BonusRef, Dec as D, Dispel, Lv, Ms,
    str_eq,
};

/// Astral Spirit's Echo Stomp from Elder Titan's hero script.
pub const ELDER_TITAN_ECHO_STOMP_SPIRIT: AbilityData = AbilityData {
    key: "elder_titan_echo_stomp_spirit",
    behavior: B::NO_TARGET.and(B::CHANNELLED),
    cast_point: &[Ms::secs("0")],
    cast_range: &[500],
    channel: &[Ms::secs("1.3")],
    cooldown: &[
        Ms::secs("14"),
        Ms::secs("13"),
        Ms::secs("12"),
        Ms::secs("11"),
    ],
    mana: &[0],
    damage: Some(DamageKind::Magical),
    pierces_immunity: Some(false),
    dispel: Dispel::Strong,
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

/// The values of [`ELDER_TITAN_ECHO_STOMP_SPIRIT`].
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
        &[BonusRef::talent(0, "special_bonus_unique_elder_titan_2")],
    ),
    wake_damage_limit: Lv::new(
        ELDER_TITAN_ECHO_STOMP_SPIRIT.value("wake_damage_limit"),
        &[BonusRef::talent(2, "special_bonus_unique_elder_titan_4")],
    ),
};

/// Spirit Bear attribute gain per Lone Druid level (`4.5 STR / 4.5 AGI / 0.5 INT`).
pub const SPIRIT_BEAR_ATTR_GAIN: (D, D, D) = (D::of("4.5"), D::of("4.5"), D::of("0.5"));

/// The Spirit Bear's own talent tree (`npc_dota_lone_druid_bear1` `Ability10`..`Ability17`).
pub const SPIRIT_BEAR_TALENTS: [&str; 8] = [
    "special_bonus_magic_resistance_10",
    "special_bonus_movement_speed_15",
    "special_bonus_armor_4",
    RETURN_TALENT,
    "special_bonus_hp_500",
    "special_bonus_attack_damage_30",
    ENTANGLED_TALENT,
    DEMOLISH_TALENT,
];

const RETURN_TALENT: &str = "special_bonus_unique_lone_druid_spirit_bear_return_cd";
const ENTANGLED_TALENT: &str =
    "special_bonus_unique_lone_druid_spirit_bear_damage_against_entangled";
const DEMOLISH_TALENT: &str = "special_bonus_unique_lone_druid_spirit_bear_demolish";
const ENTANGLED_SLOT: u8 = 6;
const DEMOLISH_SLOT: u8 = 7;

const _: () = {
    assert!(str_eq(
        SPIRIT_BEAR_TALENTS[ENTANGLED_SLOT as usize],
        ENTANGLED_TALENT
    ));
    assert!(str_eq(
        SPIRIT_BEAR_TALENTS[DEMOLISH_SLOT as usize],
        DEMOLISH_TALENT
    ));
};

/// `lone_druid_spirit_bear_return` from the hero script.
pub const LONE_DRUID_SPIRIT_BEAR_RETURN: AbilityData = AbilityData {
    key: "lone_druid_spirit_bear_return",
    behavior: B::NO_TARGET.and(B::ROOT_DISABLES).and(B::CHANNELLED),
    max_level: 1,
    cast_point: &[Ms::secs("0")],
    channel: &[Ms::secs("3")],
    cooldown: &[Ms::secs("30")],
    mana: &[0],
    values: &[
        V::with(
            "AbilityChannelTime",
            &[D::of("3")],
            &[(RETURN_TALENT, Bonus::Add(&[D::of("-0.5")]))],
        ),
        V::with(
            "AbilityCooldown",
            &[D::of("30")],
            &[(RETURN_TALENT, Bonus::Set(&[D::of("0.2")]))],
        ),
    ],
    ..AbilityData::DEFAULT
};

/// Summon Lone Druid, granted to Spirit Bear by its equipped Scepter.
pub const LONE_DRUID_SPIRIT_BEAR_SUMMON_DRUID: AbilityData = AbilityData {
    key: "lone_druid_spirit_bear_summon_druid",
    behavior: B::NO_TARGET.and(B::NOT_LEARNABLE),
    max_level: 1,
    cast_point: &[Ms::secs("0.5")],
    cooldown: &[Ms::secs("120")],
    mana: &[100],
    values: &[
        V::plain("AbilityCooldown", &[D::of("120")]),
        V::plain("summon_health_pct", &[D::of("100")]),
        V::plain("summon_mana_pct", &[D::of("100")]),
        V::plain("summon_lockout", &[D::of("0.5")]),
        V::plain("bonus_attack_leash_range", &[D::of("200")]),
        V::plain("attack_leash_range_tooltip", &[D::of("1300")]),
    ],
    ..AbilityData::DEFAULT
};

/// `lone_druid_spirit_bear_entangle` (Entangling Claws) from the hero script.
pub const LONE_DRUID_SPIRIT_BEAR_ENTANGLE: AbilityData = AbilityData {
    key: "lone_druid_spirit_bear_entangle",
    behavior: B::PASSIVE.and(B::NOT_LEARNABLE),
    damage: Some(DamageKind::Magical),
    pierces_immunity: Some(true),
    dispel: Dispel::Basic,
    breakable: Some(true),
    values: &[
        V::plain(
            "entangle_duration",
            &[D::of("1.2"), D::of("1.6"), D::of("2"), D::of("2.4")],
        ),
        V::plain("damage", &[D::of("90")]),
        V::plain(
            "counter_duration",
            &[D::of("7"), D::of("8"), D::of("9"), D::of("10")],
        ),
        V::plain("hits_required", &[D::of("5")]),
    ],
    ..AbilityData::DEFAULT
};

/// `lone_druid_savage_roar_bear` from the hero script.
pub const LONE_DRUID_SAVAGE_ROAR_BEAR: AbilityData = AbilityData {
    key: "lone_druid_savage_roar_bear",
    behavior: B::NO_TARGET.and(B::NOT_LEARNABLE),
    pierces_immunity: Some(false),
    dispel: Dispel::Basic,
    cast_point: &[Ms::secs("0.1")],
    cooldown: lone_druid::LONE_DRUID_SAVAGE_ROAR.cooldown,
    mana: &[50],
    values: &[
        V::with_aoe(
            "radius",
            &[D::of("375")],
            &[(
                "special_bonus_unique_lone_druid_savage_roar_aoe",
                Bonus::Add(&[D::of("150")]),
            )],
        ),
        V::plain("bonus_speed", &[D::of("20")]),
        V::plain(
            "duration",
            &[D::of("1.1"), D::of("1.4"), D::of("1.7"), D::of("2")],
        ),
    ],
    ..AbilityData::DEFAULT
};

/// `lone_druid_spirit_bear_demolish` from the hero script.
pub const LONE_DRUID_SPIRIT_BEAR_DEMOLISH: AbilityData = AbilityData {
    key: "lone_druid_spirit_bear_demolish",
    behavior: B::PASSIVE.and(B::NOT_LEARNABLE),
    max_level: 1,
    breakable: Some(true),
    values: &[
        V::with(
            "bonus_building_damage",
            &[D::of("20")],
            &[(DEMOLISH_TALENT, Bonus::Add(&[D::of("15")]))],
        ),
        V::with(
            "bonus_damage_against_entangled",
            &[D::of("0")],
            &[(ENTANGLED_TALENT, Bonus::Add(&[D::of("15")]))],
        ),
    ],
    ..AbilityData::DEFAULT
};

/// `special_bonus_hp_500` from `npc_abilities.txt`, carried by Spirit Bear's talent tree.
pub const SPECIAL_BONUS_HP_500: AbilityData = AbilityData {
    key: "special_bonus_hp_500",
    behavior: B::PASSIVE,
    max_level: 1,
    values: &[V::plain("value", &[D::of("500")])],
    ..AbilityData::DEFAULT
};

/// `special_bonus_unique_faceless_void_4` from `npc_abilities.txt`, carried by Faceless Void's
/// level 25 talent tree (`+20% Backtrack Chance`).
pub const SPECIAL_BONUS_UNIQUE_FACELESS_VOID_4: AbilityData = AbilityData {
    key: "special_bonus_unique_faceless_void_4",
    behavior: B::PASSIVE,
    max_level: 1,
    values: &[V::plain("dodge_chance_pct", &[D::of("20")])],
    ..AbilityData::DEFAULT
};

/// `lone_druid_spirit_bear_spirit_link` from the hero script.
pub const LONE_DRUID_SPIRIT_BEAR_SPIRIT_LINK: AbilityData = AbilityData {
    key: "lone_druid_spirit_bear_spirit_link",
    behavior: B::PASSIVE.and(B::NOT_LEARNABLE),
    ..lone_druid::LONE_DRUID_SPIRIT_LINK
};

/// The radius of the bear's Savage Roar.
pub const LONE_DRUID_SAVAGE_ROAR_BEAR_RADIUS: Lv = Lv::new(
    LONE_DRUID_SAVAGE_ROAR_BEAR.value("radius"),
    &[BonusRef::talent(
        5,
        "special_bonus_unique_lone_druid_savage_roar_aoe",
    )],
);

/// How long the bear's Savage Roar frightens.
pub const LONE_DRUID_SAVAGE_ROAR_BEAR_DURATION: Lv =
    Lv::plain(LONE_DRUID_SAVAGE_ROAR_BEAR.value("duration"));

/// How much faster the bear's Savage Roar sends its victims home.
pub const LONE_DRUID_SAVAGE_ROAR_BEAR_BONUS_SPEED: Lv =
    Lv::plain(LONE_DRUID_SAVAGE_ROAR_BEAR.value("bonus_speed"));

/// Demolish's extra damage to buildings, in percent.
pub const LONE_DRUID_SPIRIT_BEAR_DEMOLISH_BONUS: Lv = Lv::new(
    LONE_DRUID_SPIRIT_BEAR_DEMOLISH.value("bonus_building_damage"),
    &[BonusRef::talent(DEMOLISH_SLOT, DEMOLISH_TALENT)],
);

/// The bear's extra damage to entangled units, in percent.
pub const LONE_DRUID_SPIRIT_BEAR_ENTANGLED_BONUS: Lv = Lv::new(
    LONE_DRUID_SPIRIT_BEAR_DEMOLISH.value("bonus_damage_against_entangled"),
    &[BonusRef::talent(ENTANGLED_SLOT, ENTANGLED_TALENT)],
);

/// Visage's Gravekeeper's Cloak Shard Stone Form.
pub const VISAGE_CLOAK_STONE_FORM: AbilityData = AbilityData {
    key: "visage_gravekeepers_cloak_stone_form",
    behavior: B::NO_TARGET.and(B::IMMEDIATE),
    max_level: 1,
    ..visage::VISAGE_STONE_FORM_SELF_CAST
};

/// Visage's Familiar Recall sub-ability.
pub const VISAGE_SUMMON_FAMILIARS_RECALL: AbilityData = AbilityData {
    key: "visage_summon_familiars_recall",
    behavior: B::NOT_LEARNABLE
        .and(B::NO_TARGET)
        .and(B::IMMEDIATE)
        .and(B::IGNORE_CHANNEL),
    max_level: 1,
    cooldown: &[Ms::secs("10")],
    values: &[V::plain("recall_duration", &[D::of("4")])],
    ..AbilityData::DEFAULT
};

/// The values of [`VISAGE_CLOAK_STONE_FORM`].
pub const VISAGE_CLOAK_STONE_FORM_V: visage::VisageStoneFormSelfCastValues =
    visage::VisageStoneFormSelfCastValues {
        stun_radius: Lv::plain(VISAGE_CLOAK_STONE_FORM.value("stun_radius")),
        stun_delay: Lv::plain(VISAGE_CLOAK_STONE_FORM.value("stun_delay")),
        stun_damage: Lv::plain(VISAGE_CLOAK_STONE_FORM.value("stun_damage")),
        stun_duration: Lv::plain(VISAGE_CLOAK_STONE_FORM.value("stun_duration")),
        stone_duration: Lv::plain(VISAGE_CLOAK_STONE_FORM.value("stone_duration")),
        hp_regen: Lv::plain(VISAGE_CLOAK_STONE_FORM.value("hp_regen")),
    };

/// How long a familiar takes to recall.
pub const VISAGE_SUMMON_FAMILIARS_RECALL_DURATION: Lv =
    Lv::plain(VISAGE_SUMMON_FAMILIARS_RECALL.value("recall_duration"));
