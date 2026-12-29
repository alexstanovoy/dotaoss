//! Rubick's Spell Steal: the last stealable spell of every hero body, the essence flying back to
//! the thief, and the stolen slots of the thief's book.
//!
//! A holder of Spell Steal shows Dota 7.42a's layout (Oracle B17): its three basics at 0/1/2,
//! the first stolen spell at 3, the Scepter's second at 4, Spell Steal at 5, its innate at 6 and
//! the first stolen spell's companion at 7. A companion (Ethereal Jaunt for Illusory Orb) takes
//! its spell's place while it can act, and Telekinesis Land takes Telekinesis's.

use dotaoss_core::heroes::rubick::data::RUBICK_SPELL_STEAL_V;
use dotaoss_core::heroes::rubick::{
    COMPANION_HUD_SLOT, INNATE_HUD_SLOT, SPELL_STEAL_HUD_SLOT, STOLEN_HUD_SLOT,
};
use dotaoss_core::{ability_def, companion_actions, is_hero_innate, is_linked_sub_ability};
use dotaoss_proto::AbilityId as Ab;
use dotaoss_proto::game_limits::MAX_ABILITY_SLOTS;

use crate::engine::Entity;
use crate::game::{AbilityBook, AbilityState, HudSlots, SlotProvenance, World};

/// A spell about to enter a thief's book.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StolenSpell {
    pub ability: Ab,
    pub level: u8,
    pub grant_id: u32,
    pub expires_at: u32,
    pub cast_point_ms: u16,
    /// The donor's Quas, Wex and Exort levels, which a stolen invoked spell's values follow.
    pub donor_orbs: [u8; 3],
}

/// Whether Spell Steal may take `ability`: a cast spell of a hero's own kit
/// ([`dotaoss_core::AbilityDef::stealable`]).
pub fn stealable(ability: Ab) -> bool {
    !is_hero_innate(ability)
        && dotaoss_core::NeutralAbility::of(ability).is_none()
        && ability_def(ability).is_some_and(|def| def.stealable && !def.passive && !def.retired)
}

/// Whether `book` has room for `ability` stolen with its companion actions: none of them is
/// held already other than stolen (a thief that drafted it, say), so the steal cannot fail
/// after it was paid for.
pub fn can_grant(book: &AbilityBook, ability: Ab) -> bool {
    let mut granted = std::iter::once(ability).chain(companion_actions(ability).iter().copied());
    granted.all(|id| {
        (0..book.slots.len()).all(|at| {
            book.slots[at].id != id || matches!(book.provenance(at), SlotProvenance::Stolen { .. })
        })
    })
}

pub fn stolen_source(
    spell: StolenSpell,
    scepter_second: bool,
    companion_of: Option<Ab>,
) -> SlotProvenance {
    SlotProvenance::Stolen {
        grant_id: spell.grant_id,
        expires_at: spell.expires_at,
        cast_point_ms: spell.cast_point_ms,
        scepter_second,
        companion_of,
        donor_orbs: spell.donor_orbs,
    }
}

/// The book's stolen grant in one of the two stolen slots: its spell and that spell's state.
pub fn held_grant(book: &AbilityBook, second: bool) -> Option<(StolenSpell, AbilityState)> {
    (0..book.slots.len()).find_map(|at| match book.provenance(at) {
        SlotProvenance::Stolen {
            grant_id,
            expires_at,
            cast_point_ms,
            scepter_second,
            companion_of: None,
            donor_orbs,
        } if scepter_second == second => {
            let state = book.slots[at];
            let spell = StolenSpell {
                ability: state.id,
                level: state.level,
                grant_id,
                expires_at,
                cast_point_ms,
                donor_orbs,
            };
            Some((spell, state))
        }
        _ => None,
    })
}

