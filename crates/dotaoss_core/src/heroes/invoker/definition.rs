unit!(700);

/// The orbs in the order a recipe counts them.
pub const ORBS: [AbilityId; 3] = [AbilityId::QUAS, AbilityId::WEX, AbilityId::EXORT];

/// The ten spells Invoke makes, in the order of the hero script's slots.
pub const INVOKED_SPELLS: [AbilityId; 10] = [
    AbilityId::COLD_SNAP,
    AbilityId::GHOST_WALK,
    AbilityId::TORNADO,
    AbilityId::EMP,
    AbilityId::ALACRITY,
    AbilityId::CHAOS_METEOR,
    AbilityId::SUN_STRIKE,
    AbilityId::FORGE_SPIRIT,
    AbilityId::ICE_WALL,
    AbilityId::DEAFENING_BLAST,
];

/// How many Quas, Wex and Exort orbs make each of [`INVOKED_SPELLS`].
const RECIPES: [[u8; 3]; 10] = [
    [3, 0, 0],
    [2, 1, 0],
    [1, 2, 0],
    [0, 3, 0],
    [0, 2, 1],
    [0, 1, 2],
    [0, 0, 3],
    [1, 0, 2],
    [2, 0, 1],
    [1, 1, 1],
];

/// The spell three orbs make, whatever their order: `counts` holds how many of each of
/// [`ORBS`] are active.
#[must_use]
pub const fn invoked_spell(counts: [u8; 3]) -> Option<AbilityId> {
    let mut at = 0;
    while at < RECIPES.len() {
        let recipe = RECIPES[at];
        if recipe[0] == counts[0] && recipe[1] == counts[1] && recipe[2] == counts[2] {
            return Some(INVOKED_SPELLS[at]);
        }
        at += 1;
    }
    None
}

/// The orbs a spell is made of, counted as [`invoked_spell`] counts them.
#[must_use]
pub const fn recipe(spell: AbilityId) -> Option<[u8; 3]> {
    let mut at = 0;
    while at < INVOKED_SPELLS.len() {
        if INVOKED_SPELLS[at].0 == spell.0 {
            return Some(RECIPES[at]);
        }
        at += 1;
    }
    None
}

/// The orb whose level a [`LevelKey`] reads, if it reads one.
#[must_use]
pub const fn orb_of(key: LevelKey) -> Option<AbilityId> {
    match key {
        LevelKey::Rank => None,
        LevelKey::Quas => Some(AbilityId::QUAS),
        LevelKey::Wex => Some(AbilityId::WEX),
        LevelKey::Exort => Some(AbilityId::EXORT),
    }
}

/// The most orb levels a spell value lists: eight ranks and the one Aghanim's Scepter adds.
pub const ORB_VALUE_LEVELS: usize = 9;

/// How many numbered options Invoker's Aghanim's Scepter and Shard each offer
/// (`ScepterUpgradeID`, `ShardUpgradeID` 1 to 3), of which a body plays one of each.
pub const UPGRADE_OPTIONS: u8 = 3;

const fn spirit_value(value: &crate::Lv, at: usize) -> i32 {
    value.at(at).int()
}

const fn unit_dec(key: &str) -> crate::Dec {
    crate::unit_data::INVOKER_FORGED_SPIRIT_UNIT.value(key)[0]
}

const fn unit_value(key: &str) -> i32 {
    unit_dec(key).int()
}

/// A Forged Spirit made at orb levels `quas` and `exort` (counted from zero): its hit points
/// and attack range follow Quas, its damage, mana and armor Exort.
const fn forged_spirit(quas: usize, exort: usize) -> UnitDef {
    UnitDef {
        template: crate::Template::Unit("npc_dota_invoker_forged_spirit"),
        kind: UnitKind::CreepNeutral,
        max_hp: spirit_value(&data::INVOKER_FORGE_SPIRIT_V.spirit_hp, quas),
        max_mana: spirit_value(&data::INVOKER_FORGE_SPIRIT_V.spirit_mana, exort),
        hp_regen: crate::per_tick_of(unit_dec("StatusHealthRegen")),
        mana_regen: crate::per_tick_of(unit_dec("StatusManaRegen")),
        damage: spirit_value(&data::INVOKER_FORGE_SPIRIT_V.spirit_damage, exort),
        damage_spread: 0,
        attack_range: spirit_value(&data::INVOKER_FORGE_SPIRIT_V.spirit_attack_range, quas),
        acquisition: unit_value("AttackAcquisitionRange"),
        attack_time: unit_dec("AttackRate").0 as u32,
        attack_speed: 100,
        attack_point: unit_dec("AttackAnimationPoint").0 as u32,
        attack_backswing: 400,
        projectile_speed: Some(unit_value("ProjectileSpeed")),
        armor: spirit_value(&data::INVOKER_FORGE_SPIRIT_V.spirit_armor, exort),
        magic_resist_pct: unit_value("MagicalResistance"),
        move_speed: unit_value("MovementSpeed"),
        turn_rate: crate::rules::TURN_RATE_BRADS,
        day_vision: unit_value("VisionDaytimeRange"),
        night_vision: unit_value("VisionNighttimeRange"),
        collision: crate::rules::MELEE_CREEP_COLLISION,
        bound: crate::rules::MELEE_CREEP_BOUND,
        bounty_gold: GoldRange {
            min: unit_value("BountyGoldMin"),
            max: unit_value("BountyGoldMax"),
        },
        bounty_xp: unit_value("BountyXP"),
        ..crate::unit::BARE_UNIT
    }
}

