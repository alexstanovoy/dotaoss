//! Invoker (`npc_dota_hero_invoker`): Quas, Wex and Exort orbs, Invoke, and the ten invoked
//! spells. Every spell reads its numbers at the levels of the orbs its carrier holds, so a
//! drafted Invoke works on any body.

use core::num::NonZeroU8;

use dotaoss_core::heroes::invoker::{INVOKED_SPELLS, ORBS, data as d};
use dotaoss_core::{Lv, rules};
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, RejectReason, UpgradeKind, Vec2};

use super::cast_helpers::{step_in_direction, unit_direction};
use crate::engine::Entity;
use crate::game::{
    AbilityBook, AbilityState, HudSlots, MAX_UPGRADE_CHOICES, SlotProvenance, World,
};

/// The HUD positions of the two invoked spells and of Invoke (Oracle B17: indices 3, 4 and 5).
pub const INVOKED_HUD: [usize; 2] = [3, 4];
pub const INVOKE_HUD: usize = 5;
/// HUD positions the carrier's other visible abilities fill, in book order.
pub const NATIVE_HUD: [usize; 5] = [0, 1, 2, 6, 7];

/// The levels Aghanim's Scepter adds to each orb, in [`ORBS`] order.
pub const ORB_SCEPTER_LEVELS: [&Lv; 3] = [
    &d::INVOKER_QUAS_V.scepter_bonus_levels,
    &d::INVOKER_WEX_V.scepter_bonus_levels,
    &d::INVOKER_EXORT_V.scepter_bonus_levels,
];
/// The orb modifiers, in [`ORBS`] order.
pub const ORB_EFFECTS: [Ef; 3] = [
    Ef::INVOKER_QUAS_INSTANCE,
    Ef::INVOKER_WEX_INSTANCE,
    Ef::INVOKER_EXORT_INSTANCE,
];

/// Gives a book holding Invoke its ten spells as invoked entries and the Invoker HUD: the
/// other visible abilities, two empty invoked slots, and Invoke at index 5.
pub fn lay_out_invoked_spells(book: &mut AbilityBook) {
    let Some(invoke) = book.slots.iter().position(|held| held.id == Ab::INVOKE) else {
        return;
    };
    book.remove_grants(|source| matches!(source, SlotProvenance::DynamicInvoked { .. }));
    book.slots.retain(|held| !INVOKED_SPELLS.contains(&held.id));
    let invoke = book
        .slots
        .iter()
        .position(|held| held.id == Ab::INVOKE)
        .unwrap_or(invoke);
    for (order, &id) in INVOKED_SPELLS.iter().enumerate() {
        let spell = AbilityState {
            id,
            level: 1,
            cooldown: 0,
            auto_cast: false,
        };
        let Ok(order) = u8::try_from(order) else {
            return;
        };
        book.push_entry(spell, SlotProvenance::DynamicInvoked { order });
    }
    let mut hud: HudSlots = [None; dotaoss_proto::game_limits::MAX_ABILITY_SLOTS];
    let natives = (0..book.slots.len()).filter(|&at| {
        at != invoke
            && book.provenance(at) == SlotProvenance::NativeFixed
            && shown_natively(book.slots[at].id)
    });
    for (position, at) in NATIVE_HUD.into_iter().zip(natives) {
        hud[position] = u8::try_from(at).ok();
    }
    hud[INVOKE_HUD] = u8::try_from(invoke).ok();
    let laid = book.set_hud_slots(hud);
    debug_assert!(laid, "the Invoker HUD names held entries once each");
}

/// The Scepter bonus levels granted to `orb` (by index in [`ORBS`]) given `has_scepter` and the
/// chosen Scepter option, read from [`ORB_SCEPTER_LEVELS`].
pub fn orb_scepter_bonus_levels(
    at: usize,
    has_scepter: bool,
    chosen_scepter: Option<NonZeroU8>,
) -> u8 {
    let bonus = ORB_SCEPTER_LEVELS[at].held(0, |bonus| match bonus {
        dotaoss_core::BonusRef::Scepter => has_scepter,
        dotaoss_core::BonusRef::ScepterChoice(option) => {
            has_scepter && chosen_scepter == Some(option)
        }
        _ => false,
    });
    u8::try_from(bonus.trunc().max(0)).unwrap_or(0)
}

/// Passive attribute bonuses `(str, agi, int)` from Invoker's learned Quas, Wex, and Exort ranks
/// (including Aghanim's Scepter bonus levels on the chosen orb).
pub fn orb_attribute_bonuses(
    book: Option<&AbilityBook>,
    choices: &[crate::game::UpgradeChoice],
    scepter_owner: Entity,
    has_scepter: bool,
) -> (i32, i32, i32) {
    let Some(book) = book else {
        return (0, 0, 0);
    };
    let chosen = choices
        .iter()
        .find(|c| c.owner == scepter_owner)
        .and_then(|c| NonZeroU8::new(c.scepter));
    let orb_level = |at: usize| -> i32 {
        let Some((_, slot)) = book
            .active_entries()
            .find(|(_, s)| s.id == ORBS[at] && s.level > 0)
        else {
            return 0;
        };
        i32::from(slot.level) + i32::from(orb_scepter_bonus_levels(at, has_scepter, chosen))
    };
    let str_bonus = orb_level(0) * d::INVOKER_QUAS_V.strength_bonus.first().int();
    let agi_bonus = orb_level(1) * d::INVOKER_WEX_V.agility_bonus.first().int();
    let int_bonus = orb_level(2) * d::INVOKER_EXORT_V.intelligence_bonus.first().int();
    (str_bonus, agi_bonus, int_bonus)
}

