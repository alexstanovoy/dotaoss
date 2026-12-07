//! Public evidence of order restrictions carried by projected effects.

use bota_proto::EffectId;

use crate::{EFFECT_COUNT, ITEMS, ModFlags, UseSpec};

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
    let item = ITEM_CONTROLS
        .get(usize::from(effect.0))
        .copied()
        .unwrap_or(ModFlags::NONE);
    item.and(ability_order_controls(effect))
}

fn ability_order_controls(effect: EffectId) -> ModFlags {
    use EffectId as Ef;
    match effect {
        Ef::LION_VOODOO
        | Ef::SHADOW_SHAMAN_VOODOO
        | Ef::POISON_TOUCH_HEX
        | Ef::FOWL_PLAY_CHICKEN => ModFlags::HEXED.and(ModFlags::MUTED),
        Ef::DOOM
        | Ef::STATIC_STORM
        | Ef::ASTRAL_IMPRISONMENT_PRISON
        | Ef::NOTHL_PROJECTION_BODY
        | Ef::WILL_O_WISP
        | Ef::WUKONGS_COMMAND_SOLDIER
        | Ef::RINGMASTER_ESCAPE_ACT
        | Ef::MUTED => ModFlags::MUTED,
        Ef::DUEL | Ef::RINGMASTER_WHEEL_MESMERIZE => ModFlags::TAUNTED.and(ModFlags::MUTED),
        Ef::BERSERKERS_CALL | Ef::HUSKAR_LIFE_BREAK_TAUNT | Ef::WINTERS_CURSE_TAUNT => {
            ModFlags::TAUNTED
        }
        Ef::FEARED
        | Ef::HAUNT_FEAR
        | Ef::TERROR_WAVE_FEAR
        | Ef::DARK_WILLOW_FEAR
        | Ef::DEAD_SHOT_FEAR
        | Ef::RINGMASTER_WHIP_FEAR
        | Ef::LONE_DRUID_SAVAGE_ROAR_FEAR => ModFlags::FEARED,
        Ef::COLD_FEET | Ef::POUNCE_LEASH | Ef::DREAM_COIL | Ef::SOULBIND => ModFlags::LEASHED,
        // Tornado's lift is a cyclone, as Eul's is.
        Ef::HOOK_FOLLOWTHROUGH | Ef::INVOKER_TORNADO | Ef::LONE_DRUID_STORED_SPIRIT => {
            ModFlags::STUNNED.and(ModFlags::MUTED)
        }
        Ef::HOOKSHOT => ModFlags::STUNNED,
        // The Storm Brewling's Cyclone lifts its target as the item's does.
        Ef::STORM_CYCLONE => ModFlags::MUTED.and(ModFlags::STUNNED),
        _ => ModFlags::NONE,
    }
}

const ITEM_CONTROLS: [ModFlags; EFFECT_COUNT] = {
    let mut flags = [ModFlags::NONE; EFFECT_COUNT];
    let mut index = 0;
    while index < ITEMS.len() {
        let def = &ITEMS[index];
        if !def.retired {
            if let UseSpec::Cyclone { ally_castable, .. } = def.effect {
                let effect = cyclone_effect(ally_castable).0 as usize;
                flags[effect] = flags[effect].and(ModFlags::MUTED.and(ModFlags::STUNNED));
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