const fn forged_spirit_row(quas: usize) -> [UnitDef; ORB_VALUE_LEVELS] {
    let mut row = [forged_spirit(quas, 0); ORB_VALUE_LEVELS];
    let mut exort = 1;
    while exort < ORB_VALUE_LEVELS {
        row[exort] = forged_spirit(quas, exort);
        exort += 1;
    }
    row
}

/// Every Forged Spirit, by Quas and then Exort level counted from zero.
pub static FORGED_SPIRIT_UNITS: [[UnitDef; ORB_VALUE_LEVELS]; ORB_VALUE_LEVELS] = {
    let mut table = [forged_spirit_row(0); ORB_VALUE_LEVELS];
    let mut quas = 1;
    while quas < ORB_VALUE_LEVELS {
        table[quas] = forged_spirit_row(quas);
        quas += 1;
    }
    table
};

/// The orbs are spells of Invoker's kit, not to be stolen: a stolen orb's instances would
/// outlive the steal.
abilities!(QUAS.unstealable(), WEX.unstealable(), EXORT.unstealable(),);

/// The script marks Invoke innate. DotaOSS's Ability Draft deals each hero three basics and an
/// ultimate, and Invoke is Invoker's: drafted, it brings the ten spells with it, and the orbs
/// the drafter holds make them. The script's innate still keeps it from Spell Steal.
pub const INVOKE: AbilityDef = AbilityDef {
    innate: false,
    ..ability_from_data(AbilityId::INVOKE, &data::INVOKER_INVOKE)
}
.with_granted_at(1);

abilities!(
    COLD_SNAP.with_block(BlockTiming::Cast).with_granted_at(1),
    GHOST_WALK.with_granted_at(1),
    TORNADO.with_granted_at(1),
    EMP.with_granted_at(1),
    ALACRITY.with_granted_at(1),
    CHAOS_METEOR.with_granted_at(1),
);
/// Aimed at a point, or with Aghanim's Scepter at the caster for Cataclysm.
abilities!(
    SUN_STRIKE
        .with_behavior_flags(crate::Behavior::UNIT_TARGET)
        .with_granted_at(1),
    FORGE_SPIRIT.with_granted_at(1),
    ICE_WALL.with_granted_at(1),
    DEAFENING_BLAST.with_granted_at(1),
    FORGED_SPIRIT_MELTING_STRIKE,
);

pub const HERO_DEF: HeroDef = hero_def!(data, [QUAS, WEX, EXORT, INVOKE], None, None);

/// An orb's modifier: its passive attribute and its active instances, which death does not
/// take, as the orbs it stands for stay with the hero.
const fn orb_effect(id: u16, key: &'static str) -> EffectDef {
    EffectDef {
        kept_through_death: true,
        ..buff(id, key)
    }
}

const EFFECTS: &[EffectDef] = &[
    effect!(orb_effect, INVOKER_QUAS_INSTANCE).with_stat(stats::quas_instance),
    effect!(orb_effect, INVOKER_WEX_INSTANCE).with_stat(stats::wex_instance),
    effect!(orb_effect, INVOKER_EXORT_INSTANCE).with_stat(stats::exort_instance),
    effect!(dispellable_debuff, COLD_SNAP).with_fixed_duration(),
    effect!(buff, GHOST_WALK)
        .with_stat(stats::ghost_walk)
        .with_states(crate::StateRow::always(crate::State::INVISIBLE)),
    effect!(crate::effect::debuff, GHOST_WALK_SLOW).with_stat(stats::ghost_walk_slow),
    effect!(dispellable_debuff, INVOKER_TORNADO),
    EffectDef {
        dispellable: true,
        ..effect!(buff, ALACRITY).with_stat(stats::alacrity)
    },
    effect!(dispellable_debuff, CHAOS_METEOR_BURN),
    effect!(crate::effect::debuff, ICE_WALL_SLOW).with_stat(stats::ice_wall_slow),
    effect!(crate::effect::debuff, MELTING_STRIKE).with_stat(stats::melting_strike),
    effect!(dispellable_debuff, DEAFENING_BLAST_DISARM)
        .with_states(crate::StateRow::always(crate::State::DISARMED)),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
