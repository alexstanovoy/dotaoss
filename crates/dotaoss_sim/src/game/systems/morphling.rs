//! Morphling (`npc_dota_hero_morphling`): Waveform, Adaptive Strike, Attribute Shift and
//! Morph. What the casts leave running is ticked in `morphling_ticks`.

use dotaoss_core::heroes::morphling::data::MORPHLING_EBB_AND_FLOW_V;
use dotaoss_core::heroes::morphling::{MORPH_HUD, SHIFT_HUD};
use dotaoss_core::{ModFlags, ModifierKind, rules};
use dotaoss_proto::{AbilityId as Ab, Attributes, EffectId as Ef, Fixed};

pub const MAX_MORPH_ECHOES: usize = 4 * MAX_MORPHLINGS;

use crate::game::{AbilityBook, AbilityState, HudSlots, MAX_MORPHLINGS, SlotProvenance};

/// What Ebb and Flow makes of a body's attributes: attack range, if it is ranged, and movement speed
/// of its Agility, cast range and slow resistance of its Strength. A Morph keeps it, as it keeps his
/// body.
pub struct EbbAndFlow {
    pub attack_range: Fixed,
    pub move_speed: Fixed,
    pub cast_range: i32,
    pub slow_resist_bp: i32,
}

impl EbbAndFlow {
    pub const ABILITY: Ab = Ab::EBB_AND_FLOW;

    pub fn of(attributes: Attributes) -> Self {
        let data = &MORPHLING_EBB_AND_FLOW_V;
        let strength = attributes.strength.to_int();
        let resist_bp = strength * data.slow_resist_per_str.first().int();
        Self {
            attack_range: attributes
                .agility
                .scale_pct(data.attack_range_per_agi.first().int()),
            move_speed: attributes
                .agility
                .scale_pct(data.move_speed_per_agi.first().int()),
            cast_range: strength * data.cast_range_per_str.first().int() / 100,
            slow_resist_bp: resist_bp.clamp(0, rules::NOMINAL_BP),
        }
    }
}

/// HUD slots a body's other visible abilities fill around the two shifts and its ultimate.
pub const OTHER_HUD: [usize; 5] = [0, 1, 2, 6, 7];

/// Gives a book holding both Attribute Shifts the Oracle B17 HUD: its other visible abilities
/// from slot 0, the shifts at 3 and 4, and its ultimate at 5.
pub fn lay_out_shifts(book: &mut AbilityBook) {
    let find = |id: Ab| book.slots.iter().position(|held| held.id == id);
    let (Some(agility), Some(strength)) =
        (find(Ab::ATTRIBUTE_SHIFT_AGI), find(Ab::ATTRIBUTE_SHIFT_STR))
    else {
        return;
    };
    if book.explicit_hud().is_some() {
        return;
    }
    let shown = |at: usize| {
        let id = book.slots[at].id;
        !dotaoss_core::ABILITIES[usize::from(id.0)].every_unit
            && dotaoss_core::ability_def(id).is_some_and(|def| !def.hidden)
            && at != agility
            && at != strength
    };
    let ultimate = (0..book.slots.len()).find(|&at| {
        shown(at) && dotaoss_core::ability_def(book.slots[at].id).is_some_and(|def| def.ultimate)
    });
    let mut hud: HudSlots = [None; dotaoss_proto::game_limits::MAX_ABILITY_SLOTS];
    let others = (0..book.slots.len()).filter(|&at| shown(at) && Some(at) != ultimate);
    for (position, at) in OTHER_HUD.into_iter().zip(others) {
        hud[position] = u8::try_from(at).ok();
    }
    hud[usize::from(SHIFT_HUD[0])] = u8::try_from(agility).ok();
    hud[usize::from(SHIFT_HUD[1])] = u8::try_from(strength).ok();
    hud[usize::from(MORPH_HUD)] = ultimate.and_then(|at| u8::try_from(at).ok());
    let laid = book.set_hud_slots(hud);
    debug_assert!(laid, "the shift HUD names held entries once each");
}

/// HUD slots a form's companion actions take, in order, beside its three copied spells at 0, 1
/// and 2 and the toggle at 5.
pub const FORM_COMPANION_HUD: [usize; 4] = [3, 4, 6, 7];

