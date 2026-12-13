use crate::{State, StateRow};

unit!(500);

/// The Katana discipline's abilities, in the HUD order of [`DISCIPLINE_HUD`].
pub const KATANA: [AbilityId; 4] = [
    AbilityId::ECHO_SLASH,
    AbilityId::GRAPPLING_CLAW,
    AbilityId::KAZURAI_KATANA,
    AbilityId::RAPTOR_DANCE,
];

/// The Sai discipline's abilities, each the counterpart of the Katana's at its index.
pub const SAI: [AbilityId; 4] = [
    AbilityId::FALCON_RUSH,
    AbilityId::TALON_TOSS,
    AbilityId::SHODO_SAI,
    AbilityId::RAVENS_VEIL,
];

/// The HUD slots a discipline fills (Oracle B17: 0, 1, 2 and 5).
pub const DISCIPLINE_HUD: [u8; 4] = [0, 1, 2, 5];

/// Switch Discipline's HUD slot.
pub const SWITCH_HUD: u8 = 3;

/// The other discipline's ability in the same HUD slot: the pair that learns and cools down
/// together.
#[must_use]
pub const fn counterpart(id: AbilityId) -> Option<AbilityId> {
    let mut at = 0;
    while at < KATANA.len() {
        if KATANA[at].0 == id.0 {
            return Some(SAI[at]);
        }
        if SAI[at].0 == id.0 {
            return Some(KATANA[at]);
        }
        at += 1;
    }
    None
}

abilities!(ECHO_SLASH);
abilities!(GRAPPLING_CLAW.with_block(BlockTiming::Impact),);
/// Aghanim's Shard's `backstab_angle` decides only whether the impale stuns (from behind) or
/// roots. Not modelled: the angle for the Shard's bleed and lifesteal bonuses, which apply from
/// any side; `tests/kez.rs` pins this.
abilities!(KAZURAI_KATANA.with_block(BlockTiming::Cast).with_attack_windup(),);
abilities!(SWITCH_DISCIPLINE.unstealable(),);
abilities!(
    RAPTOR_DANCE,
    FALCON_RUSH,
    TALON_TOSS,
    SHODO_SAI,
    RAVENS_VEIL,
    SHODO_SAI_PARRY_CANCEL,
);

pub const HERO_DEF: HeroDef = hero_def!(data, imported, SWITCH_DISCIPLINE, None);

const EFFECTS: &[EffectDef] = &[
    // A drafted body's discipline lives only in this modifier, which death leaves on it.
    EffectDef {
        kept_through_death: true,
        ..effect!(buff, KEZ_SAI_STANCE)
    },
    effect!(buff, KEZ_KATANA_SWAP).with_stat(stats::katana_swap),
    effect!(buff, KEZ_SAI_SWAP).with_stat(stats::sai_swap),
    effect!(buff, KEZ_SWITCH_AGHS),
    effect!(dispellable_debuff, ECHO_SLASH_SLOW).with_stat(stats::echo_slash_slow),
    effect!(dispellable_debuff, GRAPPLING_CLAW_SLOW).with_stat(stats::grappling_claw_slow),
    effect!(dispellable_debuff, KAZURAI_BLEED),
    effect!(buff, RAPTOR_DANCE).with_states(StateRow::always(
        State::SILENCED.union(State::MUTED).union(State::DISARMED),
    )),
    EffectDef {
        dispellable: true,
        ..effect!(buff, FALCON_RUSH)
            .with_stat(stats::falcon_rush)
            .with_states(StateRow::always(State::PHASED))
    },
    effect!(dispellable_debuff, TALON_TOSS_SILENCE).with_states(StateRow::always(State::SILENCED)),
    EffectDef {
        strong_dispellable: true,
        ..effect!(crate::effect::debuff, SHODO_SAI_MARK)
    },
    effect!(buff, SHODO_SAI_PARRY)
        .with_stat(stats::shodo_sai_parry)
        .with_states(StateRow::always(State::DISARMED)),
    effect!(buff, RAVENS_VEIL)
        .with_stat(stats::ravens_veil)
        .with_states(StateRow::always(State::INVISIBLE)),
    effect!(dispellable_debuff, RAVENS_VEIL_BLIND),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