/// The entries holding the companion actions of the stolen `spell`, in book order.
pub fn companion_entries(book: &AbilityBook, spell: Ab) -> impl Iterator<Item = usize> + '_ {
    (0..book.slots.len()).filter(move |&at| {
        matches!(
            book.provenance(at),
            SlotProvenance::Stolen { companion_of: Some(of), .. } if of == spell
        )
    })
}

/// Pushes the stolen spell alone: its companion actions follow once every stolen spell is in
/// ([`AbilityBook::attach_stolen_companions`]), and none of its draft bundle ever does.
pub fn push_grant(
    book: &mut AbilityBook,
    spell: StolenSpell,
    state: AbilityState,
    second: bool,
) -> bool {
    book.push_entry(state, stolen_source(spell, second, None))
        .is_some()
}

/// Puts `spell` into the first stolen slot with `cooldown` left on it. With Aghanim's Scepter the
/// other spell held moves to (or stays in) the second slot with its state, and anything else is
/// let go; without it every stolen spell is let go.
pub fn restock_stolen(
    book: &mut AbilityBook,
    spell: StolenSpell,
    cooldown: u32,
    scepter: bool,
) -> bool {
    let first = held_grant(book, false);
    let renewed = first.is_some_and(|(held, _)| held.ability == spell.ability);
    let kept = if renewed {
        held_grant(book, true)
    } else {
        first
    }
    .filter(|&(held, _)| scepter && held.ability != spell.ability);
    book.remove_grants(|source| matches!(source, SlotProvenance::Stolen { .. }));
    let fresh = AbilityState {
        id: spell.ability,
        level: spell.level,
        cooldown,
        auto_cast: false,
    };
    push_grant(book, spell, fresh, false)
        && kept.is_none_or(|(held, state)| push_grant(book, held, state, true))
        && book.attach_stolen_companions(std::iter::empty())
}

/// The HUD of a book holding Spell Steal; `ready` names the companions that can act now.
///
/// A stolen spell shows in its slot (3, or 4 for the Scepter's second), and a companion of it
/// that can act takes its place there. Slot 7 holds the other of the pair: the first stolen
/// spell's when it has companions, unless only the second's can act, so every companion and
/// every spell of a companion acting stays reachable.
pub fn spell_steal_layout(
    book: &AbilityBook,
    in_rhapsody: bool,
    ready: impl Fn(Ab) -> bool,
) -> Option<HudSlots> {
    let steal = book
        .slots
        .iter()
        .position(|held| held.id == Ab::SPELL_STEAL)?;
    let mut hud: HudSlots = [None; MAX_ABILITY_SLOTS];
    let rhapsody_songs = in_rhapsody && lay_out_rhapsody_songs(book, &mut hud);
    if !rhapsody_songs {
        lay_out_native_basics(book, steal, &ready, &mut hud);
    }
    hud[usize::from(SPELL_STEAL_HUD_SLOT)] = Some(to_entry(steal));
    hud[usize::from(INNATE_HUD_SLOT)] = (0..book.slots.len())
        .find(|&at| is_hero_innate(book.slots[at].id))
        .map(to_entry);
    // The other of each stolen spell's pair, and whether a companion of the spell acts.
    let mut others = [None; 2];
    for (second, place) in [(false, STOLEN_HUD_SLOT), (true, STOLEN_HUD_SLOT + 1)] {
        let Some((spell, _)) = held_grant(book, second) else {
            continue;
        };
        let primary = book
            .slots
            .iter()
            .position(|held| held.id == spell.ability)
            .map(to_entry);
        if rhapsody_songs && spell.ability == Ab::AMPHIBIAN_RHAPSODY {
            hud[usize::from(place)] = primary;
            continue;
        }
        let Some(first) = companion_entries(book, spell.ability).next() else {
            hud[usize::from(place)] = primary;
            continue;
        };
        let acting = companion_entries(book, spell.ability).find(|&at| ready(book.slots[at].id));
        hud[usize::from(place)] = acting.map(to_entry).or(primary);
        let other = if acting.is_some() {
            primary
        } else {
            Some(to_entry(first))
        };
        others[usize::from(second)] = Some((other, acting.is_some()));
    }
    let [first, second] = others;
    let shown = match (first, second) {
        (Some((_, false)), Some((other, true))) | (None, Some((other, _))) => other,
        (Some((other, _)), _) => other,
        (None, None) => None,
    };
    hud[usize::from(COMPANION_HUD_SLOT)] = shown;
    Some(hud)
}

