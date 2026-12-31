//! Public evidence of order restrictions carried by projected effects.

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    clippy::todo,
    clippy::unimplemented,
    clippy::indexing_slicing,
    clippy::string_slice,
    clippy::get_unwrap,
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::cast_possible_truncation,
    clippy::unchecked_time_subtraction,
    clippy::panic_in_result_fn,
    clippy::allow_attributes_without_reason,
    clippy::disallowed_methods
)]
#![cfg_attr(
    test,
    allow(
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
        clippy::string_slice,
        clippy::arithmetic_side_effects,
        clippy::integer_division,
        clippy::cast_possible_truncation,
        clippy::unchecked_time_subtraction,
        clippy::panic_in_result_fn,
        clippy::disallowed_methods,
        reason = "tests assert by panicking",
    )
)]

use dotaoss_proto::EffectId;

use crate::{EFFECT_COUNT, EFFECTS, ITEMS, ModFlags, State, UseSpec};

/// Shared by Black King Bar and Minotaur Horn.
pub const ITEM_DEBUFF_IMMUNITY_EFFECT: EffectId = EffectId(173);
pub const SCYTHE_HEX_EFFECT: EffectId = EffectId(186);

/// Effect identity used by the two cyclone item variants.
const fn cyclone_effect(ally_castable: bool) -> EffectId {
    if ally_castable {
        EffectId::WIND_WAKER
    } else {
        EffectId::CYCLONE
    }
}

/// Controls an effect can apply. An effect can remain visible when an upgrade,
/// a live source or immunity determines whether the control actually applies.
pub fn projected_order_controls(effect: EffectId) -> ModFlags {
    let declared = DECLARED_CONTROLS
        .get(usize::from(effect.0))
        .copied()
        .unwrap_or(ModFlags::NONE);
    declared.and(ability_order_controls(effect))
}

fn ability_order_controls(effect: EffectId) -> ModFlags {
    use EffectId as Ef;
    match effect {
        Ef::LION_VOODOO | Ef::SHADOW_SHAMAN_VOODOO | Ef::POISON_TOUCH_HEX => {
            ModFlags::HEXED.and(ModFlags::MUTED)
        }
        Ef::DOOM
        | Ef::STATIC_STORM
        | Ef::ASTRAL_IMPRISONMENT_PRISON
        | Ef::WILL_O_WISP
        | Ef::WUKONGS_COMMAND_SOLDIER
        | Ef::TRANSFIGURATION_HIDDEN
        | Ef::RINGMASTER_ESCAPE_ACT
        | Ef::SUPERNOVA_HIDING => ModFlags::MUTED,
        Ef::DUEL | Ef::RINGMASTER_WHEEL_MESMERIZE | Ef::RINGMASTER_WHEEL_MESMERIZE_PULL => {
            ModFlags::TAUNTED.and(ModFlags::MUTED)
        }
        Ef::BERSERKERS_CALL | Ef::HUSKAR_LIFE_BREAK_TAUNT | Ef::WINTERS_CURSE_TAUNT => {
            ModFlags::TAUNTED
        }
        Ef::FEARED
        | Ef::HAUNT_FEAR
        | Ef::TERROR_WAVE_FEAR
        | Ef::DEAD_SHOT_FEAR
        | Ef::RINGMASTER_WHIP_FEAR
        | Ef::LONE_DRUID_SAVAGE_ROAR_FEAR => ModFlags::FEARED.and(ModFlags::MUTED),
        Ef::COLD_FEET | Ef::POUNCE_LEASH | Ef::SOULBIND => ModFlags::LEASHED,
        // Tornado's and Storm Brewling's Cyclone lift their target as Eul's does (stunned, not muted).
        Ef::HOOKSHOT | Ef::INVOKER_TORNADO | Ef::STORM_CYCLONE => ModFlags::STUNNED,
        _ => ModFlags::NONE,
    }
}

// An effect ID alone does not tell which phase its bearer is in.
#[expect(
    clippy::indexing_slicing,
    reason = "compile-time static initializer: all indices are checked at const-eval time against EFFECT_COUNT and ITEMS"
)]
static DECLARED_CONTROLS: [ModFlags; EFFECT_COUNT] = {
    let mut flags = [ModFlags::NONE; EFFECT_COUNT];
    let mut effect = 0;
    while effect < EFFECT_COUNT {
        let row = EFFECTS[effect].states;
        let states = row
            .always
            .union(row.windup)
            .union(row.after_fade)
            .with_implied();
        if !EFFECTS[effect].retired && states.intersects(State::CONTROLS) {
            // Invert the shared flag mapping once, without assuming the two bit layouts agree.
            let mut bit = 0;
            while bit < u32::BITS {
                let flag = ModFlags(1 << bit);
                let state = State::from_modifier_flags(flag);
                if state.intersects(State::CONTROLS) && states.contains(state) {
                    flags[effect] = flags[effect].and(flag);
                }
                bit += 1;
            }
        }
        effect += 1;
    }
    let mut index = 0;
    while index < ITEMS.len() {
        let def = &ITEMS[index];
        if !def.retired {
            if let UseSpec::Cyclone { ally_castable, .. } = def.effect {
                let effect = cyclone_effect(ally_castable).0 as usize;
                flags[effect] = flags[effect].and(ModFlags::STUNNED);
            }
            let mut count = 0;
            while count < def.modifiers.len() {
                let template = &def.modifiers[count];
                let effect = template.effect.0 as usize;
                if template.hex_movespeed.is_some() {
                    flags[effect] = flags[effect].and(ModFlags::HEXED.and(ModFlags::MUTED));
                }
                if template.debuff_immune {
                    flags[effect] = flags[effect].and(ModFlags::DEBUFF_IMMUNE);
                }
                count += 1;
            }
        }
        index += 1;
    }
    flags
};

#[cfg(test)]
#[path = "order_controls/tests.rs"]
mod tests;
