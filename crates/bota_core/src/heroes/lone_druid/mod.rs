//! Lone Druid (`npc_dota_hero_lone_druid`) and his Spirit Bear, Dota 7.42a.

pub mod data;

use bota_proto::{AbilityId, Attributes, EffectId, Fixed, HeroId, UnitKind};

use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, AbilityValue as V, Behavior as B, Bonus, BonusRef, Dec as D,
    EffectDef, GoldRange, Growth, HeroDef, Lv, Ms, UnitDef, ability_from_data, per_tick_of,
    turn_rate_brads, unit_from_hero_data,
};

pub const LONE_DRUID: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_LONE_DRUID, 540);

/// `npc_dota_lone_druid_bear1` from `npc_units.txt`, its health, attack time, armor, magic
/// resistance and speed as Summon Spirit Bear's values give them. It starts with no attributes
/// and gains 4.5 / 4.5 / 0.5 per druid level; universal, so its primary attribute is absent.
/// The script has no attack backswing, so the rest of the 1.5 s attack time is used.
pub const SPIRIT_BEAR_UNIT: UnitDef = UnitDef {
    kind: UnitKind::CreepNeutral,
    creep_hero: true,
    attributes: Attributes::ZERO,
    primary: None,
    max_hp: data::LONE_DRUID_SPIRIT_BEAR_V.bear_hp.first().int(),
    max_mana: 300,
    hp_regen: per_tick_of(D::of("1.5")),
    mana_regen: per_tick_of(D::of("0.5")),
    damage: 28,
    damage_spread: 0,
    attack_range: 150,
    acquisition: 500,
    attack_time: data::LONE_DRUID_SPIRIT_BEAR_V.bear_bat.first().0 as u32,
    attack_speed: 110,
    attack_point: 430,
    attack_backswing: 570,
    projectile_speed: None,
    armor: data::LONE_DRUID_SPIRIT_BEAR_V.bear_armor.first().int(),
    magic_resist_pct: data::LONE_DRUID_SPIRIT_BEAR_V
        .bear_magic_resistance
        .first()
        .int(),
    move_speed: data::LONE_DRUID_SPIRIT_BEAR_V.bear_movespeed.first().int(),
    turn_rate: turn_rate_brads(D::of("0.6")),
    day_vision: 1800,
    night_vision: 800,
    collision: 70,
    bound: 70,
    bounty_gold: GoldRange::exactly(300),
    bounty_xp: 300,
    per_level: Growth {
        attributes: Attributes {
            strength: Fixed::from_ratio(9, 2),
            agility: Fixed::from_ratio(9, 2),
            intelligence: Fixed::from_ratio(1, 2),
        },
        ..crate::unit::NO_GROWTH
    },
    ..crate::unit::BARE_UNIT
};

pub const ENTANGLE: AbilityDef =
    ability_from_data(AbilityId::LONE_DRUID_ENTANGLE, &data::LONE_DRUID_ENTANGLE);
pub const SPIRIT_LINK: AbilityDef = ability_from_data(
    AbilityId::LONE_DRUID_SPIRIT_LINK,
    &data::LONE_DRUID_SPIRIT_LINK,
);
pub const SAVAGE_ROAR: AbilityDef = ability_from_data(
    AbilityId::LONE_DRUID_SAVAGE_ROAR,
    &data::LONE_DRUID_SAVAGE_ROAR,
);
pub const SPIRIT_BEAR: AbilityDef =
    ability_from_data(AbilityId::SPIRIT_BEAR, &data::LONE_DRUID_SPIRIT_BEAR)
        .with_granted_at(1)
        .unstealable();
pub const TRUE_FORM: AbilityDef =
    ability_from_data(AbilityId::LONE_DRUID_TRUE_FORM, &data::LONE_DRUID_TRUE_FORM);

/// The Spirit Bear's own talent tree: `npc_dota_lone_druid_bear1`'s `Ability10` to `Ability17`
/// in [`bota_proto::TalentSlot`] order, each tier's odd `AbilityN` first, as the importer
/// orders a hero's. The bear learns it on its own at its druid's talent levels, apart from the
/// druid's tree.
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
/// The slots of [`SPIRIT_BEAR_TALENTS`] the bear's own values name.
const ENTANGLED_SLOT: u8 = 6;
const DEMOLISH_SLOT: u8 = 7;

const _: () = {
    use crate::item_data::str_eq;
    assert!(str_eq(
        SPIRIT_BEAR_TALENTS[ENTANGLED_SLOT as usize],
        ENTANGLED_TALENT
    ));
    assert!(str_eq(
        SPIRIT_BEAR_TALENTS[DEMOLISH_SLOT as usize],
        DEMOLISH_TALENT
    ));
};

/// `lone_druid_spirit_bear_return` from the hero script. Its channel and cooldown are values,
/// so the bear's Return talent shortens them.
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

