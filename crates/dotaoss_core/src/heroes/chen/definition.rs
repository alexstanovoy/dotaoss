unit!(510);

/// Chen's starting melee lane creep Zealot (`npc_dota_chen_zealot` from `npc_units.txt`).
/// Creep-hero status is granted dynamically while anointed (lost if Chen anoints another unit).
pub const CHEN_ZEALOT_UNIT: UnitDef = crate::unit_data::CHEN_ZEALOT_DEF
    .with_kind(UnitKind::CreepMelee)
    .with_attack_backswing(
        crate::unit_data::CHEN_ZEALOT_DEF.attack_time
            - crate::unit_data::CHEN_ZEALOT_DEF.attack_point,
    );

abilities!(PENITENCE.with_block(BlockTiming::Impact),);

/// Chen can convert a creep, dismiss a convert or recall his army to himself.
abilities!(
    HOLY_PERSUASION.with_targets(TargetFilter::HEROES_AND_BASIC),
    DIVINE_FAVOR,
    ZEALOT.with_granted_at(1),
    HAND_OF_GOD,
);

/// The buttons carried by Chen's converts (Anoint) and Anointed Zealot (Martyrdom).
abilities!(
    ANOINT.with_procs_magic_stick(false).with_granted_at(1),
    MARTYRDOM
        .with_block(BlockTiming::Impact)
        .with_procs_magic_stick(false)
        .with_granted_at(1),
);

pub const HERO_DEF: HeroDef = hero_def!(
    data,
    [
        PENITENCE,
        HOLY_PERSUASION,
        DIVINE_FAVOR,
        ZEALOT,
        HAND_OF_GOD
    ],
    ZEALOT,
    None
);

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, PENITENCE).with_stat(stats::penitence),
    effect!(buff, PENITENCE_ATTACK_SPEED).with_stat(stats::penitence_attack_speed),
    effect!(buff, DIVINE_FAVOR_AURA).with_stat(stats::divine_favor_aura),
    effect!(buff, DIVINE_FAVOR).with_stat(stats::divine_favor),
    EffectDef {
        dispellable: true,
        ..effect!(buff, HAND_OF_GOD)
    },
    effect!(buff, HAND_OF_GOD_SCEPTER).with_stat(stats::hand_of_god_scepter),
    effect!(buff, HOLY_PERSUASION).with_stat(stats::holy_persuasion),
    effect!(buff, HOLY_PERSUASION_TELEPORT),
    effect!(buff, ANOINT),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
