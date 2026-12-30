//! Witch Doctor's abilities: Paralyzing Cask, Voodoo Restoration, Maledict,
//! Death Ward, Shard Voodoo Switcheroo, and innate Gris-Gris.

use dotaoss_core::{ModifierKind, ability_def, is_linked_sub_ability, rules};
use dotaoss_proto::AbilityId;

use crate::engine::Entity;
use crate::game::{AbilityBook, AbilityState, World};

pub const THIRD_MS_PER_TICK: u16 = 100;

pub fn sync_drafted_extras(book: &mut AbilityBook, has_shard: bool, has_scepter: bool) {
    let mut existing = [AbilityId(0); crate::game::MAX_BOOK_ENTRIES];
    let mut count = 0;
    for (at, slot) in book.slots.iter().enumerate() {
        if matches!(
            book.provenance(at),
            crate::game::SlotProvenance::Stolen { .. }
                | crate::game::SlotProvenance::MorphedOverlay { .. }
        ) {
            continue;
        }
        if count < existing.len() {
            existing[count] = slot.id;
            count += 1;
        }
    }
    for &id in &existing[..count] {
        for &sub in dotaoss_core::draft_bundle(id) {
            insert_drafted_extra(book, sub);
        }
        if has_scepter && let Some(sub) = dotaoss_core::scepter_granted_ability(id) {
            insert_drafted_upgrade(book, sub);
        }
        if has_shard && let Some(sub) = dotaoss_core::shard_granted_ability(id) {
            insert_drafted_upgrade(book, sub);
        }
    }
}

pub fn linked_ability_levels(book: &AbilityBook) -> impl Iterator<Item = (AbilityId, u8)> + '_ {
    book.slots.iter().flat_map(|slot| {
        dotaoss_core::draft_bundle(slot.id)
            .iter()
            .copied()
            .filter(|sub| {
                !matches!(
                    *sub,
                    AbilityId::RAZE_MID | AbilityId::RAZE_FAR | AbilityId::STONE_CALLER
                ) && !(slot.id == AbilityId::WUKONGS_COMMAND
                    && matches!(*sub, AbilityId::MISCHIEF | AbilityId::UNTRANSFORM))
            })
            .map(move |sub| (sub, slot.level))
    })
}

pub fn sync_ability_levels(
    book: &mut AbilityBook,
    ad: bool,
    has_shard: bool,
    has_scepter: bool,
    can_unburrow: bool,
    linked_levels: &[(AbilityId, u8)],
) -> (bool, bool) {
    let time_lapse = book
        .slots
        .iter()
        .find(|s| s.id == AbilityId::TIME_LAPSE)
        .copied();
    let linked_rank = |parent| {
        book.slots
            .iter()
            .find(|slot| slot.id == parent)
            .map_or(0, |slot| slot.level)
    };
    let reality =
        linked_rank(AbilityId::SHADOW_STEP).max(u8::from(linked_rank(AbilityId::HAUNT) > 0));
    let realm = through_the_realm_level(book, ad, has_shard);
    let fling = linked_rank(AbilityId::DIVIDED_WE_STAND);
    let cleanse = linked_rank(AbilityId::DEMONIC_PURGE);
    let native_companions = [
        (AbilityId::WOLF_BITE, linked_rank(AbilityId::SHAPESHIFT)),
        (
            AbilityId::PSIONIC_PROJECTION,
            linked_rank(AbilityId::PSIONIC_TRAP),
        ),
        (
            AbilityId::MINEFIELD_SIGN,
            linked_rank(AbilityId::PROXIMITY_MINES),
        ),
    ];
    let edda = book.edda_skill;
    let parent_level = |id| {
        linked_levels
            .iter()
            .find(|&&(sub, _)| sub == id)
            .map(|&(_, rank)| rank)
    };
    let mut enable_lh = false;
    let mut changed = false;
    for slot in &mut book.slots {
        let Some(def) = ability_def(slot.id) else {
            continue;
        };
        let before = *slot;
        if !ad
            && let Some(&(_, rank)) = native_companions
                .iter()
                .find(|&&(id, rank)| id == slot.id && rank > 0)
        {
            slot.level = if slot.id == AbilityId::WOLF_BITE {
                rank.min(def.max_level.max(1))
            } else {
                slot.level.max(1)
            };
        }
        if !ad && slot.id == AbilityId::FLING_RELEASE {
            slot.level = fling;
        } else if !ad && slot.id == AbilityId::DEMONIC_CLEANSE {
            if has_shard {
                slot.level = cleanse.max(1);
            }
        } else if def.granted_by_shard && def.granted_by_scepter && ad {
            slot.level = u8::from(has_shard || has_scepter);
        } else if def.granted_by_shard {
            enable_lh |= slot.id == AbilityId::LIGHTNING_HANDS && slot.level == 0 && has_shard;
            slot.level = if slot.id == AbilityId::THROUGH_THE_REALM {
                realm
            } else {
                u8::from(has_shard).max(if ad { 0 } else { slot.level })
            };
        } else if slot.id == AbilityId::UNBURROW {
            slot.level = u8::from(can_unburrow).max(if ad { 0 } else { slot.level });
        } else if slot.id == AbilityId::TIME_LAPSE_ALLY {
            let parent = time_lapse.filter(|_| has_scepter || !ad);
            slot.level = parent
                .map_or(0, |held| held.level.min(def.max_level))
                .max(u8::from(has_scepter && !ad))
                .max(if ad { 0 } else { slot.level });
            if has_scepter && let Some(parent) = parent {
                slot.cooldown = parent.cooldown;
            }
        } else if def.granted_by_scepter || (ad && slot.id == AbilityId::SIDE_GUNNER) {
            slot.level = u8::from(has_scepter).max(if ad { 0 } else { slot.level });
        } else if slot.id == AbilityId::REALITY {
            slot.level = reality;
        } else if slot.id == AbilityId::REEL_IN {
            slot.level = parent_level(AbilityId::REEL_IN_AD)
                .unwrap_or(0)
                .min(def.max_level);
        } else if let Some(parent) = parent_level(slot.id) {
            let next = parent.min(def.max_level + u8::from(edda_rank(edda, slot.id, def)));
            if slot.id == AbilityId::KEEN_TELEPORT && slot.level == 0 && next > 0 {
                slot.cooldown = dotaoss_core::heroes::tinker::KEEN_STARTING_COOLDOWN;
            }
            slot.level = next;
        }
        changed |= *slot != before;
    }
    (changed, enable_lh)
}

