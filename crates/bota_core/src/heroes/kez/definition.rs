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
/// Not modelled: the claw's flight (`projectile_speed`). The pull starts at the cast, as if the
/// claw had already caught; `tests/kez.rs` pins this.
abilities!(GRAPPLING_CLAW);
/// Aghanim's Shard's `backstab_angle` decides only whether the impale stuns (from behind) or
/// roots. Not modelled: the angle for the Shard's bleed and lifesteal bonuses, which apply from
/// any side; `tests/kez.rs` pins this.
abilities!(KAZURAI_KATANA.with_block(BlockTiming::Cast),);
/// Not modelled: Aghanim's Scepter, after which the next ability cast within
/// `scepter_cooldown_timer` of a switch spares its counterpart the cooldown. With a Scepter the
/// pair still cools down together; `tests/kez.rs` pins this.
abilities!(SWITCH_DISCIPLINE.unstealable(),);
/// Raptor Dance's cast point is its uncontrollable windup, during which Kez is invulnerable for
/// `invuln_period`: the cast happens at once and the dance waits it out.
abilities!(
    RAPTOR_DANCE.with_point(0),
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
    effect!(buff, KEZ_KATANA_SWAP),
    effect!(buff, KEZ_SAI_SWAP),
    effect!(dispellable_debuff, ECHO_SLASH_SLOW),
    effect!(dispellable_debuff, GRAPPLING_CLAW_SLOW),
    effect!(dispellable_debuff, KAZURAI_BLEED),
    effect!(buff, RAPTOR_DANCE),
    EffectDef {
        dispellable: true,
        ..effect!(buff, FALCON_RUSH)
    },
    effect!(dispellable_debuff, TALON_TOSS_SILENCE),
    EffectDef {
        strong_dispellable: true,
        ..effect!(crate::effect::debuff, SHODO_SAI_MARK)
    },
    effect!(buff, SHODO_SAI_PARRY),
    effect!(buff, RAVENS_VEIL),
    effect!(dispellable_debuff, RAVENS_VEIL_BLIND),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
