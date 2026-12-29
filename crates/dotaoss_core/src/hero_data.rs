//! Heroes as Dota's `scripts/npc/heroes/` give them, in their own units: the shape of the
//! generated per-hero `heroes/<name>/data.rs` tables, and the conversions of their numbers into
//! DotaOSS's. A hero module reads its numbers from its own `data.rs` by Dota's keys, so a number of
//! a hero is never copied by hand.

use dotaoss_proto::{AbilityId, Aim, Attributes, UnitKind};

use crate::ability::BARE_ABILITY;
use crate::heroes::REGISTERED_HEROES;
use crate::heroes::shared_talents_data::SHARED_TALENT_ROWS;
use crate::item_data::str_eq;
use crate::unit::NO_GROWTH;
use crate::{
    AbilityDef, Behavior, BlockTiming, CastRange, Growth, HERO, Ms, Pierces, TargetFilter, UnitDef,
};

pub use dotaoss_data::{
    AbilityData, AbilityValue, Bonus, HERO_LEVELUP, HeroData, LevelKey, TargetFlags, TargetTeam,
    UnitTargets, fixed, hero_activity, hero_hulls, ints_of, per_tick_of, per_tick_of_at,
    stated_breakable, tenths, ticks_of, ticks_of_at, turn_rate_brads, turn_rate_brads_at,
};

/// Levels granting extra ability points to an Invoke carrier (Dota 7.42a: 6, 12, and 18).
pub const INVOKE_BONUS_ABILITY_POINT_LEVELS: &[u8] = &[6, 12, 18];

/// Hero levels that grant an extra ability point (Dota 7.42a: Invoker at 6, 12, and 18).
pub const fn bonus_ability_point_levels(hero: dotaoss_proto::HeroId) -> &'static [u8] {
    match hero {
        dotaoss_proto::HeroId::INVOKER => INVOKE_BONUS_ABILITY_POINT_LEVELS,
        _ => &[],
    }
}

/// The imported row of the ability `key`: an imported hero's ability, or a generic talent.
pub fn ability_data(key: &str) -> Option<&'static AbilityData> {
    IMPORTED_ROWS[row_slot(&IMPORTED_ROWS, key)]
}

/// Authored KV `MovementSpeedActivityModifiers` table (`(modifier_name, min_speed)`, ascending)
/// for a hero or courier, or empty when Dota's KV defines none for that unit.
#[must_use]
pub fn move_speed_activity_modifiers(
    hero: Option<dotaoss_proto::HeroId>,
    kind: UnitKind,
) -> &'static [(&'static str, i32)] {
    if let Some(hero) = hero
        && let Some(data) = crate::hero_data(hero)
    {
        for &(key, mods) in hero_activity::HERO_MOVE_SPEED_MODIFIERS {
            if key == data.key {
                return mods;
            }
        }
        return &[];
    }
    if kind == UnitKind::Courier {
        return hero_activity::COURIER_MOVE_SPEED_MODIFIERS;
    }
    &[]
}

/// Whether a hero script key carries `DOTA_HULL_SIZE_SMALL` (`(18, 8)`) instead of
/// `DOTA_HULL_SIZE_HERO` (`(27, 24)`).
#[must_use]
pub const fn has_small_hull(key: &str) -> bool {
    let mut i = 0;
    while i < hero_hulls::SMALL_HULL_HERO_KEYS.len() {
        if str_eq(hero_hulls::SMALL_HULL_HERO_KEYS[i], key) {
            return true;
        }
        i += 1;
    }
    false
}