/// Whether a linked companion holds Eldwurm's Edda rank: it shares the enhanced learn group
/// and has as many ranks as the parent of that group, so its ranks follow the parent's.
pub fn edda_rank(
    edda: Option<AbilityId>,
    companion: AbilityId,
    def: &dotaoss_core::AbilityDef,
) -> bool {
    let group = dotaoss_core::learn_group(companion);
    edda == Some(group)
        && ability_def(group).is_some_and(|parent| parent.max_level == def.max_level)
}

pub fn through_the_realm_level(book: &AbilityBook, ad: bool, has_shard: bool) -> u8 {
    if ad && !has_shard {
        return 0;
    }
    let minimum = u8::from(ad);
    book.slots
        .iter()
        .find(|s| s.id == AbilityId::NOTHL_PROJECTION)
        .map_or(minimum, |s| s.level.max(minimum))
}

pub fn insert_drafted_upgrade(book: &mut AbilityBook, id: AbilityId) {
    insert_drafted_extra(book, id);
    for &sub in dotaoss_core::draft_bundle(id) {
        insert_drafted_extra(book, sub);
    }
}

pub fn is_linked_tail_slot(id: AbilityId) -> bool {
    // The razes share a skill point and sit with the drafted attacks.
    is_linked_sub_ability(id)
        && !matches!(
            id,
            AbilityId::RAZE_MID
                | AbilityId::RAZE_FAR
                | AbilityId::STONE_FORM_SELF_CAST
                | AbilityId::STONE_CALLER
        )
}

pub fn is_passive_tail_slot(id: AbilityId) -> bool {
    id == AbilityId::SIDE_GUNNER
        || World::is_souvenir_slot(id)
        || dotaoss_core::ABILITIES[usize::from(id.0)].every_unit
        || (dotaoss_core::is_hero_innate(id) && ability_def(id).is_none_or(|def| def.passive))
        || ability_def(id)
            .is_some_and(|def| def.passive && (def.granted_by_shard || def.granted_by_scepter))
}

pub fn insert_drafted_extra(book: &mut AbilityBook, id: AbilityId) {
    if book.slots.iter().any(|slot| {
        slot.id == id
            || (slot.id == AbilityId::ROLLUP_STOP && id == AbilityId::ROLLUP)
            || (id == AbilityId::EMPTY_SOUVENIR && World::is_souvenir_slot(slot.id))
    }) {
        return;
    }
    let follows_upgrades =
        id == AbilityId::SIDE_GUNNER || id == AbilityId::EMPTY_SOUVENIR || is_linked_tail_slot(id);
    let position = book
        .slots
        .iter()
        .position(|slot| {
            is_passive_tail_slot(slot.id) || (!follows_upgrades && is_linked_tail_slot(slot.id))
        })
        .unwrap_or(book.slots.len());
    book.insert_native_entry(
        position,
        AbilityState {
            id,
            level: u8::from(matches!(
                id,
                AbilityId::EMPTY_SOUVENIR | AbilityId::STONE_CALLER
            )),
            cooldown: 0,
            auto_cast: false,
        },
    );
}

/// What one pulse of Voodoo Restoration makes of `per_second`, in thousandths.
pub const fn voodoo_pulse(per_second: i32) -> i32 {
    per_second * rules::VOODOO_RESTORATION_INTERVAL.0 as i32
}

impl World {
    pub fn is_voodoo_restoration_on(&self, unit: Entity) -> bool {
        self.modifiers.get(unit).is_some_and(|m| {
            m.active()
                .any(|h| matches!(h.kind, ModifierKind::VoodooRestorationAura { .. }))
        })
    }
}