/// Lays a Morph form into `book`: each copied entry (`copied`, with its HUD slot) and the
/// companion actions of each, all of one grant, then the toggle where `own_hud` holds it. Gives
/// the form's HUD.
pub fn lay_morph_form(
    book: &mut AbilityBook,
    copied: &[(AbilityState, Option<u8>)],
    own_hud: &HudSlots,
) -> HudSlots {
    let mut hud: HudSlots = [None; dotaoss_proto::game_limits::MAX_ABILITY_SLOTS];
    // The toggle keeps the slot Morph had: 5 on Morphling, anywhere on a drafted body.
    let toggle = book
        .slots
        .iter()
        .position(|held| held.id == Ab::MORPH_REPLICATE)
        .and_then(|at| u8::try_from(at).ok());
    let toggle_at = own_hud
        .iter()
        .position(|&entry| entry.is_some() && entry == toggle);
    let next_free = |hud: &HudSlots| {
        FORM_COMPANION_HUD
            .into_iter()
            .find(|&place| Some(place) != toggle_at && hud[place].is_none())
    };
    for (original_slot, (held, shown)) in copied.iter().enumerate() {
        let source = SlotProvenance::MorphedOverlay {
            original_slot: u8::try_from(original_slot).unwrap_or(u8::MAX),
        };
        let Some(entry) = book.push_entry(*held, source) else {
            continue;
        };
        let Some(at) = shown else {
            continue;
        };
        let at = usize::from(*at);
        let place = if hud[at].is_none() && Some(at) != toggle_at {
            Some(at)
        } else {
            next_free(&hud)
        };
        if let Some(place) = place {
            hud[place] = Some(entry);
        }
        let pushed = book.push_companions(*held, source, std::iter::empty());
        for companion in pushed.into_iter().flatten() {
            if let Some(place) = next_free(&hud) {
                hud[place] = u8::try_from(companion).ok();
            }
        }
    }
    if let Some(at) = toggle_at {
        hud[at] = toggle;
    }
    hud
}

/// A self buff of Morphling's.
pub fn own_mod(effect: Ef) -> dotaoss_core::DeltaModifier {
    ModifierKind::state(effect, ModFlags::NONE)
}

impl crate::game::World {
    /// The hero whose form `entity` currently wears under Morph, if worn.
    pub fn morphed_hero(&self, entity: crate::engine::Entity) -> Option<dotaoss_proto::HeroId> {
        self.morphling
            .forms
            .iter()
            .find(|form| form.owner == entity && form.worn)
            .map(|form| form.target_hero)
    }

    /// Adaptive Strike's `(damage, stun_ticks, knockback, knockback_ticks)` computed from
    /// `caster`'s current Agility and Strength at `level`.
    pub fn adaptive_strike_values(
        &self,
        caster: crate::engine::Entity,
        level: usize,
    ) -> (i32, u32, i32, u32) {
        let data = &dotaoss_core::heroes::morphling::data::MORPHLING_ADAPTIVE_STRIKE_AGI_V;
        let attributes = self
            .stats
            .get(caster)
            .map(|s| s.attributes)
            .unwrap_or_default();
        let (agility, strength) = (
            attributes.agility.raw.max(1),
            attributes.strength.raw.max(1),
        );
        let lerp = |least: &dotaoss_core::Lv, most: &dotaoss_core::Lv, over: i32, under: i32| {
            let (least, most) = (
                self.lv(caster, least, level).0,
                self.lv(caster, most, level).0,
            );
            // Thousandths of the way from a ratio of 0.5 to one of 1.5.
            let share = (i64::from(over) * 1000 / i64::from(under) - 500).clamp(0, 1000);
            i64::from(least) + (i64::from(most) - i64::from(least)) * share / 1000
        };
        let multiplier = lerp(&data.damage_min, &data.damage_max, agility, strength);
        let base = self.lv_int(caster, &data.damage_base, level);
        let bonus =
            i32::try_from(i64::from(attributes.agility.to_int()) * multiplier / 1000).unwrap_or(0);
        let damage = base + bonus;
        let stun = lerp(&data.stun_min, &data.stun_max, strength, agility);
        let stun_ticks = dotaoss_core::Ms(u32::try_from(stun).unwrap_or(0)).ticks();
        let knockback =
            i32::try_from(lerp(&data.knockback_min, &data.knockback_max, strength, agility) / 1000)
                .unwrap_or(0);
        let knockback_ticks = self.lv_ticks(caster, &data.knockback_duration, level);
        (damage, stun_ticks, knockback, knockback_ticks)
    }
}