/// Builds a [`UnitDef`] directly from an imported [`HeroData`] row and its attack animation
/// backswing in milliseconds, eliminating ~45 lines of per-hero boilerplate.
#[must_use]
pub const fn unit_from_hero_data(data: &'static HeroData, attack_backswing: u32) -> UnitDef {
    let (collision, bound) = if has_small_hull(data.key) {
        crate::unit::SMALL_HULL
    } else {
        crate::unit::HERO_HULL
    };
    UnitDef {
        template: crate::Template::Unit(data.key),
        attributes: Attributes {
            strength: fixed(data.strength),
            agility: fixed(data.agility),
            intelligence: fixed(data.intelligence),
        },
        primary: data.primary,
        max_hp: data.health,
        max_mana: data.mana,
        hp_regen: data.health_regen.per_tick().fixed(),
        mana_regen: data.mana_regen.per_tick().fixed(),
        damage: data.damage_min,
        damage_spread: data.damage_max - data.damage_min,
        attack_range: data.attack_range,
        acquisition: data.acquisition,
        attack_time: data.attack_rate.0,
        attack_speed: data.base_attack_speed,
        attack_point: data.attack_point.0,
        attack_backswing,
        projectile_speed: if data.melee || data.projectile_speed <= 0 {
            None
        } else {
            Some(data.projectile_speed)
        },
        armor: data.armor.int(),
        magic_resist_pct: data.magic_resist.int(),
        move_speed: data.move_speed,
        turn_rate: turn_rate_brads(data.turn_rate),
        day_vision: data.day_vision,
        night_vision: data.night_vision,
        collision,
        bound,
        per_level: Growth {
            attributes: crate::AttributeGain {
                strength: data.strength_gain,
                agility: data.agility_gain,
                intelligence: data.intelligence_gain,
            },
            ..NO_GROWTH
        },
        ..HERO
    }
}

/// Creep kinds Dota's `DOTA_UNIT_TARGET_CREEP` names: [`UnitTargets::BASIC`] without couriers.
const CREEP_KINDS: [UnitKind; 5] = [
    UnitKind::CreepMelee,
    UnitKind::CreepRanged,
    UnitKind::CreepSiege,
    UnitKind::CreepFlagbearer,
    UnitKind::CreepNeutral,
];

/// Derives [`TargetFilter`] from [`AbilityData::target_team`] and [`AbilityData::target_types`].
/// `CREEP` names creeps alone: a hero spell brings couriers in only with `BASIC`.
#[must_use]
pub const fn target_filter_from_data(data: &'static AbilityData) -> TargetFilter {
    let own_side = !matches!(data.target_team, Some(TargetTeam::Enemy));
    let types = data.target_types;
    if types.is(UnitTargets::NONE) || types.has(UnitTargets::CUSTOM) {
        return TargetFilter::ANY;
    }
    let has_hero = types.has(UnitTargets::HERO);
    let has_creep = types.has(UnitTargets::CREEP);
    let has_courier = types.has(UnitTargets::COURIER);
    let has_building = types.has(UnitTargets::BUILDING);
    if has_building {
        return if !has_hero && !has_creep && !has_courier {
            TargetFilter::of(
                &[
                    UnitKind::Tower,
                    UnitKind::Barracks,
                    UnitKind::Filler,
                    UnitKind::Ancient,
                ],
                own_side,
            )
        } else {
            TargetFilter::ANY
        };
    }
    match (has_hero, has_creep, has_courier) {
        (true, true, true) if own_side => TargetFilter::HEROES_AND_BASIC,
        (true, true, true) => TargetFilter::ENEMY_HEROES_AND_BASIC,
        (true, true, false) => {
            let [melee, ranged, siege, flagbearer, neutral] = CREEP_KINDS;
            TargetFilter::of(
                &[UnitKind::Hero, melee, ranged, siege, flagbearer, neutral],
                own_side,
            )
        }
        (true, false, false) => TargetFilter::of(&[UnitKind::Hero], own_side),
        (false, true, _) => TargetFilter::of(&CREEP_KINDS, own_side),
        _ => TargetFilter::ANY,
    }
}

/// Whether a per-rank table holds more than one value.
const fn ranks_differ(values: &[i32]) -> bool {
    let mut i = 1;
    while i < values.len() {
        if values[i] != values[0] {
            return true;
        }
        i += 1;
    }
    false
}