/// While playing a stolen Amphibian Rhapsody, its three songs take slots 0, 1 and 2.
fn lay_out_rhapsody_songs(book: &AbilityBook, hud: &mut HudSlots) -> bool {
    let mut slots = [None; 3];
    for (slot, &song) in slots.iter_mut().zip(crate::game::LARGO_SONGS.iter()) {
        let Some(at) = book
            .slots
            .iter()
            .position(|held| held.id == song && held.level > 0)
        else {
            return false;
        };
        *slot = Some(to_entry(at));
    }
    hud[..3].copy_from_slice(&slots);
    true
}

/// The holder's own basics at 0, 1 and 2, each shown as the companion of it that can act.
pub fn lay_out_native_basics(
    book: &AbilityBook,
    steal: usize,
    ready: &impl Fn(Ab) -> bool,
    hud: &mut HudSlots,
) {
    let entry = |id: Ab| {
        book.slots
            .iter()
            .position(|held| held.id == id)
            .map(to_entry)
    };
    let mut basics = (0..book.slots.len()).filter(|&at| {
        let id = book.slots[at].id;
        book.provenance(at) == SlotProvenance::NativeFixed
            && at != steal
            && !is_linked_sub_ability(id)
            && !is_hero_innate(id)
    });
    for slot in hud.iter_mut().take(usize::from(STOLEN_HUD_SLOT)) {
        *slot = basics.next().map(|at| {
            let subs = companion_actions(book.slots[at].id);
            let shown = subs.iter().copied().find(|&id| ready(id));
            shown.and_then(entry).unwrap_or(to_entry(at))
        });
    }
}

pub fn to_entry(at: usize) -> u8 {
    u8::try_from(at).expect("a book entry index fits in a byte")
}

impl World {
    /// The orb levels a stolen invoked spell keeps from its donor: zeros for any other spell.
    pub fn donor_orbs(&self, donor: Entity, ability: Ab) -> [u8; 3] {
        use dotaoss_core::heroes::invoker::{INVOKED_SPELLS, ORBS};
        if !INVOKED_SPELLS.contains(&ability) {
            return [0; 3];
        }
        ORBS.map(|orb| self.orb_level(donor, orb))
    }
    /// Whether a companion action can act now, by the state its spell left running: Ethereal
    /// Jaunt while its caster's Illusory Orb flies, Activate Fire Remnant while a remnant
    /// stands, Release while an Ice Blast tracer flies, and so on. One the kit keeps no running
    /// state for is never acting, and stays reachable from the companion slot.
    pub fn companion_ready(&self, unit: Entity, companion: Ab) -> bool {
        self.companion_ready_opt(unit, companion).unwrap_or(false)
    }
    /// Whether an ability slot is enabled by companion-state rules: `true` for ordinary abilities
    /// and the live companion readiness for sub-abilities tied to an active spell state.
    pub fn companion_slot_enabled(&self, unit: Entity, ability: Ab) -> bool {
        self.companion_ready_opt(unit, ability).unwrap_or(true)
    }
    /// Spell amplification Spell Steal's `spell_amp_percent` talent adds to a stolen spell's hits.
    pub fn stolen_spell_amp_bp(&self, source: Option<Entity>, ability: Ab) -> i32 {
        let Some(caster) = source.filter(|&caster| self.holds_stolen(caster, ability)) else {
            return 0;
        };
        let pct = self.lv_int(caster, &RUBICK_SPELL_STEAL_V.spell_amp_percent, 0);
        pct.max(0) * 100
    }
}
