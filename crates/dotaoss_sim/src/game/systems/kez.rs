//! Kez (`npc_dota_hero_kez`): Switch Discipline trades the Katana and Sai abilities on HUD
//! slots 0, 1, 2 and 5; each pair learns and cools down together. What the casts leave running
//! is ticked in `kez_ticks`.

use dotaoss_core::heroes::kez::{DISCIPLINE_HUD, KATANA, SAI, SWITCH_HUD, data as d};
use dotaoss_core::{AbilityData, Lv, ModFlags, ModifierKind, StatDelta, rules};
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, Target, Team, Vec2};

use crate::engine::Entity;
use crate::game::{AbilityBook, HudSlots, Modifiers, SlotProvenance, Stats, Table, World};

/// An ability's cast range at a zero-based `level`: the claw and the talon reach farther with
/// each rank (`650 750 850 950`), which the shared ability definition flattens to the first.
pub fn ranked_cast_range(data: &AbilityData, level: usize) -> i32 {
    let ranges = data.cast_range;
    ranges.get(level).or(ranges.last()).copied().unwrap_or(0)
}

/// Aghanim's Shard's impale backstab cone, in degrees from the target's back: the import leaves
/// this key out of the Katana's values.
pub const IMPALE_BACKSTAB_ANGLE: Lv = Lv::new(
    d::KEZ_KAZURAI_KATANA.value("backstab_angle"),
    &[dotaoss_core::BonusRef::Shard],
);

/// The share of vision Raven's Veil's blind leaves. The script names only its duration
/// (`blind_duration`) and the tooltip says it briefly reduces vision; half is this model's.
pub const RAVENS_VEIL_VISION_PCT: i32 = 50;

/// Gives a book holding Switch Discipline and both disciplines the Katana HUD: the Katana
/// abilities on 0, 1, 2 and 5 and Switch Discipline on 3, with the Sai abilities kept behind.
pub fn lay_out_disciplines(book: &mut AbilityBook) {
    let holds = |id: Ab| book.slots.iter().any(|held| held.id == id);
    if !holds(Ab::SWITCH_DISCIPLINE) || !KATANA.iter().chain(&SAI).all(|&id| holds(id)) {
        return;
    }
    for (discipline, abilities) in [(0u8, KATANA), (1, SAI)] {
        for (&id, &hud_slot) in abilities.iter().zip(&DISCIPLINE_HUD) {
            let Some(at) = book.slots.iter().position(|held| held.id == id) else {
                return;
            };
            let source = SlotProvenance::StanceBound {
                discipline,
                hud_slot,
            };
            book.bind_entry(at, source);
        }
    }
    let laid = discipline_hud(book, 0).is_some_and(|hud| book.set_hud_slots(hud));
    debug_assert!(laid, "the Katana HUD names held entries once each");
}

/// The HUD that shows `discipline`, with Switch Discipline at its slot.
pub fn discipline_hud(book: &AbilityBook, discipline: u8) -> Option<HudSlots> {
    let mut hud: HudSlots = [None; dotaoss_proto::game_limits::MAX_ABILITY_SLOTS];
    let switch = book
        .slots
        .iter()
        .position(|held| held.id == Ab::SWITCH_DISCIPLINE)?;
    hud[usize::from(SWITCH_HUD)] = u8::try_from(switch).ok();
    for at in 0..book.slots.len() {
        if let SlotProvenance::StanceBound {
            discipline: bound,
            hud_slot,
        } = book.provenance(at)
            && bound == discipline
        {
            hud[usize::from(hud_slot)] = u8::try_from(at).ok();
        }
    }
    Some(hud)
}

/// `pct` percent of `value`, rounded up.
pub fn share_rounded_up(value: Fixed, pct: i32) -> i32 {
    let share = i64::from(value.raw) * i64::from(pct.max(0));
    let whole = 100 * i64::from(Fixed::ONE.raw);
    i32::try_from((share + whole - 1).div_euclid(whole)).unwrap_or(i32::MAX)
}

/// Kez's discipline in [`Stats`]: the Sai's shorter range and Base Attack Time (scaling what
/// else changed it), or the Katana's bonus base damage and, until he attacks after a swap to it,
/// `swap_pct` percent more of all his damage. The Katana's shares round up (measured on build
/// 7029).
pub fn discipline_stats(now: &mut Stats, sai: bool, swap_pct: i32) {
    let data = &d::KEZ_SWITCH_WEAPONS_V;
    if sai {
        let shorter = data.katana_attack_range.first().int() - data.sai_attack_range.first().int();
        now.attack_range -= Fixed::from_int(shorter);
        let katana = u64::try_from(data.katana_base_attack_time.first().0.max(1)).unwrap_or(1);
        let sai = u64::try_from(data.sai_base_attack_time.first().0).unwrap_or(1);
        let scaled = u64::from(now.attack_time) * sai / katana;
        now.attack_time = u32::try_from(scaled).unwrap_or(u32::MAX).max(1);
    } else {
        let agility = now.attributes.agility.max(Fixed::ZERO);
        let bonus = share_rounded_up(agility, data.katana_agility_bonus_base_damage.first().int());
        // The part of a point of agility that his whole damage leaves out counts here.
        let part = agility - Fixed::from_int(agility.to_int());
        let armed = |damage: i32| {
            let damage = damage + bonus;
            damage + share_rounded_up(Fixed::from_int(damage) + part, swap_pct)
        };
        now.damage = armed(now.damage);
        now.base_attack_damage = armed(now.base_attack_damage);
        now.panel_base_attack_damage = armed(now.panel_base_attack_damage);
        now.shown_attack_damage = armed(now.shown_attack_damage);
    }
}