const fn cast_point_ms_from_data(data: &'static AbilityData) -> u32 {
    if !data.cast_point.is_empty() && data.cast_point[0].0 != 0 {
        return data.cast_point[0].0;
    }
    let mut i = 0;
    while i < data.values.len() {
        if str_eq(data.values[i].name, "AbilityCastPoint") && !data.values[i].levels.is_empty() {
            let ms = data.values[i].levels[0].0;
            return if ms > 0 { ms as u32 } else { 0 };
        }
        i += 1;
    }
    0
}

/// Builds an [`AbilityDef`] directly from an [`AbilityId`] and an imported [`AbilityData`] row,
/// populating all standard fields from the script data. Use [`AbilityDef`]'s `const fn` `with_*`
/// builder methods for per-ability overrides.
#[must_use]
pub const fn ability_from_data(id: AbilityId, data: &'static AbilityData) -> AbilityDef {
    let b = data.behavior;
    let is_passive = b.has(Behavior::PASSIVE);
    let is_unit_target = b.has(Behavior::UNIT_TARGET);
    let is_opt_unit = b.has(Behavior::OPTIONAL_UNIT_TARGET);
    let is_point = b.has(Behavior::POINT);

    let aim = if b.has(Behavior::VECTOR_TARGETING) {
        Aim::Vector
    } else if is_point {
        Aim::Point
    } else if is_unit_target {
        if data.target_types.is(UnitTargets::TREE) {
            Aim::Tree
        } else if data.target_types.is(UnitTargets::BUILDING) {
            Aim::Building
        } else {
            Aim::Unit
        }
    } else {
        Aim::Own
    };
    let at_an_enemy =
        (is_unit_target || is_opt_unit) && matches!(data.target_team, Some(TargetTeam::Enemy));
    let instant = b.has(Behavior::IMMEDIATE) || b.has(Behavior::IGNORE_CHANNEL);

    let point = if instant {
        0
    } else {
        cast_point_ms_from_data(data)
    };

    let duration = if instant {
        0
    } else if b.has(Behavior::CHANNELLED) && !data.channel.is_empty() && data.channel[0].0 > 0 {
        data.channel[0].ticks()
    } else {
        0
    };

    let range = if !data.cast_range.is_empty() && data.cast_range[0] > 0 {
        data.cast_range[0]
    } else {
        0
    };
    let cast_range = if ranks_differ(data.cast_range) {
        CastRange::EddaLevels(data.cast_range)
    } else {
        CastRange::Base
    };

    let pierces = match data.pierces_immunity {
        Some(true) => Pierces::Yes,
        Some(false) => Pierces::No,
        None if data.target_flags.has(TargetFlags::MAGIC_IMMUNE_ENEMIES) => Pierces::Yes,
        None => Pierces::No,
    };

    let mana: &'static [i32] = if is_passive && data.mana.len() == 1 && data.mana[0] == 0 {
        &[]
    } else {
        data.mana
    };

    let (cooldown, cooldown_ms): (&'static [u32], &'static [Ms]) = if is_passive {
        if data.cooldown.len() == 1 && data.cooldown[0].0 == 0 {
            (&[], &[])
        } else {
            (&[], data.cooldown)
        }
    } else if data.cooldown.is_empty() || (data.cooldown.len() == 1 && data.cooldown[0].0 == 0) {
        (&[0], &[])
    } else {
        (&[], data.cooldown)
    };

    let targets = if is_unit_target || is_opt_unit {
        target_filter_from_data(data)
    } else {
        TargetFilter::ANY
    };

    let granted_at = if data.innate && data.max_level == 1 {
        Some(1)
    } else {
        None
    };

    AbilityDef {
        id,
        key: data.key,
        aim,
        behavior: b,
        max_level: data.max_level,
        passive: is_passive,
        ultimate: data.ultimate,
        at_an_enemy,
        mana,
        cooldown,
        cooldown_ms,
        range,
        cast_range,
        point,
        duration,
        pierces,
        innate: data.innate,
        stealable: !data.innate,
        breakable: matches!(data.breakable, Some(true)),
        damage: data.damage,
        dispel: data.dispel,
        granted_at,
        hidden: b.has(Behavior::HIDDEN),
        granted_by_scepter: data.granted_by_scepter,
        granted_by_shard: data.granted_by_shard,
        block: BlockTiming::Never,
        targets,
        target_team: data.target_team,
        target_types: data.target_types,
        target_flags: data.target_flags,
        ..BARE_ABILITY
    }
    .with_behavior_flags(Behavior::NONE)
}

