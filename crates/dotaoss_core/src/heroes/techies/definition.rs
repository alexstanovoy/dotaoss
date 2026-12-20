unit!(500);

/// Invisible destroyable Proximity Mine (`npc_dota_techies_land_mine`, 4 quarter-pips = 1 hero hit).
/// Build 7029 live probe: `hull=8, pad=18, NoUnitCollision=true` (`modifier_techies_land_mine`),
/// so `collision` is zeroed while preserving VPK `bound`.
pub const PROXIMITY_MINE_UNIT: UnitDef = crate::unit_data::TECHIES_LAND_MINE_DEF
    .with_kind(UnitKind::Ward)
    .with_blocks_camp(false)
    .with_turn_rate(crate::rules::TURN_RATE_BRADS)
    .with_collision(0)
    .with_hit_count(Some(HitCount::pips(false)));

/// Destroyable Mutually Assured Destruction barrel (`npc_dota_techies_innate_mine`: 12 quarter-pips
/// = 3 hero attacks, 700/700 vision, 10 gold, 6 XP). Build 7029 live probe: `hull=24, pad=27,
/// NoUnitCollision=true` (`modifier_phased`), so `collision` is zeroed while preserving VPK `bound`.
pub const MAD_BARREL_UNIT: UnitDef = crate::unit_data::TECHIES_INNATE_MINE_DEF
    .with_kind(UnitKind::Ward)
    .with_blocks_camp(false)
    .with_turn_rate(crate::rules::TURN_RATE_BRADS)
    .with_collision(0)
    .with_hit_count(Some(HitCount::pips(false)));

abilities!(
    STICKY_BOMB,
    REACTIVE_TAZER,
    BLAST_OFF,
    MINEFIELD_SIGN.with_scepter(true).with_hidden(false),
    PROXIMITY_MINES,
    REACTIVE_TAZER_STOP.with_hidden(false),
    FOCUSED_DETONATE.with_shard(true).with_hidden(false),
);

pub const MUTUALLY_ASSURED_DESTRUCTION: AbilityDef = AbilityDef {
    passive: false,
    hidden: false,
    aim: Aim::Point,
    ..ability_from_data(
        AbilityId::MUTUALLY_ASSURED_DESTRUCTION,
        &data::TECHIES_MUTUALLY_ASSURED_DESTRUCTION,
    )
    .with_bar(crate::BarRule::WithUpgrade(crate::HeroUpgrade::Shard))
};

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::STICKY_BOMB,
    AbilityId::REACTIVE_TAZER,
    AbilityId::BLAST_OFF,
    AbilityId::MINEFIELD_SIGN,
    AbilityId::PROXIMITY_MINES,
    AbilityId::REACTIVE_TAZER_STOP,
    AbilityId::FOCUSED_DETONATE,
    AbilityId::MUTUALLY_ASSURED_DESTRUCTION,
];

const ABILITIES: &[AbilityDef] = &[
    STICKY_BOMB,
    REACTIVE_TAZER,
    BLAST_OFF,
    MINEFIELD_SIGN,
    PROXIMITY_MINES,
    REACTIVE_TAZER_STOP,
    FOCUSED_DETONATE,
    MUTUALLY_ASSURED_DESTRUCTION,
];

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, STICKY_BOMB_SLOW).with_stat(stats::sticky_bomb_slow),
    effect!(dispellable_debuff, STICKY_BOMB_SLOW_SECONDARY).with_stat(stats::sticky_bomb_slow_secondary),
    EffectDef {
        per_source: true,
        ..effect!(fleeting, REACTIVE_TAZER).with_stat(stats::reactive_tazer)
    },
    effect!(dispellable_debuff, REACTIVE_TAZER_DISARMED),
    effect!(buff, BLAST_OFF_LEAP),
    effect!(buff, PROXIMITY_MINE),
    effect!(dispellable_debuff, PROXIMITY_MINE_BURN).with_stat(stats::proximity_mine_burn),
];

hero_entry!(
    hero_def!(data, ABILITY_IDS, MUTUALLY_ASSURED_DESTRUCTION, None),
    ABILITIES,
    EFFECTS
);
