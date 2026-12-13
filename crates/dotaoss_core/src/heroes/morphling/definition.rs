unit!(500);

abilities!(
    WAVEFORM.with_cast_range(CastRange::Value(
        &data::MORPHLING_WAVEFORM_V.ability_cast_range,
    )),
    ADAPTIVE_STRIKE.with_block(BlockTiming::Impact),
);
/// A toggle with no cast point, so it acts at once. Aghanim's Shard lets both shifts start
/// while stunned; the cast refuses a stunned Morphling without one (`castable_while_stunned`).
abilities!(
    ATTRIBUTE_SHIFT_AGI
        .with_behavior_flags(crate::Behavior::IMMEDIATE)
        .with_cast_while_stunned(true),
);
/// The Strength shift learns with the Agility one and shows beside it.
abilities!(
    ATTRIBUTE_SHIFT_STR
        .with_behavior_flags(crate::Behavior::IMMEDIATE)
        .with_cast_while_stunned(true)
        .with_hidden(true),
);
/// Morph targets an enemy hero (Dota 7.42a build 6997 refuses allied heroes and illusions).
///
/// With Aghanim's Scepter, Morph echoes copied unit-targeted spells.
abilities!(
    MORPH
        .with_reflect(crate::ReflectPolicy::Ignore)
        .with_block(crate::BlockTiming::Cast)
        .with_targets(crate::TargetFilter::of(&[dotaoss_proto::UnitKind::Hero], false))
        .with_target_team(crate::TargetTeam::Enemy)
        .with_target_flags(crate::TargetFlags::NOT_ILLUSIONS)
        .unstealable(),
    MORPH_REPLICATE.unstealable(),
    EBB_AND_FLOW,
);

/// The HUD slots of Oracle B17: Waveform 0, Adaptive Strike 1, an empty 2, the two shifts at
/// 3 and 4, and Morph (or its toggle) at 5.
pub const SHIFT_HUD: [u8; 2] = [3, 4];
pub const MORPH_HUD: u8 = 5;

pub const HERO_DEF: HeroDef = hero_def!(data, imported, EBB_AND_FLOW, None);

const EFFECTS: &[EffectDef] = &[
    effect!(buff, WAVEFORM).with_states(crate::StateRow::always(
        crate::State::INVULNERABLE.union(crate::State::PHASED),
    )),
    // The points shifted stay through death, as Morphling's attributes do.
    EffectDef {
        kept_through_death: true,
        ..effect!(buff, ATTRIBUTE_SHIFT)
    },
    effect!(buff, ATTRIBUTE_SHIFT_AGI),
    effect!(buff, ATTRIBUTE_SHIFT_STR),
    effect!(buff, MORPH),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