/// What a hand-built ability entry takes from its imported row before its own fields:
/// [`BARE_ABILITY`] with the row's damage kind, dispel, Break, spell immunity piercing and
/// target rules, so the entry states only where it departs from the script.
#[must_use]
pub const fn imported_facts(data: &'static AbilityData) -> AbilityDef {
    let row = ability_from_data(BARE_ABILITY.id, data);
    AbilityDef {
        behavior: row.behavior.without(Behavior::TARGETING),
        granted_by_scepter: row.granted_by_scepter,
        granted_by_shard: row.granted_by_shard,
        damage: row.damage,
        dispel: row.dispel,
        breakable: row.breakable,
        pierces: row.pierces,
        targets: row.targets,
        target_team: row.target_team,
        target_types: row.target_types,
        target_flags: row.target_flags,
        ..BARE_ABILITY
    }
}

const fn imported_row_capacity() -> usize {
    let mut count = SHARED_TALENT_ROWS.len();
    let mut hero = 0;
    while hero < REGISTERED_HEROES.len() {
        count += REGISTERED_HEROES[hero].ability_data.len();
        hero += 1;
    }
    (count * 2).next_power_of_two()
}

type ImportedRows = [Option<&'static AbilityData>; imported_row_capacity()];

const fn row_slot(rows: &ImportedRows, key: &str) -> usize {
    let bytes = key.as_bytes();
    let mut hash = 2_166_136_261u32;
    let mut byte = 0;
    while byte < bytes.len() {
        hash = (hash ^ bytes[byte] as u32).wrapping_mul(16_777_619);
        byte += 1;
    }
    let mask = rows.len() - 1;
    let start = hash as usize & mask;
    let mut offset = 0;
    while offset < rows.len() {
        let slot = (start + offset) & mask;
        match rows[slot] {
            None => return slot,
            Some(row) if str_eq(row.key, key) => return slot,
            Some(_) => offset += 1,
        }
    }
    panic!("the imported ability table is full");
}

const fn insert_rows(table: &mut ImportedRows, rows: &[&'static AbilityData]) {
    let mut at = 0;
    while at < rows.len() {
        let row = rows[at];
        let slot = row_slot(table, row.key);
        assert!(table[slot].is_none(), "duplicate imported ability key");
        table[slot] = Some(row);
        at += 1;
    }
}

/// Each slotted ability has a row and each imported key occurs once.
static IMPORTED_ROWS: ImportedRows = {
    let mut rows = [None; imported_row_capacity()];
    insert_rows(&mut rows, SHARED_TALENT_ROWS);
    let mut hero = 0;
    while hero < REGISTERED_HEROES.len() {
        insert_rows(&mut rows, REGISTERED_HEROES[hero].ability_data);
        hero += 1;
    }
    hero = 0;
    while hero < REGISTERED_HEROES.len() {
        let slots = REGISTERED_HEROES[hero].data.abilities;
        let mut at = 0;
        while at < slots.len() {
            assert!(
                rows[row_slot(&rows, slots[at])].is_some(),
                "a slotted ability has no row"
            );
            at += 1;
        }
        hero += 1;
    }
    rows
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::heroes::{crystal_maiden, pudge, sven};
    use crate::{ModifierKind, ability_cooldown};

    #[test]
    fn imported_cast_ranges_follow_rank() {
        for (id, ranges) in [
            (AbilityId::VACUUM, &[450, 500, 550, 600][..]),
            (AbilityId::EARTHBIND, &[750, 900, 1050, 1200]),
            (AbilityId::TELEKINESIS, &[550, 575, 600, 625]),
            (AbilityId::ADAPTIVE_STRIKE, &[600, 675, 750, 825]),
            (AbilityId::MORPH, &[700, 850, 1000]),
            (AbilityId::GRAPPLING_CLAW, &[650, 750, 850, 950]),
            (AbilityId::TALON_TOSS, &[650, 750, 850, 950]),
        ] {
            for (rank, &range) in ranges.iter().enumerate() {
                let level = u8::try_from(rank + 1).expect("a rank");
                assert_eq!(
                    crate::ability_cast_range(id, level),
                    range,
                    "{id:?} level {level}"
                );
            }
        }
    }

    /// Build 6997 `npc_units.txt` acquisition ranges of summoned units.
    #[test]
    fn summon_acquisition_ranges_match_their_unit_rows() {
        use crate::heroes::{beastmaster, broodmother, enigma, undying, warlock};
        let mut units = vec![
            ("Spiderite", &broodmother::SPIDERITE_UNIT, 500),
            ("Thunderhide", &beastmaster::THUNDERHIDE_UNIT, 525),
            ("Eidolon", &enigma::EIDOLON_UNIT, 800),
            ("Imp", &warlock::WARLOCK_IMP_UNIT, 500),
            ("Tombstone Zombie", &undying::TOMBSTONE_ZOMBIE_UNIT, 800),
        ];
        let ranked = [
            ("Spiderling", &broodmother::SPIDERLING_UNITS[..]),
            ("Golem", &warlock::WARLOCK_GOLEM_UNITS),
            ("Scepter Golem", &warlock::WARLOCK_GOLEM_SCEPTER_UNITS),
        ];
        for (name, ranks) in ranked {
            units.extend(ranks.iter().map(|unit| (name, unit, 500)));
        }
        for (name, unit, acquisition) in units {
            assert_eq!(unit.acquisition, acquisition, "{name}");
        }
    }

    #[test]
    fn hero_and_creep_targets_leave_couriers_out() {
        use crate::heroes::winter_wyvern::data::WINTER_WYVERN_WINTERS_CURSE;
        let curse = target_filter_from_data(&WINTER_WYVERN_WINTERS_CURSE);
        assert!(curse.takes(UnitKind::Hero, false));
        assert!(curse.takes(UnitKind::CreepNeutral, false));
        assert!(!curse.takes(UnitKind::Courier, false));
    }

    #[test]
    fn every_imported_upgrade_grant_reaches_the_ability_definition() {
        for def in crate::ABILITIES.iter().filter(|def| !def.retired) {
            let Some(data) = ability_data(def.key) else {
                continue;
            };
            assert!(
                !data.granted_by_scepter || def.granted_by_scepter,
                "{} Scepter grant",
                def.key
            );
            assert!(
                !data.granted_by_shard || def.granted_by_shard,
                "{} Shard grant",
                def.key
            );
        }
    }

    #[test]
    fn little_friends_reaches_its_own_imported_range() {
        assert_eq!(crate::ability_cast_range(AbilityId::LITTLE_FRIENDS, 1), 750);
    }

    #[test]
    fn an_explicit_range_overrides_the_script_table() {
        let overridden =
            ability_from_data(AbilityId::ICE_PATH, crate::heroes::jakiro::ICE_PATH_DATA)
                .with_range(0);
        assert_eq!(overridden.range, 0);
        assert!(matches!(overridden.cast_range, CastRange::Base));
        assert_eq!(
            crate::ability_cast_range(AbilityId::ANTIMAGE_BLINK, 4),
            1100
        );
    }

    fn assert_ability_def_eq(a: &AbilityDef, b: &AbilityDef) {
        assert_eq!(a.id, b.id, "id mismatch for {}", a.key);
        assert_eq!(a.key, b.key, "key mismatch");
        assert_eq!(a.aim, b.aim, "aim mismatch for {}", a.key);
        assert_eq!(a.max_level, b.max_level, "max_level mismatch for {}", a.key);
        assert_eq!(a.passive, b.passive, "passive mismatch for {}", a.key);
        assert_eq!(a.ultimate, b.ultimate, "ultimate mismatch for {}", a.key);
        assert_eq!(
            a.at_an_enemy, b.at_an_enemy,
            "at_an_enemy mismatch for {}",
            a.key
        );
        assert_eq!(
            a.immediate(),
            b.immediate(),
            "immediate mismatch for {}",
            a.key
        );
        assert_eq!(
            a.ignores_channel(),
            b.ignores_channel(),
            "ignores_channel mismatch for {}",
            a.key
        );
        assert_eq!(
            a.mana.is_empty(),
            b.mana.is_empty(),
            "mana empty mismatch for {}",
            a.key
        );
        for level in 1..=a.max_level.max(1) {
            let mana_a = if a.mana.is_empty() {
                0
            } else {
                a.mana[usize::from(level - 1).min(a.mana.len() - 1)]
            };
            let mana_b = crate::ability_mana_cost(b.id, level);
            assert_eq!(
                mana_a, mana_b,
                "mana mismatch at level {level} for {}",
                a.key
            );
            let cd_a = if !a.cooldown.is_empty() {
                a.cooldown[usize::from(level - 1).min(a.cooldown.len() - 1)]
            } else if !a.cooldown_ms.is_empty() {
                a.cooldown_ms[usize::from(level - 1).min(a.cooldown_ms.len() - 1)].ticks()
            } else {
                0
            };
            let cd_b = ability_cooldown(b.id, level);
            assert_eq!(
                cd_a, cd_b,
                "cooldown mismatch at level {level} for {}",
                a.key
            );
        }
        assert_eq!(a.range, b.range, "range mismatch for {}", a.key);
        assert_eq!(a.point, b.point, "point mismatch for {}", a.key);
        assert_eq!(a.duration, b.duration, "duration mismatch for {}", a.key);
        assert_eq!(a.toggle(), b.toggle(), "toggle mismatch for {}", a.key);
        assert_eq!(a.pierces, b.pierces, "pierces mismatch for {}", a.key);
        assert_eq!(a.block, b.block, "block mismatch for {}", a.key);
        assert_eq!(a.targets, b.targets, "targets mismatch for {}", a.key);
        assert_eq!(
            a.root_disables(),
            b.root_disables(),
            "root_disables mismatch for {}",
            a.key
        );
        assert_eq!(
            a.alt_cast(),
            b.alt_cast(),
            "alt_cast mismatch for {}",
            a.key
        );
        assert_eq!(
            a.point_or_unit(),
            b.point_or_unit(),
            "point_or_unit mismatch for {}",
            a.key
        );
        assert_eq!(
            a.granted_by_shard, b.granted_by_shard,
            "granted_by_shard mismatch for {}",
            a.key
        );
        assert_eq!(
            a.granted_by_scepter, b.granted_by_scepter,
            "granted_by_scepter mismatch for {}",
            a.key
        );
    }

    #[test]
    fn unit_from_hero_data_matches_existing_heroes() {
        let cm = unit_from_hero_data(&crystal_maiden::data::NPC_DOTA_HERO_CRYSTAL_MAIDEN, 550);
        assert_eq!(cm, crystal_maiden::CRYSTAL_MAIDEN);

        let sven_unit = unit_from_hero_data(&sven::data::NPC_DOTA_HERO_SVEN, 300)
            .with_innate(&[ModifierKind::WrathOfGod]);
        assert_eq!(sven_unit, sven::SVEN);

        let pudge_unit = unit_from_hero_data(&pudge::data::NPC_DOTA_HERO_PUDGE, 1170);
        assert_eq!(pudge_unit, pudge::PUDGE);
    }

    #[test]
    fn ability_from_data_matches_existing_abilities() {
        let cm_nova = ability_from_data(
            AbilityId::CRYSTAL_NOVA,
            &crystal_maiden::data::CRYSTAL_MAIDEN_CRYSTAL_NOVA,
        );
        assert_ability_def_eq(&cm_nova, &crystal_maiden::CRYSTAL_NOVA);

        let cm_frostbite = ability_from_data(
            AbilityId::FROSTBITE,
            &crystal_maiden::data::CRYSTAL_MAIDEN_FROSTBITE,
        )
        .with_block(BlockTiming::Cast);
        assert_ability_def_eq(&cm_frostbite, &crystal_maiden::FROSTBITE);

        let cm_aura = ability_from_data(
            AbilityId::BRILLIANCE_AURA,
            &crystal_maiden::data::CRYSTAL_MAIDEN_BRILLIANCE_AURA,
        );
        assert_ability_def_eq(&cm_aura, &crystal_maiden::BRILLIANCE_AURA);

        let cm_clone = ability_from_data(
            AbilityId::CRYSTAL_CLONE,
            &crystal_maiden::data::CRYSTAL_MAIDEN_CRYSTAL_CLONE,
        )
        .with_aim(Aim::Point)
        .with_shard(true);
        assert_ability_def_eq(&cm_clone, &crystal_maiden::CRYSTAL_CLONE);

        let cm_field = ability_from_data(
            AbilityId::FREEZING_FIELD,
            &crystal_maiden::data::CRYSTAL_MAIDEN_FREEZING_FIELD,
        );
        assert_ability_def_eq(&cm_field, &crystal_maiden::FREEZING_FIELD);

        let sven_bolt = ability_from_data(AbilityId::STORM_BOLT, &sven::data::SVEN_STORM_BOLT)
            .with_block(BlockTiming::Impact)
            .with_behavior_flags(Behavior::ALT_CASTABLE);
        assert_ability_def_eq(&sven_bolt, &sven::STORM_BOLT);

        let sven_cleave =
            ability_from_data(AbilityId::GREAT_CLEAVE, &sven::data::SVEN_GREAT_CLEAVE);
        assert_ability_def_eq(&sven_cleave, &sven::GREAT_CLEAVE);

        let sven_warcry = ability_from_data(AbilityId::WARCRY, &sven::data::SVEN_WARCRY)
            .with_range(crate::rules::WARCRY_RADIUS);
        assert_ability_def_eq(&sven_warcry, &sven::WARCRY);

        let sven_gods =
            ability_from_data(AbilityId::GODS_STRENGTH, &sven::data::SVEN_GODS_STRENGTH);
        assert_ability_def_eq(&sven_gods, &sven::GODS_STRENGTH);

        let echo_stomp = ability_from_data(
            AbilityId::ECHO_STOMP,
            &crate::heroes::elder_titan::data::ELDER_TITAN_ECHO_STOMP,
        );
        assert!(!echo_stomp.alt_cast());
        let move_spirit = crate::heroes::elder_titan::MOVE_SPIRIT;
        assert!(move_spirit.cast_while_silenced());
    }

    #[test]
    fn small_hull_heroes_match_build_6997_sparse_hull_table() {
        let mut small: Vec<&str> = crate::HEROES
            .iter()
            .filter(|entry| {
                let u = entry.unit;
                (u.collision, u.bound) == crate::unit::SMALL_HULL
            })
            .map(|entry| entry.key)
            .collect();
        small.sort_unstable();
        assert_eq!(small, hero_hulls::SMALL_HULL_HERO_KEYS);
        for entry in crate::HEROES {
            let expected = if has_small_hull(entry.key) {
                crate::unit::SMALL_HULL
            } else {
                crate::unit::HERO_HULL
            };
            assert_eq!(
                (entry.unit.collision, entry.unit.bound),
                expected,
                "unexpected hull for {}",
                entry.key
            );
        }
    }
}