/// The discipline a laid-out book shows: the one its stance-bound HUD entries belong to.
pub fn shown_discipline(book: &AbilityBook) -> Option<u8> {
    let hud = book.explicit_hud()?;
    hud.iter()
        .flatten()
        .find_map(|&at| match book.provenance(usize::from(at)) {
            SlotProvenance::StanceBound { discipline, .. } => Some(discipline),
            _ => None,
        })
}

/// Without both disciplines laid out (a drafted body), the Sai's stance modifier holds it.
pub fn in_sai(modifiers: &Table<Modifiers>, entity: Entity) -> bool {
    modifiers.get(entity).is_some_and(|on_it| {
        on_it
            .active()
            .any(|m| m.kind.effect_id() == Ef::KEZ_SAI_STANCE)
    })
}

/// A permanent or timed self modifier of Kez's.
pub fn kez_mod(effect: Ef, delta: StatDelta, flags: ModFlags) -> dotaoss_core::DeltaModifier {
    ModifierKind::stat_mod(effect, delta, flags)
}

/// Raven's Veil's blind on derived [`Stats`]: the share of vision it leaves.
pub fn ravens_veil_blind_stats(now: &mut Stats) {
    let kept = i64::from(now.vision.raw) * i64::from(RAVENS_VEIL_VISION_PCT) / 100;
    now.vision = Fixed {
        raw: i32::try_from(kept).unwrap_or(0),
    };
}

impl World {
    /// Active slot and zero-based rank of `ability` when `unit` holds its discipline (shown in
    /// its discipline's HUD, or held outside any stance-bound HUD).
    pub fn active_discipline_slot(&self, unit: Entity, ability: Ab) -> Option<(usize, usize)> {
        let book = self.abilities.get(unit)?;
        let at = book.slots.iter().position(|held| held.id == ability)?;
        let held = &book.slots[at];
        let level = usize::from(held.level.checked_sub(1)?);
        let shown = book.shows_entry(at);
        let active = if matches!(book.provenance(at), SlotProvenance::StanceBound { .. }) {
            shown
        } else {
            // A hidden counterpart a draft brought along (Shodo Sai beside Kazurai Katana) waits
            // for a discipline its body lacks.
            let hidden = dotaoss_core::ability_def(held.id).is_none_or(|def| def.hidden);
            !hidden || shown
        };
        active.then_some((at, level))
    }

    /// Whether `ability` is usable now: shown in its discipline's HUD, or held outside any.
    pub fn discipline_holds(&self, unit: Entity, ability: Ab) -> bool {
        self.active_discipline_slot(unit, ability).is_some()
    }

    /// Active slot and zero-based rank of Shodo Sai when `unit` holds the Sai discipline.
    pub fn shodo_sai_slot(&self, unit: Entity) -> Option<(usize, usize)> {
        self.active_discipline_slot(unit, Ab::SHODO_SAI)
    }

    /// Whether a Kez effect locks `unit`'s facing: its own Shodo Sai parry, or a Kazurai Katana
    /// impale holding it.
    pub fn is_kez_parrying(&self, unit: Entity) -> bool {
        let parrying = self.has_effect(unit, Ef::SHODO_SAI_PARRY)
            && self.kez.parries.iter().any(|parry| parry.owner == unit);
        parrying || self.impaled(unit)
    }
    /// Known tree within Grappling Claw's snap radius for a ground-point cast.
    pub fn grappling_claw_tree_target(&self, caster: Entity, target: Target) -> Option<Vec2> {
        let Target::Pos(at) = target else {
            return None;
        };
        let side = *self.team.get(caster)?;
        self.trees
            .nearest_known(side, at, rules::units(150))
            .map(|(tree_at, _)| tree_at)
    }
    pub fn grappling_claw_tree_push(
        &self,
        caster: Entity,
        level: usize,
        (from, tree_at, side): (Vec2, Vec2, Team),
    ) -> crate::game::Push {
        let data = &d::KEZ_GRAPPLING_CLAW_V;
        let dest = dotaoss_core::clamp_to_map(tree_at);
        let speed = Fixed::from_int(self.lv_int(caster, &data.grapple_speed, level).max(1));
        crate::game::Push {
            team: side,
            ..self.push_from(
                caster,
                dotaoss_proto::Inflictor::Ability(Ab::GRAPPLING_CLAW),
                [from, dest],
                speed,
            )
        }
    }
}