/// `lone_druid_spirit_bear_entangle` (Entangling Claws) from the hero script.
pub const LONE_DRUID_SPIRIT_BEAR_ENTANGLE: AbilityData = AbilityData {
    key: "lone_druid_spirit_bear_entangle",
    behavior: B::PASSIVE.and(B::NOT_LEARNABLE),
    damage: Some(bota_proto::DamageKind::Magical),
    pierces_immunity: Some(true),
    dispel: crate::Dispel::Basic,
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
    dispel: crate::Dispel::Basic,
    cast_point: &[Ms::secs("0.1")],
    cooldown: &[
        Ms::secs("38"),
        Ms::secs("32"),
        Ms::secs("26"),
        Ms::secs("20"),
    ],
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

/// `special_bonus_hp_500` from `npc_abilities.txt`: a generic talent of the bear's tree that no
/// imported hero's tree holds, so the shared talent table lacks it.
pub const SPECIAL_BONUS_HP_500: AbilityData = AbilityData {
    key: "special_bonus_hp_500",
    behavior: B::PASSIVE,
    max_level: 1,
    values: &[V::plain("value", &[D::of("500")])],
    ..AbilityData::DEFAULT
};

/// `lone_druid_spirit_bear_spirit_link` from the hero script: the druid's numbers.
pub const LONE_DRUID_SPIRIT_BEAR_SPIRIT_LINK: AbilityData = AbilityData {
    key: "lone_druid_spirit_bear_spirit_link",
    behavior: B::PASSIVE.and(B::NOT_LEARNABLE),
    ..data::LONE_DRUID_SPIRIT_LINK
};

/// The radius of the bear's Savage Roar: a value of [`LONE_DRUID_SAVAGE_ROAR_BEAR`], which the
/// generated tables do not carry, widened by the druid's talent.
pub const LONE_DRUID_SAVAGE_ROAR_BEAR_RADIUS: Lv = Lv::new(
    LONE_DRUID_SAVAGE_ROAR_BEAR.value("radius"),
    &[BonusRef::talent(
        5,
        "special_bonus_unique_lone_druid_savage_roar_aoe",
    )],
);
/// How long the bear's Savage Roar frightens: a value of [`LONE_DRUID_SAVAGE_ROAR_BEAR`].
pub const LONE_DRUID_SAVAGE_ROAR_BEAR_DURATION: Lv =
    Lv::plain(LONE_DRUID_SAVAGE_ROAR_BEAR.value("duration"));
/// How much faster the bear's Savage Roar sends its victims home: a value of
/// [`LONE_DRUID_SAVAGE_ROAR_BEAR`].
pub const LONE_DRUID_SAVAGE_ROAR_BEAR_BONUS_SPEED: Lv =
    Lv::plain(LONE_DRUID_SAVAGE_ROAR_BEAR.value("bonus_speed"));
/// Demolish's extra damage to buildings, in percent: a value of
/// [`LONE_DRUID_SPIRIT_BEAR_DEMOLISH`] with the bear's own talent, read on the bear.
pub const LONE_DRUID_SPIRIT_BEAR_DEMOLISH_BONUS: Lv = Lv::new(
    LONE_DRUID_SPIRIT_BEAR_DEMOLISH.value("bonus_building_damage"),
    &[BonusRef::talent(DEMOLISH_SLOT, DEMOLISH_TALENT)],
);
/// The bear's extra damage to entangled units, in percent: none until the bear learns its
/// talent, a value of [`LONE_DRUID_SPIRIT_BEAR_DEMOLISH`] read on the bear.
pub const LONE_DRUID_SPIRIT_BEAR_ENTANGLED_BONUS: Lv = Lv::new(
    LONE_DRUID_SPIRIT_BEAR_DEMOLISH.value("bonus_damage_against_entangled"),
    &[BonusRef::talent(ENTANGLED_SLOT, ENTANGLED_TALENT)],
);

pub const SPIRIT_BEAR_RETURN: AbilityDef = ability_from_data(
    AbilityId::SPIRIT_BEAR_RETURN,
    &LONE_DRUID_SPIRIT_BEAR_RETURN,
);
pub const SPIRIT_BEAR_ENTANGLE: AbilityDef = ability_from_data(
    AbilityId::SPIRIT_BEAR_ENTANGLE,
    &LONE_DRUID_SPIRIT_BEAR_ENTANGLE,
);
pub const SAVAGE_ROAR_BEAR: AbilityDef =
    ability_from_data(AbilityId::SAVAGE_ROAR_BEAR, &LONE_DRUID_SAVAGE_ROAR_BEAR);
pub const SPIRIT_BEAR_DEMOLISH: AbilityDef = ability_from_data(
    AbilityId::SPIRIT_BEAR_DEMOLISH,
    &LONE_DRUID_SPIRIT_BEAR_DEMOLISH,
);
pub const SPIRIT_BEAR_SPIRIT_LINK: AbilityDef = ability_from_data(
    AbilityId::SPIRIT_BEAR_SPIRIT_LINK,
    &LONE_DRUID_SPIRIT_BEAR_SPIRIT_LINK,
);

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::LONE_DRUID,
    key: data::NPC_DOTA_HERO_LONE_DRUID.key,
    unit: &LONE_DRUID,
    abilities: &[
        AbilityId::LONE_DRUID_ENTANGLE,
        AbilityId::LONE_DRUID_SPIRIT_LINK,
        AbilityId::LONE_DRUID_SAVAGE_ROAR,
        AbilityId::SPIRIT_BEAR,
        AbilityId::LONE_DRUID_TRUE_FORM,
    ],
    innate: Some(AbilityId::SPIRIT_BEAR),
    talents: None,
};