pub fn shown_natively(id: Ab) -> bool {
    !dotaoss_core::ABILITIES[usize::from(id.0)].every_unit
        && dotaoss_core::ability_def(id).is_some_and(|def| !def.hidden)
}

impl World {
    /// The levels the Scepter option `unit` chose adds to `orb` once it is learned: one on the orb
    /// of the option, none on the others and before a choice. They raise the level the orb shows
    /// and its maximum alike.
    pub fn orb_scepter_levels(&self, unit: Entity, orb: Ab) -> u8 {
        let Some(at) = ORBS.iter().position(|&o| o == orb) else {
            return 0;
        };
        let learned = self.abilities.get(unit).map_or(0, |book| {
            book.slots
                .iter()
                .find(|held| held.id == orb)
                .map_or(0, |held| held.level)
        });
        if learned == 0 {
            return 0;
        }
        orb_scepter_bonus_levels(at, self.has_scepter(unit), self.upgrade_options(unit).0)
    }
    pub fn invoked_aoe(&self, unit: Entity, value: &Lv) -> i32 {
        let base = self.invoked_int(unit, value);
        if value.aoe() {
            self.resolve_radius(unit, crate::game::Radius::aoe(base))
                .to_int()
        } else {
            base
        }
    }
    /// The numbered Aghanim's Scepter and Shard options `unit` chose; none for an upgrade it has
    /// not chosen from yet.
    pub fn upgrade_options(&self, unit: Entity) -> (Option<NonZeroU8>, Option<NonZeroU8>) {
        let choice = self
            .invoker
            .choices
            .iter()
            .find(|choice| choice.owner == unit);
        (
            choice.and_then(|choice| NonZeroU8::new(choice.scepter)),
            choice.and_then(|choice| NonZeroU8::new(choice.shard)),
        )
    }
    /// The consumed upgrades of `seat`, with the numbered options its hero chose.
    pub fn upgrades_chosen_by(&self, seat: &crate::game::Seat) -> dotaoss_proto::HeroUpgrades {
        let (scepter, shard) = seat
            .unit
            .map_or((None, None), |hero| self.upgrade_options(hero));
        dotaoss_proto::HeroUpgrades {
            scepter_option: scepter.map_or(0, NonZeroU8::get),
            shard_option: shard.map_or(0, NonZeroU8::get),
            ..seat.upgrades
        }
    }
    /// How many numbered options each of the Scepter and the Shard offers `unit`: the most any
    /// ability of its book offers, 0 for a body whose upgrades offer none.
    pub fn numbered_upgrade_options_of(&self, unit: Entity) -> u8 {
        self.abilities.get(unit).map_or(0, |book| {
            dotaoss_core::numbered_upgrade_options_among(book.slots.iter().map(|held| held.id))
        })
    }
    /// Whether `unit` holds the Scepter or the Shard but has not chosen the numbered option it
    /// offers: until it does, the upgrade does nothing for it, and Dota's `HasScepter` is false.
    pub fn awaits_upgrade_choice(&self, unit: Entity, upgrade: UpgradeKind) -> bool {
        self.numbered_upgrade_options_of(unit) > 0 && self.chosen_upgrade_option(unit, upgrade) == 0
    }
    /// What refuses `unit` the choice of `option` of its `upgrade`, see
    /// [`dotaoss_core::upgrade_choice_refusal`]. The client reads the same rule off its view. A body
    /// that has chosen nothing yet also needs one of the [`MAX_UPGRADE_CHOICES`] places.
    pub fn upgrade_choice_refusal(
        &self,
        unit: Entity,
        upgrade: UpgradeKind,
        option: NonZeroU8,
    ) -> Result<NonZeroU8, RejectReason> {
        let held = match upgrade {
            UpgradeKind::Scepter => self.holds_scepter(unit),
            UpgradeKind::Shard => self.holds_shard(unit),
        };
        dotaoss_core::upgrade_choice_refusal(
            held,
            self.numbered_upgrade_options_of(unit),
            self.chosen_upgrade_option(unit, upgrade),
            option,
        )?;
        let choices = &self.invoker.choices;
        if choices.len() >= MAX_UPGRADE_CHOICES
            && !choices.iter().any(|choice| choice.owner == unit)
        {
            return Err(RejectReason::NoUpgradeToChoose);
        }
        Ok(option)
    }
    /// The unit vector a facing points along.
    pub fn facing_dir(facing: dotaoss_proto::Angle) -> Vec2 {
        unit_direction(Vec2::ZERO, dotaoss_core::heading_of(facing), facing)
    }
    /// The point `distance` ahead of `from` along `dir`.
    pub fn invoker_ahead(from: Vec2, dir: Vec2, distance: i32) -> Vec2 {
        dotaoss_core::clamp_to_map(step_in_direction(from, dir, rules::units(distance)))
    }
    /// Per-tick travel of a front moving `speed` units a second.
    pub fn invoker_step(speed: i32) -> Fixed {
        Fixed {
            raw: rules::units(speed).raw / i32::try_from(rules::TICKS_PER_SECOND).unwrap_or(30),
        }
    }
}