const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(
        EffectId::LONE_DRUID_ENTANGLED.0,
        "modifier_lone_druid_spirit_bear_entangle_effect",
    ),
    buff(
        EffectId::LONE_DRUID_ENTANGLE_BUFF.0,
        "modifier_lone_druid_entangle_buff",
    ),
    dispellable_debuff(
        EffectId::LONE_DRUID_SAVAGE_ROAR_FEAR.0,
        "modifier_lone_druid_savage_roar",
    ),
    buff(
        EffectId::LONE_DRUID_SPIRIT_LINK_SPEED.0,
        "modifier_lone_druid_spirit_link",
    ),
    EffectDef {
        inherited_by_illusions: true,
        ..buff(
            EffectId::LONE_DRUID_TRUE_FORM.0,
            "modifier_lone_druid_true_form",
        )
    },
    buff(
        EffectId::SPIRIT_BEAR_RETURN.0,
        "modifier_lone_druid_spirit_bear_return",
    ),
];

const EXTRA_ROWS: [&AbilityData; 6] = [
    &LONE_DRUID_SPIRIT_BEAR_RETURN,
    &LONE_DRUID_SPIRIT_BEAR_ENTANGLE,
    &LONE_DRUID_SAVAGE_ROAR_BEAR,
    &LONE_DRUID_SPIRIT_BEAR_DEMOLISH,
    &LONE_DRUID_SPIRIT_BEAR_SPIRIT_LINK,
    &SPECIAL_BONUS_HP_500,
];

const ABILITY_DATA: [&AbilityData; data::ABILITY_ROWS.len() + EXTRA_ROWS.len()] = {
    let mut out = [&AbilityData::DEFAULT; data::ABILITY_ROWS.len() + EXTRA_ROWS.len()];
    let mut i = 0;
    while i < data::ABILITY_ROWS.len() {
        out[i] = data::ABILITY_ROWS[i];
        i += 1;
    }
    let mut j = 0;
    while j < EXTRA_ROWS.len() {
        out[i + j] = EXTRA_ROWS[j];
        j += 1;
    }
    out
};

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        ENTANGLE,
        SPIRIT_LINK,
        SAVAGE_ROAR,
        SPIRIT_BEAR,
        TRUE_FORM,
        SPIRIT_BEAR_RETURN,
        SPIRIT_BEAR_ENTANGLE,
        SAVAGE_ROAR_BEAR,
        SPIRIT_BEAR_DEMOLISH,
        SPIRIT_BEAR_SPIRIT_LINK,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_LONE_DRUID,
    ability_data: &ABILITY_DATA,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{StatTalent, stat_talent};

    /// Each of the bear's five generic talents is a stat the derive step adds.
    #[test]
    fn the_bears_generic_talents_resolve_to_their_stats() {
        let generic = [
            (0, StatTalent::MagicResistance(10)),
            (1, StatTalent::MovementSpeed(15)),
            (2, StatTalent::Armor(4)),
            (4, StatTalent::Hp(500)),
            (5, StatTalent::AttackDamage(30)),
        ];
        for (slot, stat) in generic {
            assert_eq!(stat_talent(SPIRIT_BEAR_TALENTS[slot]), Some(stat), "{slot}");
        }
    }

    /// Each of the bear's three unique talents is a bonus of a value of the bear's own rows.
    #[test]
    fn the_bears_unique_talents_are_read_by_its_own_values() {
        let named = |key: &str, row: &AbilityData| {
            row.values
                .iter()
                .any(|value| value.bonuses.iter().any(|(bonus, _)| *bonus == key))
        };
        let rows = [
            &LONE_DRUID_SPIRIT_BEAR_RETURN,
            &LONE_DRUID_SPIRIT_BEAR_DEMOLISH,
        ];
        for slot in [3, 6, 7] {
            let key = SPIRIT_BEAR_TALENTS[slot];
            assert!(stat_talent(key).is_none(), "{key}");
            assert!(rows.iter().any(|row| named(key, row)), "{key}");
        }
        let demolish = LONE_DRUID_SPIRIT_BEAR_DEMOLISH_BONUS.bonus;
        assert_eq!(demolish, [BonusRef::talent(7, SPIRIT_BEAR_TALENTS[7])]);
        let entangled = LONE_DRUID_SPIRIT_BEAR_ENTANGLED_BONUS.bonus;
        assert_eq!(entangled, [BonusRef::talent(6, SPIRIT_BEAR_TALENTS[6])]);
    }

    /// The bear's tree holds none of the druid's talents.
    #[test]
    fn the_bears_tree_shares_no_talent_with_the_druids() {
        let druid = &data::NPC_DOTA_HERO_LONE_DRUID.talents;
        assert!(SPIRIT_BEAR_TALENTS.iter().all(|key| !druid.contains(key)));
    }
}
